// Ported from @mermaid-js/core 13.0.0, `src/layout/swimlane/adapter.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The engine's own layout data built from a [`LayoutGraph`], and the [`LayoutModel`] built
//! back from it.

use std::collections::{HashMap, HashSet};

use super::super::LayoutError;
use super::super::graph::finite;
use super::super::types::{
    Axis, Dir, LayoutGraph, LayoutModel, LayoutModelEdge, LayoutModelGroup, LayoutModelNode, Point,
    RoutePoint, Side,
};
use super::direction::lr_transform::left_title_band_width;
use super::end_labels::place_end_labels;
use super::helpers::{nested_title_band, top_lane_horizontal_padding, top_lane_title_band_height};
use super::lane_fit::{is_placed, shift_beyond};
use super::lanes::LaneModel;
use super::placeholder::{BoxC, placeholder_route};
use super::{
    LAYOUT_EDGE_LIMIT, LAYOUT_NODE_LIMIT, LEdge, LNode, Layout, LayoutConfig, Rect, Tuning,
};
use crate::jsnum::{max, min};

/// Rejects what `tree` and `layered` reject, with their messages, and `grid`; past
/// [`LAYOUT_NODE_LIMIT`] nodes and labels or [`LAYOUT_EDGE_LIMIT`] edges naiad stops too.
fn check(graph: &LayoutGraph) -> Result<(), LayoutError> {
    let mut ids = HashSet::new();
    let mut add = |id: &str, what: &str| {
        if !ids.insert(id.to_owned()) {
            return Err(LayoutError::new(format!("duplicate {what} id '{id}'")));
        }
        Ok(())
    };
    for n in &graph.nodes {
        add(&n.id, "node")?;
        finite(n.width, format_args!("width of node '{}'", n.id))?;
        finite(n.height, format_args!("height of node '{}'", n.id))?;
    }
    for g in &graph.groups {
        add(&g.id, "group")?;
        let p = g.padding;
        for v in [p.top, p.right, p.bottom, p.left] {
            finite(v, format_args!("padding of group '{}'", g.id))?;
        }
        if let Some(t) = g.title {
            finite(t.width, format_args!("title width of group '{}'", g.id))?;
            finite(t.height, format_args!("title height of group '{}'", g.id))?;
        }
    }
    let mut edges = HashSet::new();
    for e in &graph.edges {
        if !edges.insert(e.id.as_str()) {
            return Err(LayoutError::new(format!("duplicate edge id '{}'", e.id)));
        }
        if !ids.contains(&e.source) {
            return Err(LayoutError::new(format!(
                "edge '{}' has unknown source '{}'",
                e.id, e.source
            )));
        }
        if !ids.contains(&e.target) {
            return Err(LayoutError::new(format!(
                "edge '{}' has unknown target '{}'",
                e.id, e.target
            )));
        }
        for s in [e.label, e.start_label, e.end_label].into_iter().flatten() {
            finite(s.width, format_args!("label width of edge '{}'", e.id))?;
            finite(s.height, format_args!("label height of edge '{}'", e.id))?;
        }
    }
    finite(graph.spacing.node, format_args!("spacing.node"))?;
    finite(graph.spacing.rank, format_args!("spacing.rank"))?;
    finite(
        graph.diagram_padding.unwrap_or(0.0),
        format_args!("diagramPadding"),
    )?;
    if let Some(grid) = graph.grid {
        return Err(LayoutError::new(format!(
            "grid is not supported by swimlane, got {}",
            crate::jsnum::to_string(grid)
        )));
    }
    let labels = graph.edges.iter().filter(|e| e.label.is_some()).count();
    if graph.nodes.len() + labels > LAYOUT_NODE_LIMIT || graph.edges.len() > LAYOUT_EDGE_LIMIT {
        return Err(LayoutError::new(format!(
            "swimlane lays out at most {LAYOUT_NODE_LIMIT} nodes (an edge label counts as one) and {LAYOUT_EDGE_LIMIT} edges"
        )));
    }
    Ok(())
}

fn dir_name(d: Dir) -> &'static str {
    match d {
        Dir::TB => "TB",
        Dir::BT => "BT",
        Dir::LR => "LR",
        Dir::RL => "RL",
    }
}

