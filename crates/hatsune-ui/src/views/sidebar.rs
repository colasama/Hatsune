//! File tree and outline.

use crate::actions::AppAction;
use crate::state::WorkspaceState;
use crate::views::find_bar::WhenOn;
use crate::views::icons::{Icon, icon};
use crate::views::input::{InputEvent, TextInput};
use crate::views::window::{BAR, HatsuneWindow, display_name, new_input};
use gpui::{
    AnyElement, AppContext, Context, CursorStyle, DragMoveEvent, Empty, Entity, Focusable,
    InteractiveElement, IntoElement, MouseButton, ParentElement, Render, ScrollStrategy,
    StatefulInteractiveElement, Styled, Subscription, Window, div, px, uniform_list,
};
use hatsune_core::{RelPath, TagManager, TreeNode, fs_tree::TreeNodeKind};
use std::ops::Range;

const ROW: f32 = 28.0;
const MIN_WIDTH: f32 = 180.0;
const MAX_WIDTH: f32 = 440.0;

/// Sidebar page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarTab {
    /// File tree.
    Files,
    /// Headings of the active document.
    Outline,
}

/// Inline rename in progress.
pub struct Rename {
    /// Entry being renamed.
    pub rel: RelPath,
    /// Name field.
    pub input: Entity<TextInput>,
    /// Name shown before editing.
    pub shown: String,
    _subscription: Subscription,
}

/// Payload while dragging an entry.
struct DraggedEntry(RelPath);

/// Payload while dragging the sidebar edge.
pub struct DraggedEdge;

/// Label following the pointer during a drag.
pub struct DragLabel {
    /// Text.
    pub text: String,
    /// Colours: background and text.
    pub colors: (gpui::Hsla, gpui::Hsla),
}

impl Render for DragLabel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(10.0))
            .py(px(4.0))
            .rounded(px(7.0))
            .bg(self.colors.0)
            .text_color(self.colors.1)
            .text_size(px(13.0))
            .shadow_md()
            .child(self.text.clone())
    }
}

struct TreeRow {
    rel: RelPath,
    name: String,
    depth: usize,
    dir: bool,
    open: bool,
    markdown: bool,
}

/// Open every folder above `rel`.
pub fn expand_parents(ws: &mut WorkspaceState, rel: &RelPath) {
    let mut parent = rel.parent();
    while let Some(p) = parent.filter(|p| !p.is_root()) {
        ws.expanded_dirs.insert(p.as_str().to_string());
        parent = p.parent();
    }
}

fn flatten(ws: &WorkspaceState) -> Vec<TreeRow> {
    fn walk(node: &TreeNode, depth: usize, ws: &WorkspaceState, out: &mut Vec<TreeRow>) {
        for child in &node.children {
            let dir = child.kind == TreeNodeKind::Dir;
            // A filter is there to find files, so nothing it matches stays in a closed folder.
            let open = dir
                && (!ws.tag_filter.is_empty()
                    || ws.expanded_dirs.contains(child.rel_path.as_str()));
            out.push(TreeRow {
                rel: child.rel_path.clone(),
                name: if dir {
                    child.name.clone()
                } else {
                    display_name(&child.rel_path)
                },
                depth,
                dir,
                open,
                markdown: child.is_markdown,
            });
            if open {
                walk(child, depth + 1, ws, out);
            }
        }
    }
    let mut out = Vec::new();
    if let Some(tree) = &ws.visible_tree {
        walk(tree, 0, ws, &mut out);
    }
    out
}

impl HatsuneWindow {
    /// Show a sidebar page, or hide the sidebar if that page is already showing.
    pub fn show_sidebar(&mut self, tab: SidebarTab) {
        if let Some(ws) = &mut self.state.workspace_state {
            ws.sidebar_visible = !(ws.sidebar_visible && self.sidebar_tab == tab);
            self.sidebar_tab = tab;
        }
    }

