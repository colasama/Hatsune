//! Diagram rendering via `merman` (Mermaid) plus Typora `flow` / `sequence` transpilers.

use crate::svg::{Bitmap, rasterize_svg};
use hatsune_markdown::DiagramKind;
use merman::svg::SvgPipeline;
use std::collections::BTreeMap;
use thiserror::Error;

/// Renderer version baked into cache keys.
pub const DIAGRAM_RENDERER_VERSION: &str = "merman-0.13-b";

/// Diagram rendering errors (non-fatal; UI displays source + warning banner).
#[derive(Debug, Error)]
pub enum DiagramRenderError {
    /// Failed to transpile legacy `flow` or `sequence` syntax into Mermaid.
    #[error("diagram transpilation error: {0}")]
    Transpile(String),
    /// `merman` failed to parse or render Mermaid source.
    #[error("mermaid render error: {0}")]
    Mermaid(String),
    /// `resvg` failed to rasterize diagram SVG.
    #[error("diagram SVG raster error: {0}")]
    Svg(String),
}

/// Output of rendering a diagram block.
#[derive(Debug, Clone)]
pub struct DiagramRenderOutput {
    /// Effective Mermaid source (after transpilation if `flow` or `sequence`).
    pub mermaid_source: String,
    /// Rendered SVG markup.
    pub svg: String,
    /// Rasterized RGBA8 bitmap.
    pub bitmap: Bitmap,
}

/// Render a `mermaid`, `flow`, or `sequence` diagram into SVG + RGBA bitmap.
pub fn render_diagram(
    kind: DiagramKind,
    source: &str,
    dark_mode: bool,
    scale: f32,
    max_width_px: Option<u32>,
) -> Result<DiagramRenderOutput, DiagramRenderError> {
    let mermaid_source = match kind {
        DiagramKind::Mermaid => source.to_string(),
        DiagramKind::Flow => transpile_flow_to_mermaid(source)?,
        DiagramKind::Sequence => transpile_sequence_to_mermaid(source)?,
    };

    let svg = render_mermaid(&mermaid_source, dark_mode)?;

    let bitmap = rasterize_svg(&svg, scale, max_width_px)
        .map_err(|e| DiagramRenderError::Svg(e.to_string()))?;

    Ok(DiagramRenderOutput {
        mermaid_source,
        svg,
        bitmap,
    })
}

fn render_mermaid(source: &str, dark_mode: bool) -> Result<String, DiagramRenderError> {
    let render = |pipeline: Option<SvgPipeline>| {
        let mut builder = merman::Renderer::builder();
        if dark_mode {
            let config = serde_json::json!({ "theme": "dark" });
            builder = builder.with_site_config(merman::MermaidConfig::from_value(config));
        }
        if let Some(pipeline) = pipeline {
            builder = builder.with_svg_pipeline(pipeline);
        }
        let renderer = builder
            .build()
            .map_err(|e| DiagramRenderError::Mermaid(e.to_string()))?;
        renderer
            .render_svg(source)
            .map(|out| out.svg().to_string())
            .map_err(|e| DiagramRenderError::Mermaid(e.to_string()))
    };
    let svg = render(None)?;
    // `resvg` cannot draw HTML labels; ask for plain SVG text when the output relies on them.
    if svg.contains("<foreignObject") {
        return render(Some(SvgPipeline::resvg_safe()));
    }
    Ok(svg)
}

/// Transpile Typora legacy flowchart.js (` ```flow `) syntax to Mermaid `flowchart TD`.
pub fn transpile_flow_to_mermaid(source: &str) -> Result<String, DiagramRenderError> {
    let mut nodes: BTreeMap<String, (String, String)> = BTreeMap::new();
    let mut edges: Vec<String> = Vec::new();

    for raw_line in source.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        if let Some((id, rest)) = line.split_once("=>") {
            let id = id.trim().to_string();
            let (kind, label) = match rest.split_once(':') {
                Some((k, l)) => (k.trim().to_ascii_lowercase(), l.trim().to_string()),
                None => (rest.trim().to_ascii_lowercase(), id.clone()),
            };
            let label = label.split('|').next().unwrap_or(&label).trim().to_string();
            nodes.insert(id, (kind, label));
        } else if line.contains("->") {
            let parts: Vec<&str> = line.split("->").map(|s| s.trim()).collect();
            for win in parts.windows(2) {
                let (from_id, cond_label) = parse_flow_endpoint(win[0]);
                let (to_id, _) = parse_flow_endpoint(win[1]);
                if from_id.is_empty() || to_id.is_empty() {
                    continue;
                }
                if let Some(lbl) = cond_label {
                    edges.push(format!("    {from_id} -->|{lbl}| {to_id}"));
                } else {
                    edges.push(format!("    {from_id} --> {to_id}"));
                }
            }
        }
    }

    if nodes.is_empty() && edges.is_empty() {
        return Err(DiagramRenderError::Transpile(
            "empty or unrecognized flow diagram".to_string(),
        ));
    }

    let mut out = String::from("flowchart TD\n");
    for (id, (kind, label)) in &nodes {
        let safe_label = label.replace('"', "'");
        let decl = match kind.as_str() {
            "start" | "end" => format!("    {id}([\"{safe_label}\"])\n"),
            "condition" => format!("    {id}{{\"{safe_label}\"}}\n"),
            "inputoutput" => format!("    {id}[/\"{safe_label}\"/]\n"),
            "subroutine" => format!("    {id}[[\"{safe_label}\"]]\n"),
            _ => format!("    {id}[\"{safe_label}\"]\n"),
        };
        out.push_str(&decl);
    }
    for edge in edges {
        out.push_str(&edge);
        out.push('\n');
    }
    Ok(out)
}

fn parse_flow_endpoint(raw: &str) -> (String, Option<String>) {
    let trimmed = raw.trim();
    if let Some((id, rest)) = trimmed.split_once('(') {
        let label = rest
            .trim_end_matches(')')
            .split(',')
            .next()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        (id.trim().to_string(), label)
    } else {
        (trimmed.to_string(), None)
    }
}

/// Transpile Typora legacy js-sequence-diagrams (` ```sequence `) syntax to Mermaid `sequenceDiagram`.
pub fn transpile_sequence_to_mermaid(source: &str) -> Result<String, DiagramRenderError> {
    let mut out = String::from("sequenceDiagram\n");
    let mut count = 0usize;

    for raw_line in source.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("title:") {
            continue;
        }
        if lower.starts_with("participant ") || lower.starts_with("note ") {
            out.push_str("    ");
            out.push_str(line);
            out.push('\n');
            count += 1;
            continue;
        }
        if let Some((lhs, msg)) = line.split_once(':') {
            let converted_arrow = if lhs.contains("-->") {
                lhs.replace("-->", "-->>")
            } else if lhs.contains("->") {
                lhs.replace("->", "->>")
            } else {
                lhs.to_string()
            };
            out.push_str("    ");
            out.push_str(converted_arrow.trim());
            out.push_str(": ");
            out.push_str(msg.trim());
            out.push('\n');
            count += 1;
        }
    }

    if count == 0 {
        return Err(DiagramRenderError::Transpile(
            "empty or unrecognized sequence diagram".to_string(),
        ));
    }
    Ok(out)
}
