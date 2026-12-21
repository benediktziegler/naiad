// Ported from @mermaid-js/core 13.0.0, `src/layout/swimlane/` (`index.ts`,
// `swimlane.ts`, `layoutCore.ts`, `layoutData.ts`, `config.ts`), itself ported from Mermaid
// 12's `src/rendering-util/layout-algorithms/swimlanes/`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `swimlane` engine (D531, D535): each top-level group is a lane, and nodes outside every
//! group share a default lane, `__swimlane_default__`. Nested groups are boxes inside their
//! lane. Lanes run along the diagram's direction and each reserves its title band inside its
//! box: on top for TB and BT, on the left for LR and RL (D536). Inside them a Sugiyama
//! layering places the nodes, an orthogonal router draws the edges at right angles and clean-up
//! passes straighten them; a self-loop is a loop off one side of its node, through its label.
//! `availableWidth`, `minLen`, `grid` and groups' own `direction` are not used.
//!
//! The engine works on Mermaid 12's layout data ([`Layout`]), built from the graph and turned
//! back into a [`LayoutModel`] by [`adapter`]. Nodes are looked up by id as JavaScript's
//! `new Map(nodes.map(n => [n.id, n]))` does (the last node with an id wins).

pub mod adapter;
pub mod coords;
pub mod direction;
pub mod end_labels;
pub mod helpers;
pub mod lane_fit;
pub mod lanes;
pub mod nested_titles;
pub mod phases;
pub mod placeholder;
// The router walks parallel per-edge arrays by index, as upstream does.
#[allow(clippy::needless_range_loop)]
pub mod router;
pub mod self_loops;
pub mod terminal_reattach;
pub mod turned;

use std::collections::{HashMap, HashSet};

use super::LayoutError;
use super::types::{LayoutGraph, LayoutModel, Padding};

/// A point.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct P {
    /// x.
    pub x: f64,
    /// y.
    pub y: f64,
}

impl P {
    /// A point.
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

/// A side of a box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    /// Top.
    Top,
    /// Bottom.
    Bottom,
    /// Left.
    Left,
    /// Right.
    Right,
}

impl Side {
    /// The side's name.
    pub fn name(self) -> &'static str {
        match self {
            Side::Top => "top",
            Side::Bottom => "bottom",
            Side::Left => "left",
            Side::Right => "right",
        }
    }

    /// Whether the side runs along x (top or bottom).
    pub fn is_horizontal(self) -> bool {
        matches!(self, Side::Top | Side::Bottom)
    }

    /// The layout model's side.
    pub fn model(self) -> super::types::Side {
        match self {
            Side::Top => super::types::Side::Top,
            Side::Bottom => super::types::Side::Bottom,
            Side::Left => super::types::Side::Left,
            Side::Right => super::types::Side::Right,
        }
    }
}

/// A box by its sides.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    /// Left.
    pub left: f64,
    /// Right.
    pub right: f64,
    /// Top.
    pub top: f64,
    /// Bottom.
    pub bottom: f64,
}

/// A node of the layout data.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LNode {
    /// The id.
    pub id: String,
    /// Whether it is a group.
    pub is_group: bool,
    /// The group it is in.
    pub parent_id: Option<String>,
    /// The shape (`swimlane` for a lane, the graph node's shape, else empty).
    pub shape: String,
    /// A group's side padding (Mermaid 12's single `padding`).
    pub padding: Option<f64>,
    /// A group's whole padding box.
    pub padding_box: Option<Padding>,
    /// A group's title size.
    pub title_size: Option<(f64, f64)>,
    /// The centre.
    pub x: Option<f64>,
    /// The centre.
    pub y: Option<f64>,
    /// The width.
    pub width: Option<f64>,
    /// The height.
    pub height: Option<f64>,
    /// Whether it is an edge's label.
    pub is_edge_label: bool,
    /// Whether it only takes part in the layout.
    pub is_dummy: bool,
    /// A label node's edge's start.
    pub edge_start: String,
    /// A label node's edge's end.
    pub edge_end: String,
    /// A lane's title band.
    pub group_title_rect: Option<Rect>,
    /// Where a lane's content starts.
    pub swimlane_content_top: Option<f64>,
    /// The rank.
    pub layer: Option<usize>,
    /// The place in the rank.
    pub order: Option<usize>,
}

