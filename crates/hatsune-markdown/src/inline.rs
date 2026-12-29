//! Lossless inline scanner for live editing.
//!
//! [`crate::parse`] answers "what does this document mean"; this scanner answers "which source
//! bytes are syntax and which are content". Its segments cover the input exactly, in order and
//! without gaps, so an editor can hide markers while keeping every caret position mapped.

use crate::ast::InlineStyle;
use crate::emoji::lookup_emoji;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

/// Link reference definitions (`[label]: url`), keyed by lowercase label.
pub type LinkRefs = HashMap<String, String>;

/// What a segment of source text represents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SegmentKind {
    /// Visible content.
    Text,
    /// Syntax that disappears unless the caret touches `owner`.
    Marker,
    /// Source shown as a different string (emoji shortcode, HTML entity, footnote reference).
    Replaced(String),
    /// Inline LaTeX, including its `$` delimiters.
    Math(String),
    /// Inline image, including all of its syntax.
    Image {
        /// Image target.
        url: String,
        /// Alternative text.
        alt: String,
    },
    /// Unrecognised HTML, shown verbatim but muted.
    Html,
}

/// A contiguous run of source bytes with uniform meaning and style.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    /// Byte range in the scanned text.
    pub range: Range<usize>,
    /// Meaning of the bytes.
    pub kind: SegmentKind,
    /// Accumulated inline style.
    pub style: InlineStyle,
    /// Link target when the segment is part of a link.
    pub link: Option<Arc<str>>,
    /// Range of the whole construct this syntax belongs to (its own range for plain text).
    pub owner: Range<usize>,
}

/// Split `text` into segments covering every byte.
pub fn scan_inline(text: &str, refs: &LinkRefs) -> Vec<Segment> {
    let mut scanner = Scanner {
        text,
        bytes: text.as_bytes(),
        refs,
        out: Vec::new(),
    };
    scanner.scan(0, text.len(), InlineStyle::default(), None);
    scanner.out
}

/// Collect `[label]: url` definitions from a document.
pub fn collect_link_refs(source: &str) -> LinkRefs {
    source.lines().filter_map(parse_link_ref).collect()
}

/// Parse a single `[label]: url "title"` line.
pub fn parse_link_ref(line: &str) -> Option<(String, String)> {
    if line.len() - line.trim_start_matches(' ').len() > 3 {
        return None;
    }
    let rest = line.trim_start().strip_prefix('[')?;
    let close = rest.find("]:")?;
    let label = &rest[..close];
    if label.is_empty() || label.starts_with('^') || label.contains('[') {
        return None;
    }
    let url = rest[close + 2..].split_whitespace().next()?;
    let url = url.trim_start_matches('<').trim_end_matches('>');
    Some((label.to_lowercase(), url.to_string()))
}

struct Scanner<'a> {
    text: &'a str,
    bytes: &'a [u8],
    refs: &'a LinkRefs,
    out: Vec<Segment>,
}

