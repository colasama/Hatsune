//! Block-level WYSIWYG & Source mode editor view with virtual scrolling.

use crate::app::AppState;
use crate::views::window::hex_to_rgba;
use gpui::{IntoElement, ParentElement, Styled, div, px};
use hatsune_core::EditorMode;
use hatsune_markdown::{Block, BlockKind};

/// Render the centered, max-width constrained editor content area.
pub fn render_editor(app: &AppState) -> impl IntoElement {
    let theme = &app.theme;
    let bg = hex_to_rgba(&theme.colors.background);
    let text = hex_to_rgba(&theme.colors.text);
    let muted = hex_to_rgba(&theme.colors.text_muted);

    let mut outer = div()
        .flex()
        .flex_col()
        .items_center()
        .flex_1()
        .size_full()
        .bg(bg)
        .text_color(text)
        .p(px(24.0));

    let Some(tab) = app.tabs.active_tab() else {
        return outer.child(
            div()
                .text_color(muted)
                .text_size(px(14.0))
                .child("选择或新建一篇 Markdown 文档"),
        );
    };

    let mut column = div()
        .flex()
        .flex_col()
        .w(px(app.content_width))
        .gap(px(theme.spacing.block_gap));

    match tab.editor.mode {
        EditorMode::Source => {
            column = column.child(
                div()
                    .p(px(12.0))
                    .rounded(px(theme.spacing.code_radius))
                    .bg(hex_to_rgba(&theme.colors.code_bg))
                    .text_size(px(theme.typography.code_font_size * app.font_scale))
                    .child(tab.editor.text()),
            );
        }
        EditorMode::Wysiwyg | EditorMode::Reading => {
            let source = tab.editor.text();
            let start_block = tab.editor.scroll.block;
            let visible_end = (start_block + 60).min(tab.editor.parsed.blocks.len());
            for idx in start_block..visible_end {
                let block = &tab.editor.parsed.blocks[idx];
                let is_active =
                    tab.editor.mode == EditorMode::Wysiwyg && tab.editor.active_block == Some(idx);
                if is_active {
                    let s = block.span.start.min(source.len());
                    let e = block.span.end.min(source.len()).max(s);
                    column = column.child(
                        div()
                            .p(px(6.0))
                            .rounded(px(4.0))
                            .bg(hex_to_rgba(&theme.colors.surface))
                            .text_size(px(theme.typography.code_font_size * app.font_scale))
                            .child(source[s..e].to_string()),
                    );
                } else {
                    column = column.child(render_block_view(block, theme, app.font_scale));
                }
            }
        }
    }

    outer = outer.child(column);
    outer
}

fn render_block_view(
    block: &Block,
    theme: &hatsune_render::Theme,
    font_scale: f32,
) -> impl IntoElement {
    let base = theme.typography.base_font_size * font_scale;
    let text = hex_to_rgba(&theme.colors.text);
    let muted = hex_to_rgba(&theme.colors.text_muted);

    match &block.kind {
        BlockKind::Heading {
            level, text: title, ..
        } => {
            let scale = theme
                .typography
                .heading_scales
                .get((*level as usize).saturating_sub(1))
                .copied()
                .unwrap_or(1.0);
            div()
                .text_size(px(base * scale))
                .text_color(text)
                .child(title.clone())
        }
        BlockKind::Paragraph => {
            let joined: String = block.inlines.iter().map(|s| s.text.as_str()).collect();
            div().text_size(px(base)).text_color(text).child(joined)
        }
        BlockKind::CodeBlock { code, .. } => div()
            .p(px(12.0))
            .rounded(px(theme.spacing.code_radius))
            .bg(hex_to_rgba(&theme.colors.code_bg))
            .border_1()
            .border_color(hex_to_rgba(&theme.colors.code_border))
            .text_size(px(theme.typography.code_font_size * font_scale))
            .child(code.clone()),
        BlockKind::MathBlock { latex } => div()
            .flex()
            .justify_center()
            .p(px(10.0))
            .text_size(px(base))
            .text_color(text)
            .child(format!("$$ {latex} $$")),
        BlockKind::Diagram { kind, source } => div()
            .p(px(10.0))
            .rounded(px(theme.spacing.code_radius))
            .bg(hex_to_rgba(&theme.colors.surface))
            .border_1()
            .border_color(hex_to_rgba(&theme.colors.border))
            .text_size(px(12.0))
            .text_color(muted)
            .child(format!("[{kind:?} diagram]\n{source}")),
        BlockKind::Quote => {
            let inner: String = block
                .children
                .iter()
                .map(|c| {
                    c.inlines
                        .iter()
                        .map(|s| s.text.as_str())
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
                .join("\n");
            div()
                .pl(px(12.0))
                .border_l_2()
                .border_color(hex_to_rgba(&theme.colors.blockquote_border))
                .text_color(hex_to_rgba(&theme.colors.blockquote_text))
                .text_size(px(base))
                .child(inner)
        }
        BlockKind::ThematicBreak => div()
            .w_full()
            .h(px(1.0))
            .bg(hex_to_rgba(&theme.colors.border)),
        BlockKind::FrontMatter { entries, .. } => {
            let summary = entries
                .iter()
                .map(|(k, v)| format!("{k}: {v}"))
                .collect::<Vec<_>>()
                .join("  ·  ");
            div()
                .p(px(8.0))
                .rounded(px(4.0))
                .bg(hex_to_rgba(&theme.colors.surface))
                .text_size(px(12.0))
                .text_color(muted)
                .child(summary)
        }
        BlockKind::Toc => div()
            .p(px(8.0))
            .rounded(px(4.0))
            .bg(hex_to_rgba(&theme.colors.surface))
            .text_size(px(13.0))
            .text_color(muted)
            .child("Table of Contents"),
        _ => div().text_size(px(base)).text_color(muted).child(""),
    }
}
