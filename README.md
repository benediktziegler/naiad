# naiad

Render [Mermaid](https://mermaid.js.org) diagrams in pure Rust: no browser, no DOM, no
JavaScript. naiad is a port of **Mermaid v13** (currently `13.0.0-alpha.1`), aiming for
byte-identical SVG output, for use from Rust backends, the browser (WebAssembly), the terminal
and native code, with Python and Elixir bindings planned.

> [!WARNING]
> Early days. Only pie charts render so far, and Mermaid v13 itself is an alpha.

```rust
let svg = naiad::render(
    "pie title Pets\n  \"Dogs\" : 386\n  \"Cats\" : 85\n  \"Rats\" : 15",
    &naiad::Options::default(),
)?;
```

## Status

| Diagram    | Status                                                 |
| ---------- | ------------------------------------------------------ |
| pie        | Renders; matches upstream byte for byte on the corpus  |
| flowchart, sequence, class, state, er, journey, timeline, quadrant | Not started |

Not ported yet in the core: config from front matter and `%%{init}%%` directives, themes other
than the default `redux-color`, markdown labels and label wrapping, the layered layout and the
ASCII renderer. Each ported file's header lists what it leaves out.

## Workspace

```
crates/
  naiad-core/   preprocess, text measurement, SVG writer, theme (@mermaid-js/core)
  naiad-pie/    pie charts (@mermaid-js/diagram-pie)
  naiad/        facade: detects the diagram type and renders; one cargo feature per diagram
conformance/
  UPSTREAM_VERSION   the one place the upstream Mermaid version is pinned
  corpus/            .mmd inputs, one folder per diagram
  golden/            upstream's output for each input (.svg, or .error.json)
  tools/             Node script that regenerates the goldens from the pinned release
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
