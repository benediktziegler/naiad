# Diagram types

Every diagram type Mermaid 13 ships, and how each is checked against it.

| Diagram    | Status                                                 |
| ---------- | ------------------------------------------------------ |
| pie        | Renders; matches upstream byte for byte on the corpus  |
| flowchart  | Renders; matches upstream byte for byte on the corpus and on thousands of generated graphs |
| sequence   | Renders; matches upstream byte for byte on the corpus and on thousands of generated diagrams |
| class      | Renders; matches upstream byte for byte on the corpus and on thousands of generated diagrams |
| state      | Renders; matches upstream byte for byte on the corpus and on thousands of generated diagrams |
| er         | Renders; matches upstream byte for byte on the corpus and on thousands of generated diagrams |
| journey    | Renders; matches upstream byte for byte on the corpus and on thousands of generated diagrams |
| timeline   | Renders; matches upstream byte for byte on the corpus and on thousands of generated diagrams |
| quadrant   | Renders; matches upstream byte for byte on the corpus and on thousands of generated diagrams |
| info       | Renders, as SVG and text; matches upstream byte for byte on the corpus and on 227 generated parse cases |
| packet     | Renders, as SVG and text; matches upstream byte for byte on the corpus and on 251 generated parse cases |
| sankey     | Renders as SVG; matches upstream byte for byte on the corpus and on 260 generated parse cases |
| cynefin    | Renders as SVG (`cynefin-beta`); matches upstream byte for byte on the corpus and on 264 generated parse cases |
| radar      | Renders as SVG (`radar-beta`); matches upstream byte for byte on the corpus and on 336 generated parse cases |
| mindmap    | Renders as SVG, with the tree and layered layouts; matches upstream byte for byte on the corpus and on 355 generated parse cases; `::icon()` draws a glyph from the `iconPacks`, else is shown as written |
| treemap    | Renders as SVG; matches upstream byte for byte on the corpus, on 342 generated parse cases and on 3,000 generated treemaps |
| kanban     | Renders, as SVG and text; matches upstream byte for byte on the corpus and on 373 generated parse cases |
| gitGraph   | Renders as SVG; matches upstream byte for byte on the corpus, on 366 generated parse cases and on 1,500 generated graphs |
| xychart    | Renders as SVG; matches upstream byte for byte on the corpus, on 365 generated parse cases and on 4,000 generated charts |
| venn       | Renders as SVG (`venn-beta`); matches upstream byte for byte on the corpus, on 354 generated parse cases and on 3,600 generated diagrams |
| gantt      | Renders as SVG, scheduled at 2000-01-01T00:00:00Z in UTC; matches upstream byte for byte on the corpus, on 334 generated parse cases and on 4,000 generated charts |
| wardley    | Renders as SVG (`wardley-beta`); matches upstream byte for byte on the corpus, on 440 generated parse cases and on 4,000 generated maps |
| ishikawa   | Renders, as SVG and text; matches upstream byte for byte on the corpus, on 337 generated parse cases and on 4,500 generated diagrams |
| eventmodeling | Renders as SVG; matches upstream byte for byte on the corpus, on 475 generated parse cases and on 3,500 generated models |
| treeView   | Renders, as SVG and text (`treeView-beta`, indented and box-drawn trees); matches upstream byte for byte on the corpus, on 485 generated parse cases and on 6,000 generated trees; icons other than the built-in folder and file come from the `iconPacks`, else leave their slot empty with a warning |
| requirement | Renders, as SVG and text; matches upstream byte for byte on the corpus, on 495 generated parse cases and on 1,500 generated diagrams (SVG, text and warnings) |
| railroad   | Renders, as SVG and text (`railroad-beta`, `railroad-ebnf-beta`, `railroad-abnf-beta`, `railroad-peg-beta`); matches upstream byte for byte on the corpus, on 690 generated parse cases and on 1,500 generated diagrams (SVG and text) |
| block      | Renders, as SVG and text (`block-beta`, `block`); matches upstream byte for byte on the corpus, on 680 generated parse cases and on 3,000 generated diagrams (SVG and text) |
| c4         | Renders, as SVG and text (`C4Context`, `C4Container`, `C4Component`, `C4Dynamic`, `C4Deployment`); matches upstream byte for byte on the corpus, on 668 generated parse cases and on 3,250 generated diagrams (SVG and text) |
| c4beta     | Renders, as SVG and text (`c4-beta`, new in Mermaid 13, config section `c4beta`); matches upstream byte for byte on the corpus, on 904 generated parse cases and on 6,400 generated diagrams (SVG, text and warnings) |
| usecase    | Renders, as SVG and text (`usecase-beta`); matches upstream byte for byte on the corpus, on 714 generated parse cases and on 3,500 generated diagrams (SVG and text); icon actors draw their frame alone with a warning |
| agentflow  | Renders, as SVG and text (`agentflow-beta`); matches upstream byte for byte on the corpus, on 697 generated parse cases and on 2,500 generated diagrams (SVG and text) |
| json       | Renders, as SVG and text (`json`, `json-beta`, `yaml`, `yaml-beta`; new in Mermaid 13, config section `json`); matches upstream byte for byte on the corpus, on 881 JSON and 849 YAML generated parse cases and on 15,000 generated JSON and 9,500 generated YAML diagrams (SVG, text and warnings) |
| zenuml     | Renders as SVG (`zenuml`, no `-beta` form; no text output yet, which Mermaid 13.0.0 added; config section `zenuml`); matches upstream byte for byte on the 47-case corpus and 23 configured cases, and on the 189 generated parse cases |
| architecture | Renders as SVG (`architecture-beta`, laid out by core's `compass` engine, or the layered one with `layout: layered`); matches upstream byte for byte on the corpus, on 471 generated parse cases and on 4,500 generated diagrams (SVG and warnings); icons other than the built-in pack come from the `iconPacks`, else draw its `?` square with a warning |
| swimlane   | Renders, as SVG and text (`swimlane-beta`: a flowchart on core's `swimlane` layout, which any graph diagram may pick with `layout: swimlane`); matches upstream byte for byte on the corpus; past 200 nodes and edge labels or 120 edges the layout fails (upstream takes minutes well below that) |

Graph diagrams (flowchart, swimlane, class, state, ER, requirement, use case, agentflow, JSON,
mindmap and architecture) also draw with [`layout: grid`](layouts.md), byte for byte as Mermaid
with `@mermaid-js/layout-grid`.

Each ported file's header lists what it leaves out.

## Experimental diagrams

Before Mermaid v13 shipped every diagram type Mermaid 12 has, naiad drew the missing ones from
Mermaid 12 as experimental diagrams. Since `13.0.0-alpha.3` every type is ported from v13, so
none is left; the `experimental` cargo feature remains, empty, so that builds asking for it
still build.
