//! Pixel diffing and visual snapshot comparison matching `docs/06-testing.md` §3.1.

use hatsune_render::Bitmap;
use std::fs;
use std::path::Path;

/// Threshold configuration for visual regression comparison.
#[derive(Debug, Clone, Copy)]
pub struct CompareOptions {
    /// Per-channel delta above which a pixel counts as different (default: 8/255).
    pub channel_threshold: u8,
    /// Maximum allowed overall differing pixel ratio (default: 0.001 = 0.10%).
    pub max_diff_ratio: f32,
    /// Maximum allowed differing pixel ratio inside any 16x16 tile (default: 0.02 = 2.0%).
    pub max_tile_diff_ratio: f32,
}

impl Default for CompareOptions {
    fn default() -> Self {
        Self {
            channel_threshold: 8,
            max_diff_ratio: 0.001,
            max_tile_diff_ratio: 0.02,
        }
    }
}

/// Coordinates of a 16x16 tile that exceeded the local diff threshold.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DiffRegion {
    /// Tile X origin in pixels.
    pub x: u32,
    /// Tile Y origin in pixels.
    pub y: u32,
    /// Fraction of differing pixels in this tile.
    pub ratio: f32,
}

/// Outcome of comparing an actual image against a baseline.
#[derive(Debug, Clone)]
pub struct CompareResult {
    /// True if comparison passed all thresholds.
    pub passed: bool,
    /// Failure reason if `!passed`.
    pub reason: Option<String>,
    /// Overall fraction of differing pixels.
    pub diff_ratio: f32,
    /// Worst 16x16 tile diff ratio.
    pub worst_tile_ratio: f32,
    /// Top differing regions.
    pub hot_regions: Vec<DiffRegion>,
    /// Highlighted diff visualization bitmap (magenta on differing pixels).
    pub diff_bitmap: Option<Bitmap>,
}

/// Compare two RGBA8 bitmaps according to Hatsune's visual regression thresholds.
pub fn compare_bitmaps(actual: &Bitmap, baseline: &Bitmap, opts: CompareOptions) -> CompareResult {
    if actual.width != baseline.width || actual.height != baseline.height {
        return CompareResult {
            passed: false,
            reason: Some(format!(
                "dimension mismatch: actual {}x{} vs baseline {}x{}",
                actual.width, actual.height, baseline.width, baseline.height
            )),
            diff_ratio: 1.0,
            worst_tile_ratio: 1.0,
            hot_regions: Vec::new(),
            diff_bitmap: None,
        };
    }

    let w = actual.width as usize;
    let h = actual.height as usize;
    let total = (w * h).max(1);
    let mut diff_rgba = vec![0u8; w * h * 4];
    let mut diff_mask = vec![false; w * h];
    let mut diff_count = 0usize;

    for (i, slot) in diff_mask.iter_mut().enumerate().take(w * h) {
        let base = i * 4;
        let dr = actual.rgba[base].abs_diff(baseline.rgba[base]);
        let dg = actual.rgba[base + 1].abs_diff(baseline.rgba[base + 1]);
        let db = actual.rgba[base + 2].abs_diff(baseline.rgba[base + 2]);
        let da = actual.rgba[base + 3].abs_diff(baseline.rgba[base + 3]);
        if dr > opts.channel_threshold
            || dg > opts.channel_threshold
            || db > opts.channel_threshold
            || da > opts.channel_threshold
        {
            *slot = true;
            diff_count += 1;
            diff_rgba[base] = 255;
            diff_rgba[base + 1] = 0;
            diff_rgba[base + 2] = 180;
            diff_rgba[base + 3] = 255;
        } else {
            diff_rgba[base] = actual.rgba[base] / 3;
            diff_rgba[base + 1] = actual.rgba[base + 1] / 3;
            diff_rgba[base + 2] = actual.rgba[base + 2] / 3;
            diff_rgba[base + 3] = 255;
        }
    }

    let diff_ratio = (diff_count as f32) / (total as f32);

    // 16x16 tile analysis
    let mut worst_tile_ratio = 0.0f32;
    let mut hot_regions = Vec::new();
    let tile = 16usize;
    for ty in (0..h).step_by(tile) {
        for tx in (0..w).step_by(tile) {
            let mut tile_total = 0usize;
            let mut tile_diff = 0usize;
            for y in ty..(ty + tile).min(h) {
                for x in tx..(tx + tile).min(w) {
                    tile_total += 1;
                    if diff_mask[y * w + x] {
                        tile_diff += 1;
                    }
                }
            }
            let r = (tile_diff as f32) / (tile_total.max(1) as f32);
            if r > worst_tile_ratio {
                worst_tile_ratio = r;
            }
            if r > opts.max_tile_diff_ratio {
                hot_regions.push(DiffRegion {
                    x: tx as u32,
                    y: ty as u32,
                    ratio: r,
                });
            }
        }
    }
    hot_regions.sort_by(|a, b| b.ratio.total_cmp(&a.ratio));
    hot_regions.truncate(10);

    let passed = diff_ratio <= opts.max_diff_ratio && worst_tile_ratio <= opts.max_tile_diff_ratio;
    let reason = if passed {
        None
    } else {
        Some(format!(
            "visual diff exceeded threshold: overall {:.4}% (max {:.4}%), worst 16x16 tile {:.2}% (max {:.2}%)",
            diff_ratio * 100.0,
            opts.max_diff_ratio * 100.0,
            worst_tile_ratio * 100.0,
            opts.max_tile_diff_ratio * 100.0
        ))
    };

    CompareResult {
        passed,
        reason,
        diff_ratio,
        worst_tile_ratio,
        hot_regions,
        diff_bitmap: Some(Bitmap {
            width: actual.width,
            height: actual.height,
            rgba: diff_rgba,
        }),
    }
}

/// Assert `actual` matches the PNG baseline at `baseline_path`, or update it when `UPDATE_SNAPSHOTS=1`.
pub fn assert_snapshot_png(
    actual: &Bitmap,
    baseline_path: &Path,
    out_dir: &Path,
    scene: &str,
    opts: CompareOptions,
) -> anyhow::Result<()> {
    let update = std::env::var("UPDATE_SNAPSHOTS").ok().as_deref() == Some("1");
    if update || !baseline_path.is_file() {
        if let Some(parent) = baseline_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(baseline_path, actual.to_png_bytes()?)?;
        return Ok(());
    }

    let baseline_bytes = fs::read(baseline_path)?;
    let baseline = Bitmap::from_png_bytes(&baseline_bytes)?;
    let res = compare_bitmaps(actual, &baseline, opts);
    if !res.passed {
        fs::create_dir_all(out_dir.join("actual"))?;
        fs::create_dir_all(out_dir.join("diff"))?;
        fs::write(
            out_dir.join("actual").join(format!("{scene}.png")),
            actual.to_png_bytes()?,
        )?;
        if let Some(diff) = res.diff_bitmap {
            fs::write(
                out_dir.join("diff").join(format!("{scene}.png")),
                diff.to_png_bytes()?,
            )?;
        }
        anyhow::bail!(
            "snapshot mismatch for {scene}: {}",
            res.reason.unwrap_or_default()
        );
    }
    Ok(())
}
