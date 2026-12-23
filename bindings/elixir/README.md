# naiad for Elixir

Render [Mermaid](https://mermaid.js.org) diagrams from Elixir, as SVG, PNG, JPEG or text, without
a browser or Node. This package runs [naiad](https://github.com/benediktziegler/naiad), a Rust
port of **Mermaid 13** that writes the same SVG as `mermaid@13.0.0`, as a precompiled NIF, so you
do not need Rust.

> [!NOTE]
> naiad is still young. Every diagram type Mermaid 13 ships works and is tested against
> Mermaid's own output, but function names and options may change before 1.0, so pin the minor
> version if you depend on them. If a diagram looks different than in Mermaid, please [open an
> issue](https://github.com/benediktziegler/naiad/issues).

## Get started

Add naiad to `mix.exs` and run `mix deps.get`:

```elixir
def deps do
  [{:naiad, "~> 0.2"}]
end
```

```elixir
source = """
flowchart LR
  A[Write] --> B[Render]
"""

{:ok, svg} = Naiad.render(source)
File.write!("diagram.svg", svg)

{:ok, png} = Naiad.render_image(source)
File.write!("diagram.png", png)

{:ok, text} = Naiad.render_ascii(source)
IO.puts(text)
```

`Naiad.render!/2` returns the SVG or raises. Rendering runs on a dirty CPU scheduler, so it does
not block the normal ones.

## Options

Options have the names of Mermaid's config. Pass a keyword list or a map, with atom or string
keys, in snake_case or camelCase:

```elixir
Naiad.render(source, theme: "dark", flowchart: [curve: "linear"])
Naiad.render(source, id: "pets")     # the prefix of element ids inside the SVG
Naiad.render(source, flat: true)     # no CSS variables, for resvg, a native UI, …
```

[Themes](https://benediktziegler.github.io/naiad/features/themes/),
[icons](https://benediktziegler.github.io/naiad/features/icons/),
[security](https://benediktziegler.github.io/naiad/features/security/) and
[limits](https://benediktziegler.github.io/naiad/features/limits/) have their own guides. In
`:limits`, `nil` means no limit. The default limit on the source is 50,000 characters. The
`Naiad` module docs list every option.

## Images

`render_image` returns a PNG, or a JPEG with `:jpeg`:

```elixir
{:ok, png} = Naiad.render_image(source, :png, raster: [scale: 2, background: "transparent"])
{:ok, jpeg} = Naiad.render_image(source, :jpeg, raster: [width: 1200, quality: 85])
```

Text is drawn with the built-in Liberation Sans, which has Arial's metrics.
`fonts: [File.read!("font.ttf")]` adds other fonts. See
[images](https://benediktziegler.github.io/naiad/features/images/).

## Text output

`render_ascii` draws flowcharts, sequence, ER, requirement, block, C4, use case, agentflow,
swimlane, packet, railroad, tree view, kanban, Ishikawa, info, JSON and YAML diagrams as text.
Other types return an `:unsupported_format` error.

```elixir
Naiad.render_ascii(source, ascii: [charset: :ascii, max_width: 80])
```

See [text output](https://benediktziegler.github.io/naiad/features/text-output/).

## Errors and warnings

Failures come back as `{:error, %Naiad.Error{}}`:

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
`:unsupported_format`, `:invalid_options` or `:internal`. Ranges are UTF-8 byte offsets.

To see warnings too, such as refused links or ignored config, use `render_with_warnings`:

```elixir
{:ok, svg, warnings} = Naiad.render_with_warnings(source)
```

`Naiad.detect(source)` returns the diagram type (`:pie`, `:flowchart`, …) or `nil`.

## Precompiled NIFs

The package downloads a precompiled NIF for your platform from the matching GitHub release,
using [rustler_precompiled](https://hex.pm/packages/rustler_precompiled), for Linux (glibc
and musl; x86_64, aarch64, armv7, riscv64), macOS (x86_64, aarch64) and Windows (MSVC and
GNU, x86_64). These match the targets [Burrito](https://github.com/burrito-elixir/burrito)
builds for.

To build the NIF from source instead, depend on a checkout of the naiad repository, since the
NIF uses the naiad crates by path: `{:naiad, path: "../naiad/bindings/elixir"}` plus
`{:rustler, ">= 0.37.0"}`, and set `NAIAD_BUILD=1`. It needs Rust 1.91 or later and a C compiler.

## Development

```sh
cd bindings/elixir
mix deps.get
mix test          # builds the NIF from source and runs the tests, including the conformance corpus
```

## License

MIT. naiad is a port of Mermaid, Copyright (c) 2014 - 2022 Knut Sveidqvist, used under the
MIT License; `THIRD_PARTY_NOTICES` has the full notices.
