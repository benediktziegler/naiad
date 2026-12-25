// Ported from @mermaid-js/core 13.0.0-alpha.2, `src/layout/types.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The layout contract for graph diagrams. Both sides are plain data: the diagram measures every
//! box before layout, the engine never measures, and every backend reads the same
//! [`LayoutModel`].

use super::grid::LayoutPlacement;
use super::units::EngineMetrics;
use crate::Diagnostic;
use crate::shared::route::Curve;

/// The code of the warning that the engine ignores nodes' pins.
pub(super) const PIN_IGNORED: &str = "LAYOUT_PIN_IGNORED";
/// The code of the warning that the engine ignores edges' ports.
pub(super) const PORT_IGNORED: &str = "LAYOUT_PORT_IGNORED";

/// The direction ranks run in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Dir {
    /// Top to bottom.
    #[default]
    TB,
    /// Bottom to top.
    BT,
    /// Left to right.
    LR,
    /// Right to left.
    RL,
}

impl Dir {
    /// The direction a diagram names, or top to bottom for anything else (`direction`).
    pub fn parse(s: &str) -> Dir {
        match s {
            "BT" => Dir::BT,
            "LR" => Dir::LR,
            "RL" => Dir::RL,
            _ => Dir::TB,
        }
    }

    /// Whether ranks run across the page (LR or RL).
    pub fn runs_across(self) -> bool {
        matches!(self, Dir::LR | Dir::RL)
    }

    /// Whether ranks run down or up the page.
    pub fn vertical(self) -> bool {
        matches!(self, Dir::TB | Dir::BT)
    }

    /// The name, as diagrams write it.
    pub fn as_str(self) -> &'static str {
        match self {
            Dir::TB => "TB",
            Dir::BT => "BT",
            Dir::LR => "LR",
            Dir::RL => "RL",
        }
    }
}

/// A side of a box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Side {
    /// The top side.
    Top = 0,
    /// The right side.
    Right = 1,
    /// The bottom side.
    Bottom = 2,
    /// The left side.
    Left = 3,
}

impl Side {
    /// The side across from this one.
    pub fn opposite(self) -> Side {
        match self {
            Side::Top => Side::Bottom,
            Side::Right => Side::Left,
            Side::Bottom => Side::Top,
            Side::Left => Side::Right,
        }
    }

    /// The name upstream uses (`'top'`, …).
    pub fn as_str(self) -> &'static str {
        match self {
            Side::Top => "top",
            Side::Right => "right",
            Side::Bottom => "bottom",
            Side::Left => "left",
        }
    }
}

/// A point.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[allow(missing_docs)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// The axis the segment that ends at a route point runs along.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    /// Along y (`'v'`).
    V,
    /// Along x (`'h'`).
    H,
}

/// A point of a route.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(missing_docs)]
pub struct RoutePoint {
    pub x: f64,
    pub y: f64,
    pub axis: Axis,
}

/// A size.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[allow(missing_docs)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

/// Padding on each side.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[allow(missing_docs)]
pub struct Padding {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

/// A node to lay out, measured.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LayoutNode {
    /// Its id, unique among nodes and groups.
    pub id: String,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
    /// The group it is in.
    pub parent: Option<String>,
    /// The part of its sides across the flow that edge ends may spread along (default: the side
    /// less its corners).
    pub span: Option<f64>,
    /// Where the line that `left` and `right` edge ends meet lies, down from the box's top (an
    /// architecture service's icon centre; default: the middle). `compass` reads it, and
    /// `layered` for the ends it moves onto a named side.
    pub anchor_y: Option<f64>,
    /// Its shape's name (`diam`, `hex`, …): `swimlane` reads it to tell diamonds and hexagons,
    /// whose faces end in a vertex.
    pub shape: Option<String>,
    /// The cell the author placed it in, which only the `grid` engine reads.
    pub placement: Option<LayoutPlacement>,
    /// Its place among its siblings in the source, where the diagram gives one: `grid` fills
    /// cells in this order. An item without one comes after those with one.
    pub order: Option<usize>,
    /// Where the author pinned its centre (`@{ x, y }`, D784): within a group,
    /// relative to the corner of the room for its content. Only naiad's `pinned` engine reads
    /// it; [`layout_with`](super::layout_with) warns when another draws.
    pub pin: Option<Point>,
}

/// The box an end marker is drawn in, for end labels to keep clear of.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(missing_docs)]
pub struct EndMarker {
    pub length: f64,
    pub width: f64,
}

