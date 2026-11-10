// Ported from mermaid 12.3.0, `src/rendering-util/layout-algorithms/swimlanes/` (`index.ts`,
// `layoutCore.ts`, `pipeline.ts`, `config.ts`) and the parts of `src/rendering-util/types.ts`
// the swimlane layout reads.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! v12's swimlane layout: lanes from the top-level subgraphs, a Sugiyama layering inside them,
//! an orthogonal edge router and its clean-up passes.
//!
//! The layout reads and writes nodes and edges as v12's `LayoutData` holds them; nodes are
//! looked up by id as JavaScript's `new Map(nodes.map(n => [n.id, n]))` does (the last node
//! with an id wins).

pub mod anchored;
pub mod build;
pub mod collate;
pub mod coords;
pub mod direction;
pub mod helpers;
pub mod lanes;
pub mod phases;
// The router walks parallel per-edge arrays by index, as upstream does.
#[allow(clippy::needless_range_loop)]
pub mod router;

use std::collections::HashMap;

use naiad_core::{Diagnostic, Range};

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

    /// The side a name names.
    pub fn from_name(s: &str) -> Option<Side> {
        match s {
            "top" => Some(Side::Top),
            "bottom" => Some(Side::Bottom),
            "left" => Some(Side::Left),
            "right" => Some(Side::Right),
            _ => None,
        }
    }

    /// Whether the side runs along x (top or bottom).
    pub fn is_horizontal(self) -> bool {
        matches!(self, Side::Top | Side::Bottom)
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

/// `metadata.anchorTo`, as `readAnchor` reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct Anchor {
    /// The node it is pinned to.
    pub host_id: String,
    /// The side it stands on.
    pub side: Option<Side>,
    /// Its place in the run along the side.
    pub slot: Option<f64>,
    /// How far it stands off.
    pub gap: Option<f64>,
}

/// A node of the layout data.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LNode {
    /// The id.
    pub id: String,
    /// Whether it is a group (a subgraph).
    pub is_group: bool,
    /// The group it is in.
    pub parent_id: Option<String>,
    /// The shape.
    pub shape: String,
    /// The padding.
    pub padding: Option<f64>,
    /// A group's colour slot.
    pub color_index: Option<f64>,
    /// The centre.
    pub x: Option<f64>,
    /// The centre.
    pub y: Option<f64>,
    /// The width.
    pub width: Option<f64>,
    /// The height.
    pub height: Option<f64>,
    /// `metadata.anchorTo`, when it reads.
    pub anchor: Option<Anchor>,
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
    /// The node of the parse data it draws (`None` for nodes the layout adds).
    pub data: Option<usize>,
    /// The edge of the parse data whose label it is.
    pub label_of: Option<usize>,
    /// `metadata.drawnExtent`: what a BPMN shape draws without its caption, which edges
    /// attach to.
    pub drawn: Option<(f64, f64)>,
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
    /// Whether it has a label (before the label moves to a label node).
    pub has_label: bool,
    /// The label node that holds its label.
    pub label_node_id: Option<String>,
    /// Whether it only takes part in the layering.
    pub is_layout_only: bool,
    /// The routed points.
    pub points: Option<Vec<P>>,
    /// The curve.
    pub curve: Option<String>,
    /// The marker at the start.
    pub arrow_type_start: String,
    /// The marker at the end.
    pub arrow_type_end: String,
    /// The edge of the parse data it draws.
    pub data: Option<usize>,
}

/// `flowchart.*` and `swimlane.*` as the layout reads them.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutConfig {
    /// `flowchart.nodeSpacing`.
    pub node_spacing: f64,
    /// `flowchart.rankSpacing`.
    pub rank_spacing: f64,
    /// `swimlane.ignoreCrossLaneEdges`.
    pub ignore_cross_lane_edges: bool,
    /// `swimlane.optimizeRanksByCrossings`.
    pub optimize_ranks_by_crossings: bool,
    /// `swimlane.automaticLaneOrdering`.
    pub automatic_lane_ordering: bool,
}

