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
        let _ = self.tabs.get_mut(index)?.editor.flush_save();
        self.discard(index)
    }

    /// Remove tab at `index` without saving it.
    pub fn discard(&mut self, index: usize) -> Option<OpenTab> {
        if index >= self.tabs.len() {
            return None;
        }
        let removed = self.tabs.remove(index);
        if self.tabs.is_empty() {
            self.active = 0;
        } else if index < self.active || self.active >= self.tabs.len() {
            self.active -= 1;
        }
        Some(removed)
    }

    /// Move a tab to a new position, keeping the active tab active.
    pub fn reorder(&mut self, from: usize, to: usize) {
        if from >= self.tabs.len() || from == to {
            return;
        }
        let to = to.min(self.tabs.len() - 1);
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        self.active = match self.active {
            a if a == from => to,
            a if from < a && a <= to => a - 1,
            a if to <= a && a < from => a + 1,
            a => a,
        };
    }

    /// Activate the next or previous tab, wrapping around.
    pub fn cycle(&mut self, forward: bool) {
        let n = self.tabs.len();
        if n > 0 {
            self.active = (self.active + if forward { 1 } else { n - 1 }) % n;
        }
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
