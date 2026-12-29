//! Editing commands: caret motions, input rules, inline formatting, lists, and tables.

use crate::state::editor_state::EditorState;
use crate::state::lines::{
    LinePrefix, Marker, heading_prefix, next_grapheme, next_word, prev_grapheme, prev_word,
    row_cells, word_at,
};
use hatsune_core::EditorMode;
use hatsune_markdown::{Block, BlockKind, SegmentKind, scan_inline};
use serde::{Deserialize, Serialize};
use std::ops::Range;

/// Caret motion that does not depend on visual layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Motion {
    /// One grapheme left.
    Left,
    /// One grapheme right.
    Right,
    /// Start of the previous word.
    WordLeft,
    /// End of the next word.
    WordRight,
    /// Start of the document.
    DocStart,
    /// End of the document.
    DocEnd,
}

/// Inline formatting toggles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InlineFormat {
    /// `**bold**`
    Bold,
    /// `*italic*`
    Italic,
    /// `` `code` ``
    Code,
    /// `~~strike~~`
    Strike,
    /// `==highlight==`
    Highlight,
    /// `$math$`
    Math,
}

impl InlineFormat {
    fn delimiter(self) -> &'static str {
        match self {
            Self::Bold => "**",
            Self::Italic => "*",
            Self::Code => "`",
            Self::Strike => "~~",
            Self::Highlight => "==",
            Self::Math => "$",
        }
    }
}

/// Line-level block formatting toggles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockFormat {
    /// Heading of the given level; `0` is a plain paragraph.
    Heading(u8),
    /// `- item`
    Bullet,
    /// `1. item`
    Ordered,
    /// `- [ ] item`
    Task,
    /// `> quote`
    Quote,
}

/// Cells of the table under the caret.
#[derive(Debug, Clone)]
pub struct TableCells {
    /// Whole table span.
    pub span: Range<usize>,
    /// Header and body rows; the delimiter row is omitted.
    pub rows: Vec<Vec<Range<usize>>>,
}

impl TableCells {
    /// Row and column whose cell contains `offset`.
    pub fn position(&self, offset: usize) -> Option<(usize, usize)> {
        self.rows.iter().enumerate().find_map(|(r, row)| {
            row.iter()
                .position(|c| c.start <= offset && offset <= c.end)
                .map(|c| (r, c))
        })
    }

    fn flat(&self) -> impl DoubleEndedIterator<Item = &Range<usize>> {
        self.rows.iter().flatten()
    }
}

impl EditorState {
    fn line_text(&self, line: usize) -> &str {
        &self.source()[self.line_range(line)]
    }

    /// Whether `line` is literal text (code, math, front matter, HTML) where Markdown
    /// structure does not apply.
    pub fn is_raw_line(&self, line: usize) -> bool {
        fn raw_in(blocks: &[Block], line: usize) -> bool {
            blocks
                .iter()
                .filter(|b| b.line_range.contains(&line))
                .any(|b| match &b.kind {
                    BlockKind::CodeBlock { .. }
                    | BlockKind::MathBlock { .. }
                    | BlockKind::Diagram { .. }
                    | BlockKind::FrontMatter { .. }
                    | BlockKind::HtmlBlock { .. } => true,
                    BlockKind::List { items, .. } => items.iter().any(|i| raw_in(&i.blocks, line)),
                    _ => raw_in(&b.children, line),
                })
        }
        let blocks = &self.parsed.blocks;
        let from = blocks.partition_point(|b| b.line_range.end <= line);
        let to = blocks.partition_point(|b| b.line_range.start <= line);
        from < to && raw_in(&blocks[from..to], line)
    }

    /// Structural prefix of `line`, or an empty one for raw lines.
    pub fn prefix_of(&self, line: usize) -> LinePrefix {
        if self.is_raw_line(line) {
            return LinePrefix::default();
        }
        let text = self.line_text(line);
        let mut prefix = LinePrefix::parse(text);
        // Continuation lines of a list item are indented by layout, not by visible spaces.
        let body = text[prefix.len..].trim_start_matches(' ');
        let spaces = text.len() - prefix.len - body.len();
        if prefix.marker.is_none() && spaces > 0 && !body.is_empty() && self.in_list(line) {
            prefix.indent = spaces;
            prefix.len += spaces;
        }
        prefix
    }

    fn in_list(&self, line: usize) -> bool {
        let blocks = &self.parsed.blocks;
        let i = blocks.partition_point(|b| b.line_range.end <= line);
        blocks.get(i).is_some_and(|b| {
            b.line_range.contains(&line) && matches!(b.kind, BlockKind::List { .. })
        })
    }

    /// Prefix bytes that WYSIWYG mode draws as decoration instead of text.
    fn hidden_prefix(&self, line: usize) -> usize {
        if self.mode == EditorMode::Source {
            0
        } else {
            self.prefix_of(line).len
        }
    }