/// An edge of the layout data.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LEdge {
    /// The id.
    pub id: String,
    /// The start node.
    pub start: String,
    /// The end node.
    pub end: String,
    /// The label's size.
    pub label: Option<(f64, f64)>,
    /// The label node that holds its label.
    pub label_node_id: Option<String>,
    /// Whether it only takes part in the layering.
    pub is_layout_only: bool,
    /// The routed points.
    pub points: Option<Vec<P>>,
}

/// The `swimlane` config section as the engine reads it, each key by its JavaScript
/// truthiness (`None` when unset).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Tuning {
    /// `ignoreCrossLaneEdges` (default on).
    pub ignore_cross_lane_edges: Option<bool>,
    /// `optimizeRanksByCrossings` (default on).
    pub optimize_ranks_by_crossings: Option<bool>,
    /// `automaticLaneOrdering` (default off).
    pub automatic_lane_ordering: Option<bool>,
}

/// JavaScript truthiness.
fn truthy(v: &serde_json::Value) -> bool {
    use serde_json::Value as J;
    match v {
        J::Null => false,
        J::Bool(b) => *b,
        J::Number(n) => n.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        J::String(s) => !s.is_empty(),
        J::Array(_) | J::Object(_) => true,
    }
}

/// The `swimlane` config section as written, every key optional and kept as its JSON value
/// (the facade's `Options.swimlane`). The engine reads `ignoreCrossLaneEdges`,
/// `optimizeRanksByCrossings` and `automaticLaneOrdering`; `lineHops` (default `arc`) is the
/// line-hop style of renders the engine lays out. `swimlane-beta` diagrams read `theme`,
/// `useMaxWidth`, `layout` and `look` from here before the `flowchart` section.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[allow(missing_docs)]
pub struct SwimlaneSection {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_hops: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ignore_cross_lane_edges: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub optimize_ranks_by_crossings: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub automatic_lane_ordering: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_max_width: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_width: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub look: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<serde_json::Value>,
    /// A `swimlane-beta` diagram's edge curve, which beats `flowchart.curve` (D761).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub curve: Option<serde_json::Value>,
}

impl SwimlaneSection {
    /// The engine's switches, each by JavaScript truthiness (`None` when unset or `null`).
    pub fn tuning(&self) -> Tuning {
        let read = |v: &Option<serde_json::Value>| v.as_ref().filter(|v| !v.is_null()).map(truthy);
        Tuning {
            ignore_cross_lane_edges: read(&self.ignore_cross_lane_edges),
            optimize_ranks_by_crossings: read(&self.optimize_ranks_by_crossings),
            automatic_lane_ordering: read(&self.automatic_lane_ordering),
        }
    }
}

/// The config the engine reads.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LayoutConfig {
    /// `flowchart.nodeSpacing`: the graph's node spacing.
    pub node_spacing: f64,
    /// `flowchart.rankSpacing`: the graph's rank spacing.
    pub rank_spacing: f64,
    /// The `swimlane` section.
    pub tuning: Tuning,
}

/// Mermaid 12's `LayoutData`, as far as the engine reads it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Layout {
    /// The nodes.
    pub nodes: Vec<LNode>,
    /// The edges.
    pub edges: Vec<LEdge>,
    /// The direction (`TB`, `LR`, `BT` or `RL`).
    pub direction: String,
    /// The config.
    pub config: LayoutConfig,
    /// The order the phases placed the lanes in.
    pub lane_order: Option<Vec<String>>,
}

impl Layout {
    /// The index of each id's node, the last one with the id winning.
    pub fn index(&self) -> HashMap<String, usize> {
        let mut m = HashMap::with_capacity(self.nodes.len());
        for (i, n) in self.nodes.iter().enumerate() {
            m.insert(n.id.clone(), i);
        }
        m
    }
}

/// `PRECISION.EPSILON`.
pub const EPSILON: f64 = 1e-6;

/// `COORDINATES.DEFAULT_LAYER_GAP`.
pub const DEFAULT_LAYER_GAP: f64 = 100.0;
/// `COORDINATES.DEFAULT_NODE_GAP`.
pub const DEFAULT_NODE_GAP: f64 = 40.0;
/// `COORDINATES.EDGE_LABEL_CLEARANCE`.
pub const EDGE_LABEL_CLEARANCE: f64 = 16.0;
/// `LAYERING.GRAVITY_ITERATIONS`.
pub const GRAVITY_ITERATIONS: usize = 8;
/// `LAYERING.MAX_CROSSING_OPTIMIZATION_PASSES`.
pub const MAX_CROSSING_OPTIMIZATION_PASSES: usize = 4;

