//! Multi-tab management for internal and external open documents.

use crate::state::editor_state::EditorState;
use hatsune_core::{DocumentOrigin, TabSession};

/// A single open tab binding a document origin to its live [`EditorState`].
pub struct OpenTab {
    /// Internal or external origin.
    pub origin: DocumentOrigin,
    /// Live editor buffer and view state.
    pub editor: EditorState,
}

impl OpenTab {
    /// Serialize tab state into a [`TabSession`] for `.hatsune/session.json`.
    pub fn to_session(&self) -> TabSession {
        TabSession {
            origin: self.origin.clone(),
            mode: self.editor.mode,
            cursor: self.editor.cursor,
            scroll: self.editor.scroll,
            preview_open: self.editor.preview_open,
        }
    }
}

/// Manages the ordered list of open tabs and active tab selection.
#[derive(Default)]
pub struct TabManager {
    /// Open tabs in bar order.
    pub tabs: Vec<OpenTab>,
    /// Index of the active tab.
    pub active: usize,
}

impl TabManager {
    /// Find an already-open tab by origin.
    pub fn find(&self, origin: &DocumentOrigin) -> Option<usize> {
        self.tabs.iter().position(|t| &t.origin == origin)
    }

    /// Borrow the active tab.
    pub fn active_tab(&self) -> Option<&OpenTab> {
        self.tabs.get(self.active)
    }

    /// Mutably borrow the active tab.
    pub fn active_tab_mut(&mut self) -> Option<&mut OpenTab> {
        self.tabs.get_mut(self.active)
    }

    /// Open a tab (or focus it if already open) and return its index.
    pub fn insert_or_focus(&mut self, tab: OpenTab) -> usize {
        if let Some(idx) = self.find(&tab.origin) {
            self.active = idx;
            idx
        } else {
            self.tabs.push(tab);
            self.active = self.tabs.len() - 1;
            self.active
        }
    }

    /// Close tab at `index`, flushing it first.
    pub fn close(&mut self, index: usize) -> Option<OpenTab> {
        if index >= self.tabs.len() {
            return None;
        }
        let mut removed = self.tabs.remove(index);
        let _ = removed.editor.flush_save();
        if self.tabs.is_empty() {
            self.active = 0;
        } else if self.active >= self.tabs.len() {
            self.active = self.tabs.len() - 1;
        }
        Some(removed)
    }

    /// Flush all open tabs to disk (used on app exit or window blur).
    pub fn flush_all(&mut self) {
        for tab in &mut self.tabs {
            let _ = tab.editor.flush_save();
        }
    }

    /// Snapshot all tabs for `session.json`.
    pub fn to_sessions(&self) -> Vec<TabSession> {
        self.tabs.iter().map(OpenTab::to_session).collect()
    }
}
