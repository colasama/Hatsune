//! Context menus.

use crate::actions::{AppAction, BUILTIN_COMMANDS, EditCommand, shortcut_label};
use crate::views::find_bar::WhenOn;
use crate::views::icons::{Icon, icon};
use crate::views::palette::hex;
use crate::views::window::HatsuneWindow;
use gpui::{
    AnyElement, Context, Hsla, InteractiveElement, IntoElement, ParentElement, Pixels, Point,
    StatefulInteractiveElement, Styled, Window, anchored, deferred, div, point, px,
};
use hatsune_core::{RelPath, TagManager};
use std::rc::Rc;

type Handler = Rc<dyn Fn(&mut HatsuneWindow, &mut Window, &mut Context<HatsuneWindow>)>;

/// One entry of a context menu.
#[derive(Clone)]
pub enum Item {
    /// Divider.
    Separator,
    /// Clickable entry.
    Entry {
        /// Label.
        label: String,
        /// Shortcut hint.
        shortcut: String,
        /// Leading dot colour, for tags.
        dot: Option<Hsla>,
        /// Shows a check mark.
        checked: bool,
        /// Effect.
        run: Handler,
    },
}

/// Open context menu.
pub struct ContextMenu {
    at: Point<Pixels>,
    items: Vec<Item>,
    /// Appearance progress.
    pub t: f32,
}

fn entry(
    label: &str,
    run: impl Fn(&mut HatsuneWindow, &mut Window, &mut Context<HatsuneWindow>) + 'static,
) -> Item {
    Item::Entry {
        label: label.to_string(),
        shortcut: String::new(),
        dot: None,
        checked: false,
        run: Rc::new(run),
    }
}

fn command(label: &str, binding: &str, action: AppAction) -> Item {
    Item::Entry {
        label: label.to_string(),
        shortcut: shortcut_label(binding, cfg!(target_os = "macos")),
        dot: None,
        checked: false,
        run: Rc::new(move |this, window, cx| this.run(action, window, cx)),
    }
}

fn registered(id: &str) -> Item {
    let c = BUILTIN_COMMANDS
        .iter()
        .find(|c| c.id == id)
        .expect("menu refers to a registered command");
    command(c.title, c.shortcut, c.action)
}

impl HatsuneWindow {
    fn show_menu(&mut self, at: Point<Pixels>, items: Vec<Item>, cx: &mut Context<Self>) {
        self.menu = Some(ContextMenu { at, items, t: 0.0 });
        cx.notify();
    }

