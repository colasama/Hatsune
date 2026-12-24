#!/usr/bin/env bash
set -euo pipefail

# Real-window / headless screenshot helper for Hatsune.
# Usage: scripts/screenshot.sh <workspace> <file> <out.png> [theme] [mode]

WORKSPACE="${1:-fixtures/workspace-sample}"
FILE="${2:-fixtures/docs/01-typora-showcase.md}"
OUT="${3:-out/screenshot.png}"
THEME="${4:-light}"
MODE="${5:-wysiwyg}"

mkdir -p "$(dirname "$OUT")"

if command -v Xvfb >/dev/null 2>&1 && [ -z "${DISPLAY:-}" ]; then
  Xvfb :99 -screen 0 1440x900x24 >/dev/null 2>&1 &
  XVFB_PID=$!
  trap 'kill "$XVFB_PID" 2>/dev/null || true' EXIT
  export DISPLAY=:99
  sleep 0.3
fi

cargo run --quiet -p hatsune-app --no-default-features -- \
  --workspace "$WORKSPACE" \
  --file "$FILE" \
  --theme "$THEME" \
  --size 1280x800 \
  --mode "$MODE" \
  --wait-render \
  --screenshot "$OUT" \
  --exit-after-shot
