//! Commands: one registry drives key bindings, the native menu, and the command palette.

use crate::state::{BlockFormat, InlineFormat, Motion};
use serde::{Deserialize, Serialize};

/// Text-editing commands handled by the focused editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EditCommand {
    /// Move the caret.
    Move(Motion),
    /// Extend the selection.
    Select(Motion),
    /// Move by visual rows (negative is up).
    MoveRows(i8),
    /// Extend the selection by visual rows.
    SelectRows(i8),
    /// Move by a screenful (negative is up).
    MovePage(i8),
    /// Extend the selection by a screenful.
    SelectPage(i8),
    /// Move to the start (`false`) or end (`true`) of the visual row.
    MoveRowEdge(bool),
    /// Extend the selection to the start or end of the visual row.
    SelectRowEdge(bool),
    /// Select all.
    SelectAll,
    /// Enter.
    Newline,
    /// Plain line break without list continuation.
    SoftNewline,
    /// Tab.
    Indent,
    /// Shift+Tab.
    Outdent,
    /// Delete backwards.
    Backspace,
    /// Delete forwards.
    DeleteForward,
    /// Delete the previous word.
    DeleteWordLeft,
    /// Delete the next word.
    DeleteWordRight,
    /// Delete to the start of the line.
    DeleteToLineStart,
    /// Delete to the end of the line.
    DeleteToLineEnd,
    /// Copy.
    Copy,
    /// Cut.
    Cut,
    /// Paste.
    Paste,
    /// Move lines up.
    MoveLinesUp,
    /// Move lines down.
    MoveLinesDown,
    /// Duplicate lines.
    DuplicateLines,
    /// Delete lines.
    DeleteLines,
    /// Toggle inline formatting.
    Inline(InlineFormat),
    /// Toggle block formatting.
    Block(BlockFormat),
    /// Insert or wrap a link.
    Link,
    /// Insert a fenced code block.
    CodeBlock,
    /// Insert a table.
    Table,
}

/// Semantic actions executable via keyboard shortcuts, menus, or command palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppAction {
    /// Open folder / switch workspace.
    OpenWorkspace,
    /// Open an external `.md` file.
    OpenExternalFile,
    /// Create a new Markdown file in the workspace.
    NewFile,
    /// Create a new folder in the workspace.
    NewFolder,
    /// Rename the active file.
    RenameFile,
    /// Move the active file to the workspace trash.
    DeleteFile,
    /// Show the active file in the system file manager.
    RevealFile,
    /// Force-flush current document to disk immediately.
    SaveNow,
    /// Close active tab.
    CloseTab,
    /// Reopen the most recently closed tab.
    ReopenTab,
    /// Activate the next tab.
    NextTab,
    /// Activate the previous tab.
    PrevTab,
    /// Activate the n-th tab (`8` is the last one).
    ActivateTab(u8),
    /// Switch between WYSIWYG and Source mode.
    ToggleSourceMode,
    /// Toggle read-only reading view.
    ToggleReadingMode,
    /// Toggle sidebar visibility.
    ToggleSidebar,
    /// Show the file tree.
    ShowFiles,
    /// Show the document outline.
    ShowOutline,
    /// Open command palette.
    OpenCommandPalette,
    /// Open quick file switcher.
    QuickOpen,
    /// Search the text of every note.
    SearchWorkspace,
    /// Add or remove tags of the open document.
    EditTags,
    /// Find in the document.
    Find,
    /// Find and replace in the document.
    Replace,
    /// Jump to the next match.
    FindNext,
    /// Jump to the previous match.
    FindPrev,
    /// Convert active external file into an internal workspace file.
    ConvertExternalToInternal,
    /// Save active external file as an internal copy.
    CopyExternalToInternal,
    /// Toggle light/dark/system theme.
    CycleTheme,
    /// Toggle typewriter scrolling mode.
    ToggleTypewriterMode,
    /// Dim everything except the current paragraph.
    ToggleFocusMode,
    /// Larger text.
    ZoomIn,
    /// Smaller text.
    ZoomOut,
    /// Default text size.
    ZoomReset,
    /// Undo last edit batch.
    Undo,
    /// Redo last undone edit batch.
    Redo,
    /// Insert a new row in the active table block.
    TableAddRow,
    /// Insert a new column in the active table block.
    TableAddColumn,
    /// Editing command for the focused editor.
    Edit(EditCommand),
    /// Quit the application.
    Quit,
}

