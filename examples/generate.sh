#!/usr/bin/env bash
# Renders every examples/<diagram>/<name>.mmd to <name>.svg with the naiad CLI, using
# <name>.json as render options when it exists, screenshots each SVG to <name>.png, draws every
# examples/text/<name>.mmd as text into <name>.txt (`-f ascii`), and writes
# the gallery in README.md (examples/gallery.json lists the examples and their headings). The CLI
# is built with the experimental diagram types (examples/gantt, examples/gitgraph,
# examples/xychart, examples/packet, examples/radar, examples/treemap,
# examples/sankey, examples/c4, examples/architecture, examples/block,
# examples/requirement, examples/kanban, examples/info, examples/mindmap,
# examples/cynefin, examples/ishikawa, examples/venn, examples/wardley,
# examples/railroad, examples/usecase).
#   examples/generate.sh            # SVG, PNG and README (needs Node; PNG needs Playwright)
#   examples/generate.sh --svg-only
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build -q --release -p naiad-cli --features experimental
for mmd in examples/*/*.mmd; do
  base="${mmd%.mmd}"
  opts=()
  [[ -f "$base.json" ]] && opts=(--options "@$base.json")
  if [[ "$mmd" == examples/text/* ]]; then
    ./target/release/naiad render -f ascii "$mmd" -o "$base.txt" "${opts[@]}"
    echo "rendered $base.txt"
    continue
  fi
  ./target/release/naiad render "$mmd" -o "$base.svg" --id "$(basename "$base")" "${opts[@]}"
  echo "rendered $base.svg"
done
[[ "${1:-}" == "--svg-only" ]] && exit 0
node examples/screenshot.mjs examples/*/*.svg
node examples/readme.mjs