    /// Scroll the tree to the selected entry.
    pub fn reveal_selected(&mut self) {
        if let Some(ws) = &self.state.workspace_state
            && let Some(selected) = &ws.selected_path
            && let Some(i) = flatten(ws).iter().position(|r| r.rel.as_str() == selected)
        {
            self.tree_scroll.scroll_to_item(i, ScrollStrategy::Nearest);
        }
    }

    /// Replace an entry's label with a text field.
    pub fn begin_rename(&mut self, rel: RelPath, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ws) = &mut self.state.workspace_state {
            ws.sidebar_visible = true;
            expand_parents(ws, &rel);
            ws.selected_path = Some(rel.as_str().to_string());
        }
        self.sidebar_tab = SidebarTab::Files;
        self.reveal_selected();
        let shown = display_name(&rel);
        let input = new_input("", self.palette, cx);
        input.update(cx, |i, cx| i.set(shown.clone(), 0..shown.len(), cx));
        let focus = input.focus_handle(cx);
        window.focus(&focus, cx);
        let subscription = cx.subscribe_in(&input, window, |this, _, event, window, cx| {
            if matches!(event, InputEvent::Submit(_)) {
                this.finish_rename(true, window, cx);
            }
        });
        self.rename = Some(Rename {
            rel,
            input,
            shown,
            _subscription: subscription,
        });
        cx.notify();
    }

    fn drop_entry(&mut self, from: &RelPath, into: &RelPath, cx: &mut Context<Self>) {
        let name = from.file_name().unwrap_or_default();
        let inside = format!("{}/", into.as_str()).starts_with(&format!("{}/", from.as_str()));
        if inside || from.parent().unwrap_or_else(RelPath::root) == *into {
            return;
        }
        let result = into
            .join(name)
            .and_then(|to| self.state.rename_entry(from, &to));
        if let Err(e) = result {
            self.say(e.to_string(), None, cx);
        } else if let Some(ws) = &mut self.state.workspace_state {
            ws.expanded_dirs.insert(into.as_str().to_string());
        }
        cx.notify();
    }

    /// Follow a drag of the sidebar edge.
    pub fn resize_sidebar(
        &mut self,
        drag: &DragMoveEvent<DraggedEdge>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(ws) = &mut self.state.workspace_state {
            ws.sidebar_width = f32::from(drag.event.position.x).clamp(MIN_WIDTH, MAX_WIDTH) as u32;
            cx.notify();
        }
    }

    /// Render the sidebar at its current animated width.
    pub fn sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let width = self.state.workspace_state.as_ref().map_or(MIN_WIDTH, |w| {
            (w.sidebar_width as f32).clamp(MIN_WIDTH, MAX_WIDTH)
        });
        let tab = self.sidebar_tab;
        let lights = if cfg!(target_os = "macos") && !window.is_fullscreen() {
            80.0
        } else {
            8.0
        };
        let header = self
            .drag_area("sidebar-bar")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.0))
            .h(px(BAR))
            .pl(px(lights))
            .pr(px(8.0))
            .child(div().flex_1())
            .child(self.icon_button(
                "tab-files",
                Icon::Files,
                tab == SidebarTab::Files,
                cx.listener(|this, _, _, cx| {
                    this.sidebar_tab = SidebarTab::Files;
                    cx.notify();
                }),
            ))
            .child(self.icon_button(
                "tab-outline",
                Icon::Outline,
                tab == SidebarTab::Outline,
                cx.listener(|this, _, _, cx| {
                    this.sidebar_tab = SidebarTab::Outline;
                    cx.notify();
                }),
            ))
            .child(self.icon_button(
                "hide-sidebar",
                Icon::Sidebar,
                false,
                cx.listener(|this, _, window, cx| {
                    this.run(AppAction::ToggleSidebar, window, cx);
                }),
            ));
        let body = match tab {
            SidebarTab::Files => self.files(cx),
            SidebarTab::Outline => self.outline(cx),
        };
        let panel = div()
            .absolute()
            .top_0()
            .bottom_0()
            .right_0()
            .w(px(width))
            .flex()
            .flex_col()
            .child(header)
            .child(body);
        let edge = div()
            .id("sidebar-edge")
            .absolute()
            .top_0()
            .bottom_0()
            .right(px(-3.0))
            .w(px(7.0))
            .cursor(CursorStyle::ResizeLeftRight)
            .on_drag(DraggedEdge, |_, _, _, cx| cx.new(|_| Empty));
        div()
            .relative()
            .flex_none()
            .h_full()
            .w(px((width * self.sidebar_t).round()))
            .bg(p.surface)
            .border_r_1()
            .border_color(p.border)
            .child(div().absolute().inset_0().overflow_hidden().child(panel))
            .child(edge)
            .into_any_element()
    }

    fn files(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(ws) = &self.state.workspace_state else {
            return div().into_any_element();
        };
        let count = flatten(ws).len();
        let tags = self.tag_filter(cx);
        div()
            .id("files")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, e: &gpui::MouseDownEvent, _, cx| {
                    this.open_entry_menu(e.position, None, cx);
                }),
            )
            .on_drop(cx.listener(|this, entry: &DraggedEntry, _, cx| {
                this.drop_entry(&entry.0, &RelPath::root(), cx);
            }))
            .children(tags)
            .child(
                uniform_list(
                    "tree",
                    count,
                    cx.processor(|this, range: Range<usize>, _, cx| {
                        let Some(ws) = &this.state.workspace_state else {
                            return Vec::new();
                        };
                        let rows = flatten(ws);
                        range
                            .filter_map(|i| rows.get(i))
                            .map(|row| this.tree_row(row, cx))
                            .collect::<Vec<_>>()
                    }),
                )
                .track_scroll(&self.tree_scroll)
                .flex_1()
                .px(px(8.0)),
            )
            .into_any_element()
    }

    fn tag_filter(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.palette;
        let ws = self.state.workspace_state.as_ref()?;
        let tags = &ws.workspace.meta().tags;
        if tags.is_empty() {
            return None;
        }
        let mut row = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .gap(px(3.0))
            .px(px(10.0))
            .pb(px(8.0));
        for (i, tag) in tags.iter().enumerate() {
            let on = ws.tag_filter.tags.contains(&tag.id);
            let id = tag.id.clone();
            let menu_id = id.clone();
            row = row.child(
                div()
                    .id(("tag", i))
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .px(px(7.0))
                    .py(px(2.0))
                    .rounded(px(9.0))
                    .text_size(px(12.0))
                    .text_color(if on { p.text } else { p.text_muted })
                    .when_on(on, |s| s.bg(p.surface_active))
                    .hover(|s| s.bg(p.surface_hover))
                    .cursor_pointer()
                    .child(div().size(px(7.0)).rounded_full().bg(self.tag_color(tag)))
                    .child(tag.name.clone())
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.open_tag_menu(e.position, menu_id.clone(), cx);
                        }),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(ws) = &mut this.state.workspace_state {
                            let mut filter = ws.tag_filter.clone();
                            if let Some(i) = filter.tags.iter().position(|t| *t == id) {
                                filter.tags.remove(i);
                            } else {
                                filter.tags.push(id.clone());
                            }
                            ws.set_tag_filter(filter);
                        }
                        cx.notify();
                    })),
            );
        }
        Some(row.into_any_element())
    }

    fn tree_row(&self, row: &TreeRow, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let Some(ws) = &self.state.workspace_state else {
            return div().into_any_element();
        };
        let selected = ws.selected_path.as_deref() == Some(row.rel.as_str());
        let renaming = self.rename.as_ref().filter(|r| r.rel == row.rel);
        let rel = row.rel.clone();
        let (dir, markdown) = (row.dir, row.markdown);
        let mut line = div()
            .id(gpui::SharedString::from(row.rel.as_str().to_string()))
            .flex()
            .items_center()
            .w_full()
            .gap(px(4.0))
            .h(px(ROW))
            .pl(px(6.0 + row.depth as f32 * 14.0))
            .pr(px(8.0))
            .rounded(px(6.0))
            .text_color(if markdown || dir {
                p.text
            } else {
                p.text_subtle
            })
            .when_on(selected, |s| s.bg(p.surface_active))
            .child(div().flex_none().size(px(14.0)).when_on(dir, |s| {
                let kind = if row.open {
                    Icon::ChevronDown
                } else {
                    Icon::ChevronRight
                };
                s.child(icon(kind, 14.0, p.text_subtle))
            }));
        if let Some(rename) = renaming {
            return line
                .child(
                    div()
                        .flex_1()
                        .px(px(5.0))
                        .rounded(px(4.0))
                        .bg(p.background)
                        .border_1()
                        .border_color(p.accent)
                        .child(rename.input.clone()),
                )
                .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                    this.finish_rename(true, window, cx);
                }))
                .into_any_element();
        }
        let mut dots = div().flex().flex_none().gap(px(3.0));
        let meta = ws.workspace.meta();
        for id in TagManager::file_tags(meta, row.rel.as_str()).iter().take(3) {
            if let Some(tag) = meta.tags.iter().find(|t| t.id == *id) {
                dots = dots.child(
                    div()
                        .flex_none()
                        .size(px(6.0))
                        .rounded_full()
                        .bg(self.tag_color(tag)),
                );
            }
        }
        line = line
            .hover(|s| {
                s.bg(if selected {
                    p.surface_active
                } else {
                    p.surface_hover
                })
            })
            .cursor_pointer()
            .child(div().flex_1().min_w_0().truncate().child(row.name.clone()))
            .child(dots);
        let (menu_rel, drag_rel, colors) = (rel.clone(), rel.clone(), (p.surface_active, p.text));
        line = line
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.open_entry_menu(e.position, Some((menu_rel.clone(), dir)), cx);
                }),
            )
            .on_drag(DraggedEntry(drag_rel), move |entry, _, _, cx| {
                let text = display_name(&entry.0);
                cx.new(|_| DragLabel { text, colors })
            });
        if dir {
            let into = rel.clone();
            line = line
                .drag_over::<DraggedEntry>(move |s, _, _, _| s.bg(p.accent_muted))
                .on_drop(cx.listener(move |this, entry: &DraggedEntry, _, cx| {
                    cx.stop_propagation();
                    this.drop_entry(&entry.0, &into, cx);
                }));
        }
        line.on_click(cx.listener(move |this, e: &gpui::ClickEvent, window, cx| {
            if let Some(ws) = &mut this.state.workspace_state {
                ws.selected_path = Some(rel.as_str().to_string());
                if dir {
                    ws.toggle_dir_expanded(rel.as_str());
                }
            }
            if e.click_count() == 2 && !dir {
                this.begin_rename(rel.clone(), window, cx);
            } else if markdown {
                this.open_rel(&rel, window, cx);
            }
            cx.notify();
        }))
        .into_any_element()
    }

    fn outline(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let mut list = div()
            .id("outline")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.outline_scroll)
            .px(px(8.0))
            .pb(px(12.0));
        if let Some(e) = self.editor() {
            let outline = &e.ed.parsed.outline;
            let at = e.ed.active_block.unwrap_or(0);
            let here = outline.iter().rposition(|h| h.block_index <= at);
            let base = outline.iter().map(|h| h.level).min().unwrap_or(1);
            for (i, h) in outline.iter().enumerate() {
                let block = h.block_index;
                let on = here == Some(i);
                list = list.child(
                    div()
                        .id(i)
                        .flex()
                        .items_center()
                        .h(px(ROW))
                        .pl(px(10.0 + f32::from(h.level - base) * 14.0))
                        .pr(px(8.0))
                        .rounded(px(6.0))
                        .text_color(if on { p.accent } else { p.text })
                        .hover(|s| s.bg(p.surface_hover))
                        .cursor_pointer()
                        .child(div().min_w_0().truncate().child(h.text.replace('\n', " ")))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            window.focus(&this.editor_focus.clone(), cx);
                            this.jump_to_block(block, cx);
                        })),
                );
            }
        }
        list.into_any_element()
    }
}
