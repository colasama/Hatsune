//! Editor buffer (`ropey`), transactional Undo/Redo, block-level WYSIWYG state,
//! IME composition, input rules, task checkbox toggling, table editing, and virtual scrolling.

use hatsune_core::{
    CursorPosition, DocumentOrigin, EditorMode, SaveCoordinator, SaveOutcome, ScrollPosition,
};
use hatsune_markdown::{BlockKind, DocumentStats, ParsedDocument, parse, parse_incremental};
use hatsune_render::{LayoutBlock, Theme, layout_document, visible_block_range};
use ropey::Rope;
use std::ops::Range;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Batch window for coalescing consecutive edits into a single Undo step (500 ms).
const UNDO_COALESCE_WINDOW: Duration = Duration::from_millis(500);

/// Visual save indicator shown as a single colored dot in the status bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveVisualState {
    /// Clean / saved to disk (green).
    Saved,
    /// Unsaved local edits pending debounce (amber).
    Dirty,
    /// Recovered from crash journal, not yet confirmed (orange).
    Recovered,
    /// Disk conflict detected (orange-red).
    Conflict,
    /// Read-only file or save error (red).
    ErrorOrReadOnly,
}

/// Active IME composition state (for CJK / dead-key input).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImeComposition {
    /// Byte offset where the preedit string starts.
    pub range_start: usize,
    /// Current uncommitted preedit text.
    pub preedit: String,
}

/// Reversible text edit transaction.
#[derive(Debug, Clone)]
pub struct EditTransaction {
    /// Byte range replaced in the previous document state.
    pub start: usize,
    /// Text removed.
    pub deleted: String,
    /// Text inserted.
    pub inserted: String,
    /// Cursor before edit.
    pub cursor_before: CursorPosition,
    /// Cursor after edit.
    pub cursor_after: CursorPosition,
    /// Timestamp of edit for 500 ms batch coalescing.
    pub at: Instant,
}

/// Full state for one open document editor.
pub struct EditorState {
    /// Document source rope (single source of truth).
    pub rope: Rope,
    /// Parsed AST snapshot.
    pub parsed: ParsedDocument,
    /// Virtual-scroll layout blocks.
    pub layout: Vec<LayoutBlock>,
    /// Current editing mode (`Wysiwyg`, `Source`, `Reading`).
    pub mode: EditorMode,
    /// Cursor / selection byte offsets.
    pub cursor: CursorPosition,
    /// Scroll anchor.
    pub scroll: ScrollPosition,
    /// Top-level block index currently in active source-edit mode (WYSIWYG hybrid).
    pub active_block: Option<usize>,
    /// Optional IME preedit composition.
    pub ime: Option<ImeComposition>,
    /// Undo stack.
    undo_stack: Vec<EditTransaction>,
    /// Redo stack.
    redo_stack: Vec<EditTransaction>,
    /// Autosave & conflict coordinator.
    pub save: SaveCoordinator,
    /// Current visual save dot state.
    pub save_state: SaveVisualState,
    /// Optional conflict or error message.
    pub status_message: Option<String>,
    /// Whether split preview pane is open.
    pub preview_open: bool,
    /// Optional lightbox diagram/image source currently zoomed.
    pub lightbox_target: Option<String>,
}

impl EditorState {
    /// Open a document from disk, checking for crash-recovery journals.
    pub fn open(
        origin: DocumentOrigin,
        abs_path: PathBuf,
        recovery_dir: PathBuf,
        debounce_ms: u64,
        theme: &Theme,
        content_width: f32,
    ) -> hatsune_core::Result<Self> {
        let (mut save, disk_bytes) = SaveCoordinator::from_disk(
            origin.clone(),
            abs_path.clone(),
            recovery_dir.clone(),
            debounce_ms,
        )?;

        let (text, save_state, status_message) = if let Some(rec) =
            hatsune_core::autosave::check_recovery(&recovery_dir, &origin, &abs_path)
        {
            save.mark_dirty(Instant::now());
            (
                String::from_utf8_lossy(&rec.content).into_owned(),
                SaveVisualState::Recovered,
                Some("Recovered unsaved changes from crash journal".to_string()),
            )
        } else {
            let state = if save.read_only {
                SaveVisualState::ErrorOrReadOnly
            } else {
                SaveVisualState::Saved
            };
            (
                String::from_utf8_lossy(&disk_bytes).into_owned(),
                state,
                None,
            )
        };

        let parsed = parse(&text);
        let layout = layout_document(&parsed, theme, content_width);
        let rope = Rope::from_str(&text);

        Ok(Self {
            rope,
            parsed,
            layout,
            mode: EditorMode::Wysiwyg,
            cursor: CursorPosition::default(),
            scroll: ScrollPosition::default(),
            active_block: None,
            ime: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            save,
            save_state,
            status_message,
            preview_open: false,
            lightbox_target: None,
        })
    }