    /// Menu for the document.
    pub fn open_editor_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let edit = |label, key, e| command(label, key, AppAction::Edit(e));
        let mut items = vec![
            edit("剪切", "secondary-x", EditCommand::Cut),
            edit("拷贝", "secondary-c", EditCommand::Copy),
            edit("粘贴", "secondary-v", EditCommand::Paste),
            Item::Separator,
        ];
        let in_table = self
            .editor()
            .is_some_and(|e| e.ed.table_at(e.ed.cursor.head).is_some());
        if in_table {
            items.push(command("添加行", "", AppAction::TableAddRow));
            items.push(command("添加列", "", AppAction::TableAddColumn));
        } else {
            for id in [
                "format.bold",
                "format.italic",
                "format.highlight",
                "format.link",
            ] {
                items.push(registered(id));
            }
        }
        self.show_menu(at, items, cx);
    }

    /// Menu for a sidebar entry, or for the empty area with `None`.
    pub fn open_entry_menu(
        &mut self,
        at: Point<Pixels>,
        rel: Option<(RelPath, bool)>,
        cx: &mut Context<Self>,
    ) {
        let dir = rel.as_ref().and_then(
            |(r, is_dir)| {
                if *is_dir { Some(r.clone()) } else { r.parent() }
            },
        );
        let dir = dir.filter(|d| !d.is_root());
        let into = dir.clone();
        let mut items = vec![
            entry("新建笔记", move |this, window, cx| {
                this.new_file(into.clone(), window, cx);
            }),
            entry("新建文件夹", move |this, window, cx| {
                this.new_folder(dir.clone(), window, cx);
            }),
        ];
        if let Some((rel, is_dir)) = rel {
            items.push(Item::Separator);
            if !is_dir {
                items.extend(self.tag_items(&rel));
            }
            let (r1, r2, r3) = (rel.clone(), rel.clone(), rel);
            items.push(entry("重命名", move |this, window, cx| {
                this.begin_rename(r1.clone(), window, cx);
            }));
            items.push(entry("在文件管理器中显示", move |this, _, cx| {
                if let Some(ws) = &this.state.workspace_state {
                    cx.reveal_path(&r2.to_abs(ws.workspace.root()));
                }
            }));
            items.push(entry("删除", move |this, window, cx| {
                this.trash(&r3, window, cx);
            }));
        }
        self.show_menu(at, items, cx);
    }

    fn tag_items(&self, rel: &RelPath) -> Vec<Item> {
        let Some(ws) = &self.state.workspace_state else {
            return Vec::new();
        };
        let meta = ws.workspace.meta();
        let mine = TagManager::file_tags(meta, rel.as_str());
        let mut items: Vec<Item> = meta
            .tags
            .iter()
            .map(|tag| {
                let on = mine.contains(&tag.id);
                let (rel, id) = (rel.clone(), tag.id.clone());
                Item::Entry {
                    label: tag.name.clone(),
                    shortcut: String::new(),
                    dot: Some(self.tag_color(tag)),
                    checked: on,
                    run: Rc::new(move |this, _, _| this.state.toggle_tag(&rel, &id)),
                }
            })
            .collect();
        let rel = rel.clone();
        items.push(entry("添加标签", move |this, window, cx| {
            this.open_tags(rel.clone(), window, cx);
        }));
        items.push(Item::Separator);
        items
    }

    /// Menu for a tag in the filter row.
    pub fn open_tag_menu(&mut self, at: Point<Pixels>, id: String, cx: &mut Context<Self>) {
        let items = vec![entry("删除标签", move |this, _, _| {
            this.state.delete_tag(&id)
        })];
        self.show_menu(at, items, cx);
    }

    /// Display colour of a tag.
    pub fn tag_color(&self, tag: &hatsune_core::Tag) -> Hsla {
        let colors = &self.state.theme.colors.tag_palette;
        match &tag.color {
            Some(c) => hex(c),
            None => {
                let i = TagManager::fallback_color_index(&tag.name, colors.len());
                colors.get(i).map_or(self.palette.accent, |c| hex(c))
            }
        }
    }

    /// Render the open menu.
    pub fn menu_view(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.palette;
        let menu = self.menu.as_ref()?;
        let mut card = div()
            .id("menu")
            .occlude()
            .min_w(px(176.0))
            .p(px(5.0))
            .rounded(px(9.0))
            .bg(p.background)
            .border_1()
            .border_color(p.border)
            .shadow_lg()
            .opacity(menu.t)
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.menu = None;
                cx.notify();
            }));
        for (i, item) in menu.items.iter().enumerate() {
            card = match item {
                Item::Separator => {
                    card.child(div().h(px(1.0)).mx(px(8.0)).my(px(4.0)).bg(p.border))
                }
                Item::Entry {
                    label,
                    shortcut,
                    dot,
                    checked,
                    run,
                } => {
                    let run = run.clone();
                    card.child(
                        div()
                            .id(i)
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .h(px(27.0))
                            .px(px(9.0))
                            .rounded(px(6.0))
                            .hover(|s| s.bg(p.surface_hover))
                            .active(|s| s.bg(p.surface_active))
                            .cursor_pointer()
                            .children(
                                dot.map(|c| div().size(px(8.0)).flex_none().rounded_full().bg(c)),
                            )
                            .child(div().flex_1().child(label.clone()))
                            .when_on(*checked, |s| s.child(icon(Icon::Check, 14.0, p.text_muted)))
                            .child(div().text_color(p.text_subtle).child(shortcut.clone()))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.menu = None;
                                run(this, window, cx);
                                cx.notify();
                            })),
                    )
                }
            };
        }
        let at = menu.at + point(px(0.0), px(-4.0 * (1.0 - menu.t)));
        Some(
            deferred(
                anchored()
                    .position(at)
                    .snap_to_window_with_margin(px(8.0))
                    .child(card),
            )
            .with_priority(3)
            .into_any_element(),
        )
    }
}
