# Benchmarks

How long naiad takes to render a Mermaid diagram to SVG, next to the other renderers that read
Mermaid source. These benchmarks measure speed only: they do not compare what the SVGs look
like. naiad's output is byte-identical to mermaid 13's (see the conformance tests); the other
renderers draw their own layouts.

## What is measured

| renderer | version | how it runs here |
| --- | --- | --- |
| naiad (Rust) | this repo | `naiad::render` in-process, release build with LTO |
| naiad (WASM, Node) | this repo | `@naiad/web` (`bindings/wasm`) in Node 22, built without wasm-opt |
| naiad (Python) | this repo | `naiad.render` (`bindings/python`, release build) in CPython, timed with `perf_counter_ns` |
| naiad (Elixir) | this repo | `Naiad.render/2` (`bindings/elixir`, NIF built with `MIX_ENV=prod`) on OTP 27 |
| mermaid 13 | 13.0.0-alpha.1 | `mermaid.render` in Node, DOM-free, `deterministic: true` (the font tables naiad uses) |
| mermaid 12 | 12.3.0 | `mermaid.render` inside headless Chromium (it needs a DOM), timed in the page, `maxEdges` raised to mermaid 13's 5000 |
| [mermaid-rs-renderer](https://crates.io/crates/mermaid-rs-renderer) | 0.3.1 | `mermaid_rs_renderer::render` in-process |
| [merman](https://crates.io/crates/merman) | 0.10.0-alpha.2 | `Renderer::render` to SVG in-process, default features |

Only renderers that take Mermaid source are included. The in-process numbers leave out
process and browser start-up; the last table shows one-shot command-line renders, start-up
included (naiad's CLI, `mmdr`, `merman`, and `mmdc` from @mermaid-js/mermaid-cli 12.2.0, which
drives mermaid 12 in headless Chrome).

Inputs (`bench/cases.mjs`):

- **Corpus**: every input in `conformance/corpus/` that upstream renders without an error,
  grouped by diagram type. They are small feature tests (a few lines each).
- **Generated**: flowcharts, sequence diagrams, class, state and ER diagrams with 10, 50, 200
  and 500 nodes (messages, classes, states, entities), generated deterministically.

Each renderer renders each input once (to check it renders, and to warm up), then again and
again for 300 ms and at least 5 times; the time reported is the median render. A renderer that
fails an input (an error or a panic) is not timed on it. Rendering is single-threaded
everywhere.

## Summary

- naiad renders the corpus diagrams in about 67 µs each and a 500-node flowchart in about
  12 ms, single-threaded.
- **mermaid 13**, which runs the same algorithms in JavaScript (V8, no DOM), takes 1.2× naiad's
  time on the small corpus inputs (0.9× on flowcharts and state diagrams, up to 1.7× on
  journeys) and 1.2 to 3× on the generated diagrams, where naiad pulls further ahead as they
  grow.
- A render's fixed cost (theme, config and the root's style sheet) used to be a few tens of
  microseconds and dominated the smallest diagrams. Since 2026-11-09 the source's config is
  merged only when the source has some, and the theme resolver and SVG writer write in place,
  which halved the corpus time (125 → 67 µs) and took 17 to 45% off the generated diagrams.
- Peak heap memory stays small: at most about 7 MB for the 500-node inputs (a state diagram,
  where the layered layout's long-edge dummies dominate; upstream caps them at 20,000).
- Against **mermaid 12**, the release in use today, which needs a browser, naiad is 60 to
  several thousand times faster, and a one-shot render with naiad's CLI takes milliseconds
  where `mmdc` takes seconds (browser start-up).
- From the other languages the same render costs a little more, mostly per call: Python
  adds about 10 µs (1.1× Rust on the corpus, the same on large diagrams), WASM in Node 1.4×,
  and Elixir about 35 µs (1.5× on the corpus, 1.1× on large diagrams), because the NIF renders
  on a dirty CPU scheduler so it never blocks the BEAM's schedulers. The CLI starts a process
  per diagram, 3.5 to 4 ms for a small one (see the last table).
- The other Rust renderers are fast on small inputs but scale worse: mermaid-rs-renderer takes
  seconds on a few hundred nodes, and merman refuses larger graphs under its default layout
  budget. Neither reproduces Mermaid's output, and both fail some corpus inputs.

## Results

<!-- results:start -->
Measured 2026-11-09 on Intel(R) Xeon(R) Processor @ 2.10GHz (4 threads, 16 GiB), linux 6.18.44-fc-v310, rustc 1.97.0 (2d8144b78 2026-07-07), Node v22.23.4. naiad at 0d2c13c (the last commit to change crates/). Versions: mermaid 13 13.0.0-alpha.1, mermaid 12 12.3.0, mermaid-rs-renderer 0.3.1, merman 0.10.0-alpha.2.

Each cell is the median time of one render, and in brackets how many times slower than
naiad (Rust) on the same inputs. ¹ marks a cell where the renderer failed some inputs naiad
renders; those inputs are left out of both sides of the ratio.

### Corpus, by diagram type

Geometric mean over the conformance corpus inputs of each type (small feature tests).

| diagram (inputs) | naiad (Rust) | naiad (WASM, Node) | mermaid 13 (Node) | mermaid 12 (Chromium) | mermaid-rs-renderer | merman |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| class (33) | 90.2 µs | 108 µs (1.2×) | 122 µs (1.4×) | 46.9 ms (520×) | 169 µs (1.9×) ¹ | 704 µs (7.8×) |
| er (35) | 80.5 µs | 105 µs (1.3×) | 87.8 µs (1.1×) | 34.5 ms (428×) | 1.10 ms (14×) | 541 µs (6.7×) ¹ |
| flowchart (48) | 107 µs | 140 µs (1.3×) | 92.7 µs (0.9×) | 36.1 ms (338×) ¹ | 1.98 ms (19×) | 897 µs (8.4×) |
| journey (30) | 32.5 µs | 51.3 µs (1.6×) | 57.5 µs (1.8×) | 6.42 ms (198×) | 47.1 µs (1.4×) | 79.9 µs (2.5×) |
| pie (16) | 29.6 µs | 45.1 µs (1.5×) | 38.3 µs (1.3×) | 4.65 ms (157×) | 43.6 µs (1.5×) | 91.9 µs (3.1×) |
| quadrant (28) | 39.8 µs | 57.8 µs (1.5×) | 49.0 µs (1.2×) | 5.44 ms (137×) | 29.8 µs (0.7×) | 102 µs (2.5×) ¹ |
| sequence (45) | 73.0 µs | 95.4 µs (1.3×) | 105 µs (1.4×) | 14.5 ms (199×) | 245 µs (3.5×) ¹ | 612 µs (8.4×) |
| state (32) | 118 µs | 148 µs (1.3×) | 101 µs (0.9×) | 45.7 ms (388×) | 461 µs (3.9×) | 856 µs (7.3×) |
| timeline (32) | 51.6 µs | 74.1 µs (1.4×) | 68.8 µs (1.3×) | 6.54 ms (127×) | 41.7 µs (0.8×) ¹ | 119 µs (2.3×) |
| **all (299)** | **67.6 µs** | **91.5 µs (1.4×)** | **81.0 µs (1.2×)** | **17.3 ms (256×) ¹** | **221 µs (3.3×) ¹** | **355 µs (5.2×) ¹** |

### Generated diagrams, by size

n nodes, messages, classes, states or entities (`bench/cases.mjs`).

| diagram | naiad (Rust) | naiad (WASM, Node) | mermaid 13 (Node) | mermaid 12 (Chromium) | mermaid-rs-renderer | merman |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| flowchart 10 | 241 µs | 318 µs (1.3×) | 557 µs (2.3×) | 60.3 ms (250×) | 82.5 ms (343×) | 1.29 ms (5.3×) |
| flowchart 50 | 1.15 ms | 1.50 ms (1.3×) | 1.87 ms (1.6×) | 246 ms (214×) | 1.03 s (896×) | 6.68 ms (5.8×) |
| flowchart 200 | 4.74 ms | 6.15 ms (1.3×) | 9.01 ms (1.9×) | 987 ms (208×) | 5.03 s (1061×) | – |
| flowchart 500 | 11.7 ms | 24.3 ms (2.1×) | 15.9 ms (1.4×) | 2.69 s (230×) | 36.9 s (3151×) | – |
| sequence 10 | 95.7 µs | 134 µs (1.4×) | 148 µs (1.5×) | 18.2 ms (190×) | 982 µs (10×) | 638 µs (6.7×) |
| sequence 50 | 355 µs | 520 µs (1.5×) | 626 µs (1.8×) | 65.0 ms (183×) | 10.3 ms (29×) | 1.17 ms (3.3×) |
| sequence 200 | 1.10 ms | 1.71 ms (1.6×) | 2.09 ms (1.9×) | 187 ms (169×) | 118 ms (107×) | 2.64 ms (2.4×) |
| sequence 500 | 2.70 ms | 4.25 ms (1.6×) | 5.80 ms (2.1×) | 449 ms (167×) | 689 ms (255×) | 5.49 ms (2.0×) |
| class 10 | 366 µs | 474 µs (1.3×) | 653 µs (1.8×) | 183 ms (501×) | 5.30 ms (14×) | 1.87 ms (5.1×) |
| class 50 | 1.68 ms | 2.31 ms (1.4×) | 2.81 ms (1.7×) | 885 ms (528×) | 62.7 ms (37×) | 8.71 ms (5.2×) |
| class 200 | 6.30 ms | 8.70 ms (1.4×) | 12.0 ms (1.9×) | 3.56 s (566×) | 812 ms (129×) | – |
| class 500 | 16.4 ms | 23.2 ms (1.4×) | 39.7 ms (2.4×) | 9.32 s (569×) | 6.19 s (378×) | – |
| state 10 | 354 µs | 433 µs (1.2×) | 425 µs (1.2×) | 120 ms (338×) | 6.45 ms (18×) | 1.78 ms (5.0×) |
| state 50 | 1.51 ms | 1.90 ms (1.3×) | 2.26 ms (1.5×) | 568 ms (376×) | 155 ms (103×) | 21.8 ms (14×) |
| state 200 | 6.23 ms | 7.80 ms (1.3×) | 12.4 ms (2.0×) | 5.01 s (804×) | 1.71 s (274×) | – |
| state 500 | 20.0 ms | 23.2 ms (1.2×) | 41.4 ms (2.1×) | 133 s (6648×) | 11.2 s (560×) | – |
| er 10 | 394 µs | 508 µs (1.3×) | 631 µs (1.6×) | 113 ms (288×) | 8.42 ms (21×) | 2.00 ms (5.1×) |
| er 50 | 1.62 ms | 2.10 ms (1.3×) | 3.49 ms (2.2×) | 501 ms (310×) | 67.2 ms (42×) | 7.61 ms (4.7×) |
| er 200 | 5.57 ms | 8.22 ms (1.5×) | 11.8 ms (2.1×) | 2.10 s (376×) | 666 ms (120×) | 55.2 ms (9.9×) |
| er 500 | 14.0 ms | 19.9 ms (1.4×) | 40.6 ms (2.9×) | 8.86 s (633×) | 10.2 s (726×) | – |

– means the renderer rejected the input: merman stops at its default layout work budget
(`max_layout_work_units`) and edge limit.

### naiad from each language

The same renders through each binding, in-process (the CLI, which starts a process per
diagram, is in the last table). Each binding passes the source to the same Rust code and
copies the SVG back, so the difference to Rust is the cost of the call and the copies.

| inputs | Rust | Python | Elixir | WASM (Node) |
| --- | ---: | ---: | ---: | ---: |
| corpus: class (33) | 90.2 µs | 97.4 µs (1.1×) | 120 µs (1.3×) | 108 µs (1.2×) |
| corpus: er (35) | 80.5 µs | 91.9 µs (1.1×) | 122 µs (1.5×) | 105 µs (1.3×) |
| corpus: flowchart (48) | 107 µs | 129 µs (1.2×) | 160 µs (1.5×) | 140 µs (1.3×) |
| corpus: journey (30) | 32.5 µs | 39.8 µs (1.2×) | 68.9 µs (2.1×) | 51.3 µs (1.6×) |
| corpus: pie (16) | 29.6 µs | 34.3 µs (1.2×) | 62.9 µs (2.1×) | 45.1 µs (1.5×) |
| corpus: quadrant (28) | 39.8 µs | 44.2 µs (1.1×) | 77.3 µs (1.9×) | 57.8 µs (1.5×) |
| corpus: sequence (45) | 73.0 µs | 81.1 µs (1.1×) | 85.2 µs (1.2×) | 95.4 µs (1.3×) |
| corpus: state (32) | 118 µs | 133 µs (1.1×) | 135 µs (1.1×) | 148 µs (1.3×) |
| corpus: timeline (32) | 51.6 µs | 59.7 µs (1.2×) | 94.3 µs (1.8×) | 74.1 µs (1.4×) |
| **corpus: all (299)** | **67.6 µs** | **77.6 µs (1.1×)** | **103 µs (1.5×)** | **91.5 µs (1.4×)** |
| flowchart 10 | 241 µs | 261 µs (1.1×) | 344 µs (1.4×) | 318 µs (1.3×) |
| flowchart 500 | 11.7 ms | 11.0 ms (0.9×) | 12.7 ms (1.1×) | 24.3 ms (2.1×) |
| sequence 10 | 95.7 µs | 109 µs (1.1×) | 136 µs (1.4×) | 134 µs (1.4×) |
| sequence 500 | 2.70 ms | 2.64 ms (1.0×) | 2.83 ms (1.0×) | 4.25 ms (1.6×) |
| class 10 | 366 µs | 386 µs (1.1×) | 443 µs (1.2×) | 474 µs (1.3×) |
| class 500 | 16.4 ms | 16.4 ms (1.0×) | 17.8 ms (1.1×) | 23.2 ms (1.4×) |
| state 10 | 354 µs | 378 µs (1.1×) | 582 µs (1.6×) | 433 µs (1.2×) |
| state 500 | 20.0 ms | 19.9 ms (1.0×) | 22.9 ms (1.1×) | 23.2 ms (1.2×) |
| er 10 | 394 µs | 432 µs (1.1×) | 499 µs (1.3×) | 508 µs (1.3×) |
| er 500 | 14.0 ms | 13.8 ms (1.0×) | 16.3 ms (1.2×) | 19.9 ms (1.4×) |

### Inputs rendered

Corpus inputs each renderer renders without an error (upstream mermaid 13 renders all).

| naiad (Rust) | naiad (WASM, Node) | mermaid 13 (Node) | mermaid 12 (Chromium) | mermaid-rs-renderer | merman |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 299 / 299 | 299 / 299 | 299 / 299 | 297 / 299 | 289 / 299 | 295 / 299 |

### One-shot command line

Wall time of one process per diagram, start-up included.

| input | naiad-cli | mmdr-cli | merman-cli | mmdc |
| --- | ---: | ---: | ---: | ---: |
| corpus/flowchart/basic | 4.00 ms | 5.76 ms | 10.4 ms | 1.42 s |
| corpus/sequence/basic | 3.52 ms | 3.99 ms | 9.22 ms | 941 ms |
| scaled/flowchart-200 | 8.87 ms | 5.39 s | – | 2.71 s |
| scaled/class-200 | 11.2 ms | 879 ms | – | 5.69 s |
<!-- results:end -->

## Reading the numbers

- mermaid 12 runs in a browser and measures text with the DOM, so part of its time is layout
  and style work in Chromium. It is the release most people use today (mermaid-cli, GitHub,
  docs sites), so it is the practical baseline.
- mermaid 13 is the release naiad ports; the gap to naiad is the gap between the same
  algorithms in JavaScript and in Rust.
- mermaid-rs-renderer and merman produce different layouts and SVG from both mermaid releases,
  so their times are not for the same output; they are here as the other Rust options.
- The numbers come from one machine; ratios move less between machines than absolute times.

## Running them

```sh
bench/run.sh                    # all renderers; rewrites the results section above
bench/run.sh naiad mermaid13    # some renderers only (the report reuses older JSON)
BENCH_TIME_MS=1000 bench/run.sh # longer runs per input
```

Needs Rust, Node 22, wasm-pack (for the WASM numbers), uv (Python), Elixir 1.18 on OTP 27
(Elixir) and Playwright's Chromium (`cd bench && npx playwright install chromium`). The Rust renderers are timed by
`bench/rust`, its own cargo workspace so the other crates stay out of naiad's lock file. Raw
results go to `bench/out/*.json`.
