//! What the document looks like on screen, independent of any graphics backend.
//!
//! The source is split into [`Unit`]s (a top-level block, or a single line between blocks), and
//! every source line becomes a [`DisplayLine`]: the visible string plus a map between source
//! and display offsets. Only the construct touched by the caret shows its Markdown syntax.

use crate::state::editor_state::EditorState;
use crate::state::lines::{LinePrefix, Marker, heading_prefix};
use hatsune_core::EditorMode;
use hatsune_markdown::{
    BlockKind, DiagramKind, InlineStyle, LinkRefs, SafeHtmlKind, SegmentKind, TableAlign,
    scan_inline,
};
use hatsune_render::{HighlightSpan, SyntaxToken, highlight_code};
use std::ops::Range;
use std::sync::Arc;

/// Kind of layout a [`Unit`] needs.
#[derive(Debug, Clone, PartialEq)]
pub enum UnitKind {
    /// Paragraphs, headings, lists, quotes, and lines between blocks.
    Text,
    /// A blank line that merely separates two blocks.
    Gap,
    /// Fenced or indented code.
    Code {
        /// Language tag.
        lang: Option<String>,
        /// Whether the first and last lines are fences.
        fenced: bool,
    },
    /// Display math.
    Math(String),
    /// Mermaid, flow, or sequence diagram.
    Diagram(DiagramKind, String),
    /// GFM table.
    Table(Vec<TableAlign>),
    /// Front matter and raw HTML.
    Raw,
    /// Standalone `<img>`.
    HtmlImage {
        /// Image target.
        src: String,
        /// Alternative text.
        alt: String,
        /// Explicit width.
        width: Option<u32>,
    },
    /// Horizontal rule.
    Rule,
    /// `[TOC]`.
    Toc,
    /// One line in source mode.
    Source,
}

/// An independently laid out slice of the document.
#[derive(Debug, Clone, PartialEq)]
pub struct Unit {
    /// Layout kind.
    pub kind: UnitKind,
    /// Source lines covered.
    pub lines: Range<usize>,
    /// Source bytes covered, without the final newline.
    pub span: Range<usize>,
    /// Index of the top-level block, if any.
    pub block: Option<usize>,
}

/// Colour role of a display span.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// Regular text.
    Text,
    /// Markdown syntax shown because the caret touches it.
    Marker,
    /// Secondary text.
    Muted,
    /// Hyperlink.
    Link,
    /// LaTeX source.
    Math,
    /// Space reserved for an inline image.
    Placeholder,
    /// Highlighted code.
    Syntax(SyntaxToken),
}

/// A run of display text with uniform style.
#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    /// Length in display bytes.
    pub len: usize,
    /// Inline style flags.
    pub style: InlineStyle,
    /// Colour role.
    pub tone: Tone,
}

/// Correspondence between a source range and a display range.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    /// Source bytes, relative to the line start.
    pub src: Range<usize>,
    /// Display bytes.
    pub disp: Range<usize>,
    /// Whether offsets map one to one.
    pub literal: bool,
    /// Link target.
    pub link: Option<Arc<str>>,
}

/// The visible form of one source line (or table cell).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DisplayLine {
    /// Visible text.
    pub text: String,
    /// Styling covering `text`.
    pub spans: Vec<Span>,
    /// Source mapping, in order.
    pub pieces: Vec<Piece>,
    /// Images shown below the line as `(url, alt)`.
    pub images: Vec<(String, String)>,
    /// Rendered formulas: display range of the placeholder and LaTeX source.
    pub math: Vec<(Range<usize>, String)>,
    /// Source bytes hung into the left margin (an active heading's `## `).
    pub hang: usize,
}

impl DisplayLine {
    fn push(&mut self, src: Range<usize>, shown: &str, literal: bool, span: Span) {
        let start = self.text.len();
        self.text.push_str(shown);
        self.pieces.push(Piece {
            src,
            disp: start..self.text.len(),
            literal,
            link: None,
        });
        if !shown.is_empty() {
            self.spans.push(span);
        }
    }

    /// Display offset of a source offset.
    pub fn to_display(&self, src: usize) -> usize {
        for p in &self.pieces {
            if src <= p.src.end {
                return if p.literal {
                    p.disp.start + src.saturating_sub(p.src.start)
                } else if src == p.src.end {
                    p.disp.end
                } else {
                    p.disp.start
                };
            }
        }
        self.text.len()
    }

