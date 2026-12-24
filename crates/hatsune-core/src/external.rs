//! External file handling and conversion into workspace-internal documents.

use crate::error::{CoreError, Result};
use crate::paths::{DocumentOrigin, RelPath, atomic_write, canonical_or_clean};
use crate::session::Session;
use crate::workspace::Workspace;
use std::fs;
use std::path::{Path, PathBuf};

/// Whether converting an external file moves or copies it into the workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConvertMode {
    /// Move into workspace (rename or copy + remove source); default per spec.
    #[default]
    Move,
    /// Save as an internal copy, leaving the original external file untouched.
    Copy,
}

/// Options controlling external-to-internal conversion.
#[derive(Debug, Clone)]
pub struct ConvertOptions {
    /// Target directory inside the workspace (`RelPath::root()` for root).
    pub target_dir: RelPath,
    /// Move or copy semantics.
    pub mode: ConvertMode,
    /// Rewrite relative Markdown image/file links so they still resolve after moving.
    pub rewrite_relative_links: bool,
}

impl Default for ConvertOptions {
    fn default() -> Self {
        Self {
            target_dir: RelPath::root(),
            mode: ConvertMode::Move,
            rewrite_relative_links: true,
        }
    }
}

/// Outcome of converting an external file into an internal workspace file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConvertResult {
    /// Original external absolute path.
    pub old_path: PathBuf,
    /// New workspace-relative path.
    pub new_rel_path: RelPath,
    /// New absolute path inside the workspace.
    pub new_abs_path: PathBuf,
    /// Number of relative links rewritten inside the document.
    pub rewritten_links: usize,
}

/// Convert an external Markdown file into an internal workspace file.
pub fn convert_external_to_internal(
    workspace: &mut Workspace,
    external_path: &Path,
    options: &ConvertOptions,
    session: Option<&mut Session>,
) -> Result<ConvertResult> {
    if workspace.is_read_only() {
        return Err(CoreError::ReadOnly(
            "workspace metadata is read-only".to_string(),
        ));
    }
    let src_abs = canonical_or_clean(external_path);
    if !src_abs.is_file() {
        return Err(CoreError::NotFound(src_abs));
    }

    let file_name = src_abs
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .ok_or_else(|| CoreError::InvalidPath(src_abs.display().to_string()))?;

    let target_dir_abs = options.target_dir.to_abs(workspace.root());
    fs::create_dir_all(&target_dir_abs)?;

    let unique_name = deduplicate_name(&target_dir_abs, &file_name);
    let new_rel_path = options.target_dir.join(&unique_name)?;
    let new_abs_path = new_rel_path.to_abs(workspace.root());

    let mut content = fs::read_to_string(&src_abs)?;
    let mut rewritten_links = 0;

    if options.rewrite_relative_links
        && let Some(src_parent) = src_abs.parent()
    {
        let (rewritten, count) =
            rewrite_markdown_relative_links(&content, src_parent, &target_dir_abs);
        content = rewritten;
        rewritten_links = count;
    }

    match options.mode {
        ConvertMode::Move => {
            if rewritten_links == 0 {
                // Prefer atomic rename on same filesystem; fall back to copy + remove.
                if fs::rename(&src_abs, &new_abs_path).is_err() {
                    atomic_write(&new_abs_path, content.as_bytes())?;
                    fs::remove_file(&src_abs)?;
                }
            } else {
                atomic_write(&new_abs_path, content.as_bytes())?;
                fs::remove_file(&src_abs)?;
            }
        }
        ConvertMode::Copy => {
            atomic_write(&new_abs_path, content.as_bytes())?;
        }
    }

    workspace.meta_mut().touch_updated(new_rel_path.as_str());
    workspace.save_meta()?;

    if let Some(sess) = session {
        for tab in &mut sess.tabs {
            if let DocumentOrigin::External(ref p) = tab.origin
                && canonical_or_clean(p) == src_abs
            {
                tab.origin = DocumentOrigin::Internal(new_rel_path.clone());
            }
        }
        if options.mode == ConvertMode::Move {
            sess.recent_external
                .retain(|p| canonical_or_clean(p) != src_abs);
        }
    }

    Ok(ConvertResult {
        old_path: src_abs,
        new_rel_path,
        new_abs_path,
        rewritten_links,
    })
}

/// Deduplicate `name` inside `dir` by appending ` 1`, ` 2`, ... before the extension.
pub fn deduplicate_name(dir: &Path, name: &str) -> String {
    if !dir.join(name).exists() {
        return name.to_string();
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, Some(e)),
        _ => (name, None),
    };
    for idx in 1..10_000 {
        let candidate = match ext {
            Some(e) => format!("{stem} {idx}.{e}"),
            None => format!("{stem} {idx}"),
        };
        if !dir.join(&candidate).exists() {
            return candidate;
        }
    }
    format!("{stem} {}", ulid::Ulid::new())
}

/// Rewrite relative `](target)` links in Markdown from `old_dir` to `new_dir`.
pub fn rewrite_markdown_relative_links(
    content: &str,
    old_dir: &Path,
    new_dir: &Path,
) -> (String, usize) {
    let mut out = String::with_capacity(content.len());
    let mut rest = content;
    let mut count = 0;

    while let Some(idx) = rest.find("](") {
        out.push_str(&rest[..idx + 2]);
        rest = &rest[idx + 2..];
        let Some(end) = rest.find(')') else {
            out.push_str(rest);
            return (out, count);
        };
        let inside = &rest[..end];
        let (target, suffix) = match inside.find(char::is_whitespace) {
            Some(ws) => (&inside[..ws], &inside[ws..]),
            None => (inside, ""),
        };

        if is_relative_file_link(target) {
            let (path_part, anchor) = match target.split_once('#') {
                Some((p, a)) => (p, Some(a)),
                None => (target, None),
            };
            let abs_target = canonical_or_clean(&old_dir.join(path_part));
            if let Some(rel) = relative_path_between(new_dir, &abs_target) {
                out.push_str(&rel);
                if let Some(a) = anchor {
                    out.push('#');
                    out.push_str(a);
                }
                out.push_str(suffix);
                count += 1;
            } else {
                out.push_str(inside);
            }
        } else {
            out.push_str(inside);
        }
        out.push(')');
        rest = &rest[end + 1..];
    }

    out.push_str(rest);
    (out, count)
}

fn is_relative_file_link(target: &str) -> bool {
    !target.is_empty()
        && !target.starts_with('#')
        && !target.starts_with('/')
        && !target.starts_with("http://")
        && !target.starts_with("https://")
        && !target.starts_with("mailto:")
        && !target.starts_with("data:")
}

/// Compute a POSIX relative path from directory `from_dir` to `to_path`.
pub fn relative_path_between(from_dir: &Path, to_path: &Path) -> Option<String> {
    let from = canonical_or_clean(from_dir);
    let to = canonical_or_clean(to_path);
    let from_comps: Vec<_> = from.components().collect();
    let to_comps: Vec<_> = to.components().collect();

    let mut common = 0;
    while common < from_comps.len()
        && common < to_comps.len()
        && from_comps[common] == to_comps[common]
    {
        common += 1;
    }
    if common == 0 {
        return None;
    }

    let mut parts: Vec<String> = Vec::new();
    for _ in common..from_comps.len() {
        parts.push("..".to_string());
    }
    for comp in &to_comps[common..] {
        parts.push(comp.as_os_str().to_string_lossy().into_owned());
    }
    if parts.is_empty() {
        Some(".".to_string())
    } else {
        Some(parts.join("/"))
    }
}
