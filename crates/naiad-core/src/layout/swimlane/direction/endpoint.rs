// Ported from mermaid 12.3.0,
// `src/rendering-util/layout-algorithms/swimlanes/direction/endpointClip.ts`, with
// @mermaid-js/core 13.0.0's endpoint preparation for a list of edges.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Clips routes to their nodes' borders and prepares the endpoints the renderer draws.

use crate::jsnum;

use super::super::{LEdge, LNode, P, Rect, Side};
use super::NodeMap;
use super::geometry::{
    dedupe, orthogonalize, point_inside_rect, rect_of_node, same_point, same_x, same_y, simplify,
};

const EPS: f64 = 1e-3;
const INSIDE_EPS: f64 = 0.5;
/// How far an end keeps from a box corner.
pub const CORNER_CLEARANCE: f64 = 4.0;

/// The boxes of an edge's ends.
pub fn end_rects(e: &LEdge, nodes: &[LNode], map: &NodeMap) -> (Option<Rect>, Option<Rect>) {
    let rect = |id: &str| {
        if id.is_empty() {
            None
        } else {
            map.get(id).and_then(|i| rect_of_node(&nodes[i]))
        }
    };
    (rect(&e.start), rect(&e.end))
}

fn enter_point(outside: P, inside: P, r: &Rect) -> P {
    if same_y(outside, inside, EPS) {
        return P::new(if outside.x < r.left { r.left } else { r.right }, outside.y);
    }
    if same_x(outside, inside, EPS) {
        return P::new(outside.x, if outside.y < r.top { r.top } else { r.bottom });
    }
    P::new(
        jsnum::min(r.right, jsnum::max(r.left, outside.x)),
        jsnum::min(r.bottom, jsnum::max(r.top, outside.y)),
    )
}

fn clip_endpoint(points: Vec<P>, r: &Rect, at_start: bool) -> Vec<P> {
    let n = points.len() as isize;
    let step: isize = if at_start { 1 } else { -1 };
    let mut out = if at_start { 0 } else { n - 1 };
    while out >= 0 && out < n && point_inside_rect(points[out as usize], r, INSIDE_EPS) {
        out += step;
    }
    if out < 0 || out >= n {
        return points;
    }
    let inside = out - step;
    if inside < 0 || inside >= n {
        return points;
    }
    let entry = enter_point(points[out as usize], points[inside as usize], r);
    let out = out as usize;
    if at_start {
        let mut v = vec![entry];
        v.extend_from_slice(&points[out..]);
        v
    } else {
        let mut v = points[..=out].to_vec();
        v.push(entry);
        v
    }
}

/// `clipEdgeEndpointsToNodeBoundaries`.
pub fn clip_edge_endpoints(edges: &mut [LEdge], nodes: &[LNode], map: &NodeMap) {
    for e in edges.iter_mut() {
        if e.is_layout_only {
            continue;
        }
        let Some(pts) = e.points.clone().filter(|p| p.len() >= 2) else {
            continue;
        };
        let (sr, dr) = end_rects(e, nodes, map);
        let mut next = pts;
        if let Some(r) = &sr {
            next = clip_endpoint(next, r, true);
        }
        if let Some(r) = &dr {
            next = clip_endpoint(next, r, false);
        }
        next = simplify(orthogonalize(&next));
        next = clear_straight_corner_connections(&next, sr.as_ref(), dr.as_ref()).unwrap_or(next);
        e.points = Some(simplify(orthogonalize(&next)));
    }
}

fn snap_to_boundary(inner: P, endpoint: P, r: &Rect, approach: bool) -> P {
    if same_y(inner, endpoint, EPS) {
        if endpoint.y < r.top - EPS || endpoint.y > r.bottom + EPS {
            return endpoint;
        }
        if approach {
            if inner.x < r.left - EPS {
                return P::new(r.left, inner.y);
            }
            if inner.x > r.right + EPS {
                return P::new(r.right, inner.y);
            }
        }
        let to_left = (endpoint.x - r.left).abs() <= (endpoint.x - r.right).abs();
        return P::new(if to_left { r.left } else { r.right }, inner.y);
    }
    if same_x(inner, endpoint, EPS) {
        if endpoint.x < r.left - EPS || endpoint.x > r.right + EPS {
            return endpoint;
        }
        if approach {
            if inner.y < r.top - EPS {
                return P::new(inner.x, r.top);
            }
            if inner.y > r.bottom + EPS {
                return P::new(inner.x, r.bottom);
            }
        }
        let to_top = (endpoint.y - r.top).abs() <= (endpoint.y - r.bottom).abs();
        return P::new(inner.x, if to_top { r.top } else { r.bottom });
    }
    endpoint
}

/// `firstDistinctAdjacent`.
pub fn first_distinct_adjacent(points: &[P], index: usize, forward: bool) -> Option<P> {
    let endpoint = *points.get(index)?;
    let mut i = index as isize;
    let step = if forward { 1 } else { -1 };
    loop {
        i += step;
        if i < 0 || i as usize >= points.len() {
            break;
        }
        if !same_point(points[i as usize], endpoint, EPS) {
            return Some(points[i as usize]);
        }
    }
    let j = index as isize + step;
    (j >= 0).then(|| points.get(j as usize).copied()).flatten()
}

