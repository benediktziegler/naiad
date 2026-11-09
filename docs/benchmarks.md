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

- naiad renders the corpus diagrams in about 125 µs each and a 500-node flowchart in about
  15 ms, single-threaded.
- **mermaid 13**, which runs the same algorithms in JavaScript (V8, no DOM), is about as fast
  as naiad: it takes 0.7× naiad's time on the small corpus inputs, and 0.9 to 2.4× on the
  generated diagrams, where naiad pulls ahead as they grow. naiad's case against mermaid 13
  is running without Node (from Rust, Python, Elixir or C), not raw speed.
- naiad spends a fixed few tens of microseconds per render resolving the theme and config and
  writing the style sheet. That dominates the smallest diagrams (a profile of a pie chart
  puts a large share of it in the theme resolver and the root element) and is the obvious
  thing to optimise.
- Against **mermaid 12**, the release in use today, which needs a browser, naiad is 60 to
  several thousand times faster, and a one-shot render with naiad's CLI takes milliseconds
  where `mmdc` takes seconds (browser start-up).
- The WASM build in Node is about 1.4× slower than native naiad.
- The other Rust renderers are fast on small inputs but scale worse: mermaid-rs-renderer takes
  seconds on a few hundred nodes, and merman refuses larger graphs under its default layout
  budget. Neither reproduces Mermaid's output, and both fail some corpus inputs.

## Results

<!-- results:start -->
Measured 2026-11-09 on Intel(R) Xeon(R) Processor @ 2.10GHz (4 threads, 16 GiB), linux 6.18.44-fc-v310, rustc 1.97.0 (2d8144b78 2026-07-07), Node v22.23.4. naiad at 4bf5cb7 (the last commit to change crates/). Versions: mermaid 13 13.0.0-alpha.1, mermaid 12 12.3.0, mermaid-rs-renderer 0.3.1, merman 0.10.0-alpha.2.

Each cell is the median time of one render, and in brackets how many times slower than
naiad (Rust) on the same inputs. ¹ marks a cell where the renderer failed some inputs naiad
renders; those inputs are left out of both sides of the ratio.

### Corpus, by diagram type

Geometric mean over the conformance corpus inputs of each type (small feature tests).

| diagram (inputs) | naiad (Rust) | naiad (WASM, Node) | mermaid 13 (Node) | mermaid 12 (Chromium) | mermaid-rs-renderer | merman |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| class (33) | 155 µs | 187 µs (1.2×) | 118 µs (0.8×) | 48.4 ms (312×) | 159 µs (1.0×) ¹ | 744 µs (4.8×) |
| er (35) | 144 µs | 196 µs (1.4×) | 95.1 µs (0.7×) | 35.8 ms (248×) | 1.04 ms (7.2×) | 511 µs (3.5×) ¹ |
| flowchart (47) | 175 µs | 232 µs (1.3×) | 103 µs (0.6×) | 37.3 ms (211×) ¹ | 1.85 ms (11×) | 842 µs (4.8×) |
| journey (30) | 72.1 µs | 99.1 µs (1.4×) | 60.7 µs (0.8×) | 6.40 ms (89×) | 42.7 µs (0.6×) | 83.4 µs (1.2×) |
| pie (16) | 59.9 µs | 85.7 µs (1.4×) | 41.8 µs (0.7×) | 4.46 ms (74×) | 45.7 µs (0.8×) | 95.8 µs (1.6×) |
| quadrant (28) | 76.8 µs | 97.3 µs (1.3×) | 51.7 µs (0.7×) | 5.33 ms (69×) | 29.1 µs (0.4×) | 101 µs (1.3×) ¹ |
| sequence (45) | 147 µs | 182 µs (1.2×) | 111 µs (0.8×) | 15.3 ms (104×) | 270 µs (1.9×) ¹ | 582 µs (4.0×) |
| state (32) | 189 µs | 244 µs (1.3×) | 113 µs (0.6×) | 45.3 ms (239×) | 427 µs (2.3×) | 829 µs (4.4×) |
| timeline (32) | 105 µs | 144 µs (1.4×) | 72.6 µs (0.7×) | 6.74 ms (64×) | 38.6 µs (0.4×) ¹ | 121 µs (1.2×) |
| **all (298)** | **125 µs** | **164 µs (1.3×)** | **86.3 µs (0.7×)** | **17.6 ms (140×) ¹** | **211 µs (1.7×) ¹** | **349 µs (2.8×) ¹** |

### Generated diagrams, by size

n nodes, messages, classes, states or entities (`bench/cases.mjs`).

