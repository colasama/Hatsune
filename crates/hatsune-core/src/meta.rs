//! Workspace metadata (`.hatsune/workspace.json`) and global configuration (`config.toml`).

use crate::error::{CoreError, Result};
use crate::paths::atomic_write;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Current supported schema version for `workspace.json`.
pub const WORKSPACE_META_VERSION: u32 = 1;

/// Where pasted or dropped attachments are stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AttachmentMode {
    /// `<doc-stem>.assets/` next to the document (Typora convention).
    #[default]
    SiblingAssets,
    /// `.hatsune/assets/<doc-key>/` centralized under the workspace metadata directory.
    WorkspaceAssets,
}

/// Workspace-level settings stored in `workspace.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceSettings {
    /// Attachment storage strategy.
    #[serde(default)]
    pub attachment_mode: AttachmentMode,
    /// Default relative directory for newly created files (`""` = root or selected folder).
    #[serde(default)]
    pub default_new_file_dir: String,
    /// Whether renaming a document offers/performs relative link updates.
    #[serde(default = "default_true")]
    pub link_update_on_rename: bool,
    /// Forward-compatibility preservation for unknown fields.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

fn default_true() -> bool {
    true
}

impl Default for WorkspaceSettings {
    fn default() -> Self {
        Self {
            attachment_mode: AttachmentMode::SiblingAssets,
            default_new_file_dir: String::new(),
            link_update_on_rename: true,
            extra: BTreeMap::new(),
        }
    }
}

/// A workspace tag definition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tag {
    /// Stable identifier (renaming does not break file associations).
    pub id: String,
    /// Human-readable display name.
    pub name: String,
    /// Optional CSS hex color (e.g. `#4f9cf9`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Preserved unknown fields.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// Per-file metadata entry stored under `workspace.json`'s `files` map.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FileMeta {
    /// Deduplicated, order-preserving list of tag IDs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Whether the file is pinned in the sidebar.
    #[serde(default, skip_serializing_if = "is_false")]
    pub pinned: bool,
    /// RFC 3339 UTC timestamp when first discovered/created.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// RFC 3339 UTC timestamp of last autosave.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// Preserved unknown fields.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

fn is_false(v: &bool) -> bool {
    !*v
}

/// Root structure of `.hatsune/workspace.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceMeta {
    /// Schema version.
    pub version: u32,
    /// Unique workspace identifier (ULID).
    pub id: String,
    /// Creation timestamp (RFC 3339 UTC).
    pub created_at: String,
    /// Workspace settings.
    #[serde(default)]
    pub settings: WorkspaceSettings,
    /// Tag definitions.
    #[serde(default)]
    pub tags: Vec<Tag>,
    /// File metadata keyed by workspace-relative POSIX path.
    #[serde(default)]
    pub files: BTreeMap<String, FileMeta>,
    /// Optional manual ordering of entries within each directory (key = dir rel path).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub order: BTreeMap<String, Vec<String>>,
    /// Preserved unknown top-level fields.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// Result of loading `workspace.json`, including whether it must be treated as read-only
/// due to a newer schema version.
#[derive(Debug, Clone)]
pub struct LoadedWorkspaceMeta {
    /// Parsed metadata.
    pub meta: WorkspaceMeta,
    /// True if disk schema version is greater than `WORKSPACE_META_VERSION`.
    pub read_only: bool,
}

impl WorkspaceMeta {
    /// Create a fresh version-1 workspace metadata instance.
    pub fn new() -> Self {
        Self {
            version: WORKSPACE_META_VERSION,
            id: ulid::Ulid::new().to_string(),
            created_at: Utc::now().to_rfc3339(),
            settings: WorkspaceSettings::default(),
            tags: Vec::new(),
            files: BTreeMap::new(),
            order: BTreeMap::new(),
            extra: BTreeMap::new(),
        }
    }

    /// Load `workspace.json`, backing up and migrating older versions if needed.
    /// If `version > WORKSPACE_META_VERSION`, returns `read_only = true`.
    pub fn load(path: &Path) -> Result<LoadedWorkspaceMeta> {
        let raw = fs::read_to_string(path)?;
        let mut meta: WorkspaceMeta = serde_json::from_str(&raw)?;
        if meta.version > WORKSPACE_META_VERSION {
            return Ok(LoadedWorkspaceMeta {
                meta,
                read_only: true,
            });
        }
        if meta.version < WORKSPACE_META_VERSION {
            let bak = path.with_extension("json.bak");
            let _ = fs::copy(path, bak);
            meta.version = WORKSPACE_META_VERSION;
            meta.save(path)?;
        }
        Ok(LoadedWorkspaceMeta {
            meta,
            read_only: false,
        })
    }