    /// Return the full document text as a `String` (exact byte-for-byte source).
    pub fn text(&self) -> String {
        self.rope.to_string()
    }

    /// Document word/element statistics.
    pub fn stats(&self) -> DocumentStats {
        let s = self.text();
        self.parsed.stats(&s)
    }

    /// Update active block index based on current cursor byte offset.
    pub fn sync_active_block(&mut self) {
        let pos = self.cursor.head;
        self.active_block = self
            .parsed
            .blocks
            .iter()
            .position(|b| pos >= b.span.start && pos <= b.span.end);
    }

    /// Replace a byte range with `inserted`, updating undo stack, AST, layout, and dirty revision.
    pub fn replace_range(
        &mut self,
        range: Range<usize>,
        inserted: &str,
        theme: &Theme,
        content_width: f32,
    ) -> bool {
        if self.save.read_only {
            self.save_state = SaveVisualState::ErrorOrReadOnly;
            self.status_message = Some("File is read-only".to_string());
            return false;
        }
        let total = self.rope.len_bytes();
        let start = range.start.min(total);
        let end = range.end.min(total).max(start);

        let start_char = self.rope.byte_to_char(start);
        let end_char = self.rope.byte_to_char(end);
        let deleted = self.rope.slice(start_char..end_char).to_string();

        let cursor_before = self.cursor;
        self.rope.remove(start_char..end_char);
        self.rope.insert(start_char, inserted);

        let new_head = start + inserted.len();
        self.cursor = CursorPosition {
            anchor: new_head,
            head: new_head,
        };

        let now = Instant::now();
        let tx = EditTransaction {
            start,
            deleted,
            inserted: inserted.to_string(),
            cursor_before,
            cursor_after: self.cursor,
            at: now,
        };

        // Coalesce rapid single-block typing within 500 ms into one Undo step.
        if let Some(last) = self.undo_stack.last_mut()
            && now.saturating_duration_since(last.at) <= UNDO_COALESCE_WINDOW
            && tx.deleted.is_empty()
            && last.deleted.is_empty()
            && tx.start == last.start + last.inserted.len()
        {
            last.inserted.push_str(&tx.inserted);
            last.cursor_after = tx.cursor_after;
            last.at = now;
        } else {
            self.undo_stack.push(tx);
        }
        self.redo_stack.clear();

        self.save.mark_dirty(now);
        self.save_state = SaveVisualState::Dirty;
        self.reparse_and_layout(start..new_head, theme, content_width);
        self.sync_active_block();
        true
    }

    /// Insert text at the current cursor (replacing any active selection), with Typora input rules.
    pub fn insert_text(&mut self, text: &str, theme: &Theme, content_width: f32) -> bool {
        let lo = self.cursor.anchor.min(self.cursor.head);
        let hi = self.cursor.anchor.max(self.cursor.head);

        // Typora input rule: typing Enter right after `$$` auto-completes a math block.
        if text == "\n" && lo == hi && self.current_line_before_cursor() == "$$" {
            return self.replace_range(lo..hi, "\n\n$$", theme, content_width);
        }
        // Typora input rule: typing Enter inside a bullet/task list auto-continues the list.
        if text == "\n" && lo == hi {
            let line = self.current_line_before_cursor();
            if let Some(prefix) = list_continuation_prefix(&line) {
                return self.replace_range(lo..hi, &format!("\n{prefix}"), theme, content_width);
            }
        }
        self.replace_range(lo..hi, text, theme, content_width)
    }

    /// Update IME preedit composition without committing it to the undo stack.
    pub fn set_ime_preedit(&mut self, preedit: String) {
        if preedit.is_empty() {
            self.ime = None;
        } else {
            let start = self.cursor.anchor.min(self.cursor.head);
            self.ime = Some(ImeComposition {
                range_start: start,
                preedit,
            });
        }
    }

    /// Commit IME composed text into the document buffer.
    pub fn commit_ime(&mut self, committed: &str, theme: &Theme, content_width: f32) -> bool {
        self.ime = None;
        self.insert_text(committed, theme, content_width)
    }

