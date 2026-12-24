//! Minimalist status bar: single save-state colored dot + optional word count.

use crate::app::AppState;
use crate::state::SaveVisualState;
use crate::views::window::hex_to_rgba;
use gpui::{IntoElement, ParentElement, Styled, div, px};

/// Render the bottom status bar.
pub fn render_status_bar(app: &AppState) -> impl IntoElement {
    let theme = &app.theme;
    let border = hex_to_rgba(&theme.colors.border);
    let muted = hex_to_rgba(&theme.colors.text_muted);

    let (dot_hex, words_text) = if let Some(tab) = app.tabs.active_tab() {
        let hex = match tab.editor.save_state {
            SaveVisualState::Saved => &theme.colors.status_saved,
            SaveVisualState::Dirty => &theme.colors.status_dirty,
            SaveVisualState::Recovered | SaveVisualState::Conflict => &theme.colors.status_conflict,
            SaveVisualState::ErrorOrReadOnly => &theme.colors.status_error,
        };
        let stats = tab.editor.stats();
        (hex.as_str(), format!("{} 字", stats.words))
    } else {
        (theme.colors.status_saved.as_str(), String::new())
    };

    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .h(px(26.0))
        .w_full()
        .px(px(12.0))
        .border_t_1()
        .border_color(border)
        .text_size(px(11.5))
        .text_color(muted)
        .child(
            div()
                .w(px(8.0))
                .h(px(8.0))
                .rounded(px(4.0))
                .bg(hex_to_rgba(dot_hex)),
        )
        .child(words_text)
}
