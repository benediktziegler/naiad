#!/usr/bin/env bash
# Coverage-guided fuzzing of the parsers and the render pipeline with cargo-fuzz (libFuzzer).
# Seeds each target's corpus from conformance/, runs it with its dictionary, and fails when a
# target finds a crash, a timeout or an out-of-memory input (saved in fuzz/artifacts/<target>/).
#
#   scripts/fuzz.sh                      # every target, 60 s each
#   scripts/fuzz.sh -t 600 flowchart     # one target, 10 minutes
#   NAIAD_FUZZ_JOBS=4 scripts/fuzz.sh    # four targets at a time
#   scripts/fuzz.sh -t 0                 # seed and build only, run nothing
#
# Needs a nightly toolchain (rustup toolchain install nightly), cargo-fuzz
# (cargo install cargo-fuzz), jq, and a C++ compiler for libFuzzer. Targets: `render` (the
# facade, input `<options JSON>\0<source>` or a source alone), `ascii` (text output, same
# input), `image` (PNG and JPEG output, same input), `docs` (`naiad check` and the language
# server's highlighting on documentation files) and one per diagram crate,
# named as the crate (`naiad-<name>`) and its conformance directories. See fuzz/README.md.
set -euo pipefail
shopt -s nullglob
cd "$(dirname "$0")/.."
root=$PWD

seconds=60
while getopts "t:" opt; do
  case "$opt" in
    t) seconds=$OPTARG ;;
    *) exit 2 ;;
  esac
done
shift $((OPTIND - 1))

