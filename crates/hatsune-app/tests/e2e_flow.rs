use hatsune_render::Bitmap;
use hatsune_testkit::{
    CompareOptions, compare_bitmaps, copy_sample_workspace, fixtures_docs_dir, run_screenshot_cli,
};
use std::fs;
use std::path::Path;
use tempfile::tempdir;

#[test]
fn e2e_screenshot_cli_renders_math_and_diagrams_deterministically() {
    let bin = Path::new(env!("CARGO_BIN_EXE_hatsune"));
    let ws = copy_sample_workspace().unwrap();
    let out_dir = tempdir().unwrap();

    // Render 02-math.md twice and confirm pixel-identical deterministic output
    let math_doc = fixtures_docs_dir().join("02-math.md");
    let shot1 = out_dir.path().join("math1.png");
    let shot2 = out_dir.path().join("math2.png");

    let run1 = run_screenshot_cli(
        bin,
        Some(ws.path()),
        Some(&math_doc),
        "light",
        "1280x800",
        "wysiwyg",
        0,
        &shot1,
    )
    .unwrap();
    assert_eq!(run1.output_path, shot1);

    let run2 = run_screenshot_cli(
        bin,
        Some(ws.path()),
        Some(&math_doc),
        "light",
        "1280x800",
        "wysiwyg",
        0,
        &shot2,
    )
    .unwrap();
    assert_eq!(run2.output_path, shot2);

    let b1 = Bitmap::from_png_bytes(&fs::read(&shot1).unwrap()).unwrap();
    let b2 = Bitmap::from_png_bytes(&fs::read(&shot2).unwrap()).unwrap();
    assert_eq!(b1.width, 1280);
    assert_eq!(b1.height, 800);

    let cmp = compare_bitmaps(&b1, &b2, CompareOptions::default());
    assert!(
        cmp.passed,
        "deterministic screenshots must match: {:?}",
        cmp.reason
    );

    // Also render 03-diagrams.md in dark theme
    let diag_doc = fixtures_docs_dir().join("03-diagrams.md");
    let shot_diag = out_dir.path().join("diagrams-dark.png");
    run_screenshot_cli(
        bin,
        Some(ws.path()),
        Some(&diag_doc),
        "dark",
        "1280x800",
        "reading",
        0,
        &shot_diag,
    )
    .unwrap();
    let bd = Bitmap::from_png_bytes(&fs::read(&shot_diag).unwrap()).unwrap();
    assert_eq!(bd.width, 1280);
    assert_eq!(bd.height, 800);
}
