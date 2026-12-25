# naiad

Render [Mermaid](https://mermaid.js.org) diagrams without a browser or JavaScript.

naiad is a Rust port of **Mermaid 13**. For the same diagram it writes the same SVG as
`mermaid@13.0.0`, byte for byte, and it can also draw PNG and JPEG images and plain text. Use
it from Rust, Python, JavaScript (WebAssembly), Elixir, C or the command line.

<img src="examples/flowchart/decision.png" alt="A flowchart with a decision and a loop, drawn by naiad" width="320">

[Documentation](https://benediktziegler.github.io/naiad/) · [Gallery](docs/gallery.md) · [Changelog](CHANGELOG.md)

> [!NOTE]
> naiad is still young. Every diagram type Mermaid 13 ships works and is tested against
> Mermaid's own output, but function names and options may change before 1.0. If a diagram
> looks different than in Mermaid, please [open an issue](https://github.com/benediktziegler/naiad/issues).

## Get started

Pick your language. Each example draws this small flowchart:

```mermaid
flowchart LR
  A[Write] --> B[Render]
```

### Command line

```sh
uv tool install pynaiad      # or: pipx install pynaiad, or: cargo install naiad-cli
```

```sh
echo 'flowchart LR
  A[Write] --> B[Render]' > diagram.mmd

naiad render diagram.mmd -o diagram.svg    # or diagram.png, diagram.jpg
naiad render diagram.mmd -f ascii          # as text in the terminal
```

`naiad check docs` finds broken diagrams in your Markdown and other documentation files, and
`naiad lsp` does the same in your editor. More: [command line](docs/command-line.md),
[checking diagrams](docs/checking.md).

### Rust

```sh
cargo add naiad
```

```rust
fn main() -> Result<(), naiad::Error> {
    let source = "flowchart LR\n  A[Write] --> B[Render]";
    let svg = naiad::render(source, &naiad::Options::default())?;
    println!("{svg}");
    Ok(())
}
```

More: [docs.rs/naiad](https://docs.rs/naiad).

### Python

```sh
pip install pynaiad          # imported as `naiad`
```

```python
import naiad

svg = naiad.render("flowchart LR\n  A[Write] --> B[Render]")
```

More: [Python guide](bindings/python/README.md).

### JavaScript

```sh
npm install @naiad-rs/web
```

```js
import init, { render } from "@naiad-rs/web";

await init(); // loads the WebAssembly; does nothing in Node
const svg = render("flowchart LR\n  A[Write] --> B[Render]");
```

More: [JavaScript guide](bindings/wasm/README.md).

### Elixir

```elixir
# mix.exs
{:naiad, "~> 0.2"}
```

```elixir
{:ok, svg} = Naiad.render("flowchart LR\n  A[Write] --> B[Render]")
```

More: [Elixir guide](bindings/elixir/README.md).

### C

Download the library and header from a
[GitHub release](https://github.com/benediktziegler/naiad/releases).

```c
#include <stdio.h>
#include "naiad.h"

int main(void) {
    char *out = NULL;
    int code = naiad_render("flowchart LR\n  A[Write] --> B[Render]", NULL, &out);
    fputs(out, code == NAIAD_OK ? stdout : stderr);   /* the SVG, or the error as JSON */
    naiad_string_free(out);
    return code;
}
```

More: [C guide](bindings/ffi/README.md).

## What it can draw

Flowcharts, sequence, class, state, entity relationship, requirement, block, architecture, C4,
use case, ZenUML, swimlane and agentflow diagrams, gantt charts, timelines, user journeys,
kanban boards, git graphs, pie, quadrant, radar and XY charts, mindmaps, treemaps, tree views,
sankey, venn, Ishikawa, Cynefin, packet, railroad, JSON, YAML and info diagrams, event models
and Wardley maps.

That is every type Mermaid 13.0.0 ships. The [gallery](docs/gallery.md) shows them with their
source, and [diagram types](docs/status.md) lists how each one is tested.

## Options

Options have the names and shape of Mermaid's config, in every language. A diagram can also
carry them itself, in its front matter:

```
---
config:
  theme: forest
---
flowchart LR
  A[Write] --> B[Render]
```

| Guide | |
| --- | --- |
| [Themes](docs/themes.md) | Mermaid's themes, and your own colours |
| [Images](docs/images.md) | PNG and JPEG, and SVG for renderers without CSS variables |
| [Text output](docs/text-output.md) | diagrams as Unicode or ASCII text |
| [Config in the diagram](docs/config.md) | front matter and `%%{init}%%` |
| [Layouts](docs/layouts.md) | how boxes are placed, and placing them yourself by row and column or at exact positions |
| [Icons](docs/icons.md) | icon packs in labels and shapes |
| [Security](docs/security.md) and [limits](docs/limits.md) | which links are allowed, and how large a diagram may be |

## How it compares to Mermaid

Mermaid needs a JavaScript engine, and up to version 12 a browser, to draw a diagram. naiad is
a native library, so it fits in a server, a build step or an editor. A small diagram takes about
50 µs; [benchmarks](docs/benchmarks.md) compares it with Mermaid and other Rust renderers.

naiad was translated from Mermaid's TypeScript with the help of AI coding assistants, file by
file. A [conformance suite](conformance) of outputs made by Mermaid itself checks every diagram
type on each change.

## Contributing

`cargo test` runs the unit tests and the conformance suite. The
[development guide](docs/development.md) covers the rest of the setup and the layout of the
repository.

## Thanks

naiad would not exist without the work of the Mermaid team and its contributors: Knut
Sveidqvist, who created Mermaid, and everyone who has built, maintained and documented it
since. Mermaid 13's deterministic text measurement and its split into small diagram packages
are what made a faithful port possible. Thanks also to kepano and the Pele contributors, whose
layout and text code Mermaid 13 builds on.

naiad is an independent project, not affiliated with or endorsed by the Mermaid project.
Please report naiad bugs here, not upstream.

## License and attribution

naiad is under the [MIT License](LICENSE).

naiad is a port of [Mermaid](https://github.com/mermaid-js/mermaid-v13), Copyright (c) 2014 -
2022 Knut Sveidqvist, used under the MIT License. Parts of Mermaid v13's core, and naiad's ports
of them, are based on [Pele](https://github.com/obsidianmd/pele), Copyright (c) 2026 kepano,
also under the MIT License. [THIRD_PARTY_NOTICES](THIRD_PARTY_NOTICES) has the full notices and
lists which files they cover; each ported source file names its upstream file in its header.
The image output embeds the Liberation Sans fonts, under the SIL Open Font License 1.1
([crates/naiad-raster/fonts/OFL.txt](crates/naiad-raster/fonts/OFL.txt)).
