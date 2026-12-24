//! Sourcepos-to-byte-offset conversion and span invariant checking.

use crate::ast::ParsedDocument;
use std::ops::Range;

/// Line-start byte offset index for translating 1-based `(line, col)` pairs into byte offsets.
#[derive(Debug, Clone)]
pub struct LineIndex {
    /// Byte offset of the start of each line (0-indexed).
    line_starts: Vec<usize>,
    /// Total byte length of the indexed string.
    len: usize,
}

impl LineIndex {
    /// Build a `LineIndex` for `text`.
    pub fn new(text: &str) -> Self {
        let mut line_starts = vec![0usize];
        for (idx, b) in text.bytes().enumerate() {
            if b == b'\n' {
                line_starts.push(idx + 1);
            }
        }
        Self {
            line_starts,
            len: text.len(),
        }
    }

    /// Total number of lines in the text.
    pub fn line_count(&self) -> usize {
        self.line_starts.len()
    }

    /// Convert 1-based `(line, byte_col)` to a clamped 0-based byte offset.
    pub fn line_col_to_offset(&self, line: usize, col: usize) -> usize {
        if line == 0 {
            return 0;
        }
        let line_idx = (line - 1).min(self.line_starts.len().saturating_sub(1));
        let line_start = self.line_starts[line_idx];
        let line_end = self
            .line_starts
            .get(line_idx + 1)
            .copied()
            .unwrap_or(self.len);
        let col_offset = col.saturating_sub(1);
        (line_start + col_offset).min(line_end).min(self.len)
    }

    /// Convert a comrak 1-based inclusive `(start_line, start_col)..=(end_line, end_col)`
    /// into a 0-based half-open byte range `start..end`.
    pub fn sourcepos_to_range(
        &self,
        start_line: usize,
        start_col: usize,
        end_line: usize,
        end_col: usize,
    ) -> Range<usize> {
        if start_line == 0 || end_line == 0 {
            return 0..0;
        }
        let start = self.line_col_to_offset(start_line, start_col);
        let end_inclusive = self.line_col_to_offset(end_line, end_col);
        let end = (end_inclusive + 1).min(self.len).max(start);
        start..end
    }

    /// Map a 0-based byte offset to its 0-based line index.
    pub fn offset_to_line(&self, offset: usize) -> usize {
        match self.line_starts.binary_search(&offset) {
            Ok(i) => i,
            Err(i) => i.saturating_sub(1),
        }
    }
}

/// Verify core span invariants on `doc`:
/// - Every top-level block span is within `0..=doc.source_len`
/// - Every span has `start <= end`
/// - Top-level block spans are non-decreasing and non-overlapping
pub fn verify_span_invariants(doc: &ParsedDocument) -> Result<(), String> {
    let mut prev_end = 0usize;
    for (idx, block) in doc.blocks.iter().enumerate() {
        if block.span.start > block.span.end {
            return Err(format!("block {idx} has inverted span {:?}", block.span));
        }
        if block.span.end > doc.source_len {
            return Err(format!(
                "block {idx} span {:?} exceeds source_len {}",
                block.span, doc.source_len
            ));
        }
        if block.span.start < prev_end {
            return Err(format!(
                "block {idx} span {:?} overlaps previous end {prev_end}",
                block.span
            ));
        }
        prev_end = block.span.end;
    }
    Ok(())
}
