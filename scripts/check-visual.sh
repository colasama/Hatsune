#!/usr/bin/env bash
set -euo pipefail

mkdir -p out/visual

for doc in 01-typora-showcase 02-math 03-diagrams 04-code 06-edge; do
  scripts/screenshot.sh fixtures/workspace-sample "fixtures/docs/${doc}.md" "out/visual/${doc}@light.png" light wysiwyg
done

scripts/screenshot.sh fixtures/workspace-sample "fixtures/docs/02-math.md" "out/visual/02-math@dark.png" dark wysiwyg
scripts/screenshot.sh fixtures/workspace-sample "fixtures/docs/03-diagrams.md" "out/visual/03-diagrams@dark.png" dark wysiwyg

echo "Visual screenshots written to out/visual/"
