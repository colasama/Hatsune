//! Session persistence (`.hatsune/session.json`) and resilient restoration.

use crate::error::Result;
use crate::fs_tree::TreeSortOrder;
use crate::meta::ThemePreference;
use crate::paths::{DocumentOrigin, atomic_write};
use crate::tags::TagFilter;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Current session schema version.
pub const SESSION_VERSION: u32 = 1;

/// Saved window geometry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowGeometry {
    /// Logical width.
    pub width: u32,
    /// Logical height.
    pub height: u32,
    /// X position.
    pub x: i32,
    /// Y position.
    pub y: i32,
    /// Whether the window is maximized.
    pub maximized: bool,
}

impl Default for WindowGeometry {
    fn default() -> Self {
        Self {
            width: 1280,
            height: 800,
            x: 100,
            y: 80,
            maximized: false,
        }
    }
}

/// Editor view mode per tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EditorMode {
    /// Block-level WYSIWYG hybrid editing.
    #[default]
    Wysiwyg,
    /// Raw Markdown source with syntax highlighting.
    Source,
    /// Read-only rendered reading view.
    Reading,
}

/// Cursor selection as UTF-8 byte offsets in the source text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CursorPosition {
    /// Selection anchor byte offset.
    pub anchor: usize,
    /// Selection head (caret) byte offset.
    pub head: usize,
}

/// Scroll position as top visible block index + logical pixel offset within that block.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct ScrollPosition {
    /// First visible top-level block index.
    pub block: usize,
    /// Vertical offset inside that block in logical pixels.
    pub offset: f32,
}

/// State of a single open editor tab.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TabSession {
    /// Internal or external document origin.
    #[serde(flatten)]
    pub origin: DocumentOrigin,
    /// Current editor mode.
    #[serde(default)]
    pub mode: EditorMode,
    /// Cursor/selection byte offsets.
    #[serde(default)]
    pub cursor: CursorPosition,
    /// Scroll anchor.
    #[serde(default)]
    pub scroll: ScrollPosition,
    /// Whether split preview pane is open.
    #[serde(default)]
    pub preview_open: bool,
}

/// Saved sidebar state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SidebarSession {
    /// Whether sidebar is visible.
    #[serde(default = "default_true")]
    pub visible: bool,
    /// Sidebar width in logical pixels.
    #[serde(default = "default_sidebar_width")]
    pub width: u32,
    /// Expanded directory relative paths.
    #[serde(default)]
    pub expanded: Vec<String>,
    /// Whether the "External" group is expanded.
    #[serde(default = "default_true")]
    pub external_expanded: bool,
    /// Active tag filter.
    #[serde(default)]
    pub tag_filter: TagFilter,
    /// Tree sort order.
    #[serde(default)]
    pub sort: TreeSortOrder,
    /// Currently highlighted file in sidebar (relative path).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_file: Option<String>,
}

fn default_true() -> bool {
    true
}

fn default_sidebar_width() -> u32 {
    260
}

impl Default for SidebarSession {
    fn default() -> Self {
        Self {
            visible: true,
            width: default_sidebar_width(),
            expanded: Vec::new(),
            external_expanded: true,
            tag_filter: TagFilter::default(),
            sort: TreeSortOrder::Name,
            selected_file: None,
        }
    }
}

/// Saved editor display preferences.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EditorSession {
    /// Maximum content column width in logical pixels.
    #[serde(default = "default_content_width")]
    pub content_width: u32,
    /// Font scaling factor.
    #[serde(default = "default_font_scale")]
    pub font_scale: f32,
}

fn default_content_width() -> u32 {
    720
}

fn default_font_scale() -> f32 {
    1.0
}

impl Default for EditorSession {
    fn default() -> Self {
        Self {
            content_width: default_content_width(),
            font_scale: default_font_scale(),
        }
    }
}

/// Full `.hatsune/session.json` structure.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Session {
    /// Schema version.
    #[serde(default = "default_version")]
    pub version: u32,
    /// Last saved timestamp (RFC 3339 UTC).
    #[serde(default)]
    pub saved_at: String,
    /// Window geometry.
    #[serde(default)]
    pub window: WindowGeometry,
    /// Open tabs in order.
    #[serde(default)]
    pub tabs: Vec<TabSession>,
    /// Index of the active tab.
    #[serde(default)]
    pub active_tab: usize,
    /// Sidebar state.
    #[serde(default)]
    pub sidebar: SidebarSession,
    /// Editor layout preferences.
    #[serde(default)]
    pub editor: EditorSession,
    /// Theme preference.
    #[serde(default)]
    pub theme: ThemePreference,
    /// Recently opened external files.
    #[serde(default)]
    pub recent_external: Vec<PathBuf>,
    /// Forward-compatible unknown fields.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

fn default_version() -> u32 {
    SESSION_VERSION
}

impl Default for Session {
    fn default() -> Self {
        Self {
            version: SESSION_VERSION,
            saved_at: Utc::now().to_rfc3339(),
            window: WindowGeometry::default(),
            tabs: Vec::new(),
            active_tab: 0,
            sidebar: SidebarSession::default(),
            editor: EditorSession::default(),
            theme: ThemePreference::System,
            recent_external: Vec::new(),
            extra: BTreeMap::new(),
        }
    }
}

/// Report returned by [`Session::reconcile`] when restoring a session against disk.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReconcileReport {
    /// Internal paths skipped because they no longer exist.
    pub missing_internal: Vec<String>,
    /// External paths skipped because they are no longer on disk.
    pub missing_external: Vec<PathBuf>,
}

impl Session {
    /// Load `session.json`, gracefully falling back to defaults if missing or corrupt.
    pub fn load_or_default(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(raw) => serde_json::from_str(&raw).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    /// Atomically persist `session.json` with an updated `saved_at` timestamp.
    pub fn save(&mut self, path: &Path) -> Result<()> {
        self.saved_at = Utc::now().to_rfc3339();
        let bytes = serde_json::to_vec_pretty(self)?;
        atomic_write(path, &bytes)
    }

    /// Reconcile saved tabs and recent external files against the actual filesystem.
    /// Missing internal tabs are dropped silently; missing external tabs are dropped and reported.
    pub fn reconcile(&mut self, workspace_root: &Path) -> ReconcileReport {
        let mut report = ReconcileReport::default();
        let mut kept_tabs = Vec::with_capacity(self.tabs.len());
        let old_active = self.active_tab;
        let mut new_active = 0usize;

        for (idx, tab) in self.tabs.drain(..).enumerate() {
            let abs = tab.origin.to_abs(workspace_root);
            if abs.is_file() {
                if idx == old_active {
                    new_active = kept_tabs.len();
                }
                kept_tabs.push(tab);
            } else {
                match &tab.origin {
                    DocumentOrigin::Internal(rel) => {
                        report.missing_internal.push(rel.as_str().to_string());
                    }
                    DocumentOrigin::External(p) => {
                        report.missing_external.push(p.clone());
                    }
                }
            }
        }

        self.tabs = kept_tabs;
        if self.tabs.is_empty() {
            self.active_tab = 0;
        } else {
            self.active_tab = new_active.min(self.tabs.len() - 1);
        }

        self.recent_external.retain(|p| p.is_file());
        report
    }

    /// Record an external file in `recent_external` (deduplicated, MRU order).
    pub fn record_external(&mut self, path: PathBuf) {
        self.recent_external.retain(|p| p != &path);
        self.recent_external.insert(0, path);
        self.recent_external.truncate(20);
    }
}
