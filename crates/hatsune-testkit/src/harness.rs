//! Process harness for running `hatsune --screenshot` and waiting for `READY <path>`.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Result returned by running the `hatsune` binary in `--screenshot` mode.
#[derive(Debug, Clone)]
pub struct ScreenshotRun {
    /// Path printed in the `READY <path>` line.
    pub output_path: PathBuf,
    /// Full stdout captured from the binary.
    pub stdout: String,
}

/// Invoke the `hatsune` binary in screenshot mode and wait for it to emit `READY <path>`.
pub fn run_screenshot_cli(
    bin: &Path,
    workspace: Option<&Path>,
    file: Option<&Path>,
    theme: &str,
    size: &str,
    mode: &str,
    scroll_block: usize,
    output_png: &Path,
) -> anyhow::Result<ScreenshotRun> {
    let mut cmd = Command::new(bin);
    if let Some(ws) = workspace {
        cmd.arg("--workspace").arg(ws);
    }
    if let Some(f) = file {
        cmd.arg("--file").arg(f);
    }
    cmd.args([
        "--theme",
        theme,
        "--size",
        size,
        "--mode",
        mode,
        "--scroll",
        &scroll_block.to_string(),
        "--wait-render",
        "--screenshot",
    ])
    .arg(output_png)
    .arg("--exit-after-shot");

    let out = cmd.output()?;
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    if !out.status.success() {
        anyhow::bail!("hatsune --screenshot exited with {}: {stderr}", out.status);
    }
    for line in stdout.lines() {
        if let Some(rest) = line.strip_prefix("READY ") {
            return Ok(ScreenshotRun {
                output_path: PathBuf::from(rest.trim()),
                stdout,
            });
        }
    }
    anyhow::bail!("hatsune --screenshot did not print READY line; stdout={stdout}, stderr={stderr}")
}
