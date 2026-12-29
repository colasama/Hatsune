use hatsune_render::{MathRequest, RenderResult, RenderService, render_math};
use tempfile::tempdir;

#[test]
fn renders_valid_inline_and_display_math_to_non_empty_bitmaps() {
    let inline_req = MathRequest {
        latex: r"e^{i\pi} + 1 = 0".to_string(),
        display: false,
        font_size_px: 16.0,
        scale: 1.0,
        foreground: "#1f2328".to_string(),
        ..Default::default()
    };
    let out = render_math(&inline_req).expect("inline Euler formula should render");
    assert!(out.svg.contains("<svg"));
    assert!(out.bitmap.width > 10);
    assert!(out.bitmap.height > 5);
    assert!(out.bitmap.non_transparent_ratio() > 0.01);

    let display_req = MathRequest {
        latex: r"\int_{-\infty}^{\infty} e^{-x^2}\,dx = \sqrt{\pi} \tag{1}".to_string(),
        display: true,
        font_size_px: 16.0,
        scale: 2.0,
        foreground: "#e6edf3".to_string(),
        ..Default::default()
    };
    let out2 = render_math(&display_req).expect("display integral should render");
    assert!(out2.bitmap.width > 20);
    assert!(out2.bitmap.height > 10);
}

#[test]
fn invalid_math_returns_error_without_panicking() {
    let bad = MathRequest {
        latex: r"\frac{1}{2 + \unknowncommand{broken".to_string(),
        display: true,
        ..Default::default()
    };
    assert!(render_math(&bad).is_err());
}

#[test]
fn disk_cache_roundtrip_serves_cached_bitmap() {
    let dir = tempdir().unwrap();
    let svc = RenderService::with_disk_cache(dir.path().to_path_buf());
    let req = MathRequest {
        latex: r"x^2 + y^2 = z^2".to_string(),
        display: false,
        ..Default::default()
    };
    let r1 = svc.render_math_cached(&req);
    assert!(matches!(r1, RenderResult::Ready(_)));

    // Second service pointing at same disk cache should hit disk PNG cleanly
    let svc2 = RenderService::with_disk_cache(dir.path().to_path_buf());
    let r2 = svc2.render_math_cached(&req);
    match (r1, r2) {
        (RenderResult::Ready(b1), RenderResult::Ready(b2)) => {
            assert_eq!(b1.width, b2.width);
            assert_eq!(b1.height, b2.height);
        }
        _ => panic!("expected Ready results from cache"),
    }
}

#[test]
fn display_math_is_tight_and_digits_are_upright() {
    let render = |latex: &str, display| {
        render_math(&MathRequest {
            latex: latex.to_string(),
            display,
            font_size_px: 20.0,
            scale: 2.0,
            ..Default::default()
        })
        .unwrap()
    };
    // Without a tag the bitmap hugs the formula instead of spanning a column.
    let inline = render("x + 1", false);
    let display = render("x + 1", true);
    assert!(display.bitmap.width <= inline.bitmap.width + 4);

    // The stem of an upright "1" covers the same columns in every row.
    let one = render("1", false).bitmap;
    let ink = |y: u32| {
        let row = &one.rgba[(y * one.width * 4) as usize..((y + 1) * one.width * 4) as usize];
        let hits: Vec<_> = (0..one.width as usize)
            .filter(|x| row[x * 4 + 3] > 200)
            .collect();
        (!hits.is_empty()).then(|| *hits.last().unwrap())
    };
    let rows: Vec<_> = (0..one.height).filter_map(ink).collect();
    let (top, mid) = (rows[rows.len() / 3], rows[rows.len() * 2 / 3]);
    assert!(top.abs_diff(mid) <= 1, "slanted: {top} vs {mid}");
}
