# Text output

Mermaid v13 can also draw a diagram as text in character cells, for terminals, logs and code
comments, and so can naiad, with the same output: `render_ascii` in Rust, `render_ascii` in
Python and Elixir, `renderAscii` in JavaScript, `naiad_render_ascii` in C, and `naiad render -f
ascii` on the command line. Flowcharts, sequence diagrams, ER, info, packet, kanban, ishikawa, treeView, requirement,
railroad, block, C4, use case, agentflow, JSON and swimlane diagrams have a text form, the same as Mermaid's;
other types fail with `UnsupportedFormat`. Mermaid 13.0.0 also draws mindmaps, architecture,
class, state, gantt, pie, timeline, gitGraph, journey, quadrant, sankey, XY chart, event model,
radar, treemap, venn, wardley, Cynefin and ZenUML diagrams as text, and styles text cells;
naiad does not port those yet.

```
flowchart LR
  A[Start] --> B{Ready?}
  B -->|yes| C[Ship it]
  B -->|no| D[Fix] --> B
```

```text
                                     ┌─────────┐
                           ┌─ yes ──►│ Ship it │
                           │         └─────────┘
               ┌───◇────┐  │
               │        │  │
┌───────┐      │        ├──┘
│ Start ├─────►◇ Ready? ◇            ┌─────┐
└───────┘      │        ├──── no ───►│     │
               │        │◄─┐         │ Fix │
               └───◇────┘  └─────────┤     │
                                     └─────┘
```

The `ascii` options pick the characters (`"charset": "ascii"` for plain ASCII, `--charset ascii`
on the command line), the spacing (`"padding": "roomy"`) and a width to fit (`"maxWidth"`,
`--width`): the layout tightens and may turn a left-to-right drawing top-down, and a drawing
that is still wider warns `ASCII_TOO_WIDE`. Features text cannot show, such as styles and
links, are dropped with an `ASCII_DROPPED` warning.
