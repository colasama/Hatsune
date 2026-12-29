//! Find and replace within the active document.

use crate::state::search::find_all;
use crate::views::editor::Chase;
use crate::views::icons::{Icon, icon};
use crate::views::input::{InputEvent, TextInput};
use crate::views::motion::PANEL;
use crate::views::palette::Palette;
use crate::views::window::{HatsuneWindow, new_input};
use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, Focusable, InteractiveElement, IntoElement,
    MouseButton, ParentElement, StatefulInteractiveElement, Styled, Window, div, px,
};
use std::ops::Range;

/// Find bar state.
pub struct FindBar {
    /// Shown or closing.
    pub open: bool,
    replacing: bool,
    query: Entity<TextInput>,
    replacement: Entity<TextInput>,
    case: bool,
    matches: Vec<Range<usize>>,
    current: Option<usize>,
    t: f32,
}

impl FindBar {
    /// Create a hidden find bar.
    pub fn new(palette: Palette, cx: &mut Context<HatsuneWindow>) -> Self {
        Self {
            open: false,
            replacing: false,
            query: new_input("查找", palette, cx),
            replacement: new_input("替换为", palette, cx),
            case: false,
            matches: Vec::new(),
            current: None,
            t: 0.0,
        }
    }

    /// Query field.
    pub fn query(&self) -> &Entity<TextInput> {
        &self.query
    }

    /// Replacement field.
    pub fn replacement(&self) -> &Entity<TextInput> {
        &self.replacement
    }

    /// Matches to highlight.
    pub fn matches(&self) -> &[Range<usize>] {
        if self.open { &self.matches } else { &[] }
    }

    /// The match being visited.
    pub fn current_range(&self) -> Option<Range<usize>> {
        self.matches().get(self.current?).cloned()
    }

    /// Update field colours.
    pub fn set_palette(&self, palette: Palette, cx: &mut App) {
        for input in [&self.query, &self.replacement] {
            input.update(cx, |i, _| i.palette = palette);
        }
    }

    /// Advance the slide animation.
    pub fn animate(&mut self, dt: f32) -> bool {
        PANEL.step(&mut self.t, f32::from(u8::from(self.open)), dt, 0.01)
    }
}

impl HatsuneWindow {
    /// Show the find bar, seeding it with the selection.
    pub fn open_find(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.state.tabs.active_tab() else {
            return;
        };
        let selected = tab.editor.selected_text().to_string();
        self.find.open = true;
        self.find.replacing = replace;
        self.find.query.update(cx, |input, cx| {
            if !selected.is_empty() && !selected.contains('\n') {
                let end = selected.len();
                input.set(selected, 0..end, cx);
            } else {
                input.select_all(cx);
            }
        });
        let focus = self.find.query.focus_handle(cx);
        window.focus(&focus, cx);
        self.search(cx);
        self.nearest_match(false, cx);
    }