/// An edge to lay out.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LayoutEdge {
    /// Its id, unique among edges.
    pub id: String,
    /// The node or group it leaves.
    pub source: String,
    /// The node or group it arrives at.
    pub target: String,
    /// The least number of ranks it spans.
    pub min_len: f64,
    /// Its label, measured.
    pub label: Option<Size>,
    /// The label at its source end, measured.
    pub start_label: Option<Size>,
    /// The label at its target end, measured.
    pub end_label: Option<Size>,
    /// The marker at its source end.
    pub start_marker: Option<EndMarker>,
    /// The marker at its target end.
    pub end_marker: Option<EndMarker>,
    /// The side each end leaves or enters by (architecture's `a:R -- L:b`). In `compass`, an end
    /// with none takes the side the direction gives; `layered` treats it as a hint.
    pub sides: EdgeSides,
    /// Ends that meet the border of the group their node sits in rather than the node
    /// (architecture's `{group}`). Only `compass` reads it.
    pub border: EdgeBorder,
    /// Where each end meets its node, at a point on a side (D794): a JSON row's port. `layered`
    /// reads it off the grid: it orders the children of a node by where their ports lie, and each
    /// route leaves square to its port's side. For the same end it wins over `sides`. An end on a
    /// group, a self-loop and the grid ignore it, and so do the other engines.
    pub ports: EdgePorts,
    /// The ends that carry an arrowhead, which shortens the line there; `None`: only the target
    /// does. A label sits midway along the line that shows (D682): on an edge with a head at one
    /// end it moves toward the other end, and with heads at both ends or none it stays midway.
    pub heads: Option<EdgeHeads>,
    /// Points the author wants the route to run through, in order, counted as the pins of the
    /// innermost group around both ends are. Only naiad's `pinned` engine reads them; it also
    /// takes `sides` as they are instead of as hints.
    pub via: Vec<Point>,
}

/// Which ends of an edge carry an arrowhead.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(missing_docs)]
pub struct EdgeHeads {
    pub source: bool,
    pub target: bool,
}

/// The sides an edge's ends name, if any.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(missing_docs)]
pub struct EdgeSides {
    pub source: Option<Side>,
    pub target: Option<Side>,
}

/// The ports an edge's ends name, if any (`LayoutEdge::ports`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[allow(missing_docs)]
pub struct EdgePorts {
    pub source: Option<EdgePort>,
    pub target: Option<EdgePort>,
}

/// Where an end meets its box (D794).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EdgePort {
    /// Where the end meets the box, measured from the box's top (on `left` and `right`) or its
    /// left (on `top` and `bottom`).
    pub offset: f64,
    /// The side the end uses; `None` is `'facing'`, which lets the engine pick after placement:
    /// `right` when the other end's box centre lies at or right of this box's centre, `left`
    /// otherwise, and `right` when all of a box's facing ports at that end reach one node.
    pub side: Option<Side>,
}

/// Which of an edge's ends meet their node's group border.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(missing_docs)]
pub struct EdgeBorder {
    pub source: bool,
    pub target: bool,
}

/// The axis an alignment hint lines its members up on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlignAxis {
    /// One row, left to right.
    Row,
    /// One column, top to bottom.
    Column,
}

/// Nodes the author asked to share a row or a column, in order (architecture's `align`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlignHint {
    /// The row or column.
    pub axis: AlignAxis,
    /// The node ids.
    pub members: Vec<String>,
}

/// A group (subgraph) to lay out.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LayoutGroup {
    /// Its id, unique among nodes and groups.
    pub id: String,
    /// The group it is in.
    pub parent: Option<String>,
    /// Its own direction.
    pub direction: Option<Dir>,
    /// Room between its border and its content.
    pub padding: Padding,
    /// Its title, measured.
    pub title: Option<Size>,
    /// Where the title sits. `None`: where the engine always put it (`layered`, `tree` at the
    /// top in the middle, `compass` at the top left). `swimlane` ignores it.
    pub title_position: Option<TitlePosition>,
    /// The cell the author placed it in, as [`LayoutNode::placement`].
    pub placement: Option<LayoutPlacement>,
    /// Its place among its siblings, as [`LayoutNode::order`].
    pub order: Option<usize>,
}

/// Where a group's title sits: at the top or the bottom, at the left, the middle or the right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum TitlePosition {
    TopLeft,
    TopCenter,
    TopRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

impl TitlePosition {
    /// The position as written (`top-left`, …), or `None`.
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "top-left" => Self::TopLeft,
            "top-center" => Self::TopCenter,
            "top-right" => Self::TopRight,
            "bottom-left" => Self::BottomLeft,
            "bottom-center" => Self::BottomCenter,
            "bottom-right" => Self::BottomRight,
            _ => return None,
        })
    }
}

/// Whether the group's title sits in its bottom padding (upstream's `titleLow`).
pub fn title_low(g: &LayoutGroup) -> bool {
    matches!(
        g.title_position,
        Some(TitlePosition::BottomLeft | TitlePosition::BottomCenter | TitlePosition::BottomRight)
    )
}

/// How the title is aligned: -1 at the left, 1 at the right, 0 centred or as the engine does
/// (upstream's `titleAlign`).
pub fn title_align(g: &LayoutGroup) -> f64 {
    match g.title_position {
        Some(TitlePosition::TopLeft | TitlePosition::BottomLeft) => -1.0,
        Some(TitlePosition::TopRight | TitlePosition::BottomRight) => 1.0,
        _ => 0.0,
    }
}

