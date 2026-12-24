//! Path normalization, workspace-relative paths, document keys, and atomic writes.

use crate::error::{CoreError, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};

/// A normalized POSIX-style path relative to the workspace root (e.g. `notes/meeting.md`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RelPath(String);

impl RelPath {
    /// Create a normalized `RelPath` from a string or path, rejecting `..` escapes and absolute paths.
    pub fn new(raw: impl AsRef<str>) -> Result<Self> {
        let s = raw.as_ref().replace('\\', "/");
        let mut parts: Vec<&str> = Vec::new();
        for seg in s.split('/') {
            match seg {
                "" | "." => continue,
                ".." => {
                    return Err(CoreError::InvalidPath(format!(
                        "relative path cannot contain '..': {}",
                        raw.as_ref()
                    )));
                }
                other => parts.push(other),
            }
        }
        Ok(Self(parts.join("/")))
    }

    /// Root relative path (`""`).
    pub fn root() -> Self {
        Self(String::new())
    }

    /// Returns `true` if this represents the workspace root (`""`).
    pub fn is_root(&self) -> bool {
        self.0.is_empty()
    }

    /// Borrow as POSIX string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Convert to an OS path joined onto `workspace_root`.
    pub fn to_abs(&self, workspace_root: &Path) -> PathBuf {
        if self.0.is_empty() {
            workspace_root.to_path_buf()
        } else {
            let mut out = workspace_root.to_path_buf();
            for seg in self.0.split('/') {
                out.push(seg);
            }
            out
        }
    }

    /// Join a single child segment or relative subpath.
    pub fn join(&self, child: impl AsRef<str>) -> Result<Self> {
        if self.0.is_empty() {
            Self::new(child)
        } else {
            Self::new(format!("{}/{}", self.0, child.as_ref()))
        }
    }

    /// Parent relative path, or `None` if already root.
    pub fn parent(&self) -> Option<Self> {
        if self.0.is_empty() {
            return None;
        }
        match self.0.rsplit_once('/') {
            Some((parent, _)) => Some(Self(parent.to_string())),
            None => Some(Self::root()),
        }
    }

    /// Final file/directory name component.
    pub fn file_name(&self) -> Option<&str> {
        if self.0.is_empty() {
            None
        } else {
            self.0.rsplit('/').next()
        }
    }

    /// True if the path ends with `.md` or `.markdown` (case-insensitive).
    pub fn is_markdown(&self) -> bool {
        let lower = self.0.to_ascii_lowercase();
        lower.ends_with(".md") || lower.ends_with(".markdown")
    }
}

impl std::fmt::Display for RelPath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Whether a document lives inside the active workspace or outside on the filesystem.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "origin", content = "path", rename_all = "lowercase")]
pub enum DocumentOrigin {
    /// Inside the workspace, identified by its workspace-relative POSIX path.
    Internal(RelPath),
    /// Outside the workspace, identified by its absolute filesystem path.
    External(PathBuf),
}

impl DocumentOrigin {
    /// Resolve to an absolute filesystem path.
    pub fn to_abs(&self, workspace_root: &Path) -> PathBuf {
        match self {
            Self::Internal(rel) => rel.to_abs(workspace_root),
            Self::External(abs) => abs.clone(),
        }
    }

    /// Stable hash key used for recovery journals and per-document cache/assets.
    pub fn doc_key(&self) -> String {
        match self {
            Self::Internal(rel) => doc_key_internal(rel),
            Self::External(abs) => doc_key_external(abs),
        }
    }

    /// Display file name for UI tabs and titles.
    pub fn display_name(&self) -> String {
        match self {
            Self::Internal(rel) => rel.file_name().unwrap_or(rel.as_str()).to_string(),
            Self::External(abs) => abs
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| abs.to_string_lossy().into_owned()),
        }
    }

    /// Returns `true` if this is an external document.
    pub fn is_external(&self) -> bool {
        matches!(self, Self::External(_))
    }
}

/// Deterministic short SHA-256 key for an internal document.
pub fn doc_key_internal(rel: &RelPath) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"internal:");
    hasher.update(rel.as_str().as_bytes());
    hex_encode(&hasher.finalize()[..16])
}

