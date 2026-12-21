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
| mermaid 13 | 13.0.0-alpha.3 (not rerun on 13.0.0 yet) | `mermaid.render` in Node, DOM-free, `deterministic: true` (the font tables naiad uses) |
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

Each renderer renders each input once (to check it renders, and to warm up), then again and
again for 300 ms and at least 5 times; the time reported is the median render. A renderer that
fails an input (an error, a panic or a crash) is not timed on it, and once one render of a
generated diagram takes over 10 s, the larger sizes of that diagram are skipped for that
renderer. Rendering is single-threaded everywhere.

## Summary

These numbers were measured on 2026-11-16, against mermaid 13.0.0-alpha.3 and naiad as it
was then; they have not been rerun since naiad moved to `mermaid@13.0.0`.

- naiad renders the corpus diagrams in about 61 µs each, a 500-node flowchart in about 10 ms and
  a 2,000-node one in about 80 ms, single-threaded.
- **mermaid 13** (13.0.0-alpha.3), which runs the same algorithms in JavaScript (V8, no DOM),
  takes 1.3× naiad's time on the small corpus inputs (0.7 to 0.9× on mindmaps, agentflows, flowcharts,
  packets, pies and treemaps, up to 2.7× on venn diagrams) and 1.3 to 7× on the generated
  diagrams. The gap is widest for sequence (4 to 7× from 500 messages) and ER diagrams (about
  4× from 500 entities) and narrowest for flowcharts, where it falls from about 2× at 500 nodes
  to 1.3 to 1.4× at 1,000 and 2,000: naiad's flowchart drawing looks nodes up by scanning,
  which grows with the square of the size.