    /// Cells of the top-level table containing `offset`.
    pub fn table_at(&self, offset: usize) -> Option<TableCells> {
        let block = &self.parsed.blocks[self.block_at(offset)?];
        if !matches!(block.kind, BlockKind::Table { .. }) {
            return None;
        }
        Some(self.table_cells(block))
    }

    /// Cells of a table block.
    pub fn table_cells(&self, block: &Block) -> TableCells {
        let first = self.line_of(block.span.start);
        let last = self.line_of(block.span.end.max(block.span.start + 1) - 1);
        let rows = (first..=last)
            .filter(|l| *l != first + 1)
            .map(|l| {
                let start = self.line_range(l).start;
                row_cells(self.line_text(l))
                    .into_iter()
                    .map(|c| c.start + start..c.end + start)
                    .collect()
            })
            .collect();
        TableCells {
            span: block.span.clone(),
            rows,
        }
    }

    fn grid_at(&self, offset: usize) -> Option<TableCells> {
        (self.mode != EditorMode::Source)
            .then(|| self.table_at(offset))
            .flatten()
    }

    /// Move `offset` off bytes that have no caret position on screen.
    pub fn snap(&self, offset: usize, forward: bool) -> usize {
        if let Some(table) = self.grid_at(offset)
            && table.position(offset).is_none()
        {
            let hit = if forward {
                table.flat().find(|c| c.start >= offset).map(|c| c.start)
            } else {
                table.flat().rev().find(|c| c.end <= offset).map(|c| c.end)
            };
            return hit.unwrap_or(if forward {
                (table.span.end + 1).min(self.source().len())
            } else {
                table.span.start.saturating_sub(1)
            });
        }
        let line = self.line_of(offset);
        let start = self.line_range(line).start;
        let content = start + self.hidden_prefix(line);
        if offset >= content {
            offset
        } else if forward || line == 0 {
            content
        } else {
            start - 1
        }
    }

    /// Nearest valid caret position for a pointer or restored offset.
    pub fn snap_nearest(&self, offset: usize) -> usize {
        self.snap(offset, true)
    }

    /// Move the caret, extending the selection when `select` is set.
    pub fn move_caret(&mut self, motion: Motion, select: bool) {
        self.finish_ime();
        let sel = self.selection();
        let head = self.cursor.head;
        let target = match motion {
            Motion::Left if !select && !sel.is_empty() => sel.start,
            Motion::Right if !select && !sel.is_empty() => sel.end,
            _ => self.motion_target(head, motion),
        };
        self.set_cursor(if select { self.cursor.anchor } else { target }, target);
    }

    fn motion_target(&self, head: usize, motion: Motion) -> usize {
        let src = self.source();
        match motion {
            Motion::Left => self.snap(prev_grapheme(src, head), false),
            Motion::Right => self.snap(next_grapheme(src, head), true),
            Motion::WordLeft => {
                let line = self.line_range(self.line_of(head));
                let to = line.start + prev_word(&src[line.clone()], head - line.start);
                let to = if head == line.start {
                    line.start.saturating_sub(1)
                } else {
                    to
                };
                let snapped = self.snap(to, false);
                let content = line.start + self.hidden_prefix(self.line_of(head));
                // Stop at the start of the content before leaving the line.
                if snapped < line.start && head > content {
                    content
                } else {
                    snapped
                }
            }
            Motion::WordRight => {
                let line = self.line_range(self.line_of(head));
                let to = if head == line.end {
                    (line.end + 1).min(src.len())
                } else {
                    line.start + next_word(&src[line.clone()], head - line.start)
                };
                self.snap(to, true)
            }
            Motion::DocStart => self.snap(0, true),
            Motion::DocEnd => src.len(),
        }
    }

    /// Start of the logical line content (the heading marker counts as content).
    pub fn line_content_start(&self, offset: usize) -> usize {
        let line = self.line_of(offset);
        self.line_range(line).start + self.hidden_prefix(line)
    }

    /// Select the word at `offset`.
    pub fn select_word(&mut self, offset: usize) -> Range<usize> {
        let line = self.line_range(self.line_of(offset));
        let w = word_at(&self.source()[line.clone()], offset - line.start);
        let start = (line.start + w.start).max(self.line_content_start(offset));
        let r = start..(line.start + w.end).max(start);
        self.set_cursor(r.start, r.end);
        r
    }

    /// Select the visible content of the line (or table cell) at `offset`.
    pub fn select_line(&mut self, offset: usize) -> Range<usize> {
        let r = self
            .grid_at(offset)
            .and_then(|t| t.position(offset).map(|(r, c)| t.rows[r][c].clone()))
            .unwrap_or_else(|| {
                self.line_content_start(offset)..self.line_range(self.line_of(offset)).end
            });
        self.set_cursor(r.start, r.end);
        r
    }

