# AGENTS.md

How to work in this repository. Read this before changing code; keep it current when a
convention changes (the PR that changes the convention updates this file).

naiad is a Rust port of **Mermaid v13** (`mermaid@13.0.0`, pinned in `conformance/UPSTREAM_VERSION`). The goal is
**byte-identical SVG** to the pinned upstream release, for every diagram type upstream ships
(pie, flowchart, sequence, class, state, er, journey, timeline, quadrant, info, packet, sankey,
cynefin, radar, mindmap, treemap, kanban, gitGraph, xychart, venn, gantt, wardley, ishikawa, eventmodeling, treeView, architecture, requirement, railroad, block, c4, usecase, agentflow, json, swimlane and zenuml), exposed through
a Rust facade, a CLI, and Python, WebAssembly, Elixir and C bindings.

## Ground rules

- **Port, don't invent.** Every behaviour comes from the upstream `dist` JavaScript, which is
  unminified and commented. Get it with
  `npm pack @mermaid-js/core@13.0.0 @mermaid-js/shared @mermaid-js/diagram-<name>`
  at the versions `conformance/tools/package-lock.json` pins (or from `conformance/tools/node_modules/@mermaid-js/` after `npm ci` there) and port it
  file by file. Upstream findings worth keeping go into `docs/upstream-notes.md`.
- **Upstream output is the spec.** When naiad and upstream differ, naiad is wrong, even when
  upstream looks odd (number rounding, attribute order, whitespace). Never "fix" a golden by
  hand; regenerate it.
- **License attribution.** Upstream is MIT. Every ported file starts with a header naming its
  upstream source and copyright, for example:
  ```rust
  // Ported from @mermaid-js/diagram-pie 13.0.0, `src/parser.ts`.
  // Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
  ```
  Code that upstream took from Pele also names Pele (see `crates/naiad-core/src/svg/escape.rs`).
  New third-party sources go into `THIRD_PARTY_NOTICES`. Each crate's doc comment repeats the
  Mermaid notice.
- **No panics on input.** Nothing reachable from a diagram source or from options may panic,
  loop for long, or allocate without bound. Report problems as `Diagnostic`s. Port upstream's
  limits (the `NODE_LIMIT`, `EDGE_LIMIT` and `DEPTH_LIMIT` diagnostics, set in each parser's
  `ParseOptions`) and stop doing work once one fires.
  Python turns a panic into `PanicException` (not an `Exception`) and WASM into a trap.
- **Deterministic.** No global state, no threads, no clocks, no randomness, no iteration over a
  `HashMap` into output. Text is measured with `TableMeasurer` (embedded font width tables).
  The one place with threads is the CLI's `naiad check`, which checks independent files on
  them and prints in input order; a render itself never uses threads. The one thing kept
  between renders is the theme's resolved values without `themeVariables`
  (`Resolver::kept` in `naiad_core::theme`, per thread and bounded), which depend only on
  the theme and the diagram type.
- **Pure core.** No DOM, no I/O in library crates. `unsafe` is forbidden outside
  `bindings/ffi` (workspace lint).

## Layout of the repository

```
crates/
  naiad-core/        @mermaid-js/core: preprocess, parser_kit, yaml, layout (layered + compound),
                     text (measurer, labels), svg (writer, escape, url, style), theme, jsnum
  naiad-<diagram>/   one crate per upstream diagram plugin (@mermaid-js/diagram-<diagram>)
  naiad-raster/      PNG and JPEG output (naiad's own, not a port): substitutes the SVG's
                     CSS variables and draws it with resvg, with embedded Liberation Sans
  naiad/             facade: Options, detect(), render(), render_with_warnings(),
                     render_ascii(), render_image(); one cargo feature per diagram, plus
                     `raster`
bindings/
  cli/               `naiad` command line (clap): a library the binary and the Python package run;
                     `naiad check` (diagrams in Mermaid and documentation files, with a
                     cache) and `naiad lsp` (diagnostics, completion, hover, highlighting)
  python/            PyO3 abi3 + maturin, PyPI `pynaiad`, import `naiad`
  wasm/              wasm-bindgen + wasm-pack, npm `@naiad-rs/web`
  elixir/            Rustler NIF (own cargo workspace in native/naiad_nif) + rustler_precompiled, Hex `naiad`
  ffi/               C ABI, cbindgen header in include/naiad.h (checked in CI)
conformance/         upstream fixtures and the Node tools that regenerate them (see below)
bench/               render benchmarks against mermaid and other renderers; bench/rust is its
                     own cargo workspace (bench/run.sh, results in docs/benchmarks.md)
docs/upstream-notes.md   what we learned reading upstream
docs/releasing.md        how to release (merging a `cz bump` commit publishes it; one version for
                         every package: scripts/version.sh)
zensical.toml            the documentation site: scripts/docs-site.py makes its pages from the
                         READMEs and docs/ (a new page needs an entry in its FILES and in
                         zensical.toml's nav); scripts/docs.sh builds it in a uv venv (docs/uv.lock),
                         .github/workflows/docs.yml publishes it to Pages
examples/            example diagrams rendered into docs/gallery.md (examples/generate.sh)
fuzz/                cargo-fuzz targets (own cargo workspace, nightly), run with scripts/fuzz.sh
```

