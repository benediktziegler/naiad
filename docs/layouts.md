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

Text output always uses `layered`.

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
as before.
