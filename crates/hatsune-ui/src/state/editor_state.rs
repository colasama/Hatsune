//! Document buffer (`ropey`), transactional undo/redo, IME composition, and autosave.
//!
//! Editing commands built on top of it live in [`super::commands`].

use hatsune_core::{
    CursorPosition, DocumentOrigin, EditorMode, SaveCoordinator, SaveOutcome, ScrollPosition,
};
use hatsune_markdown::{
    BlockKind, DocumentStats, LinkRefs, ParsedDocument, collect_link_refs, parse, parse_incremental,
};
use ropey::Rope;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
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

/// Active IME composition. The preedit text already sits in the buffer (so it lays out like
/// normal text) but is not saved and forms a single undo step once committed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImeComposition {
    /// Byte offset where the preedit string starts.
    pub range_start: usize,
    /// Current uncommitted preedit text.
    pub preedit: String,
}

impl ImeComposition {
    /// Byte range of the preedit text in the document.
    pub fn range(&self) -> Range<usize> {
        self.range_start..self.range_start + self.preedit.len()
    }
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
    /// Contiguous copy of the rope, refreshed on every edit.
    source: Arc<str>,
    /// Byte offset of each line start.
    line_starts: Vec<usize>,
    /// Bumped whenever `source` changes.
    pub revision: u64,
    /// Parsed AST snapshot.
    pub parsed: ParsedDocument,
    /// Link reference definitions.
    pub refs: LinkRefs,
    /// Word and element counts.
    stats: DocumentStats,
    /// Current editing mode (`Wysiwyg`, `Source`, `Reading`).
    pub mode: EditorMode,
    /// Cursor / selection byte offsets.
    pub cursor: CursorPosition,
    /// Scroll anchor.
    pub scroll: ScrollPosition,
    /// Top-level block containing the caret.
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
}