Pipeline, as upstream: `preprocess` (front matter, directives) → the diagram's lexer and
recursive-descent parser (built on `parser_kit`) → model → layout (core's layered layout for
graphs, custom for pie and sequence) → SVG via the typed writer in `naiad_core::svg`.

All positions in Rust are **UTF-8 byte offsets** into the original source
(`naiad_core::Range`). Upstream works in UTF-16 units; `naiad_core::parser_kit::Utf16`
converts when comparing with upstream fixtures. Bindings hand out offsets that index their
language's strings: code points in Python, UTF-16 units in JavaScript (both through
`naiad::convert_result_ranges`), bytes in C and Elixir.

Detection is the facade's job: `crates/naiad/src/detect.rs` ports upstream's detector table
(`naiad::DIAGRAMS`, v12 order, quirks included) and decides the type for `detect` and
`render`. Types without a renderer in this build fail with `UnsupportedDiagram`.

## Adding a diagram type

Do the diagrams one PR each. Use `naiad-pie` (small) and `naiad-sequence` or
`naiad-flowchart` (graph layout, config) as templates.

1. **Read upstream.** Unpack `@mermaid-js/diagram-<name>@13.0.0`; note the plugin's
   `{ id, detector, parse, layout, render, configDefaults }` and add findings to
   `docs/upstream-notes.md`.
2. **Crate** `crates/naiad-<name>/` with the workspace `[package]` fields, `[lints] workspace =
   true`, and a dependency on `naiad-core` only (plus `serde`, `serde_json` for reading config leniently,
   and, for experimental diagrams with Mermaid 12's markdown labels, `naiad-marked`). Add it to
   `[workspace.dependencies]` in the root `Cargo.toml`. Keep upstream's module split
   (lexer, tokens, parser, model, layout, render, config). Its `lib.rs` exports, like the
   other diagram crates:
   - `pub const ID: &str` (upstream's plugin id),
   - `detect(src, &Preprocessed)`, `parse(...)`,
   - a `<Name>Config` (serde, `rename_all = "camelCase"`, defaults = upstream's
     `configDefaults`, read leniently as upstream does: `null` means default, out-of-range
     numbers clamped or ignored, never a panic on any finite or non-finite number),
   - the root `<svg>` written with `naiad_core::svg::open_root` (class, roledescription,
     viewBox, `useMaxWidth`, accessible title and desc), as the other diagrams do,
   - `render_svg(src, &config, &dyn Measurer, id) -> Result<String, Error>` (default theme) and
     `render_preprocessed(src, &Preprocessed, &config, &ThemeConfig, &dyn Measurer, id) -> Result<Rendered, Error>`.
     `render_preprocessed` puts `pre.diagnostics` first, fails with `Error::Parse` when any
     diagnostic is an error, then builds the theme with `Theme::with_tables(theme,
     &[&tables::<NAME>], id, &mut diagnostics)` (the plugin's `theme/table.js`, generated into
     `naiad_core::theme::tables` by `theme.mjs`; add the plugin to its `TABLES`) after the
     parse warnings, as upstream warns, and returns the warnings with the SVG. Read colours,
     lengths and numbers from the `Theme`, never hard-coded, so every theme and
     `themeVariables` work. Config lengths that upstream reads with `config-length.js` are
     `naiad_core::config::ConfigLength`, read with `ConfigLengths` in upstream's order.
     The `ThemeConfig` also carries the render's integrator settings: `limits` (resolved
     `naiad_core::limits::Limits`) goes to the parser through `ParseOptions::with_limits`,
     for the limits upstream's plugin hands its parser (`maxEdges`, `maxNodes`, `maxDepth`),
     and to any layout that counts its work (`Theme::limits().max_layout_work`). The facade
     checks the source and output lengths; diagram crates never do.
3. **Facade** (`crates/naiad`): a cargo feature `<name> = ["dep:naiad-<name>"]`, added to
   `default`; a `#[cfg(feature = "<name>")]` field on `Options` (with
   `#[serde(deserialize_with = "null_is_default")]`) and in `Default`; one
   `#[cfg(feature = "<name>")]` arm in `renderer()` keyed by the crate's `ID` (passing
   `&o.theme_config()`), which must
   equal the diagram's id in `DIAGRAMS` (upstream's plugin id: `class`, `quadrantChart`, …);
   and the feature in `enabled()` in `crates/naiad/tests/conformance.rs`. Do not add
   keywords anywhere: `DIAGRAMS` already has every upstream type.
