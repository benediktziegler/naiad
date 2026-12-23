#!/usr/bin/env bash
# Lets release-crates.yml publish the workspace's crates: registers it on crates.io as a trusted
# publisher of every crate that does not have it yet. Run it once, and again after a new crate's
# first publish. crates.io emails the crate's owners for each one.
#
# It needs a crates.io token with the scope `trusted-publishing` and the crate pattern `naiad*`,
# from https://crates.io/settings/tokens/new, which it asks for (or takes from
# CRATES_IO_TOKEN). Revoke the token afterwards; nothing else uses it.
#   scripts/trusted-publishing.sh
set -euo pipefail
cd "$(dirname "$0")/.."

owner=benediktziegler
repo=naiad
workflow=release-crates.yml
environment=crates
api=https://crates.io/api/v1/trusted_publishing/github_configs

token="${CRATES_IO_TOKEN:-}"
if [[ -z "$token" ]]; then
  read -rsp "crates.io token (not shown): " token
  echo
fi

# The token goes to curl on stdin, so that it does not show in the process list.
request() {
  printf 'header = "Authorization: %s"\n' "$token" \
    | curl --silent --show-error --fail-with-body --config - \
      --user-agent "naiad trusted-publishing.sh" "$@"
}

for crate in $(scripts/publish-crates.sh --list); do
  if ! configs=$(request "$api?crate=$crate"); then
    echo "$crate: could not read its trusted publishers: $configs" >&2
    exit 1
  fi
  if jq -e --arg owner "$owner" --arg repo "$repo" --arg workflow "$workflow" --arg env "$environment" '
    any(.github_configs[]; .repository_owner == $owner and .repository_name == $repo
      and .workflow_filename == $workflow and .environment == $env)' <<<"$configs" > /dev/null; then
    echo "$crate: registered already"
    continue
  fi
  body=$(jq -n --arg crate "$crate" --arg owner "$owner" --arg repo "$repo" \
    --arg workflow "$workflow" --arg env "$environment" '{github_config: {crate: $crate,
      repository_owner: $owner, repository_name: $repo, workflow_filename: $workflow,
      environment: $env}}')
  if ! answer=$(request --header "Content-Type: application/json" --data "$body" "$api"); then
    echo "$crate: could not register it: $answer" >&2
    exit 1
  fi
  echo "$crate: registered"
  sleep 1
done