    /// Select everything; inside a code block the first press selects only its body.
    pub fn select_all(&mut self) {
        self.finish_ime();
        let all = 0..self.source().len();
        let body = self
            .active_block
            .and_then(|i| self.fenced_body(&self.parsed.blocks[i]));
        let r = match body {
            Some(body) if self.selection() != body && !body.is_empty() => body,
            _ => all,
        };
        self.set_cursor(r.start, r.end);
    }

    /// Range between the fences of a fenced code block.
    pub fn fenced_body(&self, block: &Block) -> Option<Range<usize>> {
        if !matches!(block.kind, BlockKind::CodeBlock { fenced: true, .. }) {
            return None;
        }
        let first = self.line_of(block.span.start);
        let last = self.line_of(block.span.end.max(block.span.start + 1) - 1);
        let start = self.line_starts().get(first + 1).copied()?;
        let end = if last > first && is_fence(self.line_text(last)) {
            self.line_range(last).start - 1
        } else {
            self.line_range(last).end
        };
        (start <= end).then_some(start..end)
    }

    /// Delete the selection. Returns `false` when it was empty.
    pub fn delete_selection(&mut self) -> bool {
        let sel = self.selection();
        if sel.is_empty() {
            return false;
        }
        // Selecting across cells clears them instead of tearing the table apart.
        if let Some(table) = self.grid_at(sel.start)
            && let (Some(a), Some(b)) = (table.position(sel.start), table.position(sel.end))
            && a != b
        {
            let mut text = self.source()[sel.clone()].to_string();
            for c in table.flat().rev() {
                let (s, e) = (c.start.max(sel.start), c.end.min(sel.end));
                if s < e {
                    text.replace_range(s - sel.start..e - sel.start, "");
                }
            }
            return self.edit(sel, &text, 0..0);
        }
        self.replace_range(sel, "")
    }

    /// Backspace.
    pub fn backspace(&mut self) -> bool {
        self.finish_ime();
        if self.delete_selection() {
            return true;
        }
        let head = self.cursor.head;
        if let Some(table) = self.grid_at(head)
            && let Some((r, c)) = table.position(head)
            && head == table.rows[r][c].start
        {
            return false;
        }
        let line = self.line_of(head);
        let range = self.line_range(line);
        let text = self.line_text(line).to_string();
        let prefix = self.prefix_of(line);
        if self.mode != EditorMode::Source && prefix.len > 0 && head == range.start + prefix.len {
            return self.strip_prefix(line, &prefix);
        }
        if let Some((_, len)) = heading_prefix(&text)
            && head == range.start + len
            && !self.is_raw_line(line)
        {
            return self.replace_range(range.start..head, "");
        }
        if head == 0 {
            return false;
        }
        let src = self.source();
        let prev = prev_grapheme(src, head);
        let before = &src[prev..head];
        let after = src[head..].chars().next();
        let paired = matches!(
            (before, after),
            ("(", Some(')')) | ("[", Some(']')) | ("{", Some('}')) | ("`", Some('`'))
        );
        let end = head + usize::from(paired);
        self.replace_range(prev..end, "")
    }

    /// Remove one level of list or quote structure from the start of `line`.
    fn strip_prefix(&mut self, line: usize, prefix: &LinePrefix) -> bool {
        let start = self.line_range(line).start;
        if prefix.marker.is_some() {
            if prefix.indent > 0 {
                return self.shift_lines(line..line + 1, false);
            }
            return self.replace_range(start + prefix.quote_len..start + prefix.len, "");
        }
        if prefix.indent > 0 {
            return self.replace_range(start.saturating_sub(1)..start + prefix.len, "");
        }
        let text = self.line_text(line);
        let from = text[..prefix.quote_len].rfind('>').unwrap_or(0);
        self.replace_range(start + from..start + prefix.quote_len, "")
    }

    /// Enter on an empty item: move out one level, and out of the list or quote for good at the
    /// outermost one. Without a blank line Markdown would read the next text as part of it.
    fn leave_structure(&mut self, line: usize, prefix: &LinePrefix) -> bool {
        let nested = prefix.marker.is_some() && prefix.indent > 0;
        let follows = line > 0 && {
            let above = self.line_text(line - 1);
            !above[LinePrefix::parse(above).quote_len..]
                .trim()
                .is_empty()
        };
        if nested || !follows {
            return self.strip_prefix(line, prefix);
        }
        let quote = if prefix.marker.is_some() {
            prefix.quote_len
        } else {
            // Drop the innermost quote marker.
            self.line_text(line)[..prefix.quote_len]
                .rfind('>')
                .unwrap_or(0)
        };
        let range = self.line_range(line);
        let lead = self.line_text(line)[..quote].to_string();
        let text = format!("{}\n{lead}", lead.trim_end());
        self.edit(range, &text, text.len()..text.len())
    }

