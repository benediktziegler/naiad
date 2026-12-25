#!/usr/bin/env python3
"""Builds the source of the documentation site (https://benediktziegler.github.io/naiad/).

The README, docs/*.md, the binding READMEs and the changelog stay the single source: this
script copies each to its page (FILES), rewrites links between them (and to other repository
files, which go to GitHub), turns GitHub alerts into admonitions, and copies the gallery
images. `zensical.toml` builds the result.

    python3 scripts/docs-site.py   # writes site-src/
    zensical build --clean         # writes site/ (or `zensical serve` to preview)

scripts/docs.sh runs both in the uv venv of docs/pyproject.toml.
"""

from __future__ import annotations

import posixpath
import re
import shutil
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "site-src"
REPO = "https://github.com/benediktziegler/naiad"

# Repository files copied as pages: source -> page.
FILES = {
    "README.md": "index.md",
    "docs/gallery.md": "gallery.md",
    "docs/command-line.md": "usage.md",
    "docs/checking.md": "checking.md",
    "docs/text-output.md": "features/text-output.md",
    "docs/images.md": "features/images.md",
    "docs/themes.md": "features/themes.md",
    "docs/config.md": "features/config.md",
    "docs/layouts.md": "features/layouts.md",
    "docs/security.md": "features/security.md",
    "docs/icons.md": "features/icons.md",
    "docs/limits.md": "features/limits.md",
    "docs/status.md": "status.md",
    "docs/development.md": "development/index.md",
    "docs/benchmarks.md": "performance.md",
    "docs/upstream-notes.md": "development/upstream-notes.md",
    "docs/releasing.md": "development/releasing.md",
    "bindings/python/README.md": "bindings/python.md",
    "bindings/wasm/README.md": "bindings/javascript.md",
    "bindings/elixir/README.md": "bindings/elixir.md",
    "bindings/ffi/README.md": "bindings/c.md",
    "CHANGELOG.md": "changelog.md",
}

FENCE = re.compile(r"^(\s*)(`{3,}|~{3,})")
LINK = re.compile(r"(\]\(|href=\"|src=\")([^)\"\s]+)")
ALERT = re.compile(r"^> \[!(NOTE|TIP|IMPORTANT|WARNING|CAUTION)\]\s*$")
ALERT_KIND = {"NOTE": "note", "TIP": "tip", "IMPORTANT": "info", "WARNING": "warning", "CAUTION": "danger"}


def outside_fences(lines: list[str]):
    """Yields (index, line, in_fence) for each line."""
    fence = None
    for i, line in enumerate(lines):
        m = FENCE.match(line)
        if fence is None and m:
            fence = m.group(2)[0] * len(m.group(2))
            yield i, line, True
        elif fence is not None:
            yield i, line, True
            if line.strip().startswith(fence) and line.strip().strip(fence[0]) == "":
                fence = None
        else:
            yield i, line, False


def convert_alerts(lines: list[str]) -> list[str]:
    out: list[str] = []
    i = 0
    while i < len(lines):
        m = ALERT.match(lines[i])
        if not m:
            out.append(lines[i])
            i += 1
            continue
        out += [f"!!! {ALERT_KIND[m.group(1)]}", ""]
        i += 1
        while i < len(lines) and lines[i].startswith(">"):
            out.append("    " + lines[i][1:].lstrip())
            i += 1
    return out


def rewrite_links(lines: list[str], source: str, page: str) -> list[str]:
    """Points links at the site's pages, its images or GitHub."""
    page_dir = posixpath.dirname(page)

    def rel(target_page: str) -> str:
        return posixpath.relpath(target_page, page_dir or ".")

    def fix(target: str) -> str:
        if re.match(r"^[a-z]+:", target) or target.startswith("//"):
            return target
        path, _, frag = target.partition("#")
        if not path:
            return target
        repo_path = posixpath.normpath(posixpath.join(posixpath.dirname(source), path))
        if repo_path in FILES:
            return rel(FILES[repo_path]) + (f"#{frag}" if frag else "")
        if repo_path.startswith("examples/") and repo_path.endswith((".png", ".jpg")):
            return rel(repo_path)
        kind = "tree" if (ROOT / repo_path).is_dir() else "blob"
        return f"{REPO}/{kind}/main/{repo_path}" + (f"#{frag}" if frag else "")

    out = []
    for _, line, in_fence in outside_fences(lines):
        if not in_fence:
            line = LINK.sub(lambda m: m.group(1) + fix(m.group(2)), line)
        out.append(line)
    return out


def write(page: str, lines: list[str]) -> None:
    path = OUT / page
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("\n".join(lines).rstrip() + "\n", encoding="utf-8")


def main() -> None:
    if OUT.exists():
        shutil.rmtree(OUT)
    OUT.mkdir()
    for source, page in FILES.items():
        lines = (ROOT / source).read_text(encoding="utf-8").splitlines()
        if source == "CHANGELOG.md":
            lines = ["# Changelog", ""] + lines
        lines = convert_alerts(lines)
        write(page, rewrite_links(lines, source, page))
    notices = (ROOT / "THIRD_PARTY_NOTICES").read_text(encoding="utf-8")
    write("third-party-notices.md", ["# Third-party notices", "", "```text", notices.rstrip(), "```"])
    for image in sorted((ROOT / "examples").glob("*/*")):
        if image.suffix in (".png", ".jpg"):
            dst = OUT / image.relative_to(ROOT)
            dst.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(image, dst)
    print(f"docs-site: wrote {OUT.relative_to(ROOT)}/")


if __name__ == "__main__":
    main()
