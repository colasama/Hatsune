//! Heading anchor slug generation aligned with Typora and `[TOC]` support.

use std::collections::HashMap;

/// Convert a heading's plain text into a Typora-compatible anchor slug:
/// lowercase, whitespace turned into `-`, punctuation stripped while preserving CJK/Unicode alphanumerics.
pub fn slugify_heading(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last_dash = false;

    for ch in text.trim().chars() {
        if ch.is_whitespace() || ch == '-' {
            if !out.is_empty() && !last_dash {
                out.push('-');
                last_dash = true;
            }
        } else if ch.is_alphanumeric() || ch == '_' {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
            last_dash = false;
        }
    }

    while out.ends_with('-') {
        out.pop();
    }

    if out.is_empty() {
        "section".to_string()
    } else {
        out
    }
}

/// Stateful slug generator that deduplicates repeated headings with `-1`, `-2`, ...
#[derive(Debug, Default)]
pub struct SlugGenerator {
    counts: HashMap<String, usize>,
}

impl SlugGenerator {
    /// Generate a unique slug for `heading_text`.
    pub fn next_slug(&mut self, heading_text: &str) -> String {
        let base = slugify_heading(heading_text);
        let entry = self.counts.entry(base.clone()).or_insert(0);
        let count = *entry;
        *entry += 1;
        if count == 0 {
            base
        } else {
            format!("{base}-{count}")
        }
    }
}
