// Ported from @mermaid-js/core 13.0.0, `src/layout/swimlane/helpers.ts` and
// `edgeLabelNodes.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Preparing the layout data for the swimlane layout (lanes, the default lane, label nodes),
//! the graph the Sugiyama phases lay out, and writing their positions back.

use std::collections::{HashMap, HashSet};

use super::lanes::LaneModel;
use super::{LEdge, LNode, Layout, Rect};

/// `DEFAULT_SWIMLANE_ID`.
pub const DEFAULT_SWIMLANE_ID: &str = "__swimlane_default__";

const TOP_LANE_TITLE_BAND_HEIGHT: f64 = 21.0;
const MIN_TOP_LANE_HORIZONTAL_PADDING: f64 = 20.0;

const MIN_HEADER_MARGIN: f64 = 36.0;

/// `topLaneTitleBandHeight`: the title band of a lane, Mermaid 12's 21 px or the measured title
/// when that is taller.
pub fn top_lane_title_band_height(lane: &LNode) -> f64 {
    crate::jsnum::max(
        TOP_LANE_TITLE_BAND_HEIGHT,
        lane.title_size.map_or(0.0, |t| t.1),
    )
}

/// `topLaneHorizontalPadding`: the room beside a lane's content across the flow,
/// `max(padding, 20)`.
pub fn top_lane_horizontal_padding(lane: &LNode) -> f64 {
    lane.padding
        .unwrap_or(MIN_TOP_LANE_HORIZONTAL_PADDING)
        .max(MIN_TOP_LANE_HORIZONTAL_PADDING)
}

const DEFAULT_GROUP_PADDING: f64 = 20.0;

/// How far a nested group is drawn past the nodes it holds, beside them across the flow.
fn nested_side_inset(group: &LNode) -> f64 {
    match group.padding_box {
        Some(b) => b.left.max(b.right),
        None => group.padding.unwrap_or(DEFAULT_GROUP_PADDING) / 2.0,
    }
}

/// The inset of `group` and the groups above it up to its lane; none if it never reaches one.
fn inset_to_lane(
    group: &LNode,
    by_id: &HashMap<&str, &LNode>,
    model: &LaneModel,
    inset_of: &dyn Fn(&LNode) -> f64,
) -> Option<f64> {
    let mut seen: HashSet<&str> = HashSet::new();
    let mut inset = 0.0;
    let mut current = Some(group);
    while let Some(c) = current {
        if model.is_lane(&c.id) {
            return Some(inset);
        }
        if !seen.insert(&c.id) {
            return None;
        }
        inset += inset_of(c);
        current = c.parent_id.as_deref().and_then(|p| by_id.get(p).copied());
    }
    None
}

/// `topLaneGap`: the gap between the nodes of neighbouring lanes in TB and BT: twice the node
/// spacing, but at least twice the reach of a lane past its nodes (the largest lane padding
/// plus the deepest nested-group inset anywhere), so lanes touch instead of overlapping.
pub fn top_lane_gap(nodes: &[LNode], node_spacing: f64) -> f64 {
    let model = LaneModel::build(nodes);
    let padding = nodes
        .iter()
        .filter(|n| n.is_group && model.is_lane(&n.id))
        .map(top_lane_horizontal_padding)
        .fold(0.0, f64::max);
    let inset = deepest_nested_inset(nodes, &model, &nested_side_inset);
    (2.0 * node_spacing).max(2.0 * (padding + inset))
}

/// `deepestNestedInset`: how far the deepest group nested in any lane reaches past the nodes it
/// holds, summed over the groups between it and its lane. A group that never reaches a lane
/// counts for nothing.
fn deepest_nested_inset(
    nodes: &[LNode],
    model: &LaneModel,
    inset_of: &dyn Fn(&LNode) -> f64,
) -> f64 {
    let by_id: HashMap<&str, &LNode> = nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    nodes
        .iter()
        .filter(|n| n.is_group && !model.is_lane(&n.id))
        .map(|g| inset_to_lane(g, &by_id, model, inset_of).unwrap_or(0.0))
        .fold(0.0, f64::max)
}

/// `sideLaneGap`: the gap between the nodes of neighbouring lanes in LR and RL: twice the node
/// spacing, but at least the reach of nested groups past their nodes, up (with their titles)
/// and down.
pub fn side_lane_gap(nodes: &[LNode], node_spacing: f64) -> f64 {
    let model = LaneModel::build(nodes);
    let up = deepest_nested_inset(nodes, &model, &nested_title_band);
    let down = deepest_nested_inset(nodes, &model, &|g: &LNode| {
        g.padding_box.map_or(0.0, |p| p.bottom)
    });
    (2.0 * node_spacing).max(up + down)
}

