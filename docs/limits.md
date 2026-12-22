# Limits

As in Mermaid v13, the integrator (never the diagram text) bounds what a render may cost. The
root option `limits` takes `maxSourceLength` (default 50,000: the diagram text, in UTF-16 code
units, checked before anything else), `maxEdges` (5,000), `maxNodes` (10,000), `maxDepth`
(100), `maxOutputLength` (4,000,000: the SVG or text drawing, in UTF-16 code units) and
`maxLayoutWork` (1,500,000 steps, where a layout counts its work: gantt schedules, C4
routing, and the route search of text output, which past it keeps the remaining lines'
first routes and warns `ASCII_ROUTE`). Mermaid v12's root `maxTextSize` and `maxEdges` still set `maxSourceLength` and
`maxEdges` unless `limits` sets them. A breach fails the render with a parse error carrying
`SOURCE_LIMIT`, `EDGE_LIMIT`, `NODE_LIMIT`, `DEPTH_LIMIT`, `OUTPUT_LIMIT` or `LAYOUT_LIMIT`.

Values are non-negative numbers. Mermaid takes `Infinity` for no limit; JSON has none, so in
naiad's JSON options `null` means no limit (JavaScript callers of the WebAssembly package may
pass `Infinity`, Python callers `math.inf`). Any other value fails as invalid options, as
Mermaid throws a `TypeError`.

```sh
naiad render big.mmd --options '{"limits":{"maxSourceLength":200000,"maxEdges":null}}'
naiad render big.mmd --options @options.json   # or read the options from a file
```