/// Deterministic short SHA-256 key for an external document.
pub fn doc_key_external(abs: &Path) -> String {
    let norm = canonical_or_clean(abs);
    let mut hasher = Sha256::new();
    hasher.update(b"external:");
    hasher.update(norm.to_string_lossy().as_bytes());
    hex_encode(&hasher.finalize()[..16])
}

/// Compute full SHA-256 hex digest of arbitrary bytes.
pub fn content_hash(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex_encode(&hasher.finalize())
}

/// Lowercase hex encoding helper.
pub fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// Canonicalize a path if it exists on disk, otherwise lexically normalize it.
pub fn canonical_or_clean(path: &Path) -> PathBuf {
    if let Ok(canon) = fs::canonicalize(path) {
        return canon;
    }
    // Try canonicalizing the longest existing ancestor and re-appending the rest.
    let mut tail = Vec::new();
    let mut cur = path;
    while !cur.exists() {
        if let Some(name) = cur.file_name() {
            tail.push(name.to_os_string());
        } else {
            break;
        }
        match cur.parent() {
            Some(p) if !p.as_os_str().is_empty() => cur = p,
            _ => break,
        }
    }
    let mut base = fs::canonicalize(cur).unwrap_or_else(|_| clean_lexical(cur));
    for seg in tail.into_iter().rev() {
        base.push(seg);
    }
    clean_lexical(&base)
}

fn clean_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Check if `path` resides inside `workspace_root`; if so, return its normalized `RelPath`.
pub fn rel_within_workspace(workspace_root: &Path, path: &Path) -> Option<RelPath> {
    let root = canonical_or_clean(workspace_root);
    let target = canonical_or_clean(path);
    let stripped = target.strip_prefix(&root).ok()?;
    let posix = stripped
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/");
    RelPath::new(posix).ok()
}

/// Atomically write `content` to `target` using temp file + fsync + rename, preserving permissions.
pub fn atomic_write(target: &Path, content: &[u8]) -> Result<()> {
    let parent = target
        .parent()
        .ok_or_else(|| CoreError::InvalidPath(format!("no parent dir for {}", target.display())))?;
    fs::create_dir_all(parent)?;

    let existing_perms = fs::metadata(target).ok().map(|m| m.permissions());

    let file_name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    let nonce = ulid::Ulid::new();
    let tmp_path = parent.join(format!(".{file_name}.{nonce}.tmp"));

    let write_res = (|| -> Result<()> {
        let mut tmp = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)?;
        tmp.write_all(content)?;
        tmp.sync_all()?;
        if let Some(perms) = existing_perms {
            let _ = fs::set_permissions(&tmp_path, perms);
        }
        fs::rename(&tmp_path, target)?;
        if let Ok(dir) = File::open(parent) {
            let _ = dir.sync_all();
        }
        Ok(())
    })();

    if write_res.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    write_res
}

/// Standard platform application directories (`config`, `state/logs`, `cache`).
#[derive(Debug, Clone)]
pub struct AppDirs {
    /// Global config file directory (e.g. `~/.config/hatsune`).
    pub config_dir: PathBuf,
    /// Log directory (e.g. `~/.local/state/hatsune/logs`).
    pub log_dir: PathBuf,
    /// Global cache directory (e.g. `~/.cache/hatsune`).
    pub cache_dir: PathBuf,
}

impl AppDirs {
    /// Resolve platform-standard directories for Hatsune.
    pub fn resolve() -> Self {
        if let Some(proj) = ProjectDirs::from("io", "hatsune", "hatsune") {
            let config_dir = proj.config_dir().to_path_buf();
            let cache_dir = proj.cache_dir().to_path_buf();
            let log_dir = proj
                .state_dir()
                .unwrap_or_else(|| proj.data_local_dir())
                .join("logs");
            Self {
                config_dir,
                log_dir,
                cache_dir,
            }
        } else {
            let home = std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."));
            Self {
                config_dir: home.join(".config/hatsune"),
                log_dir: home.join(".local/state/hatsune/logs"),
                cache_dir: home.join(".cache/hatsune"),
            }
        }
    }

    /// Path to `config.toml`.
    pub fn config_file(&self) -> PathBuf {
        self.config_dir.join("config.toml")
    }
}