- Peak heap memory stays small: at most about 7 MB for the 500-node inputs (a state diagram,
  where the layered layout's long-edge dummies dominate; upstream caps them at 20,000).
- Against **mermaid 12**, the release in use today, which needs a browser, naiad is 40 to
  several thousand times faster (2 minutes for a 500-state diagram in mermaid 12, 19 ms in
  naiad), and a one-shot render with naiad's CLI takes milliseconds where `mmdc` takes seconds
  (browser start-up).
- From the other languages the same render costs a little more, mostly per call: Python
  1.1× Rust on the corpus, WASM in Node 1.3×, and Elixir 1.5× (the NIF renders on a dirty CPU
  scheduler, so it never blocks the BEAM's schedulers); on the 2,000-node inputs all three are
  within the noise of Rust, WASM aside (1.0 to 1.6×). The CLI starts a process per diagram,
  about 4 to 5 ms for a small one (see the last table).
- The other Rust renderers are fast on small inputs but scale worse: mermaid-rs-renderer takes
  35 s on a 500-node flowchart and crashes (stack overflow) on one corpus input, and merman
  refuses larger graphs under its default layout budget. Neither reproduces Mermaid's output,
  and both fail some corpus inputs.

## Results

<!-- results:start -->
Measured 2026-11-16 on Intel(R) Xeon(R) Processor @ 2.10GHz (4 threads, 16 GiB), linux 6.18.44-fc-v470, rustc 1.97.0 (2d8144b78 2026-07-07), Node v22.23.4. naiad at 9ebfabf (the last commit to change crates/). Versions: mermaid 13 13.0.0-alpha.3, mermaid 12 12.3.0, mermaid-rs-renderer 0.3.1, merman 0.10.0-alpha.2.

Each cell is the median time of one render, and in brackets how many times slower than
naiad (Rust) on the same inputs. ¹ marks a cell where the renderer failed some inputs naiad
renders; those inputs are left out of both sides of the ratio.

### Corpus, by diagram type

Geometric mean over the conformance corpus inputs of each type (small feature tests).

| diagram (inputs) | naiad (Rust) | naiad (WASM, Node) | mermaid 13 (Node) | mermaid 12 (Chromium) | mermaid-rs-renderer | merman |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| agentflow (60) | 85.5 µs | 111 µs (1.3×) | 68.6 µs (0.8×) | 30.9 ms (357×) ¹ | 3.13 ms (37×) | 828 µs (9.6×) ¹ |
| architecture (51) | 49.4 µs | 74.9 µs (1.5×) | 94.5 µs (1.9×) | 30.3 ms (597×) ¹ | 49.7 µs (1.0×) ¹ | 195 µs (4.0×) ¹ |
| block (48) | 78.7 µs | 96.1 µs (1.2×) | 75.9 µs (1.0×) | 32.4 ms (464×) ¹ | 51.6 µs (0.7×) ¹ | 141 µs (2.0×) ¹ |
| c4 (44) | 55.7 µs | 82.1 µs (1.5×) | 94.6 µs (1.7×) | 16.4 ms (269×) ¹ | 86.9 µs (1.6×) ¹ | 218 µs (3.8×) ¹ |
| class (33) | 80.2 µs | 112 µs (1.4×) | 109 µs (1.4×) | 44.6 ms (557×) | 162 µs (2.0×) ¹ | 672 µs (8.4×) |
| cynefin (32) | 54.9 µs | 78.7 µs (1.4×) | 103 µs (1.9×) | 5.77 ms (105×) | 976 µs (18×) | 94.0 µs (1.7×) |
| er (35) | 76.3 µs | 98.0 µs (1.3×) | 95.0 µs (1.2×) | 33.1 ms (434×) | 1.06 ms (14×) | 531 µs (6.9×) ¹ |
| eventmodeling (34) | 42.2 µs | 57.1 µs (1.4×) | 65.9 µs (1.6×) | 5.68 ms (135×) | – | 515 µs (12×) |
| flowchart (54) | 109 µs | 128 µs (1.2×) | 101 µs (0.9×) | 35.5 ms (327×) ¹ | 1.67 ms (15×) | 970 µs (8.9×) |
| gantt (82) | 71.4 µs | 92.2 µs (1.3×) | 97.5 µs (1.4×) | 5.99 ms (84×) ¹ | 62.6 µs (0.9×) ¹ | 85.6 µs (1.2×) ¹ |
| gitGraph (48) | 53.3 µs | 66.4 µs (1.2×) | 59.3 µs (1.1×) | 10.6 ms (199×) | 44.2 µs (0.8×) | 110 µs (2.1×) |
| info (17) | 10.6 µs | 15.3 µs (1.4×) | 9.48 µs (0.9×) | 2.56 ms (243×) | – | 58.8 µs (5.6×) |
| ishikawa (44) | 25.8 µs | 33.9 µs (1.3×) | 37.8 µs (1.5×) | 5.55 ms (215×) | 696 µs (42×) ¹ | 75.4 µs (2.9×) ¹ |
| journey (30) | 38.3 µs | 46.6 µs (1.2×) | 53.0 µs (1.4×) | 5.86 ms (153×) | 43.0 µs (1.1×) | 74.8 µs (2.0×) |
| kanban (46) | 26.8 µs | 34.6 µs (1.3×) | 28.0 µs (1.0×) | 14.4 ms (539×) | 32.1 µs (1.2×) ¹ | 185 µs (6.9×) ¹ |
| mindmap (37) | 92.5 µs | 96.2 µs (1.0×) | 60.8 µs (0.7×) | 24.2 ms (262×) | 66.5 µs (0.7×) | 759 µs (8.2×) ¹ |
| packet (35) | 32.4 µs | 41.4 µs (1.3×) | 29.5 µs (0.9×) | 3.90 ms (121×) | 81.2 µs (2.5×) | 60.5 µs (1.9×) |
| pie (16) | 39.7 µs | 46.8 µs (1.2×) | 35.9 µs (0.9×) | 4.43 ms (111×) | 39.9 µs (1.0×) | 78.8 µs (2.0×) |
| quadrant (28) | 43.2 µs | 52.2 µs (1.2×) | 45.2 µs (1.0×) | 5.00 ms (116×) | 26.6 µs (0.6×) | 90.3 µs (2.0×) ¹ |
| radar (66) | 35.1 µs | 43.6 µs (1.2×) | 34.7 µs (1.0×) | 4.85 ms (138×) | 28.8 µs (0.8×) | 76.3 µs (2.2×) ¹ |
| railroad (46) | 44.4 µs | 58.0 µs (1.3×) | 49.6 µs (1.1×) | 7.03 ms (159×) ¹ | 2.81 ms (65×) ¹ | 102 µs (2.3×) ¹ |
| requirement (45) | 82.8 µs | 97.7 µs (1.2×) | 95.5 µs (1.2×) | 37.2 ms (438×) ¹ | 177 µs (2.1×) ¹ | 691 µs (7.8×) ¹ |
| sankey (44) | 27.7 µs | 39.8 µs (1.4×) | 42.8 µs (1.5×) | 6.02 ms (218×) | 46.2 µs (1.7×) ¹ | 83.8 µs (3.0×) |
| sequence (45) | 72.1 µs | 91.9 µs (1.3×) | 94.4 µs (1.3×) | 14.1 ms (195×) | 221 µs (3.2×) ¹ | 543 µs (7.5×) |
| state (32) | 114 µs | 133 µs (1.2×) | 108 µs (1.0×) | 45.6 ms (400×) | 406 µs (3.6×) | 797 µs (7.0×) |
| swimlane (80) | 887 µs | 1.21 ms (1.4×) | 1.50 ms (1.7×) | 34.7 ms (41×) ¹ | 8.81 ms (9.9×) | 2.06 ms (2.4×) ¹ |
| timeline (32) | 51.3 µs | 72.3 µs (1.4×) | 63.1 µs (1.2×) | 7.00 ms (136×) | 39.5 µs (0.8×) ¹ | 99.8 µs (1.9×) |
| treeView (75) | 17.7 µs | 26.2 µs (1.5×) | 25.1 µs (1.4×) | 4.23 ms (240×) | 955 µs (54×) ¹ | 56.1 µs (3.1×) ¹ |
| treemap (53) | 41.2 µs | 51.8 µs (1.3×) | 35.9 µs (0.9×) | 6.19 ms (150×) | 59.4 µs (1.4×) | 78.3 µs (1.8×) ¹ |
| usecase (45) | 87.3 µs | 100 µs (1.1×) | 110 µs (1.3×) | 35.3 ms (404×) | 10.9 ms (124×) | 477 µs (5.5×) |
| venn (60) | 113 µs | 137 µs (1.2×) | 299 µs (2.7×) | 6.46 ms (52×) ¹ | 391 µs (3.5×) | 349 µs (3.0×) ¹ |
| wardley (40) | 33.3 µs | 47.5 µs (1.4×) | 50.0 µs (1.5×) | 5.49 ms (165×) | 2.21 ms (66×) | 60.3 µs (1.8×) ¹ |
| xychart (48) | 56.7 µs | 76.9 µs (1.4×) | 111 µs (2.0×) | 7.27 ms (128×) | 35.3 µs (0.6×) | 135 µs (2.4×) |
| **all (1485)** | **60.6 µs** | **78.7 µs (1.3×)** | **76.9 µs (1.3×)** | **11.5 ms (193×) ¹** | **240 µs (3.8×) ¹** | **207 µs (3.4×) ¹** |

### Generated diagrams, by size

n nodes, messages, classes, states or entities (`bench/cases.mjs`).

| diagram | naiad (Rust) | naiad (WASM, Node) | mermaid 13 (Node) | mermaid 12 (Chromium) | mermaid-rs-renderer | merman |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| flowchart 10 | 208 µs | 366 µs (1.8×) | 436 µs (2.1×) | 59.5 ms (287×) | 70.6 ms (340×) | 1.19 ms (5.7×) |
| flowchart 50 | 1.00 ms | 1.30 ms (1.3×) | 1.78 ms (1.8×) | 231 ms (231×) | 854 ms (854×) | 5.92 ms (5.9×) |
| flowchart 200 | 4.15 ms | 5.43 ms (1.3×) | 10.5 ms (2.5×) | 808 ms (195×) | 4.46 s (1075×) | – |
| flowchart 500 | 10.5 ms | 12.8 ms (1.2×) | 21.9 ms (2.1×) | 2.55 s (242×) | 35.4 s (3364×) | – |
| flowchart 1000 | 35.6 ms | 32.7 ms (0.9×) | 47.2 ms (1.3×) | 7.35 s (206×) | – | – |
| flowchart 2000 | 81.8 ms | 101 ms (1.2×) | 117 ms (1.4×) | 26.1 s (320×) | – | – |
| sequence 10 | 94.7 µs | 143 µs (1.5×) | 146 µs (1.5×) | 17.2 ms (182×) | 841 µs (8.9×) | 562 µs (5.9×) |
| sequence 50 | 313 µs | 472 µs (1.5×) | 646 µs (2.1×) | 98.8 ms (316×) | 9.49 ms (30×) | 976 µs (3.1×) |
| sequence 200 | 929 µs | 1.49 ms (1.6×) | 3.19 ms (3.4×) | 216 ms (232×) | 107 ms (115×) | 2.28 ms (2.4×) |
| sequence 500 | 2.19 ms | 3.66 ms (1.7×) | 11.3 ms (5.2×) | 506 ms (231×) | 684 ms (313×) | 5.49 ms (2.5×) |
| sequence 1000 | 4.24 ms | 7.01 ms (1.7×) | 29.4 ms (6.9×) | 1.11 s (262×) | 2.99 s (706×) | 17.5 ms (4.1×) |
| sequence 2000 | 8.76 ms | 14.3 ms (1.6×) | 35.3 ms (4.0×) | 2.28 s (261×) | 11.3 s (1294×) | 17.3 ms (2.0×) |
| class 10 | 315 µs | 457 µs (1.4×) | 934 µs (3.0×) | 164 ms (521×) | 3.88 ms (12×) | 1.63 ms (5.2×) |
| class 50 | 1.62 ms | 2.07 ms (1.3×) | 4.66 ms (2.9×) | 785 ms (483×) | 51.7 ms (32×) | 7.39 ms (4.6×) |
| class 200 | 7.45 ms | 7.37 ms (1.0×) | 18.4 ms (2.5×) | 3.28 s (440×) | 770 ms (103×) | – |
| class 500 | 15.0 ms | 19.1 ms (1.3×) | 43.2 ms (2.9×) | 8.49 s (567×) | 5.45 s (363×) | – |
| class 1000 | 37.1 ms | 42.8 ms (1.2×) | 97.7 ms (2.6×) | 20.6 s (555×) | 35.3 s (950×) | – |
| class 2000 | 92.4 ms | 102 ms (1.1×) | 278 ms (3.0×) | – | – | – |
| state 10 | 297 µs | 464 µs (1.6×) | 504 µs (1.7×) | 116 ms (392×) | 5.64 ms (19×) | 1.56 ms (5.2×) |
| state 50 | 1.27 ms | 2.53 ms (2.0×) | 2.47 ms (1.9×) | 546 ms (430×) | 133 ms (105×) | 19.6 ms (15×) |
| state 200 | 8.11 ms | 6.64 ms (0.8×) | 18.4 ms (2.3×) | 5.44 s (671×) | 1.58 s (195×) | – |
| state 500 | 19.4 ms | 24.0 ms (1.2×) | 47.3 ms (2.4×) | 121 s (6225×) | 9.80 s (505×) | – |
| state 1000 | 25.5 ms | 42.9 ms (1.7×) | 61.2 ms (2.4×) | – | 39.4 s (1541×) | – |
| state 2000 | 46.5 ms | 48.0 ms (1.0×) | 125 ms (2.7×) | – | – | – |
| er 10 | 534 µs | 494 µs (0.9×) | 971 µs (1.8×) | 110 ms (206×) | 8.20 ms (15×) | 2.69 ms (5.0×) |
| er 50 | 2.20 ms | 1.92 ms (0.9×) | 4.31 ms (2.0×) | 471 ms (214×) | 57.4 ms (26×) | 6.92 ms (3.2×) |
| er 200 | 7.92 ms | 7.14 ms (0.9×) | 15.2 ms (1.9×) | 2.09 s (264×) | 591 ms (75×) | 43.6 ms (5.5×) |
| er 500 | 13.2 ms | 18.8 ms (1.4×) | 53.0 ms (4.0×) | 8.34 s (630×) | 8.64 s (653×) | – |
| er 1000 | 27.4 ms | 37.3 ms (1.4×) | 111 ms (4.0×) | 38.0 s (1385×) | 41.9 s (1527×) | – |
| er 2000 | 64.6 ms | 76.9 ms (1.2×) | 242 ms (3.7×) | – | – | – |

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
| corpus: agentflow (60) | 85.5 µs | 95.9 µs (1.1×) | 117 µs (1.4×) | 111 µs (1.3×) |
| corpus: architecture (51) | 49.4 µs | 61.4 µs (1.2×) | 87.2 µs (1.8×) | 74.9 µs (1.5×) |
| corpus: block (48) | 78.7 µs | 85.0 µs (1.1×) | 128 µs (1.6×) | 96.1 µs (1.2×) |
| corpus: c4 (44) | 55.7 µs | 66.6 µs (1.2×) | 92.8 µs (1.7×) | 82.1 µs (1.5×) |
| corpus: class (33) | 80.2 µs | 94.3 µs (1.2×) | 118 µs (1.5×) | 112 µs (1.4×) |
| corpus: cynefin (32) | 54.9 µs | 58.6 µs (1.1×) | 96.7 µs (1.8×) | 78.7 µs (1.4×) |
| corpus: er (35) | 76.3 µs | 82.1 µs (1.1×) | 122 µs (1.6×) | 98.0 µs (1.3×) |
| corpus: eventmodeling (34) | 42.2 µs | 46.8 µs (1.1×) | 83.1 µs (2.0×) | 57.1 µs (1.4×) |
| corpus: flowchart (54) | 109 µs | 113 µs (1.0×) | 163 µs (1.5×) | 128 µs (1.2×) |
| corpus: gantt (82) | 71.4 µs | 75.4 µs (1.1×) | 113 µs (1.6×) | 92.2 µs (1.3×) |
| corpus: gitGraph (48) | 53.3 µs | 58.7 µs (1.1×) | 81.2 µs (1.5×) | 66.4 µs (1.2×) |
| corpus: info (17) | 10.6 µs | 14.5 µs (1.4×) | 27.5 µs (2.6×) | 15.3 µs (1.4×) |
| corpus: ishikawa (44) | 25.8 µs | 28.3 µs (1.1×) | 44.5 µs (1.7×) | 33.9 µs (1.3×) |
| corpus: journey (30) | 38.3 µs | 40.9 µs (1.1×) | 44.7 µs (1.2×) | 46.6 µs (1.2×) |
| corpus: kanban (46) | 26.8 µs | 29.7 µs (1.1×) | 36.2 µs (1.4×) | 34.6 µs (1.3×) |
| corpus: mindmap (37) | 92.5 µs | 88.5 µs (1.0×) | 95.4 µs (1.0×) | 96.2 µs (1.0×) |
| corpus: packet (35) | 32.4 µs | 34.4 µs (1.1×) | 39.8 µs (1.2×) | 41.4 µs (1.3×) |
| corpus: pie (16) | 39.7 µs | 41.1 µs (1.0×) | 47.9 µs (1.2×) | 46.8 µs (1.2×) |
| corpus: quadrant (28) | 43.2 µs | 44.5 µs (1.0×) | 50.8 µs (1.2×) | 52.2 µs (1.2×) |
| corpus: radar (66) | 35.1 µs | 36.0 µs (1.0×) | 41.8 µs (1.2×) | 43.6 µs (1.2×) |
| corpus: railroad (46) | 44.4 µs | 45.9 µs (1.0×) | 52.6 µs (1.2×) | 58.0 µs (1.3×) |
| corpus: requirement (45) | 82.8 µs | 92.5 µs (1.1×) | 93.4 µs (1.1×) | 97.7 µs (1.2×) |
| corpus: sankey (44) | 27.7 µs | 31.2 µs (1.1×) | 36.1 µs (1.3×) | 39.8 µs (1.4×) |
| corpus: sequence (45) | 72.1 µs | 76.6 µs (1.1×) | 86.6 µs (1.2×) | 91.9 µs (1.3×) |
| corpus: state (32) | 114 µs | 120 µs (1.1×) | 124 µs (1.1×) | 133 µs (1.2×) |
| corpus: swimlane (80) | 887 µs | 981 µs (1.1×) | 1.05 ms (1.2×) | 1.21 ms (1.4×) |
| corpus: timeline (32) | 51.3 µs | 67.7 µs (1.3×) | 67.1 µs (1.3×) | 72.3 µs (1.4×) |
| corpus: treeView (75) | 17.7 µs | 21.3 µs (1.2×) | 38.9 µs (2.2×) | 26.2 µs (1.5×) |
| corpus: treemap (53) | 41.2 µs | 42.3 µs (1.0×) | 80.3 µs (1.9×) | 51.8 µs (1.3×) |
| corpus: usecase (45) | 87.3 µs | 89.2 µs (1.0×) | 106 µs (1.2×) | 100 µs (1.1×) |
| corpus: venn (60) | 113 µs | 116 µs (1.0×) | 154 µs (1.4×) | 137 µs (1.2×) |
| corpus: wardley (40) | 33.3 µs | 37.0 µs (1.1×) | 79.9 µs (2.4×) | 47.5 µs (1.4×) |
| corpus: xychart (48) | 56.7 µs | 60.9 µs (1.1×) | 104 µs (1.8×) | 76.9 µs (1.4×) |
| **corpus: all (1485)** | **60.6 µs** | **66.2 µs (1.1×)** | **89.1 µs (1.5×)** | **78.7 µs (1.3×)** |
| flowchart 10 | 208 µs | 241 µs (1.2×) | 326 µs (1.6×) | 366 µs (1.8×) |
| flowchart 2000 | 81.8 ms | 79.2 ms (1.0×) | 79.6 ms (1.0×) | 101 ms (1.2×) |
| sequence 10 | 94.7 µs | 112 µs (1.2×) | 133 µs (1.4×) | 143 µs (1.5×) |
| sequence 2000 | 8.76 ms | 12.6 ms (1.4×) | 11.0 ms (1.3×) | 14.3 ms (1.6×) |
| class 10 | 315 µs | 358 µs (1.1×) | 410 µs (1.3×) | 457 µs (1.4×) |
| class 2000 | 92.4 ms | 83.0 ms (0.9×) | 98.6 ms (1.1×) | 102 ms (1.1×) |
| state 10 | 297 µs | 316 µs (1.1×) | 440 µs (1.5×) | 464 µs (1.6×) |
| state 2000 | 46.5 ms | 42.4 ms (0.9×) | 46.7 ms (1.0×) | 48.0 ms (1.0×) |
| er 10 | 534 µs | 387 µs (0.7×) | 480 µs (0.9×) | 494 µs (0.9×) |
| er 2000 | 64.6 ms | 56.3 ms (0.9×) | 64.0 ms (1.0×) | 76.9 ms (1.2×) |

### Inputs rendered

Corpus inputs each renderer renders without an error (upstream mermaid 13 renders all).

| naiad (Rust) | naiad (WASM, Node) | mermaid 13 (Node) | mermaid 12 (Chromium) | mermaid-rs-renderer | merman |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1485 / 1485 | 1485 / 1485 | 1485 / 1485 | 1449 / 1485 | 1370 / 1485 | 1436 / 1485 |

### One-shot command line

Wall time of one process per diagram, start-up included.

| input | naiad-cli | mmdr-cli | merman-cli | mmdc |
| --- | ---: | ---: | ---: | ---: |
| corpus/flowchart/basic | 4.63 ms | 32.1 ms | 14.1 ms | 1.51 s |
| corpus/sequence/basic | 4.20 ms | 5.39 ms | 12.7 ms | 1.14 s |
| scaled/flowchart-200 | 9.36 ms | 4.77 s | – | 2.85 s |
| scaled/class-200 | 11.9 ms | 790 ms | – | 5.70 s |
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