4. **Bindings**: add the `<name>` feature to `bindings/{cli,python,wasm,ffi}/Cargo.toml` and
   `bindings/elixir/native/naiad_nif/Cargo.toml` (forwarding to `naiad/<name>`), and to their
   default feature lists. Document the config section in the WASM TypeScript types
   (`TS_TYPES` in `bindings/wasm/src/lib.rs`) and mention it in the Python and Elixir docs.
   The bindings' "unsupported diagram" tests use a diagram that is not implemented yet; move
   them to another unimplemented type when you implement theirs.
5. **Conformance** (required, see below): corpus cases, configured cases for the config
   keys, parse fixtures if the parser is non-trivial, goldens regenerated with the tools.
6. **Fuzzing**: a fuzz target named as the crate (`fuzz/fuzz_targets/<name>.rs`, one line of
   `naiad_fuzz::diagram_target!`), its `[[bin]]` and dependency in `fuzz/Cargo.toml`, a
   keyword dictionary `fuzz/dict/<name>.dict`, and the config keys in
   `fuzz/dict/options.dict` (steps in `fuzz/README.md`). Run
   `scripts/fuzz.sh -t 600 <name> render` and fix what it finds before the PR merges.
   Experimental diagrams get a target too.
7. **Docs**: the README's list of diagram types, the table in docs/status.md, the workspace list in
   docs/development.md, a couple of `examples/<name>/`
   diagrams rendered with `examples/generate.sh` and added to the gallery, and this file if
   anything about the process changed.

## Experimental diagrams (types naiad draws from Mermaid 12)

Before v13 shipped them, naiad ported the Mermaid 12 types v13 lacked (architecture, block,
c4, …) from **`mermaid@12.3.0`** as experimental crates. There is no v13 output for them, so
the byte-identical rule does not apply. Since `13.0.0-alpha.3`, v13 ships every type in the
detect table (agentflow, architecture, block, c4, eventmodeling, ishikawa, railroad,
requirement, treeView and usecase as new plugins, swimlane as a flowchart with core's
swimlane layout), and every one of them is now ported from v13: no experimental crate is
left, and the `experimental` feature is empty. The rules below stay for a type a later
upstream release drops or a v12-only type naiad takes on; such a crate stays experimental
(`in_mermaid_v13: false`) until it is ported from v13 as a normal diagram (last bullet):

- **Port v12.** The parser, DB and geometry come from v12's `src/diagrams/<name>/` (in
  `conformance/experimental/tools/node_modules/mermaid` after `npm ci`), and the libraries it
  calls (dayjs, d3, …) are ported as far as the diagram uses them, with notices in
  `THIRD_PARTY_NOTICES`. Headers name the v12 file. Where v12 reads the clock or the browser,
  naiad uses fixed values (`REFERENCE_NOW` = 2000-01-01T00:00:00Z, UTC, a width of 1200) and the
  generator freezes v12 to the same.
- **Shared v12 helpers** (cleaning, `sanitizeText`, the HTML label reader `v12::html`, d3
  pieces, and `dagre`, the dagre-d3-es layout v12 draws graph diagrams with) live in
  `naiad_core::v12`; reuse them.
  A layout library that is large and stands on its own gets its own crate, which the
  diagram crate may depend on besides `naiad-core`.
  Diagrams with markdown labels (`marked` and DOMPurify in v12) depend on `naiad-marked`
  rather than porting them again.
