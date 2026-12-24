use hatsune_markdown::{parse, verify_span_invariants};
use serde::Deserialize;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Deserialize)]
struct FixtureExpectation {
    min_headings: Option<usize>,
    min_math_inline: Option<usize>,
    min_math_block: Option<usize>,
    min_diagrams: Option<usize>,
    min_code_blocks: Option<usize>,
    min_tables: Option<usize>,
    min_footnotes: Option<usize>,
}

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/docs")
}

#[test]
fn all_fixture_docs_parse_and_meet_expectations() {
    let dir = fixtures_dir();
    let exp_dir = dir.join("expectations");
    let mut checked = 0usize;

    for entry in fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|s| s.to_str()) != Some("md") {
            continue;
        }
        let stem = path.file_stem().unwrap().to_str().unwrap();
        let source = fs::read_to_string(&path).unwrap();
        let doc = parse(&source);
        verify_span_invariants(&doc)
            .unwrap_or_else(|e| panic!("span invariant failed on {stem}: {e}"));

        let stats = doc.stats(&source);
        let exp_path = exp_dir.join(format!("{stem}.json"));
        if exp_path.is_file() {
            let exp: FixtureExpectation =
                serde_json::from_str(&fs::read_to_string(&exp_path).unwrap()).unwrap();
            if let Some(m) = exp.min_headings {
                assert!(
                    stats.headings >= m,
                    "{stem}: headings {} < {m}",
                    stats.headings
                );
            }
            if let Some(m) = exp.min_math_inline {
                assert!(
                    stats.math_inline >= m,
                    "{stem}: math_inline {} < {m}",
                    stats.math_inline
                );
            }
            if let Some(m) = exp.min_math_block {
                assert!(
                    stats.math_block >= m,
                    "{stem}: math_block {} < {m}",
                    stats.math_block
                );
            }
            if let Some(m) = exp.min_diagrams {
                assert!(
                    stats.diagrams >= m,
                    "{stem}: diagrams {} < {m}",
                    stats.diagrams
                );
            }
            if let Some(m) = exp.min_code_blocks {
                assert!(
                    stats.code_blocks >= m,
                    "{stem}: code_blocks {} < {m}",
                    stats.code_blocks
                );
            }
            if let Some(m) = exp.min_tables {
                assert!(stats.tables >= m, "{stem}: tables {} < {m}", stats.tables);
            }
            if let Some(m) = exp.min_footnotes {
                assert!(
                    stats.footnotes >= m,
                    "{stem}: footnotes {} < {m}",
                    stats.footnotes
                );
            }
        }
        checked += 1;
    }

    assert!(
        checked >= 5,
        "expected at least 5 fixture docs, found {checked}"
    );
}
