//! Tab strip, merged with the window title bar.

use crate::actions::AppAction;
use crate::state::editor_state::SaveVisualState;
use crate::views::find_bar::WhenOn;
use crate::views::icons::{Icon, icon};
use crate::views::sidebar::DragLabel;
use crate::views::window::{BAR, HatsuneWindow};
use gpui::{
    AnyElement, AppContext, Context, Div, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Stateful, StatefulInteractiveElement, Styled, Window, WindowControlArea, div,
    px,
};
use hatsune_core::EditorMode;

struct DraggedTab(usize, String);

impl HatsuneWindow {
    /// Empty area that moves the window.
    pub fn drag_area(&self, id: &'static str) -> Stateful<Div> {
        div()
            .id(id)
            .window_control_area(WindowControlArea::Drag)
            .on_mouse_down(MouseButton::Left, |e, window, _| {
                if e.click_count == 2 {
                    window.titlebar_double_click();
                } else {
                    window.start_window_move();
                }
            })
    }

    /// Render the tab strip.
    pub fn tab_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let mac = cfg!(target_os = "macos") && !window.is_fullscreen();
        let has_workspace = self.state.workspace_state.is_some();
        // Make room for the window buttons as the sidebar slides away.
        let lights = if mac { 80.0 } else { 8.0 };
        let left = if has_workspace {
            8.0 + (lights - 8.0) * (1.0 - self.sidebar_t)
        } else {
            lights
        };
        let mut tabs = div()
            .id("tabs")
            .flex()
            .items_center()
            .gap(px(2.0))
            .min_w_0()
            .overflow_x_scroll()
            .track_scroll(&self.tabs_scroll);
        for i in 0..self.state.tabs.tabs.len() {
            tabs = tabs.child(self.tab(i, cx));
        }
        let mode = self.state.tabs.active_tab().map(|t| t.editor.mode);
        let mut bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.0))
            .h(px(BAR))
            .pl(px(left))
            .pr(px(10.0));
        if has_workspace && self.sidebar_t < 1.0 {
            bar = bar.child(div().opacity(1.0 - self.sidebar_t).child(self.icon_button(
                "show-sidebar",
                Icon::Sidebar,
                false,
                cx.listener(|this, _, window, cx| this.run(AppAction::ToggleSidebar, window, cx)),
            )));
        }
        bar = bar.child(tabs);
        if has_workspace {
            bar = bar.child(self.icon_button(
                "new-file",
                Icon::Plus,
                false,
                cx.listener(|this, _, window, cx| this.run(AppAction::NewFile, window, cx)),
            ));
        }
        bar = bar.child(
            self.drag_area("bar-space")
                .flex_1()
                .h_full()
                .min_w(px(24.0)),
        );
        if let Some(mode) = mode {
            bar = bar
                .child(self.icon_button(
                    "mode-source",
                    Icon::Code,
                    mode == EditorMode::Source,
                    cx.listener(|this, _, window, cx| {
                        this.run(AppAction::ToggleSourceMode, window, cx);
                    }),
                ))
                .child(self.icon_button(
                    "mode-reading",
                    Icon::Book,
                    mode == EditorMode::Reading,
                    cx.listener(|this, _, window, cx| {
                        this.run(AppAction::ToggleReadingMode, window, cx);
                    }),
                ));
        }
        div()
            .flex_none()
            .bg(p.background)
            .child(bar)
            .into_any_element()
    }

    fn tab(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let tab = &self.state.tabs.tabs[index];
        let on = index == self.state.tabs.active;
        let name = tab.origin.display_name();
        let name = name.strip_suffix(".md").unwrap_or(&name).to_string();
        let dot = match tab.editor.save_state {
            SaveVisualState::Saved => None,
            SaveVisualState::Dirty | SaveVisualState::Recovered => Some(p.text_subtle),
            SaveVisualState::Conflict => Some(p.status_conflict),
            SaveVisualState::ErrorOrReadOnly if tab.editor.save.read_only => None,
            SaveVisualState::ErrorOrReadOnly => Some(p.status_error),
        };
        let close = div()
            .id(("close", index))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(18.0))
            .rounded(px(5.0))
            .hover(|s| s.bg(p.surface_active))
            .children(dot.map(|c| {
                div()
                    .absolute()
                    .size(px(7.0))
                    .rounded_full()
                    .bg(c)
                    .group_hover("tab", |s| s.opacity(0.0))
            }))
            .child(
                div()
                    .opacity(if on && dot.is_none() { 1.0 } else { 0.0 })
                    .group_hover("tab", |s| s.opacity(1.0))
                    .child(icon(Icon::Close, 12.0, p.text_muted)),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.close_tab(index, window, cx);
            }));
        let colors = (p.surface_active, p.text);
        div()
            .id(("tab", index))
            .group("tab")
            .flex()
            // Tabs get narrower before the strip starts to scroll.
            .flex_shrink(1.0)
            .min_w(px(76.0))
            .items_center()
            .gap(px(5.0))
            .h(px(28.0))
            .max_w(px(200.0))
            .pl(px(11.0))
            .pr(px(5.0))
            .rounded(px(7.0))
            .text_color(if on { p.text } else { p.text_muted })
            .when_on(on, |s| s.bg(p.surface_hover))
            .hover(|s| s.bg(p.surface_hover))
            .cursor_pointer()
            .when_on(tab.origin.is_external(), |s| {
                s.child(icon(Icon::External, 12.0, p.external_badge))
            })
            .when_on(tab.editor.save.read_only, |s| {
                s.child(icon(Icon::Lock, 12.0, p.text_subtle))
            })
            .child(div().min_w_0().truncate().child(name.clone()))
            .child(close)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| this.activate_tab(index, window, cx)),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _, window, cx| this.close_tab(index, window, cx)),
            )
            .on_drag(DraggedTab(index, name), move |tab, _, _, cx| {
                let text = tab.1.clone();
                cx.new(|_| DragLabel { text, colors })
            })
            .drag_over::<DraggedTab>(move |s, _, _, _| s.bg(p.accent_muted))
            .on_drop(cx.listener(move |this, tab: &DraggedTab, _, cx| {
                this.state.tabs.reorder(tab.0, index);
                cx.notify();
            }))
            .into_any_element()
    }
}