- **jison grammars**: do not rewrite the grammar. Dump v12's LALR tables with
  `node conformance/experimental/tools/jison-tables.mjs <chunk name> <crate>/src/tables.rs`
  (for example `swimlanesDiagram`, the chunk the v12 swimlane port used; add the command to the `tables` script in
  `conformance/experimental/tools/package.json` and the file to the fixture paths CI checks),
  drive them with `naiad_core::v12::jison::parse`, and port only the lexer rules and the
  productions' actions (the v12 `naiad-swimlane` crate in git history is the template).
- **Draw in the v13 style**: `naiad_core::svg::open_root`, the theme's aliases, `var(--_ff)`,
  and diagram colours as `--_alias:var(--mermaid-<v12 variable>,<v12 redux-color value>)`.
- **Facade**: a cargo feature `<name>` that is *not* in `default`, listed in the
  `experimental` feature; the same in the five bindings, where the CLI, Python and Elixir
  defaults include `experimental` (WASM and C leave it out to stay small). The detect
  table already has the type (`in_mermaid_v13: false`); where a corpus golden is upstream's
  `UNSUPPORTED_DIAGRAM` for it, the conformance harness accepts naiad's render or parse
  error when the feature is on. Every render warns
  `EXPERIMENTAL_DIAGRAM`. When v13's config schema lacks the diagram's section, add its keys
  to `EXPERIMENTAL_SECTIONS` in `conformance/tools/config.mjs` and rerun it, so front matter
  and `%%{init}%%` can set them.
- **Tests**, all in the crate:
  - `conformance/experimental/cases/<name>/<case>.mmd` (+ `.json` config) are the inputs;
    `conformance/experimental/v12/<name>/<case>.json` is v12's parse model (read from its DB)
    and the geometry of its SVG (in jsdom, measured with v13's table measurer). Regenerate
    with `cd conformance/experimental/tools && npm ci && npm run generate`; the per-diagram
    readers are `tools/models/<name>.mjs` (`model(db)`, and optionally `rendered(db, config)`
    for DB state the renderer sets) and `tools/geometry/<name>.mjs` (`geometry(svg)`, and
    optionally `setup({window, tableMeasurer, FONT})` for polyfills such as `getBBox` and
    `beforeRender()` to reset per-render state).
  - `tests/v12.rs` compares naiad's model and layout with them (numbers with a small
    tolerance; a v12 error must be a naiad error). `NAIAD_EXPERIMENTAL_ROOT=<dir>` points the
    generator and the test at another folder, for fuzzing with generated cases.
  - `tests/snapshots.rs` compares the SVG with `conformance/experimental/snapshots/<name>/`;
    `NAIAD_BLESS=1` rewrites them (review the diff).
  - The facade's robustness test mutates the experimental cases too.
- When Mermaid v13 ships the type, port it from v13 as a normal diagram and drop the
  experimental fixtures.

## Conformance tests (always add them)

Every behaviour change comes with conformance cases. The fixtures are generated by upstream,
never written by hand.

- `conformance/UPSTREAM_VERSION` pins the upstream release, the one place it is pinned
  (`naiad::UPSTREAM_MERMAID_VERSION` must match; a test checks).
