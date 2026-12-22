# Command line

Install the `naiad` command with any one of these:

```sh
uv tool install pynaiad
pipx install pynaiad
cargo install naiad-cli
```

```sh
naiad render diagram.mmd -o diagram.svg
cat diagram.mmd | naiad render > diagram.svg
naiad render diagram.mmd --options '{"pie":{"legendPosition":"bottom"}}'
naiad render diagram.mmd -f ascii          # draws it as text (see Text output)
naiad render diagram.mmd -o diagram.png --scale 2   # an image; the extension picks PNG or JPEG
naiad detect diagram.mmd                   # prints the diagram type
naiad check docs                           # checks diagrams, also in Markdown and RST files
naiad lsp                                  # a language server for editors
```

Errors print as `file:line:column: error[CODE]: message` (or JSON with
`--error-format json`) and exit with 1; usage errors exit with 2. Warnings (refused links,
config in the source that does not apply, unknown option keys) print the same way on standard
error; `--quiet` hides them.

More on [checking diagrams and editors](checking.md), [text output](text-output.md) and
[images](images.md).
