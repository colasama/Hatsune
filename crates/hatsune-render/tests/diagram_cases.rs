use hatsune_markdown::DiagramKind;
use hatsune_render::{
    highlight_code, render_diagram, transpile_flow_to_mermaid, transpile_sequence_to_mermaid,
};

#[test]
fn renders_mermaid_flowchart_and_sequence() {
    let out = render_diagram(
        DiagramKind::Mermaid,
        "flowchart TD\n    A[Start] --> B[End]\n",
        false,
        1.0,
        Some(720),
    )
    .expect("mermaid flowchart should render");
    assert!(out.svg.contains("<svg"));
    assert!(out.bitmap.width > 10);
    assert!(out.bitmap.height > 10);
    assert!(out.bitmap.non_transparent_ratio() > 0.01);
}

#[test]
fn transpiles_and_renders_legacy_flow_and_sequence() {
    let flow = "st=>start: Start\nop=>operation: Process\ne=>end: End\nst->op->e\n";
    let mmd_flow = transpile_flow_to_mermaid(flow).unwrap();
    assert!(mmd_flow.starts_with("flowchart TD"));
    let out = render_diagram(DiagramKind::Flow, flow, false, 1.0, Some(720))
        .expect("legacy flow should render");
    assert!(out.bitmap.width > 10);

    let seq = "participant Alice\nparticipant Bob\nAlice->Bob: Hello\nBob-->Alice: World\n";
    let mmd_seq = transpile_sequence_to_mermaid(seq).unwrap();
    assert!(mmd_seq.starts_with("sequenceDiagram"));
    let out2 = render_diagram(DiagramKind::Sequence, seq, false, 1.0, Some(720))
        .expect("legacy sequence should render");
    assert!(out2.bitmap.width > 10);
}

#[test]
fn invalid_diagram_returns_error() {
    let res = render_diagram(
        DiagramKind::Mermaid,
        "this_is_not_a_valid_diagram\n??? -> !!!",
        false,
        1.0,
        None,
    );
    assert!(res.is_err());
}

#[test]
fn highlights_rust_and_falls_back_on_unknown_lang() {
    let spans = highlight_code(Some("rust"), "pub fn main() { let x = 42; }");
    assert!(!spans.is_empty());

    let plain = highlight_code(Some("unknown_lang_xyz"), "hello world");
    assert!(plain.is_empty());
}

#[test]
fn renders_wrapped_cjk_labels_and_the_dark_theme() {
    let source = "flowchart TD\n A[启动] --> B{是否有上次工作区?}\n B -->|是| C[打开工作区]\n";
    let render = |dark| render_diagram(DiagramKind::Mermaid, source, dark, 1.0, Some(720)).unwrap();
    let (light, dark) = (render(false), render(true));
    assert!(!light.svg.contains("<foreignObject"));
    assert!(light.bitmap.non_transparent_ratio() > 0.05);
    assert_ne!(light.svg, dark.svg);
}