/// `toLayoutData`: the internal data for `graph`. A group's v12 `padding` is its side padding;
/// its whole padding box and title size ride along for nested boxes and title bands.
///
/// # Errors
///
/// [`LayoutError`] as `check`.
pub fn to_layout_data(graph: &LayoutGraph, tuning: Tuning) -> Result<Layout, LayoutError> {
    check(graph)?;
    let mut nodes: Vec<LNode> = graph
        .groups
        .iter()
        .rev()
        .map(|g| LNode {
            id: g.id.clone(),
            is_group: true,
            padding: Some(max(g.padding.left, g.padding.right)),
            padding_box: Some(g.padding),
            parent_id: g.parent.clone(),
            title_size: g.title.map(|t| (t.width, t.height)),
            ..LNode::default()
        })
        .collect();
    nodes.extend(graph.nodes.iter().map(|n| LNode {
        id: n.id.clone(),
        width: Some(n.width),
        height: Some(n.height),
        parent_id: n.parent.clone(),
        shape: n.shape.clone().unwrap_or_default(),
        ..LNode::default()
    }));
    Ok(Layout {
        nodes,
        edges: graph
            .edges
            .iter()
            .map(|e| LEdge {
                id: e.id.clone(),
                start: e.source.clone(),
                end: e.target.clone(),
                label: e.label.map(|l| (l.width, l.height)),
                ..LEdge::default()
            })
            .collect(),
        direction: dir_name(graph.direction).into(),
        config: LayoutConfig {
            node_spacing: graph.spacing.node,
            rank_spacing: graph.spacing.rank,
            tuning,
        },
        lane_order: None,
    })
}

fn coord(n: &LNode, x: bool) -> f64 {
    if x { n.x } else { n.y }.unwrap_or(0.0)
}

/// The far side of a placed box along the axis, or its near side.
fn edge_of(n: &LNode, x: bool, far: bool) -> f64 {
    let half = if x { n.width } else { n.height }.unwrap_or(0.0) / 2.0;
    coord(n, x) + if far { half } else { -half }
}

/// `placeEmptyLanes`: lanes the author left empty get a band of their own, between their
/// neighbours in `lane_order`, as wide as their title needs.
fn place_empty_lanes(data: &mut Layout, lane_order: &[String]) {
    let by_id = data.index();
    let lanes: Vec<usize> = lane_order
        .iter()
        .filter_map(|id| by_id.get(id).copied())
        .collect();
    if lanes.iter().all(|&l| is_placed(&data.nodes[l])) {
        return;
    }
    let sideways = data.direction == "LR" || data.direction == "RL";
    let cross_x = !sideways;
    let reference = lanes.iter().copied().find(|&l| is_placed(&data.nodes[l]));
    let band = if sideways {
        left_title_band_width(lanes.iter().map(|&l| &data.nodes[l]))
    } else {
        0.0
    };
    let flow_size = match reference {
        Some(r) => if sideways {
            data.nodes[r].width
        } else {
            data.nodes[r].height
        }
        .unwrap_or(0.0),
        None => 2.0 * 36.0 + band,
    };
    let flow_centre = match reference {
        Some(r) => coord(&data.nodes[r], sideways),
        None => flow_size / 2.0,
    };
    let mut at = reference.map_or(0.0, |r| edge_of(&data.nodes[r], cross_x, false));
    for l in lanes {
        if is_placed(&data.nodes[l]) {
            at = edge_of(&data.nodes[l], cross_x, true);
            continue;
        }
        let pad = top_lane_horizontal_padding(&data.nodes[l]);
        let title_width = data.nodes[l].title_size.map_or(0.0, |t| t.0);
        let size = max(2.0 * pad, title_width + 2.0 * pad);
        shift_beyond(data, cross_x, at, size);
        let lane = &mut data.nodes[l];
        let (cross, flow) = (at + size / 2.0, flow_centre);
        let (x, y) = if cross_x {
            (cross, flow)
        } else {
            (flow, cross)
        };
        lane.x = Some(x);
        lane.y = Some(y);
        let (w, h) = if sideways {
            (flow_size, size)
        } else {
            (size, flow_size)
        };
        lane.width = Some(w);
        lane.height = Some(h);
        let left = x - w / 2.0;
        let top = y - h / 2.0;
        lane.group_title_rect = Some(if sideways {
            Rect {
                left,
                right: left + band,
                top,
                bottom: top + h,
            }
        } else {
            Rect {
                left,
                right: left + w,
                top,
                bottom: top + top_lane_title_band_height(lane),
            }
        });
        at += size;
    }
}

