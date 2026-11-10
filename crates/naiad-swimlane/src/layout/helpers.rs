// Ported from mermaid 12.3.0,
// `src/rendering-util/layout-algorithms/swimlanes/helpers.ts` and `edgeLabelNodes.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Preparing the layout data for the swimlane layout (lanes, the default lane, label nodes),
//! the graph the Sugiyama phases lay out, and writing their positions back.

use std::collections::{HashMap, HashSet};

use super::anchored::{collect_anchored_ids, resolve_host};
use super::lanes::LaneModel;
use super::{LEdge, LNode, Layout, Rect};

/// `DEFAULT_SWIMLANE_ID`.
pub const DEFAULT_SWIMLANE_ID: &str = "__swimlane_default__";

const TOP_LANE_TITLE_BAND_HEIGHT: f64 = 21.0;
const MIN_TOP_LANE_HORIZONTAL_PADDING: f64 = 20.0;

fn top_lane_horizontal_padding(lane: &LNode) -> f64 {
    lane.padding
        .unwrap_or(MIN_TOP_LANE_HORIZONTAL_PADDING)
        .max(MIN_TOP_LANE_HORIZONTAL_PADDING)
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
    let title_height = TOP_LANE_TITLE_BAND_HEIGHT.min((header_bottom - top).max(0.0));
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

/// The lane a node sits in, or the node itself when it is a lane.
fn lane_id_or_self<'a>(model: &'a LaneModel, id: &'a str) -> Option<&'a str> {
    if model.is_lane(id) {
        Some(id)
    } else {
        model.lane_id_of(id)
    }
}

fn is_empty_lane(layout: &Layout, lane_id: &str) -> bool {
    !layout
        .nodes
        .iter()
        .any(|n| n.parent_id.as_deref() == Some(lane_id))
        && !layout
            .edges
            .iter()
            .any(|e| e.start == lane_id || e.end == lane_id)
}

/// `dropLanesEmptiedBySharedNodes`: the warnings it logs are returned.
fn drop_lanes_emptied_by_shared_nodes(layout: &mut Layout, warnings: &mut Vec<String>) {
    let model = LaneModel::build(&layout.nodes);
    let lane_ids: HashSet<String> = layout
        .nodes
        .iter()
        .filter(|n| model.is_lane(&n.id))
        .map(|n| n.id.clone())
        .collect();
    let mut emptied: Vec<String> = Vec::new();
    for (node, kept_by, dropped_from) in &layout.dropped {
        if let Some(kept) = lane_id_or_self(&model, kept_by)
            && kept != dropped_from
            && lane_ids.contains(dropped_from)
        {
            warnings.push(format!(
                "Swimlane node \"{node}\" is listed in lanes \"{kept}\" and \"{dropped_from}\"; it is drawn in \"{kept}\" only."
            ));
            if !emptied.contains(dropped_from) {
                emptied.push(dropped_from.clone());
            }
        }
    }
    for lane in emptied {
        if let Some(i) = layout.nodes.iter().position(|n| n.id == lane)
            && is_empty_lane(layout, &lane)
        {
            layout.nodes.remove(i);
        }
    }
}

/// `prepareLayoutForSwimlanes` and `createEdgeLabelNodes`: returns the warnings v12 logs.
pub fn prepare(layout: &mut Layout) -> Vec<String> {
    let mut warnings = Vec::new();
    drop_lanes_emptied_by_shared_nodes(layout, &mut warnings);
    let model = LaneModel::build(&layout.nodes);
    for n in &layout.nodes {
        if n.is_group && !model.is_lane(&n.id) {
            warnings.push(format!(
                "Swimlane subgraph \"{}\" is nested in \"{}\"; only top-level subgraphs are lanes, so it is drawn as a plain box.",
                n.id,
                n.parent_id.as_deref().unwrap_or("undefined")
            ));
        }
    }
    for n in &mut layout.nodes {
        if model.is_lane(&n.id) {
            n.shape = "swimlane".into();
        }
    }
    let loose: Vec<usize> = (0..layout.nodes.len())
        .filter(|&i| !layout.nodes[i].is_group && layout.nodes[i].parent_id.is_none())
        .collect();
    if !loose.is_empty() {
        match layout
            .nodes
            .iter()
            .position(|n| n.id == DEFAULT_SWIMLANE_ID)
        {
            None => {
                let color = layout
                    .nodes
                    .iter()
                    .fold(-1.0_f64, |m, n| m.max(n.color_index.unwrap_or(-1.0)))
                    + 1.0;
                layout.nodes.push(LNode {
                    id: DEFAULT_SWIMLANE_ID.into(),
                    is_group: true,
                    shape: "swimlane".into(),
                    padding: Some(20.0),
                    color_index: Some(color),
                    ..LNode::default()
                });
            }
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
    create_edge_label_nodes(layout);
    warnings
}

/// `createEdgeLabelNodes`.
fn create_edge_label_nodes(layout: &mut Layout) {
    let by_id = layout.index();
    let mut add_nodes = Vec::new();
    let mut add_edges = Vec::new();
    for ei in 0..layout.edges.len() {
        let e = &layout.edges[ei];
        if !e.has_label || e.is_layout_only || e.label_node_id.is_some() {
            continue;
        }
        let (Some(&si), Some(&ti)) = (by_id.get(&e.start), by_id.get(&e.end)) else {
            continue;
        };
        let (s, t) = (&layout.nodes[si], &layout.nodes[ti]);
        let label_id = format!("edge-label-{}-{}-{}", e.start, e.end, e.id);
        let lane = if s.parent_id != t.parent_id {
            t.parent_id.clone()
        } else {
            s.parent_id.clone()
        };
        add_nodes.push(LNode {
            id: label_id.clone(),
            shape: "labelRect".into(),
            width: Some(0.0),
            height: Some(0.0),
            is_edge_label: true,
            is_dummy: true,
            parent_id: lane,
            edge_start: e.start.clone(),
            edge_end: e.end.clone(),
            label_of: e.data,
            ..LNode::default()
        });
        let (id, start, end) = (e.id.clone(), e.start.clone(), e.end.clone());
        let e = &mut layout.edges[ei];
        e.label_node_id = Some(label_id.clone());
        e.has_label = false;
        add_edges.push(LEdge {
            id: format!("{id}-to-label"),
            start,
            end: label_id.clone(),
            is_layout_only: true,
            ..LEdge::default()
        });
        add_edges.push(LEdge {
            id: format!("{id}-from-label"),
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

/// `toGraphView`.
pub fn to_graph_view(layout: &Layout) -> Graph {
    let all: Vec<usize> = (0..layout.nodes.len())
        .filter(|&i| !layout.nodes[i].is_edge_label)
        .collect();
    let all_nodes: Vec<LNode> = all.iter().map(|&i| layout.nodes[i].clone()).collect();
    let mut by_index: HashMap<String, usize> = HashMap::new();
    for (k, n) in all_nodes.iter().enumerate() {
        by_index.insert(n.id.clone(), k);
    }
    let anchored = collect_anchored_ids(&all_nodes);
    let host_of = |id: &str| -> String {
        if anchored.contains(id) {
            resolve_host(id, &by_index, &all_nodes).unwrap_or_else(|| id.to_owned())
        } else {
            id.to_owned()
        }
    };
    let mut by_id = HashMap::new();
    for &i in &all {
        let n = &layout.nodes[i];
        if !anchored.contains(&n.id) {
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
    }
    let mut edges = Vec::new();
    for (ei, e) in layout.edges.iter().enumerate() {
        if e.start.is_empty() || e.end.is_empty() || e.is_layout_only {
            continue;
        }
        let (src, dst) = (host_of(&e.start), host_of(&e.end));
        if src == dst {
            continue;
        }
        edges.push(EdgeRef {
            id: e.id.clone(),
            src,
            dst,
            r: ei,
        });
    }
    let mut nodes: Vec<String> = all
        .iter()
        .rev()
        .filter(|&&i| layout.nodes[i].is_group && !anchored.contains(&layout.nodes[i].id))
        .map(|&i| layout.nodes[i].id.clone())
        .collect();
    nodes.extend(
        all.iter()
            .filter(|&&i| !layout.nodes[i].is_group && !anchored.contains(&layout.nodes[i].id))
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
    let anchored = collect_anchored_ids(&layout.nodes);
    for n in &mut layout.nodes {
        if n.is_edge_label
            && let (Some(&x), Some(&y)) = (cx.get(&n.id), cy.get(&n.id))
        {
            n.x = Some(x);
            n.y = Some(y);
        }
    }
    let model = LaneModel::build(&layout.nodes);
    let mut bounds: HashMap<String, (f64, f64, f64, f64)> = HashMap::new();
    let mut top_level: Vec<usize> = Vec::new();
    for gi in groups_deepest_first(layout) {
        let gid = layout.nodes[gi].id.clone();
        if model.is_lane(&gid) {
            top_level.push(gi);
        }
        let (mut min_x, mut max_x, mut min_y, mut max_y) = (
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
        );
        for c in &layout.nodes {
            if c.parent_id.as_deref() != Some(&gid) || anchored.contains(&c.id) {
                continue;
            }
            let x = c.x.or_else(|| cx.get(&c.id).copied());
            let y = c.y.or_else(|| cy.get(&c.id).copied());
            let (w, h) = (c.width.unwrap_or(0.0), c.height.unwrap_or(0.0));
            if let (Some(x), Some(y)) = (x, y) {
                if !c.is_edge_label {
                    min_x = naiad_core::jsnum::min(min_x, x - w / 2.0);
                    max_x = naiad_core::jsnum::max(max_x, x + w / 2.0);
                }
                min_y = naiad_core::jsnum::min(min_y, y - h / 2.0);
                max_y = naiad_core::jsnum::max(max_y, y + h / 2.0);
            }
        }
        let group = &mut layout.nodes[gi];
        if min_x == f64::INFINITY || min_y == f64::INFINITY {
            group.x = Some(group.x.unwrap_or(0.0));
            group.y = Some(group.y.unwrap_or(0.0));
            group.width = Some(group.width.unwrap_or(0.0));
            group.height = Some(group.height.unwrap_or(0.0));
        } else {
            let pad = group.padding.unwrap_or(20.0);
            let hpad = if group.parent_id.is_some() {
                pad
            } else {
                2.0 * top_lane_horizontal_padding(group)
            };
            group.x = Some((min_x + max_x) / 2.0);
            group.y = Some((min_y + max_y) / 2.0);
            group.width = Some((max_x - min_x).max(0.0) + hpad);
            group.height = Some((max_y - min_y).max(0.0) + pad);
            bounds.insert(gid, (min_x, max_x, min_y, max_y));
        }
    }
    if top_level.is_empty() || bounds.is_empty() {
        return;
    }
    let (mut gmin, mut gmax, mut max_pad) = (f64::INFINITY, f64::NEG_INFINITY, 0.0_f64);
    for &li in &top_level {
        let lane = &layout.nodes[li];
        let pad = lane.padding.unwrap_or(20.0);
        if pad > max_pad {
            max_pad = pad;
        }
        if let Some(b) = bounds.get(&lane.id) {
            gmin = naiad_core::jsnum::min(gmin, b.2);
            gmax = naiad_core::jsnum::max(gmax, b.3);
        }
    }
    if gmin == f64::INFINITY || gmax == f64::NEG_INFINITY {
        return;
    }
    let content_height = (gmax - gmin).max(0.0);
    let vertical_margin = max_pad.max(36.0);
    let lane_height = content_height + 2.0 * vertical_margin;
    let center_y = (gmin + gmax) / 2.0;
    for &li in &top_level {
        let lane = &mut layout.nodes[li];
        lane.y = Some(center_y);
        lane.height = Some(lane_height);
        lane.swimlane_content_top = Some(gmin);
    }
    let mut sorted = top_level.clone();
    naiad_core::jsnum::sort_by(&mut sorted, |&a, &b| {
        naiad_core::jsnum::cmp(layout.nodes[a].x.unwrap_or(0.0) - layout.nodes[b].x.unwrap_or(0.0))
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
        base.push((b.1 - b.0).max(0.0) + 2.0 * top_lane_horizontal_padding(lane));
    }
    let count = ids.len();
    if count == 0 {
        return;
    }
    let mut widths: HashMap<usize, f64> = HashMap::new();
    if count == 1 {
        widths.insert(ids[0], base[0]);
    } else {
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
                lower = naiad_core::jsnum::max(lower, base[i] - u[i]);
            } else {
                upper = naiad_core::jsnum::min(upper, u[i] - base[i]);
            }
        }
        let x = if lower <= upper {
            (lower + upper) / 2.0
        } else {
            lower
        };
        for i in 0..count {
            let w = u[i] + if i % 2 == 0 { x } else { -x };
            widths.insert(ids[i], naiad_core::jsnum::max(base[i], w));
        }
    }
    for &li in &top_level {
        if let Some(&w) = widths.get(&li) {
            layout.nodes[li].width = Some(w);
        }
        assign_top_lane_title_rect(&mut layout.nodes[li]);
    }
}