    /// Forward delete.
    pub fn delete_forward(&mut self) -> bool {
        self.finish_ime();
        if self.delete_selection() {
            return true;
        }
        let head = self.cursor.head;
        if let Some(table) = self.grid_at(head)
            && let Some((r, c)) = table.position(head)
            && head == table.rows[r][c].end
        {
            return false;
        }
        let end = next_grapheme(self.source(), head);
        // Joining the next line also drops its list or quote marker.
        let end = if end > head && self.line_of(end) != self.line_of(head) {
            self.snap(end, true)
        } else {
            end
        };
        end > head && self.replace_range(head..end, "")
    }

    /// Delete from the caret to `motion`'s target.
    pub fn delete_to(&mut self, motion: Motion) -> bool {
        self.finish_ime();
        if self.delete_selection() {
            return true;
        }
        let head = self.cursor.head;
        if matches!(motion, Motion::WordLeft) && head == self.line_content_start(head) {
            return self.backspace();
        }
        let to = self.motion_target(head, motion);
        self.delete_within_cell(head, to)
    }

    /// Delete to the start or end of the logical line.
    pub fn delete_to_line_edge(&mut self, forward: bool) -> bool {
        self.finish_ime();
        if self.delete_selection() {
            return true;
        }
        let head = self.cursor.head;
        let to = if forward {
            self.line_range(self.line_of(head)).end
        } else {
            self.line_content_start(head)
        };
        if to == head {
            return if forward {
                self.delete_forward()
            } else {
                self.backspace()
            };
        }
        self.delete_within_cell(head, to)
    }

    fn delete_within_cell(&mut self, head: usize, to: usize) -> bool {
        let (mut a, mut b) = (head.min(to), head.max(to));
        if let Some(table) = self.grid_at(head)
            && let Some((r, c)) = table.position(head)
        {
            a = a.max(table.rows[r][c].start);
            b = b.min(table.rows[r][c].end);
        }
        a < b && self.replace_range(a..b, "")
    }

    /// Insert text at the caret (replacing any selection), applying input rules.
    pub fn insert_text(&mut self, text: &str) -> bool {
        self.finish_ime();
        if text == "\n" {
            return self.newline();
        }
        let sel = self.selection();
        let line = self.line_of(sel.start);
        if self.grid_at(sel.start).is_some() {
            let clean = text.replace('|', "\\|").replace(['\r', '\n'], " ");
            if !sel.is_empty() {
                self.delete_selection();
            }
            let at = self.cursor.head;
            return self.replace_range(at..at, &clean);
        }
        let mut chars = text.chars();
        if let (Some(c), None) = (chars.next(), chars.next())
            && let Some(done) = self.auto_pair(c, &sel, line)
        {
            return done;
        }
        self.replace_range(sel, text)
    }

    fn auto_pair(&mut self, c: char, sel: &Range<usize>, line: usize) -> Option<bool> {
        let close = match c {
            '(' => ')',
            '[' => ']',
            '{' => '}',
            '"' | '\'' | '`' | '*' | '_' | '~' | '=' | '$' => c,
            '（' => '）',
            '「' => '」',
            '《' => '》',
            '【' => '】',
            ')' | ']' | '}' => {
                let head = sel.end;
                let open = match c {
                    ')' => '(',
                    ']' => '[',
                    _ => '{',
                };
                let text = self.line_text(line);
                let balanced = text.matches(open).count() <= text.matches(c).count();
                if sel.is_empty() && self.source()[head..].starts_with(c) && balanced {
                    self.set_cursor(head + 1, head + 1);
                    return Some(true);
                }
                return None;
            }
            _ => return None,
        };
        if !sel.is_empty() {
            let inner = self.selected_text();
            if inner.contains('\n') {
                return None;
            }
            let wrapped = format!("{c}{inner}{close}");
            let start = c.len_utf8();
            let end = start + inner.len();
            return Some(self.edit(sel.clone(), &wrapped, start..end));
        }
        let head = sel.start;
        let next = self.source()[head..].chars().next();
        let prev = self.source()[..head].chars().next_back();
        match c {
            '(' | '[' | '{' => {
                let open_end = next.is_none_or(|n| {
                    n.is_whitespace() || matches!(n, ')' | ']' | '}' | ',' | '.' | '，' | '。')
                });
                open_end.then(|| self.edit(head..head, &format!("{c}{close}"), 1..1))
            }
            // Typing the closing backtick steps over the one that was inserted for it.
            '`' if next == Some('`')
                && self.source()[self.line_range(line).start..head]
                    .matches('`')
                    .count()
                    % 2
                    == 1 =>
            {
                self.set_cursor(head + 1, head + 1);
                Some(true)
            }
            '`' if prev != Some('`') && next.is_none_or(char::is_whitespace) => {
                Some(self.edit(head..head, "``", 1..1))
            }
            _ => None,
        }
    }

