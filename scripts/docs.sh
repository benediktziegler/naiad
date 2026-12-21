#!/usr/bin/env bash
# Builds or previews the documentation site in a uv venv (docs/.venv, locked by docs/uv.lock).
#   scripts/docs.sh          # build into site/ (strict: broken links and anchors fail)
#   scripts/docs.sh serve    # preview at http://localhost:8000, rebuilding on change
set -euo pipefail
cd "$(dirname "$0")/.."
uv run --project docs --locked python scripts/docs-site.py
case "${1:-build}" in
  build) uv run --project docs --locked zensical build --clean --strict ;;
  serve) uv run --project docs --locked zensical serve ;;
  *) echo "usage: scripts/docs.sh [build|serve]" >&2; exit 2 ;;
esac