| diagram | naiad (Rust) | naiad (WASM, Node) | mermaid 13 (Node) | mermaid 12 (Chromium) | mermaid-rs-renderer | merman |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| flowchart 10 | 349 µs | 539 µs (1.5×) | 366 µs (1.0×) | 57.2 ms (164×) | 75.3 ms (216×) | 1.15 ms (3.3×) |
| flowchart 50 | 1.50 ms | 2.17 ms (1.4×) | 1.88 ms (1.3×) | 249 ms (166×) | 944 ms (628×) | 6.08 ms (4.0×) |
| flowchart 200 | 6.04 ms | 8.61 ms (1.4×) | 8.69 ms (1.4×) | 950 ms (157×) | 4.60 s (762×) | – |
| flowchart 500 | 14.8 ms | 21.0 ms (1.4×) | 20.8 ms (1.4×) | 2.58 s (174×) | 33.7 s (2277×) | – |
| sequence 10 | 184 µs | 228 µs (1.2×) | 238 µs (1.3×) | 17.3 ms (94×) | 887 µs (4.8×) | 561 µs (3.0×) |
| sequence 50 | 553 µs | 870 µs (1.6×) | 632 µs (1.1×) | 68.3 ms (124×) | 8.93 ms (16×) | 1.02 ms (1.9×) |
| sequence 200 | 1.65 ms | 2.72 ms (1.6×) | 2.08 ms (1.3×) | 191 ms (115×) | 103 ms (62×) | 2.32 ms (1.4×) |
| sequence 500 | 3.74 ms | 6.37 ms (1.7×) | 7.85 ms (2.1×) | 470 ms (126×) | 660 ms (177×) | 4.93 ms (1.3×) |
| class 10 | 499 µs | 684 µs (1.4×) | 698 µs (1.4×) | 209 ms (418×) | 4.14 ms (8.3×) | 1.75 ms (3.5×) |
| class 50 | 2.10 ms | 3.13 ms (1.5×) | 2.69 ms (1.3×) | 841 ms (401×) | 56.3 ms (27×) | 9.17 ms (4.4×) |
| class 200 | 8.10 ms | 12.1 ms (1.5×) | 12.5 ms (1.5×) | 3.44 s (425×) | 751 ms (93×) | – |
| class 500 | 21.9 ms | 32.0 ms (1.5×) | 49.8 ms (2.3×) | 10.1 s (460×) | 5.86 s (267×) | – |
| state 10 | 507 µs | 683 µs (1.3×) | 449 µs (0.9×) | 122 ms (242×) | 6.22 ms (12×) | 1.64 ms (3.2×) |
| state 50 | 2.02 ms | 2.53 ms (1.3×) | 2.32 ms (1.2×) | 629 ms (312×) | 143 ms (71×) | 20.7 ms (10×) |
| state 200 | 7.31 ms | 9.49 ms (1.3×) | 17.2 ms (2.4×) | 5.08 s (695×) | 1.64 s (225×) | – |
| state 500 | 28.1 ms | 28.3 ms (1.0×) | 56.6 ms (2.0×) | 128 s (4541×) | 10.4 s (369×) | – |
| er 10 | 628 µs | 935 µs (1.5×) | 624 µs (1.0×) | 147 ms (234×) | 8.33 ms (13×) | 1.79 ms (2.8×) |
| er 50 | 2.37 ms | 3.76 ms (1.6×) | 2.94 ms (1.2×) | 536 ms (227×) | 63.4 ms (27×) | 6.65 ms (2.8×) |
| er 200 | 8.96 ms | 16.0 ms (1.8×) | 12.6 ms (1.4×) | 1.98 s (221×) | 637 ms (71×) | 46.3 ms (5.2×) |
| er 500 | 25.1 ms | 38.4 ms (1.5×) | 44.2 ms (1.8×) | 9.10 s (363×) | 10.3 s (413×) | – |

– means the renderer rejected the input: merman stops at its default layout work budget
(`max_layout_work_units`) and edge limit.

### Inputs rendered

Corpus inputs each renderer renders without an error (upstream mermaid 13 renders all).

| naiad (Rust) | naiad (WASM, Node) | mermaid 13 (Node) | mermaid 12 (Chromium) | mermaid-rs-renderer | merman |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 298 / 298 | 298 / 298 | 298 / 298 | 296 / 298 | 288 / 298 | 294 / 298 |

### One-shot command line

Wall time of one process per diagram, start-up included.

| input | naiad-cli | mmdr-cli | merman-cli | mmdc |
| --- | ---: | ---: | ---: | ---: |
| corpus/flowchart/basic | 3.40 ms | 5.01 ms | 11.8 ms | 1.45 s |
| corpus/sequence/basic | 3.90 ms | 3.71 ms | 10.3 ms | 942 ms |
| scaled/flowchart-200 | 9.55 ms | 4.89 s | – | 2.59 s |
| scaled/class-200 | 12.6 ms | 845 ms | – | 5.46 s |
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

Needs Rust, Node 22, wasm-pack (for the WASM numbers) and Playwright's Chromium
(`cd bench && npx playwright install chromium`). The Rust renderers are timed by
`bench/rust`, its own cargo workspace so the other crates stay out of naiad's lock file. Raw
results go to `bench/out/*.json`.
