//! Core domain logic for Hatsune: workspace, file tree, metadata, tags, session,
//! real-time autosave, crash recovery, file watching, and external file conversion.

pub mod autosave;
pub mod error;
pub mod external;
pub mod fs_tree;
pub mod lock;
pub mod meta;
pub mod paths;
pub mod session;
pub mod tags;
pub mod watcher;
pub mod workspace;

pub use autosave::{RecoveryEntry, SaveCoordinator, SaveOutcome};
pub use error::{CoreError, Result};
pub use external::{ConvertMode, ConvertOptions, ConvertResult, convert_external_to_internal};
pub use fs_tree::{TreeNode, TreeNodeKind, TreeSortOrder, scan_workspace};
pub use lock::{LockInfo, WorkspaceLock};
pub use meta::{
    AttachmentMode, FileMeta, GlobalConfig, Tag, ThemePreference, WORKSPACE_META_VERSION,
    WorkspaceMeta, WorkspaceSettings,
};
pub use paths::{AppDirs, DocumentOrigin, RelPath, atomic_write, content_hash};
pub use session::{
    CursorPosition, EditorMode, EditorSession, ReconcileReport, ScrollPosition, Session,
    SidebarSession, TabSession, WindowGeometry,
};
pub use tags::{TagFilter, TagFilterMode, TagManager, filter_tree};
pub use watcher::{WatchEvent, WorkspaceWatcher};
pub use workspace::{TrashedEntry, Workspace, WorkspaceEvent};
