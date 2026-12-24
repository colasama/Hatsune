#!/usr/bin/env python3
"""Deterministic generator for fixtures/docs/05-large.md (5000+ lines, 800+ blocks)."""

import pathlib
import sys

def generate(out_path: pathlib.Path) -> None:
    lines = ["# Large Performance Benchmark Document", "", "[TOC]", ""]
    for section in range(1, 51):
        lines.append(f"## Section {section}: 性能与虚拟滚动测试")
        lines.append("")
        for p in range(1, 13):
            lines.append(
                f"第 {section}.{p} 段正文：包含 **粗体**、*斜体*、`inline_code_{section}_{p}` "
                f"以及行内公式 $a_{{{section}}} + b_{{{p}}} = c$。这是一段用于模拟真实长文档的中文与 English 混排内容。"
            )
            lines.append("")
        if section % 2 == 0:
            lines.append("$$")
            lines.append(rf"\sum_{{k=1}}^{{{section}}} k^2 = \frac{{{section}({section}+1)(2\cdot{section}+1)}}{{6}}")
            lines.append("$$")
            lines.append("")
        lines.append("```mermaid")
        lines.append("flowchart LR")
        lines.append(f"    S{section}[Step {section}] --> T{section}[Done {section}]")
        lines.append("```")
        lines.append("")
        lines.append("```rust")
        lines.append(f"pub fn section_{section}(x: usize) -> usize {{ x + {section} }}")
        lines.append("```")
        lines.append("")

    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(f"Generated {out_path} ({len(lines)} lines)")

if __name__ == "__main__":
    dest = pathlib.Path(sys.argv[1]) if len(sys.argv) > 1 else pathlib.Path("fixtures/docs/05-large.md")
    generate(dest)
