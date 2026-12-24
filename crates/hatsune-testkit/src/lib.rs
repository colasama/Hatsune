//! Testing utilities, fixtures, visual diffing, and screenshot harness for Hatsune.

pub mod fixture;
pub mod harness;
pub mod visual;

pub use fixture::{copy_sample_workspace, fixtures_docs_dir, repo_root, sample_workspace_dir};
pub use harness::{ScreenshotRun, run_screenshot_cli};
pub use visual::{CompareOptions, CompareResult, DiffRegion, assert_snapshot_png, compare_bitmaps};
