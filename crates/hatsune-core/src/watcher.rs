//! Filesystem watcher wrapping `notify` with 150 ms debouncing and event normalization.

use crate::error::{CoreError, Result};
use crate::fs_tree::should_ignore_name;
use async_channel::{Receiver, Sender};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

/// Normalized filesystem change event delivered to the UI/application layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WatchEvent {
    /// A file's contents were modified.
    FileModified(PathBuf),
    /// A new file or directory was created.
    Created(PathBuf),
    /// A file or directory was removed.
    Removed(PathBuf),
    /// A directory structure changed (e.g., rename or metadata).
    DirChanged(PathBuf),
}

/// Background filesystem watcher with event debouncing.
pub struct WorkspaceWatcher {
    _watcher: RecommendedWatcher,
    rx: Receiver<Vec<WatchEvent>>,
}

impl WorkspaceWatcher {
    /// Start watching `root` recursively with a 150 ms debounce window.
    pub fn new(root: &Path) -> Result<Self> {
        Self::with_debounce(root, Duration::from_millis(150))
    }

    /// Start watching `root` recursively with a custom debounce interval.
    pub fn with_debounce(root: &Path, debounce: Duration) -> Result<Self> {
        let (raw_tx, raw_rx) = mpsc::channel::<notify::Result<Event>>();
        let mut watcher = notify::recommended_watcher(move |res| {
            let _ = raw_tx.send(res);
        })
        .map_err(|e| CoreError::Watcher(e.to_string()))?;

        watcher
            .watch(root, RecursiveMode::Recursive)
            .map_err(|e| CoreError::Watcher(e.to_string()))?;

        let (out_tx, out_rx) = async_channel::unbounded();
        let root_owned = root.to_path_buf();

        thread::Builder::new()
            .name("hatsune-watcher".to_string())
            .spawn(move || debounce_loop(raw_rx, out_tx, &root_owned, debounce))
            .map_err(CoreError::Io)?;

        Ok(Self {
            _watcher: watcher,
            rx: out_rx,
        })
    }

    /// Borrow the async receiver for debounced event batches.
    pub fn receiver(&self) -> &Receiver<Vec<WatchEvent>> {
        &self.rx
    }

    /// Non-blocking poll for the next debounced event batch.
    pub fn try_recv(&self) -> Option<Vec<WatchEvent>> {
        self.rx.try_recv().ok()
    }
}

fn debounce_loop(
    raw_rx: mpsc::Receiver<notify::Result<Event>>,
    out_tx: Sender<Vec<WatchEvent>>,
    root: &Path,
    debounce: Duration,
) {
    let mut pending: BTreeMap<PathBuf, WatchEvent> = BTreeMap::new();
    let mut deadline: Option<Instant> = None;

    loop {
        let wait = match deadline {
            Some(dl) => dl.saturating_duration_since(Instant::now()),
            None => Duration::from_secs(60),
        };

        match raw_rx.recv_timeout(wait) {
            Ok(Ok(event)) => {
                for path in event.paths {
                    if is_ignored_path(&path, root) {
                        continue;
                    }
                    if let Some(we) = classify_event(&event.kind, path.clone()) {
                        pending.insert(path, we);
                        deadline = Some(Instant::now() + debounce);
                    }
                }
            }
            Ok(Err(_)) => {}
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if !pending.is_empty() {
                    let batch: Vec<WatchEvent> = pending.values().cloned().collect();
                    pending.clear();
                    deadline = None;
                    if out_tx.send_blocking(batch).is_err() {
                        break;
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                if !pending.is_empty() {
                    let batch: Vec<WatchEvent> = pending.values().cloned().collect();
                    let _ = out_tx.send_blocking(batch);
                }
                break;
            }
        }
    }
}

fn is_ignored_path(path: &Path, root: &Path) -> bool {
    let rel = path.strip_prefix(root).unwrap_or(path);
    for comp in rel.components() {
        let name = comp.as_os_str().to_string_lossy();
        if should_ignore_name(&name) || name.ends_with(".tmp") {
            return true;
        }
    }
    false
}

fn classify_event(kind: &EventKind, path: PathBuf) -> Option<WatchEvent> {
    match kind {
        EventKind::Create(_) => Some(WatchEvent::Created(path)),
        EventKind::Remove(_) => Some(WatchEvent::Removed(path)),
        EventKind::Modify(notify::event::ModifyKind::Name(_)) => Some(WatchEvent::DirChanged(path)),
        EventKind::Modify(_) => Some(WatchEvent::FileModified(path)),
        _ => None,
    }
}
