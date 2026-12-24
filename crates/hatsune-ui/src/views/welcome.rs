//! Minimalist Welcome screen: only two primary actions ("选择文件夹" and "打开文件").

use crate::views::window::hex_to_rgba;
use gpui::{IntoElement, ParentElement, Styled, div, px};
use hatsune_render::Theme;

/// Render the centered Welcome view.
pub fn render_welcome(theme: &Theme) -> impl IntoElement {
    let bg = hex_to_rgba(&theme.colors.background);
    let surface = hex_to_rgba(&theme.colors.surface);
    let border = hex_to_rgba(&theme.colors.border);
    let text = hex_to_rgba(&theme.colors.text);
    let muted = hex_to_rgba(&theme.colors.text_muted);
    let accent = hex_to_rgba(&theme.colors.accent);

    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .size_full()
        .bg(bg)
        .text_color(text)
        .gap(px(20.0))
        .child(div().text_size(px(24.0)).child("Hatsune"))
        .child(
            div()
                .text_size(px(13.0))
                .text_color(muted)
                .child("把文件夹当作笔记本，把 .md 当作唯一真相"),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(12.0))
                .child(
                    div()
                        .px(px(18.0))
                        .py(px(10.0))
                        .rounded(px(6.0))
                        .bg(accent)
                        .text_color(hex_to_rgba("#ffffff"))
                        .child("选择文件夹"),
                )
                .child(
                    div()
                        .px(px(18.0))
                        .py(px(10.0))
                        .rounded(px(6.0))
                        .bg(surface)
                        .border_1()
                        .border_color(border)
                        .text_color(text)
                        .child("打开文件"),
                ),
        )
}
