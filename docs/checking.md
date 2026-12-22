# Checking diagrams

`naiad check` checks every diagram in Mermaid files and in the Mermaid blocks of documentation
files, without writing anything, and exits with 1 when one has an error (2 when a file cannot
be read). It checks files on as many threads as the machine has and prints them in order:

```sh
naiad check                         # standard input
naiad check docs README.md          # files and folders (folders honour .gitignore)
naiad check docs --output-format github   # annotations in GitHub Actions (also: json)
naiad check --deny-warnings --allow PIE_DUPLICATE_SLICE docs
cat page.md | naiad check --stdin-filename page.md
```

```text
docs/pets.md:7:12: error[UNEXPECTED]: Expected `:` and a value, got `386`; write a section as `"label" : value`, e.g. `"Dogs" : 42`.
1 file, 1 diagram: 1 error, 0 warnings
```

| Format | Extensions | Mermaid blocks |
| --- | --- | --- |
| Mermaid | `.mmd`, `.mermaid` | the whole file |
| Markdown (GitHub, GitLab, MkDocs, Docusaurus, Quarto, MyST) | `.md`, `.markdown`, `.mdx`, `.qmd`, `.rmd` | ```` ```mermaid ````, `~~~mermaid`, `::: mermaid` and MyST's ```` ```{mermaid} ```` fences, also in lists and block quotes |
| reStructuredText (Sphinx, sphinxcontrib-mermaid) | `.rst`, `.rest` | `.. mermaid::` with a body or a file (`.. mermaid:: flow.mmd`), `.. code-block:: mermaid` |
| AsciiDoc (Asciidoctor Diagram) | `.adoc`, `.asciidoc`, `.asc` | `[mermaid]` and `[source,mermaid]` blocks, `mermaid::flow.mmd[]` |
| Org | `.org` | `#+begin_src mermaid` |

A comment turns checking off and on again (`<!-- naiad: off -->` and `<!-- naiad: on -->` in
Markdown, `.. naiad: off` in reStructuredText, `// naiad: off` in AsciiDoc, `# naiad: off` in
Org), or skips the next block (`naiad: ignore`).

Settings come from the nearest `naiad.toml`, or `[tool.naiad]` in `pyproject.toml`
(`--config` picks one, `--isolated` uses none):

```toml
include = ["docs/**"]                  # walk only these (relative to this file)
exclude = ["docs/legacy/**"]
allow = ["PIE_DUPLICATE_SLICE"]        # warning codes not to report
deny-warnings = true                   # warnings fail the check
cache-dir = ".naiad_cache"             # default; also --cache-dir and NAIAD_CACHE_DIR

[extensions]                           # more extensions and their formats
txt = "rst"

[options]                              # render options, in Mermaid's config shape
flowchart = { curve = "linear" }
```

Results are cached as ruff caches them: a file whose modification time, size and permissions
have not changed since its last check (and whose referenced diagram files have not either) is
not checked again; `--no-cache` turns it off. The cache folder holds a `.gitignore` and a
`CACHEDIR.TAG`, and one folder per naiad version. Since a settings file comes with the
repository, its `cache-dir` must stay inside the project (the settings file's folder);
`--cache-dir` and `NAIAD_CACHE_DIR` may point anywhere. The cache is written through a
temporary file created exclusively under an unpredictable name, so links planted in a cache
folder are never followed.

A diagram file a document names (`.. mermaid:: flow.mmd`, `mermaid::flow.mmd[]`) is read only
when it is a regular file of at most 4 MiB inside the project (the settings file's folder, or
the working folder without one; a document outside it may name files in its own folder and
below); otherwise the block reports `FILE_UNREADABLE` with the reason. `naiad check` reports
files to check that are not regular files or are larger than 64 MiB as unreadable instead of
reading them; standard input is read whole. The language server reads named files the same
way.

In GitHub Actions and with [pre-commit](https://pre-commit.com):

```yaml
# .github/workflows/docs.yml
- run: pipx run --spec pynaiad naiad check docs --output-format github
```

```yaml
# .pre-commit-config.yaml
repos:
  - repo: local
    hooks:
      - id: naiad-check
        name: naiad check
        entry: naiad check
        language: python
        additional_dependencies: [pynaiad]
        files: \.(mmd|mermaid|md|markdown|mdx|qmd|rst|adoc|asciidoc|org)$
```

## Editors

`naiad lsp` is a language server on standard input and output, for Mermaid files and the
Mermaid blocks of the documentation formats above. It reports what `naiad check` reports while
you type (pulled diagnostics when the editor supports them, pushed otherwise), completes the
diagram keyword and a flowchart's direction, explains the keyword on hover, and highlights
diagrams with Mermaid's own Monarch grammars (the syntax highlighting Mermaid ships for
Monaco, for 32 of its v13 diagram types) as semantic tokens. It reads the same settings files,
and reloads them when they change.

```lua
-- Neovim 0.11+
vim.lsp.config("naiad", {
  cmd = { "naiad", "lsp" },
  filetypes = { "mermaid", "markdown", "rst", "asciidoc", "org" },
  root_markers = { "naiad.toml", "pyproject.toml", ".git" },
})
vim.lsp.enable("naiad")
```

```toml
# Helix: languages.toml
[language-server.naiad]
command = "naiad"
args = ["lsp"]

[[language]]
name = "markdown"
language-servers = ["marksman", "naiad"]

[[language]]
name = "mermaid"
scope = "source.mermaid"
file-types = ["mmd", "mermaid"]
language-servers = ["naiad"]
```

Any editor with a generic LSP client (Zed, Sublime Text's LSP package, Emacs eglot, VS Code
with a generic client extension) runs it the same way: the command `naiad lsp`.