    /// Enter: continue or leave the current structure.
    pub fn newline(&mut self) -> bool {
        self.finish_ime();
        let sel = self.selection();
        let line = self.line_of(sel.start);
        let range = self.line_range(line);
        let text = self.line_text(line).to_string();
        let before = &text[..sel.start - range.start];

        if let Some(table) = self.grid_at(sel.start) {
            return self.table_enter(&table);
        }
        let trimmed = before.trim();
        if sel.is_empty() && sel.end == range.end {
            if is_fence(trimmed) && self.is_unclosed(line, is_fence) {
                let indent = &before[..before.len() - before.trim_start().len()];
                let fence: String = trimmed
                    .chars()
                    .take_while(|c| matches!(c, '`' | '~'))
                    .collect();
                let body = format!("\n{indent}");
                let caret = body.len();
                return self.edit(sel, &format!("{body}\n{indent}{fence}"), caret..caret);
            }
            if trimmed == "$$" && self.is_unclosed(line, |l| l.trim() == "$$") {
                return self.edit(sel, "\n\n$$", 1..1);
            }
            if !self.is_raw_line(line)
                && trimmed.len() > 2
                && trimmed.starts_with('|')
                && trimmed.ends_with('|')
            {
                let cols = row_cells(trimmed).len();
                let rule = " --- |".repeat(cols);
                let row = "  |".repeat(cols);
                let caret = rule.len() + 5;
                return self.edit(sel, &format!("\n|{rule}\n|{row}\n"), caret..caret);
            }
        }
        if self.is_raw_line(line) {
            // After typing the language of a fresh block, go to its empty body line.
            let body = line + 1;
            let fresh = sel.is_empty()
                && sel.end == range.end
                && is_fence(trimmed)
                && body + 1 < self.line_starts().len()
                && self.line_text(body).trim().is_empty()
                && is_fence(self.line_text(body + 1).trim());
            if fresh {
                let at = self.line_range(body).end;
                self.set_cursor(at, at);
                return true;
            }
            // Code inside a quote keeps its `>` markers.
            let quoted = self
                .parsed
                .blocks
                .iter()
                .any(|b| matches!(b.kind, BlockKind::Quote) && b.line_range.contains(&line));
            let lead = if quoted {
                LinePrefix::parse(before).quote_len
            } else {
                0
            };
            let end = before.len() - before[lead..].trim_start().len();
            return self.replace_range(sel, &format!("\n{}", &before[..end]));
        }
        let prefix = self.prefix_of(line);
        if prefix.len == 0 || before.len() < prefix.len {
            return self.replace_range(sel, "\n");
        }
        if sel.is_empty() && text[prefix.len..].trim().is_empty() {
            return self.leave_structure(line, &prefix);
        }
        let mut insert = format!("\n{}", prefix.continuation(&text));
        let caret = insert.len();
        let mut end = sel.end;
        if let Some(Marker::Ordered(n, _)) = prefix.marker {
            for (digits, number) in self.following_numbers(self.line_of(sel.end), &prefix, n + 2) {
                insert.push_str(&self.source()[end..digits.start]);
                insert.push_str(&number.to_string());
                end = digits.end;
            }
        }
        self.edit(sel.start..end, &insert, caret..caret)
    }

    /// Digit ranges of the ordered siblings after `line`, paired with numbers from `next` on.
    fn following_numbers(
        &self,
        line: usize,
        like: &LinePrefix,
        next: u32,
    ) -> Vec<(Range<usize>, u32)> {
        let mut out = Vec::new();
        for l in line + 1..self.line_starts().len() {
            let p = LinePrefix::parse(self.line_text(l));
            if p.quotes != like.quotes || p.indent < like.indent {
                break;
            }
            match p.marker {
                Some(Marker::Ordered(..)) if p.indent == like.indent => {
                    let at = self.line_range(l).start + p.quote_len + p.indent;
                    let digits = self.source()[at..]
                        .bytes()
                        .take_while(u8::is_ascii_digit)
                        .count();
                    out.push((at..at + digits, next + out.len() as u32));
                }
                Some(_) if p.indent > like.indent => {}
                None if self.line_text(l).starts_with("  ") => {}
                _ => break,
            }
        }
        out
    }

    /// Whether the delimiter line at `line` opens a block that nothing closes.
    fn is_unclosed(&self, line: usize, is_delim: impl Fn(&str) -> bool) -> bool {
        let before = (0..line).filter(|l| is_delim(self.line_text(*l))).count();
        let after = (line + 1..self.line_starts().len())
            .filter(|l| is_delim(self.line_text(*l)))
            .count();
        before % 2 == 0 && after % 2 == 0
    }

    /// Tab / Shift+Tab.
    pub fn indent(&mut self, outdent: bool) -> bool {
        self.finish_ime();
        let sel = self.selection();
        if let Some(table) = self.grid_at(self.cursor.head) {
            return self.table_step(&table, !outdent);
        }
        let first = self.line_of(sel.start);
        let last = self.line_of(sel.end);
        let is_list = self.prefix_of(first).marker.is_some();
        if outdent || first != last || is_list {
            return self.shift_lines(first..last + 1, !outdent);
        }
        let unit = if self.is_raw_line(first) {
            "    "
        } else {
            "  "
        };
        self.replace_range(sel, unit)
    }

