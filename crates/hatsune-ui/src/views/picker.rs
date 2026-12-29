//! Command palette, quick open, and workspace search share one keyboard-driven list.

use crate::actions::{AppAction, CommandDescriptor, shortcut_label};
use crate::app::{ActiveOverlay, AppState, SearchHit};
use crate::views::find_bar::WhenOn;
use crate::views::icons::{Icon, icon};
use crate::views::input::{InputEvent, TextInput};
use crate::views::motion::PANEL;
use crate::views::window::{HatsuneWindow, display_name, new_input};
use gpui::{
    AnyElement, AppContext, Context, Entity, Focusable, HighlightStyle, InteractiveElement,
    IntoElement, MouseButton, ParentElement, ScrollStrategy, StatefulInteractiveElement, Styled,
    StyledText, Subscription, Task, UniformListScrollHandle, Window, deferred, div, px,
    uniform_list,
};
use hatsune_core::{RelPath, Tag, TagManager};
use std::time::Duration;

const ROW: f32 = 34.0;

enum Entry {
    Command(&'static CommandDescriptor),
    File(RelPath),
    Hit(SearchHit),
    /// A tag and whether the document has it.
    Tag(Tag, bool),
    /// A tag to create, by name.
    NewTag(String),
}

/// Open picker.
pub struct Picker {
    kind: ActiveOverlay,
    /// Document whose tags are edited.
    target: Option<RelPath>,
    /// Query field.
    pub input: Entity<TextInput>,
    entries: Vec<Entry>,
    selected: usize,
    scroll: UniformListScrollHandle,
    /// Animating out.
    pub closing: bool,
    t: f32,
    search: Option<Task<()>>,
    _subscription: Subscription,
}

impl Picker {
    /// Advance the open/close animation.
    pub fn animate(&mut self, dt: f32) -> bool {
        PANEL.step(&mut self.t, f32::from(u8::from(!self.closing)), dt, 0.01)
    }

    /// Finished closing.
    pub fn is_gone(&self) -> bool {
        self.closing && self.t <= 0.0
    }
}

impl HatsuneWindow {
    /// Open (or switch to) a picker; opening the same one again closes it.
    pub fn open_picker(
        &mut self,
        kind: ActiveOverlay,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let same = self
            .picker
            .as_ref()
            .is_some_and(|p| p.kind == kind && !p.closing);
        if same {
            self.close_picker(window, cx);
            return;
        }
        if kind != ActiveOverlay::CommandPalette && self.state.workspace_state.is_none() {
            return;
        }
        let placeholder = match kind {
            ActiveOverlay::QuickOpen => "打开笔记",
            ActiveOverlay::Search => "搜索全部笔记",
            ActiveOverlay::Tags => "标签",
            _ => "输入命令",
        };
        let input = new_input(placeholder, self.palette, cx);
        let subscription = cx.subscribe_in(&input, window, Self::on_picker_input);
        let focus = input.focus_handle(cx);
        window.focus(&focus, cx);
        let t = self.picker.as_ref().map_or(0.0, |p| p.t);
        self.picker = Some(Picker {
            kind,
            target: None,
            input,
            entries: Vec::new(),
            selected: 0,
            scroll: UniformListScrollHandle::new(),
            closing: false,
            t,
            search: None,
            _subscription: subscription,
        });
        self.fill_picker(cx);
    }

    /// Open the tag picker for one document.
    pub fn open_tags(&mut self, rel: RelPath, window: &mut Window, cx: &mut Context<Self>) {
        self.open_picker(ActiveOverlay::Tags, window, cx);
        if let Some(p) = &mut self.picker {
            p.target = Some(rel);
        }
        self.fill_picker(cx);
    }

    /// Close the picker and return to the document.
    pub fn close_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = &mut self.picker {
            p.closing = true;
        }
        window.focus(&self.editor_focus.clone(), cx);
        cx.notify();
    }

