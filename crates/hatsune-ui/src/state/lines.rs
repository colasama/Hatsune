//! Pure line-level helpers: list/quote prefixes, table cells, and grapheme/word boundaries.

use std::ops::Range;
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

/// List marker found at the start of a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Marker {
    /// `-`, `*` or `+`.
    Bullet(char),
    /// `1.` or `1)`.
    Ordered(u32, char),
}

/// Block syntax at the start of a line, before its content.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LinePrefix {
    /// Total bytes before the content.
    pub len: usize,
    /// Number of `>` markers.
    pub quotes: usize,
    /// Bytes taken by quote markers.
    pub quote_len: usize,
    /// Leading whitespace between quotes and the list marker.
    pub indent: usize,
    /// List marker.
    pub marker: Option<Marker>,
    /// Task state for `[ ]` / `[x]` items.
    pub task: Option<bool>,
}

impl LinePrefix {
    /// Parse the prefix of `line` (without its newline).
    pub fn parse(line: &str) -> Self {
        let bytes = line.as_bytes();
        let mut p = Self::default();
        let mut i = 0;
        loop {
            let mut j = i;
            while j < bytes.len() && bytes[j] == b' ' && j - i < 3 {
                j += 1;
            }
            if bytes.get(j) != Some(&b'>') {
                break;
            }
            i = j + 1;
            if bytes.get(i) == Some(&b' ') {
                i += 1;
            }
            p.quotes += 1;
        }
        p.quote_len = i;
        p.len = i;

        let mut j = i;
        while matches!(bytes.get(j), Some(b' ' | b'\t')) {
            j += 1;
        }
        let indent = j - i;
        let after_marker = match bytes.get(j) {
            Some(&b @ (b'-' | b'*' | b'+')) => {
                p.marker = Some(Marker::Bullet(b as char));
                j + 1
            }
            Some(b) if b.is_ascii_digit() => {
                let digits = bytes[j..].iter().take_while(|b| b.is_ascii_digit()).count();
                match bytes.get(j + digits) {
                    Some(&d @ (b'.' | b')')) if digits <= 9 => {
                        let n = line[j..j + digits].parse().unwrap_or(1);
                        p.marker = Some(Marker::Ordered(n, d as char));
                        j + digits + 1
                    }
                    _ => return p,
                }
            }
            _ => return p,
        };
        if bytes.get(after_marker) != Some(&b' ') {
            p.marker = None;
            return p;
        }
        p.indent = indent;
        p.len = after_marker + 1;
        let rest = &line[p.len..];
        p.task = match rest.get(..4) {
            Some("[ ] ") => Some(false),
            Some("[x] " | "[X] ") => Some(true),
            _ => None,
        };
        if p.task.is_some() {
            p.len += 4;
        }
        p
    }

    /// Prefix text that continues this line's structure on the next one.
    pub fn continuation(&self, line: &str) -> String {
        let mut out = line[..self.quote_len].to_string();
        out.push_str(&line[self.quote_len..self.quote_len + self.indent]);
        match self.marker {
            Some(Marker::Bullet(c)) => out.extend([c, ' ']),
            Some(Marker::Ordered(n, d)) => out.push_str(&format!("{}{d} ", n + 1)),
            None => {}
        }
        if self.task.is_some() {
            out.push_str("[ ] ");
        }
        out
    }

    /// Spaces that nest a child under this item.
    pub fn child_indent(&self) -> usize {
        match self.marker {
            Some(Marker::Ordered(n, _)) => n.to_string().len() + 2,
            _ => 2,
        }
    }
}

/// `#` count and full marker length (`## ` → `(2, 3)`) of an ATX heading line.
pub fn heading_prefix(line: &str) -> Option<(usize, usize)> {
    let level = line.bytes().take_while(|b| *b == b'#').count();
    ((1..=6).contains(&level) && line.as_bytes().get(level) == Some(&b' '))
        .then_some((level, level + 1))
}

/// Trimmed cell ranges of one table row, relative to `line`.
pub fn row_cells(line: &str) -> Vec<Range<usize>> {
    let bytes = line.as_bytes();
    let mut bounds = Vec::new();
    let mut i = 0;
    let mut code = false;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 1,
            b'`' => code = !code,
            b'|' if !code => bounds.push(i),
            _ => {}
        }
        i += 1;
    }
    let lead = line.len() - line.trim_start().len();
    let tail = line.trim_end().len();
    let mut cells = Vec::new();
    let mut start = match bounds.first() {
        Some(&b) if b == lead => b + 1,
        _ => lead,
    };
    let first = start;
    for &b in bounds.iter().filter(|b| **b >= first) {
        cells.push(trim_cell(line, start..b));
        start = b + 1;
    }
    if start < tail {
        cells.push(trim_cell(line, start..tail));
    }
    cells
}

