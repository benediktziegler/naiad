# Benchmarks

How long naiad takes to render a Mermaid diagram to SVG, next to the other renderers that read
Mermaid source. These benchmarks measure speed only: they do not compare what the SVGs look
like. naiad's output is byte-identical to mermaid 13's (see the conformance tests); the other
renderers draw their own layouts.

## What is measured

| renderer | version | how it runs here |
| --- | --- | --- |
| naiad (Rust) | this repo | `naiad::render` in-process, release build with LTO |
| naiad (WASM, Node) | this repo | `@naiad-rs/web` (`bindings/wasm`) in Node 22, built without wasm-opt |
| naiad (Python) | this repo | `naiad.render` (`bindings/python`, release build) in CPython, timed with `perf_counter_ns` |
| naiad (Elixir) | this repo | `Naiad.render/2` (`bindings/elixir`, NIF built with `MIX_ENV=prod`) on OTP 27 |
| mermaid 13 | 13.0.0 | `mermaid.render` in Node, DOM-free, `deterministic: true` (the font tables naiad uses) |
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
- **Generated**: flowcharts, sequence diagrams, class, state and ER diagrams with 10, 50, 200,
  500, 1,000 and 2,000 nodes (messages, classes, states, entities), generated
  deterministically. The larger ones are over the 50,000-character source limit that naiad and
  mermaid 13 apply by default, so every renderer with such limits renders the generated inputs
  with them raised (`limits` in naiad and mermaid 13, `maxTextSize` and `maxEdges` in
  mermaid 12); the corpus renders with default options.

mermaid 13 keeps the parsed form of the 32 texts it rendered last, so rendering one text again and
again skips its parser after the first time. naiad keeps no parsed text. mermaid 13 is therefore
measured twice: on **new text**, where the parsed forms are dropped before each render (outside
the timed part), and on the **same text again**, where they are kept. New text is the case of
a site build, a command line or a live editor, and the one to compare with naiad. In both,
mermaid 13 keeps its resolved themes, as naiad does.

Each renderer renders each input once (to check it renders, and to warm up), then again and
again for a fixed time and at least 5 times (3 when one render takes longer than that time);
the time reported is the median render. The fixed time is 300 ms by default; the last run used
100 ms for all but naiad in Rust and WASM and mermaid 13. A renderer that fails an input (an
error, a panic or a crash) is not timed on it, and once one render of a generated diagram takes
over 10 s, the larger sizes of that diagram are skipped for that renderer. A corpus input on
which mermaid 12 takes over a minute counts as failed (two do). Rendering is single-threaded
everywhere, and the renderers run one after another: a second one on the machine changes the
ratios.

## Summary

- naiad renders the corpus diagrams in about 50 µs each, a 500-node flowchart in about 8 ms and
  a 2,000-node one in about 43 ms, single-threaded.
- **mermaid 13**, which runs the same algorithms in JavaScript (V8, no DOM), takes 2.2× naiad's
  time on the corpus on new text (1.2× on timelines to 3.6× on venn diagrams) and 1.9 to 3.8×
  on the generated diagrams.
- On the same text again, where mermaid 13 skips its parser and naiad does not, it takes 1.2×
  naiad's time on the corpus and 1.2 to 3.2× on the generated diagrams. There it is faster than
  naiad on some small diagrams, by up to a quarter (flowcharts, pies, blocks and packets).