    /// Source offset of a display offset.
    pub fn to_source(&self, disp: usize) -> usize {
        let visible = |p: &&Piece| !p.disp.is_empty() && disp <= p.disp.end;
        match self.pieces.iter().find(visible) {
            Some(p) if p.literal => p.src.start + (disp - p.disp.start.min(disp)),
            Some(p) if disp * 2 < p.disp.start + p.disp.end => p.src.start,
            Some(p) => p.src.end,
            None => self.pieces.last().map_or(0, |p| p.src.end),
        }
    }

    /// Link target under a display offset.
    pub fn link_at(&self, disp: usize) -> Option<&Arc<str>> {
        self.pieces
            .iter()
            .find(|p| p.disp.contains(&disp))
            .and_then(|p| p.link.as_ref())
    }

    /// Plain literal line in a single tone.
    pub fn literal(text: &str, tone: Tone, style: InlineStyle) -> Self {
        let mut line = Self::default();
        let len = text.len();
        line.push(0..len, text, true, Span { len, style, tone });
        line
    }
}

/// What the caret currently uncovers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reveal {
    /// Hide all syntax.
    Nothing,
    /// Show the constructs touching this offset (relative to the text being built).
    At(usize),
    /// Show all syntax.
    Everything,
}

impl Reveal {
    fn touches(self, owner: &Range<usize>) -> bool {
        match self {
            Self::Nothing => false,
            Self::At(o) => owner.start <= o && o <= owner.end,
            Self::Everything => true,
        }
    }

    /// Restrict to a sub-range, making the offset relative to it.
    pub fn within(self, range: &Range<usize>) -> Self {
        match self {
            Self::At(o) if range.start <= o && o <= range.end => Self::At(o - range.start),
            Self::At(_) => Self::Nothing,
            other => other,
        }
    }
}

/// Block structure painted around a text line.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Decor {
    /// Number of quote bars.
    pub quotes: usize,
    /// List nesting depth (`1` for a top-level item).
    pub depth: usize,
    /// Bullet or number.
    pub marker: Option<Marker>,
    /// Checkbox state.
    pub task: Option<bool>,
    /// Heading level.
    pub heading: Option<u8>,
    /// Literal code or math nested inside a list or quote.
    pub raw: bool,
}

/// One line of a text unit.
#[derive(Debug, Clone, PartialEq)]
pub struct TextLine {
    /// Offset of the line inside its unit.
    pub base: usize,
    /// Structure around the text.
    pub decor: Decor,
    /// Visible content.
    pub line: DisplayLine,
}

/// Split the document into units that together cover every source line.
pub fn units(ed: &EditorState) -> Vec<Unit> {
    let count = ed.line_starts().len();
    let line_unit = |l: usize, kind: UnitKind| Unit {
        kind,
        lines: l..l + 1,
        span: ed.line_range(l),
        block: None,
    };
    if ed.mode == EditorMode::Source {
        return (0..count).map(|l| line_unit(l, UnitKind::Source)).collect();
    }
    let gap = |l: usize| {
        let separates = l > 0
            && l + 1 < count
            && ed.line_range(l).is_empty()
            && !ed.source()[ed.line_range(l - 1)].trim().is_empty();
        line_unit(
            l,
            if separates {
                UnitKind::Gap
            } else {
                UnitKind::Text
            },
        )
    };

    let mut out = Vec::new();
    let mut next = 0;
    for (index, block) in ed.parsed.blocks.iter().enumerate() {
        let first = ed.line_of(block.span.start).max(next);
        let mut last = ed.line_of(block.span.end.saturating_sub(1).max(block.span.start));
        // Some blocks claim the blank lines after them; the caret needs those as plain lines.
        while last > first && ed.source()[ed.line_range(last)].trim().is_empty() {
            last -= 1;
        }
        if last < first {
            continue;
        }
        out.extend((next..first).map(gap));
        let kind = match &block.kind {
            BlockKind::CodeBlock { lang, fenced, .. } => UnitKind::Code {
                lang: lang.clone(),
                fenced: *fenced,
            },
            BlockKind::MathBlock { latex } => UnitKind::Math(latex.clone()),
            BlockKind::Diagram { kind, source } => UnitKind::Diagram(*kind, source.clone()),
            BlockKind::Table { alignments, .. } => UnitKind::Table(alignments.clone()),
            BlockKind::HtmlBlock {
                safe_kind: Some(SafeHtmlKind::Image { src, alt, width }),
                ..
            } => UnitKind::HtmlImage {
                src: src.clone(),
                alt: alt.clone(),
                width: *width,
            },
            BlockKind::HtmlBlock { .. } | BlockKind::FrontMatter { .. } => UnitKind::Raw,
            BlockKind::ThematicBreak => UnitKind::Rule,
            BlockKind::Toc => UnitKind::Toc,
            _ => UnitKind::Text,
        };
        out.push(Unit {
            kind,
            lines: first..last + 1,
            span: ed.line_range(first).start..ed.line_range(last).end,
            block: Some(index),
        });
        next = last + 1;
    }
    out.extend((next..count).map(gap));
    out
}

