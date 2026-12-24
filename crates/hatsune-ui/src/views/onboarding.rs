//! Non-modal banners for save conflicts, crash recovery, and missing external files.

use crate::app::AppState;
use crate::views::window::hex_to_rgba;
use gpui::{IntoElement, ParentElement, Styled, div, px};

/// Render any active conflict/recovery notice for the current tab.
pub fn render_notice_banner(app: &AppState) -> Option<impl IntoElement> {
    let msg = app
        .tabs
        .active_tab()
        .and_then(|t| t.editor.status_message.clone())?;
    let theme = &app.theme;
    let bg = hex_to_rgba(&theme.colors.accent_muted);
    let text = hex_to_rgba(&theme.colors.text);

    Some(
        div()
            .w_full()
            .px(px(14.0))
            .py(px(6.0))
            .bg(bg)
            .text_color(text)
            .text_size(px(12.5))
            .child(msg),
    )
}
