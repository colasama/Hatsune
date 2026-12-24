//! Workspace directory tree scanning, natural sorting, and ignore rules.

use crate::error::Result;
use crate::meta::WorkspaceMeta;
use crate::paths::RelPath;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// Kind of node in the workspace file tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TreeNodeKind {
    /// Directory node.
    Dir,
    /// File node.
    File,
}

/// Sort order for sidebar file tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TreeSortOrder {
    /// Directories first, natural name order (default; respects `meta.order` when present).
    #[default]
    Name,
    /// Recently modified first.
    Updated,
}

/// A node in the workspace file tree (contains only workspace-internal entries).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeNode {
    /// File or directory name.
    pub name: String,
    /// Workspace-relative POSIX path (`""` for root).
    pub rel_path: RelPath,
    /// Directory or file.
    pub kind: TreeNodeKind,
    /// True if this is a `.md` / `.markdown` file.
    pub is_markdown: bool,
    /// True if pinned in `workspace.json`.
    pub pinned: bool,
    /// Child entries (non-empty only for directories).
    pub children: Vec<TreeNode>,
}

impl TreeNode {
    /// Collect all file relative paths in depth-first order.
    pub fn collect_files(&self) -> Vec<RelPath> {
        let mut out = Vec::new();
        self.collect_files_into(&mut out);
        out
    }

    fn collect_files_into(&self, out: &mut Vec<RelPath>) {
        match self.kind {
            TreeNodeKind::File => out.push(self.rel_path.clone()),
            TreeNodeKind::Dir => {
                for child in &self.children {
                    child.collect_files_into(out);
                }
            }
        }
    }

    /// Count total file nodes under this subtree.
    pub fn file_count(&self) -> usize {
        match self.kind {
            TreeNodeKind::File => 1,
            TreeNodeKind::Dir => self.children.iter().map(Self::file_count).sum(),
        }
    }
}

/// Scan `workspace_root` into a `TreeNode`, ignoring `.hatsune`, dotfiles, and symlinks.
pub fn scan_workspace(workspace_root: &Path, meta: &WorkspaceMeta) -> Result<TreeNode> {
    let root_name = workspace_root
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "workspace".to_string());
    let children = scan_dir(workspace_root, &RelPath::root(), meta)?;
    Ok(TreeNode {
        name: root_name,
        rel_path: RelPath::root(),
        kind: TreeNodeKind::Dir,
        is_markdown: false,
        pinned: false,
        children,
    })
}

fn scan_dir(abs_dir: &Path, rel_dir: &RelPath, meta: &WorkspaceMeta) -> Result<Vec<TreeNode>> {
    let mut nodes = Vec::new();
    let entries = fs::read_dir(abs_dir)?;

    for entry in entries {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        if should_ignore_name(&name) {
            continue;
        }
        // Use symlink_metadata so we never follow symlinks (prevents cycles).
        let file_type = match entry.file_type() {
            Ok(ft) => ft,
            Err(_) => continue,
        };
        if file_type.is_symlink() {
            continue;
        }
        let child_rel = match rel_dir.join(&name) {
            Ok(r) => r,
            Err(_) => continue,
        };
        if file_type.is_dir() {
            let children = scan_dir(&entry.path(), &child_rel, meta)?;
            nodes.push(TreeNode {
                name,
                rel_path: child_rel,
                kind: TreeNodeKind::Dir,
                is_markdown: false,
                pinned: false,
                children,
            });
        } else if file_type.is_file() {
            let is_md = child_rel.is_markdown();
            let pinned = meta
                .files
                .get(child_rel.as_str())
                .map(|f| f.pinned)
                .unwrap_or(false);
            nodes.push(TreeNode {
                name,
                rel_path: child_rel,
                kind: TreeNodeKind::File,
                is_markdown: is_md,
                pinned,
                children: Vec::new(),
            });
        }
    }

    sort_nodes(&mut nodes, meta.order.get(rel_dir.as_str()));
    Ok(nodes)
}

/// Returns `true` if a file/directory name should be hidden from the workspace tree.
pub fn should_ignore_name(name: &str) -> bool {
    name == ".hatsune" || name.starts_with('.')
}

/// Sort sibling nodes: manual order (if configured) -> pinned files -> directories first -> natural sort.
pub fn sort_nodes(nodes: &mut [TreeNode], manual_order: Option<&Vec<String>>) {
    let order_index: HashMap<&str, usize> = manual_order
        .map(|list| {
            list.iter()
                .enumerate()
                .map(|(i, name)| (name.as_str(), i))
                .collect()
        })
        .unwrap_or_default();

    nodes.sort_by(|a, b| {
        if !order_index.is_empty() {
            match (
                order_index.get(a.name.as_str()),
                order_index.get(b.name.as_str()),
            ) {
                (Some(ia), Some(ib)) => return ia.cmp(ib),
                (Some(_), None) => return Ordering::Less,
                (None, Some(_)) => return Ordering::Greater,
                (None, None) => {}
            }
        }
        // Pinned files float above unpinned siblings of the same kind,
        // while directories stay before files by default.
        match (a.kind, b.kind) {
            (TreeNodeKind::Dir, TreeNodeKind::File) => Ordering::Less,
            (TreeNodeKind::File, TreeNodeKind::Dir) => Ordering::Greater,
            (TreeNodeKind::File, TreeNodeKind::File) if a.pinned != b.pinned => {
                b.pinned.cmp(&a.pinned)
            }
            _ => natural_cmp(&a.name, &b.name),
        }
    });
}

/// Natural (alphanumeric) case-insensitive comparison where numeric runs compare numerically.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut ia = a.chars().peekable();
    let mut ib = b.chars().peekable();

    loop {
        match (ia.peek(), ib.peek()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(&ca), Some(&cb)) if ca.is_ascii_digit() && cb.is_ascii_digit() => {
                let mut na = String::new();
                while let Some(&c) = ia.peek() {
                    if c.is_ascii_digit() {
                        na.push(c);
                        ia.next();
                    } else {
                        break;
                    }
                }
                let mut nb = String::new();
                while let Some(&c) = ib.peek() {
                    if c.is_ascii_digit() {
                        nb.push(c);
                        ib.next();
                    } else {
                        break;
                    }
                }
                let va = na.trim_start_matches('0');
                let vb = nb.trim_start_matches('0');
                let ord = va
                    .len()
                    .cmp(&vb.len())
                    .then_with(|| va.cmp(vb))
                    .then_with(|| na.len().cmp(&nb.len()));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(&ca), Some(&cb)) => {
                let la = ca.to_lowercase().to_string();
                let lb = cb.to_lowercase().to_string();
                let ord = la.cmp(&lb);
                if ord != Ordering::Equal {
                    return ord;
                }
                ia.next();
                ib.next();
            }
        }
    }
}