    /// Undo the last edit transaction (persisting does not clear undo stack).
    pub fn undo(&mut self, theme: &Theme, content_width: f32) -> bool {
        let Some(tx) = self.undo_stack.pop() else {
            return false;
        };
        let end = (tx.start + tx.inserted.len()).min(self.rope.len_bytes());
        let start_char = self.rope.byte_to_char(tx.start.min(self.rope.len_bytes()));
        let end_char = self.rope.byte_to_char(end);
        self.rope.remove(start_char..end_char);
        self.rope.insert(start_char, &tx.deleted);
        self.cursor = tx.cursor_before;
        self.redo_stack.push(tx);

        self.save.mark_dirty(Instant::now());
        self.save_state = SaveVisualState::Dirty;
        self.reparse_and_layout(0..self.rope.len_bytes(), theme, content_width);
        self.sync_active_block();
        true
    }

    /// Redo the last undone transaction.
    pub fn redo(&mut self, theme: &Theme, content_width: f32) -> bool {
        let Some(tx) = self.redo_stack.pop() else {
            return false;
        };
        let end = (tx.start + tx.deleted.len()).min(self.rope.len_bytes());
        let start_char = self.rope.byte_to_char(tx.start.min(self.rope.len_bytes()));
        let end_char = self.rope.byte_to_char(end);
        self.rope.remove(start_char..end_char);
        self.rope.insert(start_char, &tx.inserted);
        self.cursor = tx.cursor_after;
        self.undo_stack.push(tx);

        self.save.mark_dirty(Instant::now());
        self.save_state = SaveVisualState::Dirty;
        self.reparse_and_layout(0..self.rope.len_bytes(), theme, content_width);
        self.sync_active_block();
        true
    }

    /// Toggle a GFM task list checkbox (`- [ ]` <-> `- [x]`) at `block_index`, `item_index`.
    pub fn toggle_task_item(
        &mut self,
        block_index: usize,
        item_index: usize,
        theme: &Theme,
        content_width: f32,
    ) -> bool {
        let Some(block) = self.parsed.blocks.get(block_index) else {
            return false;
        };
        let BlockKind::List { items, .. } = &block.kind else {
            return false;
        };
        let Some(item) = items.get(item_index) else {
            return false;
        };
        let Some(checked) = item.task else {
            return false;
        };
        let full = self.text();
        let slice = &full[item.span.start.min(full.len())..item.span.end.min(full.len())];
        let (needle, replacement) = if checked {
            ("[x]", "[ ]")
        } else {
            ("[ ]", "[x]")
        };
        let Some(rel_idx) = slice.find(needle).or_else(|| slice.find("[X]")) else {
            return false;
        };
        let abs_start = item.span.start + rel_idx;
        self.replace_range(abs_start..abs_start + 3, replacement, theme, content_width)
    }

    /// Append a blank row to a Markdown table block.
    pub fn table_add_row(&mut self, block_index: usize, theme: &Theme, content_width: f32) -> bool {
        let Some(block) = self.parsed.blocks.get(block_index) else {
            return false;
        };
        let BlockKind::Table { alignments, .. } = &block.kind else {
            return false;
        };
        let cols = alignments.len().max(1);
        let mut new_row = String::from("\n|");
        for _ in 0..cols {
            new_row.push_str("   |");
        }
        let end = block.span.end;
        self.replace_range(end..end, &new_row, theme, content_width)
    }

    /// Append a column to a Markdown table block.
    pub fn table_add_column(
        &mut self,
        block_index: usize,
        theme: &Theme,
        content_width: f32,
    ) -> bool {
        let Some(block) = self.parsed.blocks.get(block_index) else {
            return false;
        };
        if !matches!(block.kind, BlockKind::Table { .. }) {
            return false;
        }
        let span = block.span.clone();
        let full = self.text();
        let raw = &full[span.start.min(full.len())..span.end.min(full.len())];
        let mut rebuilt = Vec::new();
        for (i, line) in raw.lines().enumerate() {
            let trimmed = line.trim_end();
            let suffix = if i == 1 { " --- |" } else { "   |" };
            if trimmed.ends_with('|') {
                rebuilt.push(format!("{trimmed}{suffix}"));
            } else {
                rebuilt.push(format!("{trimmed} |{suffix}"));
            }
        }
        let replacement = rebuilt.join("\n");
        self.replace_range(span, &replacement, theme, content_width)
    }