impl Scanner<'_> {
    fn push(
        &mut self,
        range: Range<usize>,
        kind: SegmentKind,
        style: InlineStyle,
        link: &Option<Arc<str>>,
        owner: Range<usize>,
    ) {
        if range.is_empty() {
            return;
        }
        if kind == SegmentKind::Text
            && let Some(last) = self.out.last_mut()
            && last.kind == SegmentKind::Text
            && last.range.end == range.start
            && last.style == style
            && last.link == *link
        {
            last.range.end = range.end;
            last.owner = last.range.clone();
            return;
        }
        let owner = if kind == SegmentKind::Text {
            range.clone()
        } else {
            owner
        };
        self.out.push(Segment {
            range,
            kind,
            style,
            link: link.clone(),
            owner,
        });
    }

    fn scan(&mut self, start: usize, end: usize, style: InlineStyle, link: Option<Arc<str>>) {
        let mut i = start;
        while i < end {
            if let Some(next) = self.construct(i, start, end, style, &link) {
                i = next;
                continue;
            }
            // Consume a whole run of delimiter characters at once so that a failed `**` is not
            // retried as `*` from its second byte.
            let b = self.bytes[i];
            let mut next = i + char_len(b);
            if matches!(b, b'*' | b'_' | b'`' | b'~' | b'=' | b'$') {
                while next < end && self.bytes[next] == b {
                    next += 1;
                }
            }
            self.push(i..next, SegmentKind::Text, style, &link, i..next);
            i = next;
        }
    }

    /// Try to consume one construct starting at `i`, returning the offset after it.
    fn construct(
        &mut self,
        i: usize,
        start: usize,
        end: usize,
        style: InlineStyle,
        link: &Option<Arc<str>>,
    ) -> Option<usize> {
        match self.bytes[i] {
            b'\\' => {
                let next = *self.bytes.get(i + 1)?;
                if i + 1 >= end || !next.is_ascii_punctuation() {
                    return None;
                }
                self.push(i..i + 1, SegmentKind::Marker, style, link, i..i + 2);
                self.push(i + 1..i + 2, SegmentKind::Text, style, link, i + 1..i + 2);
                Some(i + 2)
            }
            b'`' => {
                let n = self.run_len(i, end);
                let close = self.find_code_close(i + n, end, n)?;
                let owner = i..close + n;
                let mut inner = style;
                inner.code = true;
                self.push(i..i + n, SegmentKind::Marker, style, link, owner.clone());
                self.push(i + n..close, SegmentKind::Text, inner, link, i + n..close);
                self.push(close..close + n, SegmentKind::Marker, style, link, owner);
                Some(close + n)
            }
            b'$' => {
                let n = self.run_len(i, end).min(2);
                let body = i + n;
                let first = self.text[body..end].chars().next()?;
                if first.is_whitespace() || first == '$' {
                    return None;
                }
                let close = self.find_math_close(body, end, n)?;
                let owner = i..close + n;
                let latex = self.text[body..close].to_string();
                self.push(
                    owner.clone(),
                    SegmentKind::Math(latex),
                    style,
                    link,
                    owner.clone(),
                );
                Some(owner.end)
            }
            b'!' if self.bytes.get(i + 1) == Some(&b'[') => {
                let close = self.find_bracket_close(i + 1, end)?;
                let (url, after) = self.link_target(close, end, &self.text[i + 2..close])?;
                let alt = self.text[i + 2..close].to_string();
                self.push(
                    i..after,
                    SegmentKind::Image { url, alt },
                    style,
                    link,
                    i..after,
                );
                Some(after)
            }
            b'[' if link.is_none() => {
                let close = self.find_bracket_close(i, end)?;
                let label = &self.text[i + 1..close];
                if let Some(name) = label.strip_prefix('^') {
                    if name.is_empty() || name.contains(char::is_whitespace) {
                        return None;
                    }
                    let owner = i..close + 1;
                    let mut sup = style;
                    sup.superscript = true;
                    let target: Arc<str> = Arc::from(format!("^{name}"));
                    let shown = name.to_string();
                    self.push(
                        owner.clone(),
                        SegmentKind::Replaced(shown),
                        sup,
                        &Some(target),
                        owner,
                    );
                    return Some(close + 1);
                }
                let (url, after) = self.link_target(close, end, label)?;
                let target = Some(Arc::from(url));
                let owner = i..after;
                self.push(i..i + 1, SegmentKind::Marker, style, link, owner.clone());
                self.scan(i + 1, close, style, target);
                self.push(close..after, SegmentKind::Marker, style, link, owner);
                Some(after)
            }
            b'<' => self.html(i, end, style, link),
            b'*' | b'_' => self.emphasis(i, start, end, style, link),
            b'~' => {
                let n = self.run_len(i, end);
                let mut inner = style;
                match n {
                    1 => inner.subscript = true,
                    2 => inner.strikethrough = true,
                    _ => return None,
                }
                self.simple_pair(i, n, end, style, inner, link)
            }
            b'=' if self.run_len(i, end) == 2 => {
                let mut inner = style;
                inner.highlight = true;
                self.simple_pair(i, 2, end, style, inner, link)
            }
            b'^' if self.run_len(i, end) == 1 => {
                let mut inner = style;
                inner.superscript = true;
                self.simple_pair(i, 1, end, style, inner, link)
            }
            b':' => {
                let len = self.text[i + 1..end].find(':')?;
                let code = &self.text[i + 1..i + 1 + len];
                let emoji = lookup_emoji(code)?;
                let owner = i..i + len + 2;
                self.push(
                    owner.clone(),
                    SegmentKind::Replaced(emoji.to_string()),
                    style,
                    link,
                    owner.clone(),
                );
                Some(owner.end)
            }
            b'&' => {
                let len = self.text[i..end].find(';').filter(|len| *len <= 10)?;
                let ch = decode_entity(&self.text[i + 1..i + len])?;
                let owner = i..i + len + 1;
                self.push(
                    owner.clone(),
                    SegmentKind::Replaced(ch.to_string()),
                    style,
                    link,
                    owner.clone(),
                );
                Some(owner.end)
            }
            b'h' if link.is_none() && self.at_bare_url(i, start) => {
                let rest = &self.text[i..end];
                let len = rest
                    .find(|c: char| {
                        c.is_whitespace()
                            || matches!(c, '<' | '>' | '"' | '`')
                            || !c.is_ascii() && !c.is_alphanumeric()
                    })
                    .unwrap_or(rest.len());
                let url = rest[..len].trim_end_matches(['.', ',', ';', ':', '!', '?', ')', '\'']);
                let range = i..i + url.len();
                self.push(
                    range.clone(),
                    SegmentKind::Text,
                    style,
                    &Some(Arc::from(url)),
                    range.clone(),
                );
                Some(range.end)
            }
            _ => None,
        }
    }

    fn at_bare_url(&self, i: usize, start: usize) -> bool {
        let rest = &self.text[i..];
        let scheme = if rest.starts_with("https://") {
            8
        } else if rest.starts_with("http://") {
            7
        } else {
            return false;
        };
        let boundary = i == start || !self.bytes[i - 1].is_ascii_alphanumeric();
        boundary
            && rest[scheme..]
                .chars()
                .next()
                .is_some_and(|c| c.is_alphanumeric())
    }

    fn run_len(&self, i: usize, end: usize) -> usize {
        let b = self.bytes[i];
        self.bytes[i..end].iter().take_while(|x| **x == b).count()
    }

    fn find_code_close(&self, mut j: usize, end: usize, n: usize) -> Option<usize> {
        while j < end {
            if self.bytes[j] == b'`' {
                let m = self.run_len(j, end);
                if m == n {
                    return Some(j);
                }
                j += m;
            } else {
                j += 1;
            }
        }
        None
    }

    fn find_math_close(&self, body: usize, end: usize, n: usize) -> Option<usize> {
        let mut j = body;
        while j < end {
            match self.bytes[j] {
                b'\\' => j += 2,
                b'\n' if n == 1 => return None,
                b'$' => {
                    let m = self.run_len(j, end);
                    let spaced = self.bytes[j - 1].is_ascii_whitespace();
                    let digit = self.bytes.get(j + n).is_some_and(|b| b.is_ascii_digit());
                    if j > body && m >= n && !(n == 1 && (spaced || digit)) {
                        return Some(j);
                    }
                    j += m;
                }
                _ => j += 1,
            }
        }
        None
    }

    /// `open` points at `[`; returns the offset of the matching `]`.
    fn find_bracket_close(&self, open: usize, end: usize) -> Option<usize> {
        let mut depth = 0usize;
        let mut j = open;
        while j < end {
            match self.bytes[j] {
                b'\\' => j += 1,
                b'`' => {
                    let n = self.run_len(j, end);
                    j = self.find_code_close(j + n, end, n).unwrap_or(j) + n - 1;
                }
                b'[' => depth += 1,
                b']' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(j);
                    }
                }
                _ => {}
            }
            j += 1;
        }
        None
    }

    /// Resolve what follows a closing bracket: `(url)`, `[ref]`, or a shortcut reference.
    fn link_target(&self, close: usize, end: usize, label: &str) -> Option<(String, usize)> {
        let after = close + 1;
        match self.bytes.get(after).filter(|_| after < end) {
            Some(b'(') => {
                let mut depth = 0usize;
                let mut j = after;
                while j < end {
                    match self.bytes[j] {
                        b'\\' => j += 1,
                        b'(' => depth += 1,
                        b')' => {
                            depth -= 1;
                            if depth == 0 {
                                let inner = self.text[after + 1..j].trim();
                                let url = match inner.find([' ', '\t']) {
                                    Some(sp)
                                        if inner[sp..].trim_start().starts_with(['"', '\'']) =>
                                    {
                                        &inner[..sp]
                                    }
                                    _ => inner,
                                };
                                let url = url.trim_start_matches('<').trim_end_matches('>');
                                return Some((url.to_string(), j + 1));
                            }
                        }
                        b'\n' => return None,
                        _ => {}
                    }
                    j += 1;
                }
                None
            }
            Some(b'[') => {
                let ref_close = self.find_bracket_close(after, end)?;
                let name = &self.text[after + 1..ref_close];
                let key = if name.is_empty() { label } else { name };
                let url = self.refs.get(&key.to_lowercase())?;
                Some((url.clone(), ref_close + 1))
            }
            _ => {
                let url = self.refs.get(&label.to_lowercase())?;
                Some((url.clone(), after))
            }
        }
    }

    fn html(
        &mut self,
        i: usize,
        end: usize,
        style: InlineStyle,
        link: &Option<Arc<str>>,
    ) -> Option<usize> {
        let gt = i + self.text[i..end].find('>')?;
        let body = &self.text[i + 1..gt];
        if body.starts_with("http://")
            || body.starts_with("https://")
            || body.starts_with("mailto:")
        {
            let owner = i..gt + 1;
            let url: Arc<str> = Arc::from(body);
            self.push(i..i + 1, SegmentKind::Marker, style, link, owner.clone());
            self.push(i + 1..gt, SegmentKind::Text, style, &Some(url), i + 1..gt);
            self.push(gt..gt + 1, SegmentKind::Marker, style, link, owner);
            return Some(gt + 1);
        }
        let first = body.trim_start_matches('/').chars().next()?;
        if !first.is_ascii_alphabetic() && !body.starts_with("!--") {
            return None;
        }
        let tag = body.to_ascii_lowercase();
        let mut inner = style;
        let known = match tag.as_str() {
            "u" => {
                inner.underline = true;
                true
            }
            "kbd" => {
                inner.kbd = true;
                true
            }
            "mark" => {
                inner.highlight = true;
                true
            }
            "sup" => {
                inner.superscript = true;
                true
            }
            "sub" => {
                inner.subscript = true;
                true
            }
            "b" | "strong" => {
                inner.bold = true;
                true
            }
            "i" | "em" => {
                inner.italic = true;
                true
            }
            "s" | "del" => {
                inner.strikethrough = true;
                true
            }
            _ => false,
        };
        if known {
            let closing = format!("</{tag}>");
            let rest = self.text[gt + 1..end].to_ascii_lowercase();
            if let Some(rel) = rest.find(&closing) {
                let close = gt + 1 + rel;
                let owner = i..close + closing.len();
                self.push(i..gt + 1, SegmentKind::Marker, style, link, owner.clone());
                self.scan(gt + 1, close, inner, link.clone());
                self.push(
                    close..owner.end,
                    SegmentKind::Marker,
                    style,
                    link,
                    owner.clone(),
                );
                return Some(owner.end);
            }
        }
        self.push(i..gt + 1, SegmentKind::Html, style, link, i..gt + 1);
        Some(gt + 1)
    }

    fn simple_pair(
        &mut self,
        i: usize,
        n: usize,
        end: usize,
        outer: InlineStyle,
        inner: InlineStyle,
        link: &Option<Arc<str>>,
    ) -> Option<usize> {
        let delim = self.bytes[i];
        let body = i + n;
        if body >= end || self.bytes[body].is_ascii_whitespace() {
            return None;
        }
        let mut j = body;
        while j < end {
            match self.bytes[j] {
                b'\\' => j += 2,
                b'`' => {
                    let m = self.run_len(j, end);
                    j = self.find_code_close(j + m, end, m).unwrap_or(j) + m;
                }
                b'\n' => return None,
                // Super/subscript never spans words; this keeps `~` and `^` usable in prose.
                b' ' if n == 1 => return None,
                b if b == delim => {
                    let m = self.run_len(j, end);
                    if m == n && !self.bytes[j - 1].is_ascii_whitespace() {
                        let owner = i..j + n;
                        self.push(i..body, SegmentKind::Marker, outer, link, owner.clone());
                        self.scan(body, j, inner, link.clone());
                        self.push(j..j + n, SegmentKind::Marker, outer, link, owner);
                        return Some(j + n);
                    }
                    j += m;
                }
                _ => j += 1,
            }
        }
        None
    }

    fn emphasis(
        &mut self,
        i: usize,
        start: usize,
        end: usize,
        style: InlineStyle,
        link: &Option<Arc<str>>,
    ) -> Option<usize> {
        let delim = self.bytes[i];
        let run = self.run_len(i, end);
        let after = i + run;
        let next = self.text[after..end].chars().next()?;
        if next.is_whitespace() {
            return None;
        }
        if delim == b'_'
            && self.text[start..i]
                .chars()
                .next_back()
                .is_some_and(char::is_alphanumeric)
        {
            return None;
        }
        for n in (1..=run.min(3)).rev() {
            if let Some(close) = self.find_emphasis_close(i + n, end, delim, n) {
                let mut inner = style;
                inner.italic |= n != 2;
                inner.bold |= n >= 2;
                let owner = i..close + n;
                self.push(i..i + n, SegmentKind::Marker, style, link, owner.clone());
                self.scan(i + n, close, inner, link.clone());
                self.push(close..close + n, SegmentKind::Marker, style, link, owner);
                return Some(close + n);
            }
        }
        None
    }

    fn find_emphasis_close(&self, body: usize, end: usize, delim: u8, n: usize) -> Option<usize> {
        let mut j = body;
        while j < end {
            match self.bytes[j] {
                b'\\' => j += 2,
                b'`' => {
                    let m = self.run_len(j, end);
                    j = self.find_code_close(j + m, end, m).unwrap_or(j) + m;
                }
                b if b == delim => {
                    let m = self.run_len(j, end);
                    let closes = j > body
                        && !self.bytes[j - 1].is_ascii_whitespace()
                        && (delim == b'*'
                            || !self.text[j + m..end]
                                .chars()
                                .next()
                                .is_some_and(char::is_alphanumeric));
                    // `*a **b** c*`: a run of two never closes a single, and vice versa; a run
                    // of three closes either, leaving the rest to the inner construct.
                    if closes && (m == n || (m == 3 && n < 3)) {
                        return Some(j + m - n);
                    }
                    j += m;
                }
                _ => j += 1,
            }
        }
        None
    }
}