    fn shift_lines(&mut self, lines: Range<usize>, deeper: bool) -> bool {
        let first = lines.start;
        let prefix = self.prefix_of(first);
        // Nest under the preceding item: its marker width decides the indentation.
        let step = if self.is_raw_line(first) {
            4
        } else if deeper && first > 0 {
            self.prefix_of(first - 1).child_indent()
        } else if let Some(parent) = (0..first)
            .rev()
            .map(|l| self.prefix_of(l))
            .take_while(|p| p.marker.is_some())
            .find(|p| p.indent < prefix.indent)
        {
            prefix.indent - parent.indent
        } else {
            prefix.indent.clamp(1, 4)
        };
        let span = self.line_range(lines.start).start..self.line_range(lines.end - 1).end;
        let mut out = String::new();
        let (mut anchor, mut head) = (self.cursor.anchor, self.cursor.head);
        let mut delta = 0isize;
        for l in lines.clone() {
            let range = self.line_range(l);
            let text = self.line_text(l);
            let at = self.prefix_of(l).quote_len;
            if l > lines.start {
                out.push('\n');
            }
            out.push_str(&text[..at]);
            let change = if deeper {
                if text.len() > at || lines.len() == 1 {
                    out.push_str(&" ".repeat(step));
                    step as isize
                } else {
                    0
                }
            } else {
                let have = text[at..].bytes().take_while(|b| *b == b' ').count();
                -(have.min(step) as isize)
            };
            let skip = if change < 0 { (-change) as usize } else { 0 };
            out.push_str(&text[at + skip..]);
            for (p, orig) in [
                (&mut anchor, self.cursor.anchor),
                (&mut head, self.cursor.head),
            ] {
                if range.contains(&orig) || orig == range.end {
                    let floor = range.start as isize + delta + at as isize;
                    *p = (orig as isize + delta + change).max(floor) as usize;
                }
            }
            delta += change;
        }
        if delta == 0 {
            return false;
        }
        let start = span.start;
        self.edit(span, &out, anchor - start..head - start)
    }

    fn table_step(&mut self, table: &TableCells, forward: bool) -> bool {
        let head = self.cursor.head;
        let cells: Vec<_> = table.flat().cloned().collect();
        let i = cells
            .iter()
            .position(|c| c.start <= head && head <= c.end)
            .unwrap_or(0);
        if forward && i + 1 == cells.len() {
            return self.append_row(table, 0);
        }
        let next = if forward { i + 1 } else { i.saturating_sub(1) };
        self.set_cursor(cells[next].start, cells[next].end);
        true
    }

    fn table_enter(&mut self, table: &TableCells) -> bool {
        let (r, c) = table.position(self.cursor.head).unwrap_or((0, 0));
        let last = r + 1 == table.rows.len();
        let empty = table.rows[r].iter().all(|c| c.is_empty());
        if last && empty && r > 1 {
            // Enter on an empty last row leaves the table, like leaving a list.
            let line = self.line_range(self.line_of(table.span.end.max(1) - 1));
            // Text right below a table would become another row, so keep one line blank.
            return self.replace_range(line.start..line.end, "\n");
        }
        if last {
            return self.append_row(table, 0);
        }
        let row = &table.rows[r + 1];
        let cell = row[c.min(row.len() - 1)].clone();
        self.set_cursor(cell.end, cell.end);
        true
    }

    fn append_row(&mut self, table: &TableCells, col: usize) -> bool {
        let cols = table.rows.first().map_or(1, Vec::len);
        let end = self
            .line_range(self.line_of(table.span.end.max(table.span.start + 1) - 1))
            .end;
        let caret = 3 + col * 3;
        self.edit(
            end..end,
            &format!("\n|{}", "  |".repeat(cols)),
            caret..caret,
        )
    }

