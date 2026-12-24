//! Keyboard actions and command palette registry for Hatsune.

use serde::{Deserialize, Serialize};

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
    /// Force-flush current document to disk immediately.
    SaveNow,
    /// Close active tab.
    CloseTab,
    /// Switch between WYSIWYG and Source mode (`Ctrl+/`).
    ToggleSourceMode,
    /// Toggle read-only reading view.
    ToggleReadingMode,
    /// Toggle sidebar visibility (`Ctrl+B`).
    ToggleSidebar,
    /// Open command palette (`Ctrl+Shift+P`).
    OpenCommandPalette,
    /// Open quick file switcher (`Ctrl+P`).
    QuickOpen,
    /// Convert active external file into an internal workspace file.
    ConvertExternalToInternal,
    /// Save active external file as an internal copy.
    CopyExternalToInternal,
    /// Toggle light/dark/system theme.
    CycleTheme,
    /// Toggle typewriter scrolling mode.
    ToggleTypewriterMode,
    /// Undo last edit batch.
    Undo,
    /// Redo last undone edit batch.
    Redo,
    /// Insert a new row in the active table block.
    TableAddRow,
    /// Insert a new column in the active table block.
    TableAddColumn,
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
    /// Default shortcut hint.
    pub shortcut: &'static str,
}

/// Built-in commands exposed in the Command Palette.
pub const BUILTIN_COMMANDS: &[CommandDescriptor] = &[
    CommandDescriptor {
        action: AppAction::NewFile,
        id: "workspace.new_file",
        title: "New Note",
        shortcut: "Ctrl+N",
    },
    CommandDescriptor {
        action: AppAction::OpenWorkspace,
        id: "workspace.open",
        title: "Open Workspace Folder",
        shortcut: "Ctrl+Shift+O",
    },
    CommandDescriptor {
        action: AppAction::OpenExternalFile,
        id: "file.open_external",
        title: "Open External File",
        shortcut: "Ctrl+O",
    },
    CommandDescriptor {
        action: AppAction::SaveNow,
        id: "editor.save",
        title: "Save Immediately",
        shortcut: "Ctrl+S",
    },
    CommandDescriptor {
        action: AppAction::ToggleSourceMode,
        id: "editor.toggle_source_mode",
        title: "Toggle Source Mode",
        shortcut: "Ctrl+/",
    },
    CommandDescriptor {
        action: AppAction::ToggleReadingMode,
        id: "editor.toggle_reading_mode",
        title: "Toggle Reading View",
        shortcut: "Ctrl+Shift+R",
    },
    CommandDescriptor {
        action: AppAction::ToggleSidebar,
        id: "view.toggle_sidebar",
        title: "Toggle Sidebar",
        shortcut: "Ctrl+B",
    },
    CommandDescriptor {
        action: AppAction::QuickOpen,
        id: "view.quick_open",
        title: "Quick Open File",
        shortcut: "Ctrl+P",
    },
    CommandDescriptor {
        action: AppAction::OpenCommandPalette,
        id: "view.command_palette",
        title: "Command Palette",
        shortcut: "Ctrl+Shift+P",
    },
    CommandDescriptor {
        action: AppAction::ConvertExternalToInternal,
        id: "workspace.convert_external",
        title: "Convert External File to Internal",
        shortcut: "Ctrl+Shift+K",
    },
    CommandDescriptor {
        action: AppAction::CopyExternalToInternal,
        id: "workspace.copy_external",
        title: "Save External File as Internal Copy",
        shortcut: "",
    },
    CommandDescriptor {
        action: AppAction::CycleTheme,
        id: "view.cycle_theme",
        title: "Cycle Theme (Light / Dark / System)",
        shortcut: "",
    },
    CommandDescriptor {
        action: AppAction::ToggleTypewriterMode,
        id: "editor.toggle_typewriter",
        title: "Toggle Typewriter Scrolling",
        shortcut: "",
    },
    CommandDescriptor {
        action: AppAction::TableAddRow,
        id: "editor.table_add_row",
        title: "Table: Add Row Below",
        shortcut: "",
    },
    CommandDescriptor {
        action: AppAction::TableAddColumn,
        id: "editor.table_add_column",
        title: "Table: Add Column Right",
        shortcut: "",
    },
];
