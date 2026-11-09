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
- The WASM build in Node is about 1.4× slower than native naiad.
- The other Rust renderers are fast on small inputs but scale worse: mermaid-rs-renderer takes
  seconds on a few hundred nodes, and merman refuses larger graphs under its default layout
  budget. Neither reproduces Mermaid's output, and both fail some corpus inputs.

## Results

<!-- results:start -->
Measured 2026-11-09 on Intel(R) Xeon(R) Processor @ 2.10GHz (4 threads, 16 GiB), linux 6.18.44-fc-v310, rustc 1.97.0 (2d8144b78 2026-07-07), Node v22.23.4. naiad at 6a5fb3c (the last commit to change crates/). Versions: mermaid 13 13.0.0-alpha.1, mermaid 12 12.3.0, mermaid-rs-renderer 0.3.1, merman 0.10.0-alpha.2.

Each cell is the median time of one render, and in brackets how many times slower than
naiad (Rust) on the same inputs. ¹ marks a cell where the renderer failed some inputs naiad
renders; those inputs are left out of both sides of the ratio.

### Corpus, by diagram type

Geometric mean over the conformance corpus inputs of each type (small feature tests).

| diagram (inputs) | naiad (Rust) | naiad (WASM, Node) | mermaid 13 (Node) | mermaid 12 (Chromium) | mermaid-rs-renderer | merman |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| class (33) | 89.1 µs | 106 µs (1.2×) | 122 µs (1.4×) | 46.9 ms (527×) | 169 µs (1.9×) ¹ | 704 µs (7.9×) |
| er (35) | 77.8 µs | 106 µs (1.4×) | 87.8 µs (1.1×) | 34.5 ms (443×) | 1.10 ms (14×) | 541 µs (6.9×) ¹ |
| flowchart (48) | 108 µs | 141 µs (1.3×) | 92.7 µs (0.9×) | 36.1 ms (334×) ¹ | 1.98 ms (18×) | 897 µs (8.3×) |
| journey (30) | 32.9 µs | 51.3 µs (1.6×) | 57.5 µs (1.7×) | 6.42 ms (195×) | 47.1 µs (1.4×) | 79.9 µs (2.4×) |
| pie (16) | 29.6 µs | 43.8 µs (1.5×) | 38.3 µs (1.3×) | 4.65 ms (157×) | 43.6 µs (1.5×) | 91.9 µs (3.1×) |
| quadrant (28) | 39.4 µs | 59.1 µs (1.5×) | 49.0 µs (1.2×) | 5.44 ms (138×) | 29.8 µs (0.8×) | 102 µs (2.5×) ¹ |
| sequence (45) | 71.2 µs | 94.4 µs (1.3×) | 105 µs (1.5×) | 14.5 ms (204×) | 245 µs (3.6×) ¹ | 612 µs (8.6×) |
| state (32) | 116 µs | 149 µs (1.3×) | 101 µs (0.9×) | 45.7 ms (393×) | 461 µs (4.0×) | 856 µs (7.4×) |
| timeline (32) | 52.6 µs | 75.1 µs (1.4×) | 68.8 µs (1.3×) | 6.54 ms (124×) | 41.7 µs (0.8×) ¹ | 119 µs (2.3×) |
| **all (299)** | **67.2 µs** | **91.5 µs (1.4×)** | **81.0 µs (1.2×)** | **17.3 ms (258×) ¹** | **221 µs (3.3×) ¹** | **355 µs (5.3×) ¹** |

### Generated diagrams, by size

n nodes, messages, classes, states or entities (`bench/cases.mjs`).