    /// Hide the find bar and return to the document.
    pub fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find.open = false;
        window.focus(&self.editor_focus.clone(), cx);
        cx.notify();
    }

    fn search(&mut self, cx: &App) {
        let query = self.find.query.read(cx).text().to_string();
        let Some(tab) = self.state.tabs.active_tab() else {
            return;
        };
        self.find.matches = find_all(tab.editor.source(), &query, self.find.case);
        self.find.current = None;
    }

    /// Recompute matches after an edit.
    pub fn refresh_matches(&mut self) {
        if !self.find.open {
            return;
        }
        // Edits move matches; they are found again on the next frame that needs them.
        self.find.matches.clear();
        self.find.current = None;
        self.find.t = self.find.t.min(0.999);
    }

    /// Go to the first match at or after the caret.
    fn nearest_match(&mut self, scroll: bool, cx: &mut Context<Self>) {
        let Some(tab) = self.state.tabs.active_tab() else {
            return;
        };
        let from = tab.editor.selection().start;
        let n = self.find.matches.len();
        let i = self.find.matches.partition_point(|m| m.start < from);
        self.find.current = (n > 0).then_some(if i < n { i } else { 0 });
        if scroll {
            self.visit_match(cx);
        }
        cx.notify();
    }

    fn visit_match(&mut self, cx: &mut Context<Self>) {
        if let Some(range) = self.find.current_range()
            && let Some(e) = self.editor()
        {
            e.ed.set_cursor(range.start, range.end);
            e.pane.clear_goal();
            e.pane.chase(Chase::Caret);
        }
        cx.notify();
    }

    /// Visit the next or previous match.
    pub fn step_match(&mut self, forward: bool, cx: &mut Context<Self>) {
        if !self.find.open {
            self.find.open = true;
        }
        if self.find.matches.is_empty() {
            self.search(cx);
        }
        let n = self.find.matches.len();
        if n == 0 {
            cx.notify();
            return;
        }
        match self.find.current {
            Some(i) => {
                self.find.current = Some((i + if forward { 1 } else { n - 1 }) % n);
                self.visit_match(cx);
            }
            None => self.nearest_match(true, cx),
        }
    }

    /// React to typing in the query field.
    pub fn on_find_query(
        &mut self,
        _: &Entity<TextInput>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Changed => {
                self.search(cx);
                self.nearest_match(true, cx);
            }
            InputEvent::Submit(back) => self.step_match(!back, cx),
            InputEvent::Step(n) => self.step_match(*n > 0, cx),
            InputEvent::Tab => {
                self.find.replacing = true;
                let focus = self.find.replacement.focus_handle(cx);
                window.focus(&focus, cx);
                cx.notify();
            }
        }
    }

    /// React to keys in the replacement field.
    pub fn on_find_replacement(
        &mut self,
        _: &Entity<TextInput>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Submit(_) => self.replace_one(cx),
            InputEvent::Step(n) => self.step_match(*n > 0, cx),
            InputEvent::Tab => {
                let focus = self.find.query.focus_handle(cx);
                window.focus(&focus, cx);
            }
            InputEvent::Changed => {}
        }
    }

    fn replace_one(&mut self, cx: &mut Context<Self>) {
        let with = self.find.replacement.read(cx).text().to_string();
        let Some(range) = self.find.current_range() else {
            self.step_match(true, cx);
            return;
        };
        if let Some(e) = self.editor()
            && !e.ed.is_locked()
        {
            e.ed.replace_range(range.clone(), &with);
        }
        self.search(cx);
        self.nearest_match(true, cx);
    }

    fn replace_all(&mut self, cx: &mut Context<Self>) {
        let with = self.find.replacement.read(cx).text().to_string();
        self.search(cx);
        let matches = std::mem::take(&mut self.find.matches);
        let (Some(first), Some(last)) = (matches.first(), matches.last()) else {
            return;
        };
        let span = first.start..last.end;
        let count = matches.len();
        if let Some(e) = self.editor()
            && !e.ed.is_locked()
        {
            // One edit, so one undo restores everything.
            let source = e.ed.source().clone();
            let mut out = String::new();
            let mut at = span.start;
            for m in &matches {
                out.push_str(&source[at..m.start]);
                out.push_str(&with);
                at = m.end;
            }
            e.ed.replace_range(span, &out);
            self.say(format!("已替换 {count} 处"), None, cx);
        }
        self.search(cx);
        cx.notify();
    }

    /// Floating find panel.
    pub fn find_view(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.find.t <= 0.0 && !self.find.open {
            return None;
        }
        if self.find.open && self.find.matches.is_empty() {
            self.search(cx);
        }
        let p = self.palette;
        let n = self.find.matches.len();
        let count = match self.find.current {
            Some(i) => format!("{}/{n}", i + 1),
            None => n.to_string(),
        };
        let field = |input: &Entity<TextInput>| {
            div()
                .flex_1()
                .px(px(9.0))
                .py(px(4.0))
                .rounded(px(6.0))
                .bg(p.surface_hover)
                .child(input.clone())
        };
        let text_button = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(6.0))
                .text_color(p.text_muted)
                .hover(|s| s.bg(p.surface_hover).text_color(p.text))
                .active(|s| s.bg(p.surface_active))
                .cursor_pointer()
                .child(label)
        };
        let case = self.find.case;
        let query_row = div()
            .flex()
            .items_center()
            .gap(px(2.0))
            .child(
                field(&self.find.query).flex().items_center().child(
                    div()
                        .flex_none()
                        .pl(px(6.0))
                        .text_size(px(11.5))
                        .text_color(if n == 0 {
                            p.status_error
                        } else {
                            p.text_subtle
                        })
                        .children((!self.find.query.read(cx).text().is_empty()).then_some(count)),
                ),
            )
            .child(
                text_button("find-case", "Aa")
                    .when_on(case, |s| s.bg(p.accent_muted).text_color(p.accent))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.find.case = !this.find.case;
                        this.search(cx);
                        this.nearest_match(true, cx);
                    })),
            )
            .child(self.icon_button(
                "find-prev",
                Icon::ArrowUp,
                false,
                cx.listener(|this, _, _, cx| this.step_match(false, cx)),
            ))
            .child(self.icon_button(
                "find-next",
                Icon::ArrowDown,
                false,
                cx.listener(|this, _, _, cx| this.step_match(true, cx)),
            ))
            .child(self.icon_button(
                "find-close",
                Icon::Close,
                false,
                cx.listener(|this, _, window, cx| this.close_find(window, cx)),
            ));
        let mut panel = div()
            .absolute()
            .top(px(8.0 - 14.0 * (1.0 - self.find.t)))
            .right(px(20.0))
            .w(px(372.0))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .p(px(7.0))
            .rounded(px(10.0))
            .bg(p.background)
            .border_1()
            .border_color(p.border)
            .shadow_lg()
            .opacity(self.find.t)
            .occlude()
            .child(query_row);
        if self.find.replacing {
            panel = panel.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.0))
                    .child(field(&self.find.replacement))
                    .child(
                        text_button("replace-one", "替换")
                            .on_click(cx.listener(|this, _, _, cx| this.replace_one(cx))),
                    )
                    .child(
                        text_button("replace-all", "全部")
                            .on_click(cx.listener(|this, _, _, cx| this.replace_all(cx))),
                    ),
            );
        }
        Some(panel.into_any_element())
    }

    /// Square icon button used across the shell.
    pub fn icon_button(
        &self,
        id: &'static str,
        kind: Icon,
        on: bool,
        click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> AnyElement {
        let p = self.palette;
        div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(26.0))
            .rounded(px(6.0))
            .when_on(on, |s| s.bg(p.surface_active))
            .hover(|s| s.bg(p.surface_hover))
            .active(|s| s.bg(p.surface_active))
            .cursor_pointer()
            .child(icon(kind, 16.0, if on { p.accent } else { p.text_muted }))
            // Most of these sit on the title bar, where a press would start moving the window.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(click)
            .into_any_element()
    }
}

/// Conditional styling.
pub trait WhenOn: Sized {
    /// Apply `f` if `on`.
    fn when_on(self, on: bool, f: impl FnOnce(Self) -> Self) -> Self {
        if on { f(self) } else { self }
    }
}

impl<T: Styled> WhenOn for T {}