- Peak heap memory stays small: at most about 7 MB for the 500-node inputs (a state diagram,
  where the layered layout's long-edge dummies dominate; upstream caps them at 20,000).
- Against **mermaid 12**, the release in use today, which needs a browser, naiad is about 200
  times faster on the corpus and 150 to 5,000 times on the generated diagrams (100 seconds for
  a 500-state diagram in mermaid 12, 20 ms in naiad), and a one-shot render with naiad's CLI
  takes at most 11 ms where `mmdc` takes 0.7 to 5 seconds (browser start-up).
- From the other languages the same render costs a little more, mostly per call: Python
  1.2× Rust on the corpus, WASM in Node 1.5×, and Elixir 1.7× (the NIF renders on a dirty CPU
  scheduler, so it never blocks the BEAM's schedulers); on the 2,000-node inputs all three are
  within 1.2× of Rust, WASM aside (1.3 to 1.6×). The CLI starts a process per diagram,
  about 4 ms for a small one (see the last table).
- The Python and Elixir numbers here are from before those packages allocated with mimalloc.
  In a side-by-side run on a sample of the corpus, mimalloc made renders 1.27× as fast in
  Python and about 1.2× as fast in Elixir. The CLI does not use it: a process that renders one
  diagram got about 1 ms slower.
- The other Rust renderers are fast on small inputs but scale worse: mermaid-rs-renderer takes
  31 s on a 500-node flowchart and crashes (stack overflow) on one corpus input, and merman
  refuses larger graphs under its default layout budget. Neither reproduces Mermaid's output,
  and both fail some corpus inputs.

## Results

<!-- results:start -->
Measured 2026-12-23 on Intel(R) Xeon(R) Processor @ 2.10GHz (4 threads, 16 GiB), linux 6.18.44-fc-v5705, rustc 1.97.0 (2d8144b78 2026-07-07), Node v22.24.0. naiad at e0960ff9 (the last commit to change crates/). Versions: mermaid 13 13.0.0, mermaid 12 12.3.0, mermaid-rs-renderer 0.3.1, merman 0.10.0-alpha.2.

Each cell is the median time of one render, and in brackets how many times slower than
naiad (Rust) on the same inputs. ¹ marks a cell where the renderer failed some inputs naiad
renders; those inputs are left out of both sides of the ratio. mermaid 13 keeps the parsed
form of recent texts: its first column drops it before each render, as for a text it has not
just drawn; the second keeps it. naiad keeps no parsed text.

### Corpus, by diagram type

Geometric mean over the conformance corpus inputs of each type (small feature tests).

| diagram (inputs) | naiad (Rust) | naiad (WASM, Node) | mermaid 13 (Node) | mermaid 13, same text again (Node) | mermaid 12 (Chromium) | mermaid-rs-renderer | merman |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| agentflow (63) | 57.4 µs | 92.0 µs (1.6×) | 105 µs (1.8×) | 50.2 µs (0.9×) | 28.4 ms (490×) ¹ | 3.32 ms (58×) ¹ | 725 µs (13×) ¹ |
| architecture (53) | 46.2 µs | 78.1 µs (1.7×) | 112 µs (2.4×) | 75.2 µs (1.6×) | 23.6 ms (488×) ¹ | 50.8 µs (1.1×) ¹ | 194 µs (4.2×) ¹ |
| block (49) | 46.0 µs | 70.3 µs (1.5×) | 58.4 µs (1.3×) | 37.1 µs (0.8×) | 27.0 ms (647×) ¹ | 52.0 µs (1.1×) ¹ | 141 µs (3.5×) ¹ |
| c4 (50) | 67.4 µs | 116 µs (1.7×) | 182 µs (2.7×) | 106 µs (1.6×) | 13.5 ms (176×) ¹ | 83.9 µs (1.2×) ¹ | 212 µs (3.0×) ¹ |
| c4beta (39) | 78.0 µs | 118 µs (1.5×) | 213 µs (2.7×) | 134 µs (1.7×) | – | 27.2 µs (0.3×) | – |
| class (35) | 66.7 µs | 94.1 µs (1.4×) | 159 µs (2.4×) | 75.4 µs (1.1×) | 40.1 ms (602×) | 156 µs (2.3×) ¹ | 649 µs (9.7×) ¹ |
| cynefin (33) | 52.9 µs | 88.9 µs (1.7×) | 99.9 µs (1.9×) | 76.1 µs (1.4×) | 5.54 ms (105×) | 933 µs (18×) | 102 µs (1.9×) |
| er (37) | 53.2 µs | 86.9 µs (1.6×) | 140 µs (2.6×) | 61.5 µs (1.2×) | 30.9 ms (581×) | 1.03 ms (19×) | 498 µs (9.3×) ¹ |
| eventmodeling (34) | 40.3 µs | 59.5 µs (1.5×) | 101 µs (2.5×) | 45.1 µs (1.1×) | 5.14 ms (127×) | – | 515 µs (13×) |
| flowchart (57) | 83.3 µs | 109 µs (1.3×) | 172 µs (2.1×) | 63.8 µs (0.8×) | 32.2 ms (394×) ¹ | 1.52 ms (18×) | 869 µs (10×) ¹ |
| gantt (83) | 55.0 µs | 81.0 µs (1.5×) | 111 µs (2.0×) | 71.6 µs (1.3×) | 5.20 ms (94×) ¹ | 63.1 µs (1.2×) ¹ | 90.3 µs (1.6×) ¹ |
| gitGraph (48) | 39.7 µs | 55.7 µs (1.4×) | 67.3 µs (1.7×) | 43.4 µs (1.1×) | 9.58 ms (241×) | 45.4 µs (1.1×) | 115 µs (2.9×) |
| info (17) | 7.41 µs | 13.2 µs (1.8×) | 14.2 µs (1.9×) | 7.08 µs (1.0×) | 2.65 ms (358×) | – | 63.4 µs (8.5×) |
| ishikawa (45) | 22.8 µs | 34.3 µs (1.5×) | 43.0 µs (1.9×) | 28.2 µs (1.2×) | 5.15 ms (226×) | 1.55 ms (105×) ¹ | 78.8 µs (3.4×) ¹ |
| journey (31) | 38.8 µs | 46.5 µs (1.2×) | 55.9 µs (1.4×) | 36.1 µs (0.9×) | 5.48 ms (141×) | 44.3 µs (1.1×) | 74.1 µs (1.9×) |
| json (64) | 79.3 µs | 95.6 µs (1.2×) | 177 µs (2.2×) | 89.5 µs (1.1×) | – | 506 µs (9.5×) ¹ | – |
| kanban (47) | 24.2 µs | 36.3 µs (1.5×) | 50.1 µs (2.1×) | 23.7 µs (1.0×) | 13.0 ms (536×) | 31.4 µs (1.3×) ¹ | 187 µs (7.7×) ¹ |
| mindmap (38) | 54.1 µs | 70.8 µs (1.3×) | 94.4 µs (1.7×) | 50.5 µs (0.9×) | 22.9 ms (423×) | 68.3 µs (1.3×) | 705 µs (13×) ¹ |
| packet (36) | 28.2 µs | 40.7 µs (1.4×) | 50.9 µs (1.8×) | 24.1 µs (0.9×) | 3.68 ms (130×) | 79.0 µs (2.8×) | 66.1 µs (2.3×) |
| pie (20) | 31.4 µs | 41.0 µs (1.3×) | 48.3 µs (1.5×) | 24.7 µs (0.8×) | 3.83 ms (122×) | 39.3 µs (1.1×) ¹ | 79.8 µs (2.5×) |
| quadrant (30) | 33.1 µs | 46.0 µs (1.4×) | 77.1 µs (2.3×) | 32.7 µs (1.0×) | 4.81 ms (145×) | 28.6 µs (0.9×) | 91.2 µs (2.8×) ¹ |
| radar (66) | 25.9 µs | 38.5 µs (1.5×) | 75.4 µs (2.9×) | 25.7 µs (1.0×) | 4.43 ms (171×) | 28.5 µs (1.1×) | 79.5 µs (3.0×) ¹ |
| railroad (46) | 26.9 µs | 41.4 µs (1.5×) | 65.3 µs (2.4×) | 32.5 µs (1.2×) | 6.44 ms (245×) ¹ | 2.81 ms (108×) ¹ | 102 µs (3.8×) ¹ |
| requirement (46) | 69.6 µs | 91.3 µs (1.3×) | 175 µs (2.5×) | 72.8 µs (1.0×) | 33.2 ms (463×) ¹ | 162 µs (2.3×) ¹ | 655 µs (8.7×) ¹ |
| sankey (44) | 27.7 µs | 41.6 µs (1.5×) | 62.1 µs (2.2×) | 37.9 µs (1.4×) | 5.60 ms (202×) | 45.0 µs (1.6×) ¹ | 84.4 µs (3.0×) |
| sequence (46) | 57.9 µs | 80.6 µs (1.4×) | 150 µs (2.6×) | 64.1 µs (1.1×) | 13.9 ms (241×) | 217 µs (4.0×) ¹ | 537 µs (9.2×) ¹ |
| state (35) | 82.7 µs | 101 µs (1.2×) | 281 µs (3.4×) | 73.4 µs (0.9×) | 42.5 ms (506×) ¹ | 360 µs (4.3×) | 767 µs (9.1×) ¹ |
| swimlane (80) | 810 µs | 1.16 ms (1.4×) | 1.90 ms (2.3×) | 1.56 ms (1.9×) | 29.6 ms (38×) ¹ | 8.30 ms (10×) | 1.90 ms (2.5×) ¹ |
| timeline (33) | 47.2 µs | 75.8 µs (1.6×) | 57.2 µs (1.2×) | 44.8 µs (0.9×) | 5.72 ms (121×) | 39.8 µs (0.8×) ¹ | 105 µs (2.2×) |
| treeView (77) | 15.9 µs | 24.9 µs (1.6×) | 37.1 µs (2.3×) | 21.2 µs (1.3×) | 3.68 ms (232×) | 971 µs (61×) ¹ | 56.2 µs (3.5×) ¹ |
| treemap (55) | 34.7 µs | 53.9 µs (1.6×) | 52.9 µs (1.5×) | 30.4 µs (0.9×) | 5.53 ms (159×) | 52.5 µs (1.5×) | 86.0 µs (2.4×) ¹ |
| usecase (48) | 72.7 µs | 96.8 µs (1.3×) | 227 µs (3.1×) | 104 µs (1.4×) | 30.8 ms (413×) ¹ | 9.75 ms (131×) ¹ | 446 µs (6.0×) ¹ |
| venn (61) | 106 µs | 146 µs (1.4×) | 383 µs (3.6×) | 388 µs (3.7×) | 5.22 ms (44×) ¹ | 360 µs (3.4×) | 352 µs (3.2×) ¹ |
| wardley (40) | 33.3 µs | 58.2 µs (1.7×) | 108 µs (3.2×) | 53.8 µs (1.6×) | 4.55 ms (137×) | 2.18 ms (66×) | 66.5 µs (2.0×) ¹ |
| xychart (50) | 50.5 µs | 83.8 µs (1.7×) | 135 µs (2.7×) | 100 µs (2.0×) | 6.41 ms (127×) | 33.2 µs (0.7×) | 141 µs (2.8×) |
| zenuml (45) | 51.4 µs | 73.8 µs (1.4×) | 139 µs (2.7×) | 85.1 µs (1.7×) | – | 69.7 µs (1.4×) ¹ | 65.6 µs (1.3×) ¹ |
| **all (1681)** | **51.5 µs** | **75.7 µs (1.5×)** | **115 µs (2.2×)** | **63.4 µs (1.2×)** | **10.3 ms (208×) ¹** | **213 µs (4.0×) ¹** | **200 µs (4.0×) ¹** |

### Generated diagrams, by size

n nodes, messages, classes, states or entities (`bench/cases.mjs`).

| diagram | naiad (Rust) | naiad (WASM, Node) | mermaid 13 (Node) | mermaid 13, same text again (Node) | mermaid 12 (Chromium) | mermaid-rs-renderer | merman |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| flowchart 10 | 201 µs | 701 µs (3.5×) | 545 µs (2.7×) | 337 µs (1.7×) | 57.3 ms (286×) | 73.5 ms (366×) | 1.08 ms (5.4×) |
| flowchart 50 | 1.01 ms | 2.37 ms (2.4×) | 1.90 ms (1.9×) | 1.57 ms (1.6×) | 210 ms (209×) | 873 ms (867×) | 5.97 ms (5.9×) |
| flowchart 200 | 3.85 ms | 8.09 ms (2.1×) | 8.89 ms (2.3×) | 7.22 ms (1.9×) | 757 ms (197×) | 4.43 s (1151×) | – |
| flowchart 500 | 8.25 ms | 11.8 ms (1.4×) | 19.8 ms (2.4×) | 15.3 ms (1.9×) | 2.23 s (270×) | 31.1 s (3767×) | – |
| flowchart 1000 | 17.2 ms | 37.1 ms (2.2×) | 47.0 ms (2.7×) | 32.3 ms (1.9×) | 6.16 s (358×) | – | – |
| flowchart 2000 | 43.2 ms | 58.1 ms (1.3×) | 124 ms (2.9×) | 102 ms (2.4×) | 21.3 s (493×) | – | – |
| sequence 10 | 94.4 µs | 157 µs (1.7×) | 226 µs (2.4×) | 114 µs (1.2×) | 17.7 ms (188×) | 836 µs (8.9×) | 575 µs (6.1×) |
| sequence 50 | 353 µs | 601 µs (1.7×) | 815 µs (2.3×) | 475 µs (1.3×) | 55.8 ms (158×) | 9.07 ms (26×) | 1.01 ms (2.9×) |
| sequence 200 | 1.08 ms | 1.90 ms (1.8×) | 2.79 ms (2.6×) | 1.65 ms (1.5×) | 164 ms (153×) | 101 ms (94×) | 2.25 ms (2.1×) |
| sequence 500 | 2.66 ms | 4.63 ms (1.7×) | 6.63 ms (2.5×) | 4.44 ms (1.7×) | 389 ms (146×) | 566 ms (213×) | 5.00 ms (1.9×) |
| sequence 1000 | 5.49 ms | 8.94 ms (1.6×) | 15.0 ms (2.7×) | 10.8 ms (2.0×) | 838 ms (153×) | 2.29 s (417×) | 9.05 ms (1.6×) |
| sequence 2000 | 10.8 ms | 17.8 ms (1.6×) | 40.9 ms (3.8×) | 24.6 ms (2.3×) | 1.82 s (169×) | 9.74 s (904×) | 17.8 ms (1.7×) |
| class 10 | 341 µs | 550 µs (1.6×) | 811 µs (2.4×) | 551 µs (1.6×) | 173 ms (509×) | 3.86 ms (11×) | 1.69 ms (5.0×) |
| class 50 | 1.58 ms | 2.24 ms (1.4×) | 3.09 ms (2.0×) | 2.22 ms (1.4×) | 760 ms (482×) | 53.2 ms (34×) | 7.83 ms (5.0×) |
| class 200 | 5.82 ms | 8.05 ms (1.4×) | 15.3 ms (2.6×) | 11.6 ms (2.0×) | 3.09 s (530×) | 699 ms (120×) | – |
| class 500 | 14.4 ms | 20.6 ms (1.4×) | 38.7 ms (2.7×) | 44.0 ms (3.1×) | 7.83 s (545×) | 5.36 s (373×) | – |
| class 1000 | 35.0 ms | 48.1 ms (1.4×) | 98.7 ms (2.8×) | 87.4 ms (2.5×) | 17.5 s (501×) | 35.7 s (1020×) | – |
| class 2000 | 87.4 ms | 118 ms (1.4×) | 245 ms (2.8×) | 212 ms (2.4×) | – | – | – |
| state 10 | 292 µs | 467 µs (1.6×) | 707 µs (2.4×) | 376 µs (1.3×) | 111 ms (380×) | 5.96 ms (20×) | 1.56 ms (5.3×) |
| state 50 | 1.44 ms | 1.90 ms (1.3×) | 2.71 ms (1.9×) | 2.01 ms (1.4×) | 501 ms (349×) | 143 ms (99×) | 19.9 ms (14×) |
| state 200 | 6.24 ms | 7.74 ms (1.2×) | 20.9 ms (3.3×) | 14.1 ms (2.3×) | 4.19 s (672×) | 1.54 s (247×) | – |
| state 500 | 19.7 ms | 23.0 ms (1.2×) | 52.0 ms (2.6×) | 53.1 ms (2.7×) | 100 s (5082×) | 10.0 s (509×) | – |
| state 1000 | 26.3 ms | 32.4 ms (1.2×) | 72.9 ms (2.8×) | 60.9 ms (2.3×) | – | 40.0 s (1520×) | – |
| state 2000 | 43.0 ms | 54.5 ms (1.3×) | 136 ms (3.2×) | 106 ms (2.5×) | – | – | – |
| er 10 | 370 µs | 528 µs (1.4×) | 752 µs (2.0×) | 491 µs (1.3×) | 99.7 ms (269×) | 7.81 ms (21×) | 1.68 ms (4.5×) |
| er 50 | 1.50 ms | 2.19 ms (1.5×) | 2.80 ms (1.9×) | 2.30 ms (1.5×) | 380 ms (253×) | 62.5 ms (42×) | 6.98 ms (4.7×) |
| er 200 | 5.53 ms | 7.70 ms (1.4×) | 15.9 ms (2.9×) | 12.3 ms (2.2×) | 1.65 s (299×) | 618 ms (112×) | 44.8 ms (8.1×) |
| er 500 | 13.4 ms | 18.8 ms (1.4×) | 41.6 ms (3.1×) | 35.8 ms (2.7×) | 7.00 s (524×) | 9.16 s (686×) | – |
| er 1000 | 27.2 ms | 38.1 ms (1.4×) | 91.7 ms (3.4×) | 87.4 ms (3.2×) | 32.6 s (1197×) | 44.6 s (1639×) | – |
| er 2000 | 58.6 ms | 78.7 ms (1.3×) | 221 ms (3.8×) | 181 ms (3.1×) | – | – | – |

– means the renderer rejected the input (merman stops at its default layout work budget,
`max_layout_work_units`, and edge limit; mermaid-rs-renderer crashes on one corpus input)
or was not run on it: once one render of a generated diagram takes over 10 s, the larger
sizes of that diagram are skipped.

### naiad from each language

The same renders through each binding, in-process (the CLI, which starts a process per
diagram, is in the last table). Each binding passes the source to the same Rust code and
copies the SVG back, so the difference to Rust is the cost of the call and the copies.

| inputs | Rust | Python | Elixir | WASM (Node) |
| --- | ---: | ---: | ---: | ---: |
| corpus: agentflow (63) | 57.4 µs | 72.0 µs (1.3×) | 95.0 µs (1.7×) | 92.0 µs (1.6×) |
| corpus: architecture (53) | 46.2 µs | 58.0 µs (1.3×) | 90.6 µs (2.0×) | 78.1 µs (1.7×) |
| corpus: block (49) | 46.0 µs | 55.0 µs (1.2×) | 94.0 µs (2.0×) | 70.3 µs (1.5×) |
| corpus: c4 (50) | 67.4 µs | 80.7 µs (1.2×) | 92.7 µs (1.4×) | 116 µs (1.7×) |
| corpus: c4beta (39) | 78.0 µs | 90.6 µs (1.2×) | 103 µs (1.3×) | 118 µs (1.5×) |
| corpus: class (35) | 66.7 µs | 79.2 µs (1.2×) | 80.2 µs (1.2×) | 94.1 µs (1.4×) |
| corpus: cynefin (33) | 52.9 µs | 64.1 µs (1.2×) | 67.6 µs (1.3×) | 88.9 µs (1.7×) |
| corpus: er (37) | 53.2 µs | 69.7 µs (1.3×) | 68.5 µs (1.3×) | 86.9 µs (1.6×) |
| corpus: eventmodeling (34) | 40.3 µs | 49.2 µs (1.2×) | 53.3 µs (1.3×) | 59.5 µs (1.5×) |
| corpus: flowchart (57) | 83.3 µs | 93.8 µs (1.1×) | 103 µs (1.2×) | 109 µs (1.3×) |
| corpus: gantt (83) | 55.0 µs | 63.6 µs (1.2×) | 67.5 µs (1.2×) | 81.0 µs (1.5×) |
| corpus: gitGraph (48) | 39.7 µs | 47.9 µs (1.2×) | 50.0 µs (1.3×) | 55.7 µs (1.4×) |
| corpus: info (17) | 7.41 µs | 12.4 µs (1.7×) | 26.2 µs (3.5×) | 13.2 µs (1.8×) |
| corpus: ishikawa (45) | 22.8 µs | 27.9 µs (1.2×) | 57.7 µs (2.5×) | 34.3 µs (1.5×) |
| corpus: journey (31) | 38.8 µs | 37.9 µs (1.0×) | 69.8 µs (1.8×) | 46.5 µs (1.2×) |
| corpus: json (64) | 79.3 µs | 81.8 µs (1.0×) | 115 µs (1.5×) | 95.6 µs (1.2×) |
| corpus: kanban (47) | 24.2 µs | 29.8 µs (1.2×) | 59.7 µs (2.5×) | 36.3 µs (1.5×) |
| corpus: mindmap (38) | 54.1 µs | 60.4 µs (1.1×) | 86.4 µs (1.6×) | 70.8 µs (1.3×) |
| corpus: packet (36) | 28.2 µs | 35.3 µs (1.2×) | 61.9 µs (2.2×) | 40.7 µs (1.4×) |
| corpus: pie (20) | 31.4 µs | 35.9 µs (1.1×) | 64.2 µs (2.0×) | 41.0 µs (1.3×) |
| corpus: quadrant (30) | 33.1 µs | 36.6 µs (1.1×) | 68.0 µs (2.1×) | 46.0 µs (1.4×) |
| corpus: radar (66) | 25.9 µs | 30.5 µs (1.2×) | 59.2 µs (2.3×) | 38.5 µs (1.5×) |
| corpus: railroad (46) | 26.9 µs | 31.8 µs (1.2×) | 63.7 µs (2.4×) | 41.4 µs (1.5×) |
| corpus: requirement (46) | 69.6 µs | 76.7 µs (1.1×) | 110 µs (1.6×) | 91.3 µs (1.3×) |
| corpus: sankey (44) | 27.7 µs | 32.1 µs (1.2×) | 64.0 µs (2.3×) | 41.6 µs (1.5×) |
| corpus: sequence (46) | 57.9 µs | 64.5 µs (1.1×) | 98.2 µs (1.7×) | 80.6 µs (1.4×) |
| corpus: state (35) | 82.7 µs | 93.9 µs (1.1×) | 122 µs (1.5×) | 101 µs (1.2×) |
| corpus: swimlane (80) | 810 µs | 859 µs (1.1×) | 982 µs (1.2×) | 1.16 ms (1.4×) |
| corpus: timeline (33) | 47.2 µs | 54.1 µs (1.1×) | 91.0 µs (1.9×) | 75.8 µs (1.6×) |
| corpus: treeView (77) | 15.9 µs | 19.1 µs (1.2×) | 47.5 µs (3.0×) | 24.9 µs (1.6×) |
| corpus: treemap (55) | 34.7 µs | 39.5 µs (1.1×) | 74.6 µs (2.2×) | 53.9 µs (1.6×) |
| corpus: usecase (48) | 72.7 µs | 80.3 µs (1.1×) | 115 µs (1.6×) | 96.8 µs (1.3×) |
| corpus: venn (61) | 106 µs | 116 µs (1.1×) | 160 µs (1.5×) | 146 µs (1.4×) |
| corpus: wardley (40) | 33.3 µs | 38.5 µs (1.2×) | 70.3 µs (2.1×) | 58.2 µs (1.7×) |
| corpus: xychart (50) | 50.5 µs | 57.0 µs (1.1×) | 84.6 µs (1.7×) | 83.8 µs (1.7×) |
| corpus: zenuml (45) | 51.4 µs | 58.8 µs (1.1×) | 85.3 µs (1.7×) | 73.8 µs (1.4×) |
| **corpus: all (1681)** | **51.5 µs** | **59.8 µs (1.2×)** | **88.6 µs (1.7×)** | **75.7 µs (1.5×)** |
| flowchart 10 | 201 µs | 236 µs (1.2×) | 270 µs (1.3×) | 701 µs (3.5×) |
| flowchart 2000 | 43.2 ms | 42.1 ms (1.0×) | 46.2 ms (1.1×) | 58.1 ms (1.3×) |
| sequence 10 | 94.4 µs | 108 µs (1.1×) | 125 µs (1.3×) | 157 µs (1.7×) |
| sequence 2000 | 10.8 ms | 10.7 ms (1.0×) | 12.1 ms (1.1×) | 17.8 ms (1.6×) |
| class 10 | 341 µs | 383 µs (1.1×) | 420 µs (1.2×) | 550 µs (1.6×) |
| class 2000 | 87.4 ms | 87.8 ms (1.0×) | 96.9 ms (1.1×) | 118 ms (1.4×) |
| state 10 | 292 µs | 336 µs (1.1×) | 391 µs (1.3×) | 467 µs (1.6×) |
| state 2000 | 43.0 ms | 43.6 ms (1.0×) | 49.2 ms (1.1×) | 54.5 ms (1.3×) |
| er 10 | 370 µs | 418 µs (1.1×) | 466 µs (1.3×) | 528 µs (1.4×) |
| er 2000 | 58.6 ms | 63.9 ms (1.1×) | 70.1 ms (1.2×) | 78.7 ms (1.3×) |

### Inputs rendered

Corpus inputs each renderer renders without an error (upstream mermaid 13 renders all).

| naiad (Rust) | naiad (WASM, Node) | mermaid 13 (Node) | mermaid 13, same text again (Node) | mermaid 12 (Chromium) | mermaid-rs-renderer | merman |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1681 / 1681 | 1681 / 1681 | 1681 / 1681 | 1681 / 1681 | 1487 / 1681 | 1499 / 1681 | 1510 / 1681 |

### One-shot command line

Wall time of one process per diagram, start-up included.

| input | naiad-cli | mmdr-cli | merman-cli | mmdc |
| --- | ---: | ---: | ---: | ---: |
| corpus/flowchart/basic | 4.12 ms | 5.25 ms | 8.77 ms | 1.08 s |
| corpus/sequence/basic | 3.69 ms | 3.70 ms | 8.12 ms | 672 ms |
| scaled/flowchart-200 | 8.69 ms | 4.74 s | – | 2.10 s |
| scaled/class-200 | 10.9 ms | 751 ms | – | 4.69 s |
<!-- results:end -->

## Reading the numbers

- mermaid 12 runs in a browser and measures text with the DOM, so part of its time is layout
  and style work in Chromium. It is the release most people use today (mermaid-cli, GitHub,
  docs sites), so it is the practical baseline.
- mermaid 13 is the release naiad ports; the gap to naiad is the gap between the same
  algorithms in JavaScript and in Rust. V8 compiles the hot code while it runs: the first renders
  of a process are slower than the medians here, which are of a warm process.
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
