//! Core error types for `hatsune-core`.

use std::path::PathBuf;
use thiserror::Error;

/// Domain errors returned by `hatsune-core`.
#[derive(Debug, Error)]
pub enum CoreError {
    /// Underlying filesystem I/O error.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// JSON serialization or deserialization error.
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    /// TOML deserialization error.
    #[error("TOML parse error: {0}")]
    TomlDe(#[from] toml::de::Error),

    /// TOML serialization error.
    #[error("TOML serialize error: {0}")]
    TomlSer(#[from] toml::ser::Error),

    /// Another live instance holds the workspace lock.
    #[error("workspace is locked by PID {pid} (started at {started_at})")]
    LockHeld {
        /// PID of the process holding the lock.
        pid: u32,
        /// Start timestamp recorded in the lock file.
        started_at: String,
    },

    /// Metadata schema version is newer than this binary supports.
    #[error("unsupported schema version {found} (max supported: {max_supported})")]
    UnsupportedVersion {
        /// Version found on disk.
        found: u32,
        /// Highest version understood by this build.
        max_supported: u32,
    },

    /// Path resolves outside the workspace root.
    #[error("path is outside workspace: {0}")]
    OutsideWorkspace(PathBuf),

    /// Invalid or unsafe relative path.
    #[error("invalid path: {0}")]
    InvalidPath(String),

    /// Target file or directory does not exist.
    #[error("path not found: {0}")]
    NotFound(PathBuf),

    /// Target already exists.
    #[error("path already exists: {0}")]
    AlreadyExists(PathBuf),

    /// Disk file changed concurrently while buffer was dirty.
    #[error("save conflict on {path}")]
    Conflict {
        /// Path that conflicted.
        path: PathBuf,
    },

    /// Workspace or file is read-only.
    #[error("read-only target: {0}")]
    ReadOnly(String),

    /// File watcher error.
    #[error("watcher error: {0}")]
    Watcher(String),
}

/// Convenience result alias for `hatsune-core`.
pub type Result<T> = std::result::Result<T, CoreError>;
