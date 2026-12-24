//! Intermediate Markdown AST with source byte spans and Typora extensions.

use serde::{Deserialize, Serialize};
use std::ops::Range;

/// Complete parsed representation of a Markdown document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParsedDocument {
    /// Top-level blocks in document order with source byte spans.
    pub blocks: Vec<Block>,
    /// Heading outline extracted from the document.
    pub outline: Vec<Heading>,
    /// Collected footnote definitions in order of appearance.
    pub footnotes: Vec<FootnoteDefInfo>,
    /// Raw YAML front matter if present at the top of the document.
    pub front_matter: Option<String>,
    /// Total source byte length.
    pub source_len: usize,
}

impl ParsedDocument {
    /// Compute structural statistics used for status bar and fixture expectations.
    pub fn stats(&self, source: &str) -> DocumentStats {
        let mut stats = DocumentStats::default();
        self.count_blocks(&self.blocks, &mut stats);
        stats.headings = self.outline.len();
        stats.footnotes = self.footnotes.len();
        stats.chars = source.chars().count();
        stats.words = count_words(source);
        stats
    }

    fn count_blocks(&self, blocks: &[Block], stats: &mut DocumentStats) {
        for b in blocks {
            match &b.kind {
                BlockKind::MathBlock { .. } => stats.math_block += 1,
                BlockKind::Diagram { .. } => stats.diagrams += 1,
                BlockKind::CodeBlock { .. } => stats.code_blocks += 1,
                BlockKind::Table { header, rows, .. } => {
                    stats.tables += 1;
                    for cell in header {
                        count_inlines(cell, stats);
                    }
                    for row in rows {
                        for cell in row {
                            count_inlines(cell, stats);
                        }
                    }
                }
                BlockKind::List { items, .. } => {
                    for item in items {
                        self.count_blocks(&item.blocks, stats);
                    }
                }
                _ => {}
            }
            count_inlines(&b.inlines, stats);
            self.count_blocks(&b.children, stats);
        }
    }
}

fn count_inlines(inlines: &[InlineSpan], stats: &mut DocumentStats) {
    for span in inlines {
        match &span.payload {
            InlinePayload::MathInline { .. } => stats.math_inline += 1,
            InlinePayload::Image { .. } => stats.images += 1,
            InlinePayload::Link { .. } => stats.links += 1,
            InlinePayload::Emoji { .. } => stats.emojis += 1,
            _ => {}
        }
    }
}

/// Count words with CJK-awareness (each CJK ideograph counts as 1 word, Latin runs as 1 word).
pub fn count_words(text: &str) -> usize {
    let mut words = 0usize;
    let mut in_latin = false;
    for ch in text.chars() {
        if is_cjk(ch) {
            if in_latin {
                words += 1;
                in_latin = false;
            }
            words += 1;
        } else if ch.is_alphanumeric() {
            in_latin = true;
        } else if in_latin {
            words += 1;
            in_latin = false;
        }
    }
    if in_latin {
        words += 1;
    }
    words
}

fn is_cjk(ch: char) -> bool {
    matches!(
        ch as u32,
        0x4E00..=0x9FFF
            | 0x3400..=0x4DBF
            | 0x20000..=0x2A6DF
            | 0x3040..=0x30FF
            | 0xAC00..=0xD7AF
    )
}

/// Aggregated element and word counts for a parsed document.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentStats {
    /// Number of inline math spans.
    pub math_inline: usize,
    /// Number of display math blocks.
    pub math_block: usize,
    /// Number of diagram blocks (mermaid/flow/sequence).
    pub diagrams: usize,
    /// Number of regular code blocks.
    pub code_blocks: usize,
    /// Number of GFM tables.
    pub tables: usize,
    /// Number of footnote definitions.
    pub footnotes: usize,
    /// Number of headings.
    pub headings: usize,
    /// Number of images.
    pub images: usize,
    /// Number of links.
    pub links: usize,
    /// Number of emoji shortcodes resolved.
    pub emojis: usize,
    /// Word count (CJK-aware).
    pub words: usize,
    /// Unicode scalar count.
    pub chars: usize,
}

