//! Markdown parsing entry point: `parse(&str) -> ParsedDocument`.

use crate::ast::{
    Block, BlockKind, FootnoteDefInfo, Heading, InlinePayload, InlineSpan, InlineStyle, ListItem,
    ParsedDocument, SafeHtmlKind, TableAlign, fnv1a_64,
};
use crate::emoji::{TextOrEmoji, split_emoji_shortcodes};
use crate::options::typora_options;
use crate::preprocess::{
    NormalizedSource, classify_diagram_lang, is_toc_marker, parse_front_matter_entries,
};
use crate::spans::LineIndex;
use crate::toc::SlugGenerator;
use comrak::nodes::{AstNode, ListType, NodeValue, TableAlignment};
use comrak::{Arena, parse_document};
use std::collections::HashMap;
use std::ops::Range;

/// Parse a Markdown document into a [`ParsedDocument`] with exact source spans.
/// Never modifies the input string.
pub fn parse(source: &str) -> ParsedDocument {
    let norm = NormalizedSource::from_source(source);
    let line_index = LineIndex::new(&norm.text);
    let arena = Arena::new();
    let opts = typora_options();
    let root = parse_document(&arena, &norm.text, &opts);

    let mut ctx = BuildCtx {
        source,
        norm: &norm,
        line_index: &line_index,
        next_block_id: 0,
        slugs: SlugGenerator::default(),
        outline: Vec::new(),
        footnotes: Vec::new(),
        footnote_index_by_name: HashMap::new(),
        front_matter: None,
    };

    // First pass: register footnote definition names in order so forward references get numbers.
    collect_footnote_names(root, &mut ctx.footnote_index_by_name);

    let mut blocks = Vec::new();
    for child in root.children() {
        if let Some(block) = build_block(child, &mut ctx, true) {
            blocks.push(block);
        }
    }

    // Clamp top-level spans to guarantee non-overlapping monotonic invariants even on quirky comrak nodes.
    normalize_top_level_spans(&mut blocks, source.len());

    ParsedDocument {
        blocks,
        outline: ctx.outline,
        footnotes: ctx.footnotes,
        front_matter: ctx.front_matter,
        source_len: source.len(),
    }
}

/// Incremental re-parse helper: re-parses and preserves stable IDs for unchanged prefix/suffix blocks.
pub fn parse_incremental(
    old: &ParsedDocument,
    new_source: &str,
    _edited_range: Range<usize>,
) -> ParsedDocument {
    let mut fresh = parse(new_source);
    // Preserve block IDs for identical leading blocks so UI caches stay warm.
    for (new_b, old_b) in fresh.blocks.iter_mut().zip(old.blocks.iter()) {
        if new_b.content_hash == old_b.content_hash && new_b.span == old_b.span {
            new_b.id = old_b.id;
        } else {
            break;
        }
    }
    fresh
}

struct BuildCtx<'a> {
    source: &'a str,
    norm: &'a NormalizedSource,
    line_index: &'a LineIndex,
    next_block_id: usize,
    slugs: SlugGenerator,
    outline: Vec<Heading>,
    footnotes: Vec<FootnoteDefInfo>,
    footnote_index_by_name: HashMap<String, usize>,
    front_matter: Option<String>,
}

impl<'a> BuildCtx<'a> {
    fn alloc_id(&mut self) -> usize {
        let id = self.next_block_id;
        self.next_block_id += 1;
        id
    }

    fn node_span(&self, node: &'a AstNode<'a>) -> (Range<usize>, Range<usize>) {
        let sp = node.data.borrow().sourcepos;
        if sp.start.line == 0 || sp.end.line == 0 {
            return (0..0, 0..0);
        }
        let norm_range = self.line_index.sourcepos_to_range(
            sp.start.line,
            sp.start.column,
            sp.end.line,
            sp.end.column,
        );
        let orig_range = self.norm.map_range(norm_range);
        let line_range = sp.start.line.saturating_sub(1)..sp.end.line;
        (orig_range, line_range)
    }

    fn slice_hash(&self, span: &Range<usize>) -> u64 {
        let start = span.start.min(self.source.len());
        let end = span.end.min(self.source.len()).max(start);
        fnv1a_64(&self.source.as_bytes()[start..end])
    }
}

