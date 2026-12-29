//! Key bindings and the native menu, both generated from the command registry.

use crate::actions::{AppAction, BUILTIN_COMMANDS, EditCommand};
use crate::state::Motion;
use gpui::{
    Action, App, KeyBinding, KeyBindingContextPredicate, Menu, MenuItem, OsAction, SystemMenuType,
};
use std::collections::BTreeMap;
use std::rc::Rc;

/// Runs a command from a key binding or menu.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = hatsune, no_json)]
pub struct Run(pub AppAction);

/// Close whatever is on top: menu, picker, find bar.
#[derive(Clone, PartialEq, Debug, Default, Action)]
#[action(namespace = hatsune, no_json)]
pub struct Dismiss;

/// Key context of every text field, including the editor.
pub const TEXT: &str = "Text";

/// Caret and deletion keys that behave the same in the editor and in input fields.
fn text_keys(mac: bool) -> Vec<(&'static str, EditCommand)> {
    use EditCommand as E;
    use Motion as M;
    let mut keys = vec![
        ("left", E::Move(M::Left)),
        ("right", E::Move(M::Right)),
        ("up", E::MoveRows(-1)),
        ("down", E::MoveRows(1)),
        ("shift-left", E::Select(M::Left)),
        ("shift-right", E::Select(M::Right)),
        ("shift-up", E::SelectRows(-1)),
        ("shift-down", E::SelectRows(1)),
        ("pageup", E::MovePage(-1)),
        ("pagedown", E::MovePage(1)),
        ("shift-pageup", E::SelectPage(-1)),
        ("shift-pagedown", E::SelectPage(1)),
        ("home", E::MoveRowEdge(false)),
        ("end", E::MoveRowEdge(true)),
        ("shift-home", E::SelectRowEdge(false)),
        ("shift-end", E::SelectRowEdge(true)),
        ("enter", E::Newline),
        ("shift-enter", E::SoftNewline),
        ("tab", E::Indent),
        ("shift-tab", E::Outdent),
        ("backspace", E::Backspace),
        ("shift-backspace", E::Backspace),
        ("delete", E::DeleteForward),
        ("secondary-a", E::SelectAll),
        ("secondary-c", E::Copy),
        ("secondary-x", E::Cut),
        ("secondary-v", E::Paste),
    ];
    if mac {
        keys.extend([
            ("alt-left", E::Move(M::WordLeft)),
            ("alt-right", E::Move(M::WordRight)),
            ("alt-shift-left", E::Select(M::WordLeft)),
            ("alt-shift-right", E::Select(M::WordRight)),
            ("cmd-left", E::MoveRowEdge(false)),
            ("cmd-right", E::MoveRowEdge(true)),
            ("cmd-shift-left", E::SelectRowEdge(false)),
            ("cmd-shift-right", E::SelectRowEdge(true)),
            ("cmd-up", E::Move(M::DocStart)),
            ("cmd-down", E::Move(M::DocEnd)),
            ("cmd-shift-up", E::Select(M::DocStart)),
            ("cmd-shift-down", E::Select(M::DocEnd)),
            ("alt-backspace", E::DeleteWordLeft),
            ("alt-delete", E::DeleteWordRight),
            ("cmd-backspace", E::DeleteToLineStart),
            ("ctrl-a", E::MoveRowEdge(false)),
            ("ctrl-e", E::MoveRowEdge(true)),
            ("ctrl-f", E::Move(M::Right)),
            ("ctrl-b", E::Move(M::Left)),
            ("ctrl-n", E::MoveRows(1)),
            ("ctrl-p", E::MoveRows(-1)),
            ("ctrl-h", E::Backspace),
            ("ctrl-d", E::DeleteForward),
            ("ctrl-k", E::DeleteToLineEnd),
        ]);
    } else {
        keys.extend([
            ("ctrl-left", E::Move(M::WordLeft)),
            ("ctrl-right", E::Move(M::WordRight)),
            ("ctrl-shift-left", E::Select(M::WordLeft)),
            ("ctrl-shift-right", E::Select(M::WordRight)),
            ("ctrl-home", E::Move(M::DocStart)),
            ("ctrl-end", E::Move(M::DocEnd)),
            ("ctrl-shift-home", E::Select(M::DocStart)),
            ("ctrl-shift-end", E::Select(M::DocEnd)),
            ("ctrl-backspace", E::DeleteWordLeft),
            ("ctrl-delete", E::DeleteWordRight),
        ]);
    }
    keys
}