    fn fill_picker(&mut self, cx: &mut Context<Self>) {
        let Some(picker) = &mut self.picker else {
            return;
        };
        let query = picker.input.read(cx).text().trim().to_string();
        picker.selected = 0;
        picker.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
        match picker.kind {
            ActiveOverlay::QuickOpen => {
                let open: Vec<_> = self.state.tabs.tabs.iter().map(|t| &t.origin).collect();
                let mut files = self.state.fuzzy_search_files(&query);
                files.retain(RelPath::is_markdown);
                if query.is_empty() {
                    // Offer what is not already in front of the user first.
                    files.sort_by_key(|f| {
                        open.contains(&&hatsune_core::DocumentOrigin::Internal(f.clone()))
                    });
                }
                picker.entries = files.into_iter().map(Entry::File).collect();
            }
            ActiveOverlay::Search => {
                let Some(ws) = &self.state.workspace_state else {
                    return;
                };
                if query.is_empty() {
                    picker.entries.clear();
                    picker.search = None;
                    return;
                }
                let root = ws.workspace.root().to_path_buf();
                let files = ws.tree.collect_files();
                self.state.tabs.flush_all();
                picker.search = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(60))
                        .await;
                    let hits = cx
                        .background_spawn(
                            async move { AppState::search_files(&root, &files, &query) },
                        )
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        if let Some(p) = &mut this.picker {
                            p.entries = hits.into_iter().map(Entry::Hit).collect();
                            p.selected = 0;
                        }
                        cx.notify();
                    });
                }));
            }
            ActiveOverlay::Tags => {
                let (Some(ws), Some(rel)) = (&self.state.workspace_state, &picker.target) else {
                    return;
                };
                let meta = ws.workspace.meta();
                let mine = TagManager::file_tags(meta, rel.as_str());
                let needle = query.to_lowercase();
                picker.entries = meta
                    .tags
                    .iter()
                    .filter(|t| t.name.to_lowercase().contains(&needle))
                    .map(|t| Entry::Tag(t.clone(), mine.contains(&t.id)))
                    .collect();
                let known = meta.tags.iter().any(|t| t.name.to_lowercase() == needle);
                if !query.is_empty() && !known {
                    picker.entries.push(Entry::NewTag(query));
                }
            }
            _ => {
                picker.entries = self
                    .state
                    .fuzzy_search_commands(&query)
                    .into_iter()
                    .filter(|c| c.action != AppAction::OpenCommandPalette)
                    .map(Entry::Command)
                    .collect();
            }
        }
    }

    fn on_picker_input(
        &mut self,
        _: &Entity<TextInput>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Changed => self.fill_picker(cx),
            InputEvent::Step(n) => {
                if let Some(p) = &mut self.picker
                    && !p.entries.is_empty()
                {
                    let len = p.entries.len() as i32;
                    p.selected = if n.abs() == 1 {
                        (p.selected as i32 + n).rem_euclid(len)
                    } else {
                        (p.selected as i32 + n).clamp(0, len - 1)
                    } as usize;
                    p.scroll.scroll_to_item(p.selected, ScrollStrategy::Nearest);
                    cx.notify();
                }
            }
            InputEvent::Submit(_) => {
                if let Some(i) = self.picker.as_ref().map(|p| p.selected) {
                    self.accept(i, window, cx);
                }
            }
            InputEvent::Tab => {}
        }
    }

    fn accept(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        enum Pick {
            Run(AppAction),
            Open(RelPath),
            Jump(RelPath, std::ops::Range<usize>),
            Toggle(String),
            Create(String),
        }
        let Some(picker) = self.picker.as_ref().filter(|p| !p.closing) else {
            return;
        };
        let pick = match picker.entries.get(index) {
            Some(Entry::Command(c)) => Pick::Run(c.action),
            Some(Entry::File(rel)) => Pick::Open(rel.clone()),
            Some(Entry::Hit(hit)) => Pick::Jump(hit.rel.clone(), hit.range.clone()),
            Some(Entry::Tag(tag, _)) => Pick::Toggle(tag.id.clone()),
            Some(Entry::NewTag(name)) => Pick::Create(name.clone()),
            None => return,
        };
        let target = picker.target.clone();
        if target.is_none() {
            self.close_picker(window, cx);
        }
        match pick {
            // Tags stay open, so several can be set in one go.
            Pick::Toggle(id) => {
                if let Some(rel) = target {
                    self.state.toggle_tag(&rel, &id);
                    self.next_tag(index, cx);
                }
            }
            Pick::Create(name) => {
                if let Some(rel) = target {
                    self.state.add_tag(&rel, &name);
                    self.next_tag(usize::MAX, cx);
                }
            }
            Pick::Run(action) => self.run(action, window, cx),
            Pick::Open(rel) => self.open_rel(&rel, window, cx),
            Pick::Jump(rel, range) => {
                self.open_rel(&rel, window, cx);
                self.jump_to_range(range, cx);
            }
        }
    }

    /// Refresh the tag list after a change, with an empty query and `selected` kept in reach.
    fn next_tag(&mut self, selected: usize, cx: &mut Context<Self>) {
        let Some(input) = self.picker.as_ref().map(|p| p.input.clone()) else {
            return;
        };
        let typed = !input.read(cx).text().is_empty();
        if typed {
            input.update(cx, |i, cx| i.set("", 0..0, cx));
        }
        self.fill_picker(cx);
        if let Some(p) = &mut self.picker {
            let selected = if typed { usize::MAX } else { selected };
            p.selected = selected.min(p.entries.len().saturating_sub(1));
            p.scroll.scroll_to_item(p.selected, ScrollStrategy::Nearest);
        }
    }

    fn picker_row(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let Some(picker) = &self.picker else {
            return div().into_any_element();
        };
        let mut row = div()
            .id(index)
            .flex()
            .w_full()
            .items_center()
            .gap(px(10.0))
            .h(px(ROW))
            .px(px(12.0))
            .rounded(px(7.0))
            .cursor_pointer()
            .when_on(index == picker.selected, |s| s.bg(p.surface_active))
            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                if let Some(p) = &mut this.picker
                    && p.selected != index
                {
                    p.selected = index;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, window, cx| this.accept(index, window, cx)));
        row = match &picker.entries[index] {
            Entry::Command(c) => row.child(div().flex_1().child(c.title)).child(
                div()
                    .text_color(p.text_subtle)
                    .child(shortcut_label(c.shortcut, cfg!(target_os = "macos"))),
            ),
            Entry::File(rel) => {
                let dir = rel.parent().filter(|d| !d.is_root());
                row.child(div().flex_none().child(display_name(rel))).child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(p.text_subtle)
                        .children(dir.map(|d| d.as_str().to_string())),
                )
            }
            Entry::Tag(tag, on) => row
                .child(
                    div()
                        .size(px(8.0))
                        .flex_none()
                        .rounded_full()
                        .bg(self.tag_color(tag)),
                )
                .child(div().flex_1().child(tag.name.clone()))
                .when_on(*on, |s| s.child(icon(Icon::Check, 14.0, p.text_muted))),
            Entry::NewTag(name) => row
                .child(icon(Icon::Plus, 14.0, p.text_muted))
                .child(div().flex_1().child(name.clone())),
            Entry::Hit(hit) => {
                let (line, range) = excerpt(&hit.line, hit.in_line.clone());
                let mark = HighlightStyle {
                    color: Some(p.accent),
                    font_weight: Some(gpui::FontWeight::SEMIBOLD),
                    ..HighlightStyle::default()
                };
                row.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(StyledText::new(line).with_highlights([(range, mark)])),
                )
                .child(
                    div()
                        .flex_none()
                        .text_color(p.text_subtle)
                        .child(display_name(&hit.rel)),
                )
            }
        };
        row.into_any_element()
    }

    /// Render the picker overlay.
    pub fn picker_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let p = self.palette;
        let picker = self.picker.as_ref()?;
        let t = picker.t;
        let count = picker.entries.len();
        // Keep the whole card on screen in short windows.
        let space = f32::from(window.viewport_size().height);
        let top = 84.0_f32.min(space * 0.12);
        let rows = ((space - top - 76.0) / ROW).clamp(2.0, 10.0);
        let height = (count as f32).min(rows) * ROW;
        let mut card = div()
            .id("picker")
            .w(px(560.0))
            .max_w_full()
            .flex()
            .flex_col()
            .rounded(px(12.0))
            .bg(p.background)
            .border_1()
            .border_color(p.border)
            .shadow_xl()
            .overflow_hidden()
            .when_on(!picker.closing, |s| {
                s.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            })
            .child(
                div()
                    .px(px(18.0))
                    .py(px(13.0))
                    .text_size(px(15.0))
                    .child(picker.input.clone()),
            );
        if count > 0 {
            card = card.child(
                uniform_list(
                    "picker-list",
                    count,
                    cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                        range.map(|i| this.picker_row(i, cx)).collect::<Vec<_>>()
                    }),
                )
                .track_scroll(&picker.scroll)
                .h(px(height))
                .mx(px(6.0))
                .mb(px(6.0)),
            );
        }
        let backdrop = div()
            .id("picker-backdrop")
            .absolute()
            .inset_0()
            // While fading out it must not swallow the next click.
            .when_on(!picker.closing, |s| s.occlude())
            .flex()
            .justify_center()
            .items_start()
            .px(px(24.0))
            .pt(px(top - 12.0 * (1.0 - t)))
            .bg(gpui::black().opacity(0.12 * t))
            .opacity(t)
            .when_on(!picker.closing, |s| {
                s.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| this.close_picker(window, cx)),
                )
            })
            .child(card);
        Some(deferred(backdrop).with_priority(2).into_any_element())
    }
}