fn collect_footnote_names<'a>(node: &'a AstNode<'a>, map: &mut HashMap<String, usize>) {
    if let NodeValue::FootnoteDefinition(ref def) = node.data.borrow().value {
        let next = map.len() + 1;
        map.entry(def.name.clone()).or_insert(next);
    }
    for child in node.children() {
        collect_footnote_names(child, map);
    }
}

fn build_block<'a>(
    node: &'a AstNode<'a>,
    ctx: &mut BuildCtx<'a>,
    is_top_level: bool,
) -> Option<Block> {
    let (span, line_range) = ctx.node_span(node);
    let content_hash = ctx.slice_hash(&span);
    let value = node.data.borrow().value.clone();

    match value {
        NodeValue::FrontMatter(raw) => {
            let trimmed = raw
                .trim_start_matches("---")
                .trim_end_matches("---")
                .trim()
                .to_string();
            let entries = parse_front_matter_entries(&trimmed);
            ctx.front_matter = Some(trimmed.clone());
            let id = ctx.alloc_id();
            Some(Block {
                id,
                kind: BlockKind::FrontMatter {
                    raw: trimmed,
                    entries,
                },
                span,
                line_range,
                content_hash,
                inlines: Vec::new(),
                children: Vec::new(),
            })
        }
        NodeValue::Heading(nh) => {
            let inlines = collect_inlines(node, InlineStyle::default(), ctx);
            let plain = plain_text_from_inlines(&inlines);
            let slug = ctx.slugs.next_slug(&plain);
            let block_index = ctx.next_block_id;
            if is_top_level {
                ctx.outline.push(Heading {
                    level: nh.level,
                    text: plain.clone(),
                    slug: slug.clone(),
                    block_index,
                    span: span.clone(),
                });
            }
            let id = ctx.alloc_id();
            Some(Block {
                id,
                kind: BlockKind::Heading {
                    level: nh.level,
                    text: plain,
                    slug,
                },
                span,
                line_range,
                content_hash,
                inlines,
                children: Vec::new(),
            })
        }
        NodeValue::Paragraph => {
            let inlines = collect_inlines(node, InlineStyle::default(), ctx);
            // Detect standalone `[TOC]` marker
            if is_top_level
                && inlines.len() == 1
                && matches!(inlines[0].payload, InlinePayload::Text)
                && is_toc_marker(&inlines[0].text)
            {
                let id = ctx.alloc_id();
                return Some(Block {
                    id,
                    kind: BlockKind::Toc,
                    span,
                    line_range,
                    content_hash,
                    inlines: Vec::new(),
                    children: Vec::new(),
                });
            }
            // Detect standalone display math block inside a paragraph (`$$...$$`)
            if let Some(latex) = extract_standalone_display_math(node) {
                let id = ctx.alloc_id();
                return Some(Block {
                    id,
                    kind: BlockKind::MathBlock { latex },
                    span,
                    line_range,
                    content_hash,
                    inlines: Vec::new(),
                    children: Vec::new(),
                });
            }
            let id = ctx.alloc_id();
            Some(Block {
                id,
                kind: BlockKind::Paragraph,
                span,
                line_range,
                content_hash,
                inlines,
                children: Vec::new(),
            })
        }
        NodeValue::CodeBlock(ncb) => {
            let info = ncb.info.trim().to_string();
            let id = ctx.alloc_id();
            if ncb.fenced
                && let Some(dk) = classify_diagram_lang(&info)
            {
                return Some(Block {
                    id,
                    kind: BlockKind::Diagram {
                        kind: dk,
                        source: ncb.literal,
                    },
                    span,
                    line_range,
                    content_hash,
                    inlines: Vec::new(),
                    children: Vec::new(),
                });
            }
            if ncb.fenced && info.eq_ignore_ascii_case("math") {
                return Some(Block {
                    id,
                    kind: BlockKind::MathBlock {
                        latex: ncb.literal.trim().to_string(),
                    },
                    span,
                    line_range,
                    content_hash,
                    inlines: Vec::new(),
                    children: Vec::new(),
                });
            }
            let lang = info
                .split_whitespace()
                .next()
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string());
            Some(Block {
                id,
                kind: BlockKind::CodeBlock {
                    lang,
                    code: ncb.literal,
                    fenced: ncb.fenced,
                },
                span,
                line_range,
                content_hash,
                inlines: Vec::new(),
                children: Vec::new(),
            })
        }
        NodeValue::BlockQuote => {
            let mut children = Vec::new();
            for ch in node.children() {
                if let Some(b) = build_block(ch, ctx, false) {
                    children.push(b);
                }
            }
            let id = ctx.alloc_id();
            Some(Block {
                id,
                kind: BlockKind::Quote,
                span,
                line_range,
                content_hash,
                inlines: Vec::new(),
                children,
            })
        }
        NodeValue::List(nl) => {
            let mut items = Vec::new();
            for item_node in node.children() {
                let (item_span, _) = ctx.node_span(item_node);
                let task = match item_node.data.borrow().value {
                    NodeValue::TaskItem(ref ti) => Some(ti.symbol.is_some()),
                    _ => None,
                };
                let mut item_blocks = Vec::new();
                for ch in item_node.children() {
                    if let Some(b) = build_block(ch, ctx, false) {
                        item_blocks.push(b);
                    }
                }
                items.push(ListItem {
                    task,
                    blocks: item_blocks,
                    span: item_span,
                });
            }
            let id = ctx.alloc_id();
            Some(Block {
                id,
                kind: BlockKind::List {
                    ordered: nl.list_type == ListType::Ordered,
                    start: nl.start,
                    tight: nl.tight,
                    items,
                },
                span,
                line_range,
                content_hash,
                inlines: Vec::new(),
                children: Vec::new(),
            })
        }
        NodeValue::Table(nt) => {
            let alignments: Vec<TableAlign> = nt
                .alignments
                .iter()
                .map(|a| match a {
                    TableAlignment::None => TableAlign::None,
                    TableAlignment::Left => TableAlign::Left,
                    TableAlignment::Center => TableAlign::Center,
                    TableAlignment::Right => TableAlign::Right,
                })
                .collect();
            let mut header = Vec::new();
            let mut rows = Vec::new();
            for row_node in node.children() {
                let is_header = matches!(
                    row_node.data.borrow().value,
                    NodeValue::TableRow(ref tr) if tr.header
                );
                let mut cells = Vec::new();
                for cell_node in row_node.children() {
                    cells.push(collect_inlines(cell_node, InlineStyle::default(), ctx));
                }
                if is_header {
                    header = cells;
                } else {
                    rows.push(cells);
                }
            }
            let id = ctx.alloc_id();
            Some(Block {
                id,
                kind: BlockKind::Table {
                    alignments,
                    header,
                    rows,
                },
                span,
                line_range,
                content_hash,
                inlines: Vec::new(),
                children: Vec::new(),
            })
        }
        NodeValue::ThematicBreak(_) => {
            let id = ctx.alloc_id();
            Some(Block {
                id,
                kind: BlockKind::ThematicBreak,
                span,
                line_range,
                content_hash,
                inlines: Vec::new(),
                children: Vec::new(),
            })
        }
        NodeValue::HtmlBlock(nhb) => {
            let safe_kind = classify_safe_html_block(&nhb.literal);
            let id = ctx.alloc_id();
            Some(Block {
                id,
                kind: BlockKind::HtmlBlock {
                    html: nhb.literal,
                    safe_kind,
                },
                span,
                line_range,
                content_hash,
                inlines: Vec::new(),
                children: Vec::new(),
            })
        }
        NodeValue::FootnoteDefinition(nfd) => {
            let index = *ctx.footnote_index_by_name.get(&nfd.name).unwrap_or(&1);
            let mut children = Vec::new();
            for ch in node.children() {
                if let Some(b) = build_block(ch, ctx, false) {
                    children.push(b);
                }
            }
            let preview = children
                .iter()
                .map(|b| plain_text_from_inlines(&b.inlines))
                .collect::<Vec<_>>()
                .join(" ");
            ctx.footnotes.push(FootnoteDefInfo {
                name: nfd.name.clone(),
                index,
                text: preview,
            });
            let id = ctx.alloc_id();
            Some(Block {
                id,
                kind: BlockKind::FootnoteDef {
                    name: nfd.name,
                    index,
                },
                span,
                line_range,
                content_hash,
                inlines: Vec::new(),
                children,
            })
        }
        _ => None,
    }
}