- `conformance/corpus/<diagram>/<case>.mmd`: inputs rendered with default options.
- `conformance/configured/<diagram>/<case>.mmd` + `<case>.json`: inputs with render options in
  upstream's config shape (`{"flowchart": {"curve": "linear"}}`), read as `naiad::Options`.
  A config with `iconPacks` (Iconify packs) renders with `@mermaid-js/plugin-icons`
  registered (naiad's built-in icons extension); every other case renders without it
  (Mermaid has no Node entry since 13.0.0-beta.5, so it discovers no plugins there).
- `conformance/corpus/detect/`: cases about detection and front matter rather than one
  diagram (unsupported types, unclosed front matter, YAML errors).
- `conformance/golden/<diagram>/<case>.svg`, or `<case>.error.json` when upstream rejects
  the input: upstream's error `code` (`SYNTAX`, `INTERNAL`, `UNSUPPORTED_DIAGRAM`) and its
  error diagnostic codes. The harness maps `SYNTAX` to `Error::Parse` with the same codes,
  `INTERNAL` to `Error::Internal`, and `UNSUPPORTED_DIAGRAM` to `UnsupportedDiagram` or
  `UnknownDiagram`. Both corpus and configured cases write here. Configured cases must use
  only option keys naiad knows (the harness checks `Options::unknown_keys`).
- `conformance/parse/*.json`, `engine/*.json`, `text/*.json`: upstream's parse models and
  diagnostics, layout engine output and label layout on generated inputs, checked by the
  crates' own tests (`crates/*/tests/`).
- `conformance/theme/engine.json`: what upstream's theme engine resolves for every theme and
  generated `themeVariables`, checked by `naiad-core`'s theme tests. `theme.mjs` also writes
  the theme data itself from upstream's specs (`crates/naiad-core/src/theme/specs.rs`) and
  each diagram plugin's `theme/table.js` (`crates/naiad-core/src/theme/tables.rs`).
- `conformance/config/resolve.json`: what upstream's preprocessor reads from generated front
  matter and `%%{init}%%` directives, and the config it merges from them, checked by
  `naiad-core`'s config tests. `config.mjs` also writes the schema's key tree
  (`crates/naiad-core/src/config/keys.rs`). Corpus cases `source-*` carry config in the
  diagram text.
- Text output: for a diagram with a text form (`ASCII` in `generate.mjs`), every case also
  gets upstream's `renderAscii` output, `<case>.txt` with `<case>.ascii.json` (size and
  warnings) or `<case>.ascii-error.json`, which the harness and the bindings compare.
  `ascii.mjs` writes the measurer's code point tables (`crates/naiad-core/src/ascii/tables.rs`)
  and `conformance/text/cells.json` (grapheme widths and junction merges).
- Highlighting: `monarch.mjs` copies the Monarch grammars of
  `@mermaid-js/language-service-monaco` into `bindings/cli/src/highlight/grammars.json` (the
  semantic tokens of `naiad lsp`) and writes `conformance/highlight/<grammar>.json`: every
  corpus and configured case of a diagram with a grammar, tokenized by Monaco's
  own Monarch lexer, which the CLI's highlighter is checked against.
- Theme cases: `configured/<diagram>/theme-<name>` renders a small diagram in every theme,
  plus `themeVariables` cases. A new diagram adds the same set.
- Regenerate everything with
  ```sh
  cd conformance/tools && npm ci && npm run generate && node engine.mjs && node engine-graph.mjs \
    && node parse.mjs && node text.mjs && node theme.mjs && node config.mjs && node ascii.mjs \
    && node monarch.mjs
  ```
  CI reruns this and fails if the committed fixtures differ, so always commit regenerated
  fixtures. Renders use `deterministic: true`, the render id `naiad` and `now` =
  2000-01-01T00:00:00Z in UTC (`REFERENCE_NOW`, which gantt charts are scheduled at).
- The Rust harness is `crates/naiad/tests/conformance.rs`. `NAIAD_BLESS=1 cargo test -p naiad
  --test conformance` writes `<case>.actual.svg` next to each failing golden for diffing
  (do not commit those).
- Every binding renders all of `conformance/corpus/` (not `configured/`) and compares with the
  goldens, so a new corpus case is automatically tested in Python, WASM, Elixir and C.
- Behaviour upstream does not define (limits, robustness, naiad-only warnings) gets Rust unit
  or integration tests instead of goldens.
  `crates/naiad/tests/robustness.rs` renders deterministic mutants of every corpus input and
  fails on a panic or a slow render; a new corpus case is covered automatically
  (`NAIAD_MUTATIONS=3000 cargo test --release -p naiad --test robustness` for a long run).

## naiad's own layouts

The `pinned` layout (`naiad_core::layout::pinned`) is naiad's own: Mermaid parses the pins
(`A@{ x: 40, y: 120 }`) and the path controls (`e1@{ from: right, via: [[200, 40]] }`,
`shared::path_controls`) but has no layout that reads them, so there are no goldens. Two rules keep
it an extension that breaks nothing:

- **Mermaid must draw the source as if naiad's additions were not there**, byte for byte, and naiad
  must draw that same default unless the diagram asks for more. So a switch never goes into one of
  Mermaid's own keys: an unknown `layout` name makes Mermaid drop a swimlane's lanes, and Mermaid 12
  use another engine. It goes into the front matter's `naiad` block, outside `config`, which every
  Mermaid ignores. Each `conformance/own/<case>.mmd` has a `<case>.plain.mmd` without the additions;
  `npm run generate` fails when Mermaid draws the two differently.
