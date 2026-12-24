use hatsune_markdown::{
    BlockKind, DiagramKind, InlinePayload, SafeHtmlKind, parse, verify_span_invariants,
};

#[test]
fn parses_typora_extensions() {
    let md = r#"---
title: Demo
---

[TOC]

# 重复标题

# 重复标题

==高亮== X^2^ H~2~O :smile: `:smile:`

$$
E = mc^2
$$

```mermaid
flowchart TD
  A --> B
```

```flow
st=>start: Start
e=>end: End
st->e
```

```sequence
Alice->Bob: Hi
```

<details>
<summary>More</summary>
Hidden
</details>

脚注引用[^1]。

[^1]: 脚注定义。
"#;

    let doc = parse(md);
    verify_span_invariants(&doc).unwrap();

    // Front matter
    assert!(doc.front_matter.as_deref().unwrap().contains("title: Demo"));
    assert!(matches!(doc.blocks[0].kind, BlockKind::FrontMatter { .. }));

    // [TOC]
    assert!(doc.blocks.iter().any(|b| matches!(b.kind, BlockKind::Toc)));

    // Deduplicated CJK slugs
    assert_eq!(doc.outline.len(), 2);
    assert_eq!(doc.outline[0].slug, "重复标题");
    assert_eq!(doc.outline[1].slug, "重复标题-1");

    // Highlight, super/subscript, emoji outside code only
    let stats = doc.stats(md);
    assert_eq!(stats.emojis, 1);
    assert_eq!(stats.math_block, 1);
    assert_eq!(stats.diagrams, 3);
    assert_eq!(stats.footnotes, 1);

    // Diagram kinds
    let diagram_kinds: Vec<DiagramKind> = doc
        .blocks
        .iter()
        .filter_map(|b| match b.kind {
            BlockKind::Diagram { kind, .. } => Some(kind),
            _ => None,
        })
        .collect();
    assert_eq!(
        diagram_kinds,
        vec![
            DiagramKind::Mermaid,
            DiagramKind::Flow,
            DiagramKind::Sequence
        ]
    );

    // Safe HTML <details>
    assert!(doc.blocks.iter().any(|b| matches!(
        b.kind,
        BlockKind::HtmlBlock {
            safe_kind: Some(SafeHtmlKind::Details { .. }),
            ..
        }
    )));

    // Footnote ref gets index 1
    let has_fn_ref = doc.blocks.iter().any(|b| {
        b.inlines
            .iter()
            .any(|s| matches!(s.payload, InlinePayload::FootnoteRef { index: Some(1), .. }))
    });
    assert!(has_fn_ref);
}
