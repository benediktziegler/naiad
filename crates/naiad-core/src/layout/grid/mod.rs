// Ported from @mermaid-js/layout-grid 13.0.0, `src/grid.ts` and
// `src/engine.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `grid` engine (D877, D879), Mermaid's `layout: grid`: each node and group sits in the
//! cell its placement names ([`LayoutPlacement`], or the section's `placements`), or in the next
//! free one; tracks are collapsed; each group is a grid of its own; siblings that name one cell
//! stack in it. Routes are at right angles and run around every node, every group that holds
//! neither end and every group title.
//!
//! The graph's direction does not turn the grid, and its spacing, routing, width budget,
//! alignments, sides and ports are not read.

mod apart;
mod avoid;
mod cells;
mod check;
mod curve;
mod edges;
mod frame;
mod labels;
mod lattice;
mod lines;
mod loops;
mod placements;
mod ports;
mod router;
mod scene;
mod search;
mod settings;

use std::collections::{HashMap, HashSet};

use serde_json::Value;

pub use placements::{
    Coordinate, HorizontalAlign, LayoutPlacement, VerticalAlign, set_placement_keys,
};

use super::{
    LayoutError, LayoutGraph, LayoutGroup, LayoutModel, LayoutModelEdge, LayoutModelGroup,
    LayoutModelNode, Point, RoutePoint, Size, title_low,
};
use crate::Diagnostic;
use crate::jsnum::{max, min};
use cells::{Item, assign_cells};
use frame::{Frame, Insets, Labelled, layout_frame};
use placements::GridPlacement;
pub use router::Limits;
use router::{Placing, Routed, Routing};
pub(super) use scene::{Placed, PlacedBoxes, Rect, by_depth, group_title_centre, rect_at};
pub use settings::GridSection;
use settings::{GridSettings, grid_settings};

/// Room between a group's padding and its content, on every side, that v12 keeps for routes
/// (`GROUP_ROUTING_GUTTER`).
const GUTTER: f64 = 24.0;

/// Each group's depth (0 at the top level) and the container each item sits in.
pub(super) struct Nesting {
    pub depth: Vec<usize>,
    /// The group each group and each node is in.
    pub groups: Vec<Option<usize>>,
    pub nodes: Vec<Option<usize>>,
}

/// Walks up without recursion, so deep nesting does not overflow the stack; a group that holds
/// itself fails.
pub(super) fn nesting(graph: &LayoutGraph) -> Result<Nesting, LayoutError> {
    let index: HashMap<&str, usize> = graph
        .groups
        .iter()
        .enumerate()
        .map(|(k, g)| (g.id.as_str(), k))
        .collect();
    // A parent that is no group is the top level.
    let container = |parent: &Option<String>| parent.as_deref().and_then(|p| index.get(p).copied());
    let groups: Vec<Option<usize>> = graph.groups.iter().map(|g| container(&g.parent)).collect();
    let mut depth: Vec<Option<usize>> = vec![None; groups.len()];
    for g in 0..groups.len() {
        let mut path = Vec::new();
        let mut on_path = HashSet::new();
        let mut at = Some(g);
        while let Some(k) = at.filter(|&k| depth[k].is_none()) {
            if !on_path.insert(k) {
                return Err(LayoutError::new(format!(
                    "group '{}' is nested inside itself",
                    graph.groups[k].id
                )));
            }
            path.push(k);
            at = groups[k];
        }
        let first = at.and_then(|k| depth[k]).map_or(0, |d| d + 1);
        for (i, k) in path.into_iter().rev().enumerate() {
            depth[k] = Some(first + i);
        }
    }
    Ok(Nesting {
        depth: depth.into_iter().map(|d| d.unwrap_or(0)).collect(),
        nodes: graph.nodes.iter().map(|n| container(&n.parent)).collect(),
        groups,
    })
}

