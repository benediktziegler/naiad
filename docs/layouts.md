# Layouts

`layout` picks the engine that places the boxes of a graph diagram: a flowchart, class, state, ER,
requirement, use case, agentflow, JSON or architecture diagram, or a mindmap. Set it in the
[diagram's config](config.md) or in the render options.

| Layout | Places boxes |
| --- | --- |
| `layered` (or `dagre`) | in ranks along the diagram's direction; the default of most diagrams |
| `compass` | on the sides the edges name; the default of architecture diagrams |
| `swimlane` | in lanes, one per top-level subgraph; the default of `swimlane-beta` |
| `tree` | in a two-sided tree; the default of mindmaps, and only for them |
| `grid` | in the rows and columns you choose |

Naiad can also place boxes [at exact positions](#placing-boxes-at-exact-positions). Text output
always uses `layered`.

## Placing boxes on a grid

With `layout: grid` a flowchart node or subgraph names its own cell. Rows and columns count from 1,
a box without a cell takes a free one, and lines are routed around the boxes.

```
---
config:
  layout: grid
---
flowchart TB
  user([User])@{ row: 1, column: 1 }
  api[API]@{ row: 1, column: 2 }
  db[(Database)]@{ row: 2, column: 2 }
  user --> api --> db
```

Other diagrams name cells in the config, by the ids in the diagram. This works in flowcharts too:

```
---
config:
  layout: grid
  grid:
    placements:
      CUSTOMER: { row: 1, column: 1 }
      ORDER: { row: 1, column: 2 }
      ADDRESS: { row: 2, column: 1 }
---
erDiagram
  CUSTOMER ||--o{ ORDER : places
  CUSTOMER }|..|{ ADDRESS : uses
```

The `grid` section also takes:

| Key | Default | |
| --- | --- | --- |
| `columns` | `0` | where boxes without a cell wrap to the next row; `0` picks |
| `rowGap`, `columnGap` | `50` | space between rows and between columns |
| `cellGap` | `20` | space between boxes that share a cell |
| `containerPadding`, `titleGap` | `20`, `8` | space inside a subgraph, and under its title |
| `horizontalAlign`, `verticalAlign` | `center` | where a box sits in its cell; a placement may set its own |
| `curve`, `edgeCornerRadius` | `rounded`, `5` | how lines are drawn |
| `lineHops` | `arc` | how a line crosses another: `arc`, `gap` or `false` |

This is Mermaid's own grid layout, so the same diagram draws the same in Mermaid once
[`@mermaid-js/layout-grid`](https://www.npmjs.com/package/@mermaid-js/layout-grid) is registered.
Mermaid without that package, and any diagram without `layout: grid`, ignores the cells and draws
as before. The one exception is a swimlane: with any other `layout`, `grid` included, Mermaid draws
it without its lanes. Mermaid 11 also refuses a state diagram that names `grid`.

## Placing boxes at exact positions

With naiad's own `pinned` layout, a flowchart or agentflow node can name the exact place of its top
left corner, in pixels. The switch is a `naiad` block in the front matter, beside `config` and not
in it. The others go where the default layout puts them and move aside where a pinned box is in the way.

```
---
naiad:
  layout: pinned
---
flowchart TB
  client[Client] --> gateway[API gateway]
  gateway --> auth[Auth] & orders[Orders]
  auth & orders --> db[(Database)]
  client@{ x: 0, y: 80 }
  gateway@{ x: 220, y: 80 }
  auth@{ x: 460, y: 0 }
  orders@{ x: 460, y: 160 }
```

- `x` and `y` are whole numbers and may be negative. A node needs both.
- The drawing starts at its margin whatever the numbers are, so what counts is where the pinned
  boxes are to each other.
- In a subgraph, `x` and `y` count from the corner of the subgraph's content. The subgraph grows
  to hold what is in it.
- Lines are routed around the boxes. Where the boxes leave no way, a line is drawn straight and
  `PINNED_ROUTE_DIRECT` says which.
- Pinned nodes that lie on each other stay where they are, with a `PINNED_NODES_OVERLAP` warning.

### Steering lines

Give an edge an id (`a e1@--> b`) to say how its line runs. Every key is optional:

```
---
naiad:
  layout: pinned
---
flowchart TB
  client[Client] e1@--> gateway[API gateway]
  gateway e2@--> auth[Auth]
  auth e3@--> db[(Database)]
  db e4@-. events .-> client
  client@{ x: 0, y: 80 }
  gateway@{ x: 220, y: 80 }
  auth@{ x: 460, y: 0 }
  db@{ x: 680, y: 70 }
  e2@{ from: top, to: left }
  e3@{ from: right, to: top }
  e4@{ from: right, to: bottom, via: [[840, 260], [40, 260]] }
```

| Key | |
| --- | --- |
| `from` | the side of the first box the line leaves by: `left`, `right`, `top` or `bottom` |
| `to` | the side of the second box it ends at |
| `via` | up to 32 points `[x, y]` it runs through, in order; `via: [40, 260]` is one point |

- `via` counts from the same corner as `x` and `y`: that of the innermost subgraph around both
  boxes, or of the whole drawing.
- Steering a line moves no box and works without pinned boxes too. A subgraph does not grow to hold
  such a line.
- A line that cannot run as asked, such as through a point inside another box, is drawn as if you
  had not asked, with a `PINNED_PATH_IGNORED` warning. `EDGE_PATH_INVALID` reports a value that is
  not a side or a list of points.
- A line from a box to itself takes a side but no points.

### In Mermaid

Mermaid draws the same source as if the `naiad` block, the positions and the line keys were not
there. That is checked against Mermaid 13 for every example in `conformance/own`, and was tested by
hand with Mermaid 11 and 12. Mermaid 13 warns `LAYOUT_PIN_IGNORED` about `x` and `y`, which are its
own syntax for layouts that can use them.

Without the `naiad` block, naiad draws what Mermaid draws, with the same warning. In a diagram that
cannot be pinned, swimlanes included, the block is ignored with a `NAIAD_LAYOUT` warning.
