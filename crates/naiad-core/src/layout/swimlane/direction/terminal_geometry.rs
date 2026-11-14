// Ported from @mermaid-js/core 13.0.0-alpha.3,
// `src/layout/swimlane/direction/terminalGeometry.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The faces and routes the passes that move a terminal leg agree on: whether a face is free,
//! and whether a moved route stays clear of the other edges and the nodes.

use super::super::edge_routing::ROUTE_TOUCH_TOLERANCE;
use super::super::{LEdge, P, Rect, Side};
use super::geometry::{
    RectEntry, dedupe, routes_touch_at_bend, same_axis_segments_overlap, segment_hits_any_rect,
    segments, segments_strictly_cross,
};

/// How close two coordinates must be to count as equal.
pub const EPS: f64 = 1e-3;
const OBSTACLE_BUFFER: f64 = 2.0;

/// A face of a node: the node's id, its box and the side.
#[derive(Debug, Clone)]
pub struct Face {
    /// The node's id.
    pub node: String,
    /// The node's box.
    pub rect: Rect,
    /// The side.
    pub side: Side,
}

/// `runsAlongFace`: whether a face runs along x (top, bottom) or y.
pub fn runs_along_x(side: Side) -> bool {
    matches!(side, Side::Top | Side::Bottom)
}

/// A point's coordinate along x or y.
pub fn along(p: P, x: bool) -> f64 {
    if x { p.x } else { p.y }
}

/// `endpointThroughFace`: an endpoint on the face, or beyond it, where the renderer joins it to
/// the node through the face.
fn endpoint_through_face(p: P, r: &Rect, side: Side) -> bool {
    let x = runs_along_x(side);
    let (lo, hi) = if x {
        (r.left, r.right)
    } else {
        (r.top, r.bottom)
    };
    let outward = match side {
        Side::Top => r.top - p.y,
        Side::Bottom => p.y - r.bottom,
        Side::Left => r.left - p.x,
        Side::Right => p.x - r.right,
    };
    let v = along(p, x);
    outward > -EPS && v >= lo - EPS && v <= hi + EPS
}

/// `faceIsOwn`: no edge but `edge` meets the node through the face. `skip` are edges left out
/// besides `edge`.
pub fn face_is_own(face: &Face, edge: usize, edges: &[LEdge], skip: &[usize]) -> bool {
    edges.iter().enumerate().all(|(o, other)| {
        if o == edge || skip.contains(&o) || other.is_layout_only {
            return true;
        }
        let points = other.points.as_deref().unwrap_or(&[]);
        [(&other.start, points.first()), (&other.end, points.last())]
            .into_iter()
            .all(|(id, point)| {
                *id != face.node
                    || point.is_none_or(|&p| !endpoint_through_face(p, &face.rect, face.side))
            })
    })
}

fn strict_crossings(route: &[P], other: &[P]) -> usize {
    let os = segments(other, EPS);
    segments(route, EPS)
        .iter()
        .map(|s| {
            os.iter()
                .filter(|o| segments_strictly_cross(s.a, s.b, o.a, o.b, EPS))
                .count()
        })
        .sum()
}

fn overlaps_any(route: &[P], other: &[P]) -> bool {
    let os = segments(other, EPS);
    segments(route, EPS).iter().any(|s| {
        os.iter()
            .any(|o| same_axis_segments_overlap(s.a, s.b, o.a, o.b, EPS))
    })
}

/// `clearOfOtherEdges`: the moved route keeps clear of every other edge at least as well as the
/// current one. `skip` are edges left out besides `edge`.
pub fn clear_of_other_edges(
    edge: usize,
    current: &[P],
    moved: &[P],
    edges: &[LEdge],
    skip: &[usize],
) -> bool {
    edges.iter().enumerate().all(|(o, other)| {
        let points = dedupe(other.points.as_deref().unwrap_or(&[]), EPS);
        if o == edge || skip.contains(&o) || other.is_layout_only || points.len() < 2 {
            return true;
        }
        !overlaps_any(moved, &points)
            && strict_crossings(moved, &points) <= strict_crossings(current, &points)
            && (!routes_touch_at_bend(moved, &points, ROUTE_TOUCH_TOLERANCE)
                || routes_touch_at_bend(current, &points, ROUTE_TOUCH_TOLERANCE))
    })
}

/// `clearOfNodes`: the moved route passes no node but its own endpoints at its ends, and no
/// label but its own.
pub fn clear_of_nodes(e: &LEdge, moved: &[P], real: &[RectEntry], labels: &[RectEntry]) -> bool {
    let own: Vec<&str> = e.label_node_id.iter().map(String::as_str).collect();
    let ends: Vec<&str> = [e.start.as_str(), e.end.as_str()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect();
    let segs = segments(moved, EPS);
    let n = segs.len();
    segs.iter().all(|s| {
        let touches = s.index == 0 || s.index + 1 == n;
        let excluded: &[&str] = if touches { &ends } else { &[] };
        !segment_hits_any_rect(s.a, s.b, real, excluded, OBSTACLE_BUFFER)
            && !segment_hits_any_rect(s.a, s.b, labels, &own, OBSTACLE_BUFFER)
    })
}
