// Ported from @mermaid-js/core 13.0.0-alpha.3,
// `src/layout/swimlane/direction/terminalLegAlignment.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! `alignTerminalLegsToPorts`: an edge's terminal leg moves along the rail it turns onto, so it
//! meets its node where the node's shape has a port: a diamond at the vertex of the face, a
//! rectangle at the face centre when endpoint clipping left the leg against a corner.

use super::super::{LEdge, LNode, P, Rect, Side, is_diamond_shape};
use super::NodeMap;
use super::endpoint::CORNER_CLEARANCE;
use super::geometry::{
    RectEntry, collect_node_rect_entries, dedupe, rect_of_node, same_x, same_y, simplify,
};
use super::terminal_geometry::{
    EPS, Face, along, clear_of_nodes, clear_of_other_edges, face_is_own, runs_along_x,
};

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < EPS
}

fn within(v: f64, lo: f64, hi: f64) -> bool {
    v >= lo - EPS && v <= hi + EPS
}

fn vertical_leg_face(endpoint: P, next: P, r: &Rect) -> Option<Side> {
    if !same_x(endpoint, next, EPS) || !within(endpoint.x, r.left, r.right) {
        return None;
    }
    if near(endpoint.y, r.bottom) && next.y > endpoint.y {
        return Some(Side::Bottom);
    }
    (near(endpoint.y, r.top) && next.y < endpoint.y).then_some(Side::Top)
}

fn horizontal_leg_face(endpoint: P, next: P, r: &Rect) -> Option<Side> {
    if !same_y(endpoint, next, EPS) || !within(endpoint.y, r.top, r.bottom) {
        return None;
    }
    if near(endpoint.x, r.right) && next.x > endpoint.x {
        return Some(Side::Right);
    }
    (near(endpoint.x, r.left) && next.x < endpoint.x).then_some(Side::Left)
}

struct Terminal {
    node: usize,
    rect: Rect,
    side: Side,
    /// The route from the terminal outward.
    route: Vec<P>,
}

/// `terminalAt`: the route ordered from the terminal outward, when its first leg leaves a face
/// and turns.
fn terminal_at(e: &LEdge, at_start: bool, nodes: &[LNode], map: &NodeMap) -> Option<Terminal> {
    let mut route = dedupe(e.points.as_deref().unwrap_or(&[]), EPS);
    let node = map.get(if at_start { &e.start } else { &e.end })?;
    let rect = rect_of_node(&nodes[node])?;
    if route.len() < 3 {
        return None;
    }
    if !at_start {
        route.reverse();
    }
    let side = vertical_leg_face(route[0], route[1], &rect)
        .or_else(|| horizontal_leg_face(route[0], route[1], &rect))?;
    let x = runs_along_x(side);
    if near(along(route[1], x), along(route[2], x)) {
        return None;
    }
    Some(Terminal {
        node,
        rect,
        side,
        route,
    })
}

/// `alignedCoord`: where the terminal leg belongs on its face, or `None` when it stays put.
fn aligned_coord(t: &Terminal, nodes: &[LNode]) -> Option<f64> {
    let x = runs_along_x(t.side);
    let n = &nodes[t.node];
    let centre = if x { n.x } else { n.y }.unwrap_or(0.0);
    let at = along(t.route[0], x);
    if (at - centre).abs() < EPS {
        return None;
    }
    if is_diamond_shape(&n.shape) {
        return Some(centre);
    }
    let (lo, hi) = if x {
        (t.rect.left, t.rect.right)
    } else {
        (t.rect.top, t.rect.bottom)
    };
    (crate::jsnum::min(at - lo, hi - at) <= CORNER_CLEARANCE + EPS).then_some(centre)
}

fn align_terminal(
    k: usize,
    t: &Terminal,
    at_start: bool,
    edges: &mut [LEdge],
    nodes: &[LNode],
    real: &[RectEntry],
    labels: &[RectEntry],
) -> bool {
    let Some(target) = aligned_coord(t, nodes) else {
        return false;
    };
    let face = Face {
        node: nodes[t.node].id.clone(),
        rect: t.rect,
        side: t.side,
    };
    if !face_is_own(&face, k, edges, &[]) {
        return false;
    }
    let x = runs_along_x(t.side);
    let set = |p: P| {
        if x {
            P::new(target, p.y)
        } else {
            P::new(p.x, target)
        }
    };
    let mut outward = vec![set(t.route[0]), set(t.route[1])];
    outward.extend_from_slice(&t.route[2..]);
    let moved_outward = simplify(dedupe(&outward, EPS));
    let mut current = t.route.clone();
    let mut moved = moved_outward;
    if !at_start {
        current.reverse();
        moved.reverse();
    }
    if !clear_of_nodes(&edges[k], &moved, real, labels)
        || !clear_of_other_edges(k, &current, &moved, edges, &[])
    {
        return false;
    }
    edges[k].points = Some(moved);
    true
}

/// `alignTerminalLegsToPorts`: returns whether any route changed.
pub fn align_terminal_legs_to_ports(edges: &mut [LEdge], nodes: &[LNode], map: &NodeMap) -> bool {
    let (real, labels) = collect_node_rect_entries(map.values().map(|i| &nodes[i]));
    let mut changed = false;
    for k in 0..edges.len() {
        if edges[k].is_layout_only {
            continue;
        }
        for at_start in [true, false] {
            if let Some(t) = terminal_at(&edges[k], at_start, nodes, map)
                && align_terminal(k, &t, at_start, edges, nodes, &real, &labels)
            {
                changed = true;
            }
        }
    }
    changed
}
