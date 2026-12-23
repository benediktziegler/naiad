#!/usr/bin/env bash
# Publishes the workspace's crates to crates.io, each after the crates it depends on, with the
# token in CARGO_REGISTRY_TOKEN. Skips crates that have this version already, so it can be
# re-run, and waits when crates.io limits the rate (30 updates at once, then one a minute).
# release-crates.yml builds the packages first, so this does not build them again.
#   scripts/publish-crates.sh          # publish
#   scripts/publish-crates.sh --list   # print the crates in order
set -euo pipefail
cd "$(dirname "$0")/.."

# tsort needs a pair for every crate; a crate paired with itself has no dependency.
crates=$(cargo metadata --format-version 1 --no-deps | jq -r '
  [.packages[] | select(.publish != [])] as $crates
  | ($crates | map(.name)) as $names
  | $crates[] | .name as $name
  | "\($name) \($name)",
    (.dependencies[] | .name | select(IN($names[])) | "\(.) \($name)")
' | tsort)

if [[ "${1:-}" == --list ]]; then
  echo "$crates"
  exit
fi
: "${CARGO_REGISTRY_TOKEN:?set it to a crates.io token (release-crates.yml gets one by trusted publishing)}"

for crate in $crates; do
  waited=0
  until out=$(cargo publish -p "$crate" --no-verify 2>&1); do
    if grep -qi 'already exists' <<<"$out"; then
      out="skipped, already published"
      break
    fi
    if ! grep -q '429\|Too Many Requests' <<<"$out" || ((waited >= 60)); then
      echo "::error::could not publish $crate"
      echo "$out"
      exit 1
    fi
    echo "$crate: crates.io limits the rate, trying again in a minute"
    sleep 60
    waited=$((waited + 1))
  done
  echo "$crate: $(tail -n 1 <<<"$out")"
done
