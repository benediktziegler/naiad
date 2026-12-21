# @naiad-rs/web

Render [Mermaid](https://mermaid.js.org) diagrams to SVG with WebAssembly, in the browser, in
Node, Deno or Bun, without a DOM or the Mermaid runtime. `@naiad-rs/web` is the WebAssembly build
of [naiad](https://github.com/benediktziegler/naiad), a Rust port of **Mermaid v13** that aims
for byte-identical SVG output.

> [!WARNING]
> Early days. Every diagram type Mermaid 13 ships renders as `mermaid@13.0.0` draws it: pie charts, flowcharts, sequence, class, state and ER diagrams, user journeys, timelines, quadrant charts, info, packet, sankey and Cynefin diagrams, radar charts, mindmaps, treemaps, kanban boards, git graphs, XY charts, venn diagrams, gantt charts, wardley maps, Ishikawa diagrams, event models, tree views, architecture, requirement, railroad, block, C4 (both notations), use case, agentflow, JSON and YAML, swimlane and ZenUML diagrams.

```sh
npm install @naiad-rs/web
```

```js
import init, { render, renderWithWarnings, renderAscii, detect } from "@naiad-rs/web";

await init(); // loads the .wasm; a no-op in Node

const svg = render('pie title Pets\n  "Dogs" : 386\n  "Cats" : 85');
const bottom = render(source, { id: "pets", pie: { legendPosition: "bottom" } });
const { svg: out, warnings } = renderWithWarnings(source); // refused links, ignored config, …
const text = renderAscii("flowchart LR\n  A --> B", { ascii: { charset: "ascii" } });
detect(source); // "pie", "flowchart", "gantt", … or undefined
```

`renderAscii` draws flowcharts, sequence diagrams, ER, info, packet, kanban and ishikawa diagrams as text in character cells, as
Mermaid's `format: 'ascii'` does: Unicode box drawing by default, `charset: "ascii"` for
plain ASCII, `padding: "roomy"` for more room, and `maxWidth` to fit a number of columns.
`renderAsciiWithWarnings` also returns `columns`, `rows` and the warnings.

`renderFlatSvg` (and `renderFlatSvgWithWarnings`) writes every theme colour as a literal value
instead of a CSS variable and gives the root a fixed size, for SVG renderers without CSS custom
properties; it is naiad's own output, not Mermaid's.

PNG and JPEG output (`renderImage(source, "png", { raster: { scale: 2 } })`, returning a
`Uint8Array`; a fourth argument, an array of `Uint8Array` font files, adds fonts besides the
built-in Liberation Sans) is in builds with the `raster` cargo feature (`NAIAD_WASM_FEATURES=raster
./build.sh`); the published package leaves it out to stay small, since a browser can draw the SVG
to a canvas.

Rendering is synchronous. `options` takes the same keys as naiad's JSON options, which follow
Mermaid's config in camelCase; `id` is the render id, the prefix of element ids inside the
SVG. In bundlers that do not handle `new URL("…wasm", import.meta.url)`, pass the wasm
yourself: `await init({ module_or_path: wasmUrl })`, with `wasmUrl` from
`@naiad-rs/web/naiad_bg.wasm`. `initSync({ module: bytes })` initializes from bytes you already
have.

The integrator's `limits` (`maxSourceLength`, `maxEdges`, `maxNodes`, `maxDepth`,
`maxOutputLength`, `maxLayoutWork`) and Mermaid 12's `maxTextSize` and `maxEdges` bound a
render as in Mermaid v13 (the source defaults to 50,000 UTF-16 code units); pass `Infinity`
or `null` for no limit. A breach throws a `parse` error with `SOURCE_LIMIT`, `EDGE_LIMIT`,
… ; a value that is not a non-negative number is `invalid_options`. `securityLevel`
(`"strict"`, the default, or `"stricter"`) and `linkSchemes` (an array of lowercase schemes) decide which links
are kept. `output: { cssVariables: false }` writes theme values instead of CSS variables, as
Mermaid does. `iconPacks` (`[{ name, icons }]`, `icons` a pack's Iconify JSON) turns on Mermaid's icons
extension: icons in labels (`fa:fa-car`) and icon shapes draw the packs' glyphs.

`render` throws an `Error` named `NaiadError`:

```js
try {
  render('pie\n"a" : -1');
} catch (e) {
  if (e.name !== "NaiadError") throw e;
  e.kind;        // "parse" | "unknown_diagram" | "unsupported_diagram" | "unsupported_format"
                 // | "invalid_options" | "internal"
  e.diagnostics; // for "parse": [{ code, message, severity, range: { start, end } }]
  e.diagram;     // for "unsupported_diagram" and "unsupported_format": the detected type
  e.format;      // for "unsupported_format": "ascii"
}
```

Ranges are UTF-16 code unit offsets, so `source.slice(start, end)` is the text a diagnostic
points at.

## Development

Needs [wasm-pack](https://rustwasm.github.io/wasm-pack/) and Node 18 or later.

```sh
cd bindings/wasm
./build.sh            # builds the package into pkg/
node --test           # runs the tests against pkg/, including the conformance corpus
```

## License

MIT. naiad is a port of Mermaid, Copyright (c) 2014 - 2022 Knut Sveidqvist, used under the
MIT License; `THIRD_PARTY_NOTICES` in the package has the full notices.