/// The centre of a group's title in the frame `x0…x1`, `y0…y1`: `drop` in from the border of
/// the title's side, and for a title at the left or right, `inset` in from that border
/// (upstream's `titlePoint`).
pub fn title_point(g: &LayoutGroup, frame: [f64; 4], drop: f64, inset: f64) -> (f64, f64) {
    let [x0, y0, x1, y1] = frame;
    let side = title_align(g);
    let reach = (x1 - x0) / 2.0 - inset - g.title.map_or(0.0, |t| t.width) / 2.0;
    (
        (x0 + x1) / 2.0 + side * reach,
        if title_low(g) { y1 - drop } else { y0 + drop },
    )
}

/// Spacing between nodes, ranks and edges.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[allow(missing_docs)]
pub struct LayoutSpacing {
    pub node: f64,
    pub rank: f64,
    pub edge: f64,
}

/// How edges are routed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EdgeRouting {
    /// S-curves.
    #[default]
    Curved,
    /// Right angles on tracks.
    Stepped,
    /// Straight lines.
    Straight,
}

/// A graph to lay out.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LayoutGraph {
    /// The direction ranks run in.
    pub direction: Dir,
    /// The nodes.
    pub nodes: Vec<LayoutNode>,
    /// The edges.
    pub edges: Vec<LayoutEdge>,
    /// The groups.
    pub groups: Vec<LayoutGroup>,
    /// Spacing.
    pub spacing: LayoutSpacing,
    /// Room around the drawing.
    pub diagram_padding: Option<f64>,
    /// How edges are routed.
    pub routing: Option<EdgeRouting>,
    /// Room kept for arrowheads.
    pub head_room: Option<f64>,
    /// The width the drawing should fit in, if any.
    pub available_width: Option<f64>,
    /// Spacing for an across drawing turned to run down.
    pub turned_spacing: Option<LayoutSpacing>,
    /// Length constants (the px profile's when `None`).
    pub metrics: Option<EngineMetrics>,
    /// Lays out on a grid of character cells (only 1 is allowed).
    pub grid: Option<f64>,
    /// Nodes to share a row or a column. Only `compass` reads it.
    pub align: Vec<AlignHint>,
}

/// A node as laid out: its middle and size.
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)]
pub struct LayoutModelNode {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// An edge as laid out.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutModelEdge {
    /// Its id.
    pub id: String,
    /// The route.
    pub points: Vec<RoutePoint>,
    /// The middle of its label.
    pub label: Option<Point>,
    /// The middle of its source end label.
    pub start_label: Option<Point>,
    /// The middle of its target end label.
    pub end_label: Option<Point>,
    /// The sides of its source and target it meets.
    pub ports: (Side, Side),
    /// The curve the engine asks for, over the diagram's own (`grid`, D878).
    pub curve: Option<Curve>,
    /// The radius of a rounded route's corners the engine asks for.
    pub radius: Option<f64>,
}

/// A group as laid out.
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)]
pub struct LayoutModelGroup {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// The middle of its title.
    pub title: Point,
}

/// A laid-out graph. `nodes`, `edges` and `groups` are in the order of the graph's.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutModel {
    /// Width of the drawing.
    pub width: f64,
    /// Height of the drawing.
    pub height: f64,
    /// The nodes.
    pub nodes: Vec<LayoutModelNode>,
    /// The edges.
    pub edges: Vec<LayoutModelEdge>,
    /// The groups.
    pub groups: Vec<LayoutModelGroup>,
    /// The direction the drawing runs in (TB when an across drawing was turned).
    pub direction: Dir,
    /// What the layout has to say of the graph, for [`report`](Self::report).
    pub warnings: Vec<Diagnostic>,
}

impl LayoutModel {
    /// Hands the layout's warnings to the render's. What a layout ignores is said once per
    /// render, however often the diagram lays out.
    pub fn report(&mut self, warnings: &mut Vec<Diagnostic>) {
        for w in self.warnings.drain(..) {
            let once = w.code == PIN_IGNORED || w.code == PORT_IGNORED;
            if !(once && warnings.iter().any(|seen| seen.code == w.code)) {
                warnings.push(w);
            }
        }
    }

    /// The node with this id.
    pub fn node(&self, id: &str) -> Option<&LayoutModelNode> {
        self.nodes.iter().find(|n| n.id == id)
    }

    /// The edge with this id.
    pub fn edge(&self, id: &str) -> Option<&LayoutModelEdge> {
        self.edges.iter().find(|e| e.id == id)
    }

    /// The group with this id.
    pub fn group(&self, id: &str) -> Option<&LayoutModelGroup> {
        self.groups.iter().find(|g| g.id == id)
    }
}