impl EditorState {
    /// Open a document from disk, checking for crash-recovery journals.
    pub fn open(
        origin: DocumentOrigin,
        abs_path: PathBuf,
        recovery_dir: PathBuf,
        debounce_ms: u64,
    ) -> hatsune_core::Result<Self> {
        let (mut save, disk_bytes) = SaveCoordinator::from_disk(
            origin.clone(),
            abs_path.clone(),
            recovery_dir.clone(),
            debounce_ms,
        )?;

        let recovered = hatsune_core::autosave::check_recovery(&recovery_dir, &origin, &abs_path);
        let (text, save_state, status_message) = if let Some(rec) = recovered {
            save.mark_dirty(Instant::now());
            (
                String::from_utf8_lossy(&rec.content).into_owned(),
                SaveVisualState::Recovered,
                Some("已恢复未保存的修改".to_string()),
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

        let mut this = Self {
            rope: Rope::from_str(&text),
            source: Arc::from(""),
            line_starts: vec![0],
            revision: 0,
            parsed: parse(""),
            refs: LinkRefs::new(),
            stats: DocumentStats::default(),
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
        };
        this.refresh(0..text.len());
        Ok(this)
    }

    /// Return the full document text as a `String` (exact byte-for-byte source).
    pub fn text(&self) -> String {
        self.source.to_string()
    }

    /// Borrow the document text.
    pub fn source(&self) -> &Arc<str> {
        &self.source
    }

    /// Document word/element statistics.
    pub fn stats(&self) -> &DocumentStats {
        &self.stats
    }

    /// Byte offsets of every line start.
    pub fn line_starts(&self) -> &[usize] {
        &self.line_starts
    }

    /// Line index containing `offset`.
    pub fn line_of(&self, offset: usize) -> usize {
        self.line_starts.partition_point(|s| *s <= offset) - 1
    }

    /// Byte range of a line without its newline.
    pub fn line_range(&self, line: usize) -> Range<usize> {
        let start = self.line_starts[line];
        let end = match self.line_starts.get(line + 1) {
            Some(next) => next - 1,
            None => self.source.len(),
        };
        start..end
    }

    /// Ordered selection range.
    pub fn selection(&self) -> Range<usize> {
        self.cursor.anchor.min(self.cursor.head)..self.cursor.anchor.max(self.cursor.head)
    }

    /// Selected text (empty when the caret is collapsed).
    pub fn selected_text(&self) -> &str {
        &self.source[self.selection()]
    }

    /// Whether edits are currently refused.
    pub fn is_locked(&self) -> bool {
        self.save.read_only || self.mode == EditorMode::Reading
    }

    /// Set anchor and head, clamped to character boundaries.
    pub fn set_cursor(&mut self, anchor: usize, head: usize) {
        self.cursor = CursorPosition {
            anchor: self.clamp(anchor),
            head: self.clamp(head),
        };
        self.sync_active_block();
    }

    fn clamp(&self, offset: usize) -> usize {
        let mut o = offset.min(self.source.len());
        while !self.source.is_char_boundary(o) {
            o -= 1;
        }
        o
    }

    /// Clamp a restored cursor to the current text and refresh the active block.
    pub fn sync_active_block(&mut self) {
        self.cursor.anchor = self.clamp(self.cursor.anchor);
        self.cursor.head = self.clamp(self.cursor.head);
        self.active_block = self.block_at(self.cursor.head);
    }

    /// Index of the top-level block containing `pos`.
    pub fn block_at(&self, pos: usize) -> Option<usize> {
        let i = self.parsed.blocks.partition_point(|b| b.span.end < pos);
        self.parsed
            .blocks
            .get(i)
            .filter(|b| pos >= b.span.start)
            .map(|_| i)
    }

    /// Replace a byte range with `inserted`, leaving the caret after it.
    pub fn replace_range(&mut self, range: Range<usize>, inserted: &str) -> bool {
        let caret = inserted.len();
        self.edit(range, inserted, caret..caret)
    }

    /// Replace `range` with `inserted` as one undo step. `select` is the resulting selection
    /// relative to the start of the inserted text.
    pub fn edit(&mut self, range: Range<usize>, inserted: &str, select: Range<usize>) -> bool {
        if self.save.read_only {
            self.save_state = SaveVisualState::ErrorOrReadOnly;
            self.status_message = Some("文件为只读".to_string());
            return false;
        }
        self.ime = None;
        let start = self.clamp(range.start);
        let end = self.clamp(range.end).max(start);
        let deleted = self.source[start..end].to_string();
        let cursor_before = self.cursor;
        self.splice(start..end, inserted);
        self.set_cursor(start + select.start, start + select.end);

        let now = Instant::now();
        self.push_undo(EditTransaction {
            start,
            deleted,
            inserted: inserted.to_string(),
            cursor_before,
            cursor_after: self.cursor,
            at: now,
        });
        self.touch(now);
        true
    }

    fn push_undo(&mut self, tx: EditTransaction) {
        self.redo_stack.clear();
        if let Some(last) = self.undo_stack.last_mut()
            && tx.at.saturating_duration_since(last.at) <= UNDO_COALESCE_WINDOW
            && last.cursor_after == tx.cursor_before
        {
            let typing = tx.deleted.is_empty()
                && last.deleted.is_empty()
                && tx.start == last.start + last.inserted.len()
                && !tx.inserted.contains('\n');
            let erasing = tx.inserted.is_empty()
                && last.inserted.is_empty()
                && tx.start + tx.deleted.len() == last.start
                && !tx.deleted.contains('\n');
            if typing {
                last.inserted.push_str(&tx.inserted);
            } else if erasing {
                last.deleted.insert_str(0, &tx.deleted);
                last.start = tx.start;
            }
            if typing || erasing {
                last.cursor_after = tx.cursor_after;
                last.at = tx.at;
                return;
            }
        }
        self.undo_stack.push(tx);
    }

    fn touch(&mut self, now: Instant) {
        self.save.mark_dirty(now);
        if self.save_state != SaveVisualState::Conflict {
            self.save_state = SaveVisualState::Dirty;
        }
    }

    fn splice(&mut self, range: Range<usize>, inserted: &str) {
        let start_char = self.rope.byte_to_char(range.start);
        let end_char = self.rope.byte_to_char(range.end);
        self.rope.remove(start_char..end_char);
        self.rope.insert(start_char, inserted);
        self.refresh(range.start..range.start + inserted.len());
    }

    fn refresh(&mut self, edited: Range<usize>) {
        let text = self.rope.to_string();
        self.line_starts.clear();
        self.line_starts.push(0);
        self.line_starts
            .extend(text.match_indices('\n').map(|(i, _)| i + 1));
        self.parsed = parse_incremental(&self.parsed, &text, edited);
        self.refs = collect_link_refs(&text);
        self.stats = self.parsed.stats(&text);
        self.source = Arc::from(text);
        self.revision += 1;
    }

    /// Update the IME preedit. `replace` overrides the range the composition starts from
    /// (defaults to the current selection); `select` is the caret inside the preedit.
    pub fn set_ime_preedit(
        &mut self,
        preedit: &str,
        replace: Option<Range<usize>>,
        select: Option<Range<usize>>,
    ) {
        if self.is_locked() {
            return;
        }
        let now = Instant::now();
        let range = match &self.ime {
            Some(ime) => ime.range(),
            None if preedit.is_empty() => return,
            None => {
                let range = replace.unwrap_or_else(|| self.selection());
                let range = self.clamp(range.start)..self.clamp(range.end);
                self.redo_stack.clear();
                self.undo_stack.push(EditTransaction {
                    start: range.start,
                    deleted: self.source[range.clone()].to_string(),
                    inserted: String::new(),
                    cursor_before: self.cursor,
                    cursor_after: self.cursor,
                    at: now,
                });
                range
            }
        };
        let start = range.start;
        self.splice(range, preedit);
        let select = select.unwrap_or(preedit.len()..preedit.len());
        self.set_cursor(start + select.start, start + select.end);
        self.ime = (!preedit.is_empty()).then(|| ImeComposition {
            range_start: start,
            preedit: preedit.to_string(),
        });
        if let Some(tx) = self.undo_stack.last_mut() {
            tx.inserted = preedit.to_string();
            tx.cursor_after = self.cursor;
            tx.at = now;
            if tx.inserted.is_empty() && tx.deleted.is_empty() {
                self.undo_stack.pop();
            }
        }
        self.touch(now);
    }

    /// Replace the preedit (or selection) with the committed text.
    pub fn commit_ime(&mut self, committed: &str) -> bool {
        if self.ime.is_none() {
            return self.insert_text(committed);
        }
        self.set_ime_preedit(committed, None, None);
        self.finish_ime();
        true
    }

    /// Accept the current preedit text as typed.
    pub fn finish_ime(&mut self) {
        if self.ime.take().is_some()
            && let Some(tx) = self.undo_stack.pop()
        {
            self.push_undo(tx);
        }
    }

    /// Undo the last edit transaction (persisting does not clear undo stack).
    pub fn undo(&mut self) -> bool {
        self.finish_ime();
        let Some(tx) = self.undo_stack.pop() else {
            return false;
        };
        self.splice(tx.start..tx.start + tx.inserted.len(), &tx.deleted);
        self.set_cursor(tx.cursor_before.anchor, tx.cursor_before.head);
        self.redo_stack.push(tx);
        self.touch(Instant::now());
        true
    }

    /// Redo the last undone transaction.
    pub fn redo(&mut self) -> bool {
        let Some(tx) = self.redo_stack.pop() else {
            return false;
        };
        self.splice(tx.start..tx.start + tx.deleted.len(), &tx.inserted);
        self.set_cursor(tx.cursor_after.anchor, tx.cursor_after.head);
        self.undo_stack.push(tx);
        self.touch(Instant::now());
        true
    }

    /// Toggle a GFM task list checkbox (`- [ ]` <-> `- [x]`) at `block_index`, `item_index`.
    pub fn toggle_task_item(&mut self, block_index: usize, item_index: usize) -> bool {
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
        let full = self.source.clone();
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
        self.replace_range(abs_start..abs_start + 3, replacement)
    }

    /// Append a blank row to a Markdown table block.
    pub fn table_add_row(&mut self, block_index: usize) -> bool {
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
        self.replace_range(end..end, &new_row)
    }

    /// Append a column to a Markdown table block.
    pub fn table_add_column(&mut self, block_index: usize) -> bool {
        let Some(block) = self.parsed.blocks.get(block_index) else {
            return false;
        };
        if !matches!(block.kind, BlockKind::Table { .. }) {
            return false;
        }
        let span = block.span.clone();
        let full = self.source.clone();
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
        self.replace_range(span, &replacement)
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

    /// Flush unsaved changes to disk immediately (e.g. on blur, tab switch, or close).
    pub fn flush_save(&mut self) -> hatsune_core::Result<SaveOutcome> {
        self.finish_ime();
        let source = self.source.clone();
        let outcome = self.save.save(source.as_bytes())?;
        match &outcome {
            SaveOutcome::Saved | SaveOutcome::Unchanged => {
                self.save_state = SaveVisualState::Saved;
                self.status_message = None;
            }
            SaveOutcome::Conflict { .. } => {
                // Journal the edits so closing the tab mid-conflict cannot lose them.
                let _ = self.save.write_recovery(source.as_bytes());
                self.save_state = SaveVisualState::Conflict;
                self.status_message = Some("磁盘上的文件已被修改".to_string());
            }
            SaveOutcome::ReadOnly => {
                self.save_state = SaveVisualState::ErrorOrReadOnly;
                self.status_message = Some("文件为只读".to_string());
            }
        }
        Ok(outcome)
    }

    /// Periodic tick: runs debounced autosave (250 ms) or writes crash-recovery journal (>500 ms).
    pub fn tick_autosave(&mut self, now: Instant) -> hatsune_core::Result<Option<SaveOutcome>> {
        // Never persist half-composed input, and leave conflicts for the user to resolve.
        if self.ime.is_some() {
            return Ok(None);
        }
        if self.save_state != SaveVisualState::Conflict && self.save.should_autosave(now) {
            let outcome = self.flush_save()?;
            return Ok(Some(outcome));
        }
        if self.save.should_write_recovery(now) {
            let _ = self.save.write_recovery(self.source.as_bytes());
        }
        Ok(None)
    }

    /// Resolve a conflict by overwriting the file on disk.
    pub fn keep_mine(&mut self) -> hatsune_core::Result<()> {
        let source = self.source.clone();
        self.save.force_save(source.as_bytes())?;
        self.save_state = SaveVisualState::Saved;
        self.status_message = None;
        Ok(())
    }

    /// Reload content from disk (used when external watcher notifies a clean file changed
    /// or user selects "Load Disk" on a conflict).
    pub fn reload_from_disk(&mut self) -> hatsune_core::Result<()> {
        let bytes = self.save.reload_from_disk()?;
        let text = String::from_utf8_lossy(&bytes);
        self.ime = None;
        if *text != *self.source {
            // Replace only the part that differs so the caret stays put and undo still works.
            let (old, new) = (self.source.clone(), text.as_ref());
            let mut head = common_prefix(old.as_bytes(), new.as_bytes());
            while !old.is_char_boundary(head) || !new.is_char_boundary(head) {
                head -= 1;
            }
            let mut tail = old.as_bytes()[head..]
                .iter()
                .rev()
                .zip(new.as_bytes()[head..].iter().rev())
                .take_while(|(a, b)| a == b)
                .count();
            while !old.is_char_boundary(old.len() - tail) || !new.is_char_boundary(new.len() - tail)
            {
                tail -= 1;
            }
            let removed = head..old.len() - tail;
            let inserted = &new[head..new.len() - tail];
            let before = self.cursor;
            let shift = |p: usize| {
                if p <= removed.start {
                    p
                } else if p >= removed.end {
                    p - removed.len() + inserted.len()
                } else {
                    removed.start
                }
            };
            self.splice(removed.clone(), inserted);
            self.set_cursor(shift(before.anchor), shift(before.head));
            self.redo_stack.clear();
            self.undo_stack.push(EditTransaction {
                start: removed.start,
                deleted: old[removed].to_string(),
                inserted: inserted.to_string(),
                cursor_before: before,
                cursor_after: self.cursor,
                at: Instant::now() - UNDO_COALESCE_WINDOW * 2,
            });
        }
        self.save_state = if self.save.read_only {
            SaveVisualState::ErrorOrReadOnly
        } else {
            SaveVisualState::Saved
        };
        self.status_message = None;
        Ok(())
    }
}

fn common_prefix(a: &[u8], b: &[u8]) -> usize {
    a.iter().zip(b).take_while(|(x, y)| x == y).count()
}