    /// Toggle inline formatting on the selection or the word under the caret.
    pub fn toggle_inline(&mut self, format: InlineFormat) -> bool {
        self.finish_ime();
        let delim = format.delimiter();
        let n = delim.len();
        let mut sel = self.selection();
        let line = self.line_range(self.line_of(sel.start));
        if sel.end > line.end || self.is_raw_line(self.line_of(sel.start)) {
            return false;
        }
        let text = self.source()[line.clone()].to_string();
        let rel = sel.start - line.start..sel.end - line.start;

        // Inside an existing construct: remove its delimiters.
        for seg in scan_inline(&text, &self.refs) {
            let opens = match &seg.kind {
                SegmentKind::Marker | SegmentKind::Math(_) => {
                    seg.range.start == seg.owner.start && text[seg.owner.clone()].starts_with(delim)
                }
                _ => false,
            };
            let width = if matches!(seg.kind, SegmentKind::Math(_)) {
                n
            } else {
                seg.range.len()
            };
            let matches = width == n || (delim.starts_with('*') && width == 3);
            if opens && matches && seg.owner.start <= rel.start && rel.end <= seg.owner.end {
                let outer = seg.owner.start + line.start..seg.owner.end + line.start;
                let inner = text[seg.owner.start + n..seg.owner.end - n].to_string();
                let map = |p: usize| p.saturating_sub(outer.start + n).min(inner.len());
                let select = map(self.cursor.anchor)..map(self.cursor.head);
                return self.edit(outer, &inner, select);
            }
        }
        if sel.is_empty() {
            // An empty pair around the caret toggles back off.
            if text[..rel.start].ends_with(delim) && text[rel.start..].starts_with(delim) {
                return self.replace_range(sel.start - n..sel.end + n, "");
            }
            let word = word_at(&text, rel.start);
            let ascii_word = text[word.clone()]
                .chars()
                .all(|c| c.is_ascii_alphanumeric());
            if ascii_word && !word.is_empty() {
                sel = word.start + line.start..word.end + line.start;
                let caret = self.cursor.head - sel.start + n;
                let wrapped = format!("{delim}{}{delim}", &text[word]);
                return self.edit(sel, &wrapped, caret..caret);
            }
        } else {
            let raw = &text[rel];
            sel.start += raw.len() - raw.trim_start().len();
            sel.end = sel.start + raw.trim().len();
        }
        let inner = self.source()[sel.clone()].to_string();
        let wrapped = format!("{delim}{inner}{delim}");
        self.edit(sel, &wrapped, n..n + inner.len())
    }

    /// Wrap the selection in a link; the caret lands on the part still to be filled in.
    pub fn insert_link(&mut self, url: Option<&str>) -> bool {
        self.finish_ime();
        let sel = self.selection();
        let label = self.selected_text().to_string();
        if label.contains('\n') {
            return false;
        }
        let url = url.unwrap_or("");
        let text = format!("[{label}]({url})");
        let at = if label.is_empty() {
            1
        } else if url.is_empty() {
            label.len() + 3
        } else {
            text.len()
        };
        self.edit(sel, &text, at..at)
    }

    /// Toggle block formatting on every selected line.
    pub fn toggle_block(&mut self, format: BlockFormat) -> bool {
        self.finish_ime();
        let sel = self.selection();
        let lines = self.line_of(sel.start)..self.line_of(sel.end) + 1;
        if lines.clone().any(|l| self.is_raw_line(l)) || self.grid_at(sel.start).is_some() {
            return false;
        }
        let matches = |text: &str, p: &LinePrefix| match format {
            BlockFormat::Heading(n) => {
                n > 0 && heading_prefix(&text[p.len..]).is_some_and(|(l, _)| l == n as usize)
            }
            BlockFormat::Bullet => matches!(p.marker, Some(Marker::Bullet(_))) && p.task.is_none(),
            BlockFormat::Ordered => matches!(p.marker, Some(Marker::Ordered(..))),
            BlockFormat::Task => p.task.is_some(),
            BlockFormat::Quote => p.quotes > 0,
        };
        let all_on = lines.clone().all(|l| {
            let text = self.line_text(l);
            (text.is_empty() && lines.len() > 1) || matches(text, &LinePrefix::parse(text))
        });
        let mut out = String::new();
        let mut number = 1;
        let start = self.line_range(lines.start).start;
        let mut select = [self.cursor.anchor, self.cursor.head];
        for l in lines.clone() {
            let range = self.line_range(l);
            let text = self.line_text(l);
            let p = LinePrefix::parse(text);
            if l > lines.start {
                out.push('\n');
            }
            let new_line = if text.is_empty() && lines.len() > 1 {
                String::new()
            } else {
                let body = &text[p.len..];
                let plain = &body[heading_prefix(body).map_or(0, |(_, len)| len)..];
                match format {
                    BlockFormat::Heading(n) if all_on || n == 0 => {
                        format!("{}{plain}", &text[..p.len])
                    }
                    BlockFormat::Heading(n) => {
                        format!("{}{} {plain}", &text[..p.len], "#".repeat(n as usize))
                    }
                    BlockFormat::Quote if all_on => {
                        let from = text[..p.quote_len].rfind('>').unwrap_or(0);
                        format!("{}{}", &text[..from], &text[p.quote_len..])
                    }
                    BlockFormat::Quote => format!("> {text}"),
                    _ => {
                        let marker = match format {
                            _ if all_on => String::new(),
                            BlockFormat::Bullet => "- ".to_string(),
                            BlockFormat::Task => "- [ ] ".to_string(),
                            _ => format!("{number}. "),
                        };
                        number += 1;
                        let lead = &text[..p.quote_len + p.indent];
                        format!("{lead}{marker}{plain}")
                    }
                }
            };
            for (p, orig) in select
                .iter_mut()
                .zip([self.cursor.anchor, self.cursor.head])
            {
                if range.start <= orig && orig <= range.end {
                    let from_end = range.end - orig;
                    *p = start + out.len() + new_line.len().saturating_sub(from_end);
                }
            }
            out.push_str(&new_line);
        }
        let span = start..self.line_range(lines.end - 1).end;
        if self.source()[span.clone()] == *out {
            return false;
        }
        self.edit(span, &out, select[0] - start..select[1] - start)
    }

