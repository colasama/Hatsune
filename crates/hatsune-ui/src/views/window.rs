//! Main GPUI window view assembling Welcome screen or Sidebar + TabBar + Editor + StatusBar.

use crate::app::AppState;
use crate::views::{command_palette, editor, onboarding, sidebar, status_bar, tab_bar, welcome};
use gpui::{Context, IntoElement, ParentElement, Render, Rgba, Styled, Window, div, rgba};
use hatsune_render::parse_hex_color;

/// Convert a `#RRGGBB` / `#RRGGBBAA` theme hex string into a GPUI `Rgba`.
pub fn hex_to_rgba(hex: &str) -> Rgba {
    let (r, g, b, a) = parse_hex_color(hex).unwrap_or((128, 128, 128, 255));
    let packed = ((r as u32) << 24) | ((g as u32) << 16) | ((b as u32) << 8) | (a as u32);
    rgba(packed)
}

/// Root GPUI view wrapping [`AppState`].
pub struct HatsuneWindow {
    /// Application state.
    pub state: AppState,
}

impl HatsuneWindow {
    /// Create a new root window view from an initialized [`AppState`].
    pub fn new(state: AppState) -> Self {
        Self { state }
    }
}

impl Render for HatsuneWindow {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        if self.state.is_welcome() {
            return div()
                .size_full()
                .child(welcome::render_welcome(&self.state.theme));
        }

        let show_sidebar = self
            .state
            .workspace_state
            .as_ref()
            .map(|ws| ws.sidebar_visible)
            .unwrap_or(false);

        let mut main_col = div()
            .flex()
            .flex_col()
            .flex_1()
            .size_full()
            .child(tab_bar::render_tab_bar(&self.state));

        if let Some(banner) = onboarding::render_notice_banner(&self.state) {
            main_col = main_col.child(banner);
        }

        main_col = main_col
            .child(editor::render_editor(&self.state))
            .child(status_bar::render_status_bar(&self.state));

        let mut root = div().flex().flex_row().size_full();
        if show_sidebar {
            root = root.child(sidebar::render_sidebar(&self.state));
        }
        root = root.child(main_col);

        if let Some(overlay) = command_palette::render_overlay(&self.state) {
            root = root.child(overlay);
        }

        root
    }
}
