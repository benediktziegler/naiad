#!/usr/bin/env python3
"""Builds the source of the documentation site (https://benediktziegler.github.io/naiad/).

The README, docs/*.md, the binding READMEs and the changelog stay the single source: this
script splits the README into pages by its `##` sections, copies the other files, rewrites
links between them (and to other repository files, which go to GitHub), turns GitHub alerts
into admonitions, and copies the gallery images. `zensical.toml` builds the result.

    python3 scripts/docs-site.py   # writes site-src/
    zensical build --clean         # writes site/ (or `zensical serve` to preview)

scripts/docs.sh runs both in the uv venv of docs/pyproject.toml.
"""

from __future__ import annotations

import posixpath
import re
import shutil
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "site-src"
REPO = "https://github.com/benediktziegler/naiad"

# README `##` sections, by heading, and the page each goes to. Sections that share a page
# keep their order; the text before the first `##` goes to index.md. None drops a section
# (its content is a page of its own).
README_PAGES = {
    "Why naiad": "index.md",
    "Examples": "gallery.md",
    "Bindings and command line": "usage.md",
    "Checking diagrams": "checking.md",
    "Text output": "features/text-output.md",
    "Images (PNG and JPEG)": "features/images.md",
    "Themes": "features/themes.md",
    "Config in the diagram": "features/config.md",
    "Security": "features/security.md",
    "Icons": "features/icons.md",
    "Limits": "features/limits.md",
    "Status": "status.md",
    "Performance": None,
    "Workspace": "development/index.md",
    "Development": "development/index.md",
    "Thanks": "license.md",
    "License and attribution": "license.md",
}

# Page titles where a page holds several sections (the first section's heading otherwise).
PAGE_TITLES = {
    "index.md": None,
    "development/index.md": "Development",
    "license.md": "License and thanks",
}

# Repository files copied as pages: source -> page.
FILES = {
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


def slug(heading: str) -> str:
    """GitHub's (and Python-Markdown's) heading anchor."""
    text = re.sub(r"[`*_]|<[^>]+>", "", heading).strip().lower()
    text = re.sub(r"[^\w\- ]", "", text)
    return text.replace(" ", "-")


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


def split_readme(text: str) -> tuple[dict[str, list[str]], dict[str, str]]:
    """Splits the README into pages; returns the pages' lines and each anchor's page."""
    pages: dict[str, list[str]] = {}
    anchors: dict[str, str] = {}
    page = "index.md"
    lines = text.splitlines()
    for _, line, in_fence in outside_fences(lines):
        if not in_fence and line.startswith("## "):
            heading = line[3:].strip()
            if heading not in README_PAGES:
                sys.exit(f"docs-site: README section {heading!r} has no page in README_PAGES")
            page = README_PAGES[heading]
        if page is None:
            continue
        if not in_fence and line.startswith("#") and page is not None:
            m = re.match(r"^(#+)\s+(.*)$", line)
            if m and len(m.group(1)) > 1:
                anchors.setdefault(slug(m.group(2)), page)
        pages.setdefault(page, []).append(line)
    return pages, anchors


def shape_page(page: str, lines: list[str]) -> list[str]:
    """Makes a README section a page: one `#` title, the sections' headings one level up."""
    if page == "index.md":
        return lines
    sections = [l for _, l, f in outside_fences(lines) if not f and l.startswith("## ")]
    title = PAGE_TITLES.get(page) or sections[0][3:].strip()
    out = [f"# {title}", ""]
    single = len(sections) == 1
    for _, line, in_fence in outside_fences(lines):
        if not in_fence and line.startswith("## ") and single:
            continue
        if not in_fence and re.match(r"^#{2,} ", line) and single:
            line = line[1:]
        out.append(line)
    return out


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


def rewrite_links(lines: list[str], source: str, page: str, anchors: dict[str, str]) -> list[str]:
    """Points links at the site's pages, its images or GitHub."""
    pages_by_source = {src: dst for src, dst in FILES.items()}
    pages_by_source["README.md"] = "index.md"
    page_dir = posixpath.dirname(page)

    def rel(target_page: str) -> str:
        return posixpath.relpath(target_page, page_dir or ".")

    def fix(target: str) -> str:
        if re.match(r"^[a-z]+:", target) or target.startswith("//"):
            return target
        path, _, frag = target.partition("#")
        if not path:
            if source == "README.md" and frag in anchors and anchors[frag] != page:
                return f"{rel(anchors[frag])}#{frag}"
            return target
        repo_path = posixpath.normpath(posixpath.join(posixpath.dirname(source), path))
        if repo_path in pages_by_source:
            dst = pages_by_source[repo_path]
            if repo_path == "README.md" and frag in anchors:
                dst = anchors[frag]
            return rel(dst) + (f"#{frag}" if frag else "")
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
    readme = (ROOT / "README.md").read_text(encoding="utf-8")
    pages, anchors = split_readme(readme)
    for page, lines in pages.items():
        lines = shape_page(page, lines)
        lines = convert_alerts(lines)
        write(page, rewrite_links(lines, "README.md", page, anchors))
    for source, page in FILES.items():
        lines = (ROOT / source).read_text(encoding="utf-8").splitlines()
        if source == "CHANGELOG.md":
            lines = ["# Changelog", ""] + lines
        lines = convert_alerts(lines)
        write(page, rewrite_links(lines, source, page, anchors))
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