/// A group's insets (padding of at least `container_padding`, the gutter, and its title's band),
/// and how far its title's centre is from the border of the title's side and from a side border.
fn insets_of(g: &LayoutGroup, s: &GridSettings) -> (Insets, f64, f64) {
    let p = g.padding;
    let pad = |v: f64| max(v, s.container_padding);
    let title = g.title.unwrap_or_default();
    let band = if title.height > 0.0 {
        title.height + s.title_gap
    } else {
        0.0
    };
    let low = title_low(g);
    let (above, below) = if low { (0.0, band) } else { (band, 0.0) };
    let insets = Insets {
        left: pad(p.left) + GUTTER,
        right: pad(p.right) + GUTTER,
        top: pad(p.top) + GUTTER + above,
        bottom: pad(p.bottom) + GUTTER + below,
        min_width: title.width + pad(p.left) + pad(p.right),
    };
    let drop = pad(if low { p.bottom } else { p.top }) + title.height / 2.0;
    (insets, drop, pad(p.left))
}

/// A child of a container, by its index in the graph's nodes or groups.
#[derive(Debug, Clone, Copy)]
enum Child {
    Node(usize),
    Group(usize),
}

/// A container's children and its frame.
#[derive(Debug, Default)]
struct Container {
    children: Vec<Child>,
    frame: Frame,
    /// A group's title centre, from its top left corner.
    title: Point,
}

/// Every container laid out, the top level last: innermost groups first.
fn layout_containers(
    graph: &LayoutGraph,
    s: &GridSettings,
    nested: &Nesting,
    placements: &(Vec<GridPlacement>, Vec<GridPlacement>),
) -> Result<Vec<Container>, LayoutError> {
    let top = graph.groups.len();
    let slot = |c: Option<usize>| c.unwrap_or(top);
    let mut out: Vec<Container> = Vec::new();
    out.resize_with(top + 1, Container::default);
    // Groups before nodes, each in graph order; then, stably, by the document order a diagram
    // gives (`order`), so state composites sit among their states.
    for (k, c) in nested.groups.iter().enumerate() {
        out[slot(*c)].children.push(Child::Group(k));
    }
    for (k, c) in nested.nodes.iter().enumerate() {
        out[slot(*c)].children.push(Child::Node(k));
    }
    for c in &mut out {
        c.children.sort_by_key(|child| {
            match *child {
                Child::Node(k) => graph.nodes[k].order,
                Child::Group(k) => graph.groups[k].order,
            }
            .unwrap_or(usize::MAX)
        });
    }
    let mut labelled: Vec<Vec<Labelled<'_>>> = vec![Vec::new(); top + 1];
    let parent_of: HashMap<&str, usize> = graph
        .nodes
        .iter()
        .map(|n| n.id.as_str())
        .zip(&nested.nodes)
        .chain(
            graph
                .groups
                .iter()
                .map(|g| g.id.as_str())
                .zip(&nested.groups),
        )
        .map(|(id, c)| (id, slot(*c)))
        .collect();
    for e in &graph.edges {
        let (Some(label), false) = (e.label, e.source == e.target) else {
            continue;
        };
        let c = parent_of[e.source.as_str()];
        if c == parent_of[e.target.as_str()] {
            labelled[c].push(Labelled {
                source: &e.source,
                target: &e.target,
                label,
            });
        }
    }
    let lay = |out: &[Container], c: usize, name: &str, insets: &Insets| {
        let items: Vec<Item<'_>> = out[c]
            .children
            .iter()
            .map(|child| match *child {
                Child::Node(k) => {
                    let n = &graph.nodes[k];
                    Item {
                        id: &n.id,
                        width: n.width,
                        height: n.height,
                        placement: placements.0[k],
                    }
                }
                Child::Group(k) => Item {
                    id: &graph.groups[k].id,
                    width: out[k].frame.width,
                    height: out[k].frame.height,
                    placement: placements.1[k],
                },
            })
            .collect();
        let cells = assign_cells(&items, s, name)?;
        Ok(layout_frame(&cells, &items, &labelled[c], insets, s))
    };
    for k in by_depth(&nested.depth, true) {
        let g = &graph.groups[k];
        let (insets, drop, inset) = insets_of(g, s);
        let frame = lay(&out, k, &format!("group \"{}\"", g.id), &insets)?;
        let size = Size {
            width: frame.width,
            height: frame.height,
        };
        out[k].title = group_title_centre(g, size, drop, inset);
        out[k].frame = frame;
    }
    out[top].frame = lay(&out, top, "the diagram", &Insets::default())?;
    Ok(out)
}

