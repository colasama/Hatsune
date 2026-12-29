//! Workspace lifecycle, file operations, metadata consistency, and link updates.

use crate::error::{CoreError, Result};
use crate::external::deduplicate_name;
use crate::fs_tree::{TreeNode, scan_workspace};
use crate::lock::WorkspaceLock;
use crate::meta::{FileMeta, WorkspaceMeta};
use crate::paths::{
    DocumentOrigin, RelPath, atomic_write, canonical_or_clean, rel_within_workspace,
};
use crate::session::{ReconcileReport, Session};
use crate::tags::{TagFilter, filter_tree};
use std::fs;
use std::path::{Path, PathBuf};

/// Events emitted by workspace mutations for UI subscribers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkspaceEvent {
    /// Directory tree changed.
    TreeChanged,
    /// `workspace.json` metadata changed.
    MetaChanged,
    /// External file list changed.
    ExternalListChanged,
}

/// A deleted entry kept under `.hatsune/trash/` so the deletion can be undone.
#[derive(Debug, Clone)]
pub struct TrashedEntry {
    /// Where the entry lived.
    pub original: RelPath,
    trashed_at: PathBuf,
    meta: Vec<(String, FileMeta)>,
}

/// Represents an opened Hatsune workspace backed by a directory + `.hatsune/` metadata.
pub struct Workspace {
    root: PathBuf,
    meta: WorkspaceMeta,
    session: Session,
    read_only: bool,
    _lock: Option<WorkspaceLock>,
}

impl Workspace {
    /// Initialize a brand-new workspace at `root`, creating `.hatsune/workspace.json` and acquiring the lock.
    pub fn create(root: impl AsRef<Path>) -> Result<Self> {
        let root_path = root.as_ref();
        fs::create_dir_all(root_path)?;
        let root = canonical_or_clean(root_path);
        let hatsune_dir = root.join(".hatsune");
        fs::create_dir_all(hatsune_dir.join("recovery"))?;
        fs::create_dir_all(hatsune_dir.join("cache/render"))?;

        let lock = WorkspaceLock::acquire(&hatsune_dir)?;
        let meta = WorkspaceMeta::new();
        meta.save(&hatsune_dir.join("workspace.json"))?;
        let mut session = Session::default();
        session.save(&hatsune_dir.join("session.json"))?;

        Ok(Self {
            root,
            meta,
            session,
            read_only: false,
            _lock: Some(lock),
        })
    }

    /// Open an existing workspace at `root` (fails if `.hatsune/workspace.json` does not exist).
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = canonical_or_clean(root.as_ref());
        let hatsune_dir = root.join(".hatsune");
        let meta_path = hatsune_dir.join("workspace.json");
        if !meta_path.is_file() {
            return Err(CoreError::NotFound(meta_path));
        }

        let lock = WorkspaceLock::acquire(&hatsune_dir)?;
        let loaded = WorkspaceMeta::load(&meta_path)?;
        let session = Session::load_or_default(&hatsune_dir.join("session.json"));

