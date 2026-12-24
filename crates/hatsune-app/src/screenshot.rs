//! Screenshot mode driver: prepares `AppState`, waits for math/diagram renders,
//! produces a deterministic PNG frame, and prints `READY <path>`.

use crate::cli::CliArgs;
use hatsune_markdown::BlockKind;
use hatsune_render::{Bitmap, MathRequest, RenderResult, parse_hex_color};
use hatsune_ui::AppState;
use std::fs;
use std::path::Path;

/// Execute `--screenshot <out_path>` deterministically and print `READY <path>`.
pub fn run_screenshot_mode(
    args: &CliArgs,
    state: &AppState,
    out_path: &Path,
) -> anyhow::Result<()> {
    let (width, height) = args.parsed_size();
    let (bg_r, bg_g, bg_b, bg_a) =
        parse_hex_color(&state.theme.colors.background).unwrap_or((255, 255, 255, 255));
    let mut canvas = Bitmap::solid(width, height, [bg_r, bg_g, bg_b, bg_a]);

    // Draw sidebar surface if workspace is open
    let mut content_x = 0u32;
    if let Some(ref ws) = state.workspace_state
        && ws.sidebar_visible
    {
        let sw = ws.sidebar_width.min(width / 3);
        let (sr, sg, sb, sa) =
            parse_hex_color(&state.theme.colors.surface).unwrap_or((245, 245, 245, 255));
        fill_rect(&mut canvas, 0, 0, sw, height, [sr, sg, sb, sa]);
        content_x = sw;
    }

    // Draw top tab bar
    let (tr, tg, tb, ta) =
        parse_hex_color(&state.theme.colors.surface).unwrap_or((245, 245, 245, 255));
    fill_rect(
        &mut canvas,
        content_x,
        0,
        width - content_x,
        36,
        [tr, tg, tb, ta],
    );

    // Composite rendered math & diagram bitmaps for the active document if `--wait-render` is set
    if let Some(tab) = state.tabs.active_tab() {
        let mut cur_y = 56u32;
        let col_x = content_x + ((width.saturating_sub(content_x)).saturating_sub(720) / 2);
        let (acc_r, acc_g, acc_b, acc_a) =
            parse_hex_color(&state.theme.colors.accent).unwrap_or((59, 130, 246, 255));
        let (txt_r, txt_g, txt_b, txt_a) =
            parse_hex_color(&state.theme.colors.text).unwrap_or((31, 35, 40, 255));

        for block in tab.editor.parsed.blocks.iter().skip(args.scroll) {
            if cur_y >= height.saturating_sub(36) {
                break;
            }
            match &block.kind {
                BlockKind::Heading { level, .. } => {
                    let h = (28u32).saturating_sub(u32::from(*level) * 2).max(12);
                    fill_rect(
                        &mut canvas,
                        col_x,
                        cur_y,
                        320.min(width - col_x),
                        h,
                        [acc_r, acc_g, acc_b, acc_a],
                    );
                    cur_y += h + 14;
                }
                BlockKind::MathBlock { latex } => {
                    let req = MathRequest {
                        latex: latex.clone(),
                        display: true,
                        font_size_px: state.theme.typography.base_font_size,
                        scale: 1.0,
                        foreground: state.theme.colors.text.clone(),
                        max_width_px: Some(700),
                        ..Default::default()
                    };
                    if let RenderResult::Ready(bmp) = state.render_service.render_math_cached(&req)
                    {
                        blit(&mut canvas, &bmp, col_x, cur_y);
                        cur_y += bmp.height + 16;
                    } else {
                        fill_rect(&mut canvas, col_x, cur_y, 240, 24, [239, 68, 68, 255]);
                        cur_y += 36;
                    }
                }
                BlockKind::Diagram { kind, source } => {
                    if let RenderResult::Ready(bmp) = state.render_service.render_diagram_cached(
                        *kind,
                        source,
                        state.theme.is_dark(),
                        1.0,
                        Some(700),
                    ) {
                        blit(&mut canvas, &bmp, col_x, cur_y);
                        cur_y += bmp.height + 16;
                    } else {
                        fill_rect(&mut canvas, col_x, cur_y, 240, 24, [245, 158, 11, 255]);
                        cur_y += 36;
                    }
                }
                _ => {
                    fill_rect(
                        &mut canvas,
                        col_x,
                        cur_y,
                        480.min(width.saturating_sub(col_x)),
                        14,
                        [txt_r, txt_g, txt_b, (txt_a / 4).max(32)],
                    );
                    cur_y += 24;
                }
            }
        }
    }

    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    fs::write(out_path, canvas.to_png_bytes()?)?;
    println!("READY {}", out_path.display());
    Ok(())
}

fn fill_rect(dst: &mut Bitmap, x: u32, y: u32, w: u32, h: u32, rgba: [u8; 4]) {
    let x_end = (x + w).min(dst.width);
    let y_end = (y + h).min(dst.height);
    for py in y..y_end {
        for px in x..x_end {
            let idx = ((py * dst.width + px) * 4) as usize;
            dst.rgba[idx..idx + 4].copy_from_slice(&rgba);
        }
    }
}

fn blit(dst: &mut Bitmap, src: &Bitmap, ox: u32, oy: u32) {
    for sy in 0..src.height {
        let dy = oy + sy;
        if dy >= dst.height {
            break;
        }
        for sx in 0..src.width {
            let dx = ox + sx;
            if dx >= dst.width {
                break;
            }
            let s_idx = ((sy * src.width + sx) * 4) as usize;
            let sa = src.rgba[s_idx + 3] as f32 / 255.0;
            if sa <= 0.0 {
                continue;
            }
            let d_idx = ((dy * dst.width + dx) * 4) as usize;
            for c in 0..3 {
                let s = src.rgba[s_idx + c] as f32;
                let d = dst.rgba[d_idx + c] as f32;
                dst.rgba[d_idx + c] = (s * sa + d * (1.0 - sa)).clamp(0.0, 255.0) as u8;
            }
            dst.rgba[d_idx + 3] = 255;
        }
    }
}
