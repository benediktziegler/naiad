# Fuzzing

Coverage-guided fuzzing of naiad with [cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz)
(libFuzzer). It complements `crates/naiad/tests/robustness.rs`, which renders fixed mutants of
the corpus on every test run: the fuzzer follows code coverage, so it reaches states those
mutants do not.

Every target fails on a panic, on an input that takes more than 10 s, on more than 2 GiB of
memory, and on a render result that breaks what the bindings rely on (`naiad_fuzz::check`):
diagnostic ranges outside the source or inside a character, an error diagnostic in a
successful render, a parse error without one.

## Targets

| Target | What it runs | Input |
| --- | --- | --- |
| `render` | the facade as the bindings call it: `Options::from_json`, `detect`, `render_with_warnings`, range conversion to UTF-16 and code points | `<options JSON>\0<source>`, or a source alone |
| `ascii` | text output as the bindings call it: `render_ascii_with_warnings` with options, and range conversion | as `render` |
| `<name>` (`pie`, `flowchart`, `sequence`, `class`, `state`, `er`, `journey`, `timeline`, `quadrant`, `info`, `packet`, `sankey`, `cynefin`, `radar`, `mindmap`, `treemap`, `kanban`, `gitgraph`, `xychart`, `venn`, `gantt`, `wardley`, `ishikawa`, `eventmodeling`, `treeview`, `architecture`, `requirement`, `railroad`, `block`, `c4`, `usecase`, `agentflow`, `json`, and `swimlane`, a flowchart on the swimlane layout) | the crate `naiad-<name>`'s `render_preprocessed` with its default config and theme, without detection: lexer, parser, layout and renderer | a source |
| `marked` | Mermaid 12's markdown labels: `naiad_marked`'s lexer, `to_html` with a small budget, and its label HTML pipeline (`html::purify`, `replace_icons`, `to_label`) | markdown text |
| `docs` | `naiad check` and `naiad lsp` on documentation files: Mermaid blocks extracted from Markdown, reStructuredText, AsciiDoc and Org, checked as `naiad check` does, and the document highlighted with every Monarch grammar (`naiad_cli::fuzzing`) | a document |
| `image` | PNG and JPEG output: `render_image_with_warnings` with options (the scale pinned to 0.25 so each input stays fast), the format picked by the input's length | as `render` |

Each target's seed corpus comes from `conformance/`: the corpus, configured and experimental
cases (for `render` and `image`, every diagram's, with the configured cases' options in front), and for a
diagram target the sources of `conformance/parse/<name>.json`. `render` is built with the
`experimental` feature, so it reaches the experimental diagrams too. Its dictionary is `dict/core.dict`
plus `dict/<name>.dict` (`render` and `image` use all of them and `dict/options.dict`; `ascii` uses those of
the diagrams with text output, the options' and `dict/ascii.dict`). `ascii`'s seeds are the
cases of every diagram with text goldens (`conformance/golden/<name>/*.txt`). `docs`' seeds are the
corpus cases inside a Markdown fence, an RST directive, an AsciiDoc block and an Org block;
its dictionary is `dict/docs.dict`.

## Running

Needs a nightly toolchain, cargo-fuzz, jq and a C++ compiler:

```sh
rustup toolchain install nightly --profile minimal
cargo install cargo-fuzz
```

Then, from the repository root:

```sh
scripts/fuzz.sh                      # every target for 60 s
scripts/fuzz.sh -t 600 flowchart er  # some targets for 10 minutes each
NAIAD_FUZZ_JOBS=4 scripts/fuzz.sh    # four targets at a time
```

The script seeds `fuzz/corpus/<target>/` (kept between runs, not committed), builds with debug
assertions (so integer overflow panics, as in the tests), and prints one line per target. A
failing input lands in `fuzz/artifacts/<target>/`, the log in `fuzz/target/logs/<target>.log`.
To reproduce and shrink one:

```sh
cd fuzz
cargo +nightly fuzz run -a er artifacts/er/crash-<hash>    # rerun it
cargo +nightly fuzz tmin -a er artifacts/er/crash-<hash>   # minimize it
```

Fix the bug, then add the minimized input as a conformance case (a corpus case when upstream
renders or rejects it, a parse fixture in `conformance/tools/parse.mjs` when the finding is in
the parse model or its diagnostics) or, when upstream defines no behaviour, a Rust test.

## Adding a diagram

Targets are named as the crate (`naiad-<name>`) and its conformance directories
(`conformance/corpus/<name>/`, `conformance/experimental/cases/<name>/`, matched ignoring
case), so that the seeds are found: `quadrant`, not `quadrantChart`; `gitgraph` finds
`gitGraph/`.

1. Add the diagram crate to `[dependencies]` in `fuzz/Cargo.toml` and a `[[bin]]` named
   `<name>`.
2. Add `fuzz_targets/<name>.rs`:
   ```rust
   //! The <name> diagram: lexer, parser, layout and renderer (see `naiad_fuzz::diagram_target`).
   #![no_main]

   naiad_fuzz::diagram_target!(naiad_<name>);
   ```
3. Add `dict/<name>.dict` with the diagram's keywords, arrows and punctuation (one quoted token
   per line, bytes outside printable ASCII as `\xNN`), and its config keys to
   `dict/options.dict`.
4. Run `scripts/fuzz.sh -t 600 <name> render` and fix what it finds.