/// `EDGE_ROUTING`.
pub mod edge_routing {
    /// Clear space kept between two arrowheads side by side on one face.
    pub const ARROWHEAD_GAP: f64 = 4.0;
    /// The stroke width of an edge.
    pub const EDGE_STROKE_WIDTH: f64 = 2.0;
    /// Spacing between parallel edges in one corridor.
    pub const EDGE_GAP: f64 = 12.0;
    /// Offset from a lane boundary to a corridor centre.
    pub const LANE_MARGIN: f64 = 20.0;
    /// The edge of the square an arrowhead is drawn in.
    pub const ARROWHEAD_SIZE: f64 = 8.0;
    /// The radius a swimlane edge's corners are rounded with when drawn (px); `drawRoute` in
    /// shared's `svg/route.ts`.
    pub const CORNER_RADIUS: f64 = 5.0;
    /// The closest two edges may end on one face.
    pub const MIN_ARROWHEAD_SPACING: f64 = 12.0;
    /// Distance under which two routes read as one stroke.
    pub const ROUTE_TOUCH_TOLERANCE: f64 = ARROWHEAD_GAP + EDGE_STROKE_WIDTH;
    /// Radius of the hop a crossing edge draws over another; `JUMP_RADIUS` in the hops step.
    pub const LINE_HOP_RADIUS: f64 = 6.0;
    /// Length of the arrowhead a swimlane edge ends in: v12's `pointEnd-margin` marker.
    const SWIMLANE_ARROWHEAD_LENGTH: f64 = 10.5;
    /// How far an edge stops short of its end for a point arrowhead: v12's `markerOffsets`.
    const ARROW_POINT_PULL_BACK: f64 = 4.0;
    /// Closest a crossing may come to an end of either edge: the pull-back and the arrowhead
    /// there, the hop drawn over the crossing, and `ARROWHEAD_GAP` between them.
    pub const TERMINAL_HOP_CLEARANCE: f64 =
        ARROW_POINT_PULL_BACK + SWIMLANE_ARROWHEAD_LENGTH + LINE_HOP_RADIUS + ARROWHEAD_GAP;
}

/// `isDiamondShape`: every name the shape registry accepts for a diamond.
pub fn is_diamond_shape(shape: &str) -> bool {
    matches!(shape, "question" | "diamond" | "diam" | "decision")
}

/// `isHexagonShape`.
pub fn is_hexagon_shape(shape: &str) -> bool {
    matches!(shape, "hexagon" | "hex" | "notch-pent")
}

/// `hasVertexFaces`: faces that end in a vertex, where a line beside the face's centre misses
/// the node.
pub fn has_vertex_faces(shape: &str) -> bool {
    is_diamond_shape(shape) || is_hexagon_shape(shape)
}

/// The most nodes naiad lays out with this engine, counting each labelled edge's label (which
/// the engine places as a node) and not counting groups. The router and the clean-up passes
/// after it compare every route with every other and every node, so their time grows fast
/// with the diagram: past this, or past [`LAYOUT_EDGE_LIMIT`], the engine fails (upstream has
/// no such limit; it takes ever longer, about a minute for 50 nodes and 100 labelled edges).
pub const LAYOUT_NODE_LIMIT: usize = 200;

/// The most edges naiad routes with this engine (see [`LAYOUT_NODE_LIMIT`]).
pub const LAYOUT_EDGE_LIMIT: usize = 120;

/// `emptyNestedGroups`: nested groups with nothing in them take part in the layout as a node
/// the size of their padding and title, and are groups again afterwards. Returns them.
fn empty_nested_groups(data: &mut Layout) -> Vec<usize> {
    let parents: std::collections::HashSet<String> = data
        .nodes
        .iter()
        .filter_map(|n| n.parent_id.clone())
        .collect();
    let mut empty = Vec::new();
    for (i, g) in data.nodes.iter_mut().enumerate() {
        if !(g.is_group && g.parent_id.is_some() && !parents.contains(&g.id)) {
            continue;
        }
        let pad = g.padding_box.unwrap_or_default();
        let (tw, th) = g.title_size.unwrap_or((0.0, 0.0));
        g.is_group = false;
        g.width = Some(pad.left + pad.right + tw);
        g.height = Some(crate::jsnum::max(pad.top, th) + pad.bottom);
        empty.push(i);
    }
    empty
}

