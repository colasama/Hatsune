//! First screen: open something, or pick up where you left off.

use crate::actions::AppAction;
use crate::views::window::HatsuneWindow;
use gpui::{
    Context, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, div, px, white,
};

impl HatsuneWindow {
    /// Render the welcome screen.
    pub fn welcome(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = self.palette;
        let button = |id: &'static str, label: &'static str, main: bool| {
            div()
                .id(id)
                .px(px(18.0))
                .py(px(8.0))
                .rounded(px(8.0))
                .cursor_pointer()
                .bg(if main { p.accent } else { p.surface_hover })
                .text_color(if main { white() } else { p.text })
                .hover(|s| s.opacity(0.88))
                .active(|s| s.opacity(0.75))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(label)
        };
        let recents: Vec<_> = self
            .state
            .config
            .recent_workspaces
            .iter()
            .filter(|r| r.is_dir())
            .take(5)
            .cloned()
            .collect();
        let mut list = div().flex().flex_col().w(px(280.0));
        for (i, path) in recents.into_iter().enumerate() {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            list = list.child(
                div()
                    .id(i)
                    .px(px(12.0))
                    .py(px(7.0))
                    .rounded(px(7.0))
                    .text_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(p.surface_hover))
                    .active(|s| s.bg(p.surface_active))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(name)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_folder(&path, window, cx);
                    })),
            );
        }
        self.drag_area("welcome")
            .size_full()
            .track_focus(&self.editor_focus)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(26.0))
            .child(
                div()
                    .text_size(px(30.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Hatsune"),
            )
            .child(
                div()
                    .flex()
                    .gap(px(10.0))
                    .child(
                        button("open-folder", "打开文件夹", true).on_click(cx.listener(
                            |this, _, window, cx| this.run(AppAction::OpenWorkspace, window, cx),
                        )),
                    )
                    .child(button("open-file", "打开文件", false).on_click(cx.listener(
                        |this, _, window, cx| this.run(AppAction::OpenExternalFile, window, cx),
                    ))),
            )
            .child(list)
    }
}
