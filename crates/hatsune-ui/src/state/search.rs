//! Find and replace inside a document.

use std::ops::Range;

/// Upper bound on collected matches, so a one-letter query stays instant in huge files.
pub const MAX_MATCHES: usize = 20_000;

/// Collect non-overlapping matches of `query` in `text`.
pub fn find_all(text: &str, query: &str, case_sensitive: bool) -> Vec<Range<usize>> {
    if query.is_empty() {
        return Vec::new();
    }
    if case_sensitive {
        return text
            .match_indices(query)
            .take(MAX_MATCHES)
            .map(|(i, m)| i..i + m.len())
            .collect();
    }
    let needle: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
    let mut out = Vec::new();
    let mut skip_to = 0;
    for (i, _) in text.char_indices() {
        if i < skip_to {
            continue;
        }
        if let Some(len) = match_folded(&text[i..], &needle) {
            out.push(i..i + len);
            skip_to = i + len;
            if out.len() == MAX_MATCHES {
                break;
            }
        }
    }
    out
}

fn match_folded(text: &str, needle: &[char]) -> Option<usize> {
    let mut want = needle.iter();
    let mut len = 0;
    for c in text.chars() {
        for lower in c.to_lowercase() {
            if want.next() != Some(&lower) {
                return None;
            }
        }
        len += c.len_utf8();
        if want.len() == 0 {
            return Some(len);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_case_without_shifting_offsets() {
        assert_eq!(
            find_all("Foo fOO 中foo", "foo", false),
            [0..3, 4..7, 11..14]
        );
        assert_eq!(find_all("Foo foo", "foo", true), vec![4..7; 1]);
        // `İ` lowercases to two chars; offsets must still refer to the source.
        assert_eq!(find_all("İx", "x", false), vec![2..3; 1]);
        assert!(find_all("abc", "", false).is_empty());
    }
}