    /// Scroll to a heading by its anchor slug (`#slug`), returning the target block index if found.
    pub fn jump_to_slug(&mut self, slug: &str) -> Option<usize> {
        let target = slug.trim_start_matches('#');
        let heading = self.parsed.outline.iter().find(|h| h.slug == target)?;
        self.scroll = ScrollPosition {
            block: heading.block_index,
            offset: 0.0,
        };
        self.cursor = CursorPosition {
            anchor: heading.span.start,
            head: heading.span.start,
        };
        self.active_block = Some(heading.block_index);
        Some(heading.block_index)
    }

    /// Compute the visible block range for virtual scrolling (±2 screens overscan).
    pub fn visible_blocks(&self, scroll_y: f32, viewport_height: f32) -> Range<usize> {
        visible_block_range(&self.layout, scroll_y, viewport_height, 2.0)
    }

    /// Flush unsaved changes to disk immediately (e.g. on blur, tab switch, or close).
    pub fn flush_save(&mut self) -> hatsune_core::Result<SaveOutcome> {
        let bytes = self.text().into_bytes();
        let outcome = self.save.save(&bytes)?;
        match &outcome {
            SaveOutcome::Saved | SaveOutcome::Unchanged => {
                self.save_state = SaveVisualState::Saved;
                self.status_message = None;
            }
            SaveOutcome::Conflict { .. } => {
                self.save_state = SaveVisualState::Conflict;
                self.status_message =
                    Some("File changed on disk. Choose Keep Mine or Load Disk.".to_string());
            }
            SaveOutcome::ReadOnly => {
                self.save_state = SaveVisualState::ErrorOrReadOnly;
                self.status_message = Some("File is read-only".to_string());
            }
        }
        Ok(outcome)
    }

    /// Periodic tick: runs debounced autosave (250 ms) or writes crash-recovery journal (>500 ms).
    pub fn tick_autosave(&mut self, now: Instant) -> hatsune_core::Result<Option<SaveOutcome>> {
        if self.save.should_autosave(now) {
            let outcome = self.flush_save()?;
            return Ok(Some(outcome));
        }
        if self.save.should_write_recovery(now) {
            let bytes = self.text().into_bytes();
            let _ = self.save.write_recovery(&bytes);
        }
        Ok(None)
    }

    /// Reload content from disk (used when external watcher notifies a clean file changed
    /// or user selects "Load Disk" on a conflict).
    pub fn reload_from_disk(
        &mut self,
        theme: &Theme,
        content_width: f32,
    ) -> hatsune_core::Result<()> {
        let bytes = self.save.reload_from_disk()?;
        let text = String::from_utf8_lossy(&bytes).into_owned();
        self.rope = Rope::from_str(&text);
        self.parsed = parse(&text);
        self.layout = layout_document(&self.parsed, theme, content_width);
        self.save_state = if self.save.read_only {
            SaveVisualState::ErrorOrReadOnly
        } else {
            SaveVisualState::Saved
        };
        self.status_message = None;
        Ok(())
    }

    fn reparse_and_layout(&mut self, edited: Range<usize>, theme: &Theme, content_width: f32) {
        let full = self.text();
        self.parsed = parse_incremental(&self.parsed, &full, edited);
        self.layout = layout_document(&self.parsed, theme, content_width);
    }

    fn current_line_before_cursor(&self) -> String {
        let byte_pos = self.cursor.head.min(self.rope.len_bytes());
        let char_pos = self.rope.byte_to_char(byte_pos);
        let line_idx = self.rope.char_to_line(char_pos);
        let line_start = self.rope.line_to_char(line_idx);
        self.rope.slice(line_start..char_pos).to_string()
    }
}

fn list_continuation_prefix(line: &str) -> Option<String> {
    let indent_len = line.len() - line.trim_start().len();
    let indent = &line[..indent_len];
    let rest = &line[indent_len..];
    if rest.starts_with("- [ ] ") || rest.starts_with("- [x] ") || rest.starts_with("- [X] ") {
        if rest.len() > 6 {
            return Some(format!("{indent}- [ ] "));
        }
    } else if let Some(after) = rest.strip_prefix("- ") {
        if !after.is_empty() {
            return Some(format!("{indent}- "));
        }
    } else if let Some(after) = rest.strip_prefix("* ")
        && !after.is_empty()
    {
        return Some(format!("{indent}* "));
    }
    None
}
