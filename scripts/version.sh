#!/usr/bin/env bash
# The release version of naiad, which every package shares (crates, pynaiad, @naiad-rs/web, the
# Hex package and its NIF).
#
#   scripts/version.sh             # print the version (from the root Cargo.toml)
#   scripts/version.sh --check     # fail unless every package has it, and, in a GitHub
#                                  # Actions run for a `v*` tag, unless the tag is v<version>
#   scripts/version.sh --set 0.1.0 # write the version everywhere and refresh the lock files
set -euo pipefail
cd "$(dirname "$0")/.."

workspace_version() {
  sed -n '/^\[workspace\.package\]/,/^\[/s/^version = "\(.*\)"$/\1/p' Cargo.toml
}

# Every place that holds the version, as "file: version".
versions() {
  echo "Cargo.toml [workspace.package]: $(workspace_version)"
  sed -n 's/^\(naiad[a-z0-9-]*\) = { path = .*version = "\([^"]*\)".*$/Cargo.toml [workspace.dependencies] \1: \2/p' Cargo.toml
  echo "bindings/elixir/native/naiad_nif/Cargo.toml: $(sed -n 's/^version = "\(.*\)"$/\1/p' bindings/elixir/native/naiad_nif/Cargo.toml)"
  echo "bindings/elixir/mix.exs: $(sed -n 's/^  @version "\(.*\)"$/\1/p' bindings/elixir/mix.exs)"
  echo "bindings/wasm/npm/package.json: $(sed -n 's/^  "version": "\(.*\)",$/\1/p' bindings/wasm/npm/package.json)"
}

case "${1:-}" in
  "")
    workspace_version
    ;;
  --check)
    version=$(workspace_version)
    status=0
    while IFS= read -r line; do
      if [[ "${line##*: }" != "$version" ]]; then
        echo "::error::$line (expected $version)"
        status=1
      fi
    done < <(versions)
    ref="${GITHUB_REF:-}"
    if [[ "$ref" == refs/tags/v* && "${ref#refs/tags/v}" != "$version" ]]; then
      echo "::error::tag ${ref#refs/tags/} does not match the version $version; run scripts/version.sh --set ${ref#refs/tags/v}"
      status=1
    fi
    if [[ $status -eq 0 ]]; then echo "version $version"; fi
    exit $status
    ;;
  --set)
    new="${2:?usage: scripts/version.sh --set <version>}"
    if ! [[ "$new" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]]; then
      echo "not a version: $new (expected X.Y.Z or X.Y.Z-pre)" >&2
      exit 1
    fi
    sed -i.bak \
      -e '/^\[workspace\.package\]/,/^\[/s/^version = ".*"$/version = "'"$new"'"/' \
      -e 's/^\(naiad[a-z0-9-]* = { path = .*version = "\)[^"]*\(".*\)$/\1'"$new"'\2/' \
      Cargo.toml
    sed -i.bak 's/^version = ".*"$/version = "'"$new"'"/' bindings/elixir/native/naiad_nif/Cargo.toml
    sed -i.bak 's/^  @version ".*"$/  @version "'"$new"'"/' bindings/elixir/mix.exs
    sed -i.bak 's/^  "version": ".*",$/  "version": "'"$new"'",/' bindings/wasm/npm/package.json
    rm -f Cargo.toml.bak bindings/elixir/native/naiad_nif/Cargo.toml.bak bindings/elixir/mix.exs.bak \
      bindings/wasm/npm/package.json.bak
    # Path dependencies change version in every lock file that names them; `--workspace`
    # leaves every other locked dependency as it is.
    for dir in . bindings/elixir/native/naiad_nif fuzz bench/rust; do
      (cd "$dir" && cargo update --workspace --quiet)
    done
    "$0" --check
    ;;
  *)
    echo "usage: scripts/version.sh [--check | --set <version>]" >&2
    exit 1
    ;;
esac