fn assign_top_lane_title_rect(lane: &mut LNode) {
    let (Some(x), Some(y), Some(w), Some(h), Some(top_content)) = (
        lane.x,
        lane.y,
        lane.width,
        lane.height,
        lane.swimlane_content_top,
    ) else {
        lane.group_title_rect = None;
        return;
    };
    if ![x, y, w, h, top_content].iter().all(|v| v.is_finite()) || w <= 0.0 || h <= 0.0 {
        lane.group_title_rect = None;
        return;
    }
    let top = y - h / 2.0;
    let header_bottom = top_content.min(y + h / 2.0);
    let title_height = crate::jsnum::min(
        top_lane_title_band_height(lane),
        crate::jsnum::max(0.0, header_bottom - top),
    );
    let bottom = top + title_height;
    if bottom <= top {
        lane.group_title_rect = None;
        return;
    }
    lane.group_title_rect = Some(Rect {
        left: x - w / 2.0,
        right: x + w / 2.0,
        top,
        bottom,
    });
}

/// `prepareLayoutForSwimlanes`: the lanes take the `swimlane` shape, and nodes outside every
/// group go into the default lane.
pub fn prepare_layout_for_swimlanes(layout: &mut Layout) {
    let model = LaneModel::build(&layout.nodes);
    for n in &mut layout.nodes {
        if model.is_lane(&n.id) {
            n.shape = "swimlane".into();
        }
    }
    let loose: Vec<usize> = (0..layout.nodes.len())
        .filter(|&i| !layout.nodes[i].is_group && layout.nodes[i].parent_id.is_none())
        .collect();
    if loose.is_empty() {
        return;
    }
    match layout
        .nodes
        .iter()
        .position(|n| n.id == DEFAULT_SWIMLANE_ID)
    {
        None => layout.nodes.push(LNode {
            id: DEFAULT_SWIMLANE_ID.into(),
            is_group: true,
            shape: "swimlane".into(),
            padding: Some(20.0),
            ..LNode::default()
        }),
        Some(i) => {
            if layout.nodes[i].is_group {
                layout.nodes[i].shape = "swimlane".into();
            }
        }
    }
    for i in loose {
        layout.nodes[i].parent_id = Some(DEFAULT_SWIMLANE_ID.into());
    }
}

/// `labelNodeIdOf`: the id of the label node of an edge.
pub fn label_node_id_of(edge_id: &str) -> String {
    format!("\0edge-label\0{edge_id}")
}

/// `createEdgeLabelNodes`: a node the size of each edge label, in the source's container (the
/// target's for an edge between containers), and two layout-only edges through it.
pub fn create_edge_label_nodes(layout: &mut Layout) {
    let by_id = layout.index();
    let container = |n: &LNode| -> Option<String> {
        if n.is_group && n.parent_id.is_none() {
            Some(n.id.clone())
        } else {
            n.parent_id.clone()
        }
    };
    let mut add_nodes = Vec::new();
    let mut add_edges = Vec::new();
    for ei in 0..layout.edges.len() {
        let e = &layout.edges[ei];
        let Some((w, h)) = e.label else {
            continue;
        };
        if e.is_layout_only || e.label_node_id.is_some() {
            continue;
        }
        let (Some(&si), Some(&ti)) = (by_id.get(&e.start), by_id.get(&e.end)) else {
            continue;
        };
        let (s, t) = (&layout.nodes[si], &layout.nodes[ti]);
        let label_id = label_node_id_of(&e.id);
        let lane = if container(s) != container(t) {
            container(t)
        } else {
            container(s)
        };
        add_nodes.push(LNode {
            id: label_id.clone(),
            shape: "labelRect".into(),
            width: Some(w),
            height: Some(h),
            is_edge_label: true,
            is_dummy: true,
            parent_id: lane,
            edge_start: e.start.clone(),
            edge_end: e.end.clone(),
            ..LNode::default()
        });
        let (id, start, end) = (e.id.clone(), e.start.clone(), e.end.clone());
        layout.edges[ei].label_node_id = Some(label_id.clone());
        add_edges.push(LEdge {
            id: format!("{id}\0to-label"),
            start,
            end: label_id.clone(),
            is_layout_only: true,
            ..LEdge::default()
        });
        add_edges.push(LEdge {
            id: format!("{id}\0from-label"),
            start: label_id,
            end,
            is_layout_only: true,
            ..LEdge::default()
        });
    }
    layout.nodes.extend(add_nodes);
    layout.edges.extend(add_edges);
}