| diagram | naiad (Rust) | naiad (WASM, Node) | mermaid 13 (Node) | mermaid 12 (Chromium) | mermaid-rs-renderer | merman |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| flowchart 10 | 242 µs | 300 µs (1.2×) | 557 µs (2.3×) | 60.3 ms (250×) | 82.5 ms (342×) | 1.29 ms (5.3×) |
| flowchart 50 | 1.12 ms | 1.43 ms (1.3×) | 1.87 ms (1.7×) | 246 ms (219×) | 1.03 s (916×) | 6.68 ms (5.9×) |
| flowchart 200 | 4.58 ms | 6.05 ms (1.3×) | 9.01 ms (2.0×) | 987 ms (215×) | 5.03 s (1099×) | – |
| flowchart 500 | 11.6 ms | 15.3 ms (1.3×) | 15.9 ms (1.4×) | 2.69 s (233×) | 36.9 s (3186×) | – |
| sequence 10 | 93.2 µs | 135 µs (1.4×) | 148 µs (1.6×) | 18.2 ms (195×) | 982 µs (11×) | 638 µs (6.8×) |
| sequence 50 | 342 µs | 511 µs (1.5×) | 626 µs (1.8×) | 65.0 ms (190×) | 10.3 ms (30×) | 1.17 ms (3.4×) |
| sequence 200 | 1.07 ms | 1.67 ms (1.6×) | 2.09 ms (1.9×) | 187 ms (174×) | 118 ms (109×) | 2.64 ms (2.5×) |
| sequence 500 | 2.50 ms | 4.15 ms (1.7×) | 5.80 ms (2.3×) | 449 ms (179×) | 689 ms (275×) | 5.49 ms (2.2×) |
| class 10 | 363 µs | 493 µs (1.4×) | 653 µs (1.8×) | 183 ms (505×) | 5.30 ms (15×) | 1.87 ms (5.2×) |
| class 50 | 1.62 ms | 2.37 ms (1.5×) | 2.81 ms (1.7×) | 885 ms (547×) | 62.7 ms (39×) | 8.71 ms (5.4×) |
| class 200 | 6.17 ms | 9.07 ms (1.5×) | 12.0 ms (1.9×) | 3.56 s (577×) | 812 ms (132×) | – |
| class 500 | 15.9 ms | 22.9 ms (1.4×) | 39.7 ms (2.5×) | 9.32 s (585×) | 6.19 s (388×) | – |
| state 10 | 349 µs | 450 µs (1.3×) | 425 µs (1.2×) | 120 ms (343×) | 6.45 ms (18×) | 1.78 ms (5.1×) |
| state 50 | 1.50 ms | 1.84 ms (1.2×) | 2.26 ms (1.5×) | 568 ms (380×) | 155 ms (104×) | 21.8 ms (15×) |
| state 200 | 6.05 ms | 7.83 ms (1.3×) | 12.4 ms (2.0×) | 5.01 s (828×) | 1.71 s (282×) | – |
| state 500 | 19.6 ms | 23.3 ms (1.2×) | 41.4 ms (2.1×) | 133 s (6788×) | 11.2 s (571×) | – |
| er 10 | 403 µs | 518 µs (1.3×) | 631 µs (1.6×) | 113 ms (282×) | 8.42 ms (21×) | 2.00 ms (5.0×) |
| er 50 | 1.60 ms | 2.14 ms (1.3×) | 3.49 ms (2.2×) | 501 ms (313×) | 67.2 ms (42×) | 7.61 ms (4.8×) |
| er 200 | 5.43 ms | 8.24 ms (1.5×) | 11.8 ms (2.2×) | 2.10 s (386×) | 666 ms (123×) | 55.2 ms (10×) |
| er 500 | 13.7 ms | 20.3 ms (1.5×) | 40.6 ms (3.0×) | 8.86 s (647×) | 10.2 s (742×) | – |

– means the renderer rejected the input: merman stops at its default layout work budget
(`max_layout_work_units`) and edge limit.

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

Needs Rust, Node 22, wasm-pack (for the WASM numbers) and Playwright's Chromium
(`cd bench && npx playwright install chromium`). The Rust renderers are timed by
`bench/rust`, its own cargo workspace so the other crates stay out of naiad's lock file. Raw
results go to `bench/out/*.json`.