/// Trim a matched line so the match is visible near the start.
fn excerpt(line: &str, range: std::ops::Range<usize>) -> (String, std::ops::Range<usize>) {
    // Leading block syntax says nothing about the match.
    let body = line.trim_start_matches(|c: char| c.is_whitespace() || "#>-*+".contains(c));
    let mut start = (line.len() - body.len()).min(range.start);
    if range.start.saturating_sub(start) > 60 {
        start = line[..range.start]
            .char_indices()
            .rev()
            .nth(16)
            .map_or(0, |(i, _)| i);
    }
    let start = start.min(range.start);
    let lead = if start > line.len() - body.len() {
        "…"
    } else {
        ""
    };
    let shift = |i: usize| i - start + lead.len();
    (
        format!("{lead}{}", &line[start..]),
        shift(range.start)..shift(range.end),
    )
}

#[cfg(test)]
mod tests {
    use super::excerpt;

    #[test]
    fn excerpts_keep_the_match() {
        let line = format!("  {}目标 tail", "字".repeat(80));
        let at = line.find("目标").unwrap();
        let (text, r) = excerpt(&line, at..at + 6);
        assert!(text.starts_with('…'));
        assert_eq!(&text[r], "目标");
        assert_eq!(excerpt("  ab", 2..3), ("ab".to_string(), 0..1));
    }
}