fn trim_cell(line: &str, r: Range<usize>) -> Range<usize> {
    let s = &line[r.clone()];
    if s.trim().is_empty() {
        // Keep the caret one space away from the pipe when the cell is empty.
        let at = r.start + usize::from(!s.is_empty());
        return at..at;
    }
    let start = r.start + (s.len() - s.trim_start().len());
    start..start + s.trim().len()
}

/// Offset of the grapheme boundary before `offset`.
pub fn prev_grapheme(text: &str, offset: usize) -> usize {
    GraphemeCursor::new(offset, text.len(), true)
        .prev_boundary(text, 0)
        .ok()
        .flatten()
        .unwrap_or(0)
}

/// Offset of the grapheme boundary after `offset`.
pub fn next_grapheme(text: &str, offset: usize) -> usize {
    GraphemeCursor::new(offset, text.len(), true)
        .next_boundary(text, 0)
        .ok()
        .flatten()
        .unwrap_or(text.len())
}

/// Word (or whitespace/punctuation run) of `line` containing `at`.
pub fn word_at(line: &str, at: usize) -> Range<usize> {
    let mut last = 0..0;
    for r in words(line) {
        let w = &line[r.clone()];
        // At a boundary prefer the word on the left if the right side is not a word.
        if at < r.end {
            if at == r.start && !is_word(w) && !last.is_empty() && is_word(&line[last.clone()]) {
                return last;
            }
            return r;
        }
        last = r;
    }
    last
}

/// Start of the word before `at`, skipping separators.
pub fn prev_word(line: &str, at: usize) -> usize {
    words(&line[..at])
        .into_iter()
        .rev()
        .find(|r| is_word(&line[r.clone()]))
        .map_or(0, |r| r.start)
}

/// End of the word after `at`, skipping separators.
pub fn next_word(line: &str, at: usize) -> usize {
    let rest = &line[at..];
    words(rest)
        .into_iter()
        .find(|r| is_word(&rest[r.clone()]))
        .map_or(line.len(), |r| at + r.end)
}

/// Word segments. Unicode splits Chinese and kana into single characters, which is useless for
/// selecting, so adjacent ones are joined into one run.
fn words(line: &str) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    let mut joined = false;
    for (i, w) in line.split_word_bound_indices() {
        let cjk = w.chars().all(is_cjk);
        match out.last_mut() {
            Some(last) if cjk && joined => last.end = i + w.len(),
            _ => out.push(i..i + w.len()),
        }
        joined = cjk;
    }
    out
}

fn is_cjk(c: char) -> bool {
    matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}'
        | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{323af}')
}

fn is_word(w: &str) -> bool {
    w.chars()
        .next()
        .is_some_and(|c| c.is_alphanumeric() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nested_prefixes() {
        let p = LinePrefix::parse("> > - [x] done");
        assert_eq!((p.quotes, p.quote_len, p.len), (2, 4, 10));
        assert_eq!(p.task, Some(true));
        let p = LinePrefix::parse("  12. item");
        assert_eq!((p.indent, p.len), (2, 6));
        assert_eq!(p.continuation("  12. item"), "  13. ");
        assert_eq!(LinePrefix::parse("-not a list"), LinePrefix::default());
        assert_eq!(LinePrefix::parse("3.14 is pi"), LinePrefix::default());
        assert_eq!(LinePrefix::parse("plain"), LinePrefix::default());
    }

    #[test]
    fn splits_table_rows() {
        let line = "| a \\| b | `x|y` |  |";
        let cells: Vec<_> = row_cells(line).into_iter().map(|r| &line[r]).collect();
        assert_eq!(cells, ["a \\| b", "`x|y`", ""]);
        let line = "a | b";
        let cells: Vec<_> = row_cells(line).into_iter().map(|r| &line[r]).collect();
        assert_eq!(cells, ["a", "b"]);
    }

    #[test]
    fn moves_by_grapheme_and_word() {
        let s = "a👨‍👩‍👧‍👦b";
        assert_eq!(next_grapheme(s, 1), s.len() - 1);
        assert_eq!(prev_grapheme(s, s.len() - 1), 1);
        assert_eq!(prev_word("foo, bar", 8), 5);
        assert_eq!(prev_word("foo, ", 5), 0);
        assert_eq!(next_word("foo, bar", 3), 8);
        assert_eq!(word_at("foo bar", 3), 0..3);
        assert_eq!(word_at("使用粗体，字体", 6), 0..12);
        assert_eq!(next_word("使用Rust写", 0), 6);
    }
}
