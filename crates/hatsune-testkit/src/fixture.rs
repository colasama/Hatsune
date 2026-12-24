//! Fixture locators and temporary workspace builders for tests.

use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

/// Locate the repository root containing `fixtures/`.
pub fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap_or_else(|_| PathBuf::from("."))
}

/// Path to `fixtures/docs/`.
pub fn fixtures_docs_dir() -> PathBuf {
    repo_root().join("fixtures/docs")
}

/// Path to `fixtures/workspace-sample/`.
pub fn sample_workspace_dir() -> PathBuf {
    repo_root().join("fixtures/workspace-sample")
}

/// Copy `fixtures/workspace-sample/` into an isolated [`TempDir`] for safe mutation in tests.
pub fn copy_sample_workspace() -> anyhow::Result<TempDir> {
    let dir = TempDir::new()?;
    copy_dir_recursive(&sample_workspace_dir(), dir.path())?;
    Ok(dir)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let dst_path = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &dst_path)?;
        } else if ty.is_file() {
            fs::copy(entry.path(), dst_path)?;
        }
    }
    Ok(())
}
