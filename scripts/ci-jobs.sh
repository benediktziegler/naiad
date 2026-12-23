#!/usr/bin/env bash
# Prints the CI jobs a change needs, one per line, from the files it touches. ci.yml runs only
# these; locally: `scripts/ci-local.sh $(scripts/ci-jobs.sh origin/main)`.
#
#   scripts/ci-jobs.sh BASE      # the changes between BASE and HEAD (committed ones only)
#   scripts/ci-jobs.sh --all     # every job
#   ... | scripts/ci-jobs.sh -   # a list of paths on stdin
#
# A path no rule knows needs every job, so a new directory is tested until it gets a rule.
set -euo pipefail
cd "$(dirname "$0")/.."

ALL=(lint rust msrv wasm npm elixir ffi python fuzz goldens)

jobs=" lint "
need() {
  local job
  for job in "$@"; do [[ "$jobs" == *" $job "* ]] || jobs+="$job "; done
}

rule() {
  case "$1" in
    # What every build depends on, and CI itself.
    Cargo.toml | Cargo.lock | .github/workflows/ci.yml | scripts/ci-jobs.sh) need "${ALL[@]}" ;;
    # Text and pictures no test reads. The docs workflow builds the site.
    README.md | CHANGELOG.md | AGENTS.md | LICENSE | THIRD_PARTY_NOTICES) ;;
    docs/* | examples/* | bench/* | zensical.toml | rustfmt.toml) ;;
    scripts/docs.sh | scripts/docs-site.py | scripts/version.sh | scripts/publish-crates.sh | scripts/trusted-publishing.sh | scripts/ci-local.sh) ;;
    .github/* | .cz.toml | .gitignore | .gitattributes | .pre-commit-config.yaml) ;;
    # The library is in every binding.
    crates/*) need "${ALL[@]}" ;;
    conformance/*) need rust npm elixir python fuzz goldens ;;
    fuzz/* | scripts/fuzz.sh) need fuzz ;;
    # A binding needs its own job; its Rust is in the cargo workspace, except the NIF.
    bindings/elixir/*) need elixir ;;
    bindings/wasm/*.rs | bindings/wasm/Cargo.toml) need npm rust msrv wasm ;;
    bindings/wasm/*) need npm ;;
    bindings/ffi/*.md) ;;
    bindings/ffi/*) need ffi rust msrv wasm ;;
    bindings/python/*.md) need python ;;
    bindings/python/*.rs | bindings/python/*.toml) need python rust msrv ;;
    bindings/python/*) need python ;;
    # The command line is in the Python wheel, and its grammars come from the goldens job.
    bindings/cli/*) need rust msrv wasm python goldens ;;
    *) need "${ALL[@]}" ;;
  esac
}

case "${1:-}" in
  --all) need "${ALL[@]}" ;;
  -) while IFS= read -r path; do rule "$path"; done ;;
  "") echo "usage: ci-jobs.sh BASE | --all | -" >&2; exit 2 ;;
  *)
    # Without rename detection a moved file counts at both its paths.
    files=$(git diff --name-only --no-renames "$1" HEAD)
    while IFS= read -r path; do [[ -z "$path" ]] || rule "$path"; done <<<"$files"
    ;;
esac

for job in $jobs; do echo "$job"; done