/// The boxes of every node and group, from the top level down, at their final places.
fn place(graph: &LayoutGraph, laid: &[Container], depth: &[usize]) -> PlacedBoxes {
    let mut out = PlacedBoxes {
        nodes: vec![Placed::default(); graph.nodes.len()],
        groups: vec![Placed::default(); graph.groups.len()],
    };
    let enter = |c: &Container, corner: Point, out: &mut PlacedBoxes| {
        for (child, at) in c.children.iter().zip(&c.frame.centres) {
            let at = Point {
                x: corner.x + at.x,
                y: corner.y + at.y,
            };
            match *child {
                Child::Node(k) => {
                    let n = &graph.nodes[k];
                    out.nodes[k] = Placed {
                        at,
                        size: Size {
                            width: n.width,
                            height: n.height,
                        },
                        title: Point::default(),
                    };
                }
                Child::Group(k) => {
                    let size = Size {
                        width: laid[k].frame.width,
                        height: laid[k].frame.height,
                    };
                    out.groups[k] = Placed {
                        at,
                        size,
                        title: Point {
                            x: at.x - size.width / 2.0 + laid[k].title.x,
                            y: at.y - size.height / 2.0 + laid[k].title.y,
                        },
                    };
                }
            }
        }
    };
    enter(&laid[graph.groups.len()], Point::default(), &mut out);
    for k in by_depth(depth, false) {
        let r = rect_at(out.groups[k].at, out.groups[k].size);
        enter(&laid[k], Point { x: r.x0, y: r.y0 }, &mut out);
    }
    out
}

/// The drawing, moved so that it starts at the diagram padding, and sized to hold every box,
/// route and label.
fn frame_drawing(graph: &LayoutGraph, placed: &PlacedBoxes, edges: Vec<Routed>) -> LayoutModel {
    let pad = graph.diagram_padding.unwrap_or(0.0);
    let mut all = Rect {
        x0: f64::INFINITY,
        y0: f64::INFINITY,
        x1: f64::NEG_INFINITY,
        y1: f64::NEG_INFINITY,
    };
    let mut take = |at: Point, size: Size| {
        let r = rect_at(at, size);
        all.x0 = min(all.x0, r.x0);
        all.y0 = min(all.y0, r.y0);
        all.x1 = max(all.x1, r.x1);
        all.y1 = max(all.y1, r.y1);
    };
    for b in placed.nodes.iter().chain(&placed.groups) {
        take(b.at, b.size);
    }
    for (g, b) in graph.groups.iter().zip(&placed.groups) {
        if let Some(size) = g.title {
            take(b.title, size);
        }
    }
    for (e, m) in graph.edges.iter().zip(&edges) {
        for p in &m.points {
            take(Point { x: p.x, y: p.y }, Size::default());
        }
        for (at, size) in [
            (m.label, e.label),
            (m.start_label, e.start_label),
            (m.end_label, e.end_label),
        ] {
            if let (Some(at), Some(size)) = (at, size) {
                take(at, size);
            }
        }
    }
    let empty = all.x0 > all.x1;
    let (dx, dy) = if empty {
        (0.0, 0.0)
    } else {
        (pad - all.x0, pad - all.y0)
    };
    let (width, height) = if empty {
        (0.0, 0.0)
    } else {
        (all.x1 - all.x0, all.y1 - all.y0)
    };
    let moved = |p: Point| Point {
        x: p.x + dx,
        y: p.y + dy,
    };
    LayoutModel {
        width: width + 2.0 * pad,
        height: height + 2.0 * pad,
        nodes: graph
            .nodes
            .iter()
            .zip(&placed.nodes)
            .map(|(n, b)| {
                let at = moved(b.at);
                LayoutModelNode {
                    id: n.id.clone(),
                    x: at.x,
                    y: at.y,
                    width: b.size.width,
                    height: b.size.height,
                }
            })
            .collect(),
        groups: graph
            .groups
            .iter()
            .zip(&placed.groups)
            .map(|(g, b)| {
                let at = moved(b.at);
                LayoutModelGroup {
                    id: g.id.clone(),
                    x: at.x,
                    y: at.y,
                    width: b.size.width,
                    height: b.size.height,
                    title: moved(b.title),
                }
            })
            .collect(),
        edges: graph
            .edges
            .iter()
            .zip(edges)
            .map(|(e, m)| LayoutModelEdge {
                id: e.id.clone(),
                points: m
                    .points
                    .into_iter()
                    .map(|p| RoutePoint {
                        x: p.x + dx,
                        y: p.y + dy,
                        axis: p.axis,
                    })
                    .collect(),
                label: m.label.map(moved),
                start_label: m.start_label.map(moved),
                end_label: m.end_label.map(moved),
                ports: m.ports,
                curve: None,
                radius: None,
            })
            .collect(),
        direction: graph.direction,
        warnings: Vec::new(),
    }
}

