//! Workspace UI state: file tree, filtered tree, sidebar expansion, external list, and notices.

use hatsune_core::{Session, TagFilter, TreeNode, Workspace, WorkspaceWatcher};
use std::collections::BTreeSet;
use std::path::PathBuf;

/// Non-modal notice banner shown at top of editor or sidebar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BannerNotice {
    /// Informational notice (e.g. missing external file on restore).
    Info(String),
    /// Save conflict requiring user choice (Keep Mine / Load Disk).
    Conflict {
        /// Path of the conflicting file.
        path: PathBuf,
    },
    /// Crash recovery journal loaded.
    Recovered {
        /// Path of the recovered file.
        path: PathBuf,
    },
}

/// Live UI state associated with an opened [`Workspace`].
pub struct WorkspaceState {
    /// Underlying core workspace.
    pub workspace: Workspace,
    /// Full scanned directory tree.
    pub tree: TreeNode,
    /// Virtual filtered tree (equals `tree` when `tag_filter` is empty).
    pub visible_tree: Option<TreeNode>,
    /// Expanded directory relative paths.
    pub expanded_dirs: BTreeSet<String>,
    /// Currently selected directory or file in sidebar.
    pub selected_path: Option<String>,
    /// Active tag filter.
    pub tag_filter: TagFilter,
    /// Sidebar visibility.
    pub sidebar_visible: bool,
    /// Sidebar width in logical pixels.
    pub sidebar_width: u32,
    /// Whether the "External" sidebar group is expanded.
    pub external_expanded: bool,
    /// Optional background filesystem watcher.
    pub watcher: Option<WorkspaceWatcher>,
    /// Non-modal notice banners.
    pub notices: Vec<BannerNotice>,
    /// Session as last written to disk.
    pub saved_session: Option<Session>,
}

impl WorkspaceState {
    /// Wrap an opened [`Workspace`] and scan its directory tree.
    pub fn new(workspace: Workspace) -> hatsune_core::Result<Self> {
        let expanded_dirs: BTreeSet<String> = workspace
            .session()
            .sidebar
            .expanded
            .iter()
            .cloned()
            .collect();
        let tag_filter = workspace.session().sidebar.tag_filter.clone();
        let sidebar_visible = workspace.session().sidebar.visible;
        let sidebar_width = workspace.session().sidebar.width;
        let external_expanded = workspace.session().sidebar.external_expanded;
        let selected_path = workspace.session().sidebar.selected_file.clone();

        let tree = workspace.scan_tree()?;
        let visible_tree = hatsune_core::filter_tree(&tree, workspace.meta(), &tag_filter);
        let watcher = WorkspaceWatcher::new(workspace.root()).ok();

        Ok(Self {
            workspace,
            tree,
            visible_tree,
            expanded_dirs,
            selected_path,
            saved_session: None,
            tag_filter,
            sidebar_visible,
            sidebar_width,
            external_expanded,
            watcher,
            notices: Vec::new(),
        })
    }

    /// Rescan the workspace directory tree and recompute the filtered virtual tree.
    pub fn refresh_tree(&mut self) -> hatsune_core::Result<()> {
        self.tree = self.workspace.scan_tree()?;
        self.visible_tree =
            hatsune_core::filter_tree(&self.tree, self.workspace.meta(), &self.tag_filter);
        Ok(())
    }

    /// Update the active tag filter and recompute the read-only virtual view.
    pub fn set_tag_filter(&mut self, filter: TagFilter) {
        self.tag_filter = filter;
        self.visible_tree =
            hatsune_core::filter_tree(&self.tree, self.workspace.meta(), &self.tag_filter);
    }

    /// Toggle a directory's expanded state in the sidebar.
    pub fn toggle_dir_expanded(&mut self, rel_dir: &str) {
        if !self.expanded_dirs.remove(rel_dir) {
            self.expanded_dirs.insert(rel_dir.to_string());
        }
    }

    /// Sync sidebar UI state back into `workspace.session_mut()`.
    pub fn sync_to_session(&mut self) {
        let sess = self.workspace.session_mut();
        sess.sidebar.visible = self.sidebar_visible;
        sess.sidebar.width = self.sidebar_width;
        sess.sidebar.expanded = self.expanded_dirs.iter().cloned().collect();
        sess.sidebar.external_expanded = self.external_expanded;
        sess.sidebar.tag_filter = self.tag_filter.clone();
        sess.sidebar.selected_file = self.selected_path.clone();
    }
}