    /// Insert a fenced code block, wrapping the selection.
    pub fn insert_code_block(&mut self) -> bool {
        self.finish_ime();
        let sel = self.selection();
        let in_grid = self.grid_at(sel.start).is_some();
        let (range, lead, body) = if sel.is_empty() || in_grid {
            let (at, lead) = self.block_slot();
            (at..at, lead, String::new())
        } else {
            // Wrap whole lines, so the fences always sit on lines of their own.
            let start = self.line_range(self.line_of(sel.start)).start;
            let end = self.line_range(self.line_of(sel.end)).end;
            (start..end, "", self.source()[start..end].to_string())
        };
        let caret = lead.len() + 3;
        self.edit(range, &format!("{lead}```\n{body}\n```"), caret..caret)
    }

    /// Where a new block can go without splitting the line or table at the caret, and the
    /// separator it needs.
    fn block_slot(&self) -> (usize, &'static str) {
        let head = self.selection().end;
        let last = self
            .grid_at(head)
            .map_or(head, |t| t.span.end.max(t.span.start + 1) - 1);
        let line = self.line_range(self.line_of(last));
        (line.end, if line.is_empty() { "" } else { "\n\n" })
    }

    /// Insert an empty 3-column table and select its first header cell.
    pub fn insert_table(&mut self) -> bool {
        self.finish_ime();
        let (at, lead) = self.block_slot();
        let row = "|  |  |  |";
        let text = format!("{lead}{row}\n| --- | --- | --- |\n{row}\n");
        let caret = lead.len() + 2;
        self.edit(at..at, &text, caret..caret)
    }

    /// Move the selected lines up or down.
    pub fn move_lines(&mut self, down: bool) -> bool {
        self.finish_ime();
        let sel = self.selection();
        let (first, last) = (self.line_of(sel.start), self.line_of(sel.end));
        let count = self.line_starts().len();
        if (!down && first == 0) || (down && last + 1 >= count) {
            return false;
        }
        let block = self.line_range(first).start..self.line_range(last).end;
        let body = self.source()[block.clone()].to_string();
        let (a, h) = (
            self.cursor.anchor - block.start,
            self.cursor.head - block.start,
        );
        if down {
            let next = self.line_range(last + 1);
            let text = format!("{}\n{body}", &self.source()[next.clone()]);
            let shift = next.len() + 1;
            self.edit(block.start..next.end, &text, a + shift..h + shift)
        } else {
            let prev = self.line_range(first - 1);
            let text = format!("{body}\n{}", &self.source()[prev.clone()]);
            self.edit(prev.start..block.end, &text, a..h)
        }
    }

    /// Duplicate the selected lines below.
    pub fn duplicate_lines(&mut self) -> bool {
        self.finish_ime();
        let sel = self.selection();
        let block = self.line_range(self.line_of(sel.start)).start
            ..self.line_range(self.line_of(sel.end)).end;
        let body = format!("\n{}", &self.source()[block.clone()]);
        let (a, h) = (
            self.cursor.anchor - block.start + 1,
            self.cursor.head - block.start + 1,
        );
        self.edit(block.end..block.end, &body, a..h)
    }

    /// Delete the selected lines.
    pub fn delete_lines(&mut self) -> bool {
        self.finish_ime();
        let sel = self.selection();
        let mut r = self.line_range(self.line_of(sel.start)).start
            ..self.line_range(self.line_of(sel.end)).end;
        if r.end < self.source().len() {
            r.end += 1;
        } else {
            r.start = r.start.saturating_sub(1);
        }
        !r.is_empty() && self.replace_range(r, "")
    }

    /// Toggle the task checkbox on the line containing `offset`, keeping the caret in place.
    pub fn toggle_task_at(&mut self, offset: usize) -> bool {
        let line = self.line_of(offset);
        let p = self.prefix_of(line);
        let Some(done) = p.task else {
            return false;
        };
        let at = self.line_range(line).start + p.len - 3;
        let keep = self.cursor;
        let ok = self.replace_range(at..at + 1, if done { " " } else { "x" });
        self.set_cursor(keep.anchor, keep.head);
        ok
    }

    /// Link target under `offset`, if any.
    pub fn link_at(&self, offset: usize) -> Option<String> {
        let line = self.line_of(offset);
        if self.is_raw_line(line) {
            return None;
        }
        let range = self.line_range(line);
        let rel = offset - range.start;
        scan_inline(&self.source()[range], &self.refs)
            .into_iter()
            .find(|s| s.link.is_some() && s.range.start <= rel && rel <= s.range.end)
            .and_then(|s| s.link)
            .map(|l| l.to_string())
    }
}

fn is_fence(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("```") || t.starts_with("~~~")
}