fn extract_standalone_display_math<'a>(paragraph: &'a AstNode<'a>) -> Option<String> {
    let mut children = paragraph.children();
    let first = children.next()?;
    if children.next().is_some() {
        return None;
    }
    if let NodeValue::Math(ref nm) = first.data.borrow().value
        && nm.display_math
    {
        return Some(nm.literal.trim().to_string());
    }
    None
}

fn collect_inlines<'a>(
    parent: &'a AstNode<'a>,
    style: InlineStyle,
    ctx: &BuildCtx<'a>,
) -> Vec<InlineSpan> {
    let mut out = Vec::new();
    let mut active_style = style;

    for child in parent.children() {
        let (span, _) = ctx.node_span(child);
        let val = child.data.borrow().value.clone();
        match val {
            NodeValue::Text(t) => {
                // Only expand emoji shortcodes inside plain text (not code/math/URLs).
                if !active_style.code {
                    for seg in split_emoji_shortcodes(&t) {
                        match seg {
                            TextOrEmoji::Text(s) => out.push(InlineSpan {
                                range: span.clone(),
                                text: s.to_string(),
                                style: active_style,
                                payload: InlinePayload::Text,
                            }),
                            TextOrEmoji::Emoji { shortcode, unicode } => out.push(InlineSpan {
                                range: span.clone(),
                                text: unicode.to_string(),
                                style: active_style,
                                payload: InlinePayload::Emoji {
                                    shortcode: shortcode.to_string(),
                                    unicode: unicode.to_string(),
                                },
                            }),
                        }
                    }
                } else {
                    out.push(InlineSpan {
                        range: span,
                        text: t.to_string(),
                        style: active_style,
                        payload: InlinePayload::Text,
                    });
                }
            }
            NodeValue::SoftBreak => out.push(InlineSpan {
                range: span,
                text: "\n".to_string(),
                style: active_style,
                payload: InlinePayload::LineBreak { hard: false },
            }),
            NodeValue::LineBreak => out.push(InlineSpan {
                range: span,
                text: "\n".to_string(),
                style: active_style,
                payload: InlinePayload::LineBreak { hard: true },
            }),
            NodeValue::Code(nc) => {
                let mut code_style = active_style;
                code_style.code = true;
                out.push(InlineSpan {
                    range: span,
                    text: nc.literal,
                    style: code_style,
                    payload: InlinePayload::Text,
                });
            }
            NodeValue::Strong(_) => {
                let mut s = active_style;
                s.bold = true;
                out.extend(collect_inlines(child, s, ctx));
            }
            NodeValue::Emph(_) => {
                let mut s = active_style;
                s.italic = true;
                out.extend(collect_inlines(child, s, ctx));
            }
            NodeValue::Strikethrough(_) => {
                let mut s = active_style;
                s.strikethrough = true;
                out.extend(collect_inlines(child, s, ctx));
            }
            NodeValue::Highlight => {
                let mut s = active_style;
                s.highlight = true;
                out.extend(collect_inlines(child, s, ctx));
            }
            NodeValue::Superscript => {
                let mut s = active_style;
                s.superscript = true;
                out.extend(collect_inlines(child, s, ctx));
            }
            NodeValue::Subscript => {
                let mut s = active_style;
                s.subscript = true;
                out.extend(collect_inlines(child, s, ctx));
            }
            NodeValue::Link(nl) => {
                let inner = collect_inlines(child, active_style, ctx);
                let label = plain_text_from_inlines(&inner);
                out.push(InlineSpan {
                    range: span,
                    text: if label.is_empty() {
                        nl.url.clone()
                    } else {
                        label
                    },
                    style: active_style,
                    payload: InlinePayload::Link {
                        url: nl.url,
                        title: nl.title,
                    },
                });
            }
            NodeValue::Image(ni) => {
                let inner = collect_inlines(child, active_style, ctx);
                let alt = plain_text_from_inlines(&inner);
                out.push(InlineSpan {
                    range: span,
                    text: alt.clone(),
                    style: active_style,
                    payload: InlinePayload::Image {
                        url: ni.url,
                        alt,
                        title: ni.title,
                        width: None,
                    },
                });
            }
            NodeValue::Math(nm) => {
                out.push(InlineSpan {
                    range: span,
                    text: nm.literal.clone(),
                    style: active_style,
                    payload: InlinePayload::MathInline {
                        latex: nm.literal.trim().to_string(),
                    },
                });
            }
            NodeValue::FootnoteReference(nfr) => {
                let idx = ctx.footnote_index_by_name.get(&nfr.name).copied();
                out.push(InlineSpan {
                    range: span,
                    text: format!("[^{}]", nfr.name),
                    style: active_style,
                    payload: InlinePayload::FootnoteRef {
                        name: nfr.name,
                        index: idx,
                    },
                });
            }
            NodeValue::HtmlInline(raw) => {
                let lower = raw.trim().to_ascii_lowercase();
                if lower == "<br>" || lower == "<br/>" || lower == "<br />" {
                    out.push(InlineSpan {
                        range: span,
                        text: "\n".to_string(),
                        style: active_style,
                        payload: InlinePayload::LineBreak { hard: true },
                    });
                } else if lower == "<u>" {
                    active_style.underline = true;
                } else if lower == "</u>" {
                    active_style.underline = false;
                } else if lower == "<mark>" {
                    active_style.highlight = true;
                } else if lower == "</mark>" {
                    active_style.highlight = false;
                } else if lower == "<kbd>" {
                    active_style.kbd = true;
                } else if lower == "</kbd>" {
                    active_style.kbd = false;
                } else if lower == "<sup>" {
                    active_style.superscript = true;
                } else if lower == "</sup>" {
                    active_style.superscript = false;
                } else if lower == "<sub>" {
                    active_style.subscript = true;
                } else if lower == "</sub>" {
                    active_style.subscript = false;
                } else if lower.starts_with("<img ")
                    && let Some((src, alt, width)) = parse_img_tag(&raw)
                {
                    out.push(InlineSpan {
                        range: span,
                        text: alt.clone(),
                        style: active_style,
                        payload: InlinePayload::Image {
                            url: src,
                            alt,
                            title: String::new(),
                            width,
                        },
                    });
                } else {
                    out.push(InlineSpan {
                        range: span,
                        text: raw.clone(),
                        style: active_style,
                        payload: InlinePayload::HtmlInline { raw },
                    });
                }
            }
            _ => {
                out.extend(collect_inlines(child, active_style, ctx));
            }
        }
    }
    out
}

