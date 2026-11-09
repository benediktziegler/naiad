#!/usr/bin/env bash
# Runs the render benchmarks and writes the results into docs/benchmarks.md.
#
#   bench/run.sh                  # everything
#   bench/run.sh naiad mermaid13  # only some engines (then the report uses the JSON on disk)
#
# Engines: naiad mmdr merman naiad-wasm mermaid13 mermaid12 cli. Needs Rust, Node 22 and
# Playwright's Chromium (`cd bench && npx playwright install chromium`); naiad-wasm needs
# wasm-pack. BENCH_TIME_MS (default 300) is the time spent on each input per engine.
set -euo pipefail
cd "$(dirname "$0")"
bench=$PWD
root=$(cd .. && pwd)

engines=("$@")
if [[ ${#engines[@]} -eq 0 ]]; then
  engines=(naiad mmdr merman naiad-wasm mermaid13 mermaid12 cli)
fi
has() { [[ " ${engines[*]} " == *" $1 "* ]]; }

[[ -d node_modules ]] || PUPPETEER_SKIP_DOWNLOAD=1 npm ci
node cases.mjs

if has naiad || has mmdr || has merman || has cli; then
  # Not --locked: the lock file pins the other renderers, naiad's own dependencies follow the repo.
  (cd rust && cargo build --release)
fi
for e in naiad mmdr merman; do
  if has "$e"; then rust/target/release/naiad-bench "$e" out/cases.json "out/$e.json"; fi
done
if has naiad-wasm; then
  (cd "$root/bindings/wasm" && ./build.sh --release --no-opt >/dev/null) # --no-opt: no binaryen download
  node node.mjs naiad-wasm out/cases.json out/naiad-wasm.json
fi
if has mermaid13; then node node.mjs mermaid13 out/cases.json out/mermaid13.json; fi
if has mermaid12; then node browser.mjs out/cases.json out/mermaid12.json; fi
if has cli; then
  (cd "$root" && cargo build --release --locked -p naiad-cli)
  # The other CLIs, at the versions the library runs use, unless MMDR_BIN and MERMAN_BIN
  # point at them already.
  if [[ -z "${MMDR_BIN:-}" ]]; then
    cargo install --quiet --locked --root out mermaid-rs-renderer --version 0.3.1
    MMDR_BIN="$bench/out/bin/mmdr"
  fi
  if [[ -z "${MERMAN_BIN:-}" ]]; then
    cargo install --quiet --locked --root out merman-cli --version 0.10.0-alpha.2
    MERMAN_BIN="$bench/out/bin/merman-cli"
  fi
  if [[ -z "${PUPPETEER_EXECUTABLE_PATH:-}" ]]; then
    PUPPETEER_EXECUTABLE_PATH=$(node -e 'import("playwright").then(p => console.log(p.chromium.executablePath()))')
    export PUPPETEER_EXECUTABLE_PATH
  fi
  NAIAD_BIN="$root/target/release/naiad" MMDR_BIN="$MMDR_BIN" MERMAN_BIN="$MERMAN_BIN" \
    node cli.mjs out/cases.json out/cli.json
fi
node report.mjs
