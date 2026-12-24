//! Tag definitions, file-tag associations, and virtual tree filtering (AND/OR/untagged).

use crate::fs_tree::{TreeNode, TreeNodeKind};
use crate::meta::{Tag, WorkspaceMeta};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// How multiple selected tags combine during filtering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TagFilterMode {
    /// File must have ALL selected tags (AND).
    #[default]
    All,
    /// File must have ANY of the selected tags (OR).
    Any,
}

/// Active sidebar tag filter state.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagFilter {
    /// Selected tag IDs.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Combination mode (`all` / `any`).
    #[serde(default)]
    pub mode: TagFilterMode,
    /// When true, untagged files are also included (or shown exclusively when `tags` is empty).
    #[serde(default)]
    pub include_untagged: bool,
}

impl TagFilter {
    /// Returns `true` when no filtering is active.
    pub fn is_empty(&self) -> bool {
        self.tags.is_empty() && !self.include_untagged
    }

    /// Evaluate whether a file with `file_tags` matches this filter.
    pub fn matches(&self, file_tags: &[String]) -> bool {
        if self.is_empty() {
            return true;
        }
        if file_tags.is_empty() {
            return self.include_untagged;
        }
        if self.tags.is_empty() {
            // Only `include_untagged` is checked -> exclude tagged files.
            return false;
        }
        match self.mode {
            TagFilterMode::All => self.tags.iter().all(|t| file_tags.contains(t)),
            TagFilterMode::Any => self.tags.iter().any(|t| file_tags.contains(t)),
        }
    }
}

/// Tag management operations mutating `WorkspaceMeta` (never touching `.md` files).
pub struct TagManager;

impl TagManager {
    /// Create a new tag with a stable unique ID (`t_<ulid_prefix>`).
    /// If a tag with the same name already exists, returns its existing ID.
    pub fn create_tag(meta: &mut WorkspaceMeta, name: &str, color: Option<String>) -> Tag {
        let trimmed = name.trim();
        if let Some(existing) = meta.tags.iter().find(|t| t.name == trimmed) {
            return existing.clone();
        }
        let id = format!("t_{}", ulid::Ulid::new().to_string().to_ascii_lowercase());
        let tag = Tag {
            id,
            name: trimmed.to_string(),
            color,
            extra: BTreeMap::new(),
        };
        meta.tags.push(tag.clone());
        tag
    }

    /// Rename an existing tag by ID without changing file associations.
    pub fn rename_tag(meta: &mut WorkspaceMeta, tag_id: &str, new_name: &str) -> bool {
        if let Some(tag) = meta.tags.iter_mut().find(|t| t.id == tag_id) {
            tag.name = new_name.trim().to_string();
            true
        } else {
            false
        }
    }

    /// Set or clear a tag's custom color.
    pub fn set_tag_color(meta: &mut WorkspaceMeta, tag_id: &str, color: Option<String>) -> bool {
        if let Some(tag) = meta.tags.iter_mut().find(|t| t.id == tag_id) {
            tag.color = color;
            true
        } else {
            false
        }
    }

    /// Delete a tag definition and remove it from all files' tag lists.
    pub fn delete_tag(meta: &mut WorkspaceMeta, tag_id: &str) -> bool {
        let before = meta.tags.len();
        meta.tags.retain(|t| t.id != tag_id);
        for file_meta in meta.files.values_mut() {
            file_meta.tags.retain(|t| t != tag_id);
        }
        meta.tags.len() != before
    }

    /// Attach `tag_id` to `rel_path` (deduplicated, order-preserving).
    pub fn add_tag_to_file(meta: &mut WorkspaceMeta, rel_path: &str, tag_id: &str) -> bool {
        if !meta.tags.iter().any(|t| t.id == tag_id) {
            return false;
        }
        let entry = meta.files.entry(rel_path.to_string()).or_default();
        if !entry.tags.iter().any(|t| t == tag_id) {
            entry.tags.push(tag_id.to_string());
        }
        true
    }

    /// Detach `tag_id` from `rel_path`.
    pub fn remove_tag_from_file(meta: &mut WorkspaceMeta, rel_path: &str, tag_id: &str) -> bool {
        if let Some(entry) = meta.files.get_mut(rel_path) {
            let before = entry.tags.len();
            entry.tags.retain(|t| t != tag_id);
            entry.tags.len() != before
        } else {
            false
        }
    }

    /// List tags attached to `rel_path`.
    pub fn file_tags<'a>(meta: &'a WorkspaceMeta, rel_path: &str) -> &'a [String] {
        meta.files
            .get(rel_path)
            .map(|f| f.tags.as_slice())
            .unwrap_or(&[])
    }

    /// Deterministic fallback palette color index for a tag name when `tag.color` is `None`.
    pub fn fallback_color_index(tag_name: &str, palette_len: usize) -> usize {
        if palette_len == 0 {
            return 0;
        }
        let hash = tag_name
            .bytes()
            .fold(0u64, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u64));
        (hash as usize) % palette_len
    }
}

/// Produce a read-only virtual view of `tree` containing only files matching `filter`,
/// preserving their parent directory hierarchy. Empty directories are pruned.
pub fn filter_tree(tree: &TreeNode, meta: &WorkspaceMeta, filter: &TagFilter) -> Option<TreeNode> {
    if filter.is_empty() {
        return Some(tree.clone());
    }
    match tree.kind {
        TreeNodeKind::File => {
            let tags = TagManager::file_tags(meta, tree.rel_path.as_str());
            if filter.matches(tags) {
                Some(tree.clone())
            } else {
                None
            }
        }
        TreeNodeKind::Dir => {
            let filtered_children: Vec<TreeNode> = tree
                .children
                .iter()
                .filter_map(|child| filter_tree(child, meta, filter))
                .collect();
            if filtered_children.is_empty() && !tree.rel_path.is_root() {
                None
            } else {
                let mut node = tree.clone();
                node.children = filtered_children;
                Some(node)
            }
        }
    }
}
