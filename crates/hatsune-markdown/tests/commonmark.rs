use hatsune_markdown::{BlockKind, InlinePayload, parse, verify_span_invariants};
use proptest::prelude::*;

#[test]
fn parses_commonmark_and_gfm_basics() {
    let md = "# Title\n\nHello **bold** *italic* ~~strike~~ `code` [link](https://example.com).\n\n- [x] done\n- [ ] todo\n\n| A | B |\n| :--- | ---: |\n| 1 | 2 |\n\n---\n";
    let doc = parse(md);
    verify_span_invariants(&doc).unwrap();
    assert_eq!(doc.outline.len(), 1);
    assert_eq!(doc.outline[0].slug, "title");

    let stats = doc.stats(md);
    assert_eq!(stats.headings, 1);
    assert_eq!(stats.tables, 1);
    assert_eq!(stats.links, 1);

    let has_thematic = doc
        .blocks
        .iter()
        .any(|b| matches!(b.kind, BlockKind::ThematicBreak));
    assert!(has_thematic);

    let list_block = doc
        .blocks
        .iter()
        .find(|b| matches!(b.kind, BlockKind::List { .. }))
        .unwrap();
    if let BlockKind::List { items, .. } = &list_block.kind {
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].task, Some(true));
        assert_eq!(items[1].task, Some(false));
    }

    let para = &doc.blocks[1];
    assert!(
        para.inlines
            .iter()
            .any(|s| s.style.bold && s.text == "bold")
    );
    assert!(
        para.inlines
            .iter()
            .any(|s| s.style.italic && s.text == "italic")
    );
    assert!(
        para.inlines
            .iter()
            .any(|s| s.style.strikethrough && s.text == "strike")
    );
    assert!(
        para.inlines
            .iter()
            .any(|s| s.style.code && s.text == "code")
    );
    assert!(
        para.inlines
            .iter()
            .any(|s| matches!(s.payload, InlinePayload::Link { .. }))
    );
}

#[test]
fn handles_crlf_and_bom_without_breaking_spans() {
    let md = "\u{FEFF}# 中文标题\r\n\r\n第一段包含 $x^2$ 与 :rocket:。\r\n";
    let doc = parse(md);
    verify_span_invariants(&doc).unwrap();
    assert_eq!(doc.outline.len(), 1);
    assert_eq!(doc.outline[0].slug, "中文标题");
    assert_eq!(doc.stats(md).math_inline, 1);
    assert_eq!(doc.stats(md).emojis, 1);
}

proptest! {
    #[test]
    fn prop_span_invariants_always_hold(
        lines in prop::collection::vec(
            prop_oneof![
                Just("# Heading".to_string()),
                Just("Paragraph with **bold** and $x+1$.".to_string()),
                Just("- item 1\n- item 2".to_string()),
                Just("> quote text".to_string()),
                Just("```rust\nlet x = 1;\n```".to_string()),
                Just("$$\na + b = c\n$$".to_string()),
                Just("---".to_string()),
                Just("[TOC]".to_string()),
                Just("".to_string()),
            ],
            0..25
        )
    ) {
        let md = lines.join("\n\n");
        let doc = parse(&md);
        prop_assert!(verify_span_invariants(&doc).is_ok());
    }
}