fn plain_text_from_inlines(inlines: &[InlineSpan]) -> String {
    let mut out = String::new();
    for s in inlines {
        out.push_str(&s.text);
    }
    out
}

fn classify_safe_html_block(html: &str) -> Option<SafeHtmlKind> {
    let lower = html.trim().to_ascii_lowercase();
    if lower.starts_with("<details") {
        let summary = extract_tag_inner(html, "summary").unwrap_or_else(|| "Details".to_string());
        return Some(SafeHtmlKind::Details { summary });
    }
    if lower.starts_with("<div")
        && let Some(align) = extract_attr(html, "align")
    {
        return Some(SafeHtmlKind::AlignedDiv { align });
    }
    if lower.starts_with("<img ")
        && let Some((src, alt, width)) = parse_img_tag(html)
    {
        return Some(SafeHtmlKind::Image { src, alt, width });
    }
    None
}

fn extract_tag_inner(html: &str, tag: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = lower.find(&open)? + open.len();
    let end = lower[start..].find(&close)? + start;
    Some(html[start..end].trim().to_string())
}

fn extract_attr(html: &str, attr: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let needle = format!("{attr}=");
    let idx = lower.find(&needle)? + needle.len();
    let rest = html[idx..].trim_start();
    if let Some(q) = rest.chars().next()
        && (q == '"' || q == '\'')
    {
        let inner = &rest[1..];
        let end = inner.find(q)?;
        return Some(inner[..end].to_string());
    }
    let end = rest
        .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
        .unwrap_or(rest.len());
    Some(rest[..end].to_string())
}

fn parse_img_tag(html: &str) -> Option<(String, String, Option<u32>)> {
    let src = extract_attr(html, "src")?;
    let alt = extract_attr(html, "alt").unwrap_or_default();
    let width =
        extract_attr(html, "width").and_then(|w| w.trim_end_matches("px").parse::<u32>().ok());
    Some((src, alt, width))
}

fn normalize_top_level_spans(blocks: &mut [Block], source_len: usize) {
    let mut prev_end = 0usize;
    for b in blocks.iter_mut() {
        let start = b.span.start.min(source_len).max(prev_end);
        let end = b.span.end.min(source_len).max(start);
        b.span = start..end;
        prev_end = end;
    }
}