fn char_len(first: u8) -> usize {
    match first {
        0xF0.. => 4,
        0xE0.. => 3,
        0xC0.. => 2,
        _ => 1,
    }
}

fn decode_entity(name: &str) -> Option<char> {
    if let Some(num) = name.strip_prefix('#') {
        let code = match num.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => num.parse().ok()?,
        };
        return char::from_u32(code).filter(|c| !c.is_control());
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "copy" => '©',
        "reg" => '®',
        "trade" => '™',
        "hellip" => '…',
        "mdash" => '—',
        "ndash" => '–',
        "middot" => '·',
        "times" => '×',
        "larr" => '←',
        "rarr" => '→',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn visible(text: &str) -> String {
        let refs = collect_link_refs("[ref1]: https://example.org \"T\"");
        let segs = scan_inline(text, &refs);
        let mut at = 0;
        for s in &segs {
            assert_eq!(s.range.start, at, "gap in {text:?}: {segs:?}");
            assert!(text.is_char_boundary(s.range.end));
            at = s.range.end;
        }
        assert_eq!(at, text.len(), "tail missing in {text:?}");
        segs.iter()
            .map(|s| match &s.kind {
                SegmentKind::Marker => String::new(),
                SegmentKind::Replaced(r) => r.clone(),
                SegmentKind::Math(m) => format!("<{m}>"),
                SegmentKind::Image { alt, .. } => format!("[{alt}]"),
                SegmentKind::Text | SegmentKind::Html => text[s.range.clone()].to_string(),
            })
            .collect()
    }

    #[test]
    fn hides_markers_and_covers_every_byte() {
        for (src, want) in [
            ("a **b** c", "a b c"),
            ("***x*** ~~y~~ ==z==", "x y z"),
            ("**a *b***", "a b"),
            ("*a **b** c*", "a b c"),
            ("snake_case_name", "snake_case_name"),
            ("2 * 3 * 4", "2 * 3 * 4"),
            ("**未闭合", "**未闭合"),
            ("**\"引号\"**紧接中文", "\"引号\"紧接中文"),
            ("`a * b` X^2^ H~2~O", "a * b X2 H2O"),
            ("\\*x\\* \\$5\\$", "*x* $5$"),
            ("$E = mc^2$ costs $5", "<E = mc^2> costs $5"),
            ("[a **b**](u \"t\") [Ref][ref1]", "a b Ref"),
            ("[broken][nope]", "[broken][nope]"),
            ("![测试](a.png)", "[测试]"),
            (":rocket: :nope: 10:30:20", "🚀 :nope: 10:30:20"),
            ("&amp; &#x1F600; &bogus;", "& 😀 &bogus;"),
            ("<u>a</u> <kbd>S</kbd> <x>", "a S <x>"),
            ("句子[^note1]。", "句子note1。"),
            ("<https://e.com>", "https://e.com"),
        ] {
            assert_eq!(visible(src), want, "source {src:?}");
        }
    }

    #[test]
    fn bare_urls_stop_before_punctuation() {
        let segs = scan_inline("见 https://e.com/a?b=1。后文", &LinkRefs::new());
        let link = segs.iter().find(|s| s.link.is_some()).unwrap();
        assert_eq!(link.link.as_deref(), Some("https://e.com/a?b=1"));
    }

    #[test]
    fn never_panics_on_unbalanced_syntax() {
        let alphabet = [
            '*', '_', '`', '$', '[', ']', '(', ')', '\\', '~', '中', ' ', '<', '!',
        ];
        let mut state = 7usize;
        for _ in 0..4000 {
            let s: String = (0..14)
                .map(|_| {
                    state = state.wrapping_mul(1_103_515_245).wrapping_add(12345);
                    alphabet[(state >> 16) % alphabet.len()]
                })
                .collect();
            visible(&s);
        }
    }
}
