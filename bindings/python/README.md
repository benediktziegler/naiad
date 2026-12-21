# pynaiad

Render [Mermaid](https://mermaid.js.org) diagrams to SVG, text, PNG or JPEG from Python, without a browser,
Node or a DOM. `pynaiad` is the Python binding of [naiad](https://github.com/benediktziegler/naiad),
a Rust port of **Mermaid v13** that aims for byte-identical SVG output.

> [!WARNING]
> Early days. Every diagram type Mermaid 13 ships renders as `mermaid@13.0.0` draws it: pie charts, flowcharts, sequence, class, state and ER diagrams, user journeys, timelines, quadrant charts, info, packet, sankey and Cynefin diagrams, radar charts, mindmaps, treemaps, kanban boards, git graphs, XY charts, venn diagrams, gantt charts, wardley maps, Ishikawa diagrams, event models, tree views, architecture, requirement, railroad, block, C4 (both notations), use case, agentflow, JSON and YAML, swimlane and ZenUML diagrams.
>
> The package also draws the types Mermaid v13 does not have yet (swimlane diagrams), ported from Mermaid 12 as [experimental](https://github.com/benediktziegler/naiad#experimental-diagrams). Their output may change; every render of one warns with `EXPERIMENTAL_DIAGRAM`.

```sh
pip install pynaiad
```

The distribution is called `pynaiad` because `naiad` is taken on PyPI; the import name is
`naiad`.

The package also installs the `naiad` command line (the same one as the Rust binary, run from
the extension module), so `pipx install pynaiad` or `uv tool install pynaiad` gives you a
renderer on your PATH:

```sh
naiad render diagram.mmd -o diagram.svg
naiad render diagram.mmd -o diagram.png --scale 2
naiad render diagram.mmd --format ascii
naiad check docs                     # checks the diagrams in Mermaid, Markdown, RST, ... files
naiad lsp                            # a language server for editors
python -m naiad detect diagram.mmd   # the same, without the script on PATH
```

See `naiad --help` and the [command line section](https://github.com/benediktziegler/naiad#command-line)
of the main README.

```python
import naiad

svg = naiad.render('pie title Pets\n  "Dogs" : 386\n  "Cats" : 85')
svg = naiad.render(source, {"pie": {"legendPosition": "bottom"}}, id="pets")

svg, warnings = naiad.render_with_warnings(source)   # warnings: refused links, ignored config, …
svg = naiad.render(source, flat=True)   # literal colours and a fixed size, for resvg, CairoSVG, …

text = naiad.render_ascii(source, {"ascii": {"charset": "ascii", "maxWidth": 80}})
text, columns, rows, warnings = naiad.render_ascii_with_warnings(source)

png = naiad.render_image(source)                                  # bytes
jpeg = naiad.render_image(source, "jpeg", {"raster": {"scale": 2, "quality": 85}})
data, width, height, warnings = naiad.render_image_with_warnings(source, "png")

naiad.detect(source)             # "pie", "flowchart", "gantt", … or None
naiad.UPSTREAM_MERMAID_VERSION   # "13.0.0"
```

`options` takes the same keys as naiad's JSON options, which follow Mermaid's config in
camelCase. `id` is the render id, the prefix of element ids inside the SVG. The integrator's
`limits` (`maxSourceLength`, default 50,000 UTF-16 code units of source, `maxEdges`,
`maxNodes`, `maxDepth`, `maxOutputLength`, `maxLayoutWork`) and Mermaid 12's `maxTextSize`
and `maxEdges` bound a render as in Mermaid v13; `None` or `math.inf` is no limit. A breach
raises `naiad.ParseError` with `SOURCE_LIMIT`, `EDGE_LIMIT`, … `securityLevel` (`"strict"`, the
default, or `"stricter"`) and `linkSchemes` (a list of lowercase schemes) decide which links are kept.
`{"output": {"cssVariables": False}}` writes theme values instead of CSS variables, as Mermaid
does. `iconPacks` (a list of `{"name": …, "icons": …}`, `icons` a pack's Iconify JSON) turns on Mermaid's icons
extension: icons in labels (`fa:fa-car`) and icon shapes draw the packs' glyphs.

`render_ascii` draws flowcharts, sequence diagrams, ER, info, packet, kanban and ishikawa diagrams as text in character cells, as
Mermaid's `format: 'ascii'` does. The `ascii` options pick Unicode box drawing (the default)
or plain ASCII (`"charset": "ascii"`), more room (`"padding": "roomy"`) and a width budget
in columns (`"maxWidth"`). Other diagram types raise `naiad.UnsupportedFormatError`.

`flat=True` writes every theme colour as a literal value instead of a CSS variable and gives
the root `<svg>` a fixed size, for SVG renderers without CSS custom properties (resvg, CairoSVG,
a native UI). It is naiad's own output, not Mermaid's, and `theme: "auto"` draws the light
colours.

`render_image` draws the diagram as a PNG or JPEG image with resvg. The `raster` options set
`scale` (pixels per SVG unit, default 1), `width` (pixels, wins over `scale`), `background`
(a CSS colour, default `"white"`; `"transparent"` for a see-through PNG) and `quality` (JPEG,
1 to 100, default 90). Text is drawn with the built-in Liberation Sans, which has Arial's
metrics; `fonts=[open("font.ttf", "rb").read()]` adds fonts for other families. Images in a
diagram are not fetched.

Errors are raised as subclasses of `naiad.NaiadError`:

```python
try:
    naiad.render('pie\n"a" : -1')
except naiad.ParseError as e:
    for d in e.diagnostics:      # {"code", "message", "severity", "range": {"start", "end"}}
        print(d["code"], d["message"])
except naiad.UnsupportedDiagramError as e:
    print(e.diagram, "is not supported yet")
```

Other errors are `naiad.UnknownDiagramError`, `naiad.UnsupportedFormatError`, `naiad.InternalError` (upstream's `INTERNAL`,
such as options that push a coordinate to infinity) and `naiad.InvalidOptionsError`, which is
also a `ValueError`. Ranges are code point offsets, so `source[start:end]` is the text a
diagnostic points at. Rendering releases the GIL, so threads can
render in parallel. Wheels use the stable ABI (`abi3`) and work on CPython 3.10 and later.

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