/// Number of placeholder characters needed for a formula, or `None` while it is not rendered.
pub type MathWidth<'a> = &'a dyn Fn(&str) -> Option<usize>;

/// Character used to reserve room for inline formulas. It never breaks across lines.
pub const PLACEHOLDER: char = '\u{a0}';

/// Build the visible form of inline Markdown. `skip` leading bytes are structural and hidden.
pub fn inline_line(
    text: &str,
    skip: usize,
    reveal: Reveal,
    refs: &LinkRefs,
    math: MathWidth<'_>,
) -> DisplayLine {
    let mut line = DisplayLine::default();
    let plain = InlineStyle::default();
    if skip > 0 {
        let span = Span {
            len: 0,
            style: plain,
            tone: Tone::Marker,
        };
        line.push(0..skip, "", false, span);
    }
    let body = &text[skip..];
    let reveal = match reveal {
        // A caret inside the hidden prefix reveals nothing.
        Reveal::At(o) if o < skip => Reveal::Nothing,
        Reveal::At(o) => Reveal::At(o - skip),
        r => r,
    };
    for seg in scan_inline(body, refs) {
        let src = seg.range.start + skip..seg.range.end + skip;
        let raw = &body[seg.range.clone()];
        let shown = reveal.touches(&seg.owner);
        let linked = seg.link.is_some();
        let mut style = seg.style;
        let mut add = |src, text: &str, literal, style: &InlineStyle, tone| {
            let span = Span {
                len: text.len(),
                style: *style,
                tone,
            };
            line.push(src, text, literal, span);
            if let Some(p) = line.pieces.last_mut() {
                p.link = seg.link.clone();
            }
        };
        match seg.kind {
            SegmentKind::Text => {
                let tone = if linked { Tone::Link } else { Tone::Text };
                let raised = style.superscript || style.subscript;
                match raised
                    .then(|| shift_script(raw, style.superscript))
                    .flatten()
                {
                    Some(small) if !shown => add(src, &small, false, &plain, tone),
                    _ => add(src, raw, true, &style, tone),
                }
            }
            SegmentKind::Marker if shown => {
                style.code = false;
                style.kbd = false;
                style.underline = false;
                add(src, raw, true, &style, Tone::Marker);
            }
            SegmentKind::Marker => add(src, "", false, &plain, Tone::Marker),
            SegmentKind::Replaced(_) if shown => add(src, raw, true, &style, Tone::Marker),
            SegmentKind::Replaced(value) => {
                let tone = if linked { Tone::Link } else { Tone::Text };
                let small = style
                    .superscript
                    .then(|| shift_script(&value, true))
                    .flatten();
                add(src, small.as_deref().unwrap_or(&value), false, &plain, tone);
            }
            SegmentKind::Math(latex) => match math(&latex).filter(|_| !shown) {
                Some(n) => {
                    let blank: String = std::iter::repeat_n(PLACEHOLDER, n.max(1)).collect();
                    add(src, &blank, false, &plain, Tone::Placeholder);
                    let end = line.text.len();
                    line.math.push((end - blank.len()..end, latex));
                }
                None => add(src, raw, true, &style, Tone::Math),
            },
            SegmentKind::Image { url, alt } => {
                add(
                    src,
                    if shown { raw } else { "" },
                    shown,
                    &plain,
                    Tone::Marker,
                );
                line.images.push((url, alt));
            }
            SegmentKind::Html => add(src, raw, true, &style, Tone::Muted),
        }
    }
    line
}