fn clearance_range(min: f64, max: f64) -> (f64, f64) {
    let (lo, hi) = (min + CORNER_CLEARANCE, max - CORNER_CLEARANCE);
    if lo <= hi {
        (lo, hi)
    } else {
        ((min + max) / 2.0, (min + max) / 2.0)
    }
}

fn clamp_clearance(v: f64, min: f64, max: f64) -> f64 {
    let (lo, hi) = clearance_range(min, max);
    jsnum::min(hi, jsnum::max(lo, v))
}

fn side_range(r: &Rect, side: Side) -> (f64, f64) {
    if side.is_horizontal() {
        clearance_range(r.left, r.right)
    } else {
        clearance_range(r.top, r.bottom)
    }
}

/// `terminalSideForSegment`.
pub fn terminal_side(endpoint: P, adjacent: P, r: &Rect) -> Option<Side> {
    let y_within = endpoint.y >= r.top - EPS && endpoint.y <= r.bottom + EPS;
    let x_within = endpoint.x >= r.left - EPS && endpoint.x <= r.right + EPS;
    if same_y(endpoint, adjacent, EPS) && y_within {
        if (endpoint.x - r.left).abs() < EPS {
            return Some(Side::Left);
        }
        if (endpoint.x - r.right).abs() < EPS {
            return Some(Side::Right);
        }
    }
    if same_x(endpoint, adjacent, EPS) && x_within {
        if (endpoint.y - r.top).abs() < EPS {
            return Some(Side::Top);
        }
        if (endpoint.y - r.bottom).abs() < EPS {
            return Some(Side::Bottom);
        }
    }
    None
}

/// Whether a side is `left` or `right` (upstream's `isHorizontalSide`).
fn is_lr_side(s: Side) -> bool {
    !s.is_horizontal()
}

fn straight_range(
    start: P,
    end: P,
    sr: Option<&Rect>,
    dr: Option<&Rect>,
    horizontal: bool,
) -> Option<(f64, f64)> {
    let mut ranges = Vec::new();
    if let Some(r) = sr
        && let Some(s) = terminal_side(start, end, r)
        && is_lr_side(s) == horizontal
    {
        ranges.push(side_range(r, s));
    }
    if let Some(r) = dr
        && let Some(s) = terminal_side(end, start, r)
        && is_lr_side(s) == horizontal
    {
        ranges.push(side_range(r, s));
    }
    if ranges.is_empty() {
        return None;
    }
    let lo = ranges
        .iter()
        .fold(f64::NEG_INFINITY, |m, r| jsnum::max(m, r.0));
    let hi = ranges.iter().fold(f64::INFINITY, |m, r| jsnum::min(m, r.1));
    if lo > hi { None } else { Some((lo, hi)) }
}

fn clear_straight_axis(
    start: P,
    end: P,
    sr: Option<&Rect>,
    dr: Option<&Rect>,
    horizontal: bool,
) -> Option<Vec<P>> {
    let (lo, hi) = straight_range(start, end, sr, dr, horizontal)?;
    let current = if horizontal { start.y } else { start.x };
    let next = jsnum::min(hi, jsnum::max(lo, current));
    if (next - current).abs() < EPS {
        return None;
    }
    Some(if horizontal {
        vec![P::new(start.x, next), P::new(end.x, next)]
    } else {
        vec![P::new(next, start.y), P::new(next, end.y)]
    })
}

/// `clearStraightEndpointCornerConnections`: `None` when the points stay as they are.
fn clear_straight_corner_connections(
    points: &[P],
    sr: Option<&Rect>,
    dr: Option<&Rect>,
) -> Option<Vec<P>> {
    if points.len() != 2 {
        return None;
    }
    let (s, e) = (points[0], points[1]);
    if same_y(s, e, EPS) {
        return clear_straight_axis(s, e, sr, dr, true);
    }
    if same_x(s, e, EPS) {
        return clear_straight_axis(s, e, sr, dr, false);
    }
    None
}

fn clear_corner_connection(points: Vec<P>, r: &Rect, at_start: bool) -> Vec<P> {
    if points.len() < 2 {
        return points;
    }
    let idx = if at_start { 0 } else { points.len() - 1 };
    let endpoint = points[idx];
    let Some(adjacent) = first_distinct_adjacent(&points, idx, at_start) else {
        return points;
    };
    let Some(side) = terminal_side(endpoint, adjacent, r) else {
        return points;
    };
    let horizontal_terminal = is_lr_side(side);
    let adjusted = if horizontal_terminal {
        P::new(endpoint.x, clamp_clearance(endpoint.y, r.top, r.bottom))
    } else {
        P::new(clamp_clearance(endpoint.x, r.left, r.right), endpoint.y)
    };
    if same_point(endpoint, adjusted, EPS) {
        return points;
    }
    let mut next = points.clone();
    let mut i = idx as isize;
    let step = if at_start { 1 } else { -1 };
    while i >= 0 && (i as usize) < points.len() {
        let p = points[i as usize];
        if horizontal_terminal && !same_y(p, endpoint, EPS)
            || !horizontal_terminal && !same_x(p, endpoint, EPS)
        {
            break;
        }
        if horizontal_terminal {
            next[i as usize].y = adjusted.y;
        } else {
            next[i as usize].x = adjusted.x;
        }
        i += step;
    }
    next
}