/// `EdgeRef`.
#[derive(Debug, Clone, PartialEq)]
pub struct EdgeRef {
    /// The id.
    pub id: String,
    /// The source.
    pub src: String,
    /// The target.
    pub dst: String,
    /// The layout edge it stands for.
    pub r: usize,
}

/// A node of a [`Graph`]: a layout node or a placeholder.
#[derive(Debug, Clone, PartialEq)]
pub struct GNode {
    /// The layout node.
    pub node: Option<usize>,
    /// Whether it is a group.
    pub is_group: bool,
    /// Whether it is a placeholder.
    pub is_dummy: bool,
    /// The width.
    pub width: f64,
    /// The height.
    pub height: f64,
}

/// `Graph`: node ids in order, edges, and the nodes by id.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Graph {
    /// The node ids.
    pub nodes: Vec<String>,
    /// The edges.
    pub edges: Vec<EdgeRef>,
    /// The nodes by id.
    pub by_id: HashMap<String, GNode>,
}

/// `toGraphView`: the graph the Sugiyama phases lay out. Edge-label nodes and their
/// layout-only edges are left out, and a labelled edge takes part as itself, so a label never
/// changes a node's rank.
pub fn to_graph_view(layout: &Layout) -> Graph {
    let all: Vec<usize> = (0..layout.nodes.len())
        .filter(|&i| !layout.nodes[i].is_edge_label)
        .collect();
    let mut by_id = HashMap::new();
    for &i in &all {
        let n = &layout.nodes[i];
        by_id.insert(
            n.id.clone(),
            GNode {
                node: Some(i),
                is_group: n.is_group,
                is_dummy: n.is_dummy,
                width: n.width.unwrap_or(0.0),
                height: n.height.unwrap_or(0.0),
            },
        );
    }
    let mut edges = Vec::new();
    for (ei, e) in layout.edges.iter().enumerate() {
        if e.start.is_empty() || e.end.is_empty() || e.is_layout_only || e.start == e.end {
            continue;
        }
        edges.push(EdgeRef {
            id: e.id.clone(),
            src: e.start.clone(),
            dst: e.end.clone(),
            r: ei,
        });
    }
    let mut nodes: Vec<String> = all
        .iter()
        .rev()
        .filter(|&&i| layout.nodes[i].is_group)
        .map(|&i| layout.nodes[i].id.clone())
        .collect();
    nodes.extend(
        all.iter()
            .filter(|&&i| !layout.nodes[i].is_group)
            .map(|&i| layout.nodes[i].id.clone()),
    );
    Graph {
        nodes,
        edges,
        by_id,
    }
}

/// `groupsDeepestFirst`.
fn groups_deepest_first(layout: &Layout) -> Vec<usize> {
    let by_id = layout.index();
    let depth = |i: usize| {
        let mut d = 0;
        let mut seen: HashSet<&str> = HashSet::from([layout.nodes[i].id.as_str()]);
        let mut parent = layout.nodes[i].parent_id.as_deref();
        while let Some(p) = parent {
            if seen.contains(p) {
                break;
            }
            seen.insert(p);
            d += 1;
            parent = by_id
                .get(p)
                .and_then(|&j| layout.nodes[j].parent_id.as_deref());
        }
        d
    };
    let mut groups: Vec<(usize, usize)> = (0..layout.nodes.len())
        .filter(|&i| layout.nodes[i].is_group)
        .map(|i| (i, depth(i)))
        .collect();
    groups.sort_by_key(|g| std::cmp::Reverse(g.1));
    groups.into_iter().map(|g| g.0).collect()
}

/// `Coordinates`.
pub type Coordinates = (HashMap<String, f64>, HashMap<String, f64>);

/// Children's bounds: min x, max x, min y, max y.
pub type Bounds = (f64, f64, f64, f64);

/// The space between a nested group's title and its members.
const NESTED_TITLE_GAP: f64 = 8.0;

/// `nestedTitleRoom`: the room a nested group keeps beside its members for its title, gap
/// included.
pub fn nested_title_room(group: &LNode) -> f64 {
    match group.title_size {
        Some((_, h)) if h != 0.0 && !h.is_nan() => h + NESTED_TITLE_GAP,
        _ => 0.0,
    }
}

/// `nestedTitleBand`: the height of a nested group's title band, its top padding and its title
/// room.
pub fn nested_title_band(group: &LNode) -> f64 {
    group.padding_box.map_or(0.0, |p| p.top) + nested_title_room(group)
}

