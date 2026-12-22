# Development

## Working on naiad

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

To fuzz the parsers and the render pipeline (nightly Rust and `cargo install cargo-fuzz`; see
[fuzz/README.md](../fuzz/README.md)):

```sh
scripts/fuzz.sh -t 600 flowchart   # one target for ten minutes; no names: every target
```

The [documentation site](https://benediktziegler.github.io/naiad/) is built from the
READMEs and `docs/` with [Zensical](https://zensical.org): `scripts/docs-site.py` lists the page
each file goes to, and `.github/workflows/docs.yml` publishes them from `main`. A new page also
needs an entry in the `nav` of `zensical.toml`. `scripts/docs.sh` builds it in a
[uv](https://docs.astral.sh/uv/) venv (`docs/.venv`, Zensical locked in `docs/uv.lock`):

```sh
scripts/docs.sh         # build into site/ (strict: broken links and anchors fail)
scripts/docs.sh serve   # preview at http://localhost:8000
```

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
  naiad-gantt/      gantt charts (@mermaid-js/diagram-gantt)
  naiad-marked/     Mermaid 12's markdown labels (marked's lexer) for experimental diagrams
  naiad-requirement/  requirement diagrams (@mermaid-js/diagram-requirement, as SVG and text)
  naiad-info/       info diagrams (the Mermaid version, as SVG and text)
  naiad-packet/     packet diagrams (@mermaid-js/diagram-packet, as SVG and text)
  naiad-sankey/     sankey diagrams (@mermaid-js/diagram-sankey)
  naiad-cynefin/    Cynefin diagrams (@mermaid-js/diagram-cynefin)
  naiad-radar/      radar charts (@mermaid-js/diagram-radar)
  naiad-mindmap/    mindmaps (@mermaid-js/diagram-mindmap)
  naiad-treemap/    treemaps (@mermaid-js/diagram-treemap)
  naiad-kanban/     kanban boards (@mermaid-js/diagram-kanban, as SVG and text)
  naiad-gitgraph/   git graphs (@mermaid-js/diagram-gitgraph)
  naiad-xychart/    XY charts (@mermaid-js/diagram-xychart)
  naiad-venn/       venn diagrams (@mermaid-js/diagram-venn, with its venn.js port)
  naiad-wardley/    wardley maps (@mermaid-js/diagram-wardley)
  naiad-ishikawa/   Ishikawa (fishbone) diagrams (@mermaid-js/diagram-ishikawa, as SVG and text)
  naiad-eventmodeling/ event models (@mermaid-js/diagram-eventmodeling)
  naiad-treeview/   tree views (@mermaid-js/diagram-treeview, as SVG and text)
  naiad-architecture/ architecture diagrams (@mermaid-js/diagram-architecture)
  naiad-railroad/   railroad diagrams (@mermaid-js/diagram-railroad: IR, EBNF, ABNF and PEG, as SVG and text)
  naiad-block/      block diagrams (@mermaid-js/diagram-block, as SVG and text)
  naiad-c4/         C4 diagrams (@mermaid-js/diagram-c4, as SVG and text)
  naiad-usecase/    use case diagrams (@mermaid-js/diagram-usecase, as SVG and text)
  naiad-agentflow/  agentflow diagrams (@mermaid-js/diagram-agentflow, as SVG and text)
  naiad-json/       JSON diagrams (@mermaid-js/diagram-json, as SVG and text)
  naiad-zenuml/     ZenUML sequence diagrams (@mermaid-js/diagram-zenuml, as SVG)
  naiad-raster/ PNG and JPEG output: draws the SVG with resvg (naiad's own, not a port)
  naiad/        facade: detects the diagram type and renders; one cargo feature per diagram
bindings/
  cli/          the `naiad` command-line tool
  python/       Python bindings (PyO3 + maturin), published to PyPI as `pynaiad`
  wasm/         WebAssembly bindings (wasm-bindgen + wasm-pack), published to npm as `@naiad-rs/web`
  elixir/       Elixir bindings (Rustler NIF + rustler_precompiled), published to Hex as `naiad`
  ffi/          C ABI (cdylib + staticlib) with a cbindgen header
bench/          render benchmarks against mermaid and other renderers (docs/benchmarks.md)
conformance/
  UPSTREAM_VERSION   the one place the upstream Mermaid version is pinned
  corpus/            .mmd inputs, one folder per diagram
  configured/        .mmd inputs with render options in a .json next to each
  golden/            upstream's output for each input (.svg, or .error.json)
  engine/            upstream's layout engine output on generated graphs
  parse/             upstream's parse models and diagnostics on generated sources
  text/              upstream's label layout on hand-written labels
  tools/             Node scripts that regenerate all of the above from the pinned release
  experimental/      the experimental diagrams: cases, Mermaid 12's output for them (v12/),
                     naiad's SVG snapshots, and the tools that run Mermaid 12
fuzz/            coverage-guided fuzz targets (cargo-fuzz), one per diagram plus the facade,
                 text and image output
```

Text is measured with advance-width tables embedded in the crate, as upstream does in Node and
with `deterministic: true`, so output is the same on every platform.