/// Lines of a [`UnitKind::Text`] or [`UnitKind::Gap`] unit.
pub fn text_lines(
    ed: &EditorState,
    unit: &Unit,
    reveal: Reveal,
    math: MathWidth<'_>,
) -> Vec<TextLine> {
    let source = ed.source();
    let block = unit.block.map(|i| &ed.parsed.blocks[i]);
    let level = match block.map(|b| &b.kind) {
        Some(BlockKind::Heading { level, .. }) => Some(*level),
        _ => None,
    };
    let is_quote = matches!(block.map(|b| &b.kind), Some(BlockKind::Quote));
    let mut stack: Vec<usize> = Vec::new();
    let mut last_quotes = 0;
    let mut nested = Vec::new().into_iter();
    let mut out = Vec::new();
    for l in unit.lines.clone() {
        let range = ed.line_range(l);
        let text = &source[range.clone()];
        let base = range.start - unit.span.start;
        let raw = level.is_none() && unit.block.is_some() && ed.is_raw_line(l);
        if raw {
            let line = nested.next().or_else(|| {
                nested = nested_code(ed, unit, l, last_quotes, reveal).into_iter();
                nested.next()
            });
            let decor = Decor {
                quotes: last_quotes,
                depth: stack.len(),
                raw,
                ..Decor::default()
            };
            let line = line.unwrap_or_default();
            out.push(TextLine { base, decor, line });
            continue;
        }
        let reveal = reveal.within(&(base..base + text.len()));
        let prefix = ed.prefix_of(l);
        let mut decor = Decor {
            quotes: prefix.quotes,
            marker: prefix.marker,
            task: prefix.task,
            ..Decor::default()
        };
        if is_quote {
            if prefix.quotes == 0 {
                decor.quotes = last_quotes;
            }
            last_quotes = decor.quotes;
        }
        if prefix.marker.is_some() {
            while stack.last().is_some_and(|i| *i >= prefix.indent) {
                stack.pop();
            }
            stack.push(prefix.indent);
            decor.depth = stack.len();
        } else if !text.trim().is_empty() {
            decor.depth = stack.iter().filter(|i| **i < prefix.indent.max(1)).count();
        }

        let line = if let Some(level) = level {
            decor.heading = Some(level);
            match heading_prefix(text) {
                Some((_, len)) => {
                    let mut line = inline_line(text, len, reveal, &ed.refs, math);
                    line.hang = if reveal == Reveal::Nothing { 0 } else { len };
                    line
                }
                // The underline of a setext heading.
                None if l > unit.lines.start && l + 1 == unit.lines.end => {
                    decor.heading = None;
                    DisplayLine::literal(text, Tone::Marker, InlineStyle::default())
                }
                None => inline_line(text, 0, reveal, &ed.refs, math),
            }
        } else if let Some((level, len)) = heading_prefix(&text[prefix.len..]) {
            decor.heading = Some(level as u8);
            let marker = prefix.len..prefix.len + len;
            if reveal.touches(&(marker.start..text.len())) {
                inline_line(text, prefix.len, reveal, &ed.refs, math)
            } else {
                inline_line(text, marker.end, reveal, &ed.refs, math)
            }
        } else if unit.block.is_none() && !text.trim().is_empty() {
            // Link reference definitions are not blocks.
            DisplayLine::literal(text, Tone::Muted, InlineStyle::default())
        } else {
            inline_line(text, prefix.len, reveal, &ed.refs, math)
        };
        out.push(TextLine { base, decor, line });
    }
    out
}

