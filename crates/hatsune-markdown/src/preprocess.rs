//! Source normalization (BOM stripping, CRLF -> LF mapping) and Typora extension detection
//! without ever modifying the original source string.

use crate::ast::DiagramKind;
use std::ops::Range;

/// Normalized copy of a Markdown document paired with a byte-offset table mapping
/// normalized byte offsets back to the original source bytes.
#[derive(Debug, Clone)]
pub struct NormalizedSource {
    /// LF-normalized, BOM-stripped text passed to comrak.
    pub text: String,
    /// For every byte position `i` in `0..=text.len()`, `orig_offset[i]` is the
    /// corresponding byte offset in the original source.
    orig_offset: Vec<usize>,
}

impl NormalizedSource {
    /// Normalize `source` while recording exact byte-offset mappings back to `source`.
    pub fn from_source(source: &str) -> Self {
        let bytes = source.as_bytes();
        let start = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
            3
        } else {
            0
        };

        let mut text = String::with_capacity(source.len() - start);
        let mut orig_offset = Vec::with_capacity(source.len() - start + 1);

        let mut i = start;
        while i < bytes.len() {
            if bytes[i] == b'\r' && i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                orig_offset.push(i);
                text.push('\n');
                i += 2;
            } else {
                // Copy full UTF-8 char
                let ch = source[i..].chars().next().unwrap();
                let ch_len = ch.len_utf8();
                for k in 0..ch_len {
                    orig_offset.push(i + k);
                }
                text.push(ch);
                i += ch_len;
            }
        }
        orig_offset.push(bytes.len());

        Self { text, orig_offset }
    }

    /// Map a byte offset in `self.text` back to the original source byte offset.
    pub fn map_offset(&self, norm_offset: usize) -> usize {
        self.orig_offset
            .get(norm_offset)
            .copied()
            .unwrap_or_else(|| *self.orig_offset.last().unwrap_or(&0))
    }

    /// Map a byte range in `self.text` back to the original source byte range.
    pub fn map_range(&self, norm_range: Range<usize>) -> Range<usize> {
        let start = self.map_offset(norm_range.start);
        let end = self.map_offset(norm_range.end).max(start);
        start..end
    }
}

/// Returns `true` if a paragraph's trimmed text is Typora's `[TOC]` marker.
pub fn is_toc_marker(text: &str) -> bool {
    let trimmed = text.trim();
    trimmed.eq_ignore_ascii_case("[toc]")
}

/// Classify a fenced code block's info string as a diagram dialect if applicable.
pub fn classify_diagram_lang(info: &str) -> Option<DiagramKind> {
    let lang = info.split_whitespace().next()?.to_ascii_lowercase();
    match lang.as_str() {
        "mermaid" => Some(DiagramKind::Mermaid),
        "flow" | "flowchart" => Some(DiagramKind::Flow),
        "sequence" | "seq" => Some(DiagramKind::Sequence),
        _ => None,
    }
}

/// Parse simple `key: value` pairs from YAML front matter for read-only card display.
pub fn parse_front_matter_entries(raw: &str) -> Vec<(String, String)> {
    let mut entries = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed == "---" {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            let key = k.trim();
            if !key.is_empty() && !key.starts_with('-') {
                entries.push((key.to_string(), v.trim().to_string()));
            }
        }
    }
    entries
}