mapfile -t all < <(cd fuzz && cargo +nightly fuzz list)
# The diagrams with a text form: those with upstream text goldens.
text_diagrams=()
for dir in conformance/golden/*/; do
  txt=("$dir"*.txt)
  if [[ ${#txt[@]} -gt 0 ]]; then text_diagrams+=("$(basename "$dir")"); fi
done
targets=("$@")
if [[ ${#targets[@]} -eq 0 ]]; then targets=("${all[@]}"); fi

# Writes the `src` of every case in a conformance/parse/*.json fixture into a directory, as
# `<prefix>-<n>.mmd` (prefix `parse` unless given).
parse_seeds() {
  local fixture=$1 dir=$2 prefix=${3:-parse} n=0 src
  [[ -f "$fixture" ]] || return 0
  while IFS= read -r -d '' src; do
    printf '%s' "$src" >"$dir/$prefix-$n.mmd"
    n=$((n + 1))
  done < <(jq -j '.[] | (.src // empty) + "\u0000"' "$fixture")
}

# Writes a configured case as `<options JSON>\0<source>`.
with_options() {
  local case=$1 out=$2
  { jq -c . "${case%.mmd}.json" | tr -d '\n'; printf '\0'; cat "$case"; } >"$out"
}

seed() {
  local target=$1 dir="fuzz/corpus/$1" diagram case
  mkdir -p "$dir"
  if [[ "$target" == ascii ]]; then
    # Text output: the diagrams with a text form (upstream's .txt goldens), with the configured
    # cases' options.
    for diagram in "${text_diagrams[@]}"; do
      for case in "conformance/corpus/$diagram"/*.mmd; do
        cp "$case" "$dir/$diagram-$(basename "$case")"
      done
      for case in "conformance/configured/$diagram"/*.mmd; do
        with_options "$case" "$dir/$diagram-config-$(basename "$case")"
      done
    done
  elif [[ "$target" == render || "$target" == image ]]; then
    # `conformance/own` has the layouts only naiad has.
    for case in conformance/corpus/*/*.mmd conformance/experimental/cases/*/*.mmd \
      conformance/own/*.mmd; do
      cp "$case" "$dir/$(basename "$(dirname "$case")")-$(basename "$case")"
    done
    # Configured cases carry their options: `<options JSON>\0<source>`.
    for case in conformance/configured/*/*.mmd; do
      diagram=$(basename "$(dirname "$case")")
      with_options "$case" "$dir/$diagram-$(basename "$case")"
    done
  elif [[ "$target" == docs ]]; then
    # Documentation files: every corpus case in one of a Markdown fence, an RST directive, an
    # AsciiDoc block and an Org block, in turn. One file per case keeps libFuzzer's first pass
    # over the seeds, which -max_total_time does not bound, to minutes.
    local n=0 name
    for case in conformance/corpus/*/*.mmd; do
      name="$dir/$(basename "$(dirname "$case")")-$(basename "$case" .mmd)"
      case $((n % 4)) in
        0) { printf '# Doc\n\n```mermaid\n'; cat "$case"; printf '```\n'; } >"$name.md" ;;
        1) { printf 'Doc\n===\n\n.. mermaid::\n\n'; sed 's/^/   /' "$case"; } >"$name.rst" ;;
        2) { printf '[mermaid]\n....\n'; cat "$case"; printf '....\n'; } >"$name.adoc" ;;
        3) { printf '#+begin_src mermaid\n'; cat "$case"; printf '#+end_src\n'; } >"$name.org" ;;
      esac
      n=$((n + 1))
    done
  elif [[ "$target" == marked ]]; then
    # Markdown labels: the inputs of the markdownToHTML and label HTML fixtures.
    local n=0 src
    while IFS= read -r -d '' src; do
      printf '%s' "$src" >"$dir/md-$n.md"
      n=$((n + 1))
    done < <(jq -j '.[] | .input + "\u0000"' conformance/experimental/marked/cases.json \
      conformance/experimental/marked/labels.json)
  else
    # Conformance directories may follow the diagram id's case (`gitGraph`), targets the
    # crate's (`gitgraph`).
    while IFS= read -r -d '' case; do
      cp "$case" "$dir/"
    done < <(find conformance/corpus conformance/configured conformance/experimental/cases \
      -mindepth 2 -maxdepth 2 -ipath "*/$target/*.mmd" -print0)
    parse_seeds "conformance/parse/$target.json" "$dir"
    # The json target also draws YAML documents.
    if [[ "$target" == json ]]; then parse_seeds conformance/parse/json-yaml.json "$dir" yaml; fi
  fi
}

# The target's dictionary: the shared tokens, the diagram's keywords, and for `render` all of
# them plus the option keys.
dictionary() {
  local target=$1 out="fuzz/target/dict/$1.dict"
  mkdir -p fuzz/target/dict
  if [[ "$target" == render || "$target" == image ]]; then
    cat fuzz/dict/*.dict >"$out"
  elif [[ "$target" == ascii ]]; then
    cat fuzz/dict/core.dict fuzz/dict/options.dict fuzz/dict/ascii.dict >"$out"
    for diagram in "${text_diagrams[@]}"; do
      if [[ -f "fuzz/dict/$diagram.dict" ]]; then cat "fuzz/dict/$diagram.dict" >>"$out"; fi
    done
  else
    cat fuzz/dict/core.dict "fuzz/dict/$target.dict" >"$out" 2>/dev/null ||
      cat fuzz/dict/core.dict >"$out"
  fi
  echo "$out"
}

# Build for the toolchain's host: a cargo-fuzz binary built for musl (as cargo-binstall
# installs it on Linux) would otherwise target musl, whose sanitizer std is not installed.
host=$(rustc +nightly -vV | sed -n 's/^host: //p')
(cd fuzz && cargo +nightly fuzz build --target "$host" --debug-assertions)

run() {
  local target=$1 dict log="fuzz/target/logs/$1.log"
  dict=$(dictionary "$target")
  mkdir -p fuzz/target/logs "fuzz/artifacts/$target"
  # -timeout: one input may take 10 s (a release build renders any corpus case in
  # milliseconds); -rss_limit_mb: 2 GiB; -max_len: inputs up to 16 KiB.
  if (cd fuzz && cargo +nightly fuzz run --target "$host" --debug-assertions "$target" "corpus/$target" -- \
    -dict="$root/$dict" -max_total_time="$seconds" -timeout=10 -rss_limit_mb=2048 \
    -max_len=16384 -print_final_stats=1) >"$log" 2>&1; then
    printf '%-10s ok    %s\n' "$target" "$(grep -m1 -o 'stat::number_of_executed_units: *[0-9]*' "$log" | grep -o '[0-9]*$') execs"
  else
    printf '%-10s FAIL  see %s and fuzz/artifacts/%s/\n' "$target" "$log" "$target"
    return 1
  fi
}

for target in "${targets[@]}"; do
  if [[ " ${all[*]} " != *" $target "* ]]; then
    echo "unknown target: $target (targets: ${all[*]})" >&2
    exit 2
  fi
  seed "$target"
done
if [[ "$seconds" == 0 ]]; then exit 0; fi

# At most NAIAD_FUZZ_JOBS targets at a time. Every job's status is collected by its PID, so
# a failure is never lost to a job that exits while another is being waited for.
failed=0
jobs_max=${NAIAD_FUZZ_JOBS:-1}
pids=()
for target in "${targets[@]}"; do
  if [[ ${#pids[@]} -ge $jobs_max ]]; then
    wait "${pids[0]}" || failed=1
    pids=("${pids[@]:1}")
  fi
  run "$target" &
  pids+=("$!")
done
for pid in "${pids[@]}"; do wait "$pid" || failed=1; done
exit "$failed"
