#!/usr/bin/env bash
# Runs what .github/workflows/ci.yml runs, on this machine (Linux or macOS), and stops at the
# first failure. Use it before merging a PR: GitHub Actions minutes are limited.
#
#   scripts/ci-local.sh            # everything
#   scripts/ci-local.sh rust lint  # only some jobs
#
# Jobs: lint rust msrv wasm npm elixir ffi python fuzz goldens. Each needs its toolchain:
# prek, Rust stable and 1.88 with the wasm32-unknown-unknown target, wasm-pack, Node 22,
# Elixir 1.18 on OTP 27, cbindgen 0.29.4, a C and C++ compiler, and Python 3.10+ with uv
# (or a venv in $NAIAD_VENV with maturin and pytest), and for fuzz a nightly toolchain with
# cargo-fuzz and jq. A job whose toolchain is missing fails;
# set NAIAD_SKIP="elixir msrv" to skip jobs on purpose, and say so in the PR.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
export RUSTFLAGS="${RUSTFLAGS:--D warnings}"

jobs=("$@")
if [[ ${#jobs[@]} -eq 0 ]]; then
  jobs=(lint rust msrv wasm npm elixir ffi python fuzz goldens)
fi

step() { printf '\n==> %s\n' "$*"; }

lint() {
  step "prek"
  prek run --all-files --hook-stage pre-commit --show-diff-on-failure
}

rust() {
  step "cargo test (all features, no default features)"
  cargo test --workspace --all-features
  cargo test --workspace --no-default-features
}

msrv() {
  step "cargo check on Rust 1.88"
  cargo +1.88 check --workspace --all-features
}

wasm() {
  step "cargo build for wasm32"
  cargo build --workspace --exclude naiad-python --target wasm32-unknown-unknown
}

npm_package() {
  step "npm package"
  cd "$root/bindings/wasm"
  # wasm-opt comes from a GitHub release download; NAIAD_WASM_NO_OPT=1 skips it when that fails.
  if [[ -n "${NAIAD_WASM_NO_OPT:-}" ]]; then ./build.sh --release --no-opt; else ./build.sh; fi
  node --test
  (cd pkg && npm pack --dry-run >/dev/null)
  cd "$root"
}

elixir() {
  step "elixir"
  cd "$root/bindings/elixir/native/naiad_nif"
  cargo fmt --check
  cargo clippy --all-targets -- -D warnings
  cd "$root/bindings/elixir"
  mix deps.get
  mix format --check-formatted
  mix test
  cd "$root"
}

ffi() {
  step "c abi"
  cd "$root/bindings/ffi"
  cbindgen --config cbindgen.toml --output include/naiad.h
  git diff --exit-code include/naiad.h
  cd "$root"
  cargo build --release -p naiad-ffi
  local libs="" out
  if [[ "$(uname)" == Linux ]]; then libs="-lpthread -ldl -lm"; fi
  out=$(mktemp -d)
  # shellcheck disable=SC2086
  cc -std=c99 -Wall -Wextra -Werror bindings/ffi/tests/smoke.c -Ibindings/ffi/include \
    target/release/libnaiad_ffi.a $libs -o "$out/smoke"
  "$out/smoke"
  c++ -x c++ -fsyntax-only -Ibindings/ffi/include bindings/ffi/tests/smoke.c
  rm -rf "$out"
}

python() {
  step "python"
  local venv="${NAIAD_VENV:-$root/target/ci-local-venv}"
  if [[ ! -x "$venv/bin/python" ]]; then
    uv venv -q "$venv"
    VIRTUAL_ENV="$venv" uv pip install -q maturin pytest
  fi
  cd "$root/bindings/python"
  VIRTUAL_ENV="$venv" PATH="$venv/bin:$PATH" maturin develop -q
  "$venv/bin/python" -m pytest -q
  cd "$root"
}

fuzz() {
  step "fuzz (30 s per target)"
  scripts/fuzz.sh -t "${NAIAD_FUZZ_SECONDS:-30}"
}

goldens() {
  step "goldens are up to date"
  cd "$root/conformance/tools"
  npm ci && npm run generate && node engine.mjs && node engine-graph.mjs && node parse.mjs \
    && node text.mjs && node theme.mjs && node config.mjs && node ascii.mjs
  cd "$root/conformance/experimental/tools"
  npm ci && npm run generate
  cd "$root"
  local paths="conformance/golden conformance/engine conformance/parse conformance/text conformance/theme conformance/config crates/naiad-core/src/theme/specs.rs crates/naiad-core/src/config/keys.rs crates/naiad-core/src/ascii/tables.rs conformance/experimental/v12 crates/naiad-xychart/src/tables.rs crates/naiad-sankey/src/tables.rs crates/naiad-c4/src/tables.rs crates/naiad-mindmap/src/tables.rs conformance/experimental/marked crates/naiad-marked/src/rules.rs crates/naiad-marked/src/html_tables.rs crates/naiad-block/src/tables.rs crates/naiad-requirement/src/tables.rs conformance/experimental/dagre.json crates/naiad-kanban/src/tables.rs crates/naiad-ishikawa/src/tables.rs crates/naiad-venn/src/tables.rs crates/naiad-swimlane/src/tables.rs"
  # shellcheck disable=SC2086
  git diff --exit-code $paths
  local untracked
  # shellcheck disable=SC2086
  untracked=$(git ls-files --others --exclude-standard $paths)
  if [[ -n "$untracked" ]]; then
    echo "uncommitted fixtures:"
    echo "$untracked"
    exit 1
  fi
}

ran=()
skipped=()
for job in "${jobs[@]}"; do
  if [[ " ${NAIAD_SKIP:-} " == *" $job "* ]]; then
    step "$job skipped (NAIAD_SKIP)"
    skipped+=("$job")
    continue
  fi
  ran+=("$job")
  case "$job" in
    lint | rust | msrv | wasm | elixir | ffi | python | fuzz | goldens) "$job" ;;
    npm) npm_package ;;
    *)
      echo "unknown job: $job" >&2
      exit 2
      ;;
  esac
done
step "passed: ${ran[*]:-none}"
if [[ ${#skipped[@]} -gt 0 ]]; then step "SKIPPED, not tested: ${skipped[*]}"; fi