/// `runSwimlane`: the layout data for `graph`, laid out.
///
/// # Errors
///
/// [`LayoutError`] when the graph is malformed, uses `grid`, or is larger than
/// [`LAYOUT_NODE_LIMIT`] or [`LAYOUT_EDGE_LIMIT`].
pub fn run_swimlane(graph: &LayoutGraph, tuning: Tuning) -> Result<Layout, LayoutError> {
    let mut data = adapter::to_layout_data(graph, tuning)?;
    let empty = empty_nested_groups(&mut data);
    helpers::prepare_layout_for_swimlanes(&mut data);
    helpers::create_edge_label_nodes(&mut data);
    run_core(&mut data);
    for i in empty {
        data.nodes[i].is_group = true;
    }
    Ok(data)
}

/// The `swimlane` engine: lays out `graph` with the `swimlane` section's `tuning`.
///
/// # Errors
///
/// As [`run_swimlane`].
pub fn layout_swimlane(graph: &LayoutGraph, tuning: Tuning) -> Result<LayoutModel, LayoutError> {
    let mut data = run_swimlane(graph, tuning)?;
    Ok(adapter::to_layout_model(graph, &mut data))
}

/// `runSwimlaneLayoutCore`: ranks, orders and places the nodes, sizes the lanes, routes the
/// edges at right angles, turns the TB layout to the diagram's direction and cleans the routes
/// up.
pub fn run_core(data: &mut Layout) {
    let g = helpers::to_graph_view(data);
    let node_gap = data.config.node_spacing;
    let layer_gap = data.config.rank_spacing;
    let tuning = data.config.tuning;
    let direction = data.direction.clone();
    let columns_across = direction == "TB" || direction == "BT";
    let (ordered, coordinates, lane_order) = phases::sugiyama(
        data,
        &g,
        &phases::LayoutOptions {
            node_gap,
            lane_gap: Some(if columns_across {
                helpers::top_lane_gap(&data.nodes, node_gap)
            } else {
                helpers::side_lane_gap(&data.nodes, node_gap)
            }),
            layer_gap,
            ignore_cross_lane_edges: tuning.ignore_cross_lane_edges.unwrap_or(true),
            optimize_ranks_by_crossings: tuning.optimize_ranks_by_crossings.unwrap_or(true),
            automatic_lane_ordering: tuning.automatic_lane_ordering.unwrap_or(false),
            direction: direction.clone(),
        },
    );
    helpers::write_back(data, &g, &ordered, &coordinates, node_gap, layer_gap);
    // The phases size every lane with nodes; the adapter places the rest in this order.
    let empty: HashSet<String> = data
        .nodes
        .iter()
        .filter(|n| n.is_group && !lane_fit::is_placed(n))
        .map(|n| n.id.clone())
        .collect();
    data.lane_order = Some(phases::with_empty_lanes_beside_declared_neighbours(
        phases::resolve_top_lane_order(data, lane_order.as_deref()),
        &phases::top_lane_order(data),
        &empty,
    ));
    for e in &mut data.edges {
        e.points = None;
    }
    turned::route_for_direction(data, &direction);
    direction::post_process(data, &direction);
    // v13: ends v12 leaves off their (turned) boxes go back on them.
    terminal_reattach::reattach_terminals(data);
    // v13: lanes hold every route, now that flowchart's groups have 20 padding.
    lane_fit::fit_lanes_to_routes(data);
    // v12's router skips self-loops; v13's model routes every edge, widening lanes as needed.
    self_loops::route_self_loops(data);
    // Along-flow self-loops can extend past the lanes; grow along the flow to hold them too.
    lane_fit::fit_lanes_to_routes(data);
    // v13: a lane is at least as wide across the flow as its title.
    lane_fit::fit_lanes_to_titles(data);
    // v13: a nested group's title goes where no route runs through it (`nestedTitles.ts`).
    nested_titles::place_nested_titles(data);
}