/// `applyNestedGroupBounds`: sizes a nested group around its children's bounds. With a
/// padding box each side grows by its own padding, so the title fits in the top (or the
/// bottom, when `title_below`); without one, the single `padding` is split between the sides.
pub fn apply_nested_group_bounds(group: &mut LNode, b: Bounds, title_below: bool) {
    let pad = group.padding.unwrap_or(20.0);
    let room = nested_title_room(group);
    let (l, r, t, bo) = match group.padding_box {
        Some(p) => (p.left, p.right, p.top, p.bottom),
        None => (pad / 2.0, pad / 2.0, pad / 2.0, pad / 2.0),
    };
    let left = b.0 - l;
    let right = b.1 + r;
    let top = b.2 - t - if title_below { 0.0 } else { room };
    let bottom = b.3 + bo + if title_below { room } else { 0.0 };
    group.x = Some((left + right) / 2.0);
    group.y = Some((top + bottom) / 2.0);
    group.width = Some(crate::jsnum::max(0.0, right - left));
    group.height = Some(crate::jsnum::max(0.0, bottom - top));
}

/// `childBounds`: edge labels count along the flow only.
fn child_bounds(children: &[&LNode], coords: &Coordinates) -> Option<Bounds> {
    let (cx, cy) = coords;
    let (mut min_x, mut max_x, mut min_y, mut max_y) = (
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
    );
    for c in children {
        let x = c.x.or_else(|| cx.get(&c.id).copied());
        let y = c.y.or_else(|| cy.get(&c.id).copied());
        let (w, h) = (c.width.unwrap_or(0.0), c.height.unwrap_or(0.0));
        if let (Some(x), Some(y)) = (x, y) {
            if !c.is_edge_label {
                min_x = crate::jsnum::min(min_x, x - w / 2.0);
                max_x = crate::jsnum::max(max_x, x + w / 2.0);
            }
            min_y = crate::jsnum::min(min_y, y - h / 2.0);
            max_y = crate::jsnum::max(max_y, y + h / 2.0);
        }
    }
    (min_x != f64::INFINITY && min_y != f64::INFINITY).then_some((min_x, max_x, min_y, max_y))
}

/// `solveLaneWidths`: lanes keep their content centres and grow until neighbours meet, each at
/// least as wide as its own content.
fn solve_lane_widths(ids: &[usize], centers: &[f64], base: &[f64]) -> HashMap<usize, f64> {
    let count = ids.len();
    let mut widths: HashMap<usize, f64> = HashMap::new();
    if count == 1 {
        widths.insert(ids[0], base[0]);
        return widths;
    }
    let d: Vec<f64> = (0..count - 1)
        .map(|i| centers[i + 1] - centers[i])
        .collect();
    let mut u = vec![0.0; count];
    for i in 0..count - 1 {
        u[i + 1] = 2.0 * d[i] - u[i];
    }
    let mut lower = 0.0_f64;
    let mut upper = f64::INFINITY;
    for i in 0..count {
        if i % 2 == 0 {
            lower = crate::jsnum::max(lower, base[i] - u[i]);
        } else {
            upper = crate::jsnum::min(upper, u[i] - base[i]);
        }
    }
    let x = if lower <= upper {
        (lower + upper) / 2.0
    } else {
        lower
    };
    for i in 0..count {
        let w = u[i] + if i % 2 == 0 { x } else { -x };
        widths.insert(ids[i], crate::jsnum::max(base[i], w));
    }
    widths
}