fn border_side_for_segment(a: P, b: P, r: &Rect) -> Option<Side> {
    let x_within = jsnum::min(a.x, b.x) >= r.left - EPS && jsnum::max(a.x, b.x) <= r.right + EPS;
    let y_within = jsnum::min(a.y, b.y) >= r.top - EPS && jsnum::max(a.y, b.y) <= r.bottom + EPS;
    if (a.y - r.top).abs() < EPS && (b.y - r.top).abs() < EPS && x_within {
        return Some(Side::Top);
    }
    if (a.y - r.bottom).abs() < EPS && (b.y - r.bottom).abs() < EPS && x_within {
        return Some(Side::Bottom);
    }
    if (a.x - r.left).abs() < EPS && (b.x - r.left).abs() < EPS && y_within {
        return Some(Side::Left);
    }
    if (a.x - r.right).abs() < EPS && (b.x - r.right).abs() < EPS && y_within {
        return Some(Side::Right);
    }
    None
}

fn leaves_outward(side: Side, from: P, to: P, r: &Rect) -> bool {
    match side {
        Side::Top => same_x(from, to, EPS) && to.y < r.top - EPS,
        Side::Bottom => same_x(from, to, EPS) && to.y > r.bottom + EPS,
        Side::Left => same_y(from, to, EPS) && to.x < r.left - EPS,
        Side::Right => same_y(from, to, EPS) && to.x > r.right + EPS,
    }
}

fn collapse_own_border_stub(points: Vec<P>, r: &Rect, at_start: bool) -> Vec<P> {
    if points.len() < 3 {
        return points;
    }
    if at_start {
        if let Some(s) = border_side_for_segment(points[0], points[1], r)
            && leaves_outward(s, points[1], points[2], r)
        {
            return points[1..].to_vec();
        }
        return points;
    }
    let last = points.len() - 1;
    if let Some(s) = border_side_for_segment(points[last - 1], points[last], r)
        && leaves_outward(s, points[last - 1], points[last - 2], r)
    {
        return points[..last].to_vec();
    }
    points
}

fn snap_and_collapse(points: Vec<P>, sr: Option<&Rect>, dr: Option<&Rect>) -> Vec<P> {
    let mut next = points;
    if let Some(r) = sr {
        if let Some(adj) = first_distinct_adjacent(&next, 0, true) {
            next[0] = snap_to_boundary(adj, next[0], r, false);
        }
        next = collapse_own_border_stub(next, r, true);
    }
    if let Some(r) = dr
        && !next.is_empty()
    {
        let last = next.len() - 1;
        if let Some(adj) = first_distinct_adjacent(&next, last, false) {
            next[last] = snap_to_boundary(adj, next[last], r, true);
        }
        next = collapse_own_border_stub(next, r, false);
    }
    if let Some(cleared) = clear_straight_corner_connections(&next, sr, dr) {
        return cleared;
    }
    if next.len() == 2 {
        return next;
    }
    if let Some(r) = sr {
        next = clear_corner_connection(next, r, true);
    }
    if let Some(r) = dr {
        next = clear_corner_connection(next, r, false);
    }
    next
}

/// `prepareEdgeEndpointsForRenderer`: snapped endpoints, each drawn twice for routes of three
/// or more points.
pub fn prepare_edge_endpoints(edges: &mut [LEdge], nodes: &[LNode], map: &NodeMap) {
    let all: Vec<usize> = (0..edges.len()).collect();
    prepare_edge_endpoints_at(edges, &all, nodes, map);
}

/// `prepareEdgeEndpointsForRenderer` over the edges at `which`: the endpoint preparation of
/// `prepare_edge_endpoints`, for a list of edges.
pub fn prepare_edge_endpoints_at(
    edges: &mut [LEdge],
    which: &[usize],
    nodes: &[LNode],
    map: &NodeMap,
) {
    for &k in which {
        let e = &mut edges[k];
        if e.is_layout_only {
            continue;
        }
        let Some(pts) = e.points.as_deref().filter(|p| p.len() >= 2) else {
            continue;
        };
        let (sr, dr) = end_rects(e, nodes, map);
        let input = dedupe(pts, EPS);
        let new = snap_and_collapse(input, sr.as_ref(), dr.as_ref());
        if new.len() < 3 {
            e.points = Some(new);
            continue;
        }
        let n = new.len();
        let mut d = Vec::with_capacity(n + 2);
        d.push(new[0]);
        d.push(new[0]);
        d.extend_from_slice(&new[1..n - 1]);
        d.push(new[n - 1]);
        d.push(new[n - 1]);
        e.points = Some(d);
    }
}
