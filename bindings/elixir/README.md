# naiad for Elixir

Render [Mermaid](https://mermaid.js.org) diagrams to SVG from Elixir, without a browser,
Node or a DOM. This package wraps [naiad](https://github.com/benediktziegler/naiad), a Rust
port of **Mermaid v13** that aims for byte-identical SVG output, as a NIF.

> [!WARNING]
> Early days. Every diagram type Mermaid 13 ships renders as `mermaid@13.0.0` draws it: pie charts, flowcharts, sequence, class, state and ER diagrams, user journeys, timelines, quadrant charts, info, packet, sankey and Cynefin diagrams, radar charts, mindmaps, treemaps, kanban boards, git graphs, XY charts, venn diagrams, gantt charts, wardley maps, Ishikawa diagrams, event models, tree views, architecture, requirement, railroad, block, C4 (both notations), use case, agentflow, JSON and YAML, swimlane and ZenUML diagrams.
>
> The package also draws the types Mermaid v13 does not have yet (swimlane diagrams), ported from Mermaid 12 as [experimental](https://github.com/benediktziegler/naiad#experimental-diagrams). Their output may change; every render of one warns with `EXPERIMENTAL_DIAGRAM`.

```elixir
def deps do
  [{:naiad, "~> 0.1"}]
end
```

```elixir
{:ok, svg} = Naiad.render(~s(pie title Pets\n  "Dogs" : 386\n  "Cats" : 85))
svg = Naiad.render!(source, id: "pets", pie: [legend_position: :bottom])

{:ok, svg, warnings} = Naiad.render_with_warnings(source)   # refused links, ignored config, …

{:ok, text} = Naiad.render_ascii(source)                     # a flowchart drawn as text
{:ok, text} = Naiad.render_ascii(source, ascii: [charset: :ascii, max_width: 80])

{:ok, png} = Naiad.render_image(source)                      # a PNG binary
{:ok, jpeg} = Naiad.render_image(source, :jpeg, raster: [scale: 2, quality: 85])

Naiad.detect(source)               # :pie, :flowchart, :gantt, … or nil
Naiad.upstream_mermaid_version()   # "13.0.0"
```

Options follow naiad's JSON options, which follow Mermaid's config. Pass a keyword list or a
map; keys may be atoms or strings, in snake_case or camelCase. `:id` is the render id, the
prefix of element ids inside the SVG. `:raster` sets the images of `render_image/3`:
`scale` (default 1), `width` (pixels), `background` (a CSS colour, default `"white"`) and
`quality` (JPEG, 1 to 100); `fonts: [File.read!("font.ttf")]` adds fonts to the built-in
Liberation Sans. `:limits` (`max_source_length`, default 50,000 UTF-16 code units of
source, `max_edges`, `max_nodes`, `max_depth`, `max_output_length`, `max_layout_work`) and
Mermaid 12's `:max_text_size` and `:max_edges` bound a render as in Mermaid v13; `nil` is no
limit, and a breach is a `:parse` error with `"SOURCE_LIMIT"`, `"EDGE_LIMIT"`, …
`:security_level` (`"strict"`, the default, or `"stricter"`) and `:link_schemes` decide which links are kept.
`:icon_packs` (a list of `%{name: …, icons: …}`, `icons` a pack's Iconify JSON, its keys kept as
written) turns on Mermaid's icons extension: icons in labels (`fa:fa-car`) and icon shapes draw
the packs' glyphs.

Failures come back as `{:error, %Naiad.Error{}}` (or are raised by `render!/2`):

```elixir
case Naiad.render(~s(pie\n"a" : -1)) do
  {:ok, svg} -> svg
  {:error, %Naiad.Error{kind: :parse, diagnostics: diagnostics}} ->
    for %{code: code, message: message, range: {start, stop}} <- diagnostics do
      IO.puts("#{code} at bytes #{start}..#{stop}: #{message}")
    end
end
```

`kind` is `:parse`, `:unknown_diagram`, `:unsupported_diagram` (see `diagram`),
`:unsupported_format` (no text form, from `render_ascii/2`), `:invalid_options` or
`:internal`. Ranges are UTF-8 byte offsets.

Rendering runs on a dirty CPU scheduler, so it does not block the normal schedulers.

## Precompiled NIFs

The package downloads a precompiled NIF for your platform from the matching GitHub release,
using [rustler_precompiled](https://hex.pm/packages/rustler_precompiled), for Linux (glibc
and musl; x86_64, aarch64, armv7, riscv64), macOS (x86_64, aarch64) and Windows (MSVC and
GNU, x86_64). These match the targets [Burrito](https://github.com/burrito-elixir/burrito)
builds for.

To build the NIF from source instead, depend on a checkout of the naiad repository, since the
NIF uses the naiad crates by path: `{:naiad, path: "../naiad/bindings/elixir"}` plus
`{:rustler, ">= 0.37.0"}`, and set `NAIAD_BUILD=1`. It needs Rust 1.91 or later.

## Development

```sh
cd bindings/elixir
mix deps.get
mix test          # builds the NIF from source and runs the tests, including the conformance corpus
```

## License

MIT. naiad is a port of Mermaid, Copyright (c) 2014 - 2022 Knut Sveidqvist, used under the
MIT License; `THIRD_PARTY_NOTICES` has the full notices.