/// `sizeTopLevelLanes`.
fn size_top_level_lanes(
    layout: &mut Layout,
    top_level: &[usize],
    bounds: &HashMap<String, Bounds>,
) {
    let (mut gmin, mut gmax, mut max_pad) = (f64::INFINITY, f64::NEG_INFINITY, 0.0_f64);
    let mut max_band = TOP_LANE_TITLE_BAND_HEIGHT;
    for &li in top_level {
        let lane = &layout.nodes[li];
        let pad = lane.padding.unwrap_or(20.0);
        if pad > max_pad {
            max_pad = pad;
        }
        max_band = crate::jsnum::max(max_band, top_lane_title_band_height(lane));
        if let Some(b) = bounds.get(&lane.id) {
            gmin = crate::jsnum::min(gmin, b.2);
            gmax = crate::jsnum::max(gmax, b.3);
        }
    }
    if gmin == f64::INFINITY || gmax == f64::NEG_INFINITY {
        return;
    }
    let content_height = crate::jsnum::max(0.0, gmax - gmin);
    // Mermaid 12 keeps 36 above the content, 15 more than its 21 px band; a taller title keeps
    // the 15.
    let min_header_margin = crate::jsnum::max(
        MIN_HEADER_MARGIN,
        max_band + MIN_HEADER_MARGIN - TOP_LANE_TITLE_BAND_HEIGHT,
    );
    let vertical_margin = crate::jsnum::max(max_pad, min_header_margin);
    let lane_height = content_height + 2.0 * vertical_margin;
    let center_y = (gmin + gmax) / 2.0;
    for &li in top_level {
        let lane = &mut layout.nodes[li];
        lane.y = Some(center_y);
        lane.height = Some(lane_height);
        lane.swimlane_content_top = Some(gmin);
    }
    let mut sorted = top_level.to_vec();
    crate::jsnum::sort_by(&mut sorted, |&a, &b| {
        crate::jsnum::cmp(layout.nodes[a].x.unwrap_or(0.0) - layout.nodes[b].x.unwrap_or(0.0))
    });
    let mut ids = Vec::new();
    let mut centers = Vec::new();
    let mut base = Vec::new();
    for &li in &sorted {
        let lane = &layout.nodes[li];
        let Some(b) = bounds.get(&lane.id) else {
            continue;
        };
        ids.push(li);
        centers.push((b.0 + b.1) / 2.0);
        base.push(crate::jsnum::max(0.0, b.1 - b.0) + 2.0 * top_lane_horizontal_padding(lane));
    }
    if ids.is_empty() {
        return;
    }
    let widths = solve_lane_widths(&ids, &centers, &base);
    for &li in top_level {
        if let Some(&w) = widths.get(&li) {
            layout.nodes[li].width = Some(w);
        }
        assign_top_lane_title_rect(&mut layout.nodes[li]);
    }
}

/// `writeBackToLayoutData`.
pub fn write_back(
    layout: &mut Layout,
    g: &Graph,
    ordered: &[Vec<String>],
    coords: &Coordinates,
    node_gap: f64,
    layer_gap: f64,
) {
    let (cx, cy) = coords;
    for (layer_index, layer) in ordered.iter().enumerate() {
        for (order_index, id) in layer.iter().enumerate() {
            let Some(n) = g.by_id.get(id).and_then(|n| n.node) else {
                continue;
            };
            let node = &mut layout.nodes[n];
            node.layer = Some(layer_index);
            node.order = Some(order_index);
            node.x = Some(cx.get(id).copied().unwrap_or(order_index as f64 * node_gap));
            node.y = Some(
                cy.get(id)
                    .copied()
                    .unwrap_or(layer_index as f64 * layer_gap),
            );
        }
    }
    for n in &mut layout.nodes {
        if n.is_edge_label
            && let (Some(&x), Some(&y)) = (cx.get(&n.id), cy.get(&n.id))
        {
            n.x = Some(x);
            n.y = Some(y);
        }
    }
    let model = LaneModel::build(&layout.nodes);
    // BT is mirrored later, so the title room goes below the members until then.
    let title_below = layout.direction == "BT";
    let mut bounds: HashMap<String, Bounds> = HashMap::new();
    let mut top_level: Vec<usize> = Vec::new();
    for gi in groups_deepest_first(layout) {
        let gid = layout.nodes[gi].id.clone();
        if model.is_lane(&gid) {
            top_level.push(gi);
        }
        let children: Vec<&LNode> = layout
            .nodes
            .iter()
            .filter(|c| c.parent_id.as_deref() == Some(&gid))
            .collect();
        let b = child_bounds(&children, coords);
        let group = &mut layout.nodes[gi];
        match b {
            None => {
                group.x = Some(group.x.unwrap_or(0.0));
                group.y = Some(group.y.unwrap_or(0.0));
                group.width = Some(group.width.unwrap_or(0.0));
                group.height = Some(group.height.unwrap_or(0.0));
            }
            Some(b) if group.parent_id.is_some() => {
                apply_nested_group_bounds(group, b, title_below);
                bounds.insert(gid, b);
            }
            Some(b) => {
                let pad = group.padding.unwrap_or(20.0);
                group.x = Some((b.0 + b.1) / 2.0);
                group.y = Some((b.2 + b.3) / 2.0);
                group.width = Some(
                    crate::jsnum::max(0.0, b.1 - b.0) + 2.0 * top_lane_horizontal_padding(group),
                );
                group.height = Some(crate::jsnum::max(0.0, b.3 - b.2) + pad);
                bounds.insert(gid, b);
            }
        }
    }
    if !top_level.is_empty() && !bounds.is_empty() {
        size_top_level_lanes(layout, &top_level, &bounds);
    }
}