/// Default bindings as `(keystroke, action, context)`; `secondary` is the platform's main modifier.
fn defaults(mac: bool) -> Vec<(String, AppAction, Option<&'static str>)> {
    let mut keys: Vec<(String, AppAction, Option<&'static str>)> = BUILTIN_COMMANDS
        .iter()
        .filter(|c| !c.shortcut.is_empty())
        .map(|c| (c.shortcut.to_string(), c.action, None))
        .collect();
    keys.extend(
        text_keys(mac)
            .into_iter()
            .map(|(k, e)| (k.to_string(), AppAction::Edit(e), Some(TEXT))),
    );
    let mut global = |k: &str, a| keys.push((k.to_string(), a, None));
    global("secondary-z", AppAction::Undo);
    global("secondary-shift-z", AppAction::Redo);
    global("secondary-g", AppAction::FindNext);
    global("secondary-shift-g", AppAction::FindPrev);
    global("secondary-+", AppAction::ZoomIn);
    global("secondary-q", AppAction::Quit);
    if mac {
        global("cmd-shift-]", AppAction::NextTab);
        global("cmd-shift-[", AppAction::PrevTab);
    } else {
        global("ctrl-y", AppAction::Redo);
        global("ctrl-h", AppAction::Replace);
    }
    for i in 0..9 {
        global(&format!("secondary-{}", i + 1), AppAction::ActivateTab(i));
    }
    keys
}

fn resolve(key: &str, mac: bool) -> String {
    key.replace("secondary", if mac { "cmd" } else { "ctrl" })
}

/// Register every binding, then the user's overrides from `config.toml`.
pub fn bind_keys(cx: &mut App, overrides: &BTreeMap<String, String>) {
    let mac = cfg!(target_os = "macos");
    let custom = overrides.iter().filter_map(|(key, id)| {
        let command = BUILTIN_COMMANDS.iter().find(|c| c.id == id)?;
        Some((key.to_lowercase().replace('+', "-"), command.action, None))
    });
    let bindings: Vec<KeyBinding> = defaults(mac)
        .into_iter()
        .chain(custom)
        .filter_map(|(key, action, context)| {
            let context = context
                .and_then(|c| KeyBindingContextPredicate::parse(c).ok())
                .map(Rc::new);
            let action = Box::new(Run(action));
            // A typo in the user's keymap must not take the application down.
            KeyBinding::load(&resolve(&key, mac), action, context, false, None, cx).ok()
        })
        .collect();
    cx.bind_keys(bindings);
    cx.bind_keys([KeyBinding::new("escape", Dismiss, None)]);
}

/// Install the application menu.
pub fn set_menus(cx: &App) {
    let item = |id: &str| {
        let c = BUILTIN_COMMANDS
            .iter()
            .find(|c| c.id == id)
            .expect("menu refers to a registered command");
        MenuItem::action(c.title, Run(c.action))
    };
    let edit = |title: &'static str, e: EditCommand, os: OsAction| {
        MenuItem::os_action(title, Run(AppAction::Edit(e)), os)
    };
    let group = |ids: &[&str]| -> Vec<MenuItem> {
        ids.iter()
            .map(|id| {
                if id.is_empty() {
                    MenuItem::separator()
                } else {
                    item(id)
                }
            })
            .collect()
    };
    let mut edit_items = vec![
        MenuItem::os_action("撤销", Run(AppAction::Undo), OsAction::Undo),
        MenuItem::os_action("重做", Run(AppAction::Redo), OsAction::Redo),
        MenuItem::separator(),
        edit("剪切", EditCommand::Cut, OsAction::Cut),
        edit("拷贝", EditCommand::Copy, OsAction::Copy),
        edit("粘贴", EditCommand::Paste, OsAction::Paste),
        edit("全选", EditCommand::SelectAll, OsAction::SelectAll),
        MenuItem::separator(),
    ];
    edit_items.extend(group(&[
        "editor.find",
        "editor.replace",
        "workspace.search",
        "",
    ]));
    edit_items.extend(group(&[
        "editor.move_up",
        "editor.move_down",
        "editor.duplicate",
        "editor.delete_line",
    ]));

    cx.set_menus([
        Menu::new("Hatsune").items([
            MenuItem::os_submenu("服务", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action("退出 Hatsune", Run(AppAction::Quit)),
        ]),
        Menu::new("文件").items(group(&[
            "workspace.new_file",
            "workspace.new_folder",
            "",
            "workspace.open",
            "file.open_external",
            "view.quick_open",
            "",
            "editor.save",
            "file.rename",
            "file.delete",
            "file.reveal",
            "",
            "tab.close",
            "tab.reopen",
        ])),
        Menu::new("编辑").items(edit_items),
        Menu::new("格式").items(group(&[
            "format.paragraph",
            "format.heading_1",
            "format.heading_2",
            "format.heading_3",
            "format.heading_4",
            "",
            "format.bold",
            "format.italic",
            "format.code",
            "format.strike",
            "format.highlight",
            "format.math",
            "format.link",
            "",
            "format.bullet",
            "format.ordered",
            "format.task",
            "format.quote",
            "format.code_block",
            "format.table",
        ])),
        Menu::new("显示").items(group(&[
            "view.toggle_sidebar",
            "view.files",
            "view.outline",
            "",
            "editor.toggle_source_mode",
            "editor.toggle_reading_mode",
            "editor.toggle_focus",
            "editor.toggle_typewriter",
            "",
            "view.zoom_in",
            "view.zoom_out",
            "view.zoom_reset",
            "view.cycle_theme",
            "",
            "tab.next",
            "tab.previous",
            "view.command_palette",
        ])),
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Keystroke;

    #[test]
    fn every_default_binding_parses() {
        for mac in [true, false] {
            for (key, action, _) in defaults(mac) {
                let key: &'static str = resolve(&key, mac).leak();
                let parsed = Keystroke::parse(key).is_ok();
                assert!(parsed, "{key} for {action:?}");
            }
        }
    }
}