/// Lines of the code block starting at line `first` inside a list or quote, without the quote
/// markers and indentation of its container.
fn nested_code(
    ed: &EditorState,
    unit: &Unit,
    first: usize,
    quotes: usize,
    reveal: Reveal,
) -> Vec<DisplayLine> {
    let line = |l: usize| &ed.source()[ed.line_range(l)];
    let skip_quotes = |text: &str| {
        let mut at = 0;
        for _ in 0..quotes {
            let rest = text[at..].trim_start_matches(' ');
            let Some(rest) = rest.strip_prefix('>') else {
                break;
            };
            at = text.len() - rest.strip_prefix(' ').unwrap_or(rest).len();
        }
        at
    };
    let spaces = |text: &str| text.len() - text.trim_start_matches(' ').len();
    let head = line(first);
    let indent = spaces(&head[skip_quotes(head)..]);
    let hidden = |text: &str| {
        let at = skip_quotes(text);
        at + spaces(&text[at..]).min(indent)
    };
    let opening = head[hidden(head)..].trim_end();
    let mark: String = opening
        .chars()
        .take_while(|c| opening.starts_with(*c) && matches!(c, '`' | '~'))
        .collect();
    let fenced = mark.len() >= 3;
    let is_close = |l: usize| {
        let text = line(l);
        let t = text[hidden(text)..].trim();
        t.starts_with(&mark) && t.trim_start_matches(&mark[..1]).is_empty()
    };
    let mut end = first + 1;
    let mut closed = false;
    while end < unit.lines.end && ed.is_raw_line(end) && !closed {
        closed = fenced && is_close(end);
        end += 1;
    }

    let fence = |l: usize| fenced && (l == first || (closed && l + 1 == end));
    let mut body = String::new();
    for l in (first..end).filter(|l| !fence(*l)) {
        let text = line(l);
        body.push_str(&text[hidden(text)..]);
        body.push('\n');
    }
    let lang = opening[mark.len()..].split_whitespace().next();
    let highlights = highlight_code(lang.filter(|_| fenced), &body);
    let span =
        ed.line_range(first).start - unit.span.start..ed.line_range(end - 1).end - unit.span.start;
    let active = !matches!(reveal.within(&span), Reveal::Nothing);

    let mut at = 0;
    (first..end)
        .map(|l| {
            let text = line(l);
            let lead = hidden(text);
            let shown = &text[lead..];
            let style = InlineStyle::default();
            let mut out = DisplayLine::default();
            let mut span = Span {
                len: 0,
                style,
                tone: if active {
                    Tone::Marker
                } else {
                    Tone::Placeholder
                },
            };
            out.push(0..lead, "", false, span.clone());
            span.len = shown.len();
            out.push(lead..text.len(), shown, true, span.clone());
            if !fence(l) {
                out.spans = tinted(&highlights, at..at + shown.len());
                at += shown.len() + 1;
            }
            out
        })
        .collect()
}

/// Spans covering `range` of some highlighted code.
fn tinted(highlights: &[HighlightSpan], range: Range<usize>) -> Vec<Span> {
    let span = |len, tone| Span {
        len,
        style: InlineStyle::default(),
        tone,
    };
    let mut out = Vec::new();
    let mut at = range.start;
    let from = highlights.partition_point(|h| h.range.end <= range.start);
    for h in &highlights[from..] {
        if h.range.start >= range.end {
            break;
        }
        let (start, end) = (h.range.start.max(at), h.range.end.min(range.end));
        if start < end {
            if start > at {
                out.push(span(start - at, Tone::Text));
            }
            out.push(span(end - start, Tone::Syntax(h.token)));
            at = end;
        }
    }
    if at < range.end {
        out.push(span(range.end - at, Tone::Text));
    }
    out
}

/// Lines of a code, raw, math, or diagram unit shown as source.
pub fn code_lines(ed: &EditorState, unit: &Unit, active: bool) -> Vec<TextLine> {
    let source = &ed.source()[unit.span.clone()];
    let lang = match &unit.kind {
        UnitKind::Code { lang, .. } => lang.as_deref(),
        UnitKind::Math(_) => Some("latex"),
        _ => None,
    };
    let has_fences = match unit.kind {
        UnitKind::Code { fenced, .. } => fenced,
        _ => !matches!(unit.kind, UnitKind::Raw | UnitKind::HtmlImage { .. }),
    };
    let last = unit.lines.len() - 1;
    let mut rows: Vec<Range<usize>> = Vec::with_capacity(unit.lines.len());
    for l in unit.lines.clone() {
        let r = ed.line_range(l);
        rows.push(r.start - unit.span.start..r.end - unit.span.start);
    }
    let closed = last > 0 && {
        let t = source[rows[last].clone()].trim();
        t.starts_with("```") || t.starts_with("~~~") || t == "$$"
    };
    let body = if has_fences {
        let start = rows.get(1).map_or(source.len(), |r| r.start);
        let end = if closed {
            rows[last].start
        } else {
            source.len()
        };
        start..end.max(start)
    } else {
        0..source.len()
    };
    let highlights = highlight_code(lang, &source[body.clone()]);

    rows.iter()
        .enumerate()
        .map(|(i, r)| {
            let text = &source[r.clone()];
            let is_fence = has_fences && (i == 0 || (i == last && closed));
            let line = if is_fence {
                let tone = if active {
                    Tone::Marker
                } else {
                    Tone::Placeholder
                };
                DisplayLine::literal(text, tone, InlineStyle::default())
            } else {
                let mut line = DisplayLine::literal(text, Tone::Text, InlineStyle::default());
                // `body` starts at a line boundary, and the closing fence is not part of it.
                line.spans = tinted(&highlights, r.start - body.start..r.end - body.start);
                line
            };
            TextLine {
                base: r.start,
                decor: Decor {
                    raw: true,
                    ..Decor::default()
                },
                line,
            }
        })
        .collect()
}