- New syntax or a new layout of naiad's own is a design change: its pull request waits for the
  maintainer's approval, also when CI is green.
- What the layout promises is checked on generated graphs (`crates/naiad-core/tests/pinned.rs`),
  and `conformance/own/<case>.mmd` with its `<case>.svg` are snapshots of naiad's drawings
  (`crates/naiad/tests/own_layouts.rs`; `NAIAD_BLESS=1` rewrites them, review the diff).

It shares the grid engine's router (`layout/grid`), which stays a port: what only `pinned` needs
goes behind `Placing::Pinned` or in a file of its own (`grid/apart.rs`).

## Image output (PNG and JPEG)

`render_image` (facade feature `raster`, in `default`) is naiad's own: Mermaid has no image
output, so there are no goldens and the byte-identical rule does not apply. The facade renders
the SVG with `ThemeConfig::literal` (colour aliases declared as computed values, `auto` drawn
light, no style sheet), and `naiad-raster` substitutes the remaining `var()`, draws with resvg
(no system fonts, no file or network access: `<image>` is skipped with a warning) and encodes.
Keep it that way: a new diagram must not need anything resvg cannot draw from the literal SVG.
`crates/naiad/tests/raster.rs` draws every corpus and configured case and checks options and
pixels; when you change how diagrams paint, compare a few images with Chromium's rendering of
the same SVG. The CLI, Python, Elixir and C bindings always include it; WASM only with its
`raster` feature (`NAIAD_WASM_FEATURES=raster ./build.sh`), to keep the npm package small.

## Fuzzing

`fuzz/` holds coverage-guided fuzz targets (cargo-fuzz, libFuzzer): `render` for the facade
with options (`<options JSON>\0<source>`), `ascii` for text output (same input), `image` for PNG and JPEG output (same input), and one per
diagram crate. The `ascii` seeds are the cases of every diagram with text goldens. They fail on panics,
inputs slower than 10 s, more than 2 GiB of memory, and broken result invariants (diagnostic
ranges outside the source or inside a character; see `naiad_fuzz::check`). Seeds come from
`conformance/`, dictionaries from `fuzz/dict/`.

- `scripts/fuzz.sh` seeds, builds (nightly, debug assertions on) and runs every target for
  60 s; `-t <seconds>` and target names narrow it, `NAIAD_FUZZ_JOBS=<n>` runs targets in
  parallel. Needs `rustup toolchain install nightly` and `cargo install cargo-fuzz`.
- Run the affected targets for ten minutes or more when a PR changes a lexer, a parser, a
  layout or the facade's options. CI's `fuzz` job runs each target for 15 s, four at a
  time; the weekly `Fuzz` workflow (`fuzz.yml`, also started by hand) runs each for 30 s.
- A finding is fixed with a regression case: a conformance case (corpus case or parse fixture)
  when upstream defines the behaviour, a Rust test when it does not. Minimize the input first
  (`cargo +nightly fuzz tmin`, see `fuzz/README.md`).
- The fuzz crate is its own cargo workspace with its own `Cargo.lock`, so `cargo fmt --all`
  and the workspace clippy leave it out; prek and the `fuzz` job check it separately.

## Bindings

All bindings are thin: options go in as the facade's serde JSON form of `naiad::Options`
(camelCase keys, Mermaid's config shape), read with `Options::from_json` /
`from_json_value` so unknown keys become `OPTION_UNKNOWN` warnings, and errors and
diagnostics come out as the serde form of `naiad::Error` (`{"kind": "parse", "diagnostics":
[...]}`). Do not hand-convert fields in a binding; change the Rust type and let serde carry
it. The only per-binding step is the range unit (above).

Each binding has a plain render and a warnings variant (`render_with_warnings`,
`renderWithWarnings`, `naiad_render_with_warnings`; the CLI prints warnings on stderr).
Error kinds are the same everywhere: `parse`, `unknown_diagram`, `unsupported_diagram`,
`internal`, and `invalid_options` for options that do not read.

- Changing the facade's public API (`Options`, `Error`, `Diagnostic`, `detect`, render
  functions) means updating all five bindings, their docs (READMEs, Python docstrings and
  type hints, Elixir `@moduledoc`/`@spec`, the TS types in `TS_TYPES`, the C header via
  cbindgen) and their tests in the same PR.
