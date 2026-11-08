# Notes on upstream Mermaid v13

Read from the npm tarballs of `mermaid`, `@mermaid-js/core`, `@mermaid-js/diagram-flowchart`
and `@mermaid-js/diagram-pie` at `13.0.0-alpha.1` (2026-11-08). The `dist` JavaScript is
unminified, with comments, so it ports well.

## Pipeline

`preprocess` (front matter, directives) → the diagram's lexer and recursive-descent parser
(built on `parser-kit`) → layout → the typed SVG writer. Each diagram plugin is
`{ id, detector, parse, labels, layout, render, configDefaults }`. Pie uses its own layout
(`layoutKind: 'custom'`); graph diagrams use core's layered layout.

## Layout

Not a dagre port. `@mermaid-js/core/layout` is a layered (Sugiyama-style) layout **ported from
Pele** (https://github.com/obsidianmd/pele, commit 3a2f075, MIT, by kepano): `layered.ts`
(~2.6k lines: ranking, crossing reduction, track assignment, straightening),
`compound.ts` (~1.2k lines: subgraphs, ports) and `index.ts`. The header comment of `layered.ts`
lists the edge-routing aims in priority order. Spacing defaults are v12's (node 50, rank 50,
edge 20, padding 8).

## Text measurement

Core never touches a canvas: it measures through an injected `Measurer` (`width`, `metrics`).

- `tableMeasurer` (the Node default, and what `deterministic: true` selects) sums advance
  widths from generated tables for Trebuchet MS, Verdana and Arial, regular and bold, ASCII and
  Latin-1 only. Unknown families fall back to Arial; other characters count as the mean
  lower-case advance, or one em for CJK and emoji. naiad ports this as `TableMeasurer`, which
  is why output matches upstream byte for byte on every platform.
- `canvasMeasurer` (in `mermaid`, browser only) uses `measureText`.
- Labels are laid out by `text/label.ts` (based on Pele): `<br>` and newlines, an HTML
  subset, character references, markdown strings, greedy wrapping and inline boxes.

## Theme

The default theme is `redux-color`, with font `"Recursive Variable", arial, sans-serif`
(measured as Arial). Colours are drawn as short aliases (`var(--_pi1)`) that the root `<svg>`
declares as `--_pi1:var(--mermaid-pie1,#f4a8ff)`, so pages can restyle diagrams with
`--mermaid-*` CSS variables. Nine themes ship: base, dark, default, forest, neutral, neo,
neo-dark, redux(-color) and redux-dark(-color).

## Other findings

- `mermaid`'s README says flowchart is the only diagram with a v13 renderer, but pie renders
  in `13.0.0-alpha.1` too.
- Third-party code in core: Pele (layout, labels, escaping, YAML), @braintree/sanitize-url
  (URL sanitising) and mermaid-ascii (the ASCII canvas). All MIT.
- Output numbers are rounded to two decimals (`svg/escape.ts` `num`).
