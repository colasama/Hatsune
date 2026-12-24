//! Real-time autosave coordinator, atomic write, conflict detection, and crash-recovery journal.

use crate::error::{CoreError, Result};
use crate::paths::{DocumentOrigin, atomic_write, content_hash};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

/// Default autosave debounce interval (250 ms).
pub const DEFAULT_AUTOSAVE_DEBOUNCE_MS: u64 = 250;
/// Default crash-recovery journal threshold (500 ms).
pub const DEFAULT_RECOVERY_THRESHOLD_MS: u64 = 500;

/// Result of attempting to save a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveOutcome {
    /// Content was written atomically to disk.
    Saved,
    /// Document had no unsaved changes.
    Unchanged,
    /// Disk file was modified concurrently since last load/save.
    Conflict {
        /// Hash of the current file on disk.
        disk_hash: String,
        /// Hash we last loaded or saved.
        base_hash: String,
    },
    /// Target file is read-only.
    ReadOnly,
}

/// Metadata stored alongside `.hatsune/recovery/<doc-key>.md`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoveryMeta {
    /// Original document origin.
    pub origin: DocumentOrigin,
    /// Absolute path of the document at the time of journaling.
    pub original_path: PathBuf,
    /// Baseline mtime in milliseconds since UNIX_EPOCH.
    pub base_mtime_ms: u128,
    /// Baseline file size in bytes.
    pub base_size: u64,
    /// Baseline SHA-256 content hash.
    pub base_hash: String,
    /// Timestamp when journal was written (RFC 3339 UTC).
    pub saved_at: String,
}

/// Recovered content loaded from `.hatsune/recovery/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryEntry {
    /// Journal metadata.
    pub meta: RecoveryMeta,
    /// Recovered document bytes.
    pub content: Vec<u8>,
}

/// Tracks dirty revisions, disk baseline, debounce timing, and recovery journals for one document.
#[derive(Debug, Clone)]
pub struct SaveCoordinator {
    /// Document origin.
    pub origin: DocumentOrigin,
    /// Absolute path on disk.
    pub path: PathBuf,
    /// Recovery directory (`.hatsune/recovery`).
    pub recovery_dir: PathBuf,
    /// Baseline content hash from last load or save.
    pub base_hash: String,
    /// Baseline mtime (ms since epoch).
    pub base_mtime_ms: u128,
    /// Baseline file size.
    pub base_size: u64,
    /// Monotonically increasing revision on each edit.
    pub dirty_revision: u64,
    /// Revision last persisted to disk.
    pub saved_revision: u64,
    /// Debounce duration before autosaving.
    pub debounce: Duration,
    /// Threshold before writing a recovery journal while dirty.
    pub recovery_threshold: Duration,
    /// Last edit instant.
    pub last_edit_at: Option<Instant>,
    /// Last formal save instant.
    pub last_save_at: Instant,
    /// Whether the target is known read-only.
    pub read_only: bool,
}

impl SaveCoordinator {
    /// Create a coordinator initialized from the current on-disk state of `path`.
    pub fn from_disk(
        origin: DocumentOrigin,
        path: PathBuf,
        recovery_dir: PathBuf,
        debounce_ms: u64,
    ) -> Result<(Self, Vec<u8>)> {
        let content = fs::read(&path)?;
        let (mtime_ms, size, read_only) = file_stat(&path)?;
        let hash = content_hash(&content);
        let coord = Self {
            origin,
            path,
            recovery_dir,
            base_hash: hash,
            base_mtime_ms: mtime_ms,
            base_size: size,
            dirty_revision: 0,
            saved_revision: 0,
            debounce: Duration::from_millis(debounce_ms),
            recovery_threshold: Duration::from_millis(DEFAULT_RECOVERY_THRESHOLD_MS),
            last_edit_at: None,
            last_save_at: Instant::now(),
            read_only,
        };
        Ok((coord, content))
    }

    /// Record an edit at `now`, bumping `dirty_revision`.
    pub fn mark_dirty(&mut self, now: Instant) -> u64 {
        self.dirty_revision += 1;
        self.last_edit_at = Some(now);
        self.dirty_revision
    }

    /// True if there are unsaved changes.
    pub fn is_dirty(&self) -> bool {
        self.dirty_revision != self.saved_revision
    }

    /// True if dirty and the debounce window has elapsed since the last edit.
    pub fn should_autosave(&self, now: Instant) -> bool {
        if !self.is_dirty() {
            return false;
        }
        match self.last_edit_at {
            Some(last) => now.saturating_duration_since(last) >= self.debounce,
            None => false,
        }
    }

    /// True if dirty and enough time has passed since the last formal save to journal recovery.
    pub fn should_write_recovery(&self, now: Instant) -> bool {
        self.is_dirty()
            && now.saturating_duration_since(self.last_save_at) >= self.recovery_threshold
    }

