# pynaiad

Render [Mermaid](https://mermaid.js.org) diagrams from Python, as SVG, PNG, JPEG or text, without
a browser or Node. `pynaiad` is the Python package of
[naiad](https://github.com/benediktziegler/naiad), a Rust port of **Mermaid 13** that writes the
same SVG as `mermaid@13.0.0`.

> [!NOTE]
> naiad is still young. Every diagram type Mermaid 13 ships works and is tested against
> Mermaid's own output, but function names and options may change before 1.0, so pin the
> version if you depend on them. If a diagram looks different than in Mermaid, please [open an
> issue](https://github.com/benediktziegler/naiad/issues).

## Get started

```sh
pip install pynaiad
```

```python
import naiad

source = """
flowchart LR
  A[Write] --> B[Render]
"""

svg = naiad.render(source)
with open("diagram.svg", "w", encoding="utf-8") as f:
    f.write(svg)

with open("diagram.png", "wb") as f:
    f.write(naiad.render_image(source))

print(naiad.render_ascii(source))
```

You install `pynaiad` but import `naiad`, because the name `naiad` is taken on PyPI. Wheels work
on CPython 3.10 and later.

## Options

Options have the names of Mermaid's config:

```python
naiad.render(source, {"theme": "dark", "flowchart": {"curve": "linear"}})
naiad.render(source, id="pets")     # the prefix of element ids inside the SVG
naiad.render(source, flat=True)     # no CSS variables, for resvg, CairoSVG, …
```

[Themes](https://benediktziegler.github.io/naiad/features/themes/),
[icons](https://benediktziegler.github.io/naiad/features/icons/),
[security](https://benediktziegler.github.io/naiad/features/security/) and
[limits](https://benediktziegler.github.io/naiad/features/limits/) have their own guides. In
`limits`, `None` or `math.inf` means no limit. The default limit on the source is 50,000
characters.

## Images

`render_image` returns the bytes of a PNG, or of a JPEG with `"jpeg"`:

```python
png = naiad.render_image(source, "png", {"raster": {"scale": 2, "background": "transparent"}})
jpeg = naiad.render_image(source, "jpeg", {"raster": {"width": 1200, "quality": 85}})
```

Text is drawn with the built-in Liberation Sans, which has Arial's metrics.
`fonts=[open("font.ttf", "rb").read()]` adds other fonts. Images inside a diagram are not
fetched. See [images](https://benediktziegler.github.io/naiad/features/images/).

## Text output

`render_ascii` draws flowcharts, sequence, ER, requirement, block, C4, use case, agentflow,
swimlane, packet, railroad, tree view, kanban, Ishikawa, info, JSON and YAML diagrams as text.
Other types raise `naiad.UnsupportedFormatError`.

```python
naiad.render_ascii(source, {"ascii": {"charset": "ascii", "maxWidth": 80}})
```

See [text output](https://benediktziegler.github.io/naiad/features/text-output/).

## Errors and warnings

Every error is a subclass of `naiad.NaiadError`:

```python
try:
    naiad.render('pie\n"a" : -1')
except naiad.ParseError as e:
    for d in e.diagnostics:      # {"code", "message", "severity", "range": {"start", "end"}}
        print(d["code"], d["message"])
```

| Error | When |
| --- | --- |
| `ParseError` | the diagram has a mistake, or is over a limit |
| `UnknownDiagramError` | the text is not a diagram naiad knows |
| `UnsupportedDiagramError` | the type is known but not in this build (`e.diagram`) |
| `UnsupportedFormatError` | the type has no text form |
| `InvalidOptionsError` | the options do not read; also a `ValueError` |
| `InternalError` | the diagram cannot be drawn, for example at infinite coordinates |

`source[start:end]` is the text a diagnostic points at. Each render function has a variant that
also returns warnings, such as refused links or ignored config:

```python
svg, warnings = naiad.render_with_warnings(source)
text, columns, rows, warnings = naiad.render_ascii_with_warnings(source)
data, width, height, warnings = naiad.render_image_with_warnings(source, "png")
```

`naiad.detect(source)` returns the diagram type (`"pie"`, `"flowchart"`, …) or `None`, and
`naiad.UPSTREAM_MERMAID_VERSION` the Mermaid release naiad matches. Rendering releases the GIL,
so threads can render in parallel.

## Command line

The package also installs the `naiad` command. To get only that, use `uv tool install pynaiad`
or `pipx install pynaiad`.

```sh
naiad render diagram.mmd -o diagram.svg
naiad render diagram.mmd -o diagram.png --scale 2
naiad check docs                     # checks the diagrams in Mermaid, Markdown, RST, ... files
naiad lsp                            # a language server for editors
python -m naiad detect diagram.mmd   # the same command, without the script on PATH
```

See the [command line guide](https://benediktziegler.github.io/naiad/usage/).

## Development

```sh
cd bindings/python
python -m venv .venv && . .venv/bin/activate
pip install maturin pytest
maturin develop
pytest
```

## License

MIT. naiad is a port of Mermaid, Copyright (c) 2014 - 2022 Knut Sveidqvist, used under the
MIT License; `THIRD_PARTY_NOTICES` in the distribution has the full notices.