/// Heading entry in the document outline and `[TOC]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Heading {
    /// Heading level `1..=6`.
    pub level: u8,
    /// Plain heading text.
    pub text: String,
    /// Deduplicated Typora-compatible anchor slug.
    pub slug: String,
    /// Index of the top-level block in `ParsedDocument::blocks`.
    pub block_index: usize,
    /// Byte span in the original source.
    pub span: Range<usize>,
}

/// Collected footnote definition metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FootnoteDefInfo {
    /// Footnote label name (`[^name]`).
    pub name: String,
    /// 1-based display number.
    pub index: usize,
    /// Plain preview text.
    pub text: String,
}

/// A top-level or nested Markdown block with source mapping.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Block {
    /// Sequential block identifier.
    pub id: usize,
    /// Semantic block kind.
    pub kind: BlockKind,
    /// Byte offset range in the original source document.
    pub span: Range<usize>,
    /// 0-based line range `[start_line, end_line)`.
    pub line_range: Range<usize>,
    /// Fast FNV-1a hash of the block's raw source slice for incremental diffing.
    pub content_hash: u64,
    /// Inline spans belonging directly to this block (e.g. paragraph, heading).
    pub inlines: Vec<InlineSpan>,
    /// Nested child blocks (e.g. inside blockquotes or footnote definitions).
    pub children: Vec<Block>,
}

/// Diagram fence dialect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DiagramKind {
    /// Standard `mermaid` fence.
    Mermaid,
    /// Legacy Typora `flow` (flowchart.js) fence.
    Flow,
    /// Legacy Typora `sequence` (js-sequence-diagrams) fence.
    Sequence,
}

/// GFM table column alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TableAlign {
    /// Default / unspecified alignment.
    None,
    /// Left-aligned (`:--`).
    Left,
    /// Center-aligned (`:-:`).
    Center,
    /// Right-aligned (`--:`).
    Right,
}

/// A single item in an ordered, unordered, or task list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListItem {
    /// Task checkbox state: `Some(true)` = `[x]`, `Some(false)` = `[ ]`, `None` = normal item.
    pub task: Option<bool>,
    /// Nested blocks inside this list item.
    pub blocks: Vec<Block>,
    /// Byte span in the original source.
    pub span: Range<usize>,
}

/// Whitelisted safe HTML block wrappers supported in Typora mode.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SafeHtmlKind {
    /// `<details><summary>...</summary>...</details>`
    Details {
        /// Extracted summary label if present.
        summary: String,
    },
    /// `<div align="center|right|left">`
    AlignedDiv {
        /// Alignment value.
        align: String,
    },
    /// `<img ...>` standalone block
    Image {
        /// Image `src` attribute.
        src: String,
        /// Image `alt` attribute.
        alt: String,
        /// Optional explicit width in pixels.
        width: Option<u32>,
    },
}

