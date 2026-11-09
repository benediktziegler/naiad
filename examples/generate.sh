#!/usr/bin/env bash
# Renders every examples/<diagram>/<name>.mmd to <name>.svg with the naiad CLI, using
# <name>.json as render options when it exists, screenshots each SVG to <name>.png, and writes
# the gallery in README.md (examples/gallery.json lists the examples and their headings). The CLI
# is built with the experimental diagram types (examples/gantt, examples/gitgraph).
#   examples/generate.sh            # SVG, PNG and README (needs Node; PNG needs Playwright)
#   examples/generate.sh --svg-only
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build -q --release -p naiad-cli --features experimental
for mmd in examples/*/*.mmd; do
  base="${mmd%.mmd}"
  opts=()
  [[ -f "$base.json" ]] && opts=(--options "@$base.json")
  ./target/release/naiad render "$mmd" -o "$base.svg" --id "$(basename "$base")" "${opts[@]}"
  echo "rendered $base.svg"
done
[[ "${1:-}" == "--svg-only" ]] && exit 0
node examples/screenshot.mjs examples/*/*.svg
node examples/readme.mjs