    /// Load strictly, returning `CoreError::UnsupportedVersion` if newer than supported.
    pub fn load_strict(path: &Path) -> Result<Self> {
        let loaded = Self::load(path)?;
        if loaded.read_only {
            return Err(CoreError::UnsupportedVersion {
                found: loaded.meta.version,
                max_supported: WORKSPACE_META_VERSION,
            });
        }
        Ok(loaded.meta)
    }

    /// Atomically persist `workspace.json`.
    pub fn save(&self, path: &Path) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(self)?;
        atomic_write(path, &bytes)
    }

    /// Update `updated_at` timestamp for an internal file (creating an entry if needed).
    pub fn touch_updated(&mut self, rel_path: &str) {
        let now = Utc::now().to_rfc3339();
        let entry = self.files.entry(rel_path.to_string()).or_default();
        if entry.created_at.is_none() {
            entry.created_at = Some(now.clone());
        }
        entry.updated_at = Some(now);
    }

    /// Toggle or set pinned state on a file.
    pub fn set_pinned(&mut self, rel_path: &str, pinned: bool) {
        let entry = self.files.entry(rel_path.to_string()).or_default();
        entry.pinned = pinned;
    }

    /// Set manual entry ordering for a directory (relative path, `""` for root).
    pub fn set_dir_order(&mut self, dir_rel: &str, entries: Vec<String>) {
        if entries.is_empty() {
            self.order.remove(dir_rel);
        } else {
            self.order.insert(dir_rel.to_string(), entries);
        }
    }
}

impl Default for WorkspaceMeta {
    fn default() -> Self {
        Self::new()
    }
}

/// Theme preference stored in global config and session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemePreference {
    /// Light theme.
    Light,
    /// Dark theme.
    Dark,
    /// Follow OS appearance.
    #[default]
    System,
}

/// Global editor preferences in `config.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GlobalEditorConfig {
    /// Maximum content column width in logical pixels.
    #[serde(default = "default_content_width")]
    pub content_width: u32,
    /// Autosave debounce delay in milliseconds.
    #[serde(default = "default_autosave_debounce_ms")]
    pub autosave_debounce_ms: u64,
    /// Whether typewriter scrolling is enabled.
    #[serde(default)]
    pub typewriter_mode: bool,
    /// Whether remote http(s) images are fetched automatically (off by default).
    #[serde(default)]
    pub allow_remote_images: bool,
}

fn default_content_width() -> u32 {
    720
}

fn default_autosave_debounce_ms() -> u64 {
    250
}

impl Default for GlobalEditorConfig {
    fn default() -> Self {
        Self {
            content_width: default_content_width(),
            autosave_debounce_ms: default_autosave_debounce_ms(),
            typewriter_mode: false,
            allow_remote_images: false,
        }
    }
}

/// Global application configuration (`~/.config/hatsune/config.toml`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GlobalConfig {
    /// Last opened workspace directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_workspace: Option<PathBuf>,
    /// Global theme preference.
    #[serde(default)]
    pub theme: ThemePreference,
    /// UI/editor font scale factor.
    #[serde(default = "default_font_scale")]
    pub font_scale: f32,
    /// Default attachment storage mode.
    #[serde(default)]
    pub attachment_mode: AttachmentMode,
    /// Recently opened workspaces.
    #[serde(default)]
    pub recent_workspaces: Vec<PathBuf>,
    /// Editor preferences.
    #[serde(default)]
    pub editor: GlobalEditorConfig,
    /// Custom keymap overrides (`"ctrl+shift+k" = "workspace.convert_external"`).
    #[serde(default)]
    pub keymap: BTreeMap<String, String>,
}

fn default_font_scale() -> f32 {
    1.0
}

impl Default for GlobalConfig {
    fn default() -> Self {
        Self {
            last_workspace: None,
            theme: ThemePreference::System,
            font_scale: default_font_scale(),
            attachment_mode: AttachmentMode::SiblingAssets,
            recent_workspaces: Vec::new(),
            editor: GlobalEditorConfig::default(),
            keymap: BTreeMap::new(),
        }
    }
}

impl GlobalConfig {
    /// Load `config.toml` or return defaults if missing.
    pub fn load_or_default(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(raw) => toml::from_str(&raw).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    /// Persist `config.toml` atomically.
    pub fn save(&self, path: &Path) -> Result<()> {
        let raw = toml::to_string_pretty(self)?;
        atomic_write(path, raw.as_bytes())
    }

    /// Record a workspace as the most recent.
    pub fn record_workspace(&mut self, root: PathBuf) {
        self.last_workspace = Some(root.clone());
        self.recent_workspaces.retain(|p| p != &root);
        self.recent_workspaces.insert(0, root);
        self.recent_workspaces.truncate(12);
    }
}