/// Routes the edges of a placed graph, places their labels and frames the drawing.
fn route(
    graph: &LayoutGraph,
    placed: &PlacedBoxes,
    mut routing: Routing<'_>,
    warnings: &mut Vec<Diagnostic>,
) -> Result<LayoutModel, LayoutError> {
    routing.route_all(warnings)?;
    labels::place_labels(graph, placed, &mut routing.edges, &routing.loop_labels);
    avoid::avoid_labels(&mut routing, graph, placed, warnings)?;
    if routing.pinned {
        apart::separate(graph, &mut routing);
    }
    let edges = routing.edges.into_iter().flatten().collect();
    Ok(frame_drawing(graph, placed, edges))
}

/// Draws `graph` with its boxes at `placed`, for the `pinned` layout. Boxes may be anywhere, on
/// top of each other too; `via` has the points each edge is to run through. An edge
/// without a clear route is drawn straight, with a warning.
///
/// # Errors
///
/// [`LayoutError`] when the graph is malformed.
pub(super) fn draw_placed(
    graph: &LayoutGraph,
    placed: &PlacedBoxes,
    depth: &[usize],
    via: &[Vec<Point>],
    warnings: &mut Vec<Diagnostic>,
) -> Result<LayoutModel, LayoutError> {
    let limits = Limits::default();
    let routing = Routing::start(graph, placed, depth, limits, Placing::Pinned(via));
    route(graph, placed, routing, warnings)
}

/// Lays `graph` out on a grid; `section` is the `grid` config section.
///
/// # Errors
///
/// [`LayoutError`] when the graph is malformed, a placement is no cell
/// (`GRID_INVALID_COORDINATE`), siblings in one cell ask for different alignments
/// (`GRID_CELL_ALIGNMENT_CONFLICT`) or an edge has no route (`GRID_ROUTE_NOT_FOUND`).
pub fn layout_grid(graph: &LayoutGraph, section: &Value) -> Result<LayoutModel, LayoutError> {
    layout_grid_within(graph, section, Limits::default())
}

/// [`layout_grid`], the router's work bounded by `limits`.
///
/// # Errors
///
/// As [`layout_grid`].
pub fn layout_grid_within(
    graph: &LayoutGraph,
    section: &Value,
    limits: Limits,
) -> Result<LayoutModel, LayoutError> {
    let mut warnings = Vec::new();
    let placements = placements::resolve(graph, section, &mut warnings)?;
    check::check(graph)?;
    let nested = nesting(graph)?;
    let laid = layout_containers(graph, &grid_settings(section), &nested, &placements)?;
    let placed = place(graph, &laid, &nested.depth);
    let routing = Routing::start(graph, &placed, &nested.depth, limits, Placing::Grid);
    let mut model = route(graph, &placed, routing, &mut warnings)?;
    curve::draw_with(&mut model, section, &mut warnings);
    model.warnings = warnings;
    Ok(model)
}