fn box_of(n: Option<&LNode>) -> BoxC {
    n.map_or(BoxC::default(), |n| BoxC {
        x: n.x.unwrap_or(0.0),
        y: n.y.unwrap_or(0.0),
        width: n.width.unwrap_or(0.0),
        height: n.height.unwrap_or(0.0),
    })
}

/// The side of `b` a route end `p` lies on.
fn side_of(b: &BoxC, p: &RoutePoint) -> Side {
    let d = [
        (Side::Top, (p.y - (b.y - b.height / 2.0)).abs()),
        (Side::Bottom, (p.y - (b.y + b.height / 2.0)).abs()),
        (Side::Left, (p.x - (b.x - b.width / 2.0)).abs()),
        (Side::Right, (p.x - (b.x + b.width / 2.0)).abs()),
    ];
    let mut best = d[0];
    for s in &d[1..] {
        if s.1 < best.1 {
            best = *s;
        }
    }
    best.0
}

/// Whether group `group` holds `id`, however deep.
fn holds(data: &Layout, by_id: &HashMap<String, usize>, group: &str, id: &str) -> bool {
    let parent = |id: &str| {
        by_id
            .get(id)
            .and_then(|&i| data.nodes[i].parent_id.as_deref())
    };
    let mut seen = HashSet::new();
    let mut p = parent(id);
    while let Some(c) = p {
        if !seen.insert(c) {
            break;
        }
        if c == group {
            return true;
        }
        p = parent(c);
    }
    false
}

/// The edges' routes, in the order of the graph's edges.
fn routes(
    graph: &LayoutGraph,
    data: &Layout,
    by_id: &HashMap<String, usize>,
) -> Vec<LayoutModelEdge> {
    let node = |id: &str| by_id.get(id).map(|&i| &data.nodes[i]);
    let flow_vertical = data.direction == "TB" || data.direction == "BT";
    let mut edge_by_id: HashMap<&str, &LEdge> = HashMap::new();
    for e in &data.edges {
        edge_by_id.insert(&e.id, e);
    }
    graph
        .edges
        .iter()
        .map(|e| {
            let s = box_of(node(&e.source));
            let t = box_of(node(&e.target));
            let own = edge_by_id.get(e.id.as_str()).copied();
            let all = own.and_then(|o| o.points.as_deref()).unwrap_or(&[]);
            let routed: Vec<_> = (0..all.len())
                .filter(|&i| {
                    i == 0
                        || (all[i].x - all[i - 1].x).abs() + (all[i].y - all[i - 1].y).abs() > 1e-6
                })
                .map(|i| all[i])
                .collect();
            let nested = holds(data, by_id, &e.source, &e.target)
                || holds(data, by_id, &e.target, &e.source);
            let (points, ports) = if routed.len() < 2 || nested {
                placeholder_route(&s, &t, flow_vertical, e.source == e.target)
            } else {
                let points: Vec<RoutePoint> = (0..routed.len())
                    .map(|i| {
                        let p = routed[i];
                        let prev = if i > 0 { routed[i - 1] } else { routed[i + 1] };
                        RoutePoint {
                            x: p.x,
                            y: p.y,
                            axis: if (prev.x - p.x).abs() < 0.5 {
                                Axis::V
                            } else {
                                Axis::H
                            },
                        }
                    })
                    .collect();
                let ports = (
                    side_of(&s, &points[0]),
                    side_of(&t, &points[points.len() - 1]),
                );
                (points, ports)
            };
            let label = own
                .and_then(|o| o.label_node_id.as_deref())
                .filter(|id| !id.is_empty())
                .and_then(node)
                .map(|l| Point {
                    x: l.x.unwrap_or(0.0),
                    y: l.y.unwrap_or(0.0),
                });
            LayoutModelEdge {
                curve: None,
                radius: None,
                id: e.id.clone(),
                points,
                label,
                start_label: None,
                end_label: None,
                ports,
            }
        })
        .collect()
}

/// The centre of a group's title band.
fn title_of(g: &LNode, is_lane: bool) -> Point {
    if let Some(r) = g.group_title_rect {
        return Point {
            x: (r.left + r.right) / 2.0,
            y: (r.top + r.bottom) / 2.0,
        };
    }
    let top = g.y.unwrap_or(0.0) - g.height.unwrap_or(0.0) / 2.0;
    let band = if is_lane {
        top_lane_title_band_height(g)
    } else {
        nested_title_band(g)
    };
    Point {
        x: g.x.unwrap_or(0.0),
        y: top + band / 2.0,
    }
}