impl Default for LayoutConfig {
    fn default() -> Self {
        Self {
            node_spacing: 50.0,
            rank_spacing: 50.0,
            ignore_cross_lane_edges: true,
            optimize_ranks_by_crossings: true,
            automatic_lane_ordering: false,
        }
    }
}

/// v12's `LayoutData`, as far as the swimlane layout reads it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Layout {
    /// The nodes.
    pub nodes: Vec<LNode>,
    /// The edges.
    pub edges: Vec<LEdge>,
    /// The direction (`TB`, `LR`, `BT` or `RL`).
    pub direction: String,
    /// `other.droppedSubGraphMembers`: (node, kept by, dropped from).
    pub dropped: Vec<(String, String, String)>,
    /// The config.
    pub config: LayoutConfig,
    /// The look (`neo`).
    pub look: String,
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
    /// The closest two edges may end on one face.
    pub const MIN_ARROWHEAD_SPACING: f64 = 12.0;
    /// Distance under which two routes read as one stroke.
    pub const ROUTE_TOUCH_TOLERANCE: f64 = ARROWHEAD_GAP + EDGE_STROKE_WIDTH;
}

/// The most nodes (not lanes, not edge labels) naiad lays out. The router and the clean-up
/// passes after it compare every route with every other and every node, so their time grows
/// fast with the diagram: past this, or past [`LAYOUT_EDGE_LIMIT`], naiad fails with
/// `LAYOUT_LIMIT` (Mermaid 12 has no such limit; it takes ever longer).
pub const LAYOUT_NODE_LIMIT: usize = 120;

/// The most edges naiad routes (see [`LAYOUT_NODE_LIMIT`]).
pub const LAYOUT_EDGE_LIMIT: usize = 80;

/// Checks a prepared layout against [`LAYOUT_NODE_LIMIT`] and [`LAYOUT_EDGE_LIMIT`].
///
/// # Errors
///
/// `LAYOUT_LIMIT` when the layout is larger.
pub fn check_size(layout: &Layout) -> Result<(), Diagnostic> {
    let nodes = layout
        .nodes
        .iter()
        .filter(|n| !n.is_group && !n.is_edge_label)
        .count();
    let edges = layout.edges.iter().filter(|e| !e.is_layout_only).count();
    if nodes > LAYOUT_NODE_LIMIT || edges > LAYOUT_EDGE_LIMIT {
        return Err(Diagnostic::error(
            "LAYOUT_LIMIT",
            format!(
                "The diagram is too large to lay out: naiad lays out at most {LAYOUT_NODE_LIMIT} nodes \
                 and {LAYOUT_EDGE_LIMIT} edges, and it has {nodes} nodes and {edges} edges."
            ),
            Range::default(),
        ));
    }
    Ok(())
}

/// `runSwimlaneLayoutCore`: lays out a prepared layout whose nodes are measured.
pub fn run_core(layout: &mut Layout) {
    let g = helpers::to_graph_view(layout);
    let node_gap = layout.config.node_spacing;
    let layer_gap = layout.config.rank_spacing;
    let direction = layout.direction.clone();
    let (ordered, coordinates) = phases::sugiyama(
        layout,
        &g,
        &phases::LayoutOptions {
            node_gap,
            layer_gap,
            ignore_cross_lane_edges: layout.config.ignore_cross_lane_edges,
            optimize_ranks_by_crossings: layout.config.optimize_ranks_by_crossings,
            automatic_lane_ordering: layout.config.automatic_lane_ordering,
            direction: direction.clone(),
        },
    );
    helpers::write_back(layout, &g, &ordered, &coordinates, node_gap, layer_gap);
    for e in &mut layout.edges {
        e.points = None;
    }
    router::route_edges_orthogonal(layout, &direction);
    for e in &mut layout.edges {
        if e.curve
            .as_deref()
            .is_none_or(|c| c.is_empty() || c == "basis")
        {
            e.curve = Some("rounded".into());
        }
    }
    direction::post_process(layout, &direction);
}
