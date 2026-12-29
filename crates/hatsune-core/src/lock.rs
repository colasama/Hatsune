//! Single-instance workspace lock (`.hatsune/lock`).

use crate::error::{CoreError, Result};
use crate::paths::atomic_write;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Payload written to `.hatsune/lock`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LockInfo {
    /// Process ID holding the lock.
    pub pid: u32,
    /// RFC 3339 UTC timestamp when the lock was acquired.
    pub started_at: String,
}

/// RAII guard for a workspace single-instance lock.
#[derive(Debug)]
pub struct WorkspaceLock {
    path: PathBuf,
    pid: u32,
}

impl WorkspaceLock {
    /// Acquire `.hatsune/lock`. Fails with `CoreError::LockHeld` if another live process holds it;
    /// automatically takes over stale locks whose PID is no longer alive.
    pub fn acquire(hatsune_dir: &Path) -> Result<Self> {
        fs::create_dir_all(hatsune_dir)?;
        let lock_path = hatsune_dir.join("lock");
        let my_pid = std::process::id();

        if lock_path.exists()
            && let Ok(raw) = fs::read_to_string(&lock_path)
            && let Ok(info) = serde_json::from_str::<LockInfo>(&raw)
            && info.pid != my_pid
            && is_process_alive(info.pid)
        {
            return Err(CoreError::LockHeld {
                pid: info.pid,
                started_at: info.started_at,
            });
        }

        let info = LockInfo {
            pid: my_pid,
            started_at: Utc::now().to_rfc3339(),
        };
        let bytes = serde_json::to_vec_pretty(&info)?;
        atomic_write(&lock_path, &bytes)?;

        Ok(Self {
            path: lock_path,
            pid: my_pid,
        })
    }

    /// Read current lock info if a lock file exists.
    pub fn inspect(hatsune_dir: &Path) -> Option<LockInfo> {
        let raw = fs::read_to_string(hatsune_dir.join("lock")).ok()?;
        serde_json::from_str(&raw).ok()
    }

    /// Explicitly release the lock file.
    pub fn release(self) {
        drop(self);
    }
}

impl Drop for WorkspaceLock {
    fn drop(&mut self) {
        if let Ok(raw) = fs::read_to_string(&self.path)
            && let Ok(info) = serde_json::from_str::<LockInfo>(&raw)
            && info.pid == self.pid
        {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Safe, `unsafe`-free check for whether a PID is alive.
pub fn is_process_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    if pid == std::process::id() {
        return true;
    }
    #[cfg(target_os = "linux")]
    {
        Path::new(&format!("/proc/{pid}")).exists()
    }
    #[cfg(all(unix, not(target_os = "linux")))]
    {
        std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
    #[cfg(windows)]
    {
        std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).contains(&pid.to_string()))
            .unwrap_or(false)
    }
}