/// A line of source mode: verbatim text with its syntax tinted.
pub fn source_line(ed: &EditorState, unit: &Unit) -> TextLine {
    let text = &ed.source()[unit.span.clone()];
    let l = unit.lines.start;
    let mut decor = Decor::default();
    let line = if ed.is_raw_line(l) {
        DisplayLine::literal(text, Tone::Text, InlineStyle::default())
    } else {
        let p = LinePrefix::parse(text);
        let heading = heading_prefix(&text[p.len..]);
        decor.heading = heading.map(|(level, _)| level as u8);
        let lead = p.len + heading.map_or(0, |(_, len)| len);
        let mut line = DisplayLine::default();
        let span = Span {
            len: lead,
            style: InlineStyle::default(),
            tone: Tone::Marker,
        };
        line.push(0..lead, &text[..lead], true, span);
        let rest = inline_line(&text[lead..], 0, Reveal::Everything, &ed.refs, &|_| None);
        line.text.push_str(&rest.text);
        line.spans.extend(rest.spans);
        line.pieces.extend(rest.pieces.into_iter().map(|p| Piece {
            src: p.src.start + lead..p.src.end + lead,
            disp: p.disp.start + lead..p.disp.end + lead,
            ..p
        }));
        line
    };
    TextLine {
        base: 0,
        decor,
        line,
    }
}

/// Map text to Unicode super/subscript characters, if every character has one.
fn shift_script(text: &str, up: bool) -> Option<String> {
    const FROM: &str = "0123456789+-=()";
    const UP: &str = "⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁼⁽⁾";
    const DOWN: &str = "₀₁₂₃₄₅₆₇₈₉₊₋₌₍₎";
    const FROM_LETTERS: &str = "abcdefghijklmnoprstuvwxyz";
    const UP_LETTERS: &str = "ᵃᵇᶜᵈᵉᶠᵍʰⁱʲᵏˡᵐⁿᵒᵖʳˢᵗᵘᵛʷˣʸᶻ";
    text.chars()
        .map(|c| {
            if let Some(i) = FROM.chars().position(|f| f == c) {
                return (if up { UP } else { DOWN }).chars().nth(i);
            }
            if !up {
                return match c {
                    'a' => Some('ₐ'),
                    'e' => Some('ₑ'),
                    'i' => Some('ᵢ'),
                    'n' => Some('ₙ'),
                    'o' => Some('ₒ'),
                    'x' => Some('ₓ'),
                    _ => None,
                };
            }
            let i = FROM_LETTERS.chars().position(|f| f == c)?;
            UP_LETTERS.chars().nth(i)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(text: &str, reveal: Reveal) -> DisplayLine {
        inline_line(text, 0, reveal, &LinkRefs::new(), &|_| Some(3))
    }

    #[test]
    fn hides_syntax_until_touched() {
        let src = "a **b** c";
        let line = build(src, Reveal::Nothing);
        assert_eq!(line.text, "a b c");
        assert_eq!(line.to_display(8), 4);
        assert_eq!(line.to_source(4), 8);
        assert_eq!(build(src, Reveal::At(0)).text, "a b c");
        assert_eq!(build(src, Reveal::At(2)).text, src);
        assert_eq!(build(src, Reveal::At(7)).text, src);
    }

    #[test]
    fn spans_always_cover_the_text() {
        for src in [
            "a **b *c* d** `e` ~~f~~ ==g== $x^2$ :smile: [h](u) ![i](j) x^2^ H~2~O[^1] <u>k</u>",
            "",
            "plain 中文 text",
        ] {
            for reveal in [Reveal::Nothing, Reveal::Everything, Reveal::At(4)] {
                let line = build(src, reveal);
                let total: usize = line.spans.iter().map(|s| s.len).sum();
                assert_eq!(total, line.text.len(), "{src} {reveal:?}");
                let mut at = 0;
                for p in &line.pieces {
                    assert_eq!(p.src.start, at);
                    at = p.src.end;
                }
                assert_eq!(at, src.len());
            }
        }
    }

    #[test]
    fn scripts_and_formulas_are_replaced() {
        assert_eq!(build("x^2^", Reveal::Nothing).text, "x²");
        assert_eq!(build("H~2~O", Reveal::Nothing).text, "H₂O");
        let line = build("a $x$ b", Reveal::Nothing);
        assert_eq!(line.math.len(), 1);
        assert_eq!(line.text.chars().filter(|c| *c == PLACEHOLDER).count(), 3);
    }
}
