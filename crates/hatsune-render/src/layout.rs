//! Block layout estimation for virtual scrolling and styled run preparation.

use crate::code::{HighlightSpan, highlight_code};
use crate::theme::Theme;
use hatsune_markdown::{Block, BlockKind, ParsedDocument};

/// Pre-computed layout metadata for a single top-level block (used for virtual scrolling).
#[derive(Debug, Clone)]
pub struct LayoutBlock {
    /// Top-level block index in `ParsedDocument::blocks`.
    pub block_index: usize,
    /// Stable block ID.
    pub block_id: usize,
    /// Estimated Y offset from top of document in logical pixels.
    pub y_offset: f32,
    /// Estimated (or measured) height in logical pixels.
    pub height: f32,
    /// Optional syntax highlight spans for `CodeBlock`.
    pub code_highlights: Vec<HighlightSpan>,
}

/// Compute initial vertical layout estimates for all top-level blocks in `doc`.
pub fn layout_document(
    doc: &ParsedDocument,
    theme: &Theme,
    content_width: f32,
) -> Vec<LayoutBlock> {
    let mut out = Vec::with_capacity(doc.blocks.len());
    let mut y = 0.0f32;
    let base_line = theme.typography.base_font_size * theme.typography.line_height;
    let chars_per_line = (content_width / (theme.typography.base_font_size * 0.55)).max(20.0);

    for (idx, block) in doc.blocks.iter().enumerate() {
        let code_highlights = match &block.kind {
            BlockKind::CodeBlock { lang, code, .. } => highlight_code(lang.as_deref(), code),
            _ => Vec::new(),
        };
        let height = estimate_block_height(block, theme, base_line, chars_per_line);
        out.push(LayoutBlock {
            block_index: idx,
            block_id: block.id,
            y_offset: y,
            height,
            code_highlights,
        });
        y += height + theme.spacing.block_gap;
    }
    out
}

fn estimate_block_height(block: &Block, theme: &Theme, base_line: f32, chars_per_line: f32) -> f32 {
    match &block.kind {
        BlockKind::Heading { level, text, .. } => {
            let scale = theme
                .typography
                .heading_scales
                .get((*level as usize).saturating_sub(1))
                .copied()
                .unwrap_or(1.0);
            let lines = ((text.chars().count() as f32) / (chars_per_line / scale))
                .ceil()
                .max(1.0);
            lines * theme.typography.base_font_size * scale * 1.35 + 8.0
        }
        BlockKind::Paragraph => {
            let char_count: usize = block.inlines.iter().map(|s| s.text.chars().count()).sum();
            let lines = ((char_count as f32) / chars_per_line).ceil().max(1.0);
            lines * base_line
        }
        BlockKind::CodeBlock { code, .. } => {
            let lines = code.lines().count().max(1) as f32;
            lines * (theme.typography.code_font_size * 1.5) + 24.0
        }
        BlockKind::MathBlock { .. } => 72.0,
        BlockKind::Diagram { .. } => 240.0,
        BlockKind::List { items, .. } => (items.len().max(1) as f32) * (base_line + 4.0),
        BlockKind::Quote => {
            let inner: f32 = block
                .children
                .iter()
                .map(|c| estimate_block_height(c, theme, base_line, chars_per_line * 0.9))
                .sum();
            inner.max(base_line) + 12.0
        }
        BlockKind::Table { rows, .. } => ((rows.len() + 1) as f32) * 34.0 + 12.0,
        BlockKind::ThematicBreak => 16.0,
        BlockKind::FrontMatter { entries, .. } => (entries.len().clamp(1, 8) as f32) * 22.0 + 20.0,
        BlockKind::Toc => 120.0,
        BlockKind::HtmlBlock { html, .. } => {
            let lines = html.lines().count().clamp(1, 12) as f32;
            lines * base_line
        }
        BlockKind::FootnoteDef { .. } => base_line + 8.0,
    }
}

/// Compute the visible `[start, end)` range of blocks for a viewport `[scroll_y, scroll_y + height]`
/// with `overscan_screens` screens above and below (default: 2 screens per spec).
pub fn visible_block_range(
    layouts: &[LayoutBlock],
    scroll_y: f32,
    viewport_height: f32,
    overscan_screens: f32,
) -> std::ops::Range<usize> {
    if layouts.is_empty() {
        return 0..0;
    }
    let margin = viewport_height * overscan_screens.max(0.0);
    let min_y = (scroll_y - margin).max(0.0);
    let max_y = scroll_y + viewport_height + margin;

    let start = layouts.partition_point(|b| b.y_offset + b.height < min_y);
    let end = layouts.partition_point(|b| b.y_offset <= max_y);
    start..end.max(start)
}
