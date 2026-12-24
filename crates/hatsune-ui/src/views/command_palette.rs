//! Command Palette (`Ctrl+Shift+P`) and Quick Open (`Ctrl+P`) overlay.

use crate::app::{ActiveOverlay, AppState};
use crate::views::window::hex_to_rgba;
use gpui::{IntoElement, ParentElement, Styled, div, px};

/// Render the active overlay palette if open.
pub fn render_overlay(app: &AppState) -> Option<impl IntoElement> {
    if app.overlay == ActiveOverlay::None {
        return None;
    }
    let theme = &app.theme;
    let surface = hex_to_rgba(&theme.colors.surface);
    let border = hex_to_rgba(&theme.colors.border);
    let text = hex_to_rgba(&theme.colors.text);
    let muted = hex_to_rgba(&theme.colors.text_muted);

    let mut panel = div()
        .flex()
        .flex_col()
        .w(px(480.0))
        .bg(surface)
        .border_1()
        .border_color(border)
        .rounded(px(8.0))
        .p(px(10.0))
        .gap(px(6.0))
        .text_color(text);

    let header = match app.overlay {
        ActiveOverlay::CommandPalette => format!("> {}", app.overlay_query),
        ActiveOverlay::QuickOpen => format!("Open: {}", app.overlay_query),
        ActiveOverlay::None => String::new(),
    };
    panel = panel.child(
        div()
            .px(px(8.0))
            .py(px(6.0))
            .border_b_1()
            .border_color(border)
            .text_size(px(13.0))
            .child(header),
    );

    match app.overlay {
        ActiveOverlay::CommandPalette => {
            for cmd in app
                .fuzzy_search_commands(&app.overlay_query)
                .into_iter()
                .take(8)
            {
                panel = panel.child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_between()
                        .px(px(8.0))
                        .py(px(4.0))
                        .text_size(px(13.0))
                        .child(cmd.title)
                        .child(div().text_color(muted).child(cmd.shortcut)),
                );
            }
        }
        ActiveOverlay::QuickOpen => {
            for file in app
                .fuzzy_search_files(&app.overlay_query)
                .into_iter()
                .take(10)
            {
                panel = panel.child(
                    div()
                        .px(px(8.0))
                        .py(px(4.0))
                        .text_size(px(13.0))
                        .child(file.as_str().to_string()),
                );
            }
        }
        ActiveOverlay::None => {}
    }

    Some(panel)
}