/// Semantic kind of a Markdown block.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BlockKind {
    /// Regular paragraph.
    Paragraph,
    /// ATX or Setext heading (`1..=6`).
    Heading {
        /// Heading depth `1..=6`.
        level: u8,
        /// Plain text of the heading.
        text: String,
        /// Deduplicated anchor slug.
        slug: String,
    },
    /// Fenced or indented code block.
    CodeBlock {
        /// Optional language info string.
        lang: Option<String>,
        /// Raw code content.
        code: String,
        /// Whether it was fenced (``` / ~~~).
        fenced: bool,
    },
    /// Display math block (`$$...$$`).
    MathBlock {
        /// Raw LaTeX source.
        latex: String,
    },
    /// Diagram block (`mermaid`, `flow`, `sequence`).
    Diagram {
        /// Diagram dialect.
        kind: DiagramKind,
        /// Raw diagram source.
        source: String,
    },
    /// Ordered or unordered list.
    List {
        /// True for ordered list.
        ordered: bool,
        /// Starting index for ordered lists.
        start: usize,
        /// True if compact/tight list.
        tight: bool,
        /// List items.
        items: Vec<ListItem>,
    },
    /// Blockquote (`>`).
    Quote,
    /// GFM table.
    Table {
        /// Column alignments.
        alignments: Vec<TableAlign>,
        /// Header row cells.
        header: Vec<Vec<InlineSpan>>,
        /// Body rows.
        rows: Vec<Vec<Vec<InlineSpan>>>,
    },
    /// Horizontal rule (`---`, `***`, `___`).
    ThematicBreak,
    /// Raw HTML block (with optional safe whitelist classification).
    HtmlBlock {
        /// Raw HTML string.
        html: String,
        /// Safe HTML classification if whitelisted.
        safe_kind: Option<SafeHtmlKind>,
    },
    /// YAML front matter block at document start.
    FrontMatter {
        /// Raw YAML body (without `---` delimiters).
        raw: String,
        /// Parsed top-level `key: value` display pairs.
        entries: Vec<(String, String)>,
    },
    /// Typora `[TOC]` table of contents block.
    Toc,
    /// Footnote definition block (`[^id]: ...`).
    FootnoteDef {
        /// Footnote label.
        name: String,
        /// 1-based display index.
        index: usize,
    },
}

/// Inline text styling flags.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InlineStyle {
    /// Bold (`**...**`).
    pub bold: bool,
    /// Italic (`*...*`).
    pub italic: bool,
    /// Strikethrough (`~~...~~`).
    pub strikethrough: bool,
    /// Highlight (`==...==`).
    pub highlight: bool,
    /// Inline code (`` `...` ``).
    pub code: bool,
    /// Superscript (`^...^`).
    pub superscript: bool,
    /// Subscript (`~...~`).
    pub subscript: bool,
    /// Underline (`<u>...</u>`).
    pub underline: bool,
    /// Keyboard key (`<kbd>...</kbd>`).
    pub kbd: bool,
}

/// Semantic payload of an inline span.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum InlinePayload {
    /// Plain styled text.
    Text,
    /// Hyperlink.
    Link {
        /// Destination URL or relative path / `#anchor`.
        url: String,
        /// Optional link title.
        title: String,
    },
    /// Inline image.
    Image {
        /// Image URL or relative path.
        url: String,
        /// Alt text.
        alt: String,
        /// Optional title.
        title: String,
        /// Optional width from HTML `<img width="...">`.
        width: Option<u32>,
    },
    /// Inline LaTeX math (`$...$`).
    MathInline {
        /// Raw LaTeX source.
        latex: String,
    },
    /// Footnote reference (`[^id]`).
    FootnoteRef {
        /// Footnote label.
        name: String,
        /// Resolved 1-based index if definition exists.
        index: Option<usize>,
    },
    /// Resolved emoji shortcode (`:smile:`).
    Emoji {
        /// Shortcode without colons.
        shortcode: String,
        /// Unicode emoji sequence.
        unicode: String,
    },
    /// Soft or hard line break.
    LineBreak {
        /// True for hard break (`  \n`, `\\\n`, `<br>`).
        hard: bool,
    },
    /// Unhandled inline HTML fragment (rendered as muted source).
    HtmlInline {
        /// Raw HTML tag.
        raw: String,
    },
}

/// A styled inline span inside a block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InlineSpan {
    /// Byte range in original source (best-effort; empty if synthetic).
    pub range: Range<usize>,
    /// Display text of this span.
    pub text: String,
    /// Active inline styling flags.
    pub style: InlineStyle,
    /// Semantic payload.
    pub payload: InlinePayload,
}

/// Fast deterministic 64-bit FNV-1a hash for block content change detection.
pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}