/// Moves the whole model by `dx`, `dy`.
fn translate(model: &mut LayoutModel, dx: f64, dy: f64) {
    let mv = |p: &mut Point| {
        p.x += dx;
        p.y += dy;
    };
    for b in &mut model.nodes {
        b.x += dx;
        b.y += dy;
    }
    for g in &mut model.groups {
        g.x += dx;
        g.y += dy;
        mv(&mut g.title);
    }
    for e in &mut model.edges {
        for p in &mut e.points {
            p.x += dx;
            p.y += dy;
        }
        for l in [&mut e.label, &mut e.start_label, &mut e.end_label]
            .into_iter()
            .flatten()
        {
            mv(l);
        }
    }
}

/// The extent of everything drawn: boxes, routes and labels.
fn extent(graph: &LayoutGraph, model: &LayoutModel) -> [f64; 4] {
    let (mut x0, mut y0, mut x1, mut y1) = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    let mut take = |x: f64, y: f64, w: f64, h: f64| {
        x0 = min(x0, x - w / 2.0);
        x1 = max(x1, x + w / 2.0);
        y0 = min(y0, y - h / 2.0);
        y1 = max(y1, y + h / 2.0);
    };
    for b in &model.nodes {
        take(b.x, b.y, b.width, b.height);
    }
    for b in &model.groups {
        take(b.x, b.y, b.width, b.height);
    }
    for (e, placed) in graph.edges.iter().zip(&model.edges) {
        for p in &placed.points {
            take(p.x, p.y, 0.0, 0.0);
        }
        for (at, size) in [
            (placed.label, e.label),
            (placed.start_label, e.start_label),
            (placed.end_label, e.end_label),
        ] {
            if let Some(at) = at {
                let (w, h) = size.map_or((0.0, 0.0), |s| (s.width, s.height));
                take(at.x, at.y, w, h);
            }
        }
    }
    if x0 == f64::INFINITY {
        [0.0, 0.0, 0.0, 0.0]
    } else {
        [x0, y0, x1, y1]
    }
}

/// `toLayoutModel`: every graph node and group, plus the default lane when the engine made one
/// (`__swimlane_default__`), with end labels placed, moved so the drawing starts at
/// `diagramPadding`. Groups are in the engine's order (the graph's reversed, then the default
/// lane); look them up by id.
pub fn to_layout_model(graph: &LayoutGraph, data: &mut Layout) -> LayoutModel {
    let order = data.lane_order.clone().unwrap_or_default();
    place_empty_lanes(data, &order);
    let lanes = LaneModel::build(&data.nodes);
    let by_id = data.index();
    let node = |id: &str| by_id.get(id).map(|&i| &data.nodes[i]);
    let nodes = graph
        .nodes
        .iter()
        .map(|n| {
            let b = box_of(node(&n.id));
            LayoutModelNode {
                id: n.id.clone(),
                x: b.x,
                y: b.y,
                width: b.width,
                height: b.height,
            }
        })
        .collect();
    let edges = routes(graph, data, &by_id);
    // `new Map(...)` keeps the first place of an id and the last value.
    let mut groups: Vec<LayoutModelGroup> = Vec::new();
    for g in data.nodes.iter().filter(|n| n.is_group) {
        let b = box_of(Some(g));
        let placed = LayoutModelGroup {
            id: g.id.clone(),
            x: b.x,
            y: b.y,
            width: b.width,
            height: b.height,
            title: title_of(g, lanes.is_lane(&g.id)),
        };
        match groups.iter_mut().find(|o| o.id == g.id) {
            Some(o) => *o = placed,
            None => groups.push(placed),
        }
    }
    let mut model = LayoutModel {
        warnings: Vec::new(),
        width: 0.0,
        height: 0.0,
        nodes,
        edges,
        groups,
        direction: graph.direction,
    };
    place_end_labels(graph, &mut model);
    let [x0, y0, x1, y1] = extent(graph, &model);
    let pad = graph.diagram_padding.unwrap_or(0.0);
    translate(&mut model, pad - x0, pad - y0);
    model.width = x1 - x0 + 2.0 * pad;
    model.height = y1 - y0 + 2.0 * pad;
    model
}