- The C header is generated: `cd bindings/ffi && cbindgen --config cbindgen.toml --output
  include/naiad.h`; CI fails if it is stale.
- The Elixir NIF is its own cargo workspace with its own `Cargo.lock`; CI runs fmt and clippy
  there separately. It needs Rust 1.91 (Rustler); the main workspace MSRV is 1.88.
- Binding crates are workspace members; the CI wasm job excludes the ones that cannot target
  wasm32.

**Merge when GitHub CI is green.** Every pull request runs `.github/workflows/ci.yml` on Linux,
macOS and Windows; wait for its `CI passed` check before merging. `scripts/ci-jobs.sh` picks
the jobs from the files a change touches (a README needs only lint, a binding its own job,
`crates/` all of them). macOS runners are scarce, so everything that runs there is one job,
`macos`, which starts after lint; add macOS steps to it rather than a new job. Give a new
top-level path a rule in `scripts/ci-jobs.sh`; without one it runs everything. Before pushing,
run `scripts/ci-local.sh $(scripts/ci-jobs.sh origin/main)`, which runs the same jobs on this
machine for the committed changes (without arguments: every job). A job whose toolchain you
cannot install (say Elixir) may be skipped with `NAIAD_SKIP="elixir"`; name the skipped jobs in
the PR. Single jobs: `scripts/ci-local.sh rust lint`. Distribution packages often ship an
Elixir that is too old (mix.exs needs 1.15+, Rustler more); prebuilt OTP 27 and Elixir 1.18
come from
`https://builds.hex.pm/builds/otp/amd64/ubuntu-24.04/` and `https://builds.hex.pm/builds/elixir/`
(set `ELIXIR_ERL_OPTIONS=+fnu` under a non-UTF-8 locale). When the binaryen download for
wasm-opt fails, `NAIAD_WASM_NO_OPT=1` builds the npm package without it. The pieces, by hand:

```sh
cargo test --workspace --all-features && cargo test --workspace --no-default-features
cd bindings/python && maturin develop && pytest
cd bindings/wasm && ./build.sh && node --test
cd bindings/elixir && mix deps.get && mix test
```

## Conventions

- **Commits**: Conventional Commits (`feat(class): ...`, `fix(core): ...`, `docs: ...`,
  `test(...)`, `refactor(...)`, `chore: ...`), enforced by commitizen's commit-msg hook. They
  decide the next release: `cz bump` turns `fix`, `perf` and `refactor` into a patch, `feat`
  into a minor version and, before 1.0, a breaking change (`!` or a `BREAKING CHANGE:` footer)
  into a minor version too, and lists `feat`, `fix`, `refactor` and `perf` commits in
  CHANGELOG.md. Write titles for that changelog.
- **Hooks**: prek (`prek install --install-hooks`), which runs whitespace fixers,
  `cargo fmt --all --check` and `cargo clippy --workspace --all-targets --all-features -- -D
  warnings`. Run `prek run --all-files` before pushing; CI runs it too.
- **Rust**: edition 2024, MSRV 1.88 (let chains are fine), `missing_docs` warns, CI builds with
  `-D warnings`. Every public item has a doc comment. Prefer small modules mirroring upstream's
  files.
- **PRs**: focused, one diagram or one concern each; stacking is fine. Merge once code review
  passes and CI is green. Tell the other threads before changing a shared API (`Options`,
  `Error`, the detect table, the bindings' surface).
- **History is linear.** Never merge `main` into a branch: rebase the branch onto `main`
  (`git fetch origin main && git rebase origin/main`, then `git push --force-with-lease`).
  Merge PRs with "Rebase and merge" (fast-forward), never a merge commit or a squash merge.
- **Clean up a PR's history before it merges.** A PR with many commits gets its history
  rewritten into a short series of conventional commits: squash fix-ups, review follow-ups,
  CI fixes and "address review" commits into the commit they fix (`git rebase -i` with
  `fixup`, or `git reset --soft` and recommit), keep separate commits only for separate
  steps, and make each commit build and pass the tests. Force-push with `--force-with-lease`.
- **Rebase often**: several threads work on the facade and bindings at once. When a PR
  stacked on another one lands, rebase the next PR onto `main` and retarget it.
- **Features**: each diagram is a cargo feature so WASM builds stay small; code in the facade
  and bindings that names a diagram is behind `#[cfg(feature = "...")]`, and CI also tests
  `--no-default-features`.
