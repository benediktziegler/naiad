# @naiad-rs/web

Render [Mermaid](https://mermaid.js.org) diagrams with WebAssembly, as SVG or text, in browsers,
Node, Deno and Bun. It needs no DOM and no Mermaid. `@naiad-rs/web` is the npm package of
[naiad](https://github.com/benediktziegler/naiad), a Rust port of **Mermaid 13** that writes the
same SVG as `mermaid@13.0.0`.

> [!NOTE]
> naiad is still young. Every diagram type Mermaid 13 ships works and is tested against
> Mermaid's own output, but function names and options may change before 1.0. If a diagram
> looks different than in Mermaid, please [open an
> issue](https://github.com/benediktziegler/naiad/issues).

## Get started

```sh
npm install @naiad-rs/web
```

```js
import init, { render } from "@naiad-rs/web";

await init(); // loads the WebAssembly; does nothing in Node

const svg = render(`flowchart LR
  A[Write] --> B[Render]`);
```

In a page, put it into an element:

```js
document.querySelector("#diagram").innerHTML = svg;
```

After `init`, rendering is synchronous. TypeScript types are included.

If your bundler does not handle `new URL("…wasm", import.meta.url)`, pass the file yourself:
`await init({ module_or_path: wasmUrl })`, with `wasmUrl` from `@naiad-rs/web/naiad_bg.wasm`.
`initSync({ module: bytes })` starts from bytes you already have.

## Options

Options have the names of Mermaid's config:

```js
render(source, { theme: "dark", flowchart: { curve: "linear" } });
render(source, { id: "pets" }); // the prefix of element ids inside the SVG
```

[Themes](https://benediktziegler.github.io/naiad/features/themes/),
[icons](https://benediktziegler.github.io/naiad/features/icons/),
[security](https://benediktziegler.github.io/naiad/features/security/) and
[limits](https://benediktziegler.github.io/naiad/features/limits/) have their own guides. In
`limits`, `Infinity` or `null` means no limit. The default limit on the source is 50,000
characters.

`renderFlatSvg` writes an SVG without CSS variables, for renderers that cannot read them.

## Text output

`renderAscii` draws flowcharts, sequence, ER, requirement, block, C4, use case, agentflow,
swimlane, packet, railroad, tree view, kanban, Ishikawa, info, JSON and YAML diagrams as text.
Other types throw `unsupported_format`.

```js
import { renderAscii } from "@naiad-rs/web";

renderAscii(source, { ascii: { charset: "ascii", maxWidth: 80 } });
```

See [text output](https://benediktziegler.github.io/naiad/features/text-output/).

## Images

In a browser, draw the SVG to a canvas. The published package leaves out PNG and JPEG output to
stay small. To have `renderImage(source, "png", { raster: { scale: 2 } })`, which returns a
`Uint8Array`, build the package with `NAIAD_WASM_FEATURES=raster ./build.sh`. Its fourth argument,
an array of `Uint8Array` font files, adds fonts to the built-in Liberation Sans.

## Errors and warnings

The render functions throw an `Error` named `NaiadError`:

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

`source.slice(start, end)` is the text a diagnostic points at. To see warnings too, such as
refused links or ignored config, use `renderWithWarnings`, `renderFlatSvgWithWarnings` or
`renderAsciiWithWarnings` (which also returns `columns` and `rows`):

```js
const { svg, warnings } = renderWithWarnings(source);
```

`detect(source)` returns the diagram type (`"pie"`, `"flowchart"`, …) or `undefined`.

## Development

Needs [wasm-pack](https://rustwasm.github.io/wasm-pack/) and Node 18 or later.

```sh
cd bindings/wasm
./build.sh            # builds the package into pkg/
node --test           # runs the tests against pkg/, including the conformance corpus
```

### Small or fast

The published package is built for speed. `NAIAD_WASM_OPTIMIZE=size ./build.sh` builds a smaller
one that writes the same SVG. `naiad_bg.wasm` with every diagram type (Rust 1.101, wasm-opt 130),
and the time per diagram of the conformance corpus in Node 22:

| build | size | gzip | brotli | time |
| --- | ---: | ---: | ---: | ---: |
| `speed` (default) | 9.4 MiB | 3.4 MiB | 2.4 MiB | about 0.09 ms |
| `size` | 5.6 MiB | 2.3 MiB | 1.7 MiB | about 0.17 ms |

## License

MIT. naiad is a port of Mermaid, Copyright (c) 2014 - 2022 Knut Sveidqvist, used under the
MIT License; `THIRD_PARTY_NOTICES` in the package has the full notices.
