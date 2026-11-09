# naiad

Render [Mermaid](https://mermaid.js.org) diagrams in pure Rust: no browser, no DOM, no
JavaScript. naiad is a port of **Mermaid v13** (currently `13.0.0-alpha.1`), aiming for
byte-identical SVG output, for use from Rust backends, the browser (WebAssembly), the terminal
and native code, with Python and Elixir bindings.

> [!WARNING]
> Early days. Every diagram type Mermaid v13 ships renders: pie charts, flowcharts, sequence, class, state and ER diagrams, user journeys, timelines and quadrant charts. Mermaid v13 itself is an alpha.

```rust
let svg = naiad::render(
    "pie title Pets\n  \"Dogs\" : 386\n  \"Cats\" : 85\n  \"Rats\" : 15",
    &naiad::Options::default(),
)?;
```

## Examples

Rendered by naiad from [`examples/`](examples) with `examples/generate.sh`. The SVGs are
identical to what `mermaid@13.0.0-alpha.1` renders for the same input and options.

| | |
| --- | --- |
| ![Pets pie chart](examples/pie/pets.png) | ![Pie chart with showData](examples/pie/product.png) |
| ![Pie chart with eight slices](examples/pie/languages.png) | ![Donut chart with the legend below](examples/pie/donut.png) |
| ![Pie chart with a highlighted slice and the legend on the left](examples/pie/highlight.png) | ![Flowchart with a decision and a loop](examples/flowchart/decision.png) |
| ![Flowchart with two subgraphs](examples/flowchart/pipeline.png) | ![Flowchart with classic and new node shapes](examples/flowchart/shapes.png) |
| ![Flowchart with classDef styles and a styled link](examples/flowchart/styled.png) | ![Sequence diagram of a login with activations, a loop and notes](examples/sequence/login.png) |
| ![Sequence diagram of an order with boxes, participant types and an alt block](examples/sequence/order.png) | ![Sequence diagram with autonumber, create and destroy](examples/sequence/lifecycle.png) |
| ![Class diagram of animals with members, notes and inheritance](examples/class/animals.png) | ![Class diagram of a shop with a namespace, multiplicities and an interface](examples/class/shop.png) |
| ![State diagram of keyboard locks in two concurrent regions](examples/state/keyboard.png) | ![State diagram of an order with a choice, a composite state and a note](examples/state/order.png) |
| ![ER diagram of a shop with attributes, keys and a comment](examples/er/shop.png) | ![ER diagram of a library with a subgraph, a styled entity and a dashed relationship](examples/er/library.png) |
| ![User journey of a working day with two sections and two actors](examples/journey/working-day.png) | ![User journey of an online checkout with three sections and four actors](examples/journey/checkout.png) |
| ![Timeline of social media platforms, left to right](examples/timeline/social-media.png) | ![Timeline of the industrial revolution, top down with two sections](examples/timeline/industry.png) |
| ![Quadrant chart of campaigns by reach and engagement](examples/quadrant/campaigns.png) | ![Quadrant chart of features by effort and value with styled points](examples/quadrant/priorities.png) |
| ![Flowchart of a build pipeline in the forest theme](examples/themes/forest.png) | ![State diagram of a review in the neo theme, with gradient outlines](examples/themes/neo.png) |
| ![Sequence diagram of a redirect in the classic default theme](examples/themes/default.png) | ![Pie chart in the base theme with custom theme variables](examples/themes/custom.png) |

### Python

```sh
pip install pynaiad          # the import name is `naiad`; `naiad` is taken on PyPI
```

```python
import naiad

svg = naiad.render(source, {"pie": {"legendPosition": "bottom"}})
```

Errors raise `naiad.ParseError` (with `diagnostics`), `naiad.UnsupportedDiagramError` or
`naiad.UnknownDiagramError`. See [bindings/python](bindings/python/README.md).

### JavaScript (WebAssembly)

```sh
npm install @naiad/web
```

```js
import init, { render } from "@naiad/web";

await init(); // loads the .wasm; a no-op in Node
const svg = render(source, { pie: { legendPosition: "bottom" } });
```

Works in browsers, bundlers, Node, Deno and Bun; errors are thrown as `NaiadError`. See
[bindings/wasm](bindings/wasm/README.md).

### Elixir

```elixir
{:naiad, "~> 0.1"}           # precompiled NIFs, no Rust needed
```

```elixir
{:ok, svg} = Naiad.render(source, pie: [legend_position: :bottom])
```

Errors come back as `{:error, %Naiad.Error{}}`; rendering runs on a dirty CPU scheduler. See
[bindings/elixir](bindings/elixir/README.md).

### C

```c
#include "naiad.h"

char *out = NULL;
if (naiad_render(source, NULL, &out) == NAIAD_OK) fputs(out, stdout);
naiad_string_free(out);
```

Prebuilt libraries and the header are attached to each GitHub release. See
[bindings/ffi](bindings/ffi/README.md).

### Command line

```sh
cargo install --path bindings/cli          # installs the `naiad` binary
naiad render diagram.mmd -o diagram.svg
cat diagram.mmd | naiad render > diagram.svg
naiad render diagram.mmd --options '{"pie":{"legendPosition":"bottom"}}'
naiad detect diagram.mmd                   # prints the diagram type
```

Errors print as `file:line:column: error[CODE]: message` (or JSON with
`--error-format json`) and exit with 1; usage errors exit with 2. Warnings (refused links,
config naiad does not apply yet, unknown option keys) print the same way on standard error;
`--quiet` hides them.

## Themes

Every theme Mermaid v13 ships is ported: `redux-color` (the default), `redux`, `redux-dark`,
`redux-dark-color`, `default`, `dark`, `forest`, `neutral`, `base`, `neo` and `neo-dark`, plus
`auto`, which switches to `dark` under `prefers-color-scheme: dark`. `themeVariables` overrides
a theme's values, and the colours derived from them follow, as in Mermaid:

```sh
naiad render diagram.mmd --options '{"theme":"base","themeVariables":{"primaryColor":"#ffd6a5"}}'
```

Colours are written as CSS variables, so a page can also restyle a rendered diagram by setting
`--mermaid-primaryColor` and the like.

## Status

| Diagram    | Status                                                 |
| ---------- | ------------------------------------------------------ |
| pie        | Renders; matches upstream byte for byte on the corpus  |
| flowchart  | Renders; matches upstream byte for byte on the corpus and on thousands of generated graphs |
| sequence   | Renders; matches upstream byte for byte on the corpus and on thousands of generated diagrams |
| class      | Renders; matches upstream byte for byte on the corpus and on thousands of generated diagrams |
| state      | Renders; matches upstream byte for byte on the corpus and on thousands of generated diagrams |
| er         | Renders; matches upstream byte for byte on the corpus and on thousands of generated diagrams |
| journey    | Renders; matches upstream byte for byte on the corpus and on thousands of generated diagrams |
| timeline   | Renders; matches upstream byte for byte on the corpus and on thousands of generated diagrams |
| quadrant   | Renders; matches upstream byte for byte on the corpus and on thousands of generated diagrams |

Not ported yet in the core: config from front matter and `%%{init}%%` directives (a render
reports them as `CONFIG_IGNORED` warnings), icon packs (icon nodes draw their frame and a
warning), and the ASCII renderer. Each ported file's header lists what it leaves out.

## Workspace

```
crates/
  naiad-core/   preprocess, text measurement, SVG writer, theme (@mermaid-js/core)
  naiad-pie/    pie charts (@mermaid-js/diagram-pie)
  naiad-flowchart/  flowcharts (@mermaid-js/diagram-flowchart)
  naiad-sequence/   sequence diagrams (@mermaid-js/diagram-sequence)
  naiad-class/      class diagrams (@mermaid-js/diagram-class)
  naiad-state/      state diagrams (@mermaid-js/diagram-state)
  naiad-er/         entity relationship diagrams (@mermaid-js/diagram-er)
  naiad-journey/    user journeys (@mermaid-js/diagram-journey)
  naiad-timeline/   timelines (@mermaid-js/diagram-timeline)
  naiad-quadrant/   quadrant charts (@mermaid-js/diagram-quadrant)
  naiad/        facade: detects the diagram type and renders; one cargo feature per diagram
bindings/
  cli/          the `naiad` command-line tool
  python/       Python bindings (PyO3 + maturin), published to PyPI as `pynaiad`
  wasm/         WebAssembly bindings (wasm-bindgen + wasm-pack), published to npm as `@naiad/web`
  elixir/       Elixir bindings (Rustler NIF + rustler_precompiled), published to Hex as `naiad`
  ffi/          C ABI (cdylib + staticlib) with a cbindgen header
conformance/
  UPSTREAM_VERSION   the one place the upstream Mermaid version is pinned
  corpus/            .mmd inputs, one folder per diagram
  configured/        .mmd inputs with render options in a .json next to each
  golden/            upstream's output for each input (.svg, or .error.json)
  engine/            upstream's layout engine output on generated graphs
  parse/             upstream's parse models and diagnostics on generated sources
  text/              upstream's label layout on hand-written labels
  tools/             Node scripts that regenerate all of the above from the pinned release
```

Text is measured with advance-width tables embedded in the crate, as upstream does in Node and
with `deterministic: true`, so output is the same on every platform.

## Development

```sh
cargo test                       # unit tests and the conformance suite
prek install --install-hooks     # pre-commit and commit-msg hooks (https://prek.j178.dev)
```

Commit messages follow [Conventional Commits](https://www.conventionalcommits.org); the
`commit-msg` hook checks them.

To regenerate the goldens after changing the corpus or bumping `UPSTREAM_VERSION`:

```sh
cd conformance/tools && npm ci && npm run generate
```

## License and attribution

naiad is under the [MIT License](LICENSE).

naiad is a port of [Mermaid](https://github.com/mermaid-js/mermaid-v13), Copyright (c) 2014 -
2022 Knut Sveidqvist, used under the MIT License. Parts of Mermaid v13's core, and naiad's ports
of them, are based on [Pele](https://github.com/obsidianmd/pele), Copyright (c) 2026 kepano,
also under the MIT License. [THIRD_PARTY_NOTICES](THIRD_PARTY_NOTICES) has the full notices and
lists which files they cover; each ported source file names its upstream file in its header.