        Ok(Self {
            root,
            meta: loaded.meta,
            session,
            read_only: loaded.read_only,
            _lock: Some(lock),
        })
    }

    /// Open `root` if `.hatsune/workspace.json` exists, otherwise initialize it.
    pub fn open_or_create(root: impl AsRef<Path>) -> Result<Self> {
        let root_path = root.as_ref();
        if root_path.join(".hatsune/workspace.json").is_file() {
            Self::open(root_path)
        } else {
            Self::create(root_path)
        }
    }

    /// Workspace root absolute path.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// `.hatsune/` metadata directory path.
    pub fn hatsune_dir(&self) -> PathBuf {
        self.root.join(".hatsune")
    }

    /// `.hatsune/recovery/` directory path.
    pub fn recovery_dir(&self) -> PathBuf {
        self.hatsune_dir().join("recovery")
    }

    /// `.hatsune/cache/render/` directory path.
    pub fn render_cache_dir(&self) -> PathBuf {
        self.hatsune_dir().join("cache/render")
    }

    /// Whether the workspace was opened in read-only mode (e.g. newer schema version).
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Borrow workspace metadata.
    pub fn meta(&self) -> &WorkspaceMeta {
        &self.meta
    }

    /// Mutably borrow workspace metadata.
    pub fn meta_mut(&mut self) -> &mut WorkspaceMeta {
        &mut self.meta
    }

    /// Borrow session state.
    pub fn session(&self) -> &Session {
        &self.session
    }

    /// Mutably borrow session state.
    pub fn session_mut(&mut self) -> &mut Session {
        &mut self.session
    }

    /// Reconcile loaded session against the filesystem.
    pub fn reconcile_session(&mut self) -> ReconcileReport {
        self.session.reconcile(&self.root)
    }

    /// Persist `workspace.json` atomically.
    pub fn save_meta(&self) -> Result<()> {
        if self.read_only {
            return Err(CoreError::ReadOnly(
                "workspace metadata is read-only".to_string(),
            ));
        }
        self.meta.save(&self.hatsune_dir().join("workspace.json"))
    }

    /// Persist `session.json` atomically.
    pub fn save_session(&mut self) -> Result<()> {
        self.session.save(&self.hatsune_dir().join("session.json"))
    }

    /// Classify any filesystem path as `Internal` or `External`.
    pub fn classify_path(&self, path: &Path) -> DocumentOrigin {
        if let Some(rel) = rel_within_workspace(&self.root, path) {
            DocumentOrigin::Internal(rel)
        } else {
            DocumentOrigin::External(canonical_or_clean(path))
        }
    }

    /// Scan the full workspace directory tree.
    pub fn scan_tree(&self) -> Result<TreeNode> {
        scan_workspace(&self.root, &self.meta)
    }

    /// Produce a filtered virtual tree without touching the filesystem.
    pub fn filtered_tree(&self, filter: &TagFilter) -> Result<Option<TreeNode>> {
        let tree = self.scan_tree()?;
        Ok(filter_tree(&tree, &self.meta, filter))
    }

    /// Create a new Markdown file inside the workspace with automatic deduplication
    /// (`Untitled.md`, `Untitled 1.md`, ...).
    pub fn create_file(
        &mut self,
        dir: Option<&RelPath>,
        base_name: Option<&str>,
    ) -> Result<RelPath> {
        if self.read_only {
            return Err(CoreError::ReadOnly("workspace is read-only".to_string()));
        }
        let target_dir = match dir {
            Some(d) => d.clone(),
            None if !self.meta.settings.default_new_file_dir.is_empty() => {
                RelPath::new(&self.meta.settings.default_new_file_dir)?
            }
            None => RelPath::root(),
        };
        let abs_dir = target_dir.to_abs(&self.root);
        fs::create_dir_all(&abs_dir)?;

        let desired = base_name.unwrap_or("Untitled.md");
        let unique = deduplicate_name(&abs_dir, desired);
        let rel = target_dir.join(&unique)?;
        let abs = rel.to_abs(&self.root);

        atomic_write(&abs, b"")?;
        self.meta.touch_updated(rel.as_str());
        self.save_meta()?;
        Ok(rel)
    }

    /// Create a subdirectory inside the workspace.
    pub fn create_dir(&self, parent: Option<&RelPath>, name: &str) -> Result<RelPath> {
        let base = parent.cloned().unwrap_or_else(RelPath::root);
        let rel = base.join(name)?;
        let abs = rel.to_abs(&self.root);
        if abs.exists() {
            return Err(CoreError::AlreadyExists(abs));
        }
        fs::create_dir_all(&abs)?;
        Ok(rel)
    }

    /// Rename or move an internal file or directory, migrating `workspace.json` metadata and
    /// `session.json` tab paths. If `update_links` is true, updates relative links in other `.md` files.
    /// Returns the list of other documents whose links were updated.
    pub fn rename_entry(
        &mut self,
        from: &RelPath,
        to: &RelPath,
        update_links: bool,
    ) -> Result<Vec<RelPath>> {
        if self.read_only {
            return Err(CoreError::ReadOnly("workspace is read-only".to_string()));
        }
        let from_abs = from.to_abs(&self.root);
        let to_abs = to.to_abs(&self.root);
        if !from_abs.exists() {
            return Err(CoreError::NotFound(from_abs));
        }
        // On case-insensitive filesystems `note.md` → `Note.md` finds itself at the target.
        let same_entry = from.as_str().to_lowercase() == to.as_str().to_lowercase()
            && canonical_or_clean(&from_abs) == canonical_or_clean(&to_abs);
        if to_abs.exists() && !same_entry {
            return Err(CoreError::AlreadyExists(to_abs));
        }
        if let Some(parent) = to_abs.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(&from_abs, &to_abs)?;

        // Migrate metadata keys (exact file or directory prefix).
        let from_str = from.as_str().to_string();
        let to_str = to.as_str().to_string();
        let from_prefix = format!("{from_str}/");
        let keys_to_move: Vec<String> = self
            .meta
            .files
            .keys()
            .filter(|k| **k == from_str || k.starts_with(&from_prefix))
            .cloned()
            .collect();

        for old_key in keys_to_move {
            if let Some(val) = self.meta.files.remove(&old_key) {
                let new_key = if old_key == from_str {
                    to_str.clone()
                } else {
                    format!("{to_str}{}", &old_key[from_str.len()..])
                };
                self.meta.files.insert(new_key, val);
            }
        }

        // Update session tabs.
        for tab in &mut self.session.tabs {
            if let DocumentOrigin::Internal(ref rel) = tab.origin {
                if rel.as_str() == from_str {
                    tab.origin = DocumentOrigin::Internal(to.clone());
                } else if rel.as_str().starts_with(&from_prefix) {
                    let suffix = &rel.as_str()[from_str.len()..];
                    if let Ok(updated) = RelPath::new(format!("{to_str}{suffix}")) {
                        tab.origin = DocumentOrigin::Internal(updated);
                    }
                }
            }
        }

        let mut updated_docs = Vec::new();
        if update_links && from.is_markdown() && to.is_markdown() {
            let tree = self.scan_tree()?;
            let old_name = from.file_name().unwrap_or("");
            let new_name = to.file_name().unwrap_or("");
            for file in tree.collect_files() {
                if !file.is_markdown() || &file == to {
                    continue;
                }
                let abs = file.to_abs(&self.root);
                if let Ok(text) = fs::read_to_string(&abs) {
                    let replaced = text
                        .replace(&format!("]({from_str})"), &format!("]({to_str})"))
                        .replace(&format!("](./{old_name})"), &format!("](./{new_name})"))
                        .replace(&format!("]({old_name})"), &format!("]({new_name})"));
                    if replaced != text && atomic_write(&abs, replaced.as_bytes()).is_ok() {
                        updated_docs.push(file);
                    }
                }
            }
        }

        self.save_meta()?;
        let _ = self.save_session();
        Ok(updated_docs)
    }

    /// Move an internal file or directory into `.hatsune/trash/`, keeping what is needed to
    /// undo it with [`Self::restore_entry`].
    pub fn trash_entry(&mut self, rel: &RelPath) -> Result<TrashedEntry> {
        if self.read_only {
            return Err(CoreError::ReadOnly("workspace is read-only".to_string()));
        }
        let abs = rel.to_abs(&self.root);
        if rel.is_root() || !abs.exists() {
            return Err(CoreError::NotFound(abs));
        }
        let slot = self
            .hatsune_dir()
            .join("trash")
            .join(ulid::Ulid::new().to_string());
        fs::create_dir_all(&slot)?;
        let trashed_at = slot.join(rel.file_name().unwrap_or("entry"));
        fs::rename(&abs, &trashed_at)?;

        let key = rel.as_str().to_string();
        let prefix = format!("{key}/");
        let owned = |k: &str| k == key || k.starts_with(&prefix);
        let meta = self
            .meta
            .files
            .iter()
            .filter(|(k, _)| owned(k))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        self.meta.files.retain(|k, _| !owned(k));
        self.save_meta()?;
        Ok(TrashedEntry {
            original: rel.clone(),
            trashed_at,
            meta,
        })
    }

    /// Put a trashed entry back. Uses a free name if the original path is taken again.
    pub fn restore_entry(&mut self, entry: TrashedEntry) -> Result<RelPath> {
        let parent = entry.original.parent().unwrap_or_else(RelPath::root);
        let dir = parent.to_abs(&self.root);
        fs::create_dir_all(&dir)?;
        let name = deduplicate_name(&dir, entry.original.file_name().unwrap_or("entry"));
        let rel = parent.join(&name)?;
        fs::rename(&entry.trashed_at, rel.to_abs(&self.root))?;
        if let Some(slot) = entry.trashed_at.parent() {
            let _ = fs::remove_dir(slot);
        }
        for (key, value) in entry.meta {
            let suffix = &key[entry.original.as_str().len()..];
            self.meta
                .files
                .insert(format!("{}{suffix}", rel.as_str()), value);
        }
        self.save_meta()?;
        Ok(rel)
    }

    /// Delete an internal file or directory and clean up its metadata & session entries.
    pub fn delete_entry(&mut self, rel: &RelPath) -> Result<()> {
        if self.read_only {
            return Err(CoreError::ReadOnly("workspace is read-only".to_string()));
        }
        let abs = rel.to_abs(&self.root);
        if !abs.exists() {
            return Err(CoreError::NotFound(abs));
        }
        if abs.is_dir() {
            fs::remove_dir_all(&abs)?;
        } else {
            fs::remove_file(&abs)?;
        }

        let key = rel.as_str().to_string();
        let prefix = format!("{key}/");
        self.meta
            .files
            .retain(|k, _| k != &key && !k.starts_with(&prefix));
        self.session.tabs.retain(|tab| match &tab.origin {
            DocumentOrigin::Internal(r) => r.as_str() != key && !r.as_str().starts_with(&prefix),
            DocumentOrigin::External(_) => true,
        });
        if self.session.active_tab >= self.session.tabs.len() && !self.session.tabs.is_empty() {
            self.session.active_tab = self.session.tabs.len() - 1;
        }
        self.save_meta()?;
        let _ = self.save_session();
        Ok(())
    }

    /// Remove metadata entries in `workspace.json` whose files no longer exist on disk.
    pub fn prune_orphan_metadata(&mut self) -> usize {
        let before = self.meta.files.len();
        let root = self.root.clone();
        self.meta.files.retain(|k, _| {
            RelPath::new(k)
                .map(|r| r.to_abs(&root).exists())
                .unwrap_or(false)
        });
        before - self.meta.files.len()
    }
}