/// Metadata for a command displayed in the Command Palette.
#[derive(Debug, Clone)]
pub struct CommandDescriptor {
    /// Action enum variant.
    pub action: AppAction,
    /// Stable command ID (matches `config.toml` `[keymap]` values).
    pub id: &'static str,
    /// Human-readable command title.
    pub title: &'static str,
    /// Default key binding (`secondary` is Cmd on macOS and Ctrl elsewhere), or empty.
    pub shortcut: &'static str,
}

const fn cmd(
    action: AppAction,
    id: &'static str,
    title: &'static str,
    shortcut: &'static str,
) -> CommandDescriptor {
    CommandDescriptor {
        action,
        id,
        title,
        shortcut,
    }
}

const fn block(level: u8) -> AppAction {
    AppAction::Edit(EditCommand::Block(BlockFormat::Heading(level)))
}

const fn inline(format: InlineFormat) -> AppAction {
    AppAction::Edit(EditCommand::Inline(format))
}

/// Built-in commands exposed in the Command Palette.
#[rustfmt::skip]
pub const BUILTIN_COMMANDS: &[CommandDescriptor] = &[
    cmd(AppAction::NewFile, "workspace.new_file", "新建笔记", "secondary-n"),
    cmd(AppAction::NewFolder, "workspace.new_folder", "新建文件夹", "secondary-shift-n"),
    cmd(AppAction::QuickOpen, "view.quick_open", "快速打开", "secondary-p"),
    cmd(AppAction::SearchWorkspace, "workspace.search", "全文搜索", "secondary-shift-f"),
    cmd(AppAction::OpenWorkspace, "workspace.open", "打开文件夹", "secondary-shift-o"),
    cmd(AppAction::OpenExternalFile, "file.open_external", "打开文件", "secondary-o"),
    cmd(AppAction::SaveNow, "editor.save", "保存", "secondary-s"),
    cmd(AppAction::RenameFile, "file.rename", "重命名", "f2"),
    cmd(AppAction::EditTags, "file.tags", "标签", ""),
    cmd(AppAction::DeleteFile, "file.delete", "删除文件", ""),
    cmd(AppAction::RevealFile, "file.reveal", "在文件管理器中显示", ""),
    cmd(AppAction::CloseTab, "tab.close", "关闭标签页", "secondary-w"),
    cmd(AppAction::ReopenTab, "tab.reopen", "重新打开标签页", "secondary-shift-t"),
    cmd(AppAction::NextTab, "tab.next", "下一个标签页", "ctrl-tab"),
    cmd(AppAction::PrevTab, "tab.previous", "上一个标签页", "ctrl-shift-tab"),
    cmd(AppAction::Find, "editor.find", "查找", "secondary-f"),
    cmd(AppAction::Replace, "editor.replace", "替换", "secondary-alt-f"),
    cmd(AppAction::ToggleSourceMode, "editor.toggle_source_mode", "源码模式", "secondary-/"),
    cmd(AppAction::ToggleReadingMode, "editor.toggle_reading_mode", "阅读模式", "secondary-shift-r"),
    cmd(AppAction::ToggleFocusMode, "editor.toggle_focus", "专注模式", "f8"),
    cmd(AppAction::ToggleTypewriterMode, "editor.toggle_typewriter", "打字机模式", "f9"),
    cmd(AppAction::ToggleSidebar, "view.toggle_sidebar", "侧边栏", "secondary-\\"),
    cmd(AppAction::ShowFiles, "view.files", "文件", "secondary-shift-e"),
    cmd(AppAction::ShowOutline, "view.outline", "大纲", "secondary-shift-l"),
    cmd(AppAction::OpenCommandPalette, "view.command_palette", "命令面板", "secondary-shift-p"),
    cmd(AppAction::CycleTheme, "view.cycle_theme", "切换主题", ""),
    cmd(AppAction::ZoomIn, "view.zoom_in", "放大", "secondary-="),
    cmd(AppAction::ZoomOut, "view.zoom_out", "缩小", "secondary--"),
    cmd(AppAction::ZoomReset, "view.zoom_reset", "实际大小", "secondary-0"),
    cmd(inline(InlineFormat::Bold), "format.bold", "加粗", "secondary-b"),
    cmd(inline(InlineFormat::Italic), "format.italic", "斜体", "secondary-i"),
    cmd(inline(InlineFormat::Code), "format.code", "行内代码", "secondary-e"),
    cmd(inline(InlineFormat::Strike), "format.strike", "删除线", "secondary-shift-x"),
    cmd(inline(InlineFormat::Highlight), "format.highlight", "高亮", "secondary-shift-h"),
    cmd(inline(InlineFormat::Math), "format.math", "行内公式", "secondary-shift-m"),
    cmd(AppAction::Edit(EditCommand::Link), "format.link", "链接", "secondary-k"),
    cmd(block(1), "format.heading_1", "一级标题", "secondary-alt-1"),
    cmd(block(2), "format.heading_2", "二级标题", "secondary-alt-2"),
    cmd(block(3), "format.heading_3", "三级标题", "secondary-alt-3"),
    cmd(block(4), "format.heading_4", "四级标题", "secondary-alt-4"),
    cmd(block(0), "format.paragraph", "正文", "secondary-alt-0"),
    cmd(AppAction::Edit(EditCommand::Block(BlockFormat::Bullet)), "format.bullet", "无序列表", "secondary-shift-8"),
    cmd(AppAction::Edit(EditCommand::Block(BlockFormat::Ordered)), "format.ordered", "有序列表", "secondary-shift-7"),
    cmd(AppAction::Edit(EditCommand::Block(BlockFormat::Task)), "format.task", "任务列表", "secondary-shift-9"),
    cmd(AppAction::Edit(EditCommand::Block(BlockFormat::Quote)), "format.quote", "引用", "secondary-shift-."),
    cmd(AppAction::Edit(EditCommand::CodeBlock), "format.code_block", "代码块", "secondary-alt-c"),
    cmd(AppAction::Edit(EditCommand::Table), "format.table", "插入表格", "secondary-alt-t"),
    cmd(AppAction::TableAddRow, "editor.table_add_row", "表格：添加行", ""),
    cmd(AppAction::TableAddColumn, "editor.table_add_column", "表格：添加列", ""),
    cmd(AppAction::Edit(EditCommand::MoveLinesUp), "editor.move_up", "上移一行", "alt-up"),
    cmd(AppAction::Edit(EditCommand::MoveLinesDown), "editor.move_down", "下移一行", "alt-down"),
    cmd(AppAction::Edit(EditCommand::DuplicateLines), "editor.duplicate", "复制一行", "secondary-shift-d"),
    cmd(AppAction::Edit(EditCommand::DeleteLines), "editor.delete_line", "删除一行", "secondary-shift-k"),
    cmd(AppAction::ConvertExternalToInternal, "workspace.convert_external", "移入工作区", ""),
    cmd(AppAction::CopyExternalToInternal, "workspace.copy_external", "复制到工作区", ""),
];

