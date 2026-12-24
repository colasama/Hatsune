//! Application state modules: editor buffer, tabs, and workspace coordination.

pub mod editor_state;
pub mod tabs;
pub mod workspace_state;

pub use editor_state::{EditTransaction, EditorState, ImeComposition, SaveVisualState};
pub use tabs::{OpenTab, TabManager};
pub use workspace_state::{BannerNotice, WorkspaceState};