    /// Attempt to save `content` atomically. Detects external modifications before overwriting.
    pub fn save(&mut self, content: &[u8]) -> Result<SaveOutcome> {
        if !self.is_dirty() {
            return Ok(SaveOutcome::Unchanged);
        }
        if self.read_only {
            return Ok(SaveOutcome::ReadOnly);
        }

        // Pre-write conflict detection: compare disk mtime/size, then verify with content hash.
        if self.path.exists() {
            let (disk_mtime, disk_size, disk_ro) = file_stat(&self.path)?;
            if disk_ro {
                self.read_only = true;
                return Ok(SaveOutcome::ReadOnly);
            }
            if disk_mtime != self.base_mtime_ms || disk_size != self.base_size {
                let disk_bytes = fs::read(&self.path)?;
                let disk_hash = content_hash(&disk_bytes);
                if disk_hash != self.base_hash {
                    return Ok(SaveOutcome::Conflict {
                        disk_hash,
                        base_hash: self.base_hash.clone(),
                    });
                }
            }
        }

        self.write_and_update_baseline(content)?;
        Ok(SaveOutcome::Saved)
    }

    /// Force-overwrite disk file (used when user chooses "Keep Mine" on a conflict).
    pub fn force_save(&mut self, content: &[u8]) -> Result<SaveOutcome> {
        if self.read_only {
            return Ok(SaveOutcome::ReadOnly);
        }
        self.write_and_update_baseline(content)?;
        Ok(SaveOutcome::Saved)
    }

    /// Reload baseline from disk (used when disk file changed while clean or user chooses "Load Disk").
    pub fn reload_from_disk(&mut self) -> Result<Vec<u8>> {
        let bytes = fs::read(&self.path)?;
        let (mtime_ms, size, read_only) = file_stat(&self.path)?;
        self.base_hash = content_hash(&bytes);
        self.base_mtime_ms = mtime_ms;
        self.base_size = size;
        self.read_only = read_only;
        self.saved_revision = self.dirty_revision;
        self.last_save_at = Instant::now();
        self.clear_recovery();
        Ok(bytes)
    }

    /// Write crash-recovery journal under `.hatsune/recovery/<doc-key>.{md,json}`.
    pub fn write_recovery(&self, content: &[u8]) -> Result<PathBuf> {
        fs::create_dir_all(&self.recovery_dir)?;
        let key = self.origin.doc_key();
        let md_path = self.recovery_dir.join(format!("{key}.md"));
        let meta_path = self.recovery_dir.join(format!("{key}.json"));
        let meta = RecoveryMeta {
            origin: self.origin.clone(),
            original_path: self.path.clone(),
            base_mtime_ms: self.base_mtime_ms,
            base_size: self.base_size,
            base_hash: self.base_hash.clone(),
            saved_at: Utc::now().to_rfc3339(),
        };
        atomic_write(&md_path, content)?;
        atomic_write(&meta_path, &serde_json::to_vec_pretty(&meta)?)?;
        Ok(md_path)
    }

    /// Remove any recovery journal for this document.
    pub fn clear_recovery(&self) {
        let key = self.origin.doc_key();
        let _ = fs::remove_file(self.recovery_dir.join(format!("{key}.md")));
        let _ = fs::remove_file(self.recovery_dir.join(format!("{key}.json")));
    }

    fn write_and_update_baseline(&mut self, content: &[u8]) -> Result<()> {
        atomic_write(&self.path, content).map_err(|e| {
            if let CoreError::Io(ref io_err) = e
                && io_err.kind() == std::io::ErrorKind::PermissionDenied
            {
                return CoreError::ReadOnly(self.path.display().to_string());
            }
            e
        })?;
        let (mtime_ms, size, read_only) = file_stat(&self.path)?;
        self.base_hash = content_hash(content);
        self.base_mtime_ms = mtime_ms;
        self.base_size = size;
        self.read_only = read_only;
        self.saved_revision = self.dirty_revision;
        self.last_save_at = Instant::now();
        self.clear_recovery();
        Ok(())
    }
}

/// Check if a valid crash-recovery journal exists for `origin` whose content differs from disk.
pub fn check_recovery(
    recovery_dir: &Path,
    origin: &DocumentOrigin,
    disk_path: &Path,
) -> Option<RecoveryEntry> {
    let key = origin.doc_key();
    let md_path = recovery_dir.join(format!("{key}.md"));
    let meta_path = recovery_dir.join(format!("{key}.json"));
    let content = fs::read(&md_path).ok()?;
    let meta: RecoveryMeta = serde_json::from_str(&fs::read_to_string(&meta_path).ok()?).ok()?;
    let rec_hash = content_hash(&content);
    if let Ok(disk_bytes) = fs::read(disk_path)
        && content_hash(&disk_bytes) == rec_hash
    {
        // Journal matches disk — clean it up and report nothing to recover.
        let _ = fs::remove_file(&md_path);
        let _ = fs::remove_file(&meta_path);
        return None;
    }
    Some(RecoveryEntry { meta, content })
}

/// Discard a recovery journal on disk without restoring it.
pub fn discard_recovery(recovery_dir: &Path, origin: &DocumentOrigin) {
    let key = origin.doc_key();
    let _ = fs::remove_file(recovery_dir.join(format!("{key}.md")));
    let _ = fs::remove_file(recovery_dir.join(format!("{key}.json")));
}

fn file_stat(path: &Path) -> Result<(u128, u64, bool)> {
    let meta = fs::metadata(path)?;
    let mtime_ms = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let size = meta.len();
    let read_only = meta.permissions().readonly();
    Ok((mtime_ms, size, read_only))
}