/// Render a binding such as `secondary-shift-p` the way the platform writes it.
pub fn shortcut_label(binding: &str, mac: bool) -> String {
    if binding.is_empty() {
        return String::new();
    }
    // The key itself may be `-`, as in `secondary--`.
    let (mods, key) = match binding.strip_suffix("--") {
        Some(mods) => (mods, "-"),
        None => binding.rsplit_once('-').unwrap_or(("", binding)),
    };
    let key = match key {
        "up" => "↑".to_string(),
        "down" => "↓".to_string(),
        "tab" => if mac { "⇥" } else { "Tab" }.to_string(),
        k => k.to_uppercase(),
    };
    let mods = mods.split('-').filter(|m| !m.is_empty());
    if mac {
        let glyphs: String = mods
            .map(|m| match m {
                "secondary" | "cmd" => '⌘',
                "shift" => '⇧',
                "alt" => '⌥',
                _ => '⌃',
            })
            .collect();
        format!("{glyphs}{key}")
    } else {
        mods.map(|m| match m {
            "shift" => "Shift+",
            "alt" => "Alt+",
            _ => "Ctrl+",
        })
        .collect::<String>()
            + &key
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn shortcuts_are_unique_and_labelled() {
        let mut seen = HashSet::new();
        let mut ids = HashSet::new();
        for c in BUILTIN_COMMANDS {
            assert!(ids.insert(c.id), "duplicate id {}", c.id);
            assert!(
                c.shortcut.is_empty() || seen.insert(c.shortcut),
                "duplicate shortcut {}",
                c.shortcut
            );
        }
        assert_eq!(shortcut_label("secondary-shift-p", true), "⌘⇧P");
        assert_eq!(shortcut_label("secondary--", false), "Ctrl+-");
        assert_eq!(shortcut_label("f8", true), "F8");
    }
}
