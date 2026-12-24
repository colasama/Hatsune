//! Minimalist tab bar with external file arrow badge (`↗`).

use crate::app::AppState;
use crate::views::window::hex_to_rgba;
use gpui::{IntoElement, ParentElement, Styled, div, px};

/// Render the top document tab bar.
pub fn render_tab_bar(app: &AppState) -> impl IntoElement {
    let theme = &app.theme;
    let surface = hex_to_rgba(&theme.colors.surface);
    let active_bg = hex_to_rgba(&theme.colors.background);
    let border = hex_to_rgba(&theme.colors.border);
    let text = hex_to_rgba(&theme.colors.text);
    let muted = hex_to_rgba(&theme.colors.text_muted);
    let ext_badge = hex_to_rgba(&theme.colors.external_badge);

    let mut bar = div()
        .flex()
        .flex_row()
        .items_center()
        .h(px(36.0))
        .w_full()
        .bg(surface)
        .border_b_1()
        .border_color(border)
        .px(px(8.0))
        .gap(px(4.0));

    for (idx, tab) in app.tabs.tabs.iter().enumerate() {
        let is_active = idx == app.tabs.active;
        let is_ext = tab.origin.is_external();
        let mut item = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(5.0))
            .px(px(10.0))
            .py(px(5.0))
            .rounded(px(5.0))
            .text_size(px(13.0))
            .text_color(if is_ext { muted } else { text });

        if is_active {
            item = item.bg(active_bg).border_1().border_color(border);
        }

        item = item.child(tab.origin.display_name());
        if is_ext {
            item = item.child(div().text_color(ext_badge).child("↗"));
        }
        bar = bar.child(item);
    }

    bar
}
