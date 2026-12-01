// Ported from @mermaid-js/core 13.0.0-alpha.4, `src/layout/swimlane/direction/laneContainment.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Whether a route, and the hops it draws, stays inside the lane both its ends sit in.

use super::super::lanes::LaneModel;
use super::super::{LEdge, LNode, P, Rect};
use super::NodeMap;
use super::geometry::rect_of_node;

/// How far a route may stray past its lane's border and still count as inside it.
const BAND_TOLERANCE: f64 = 0.5;

/// `sharedLaneBand`: the box of the lane both ends of `edge` sit in, or none when they sit in
/// different lanes, outside any lane, or in a lane without a laid-out box.
pub fn shared_lane_band(
    edge: &LEdge,
    lanes: &LaneModel,
    nodes: &[LNode],
    map: &NodeMap,
) -> Option<Rect> {
    let lane_of = |id: &str| (!id.is_empty()).then(|| lanes.lane_id_of(id)).flatten();
    let start = lane_of(&edge.start)?;
    if lane_of(&edge.end) != Some(start) {
        return None;
    }
    rect_of_node(&nodes[map.get(start)?])
}

/// `staysInsideBand`: every point of `points` lies inside `band`.
pub fn stays_inside_band(points: &[P], band: &Rect) -> bool {
    points.iter().all(|p| {
        p.x >= band.left - BAND_TOLERANCE
            && p.x <= band.right + BAND_TOLERANCE
            && p.y >= band.top - BAND_TOLERANCE
            && p.y <= band.bottom + BAND_TOLERANCE
    })
}

fn is_flat(a: P, b: P) -> bool {
    (a.y - b.y).abs() < BAND_TOLERANCE
}

fn is_upright(a: P, b: P) -> bool {
    (a.x - b.x).abs() < BAND_TOLERANCE
}

fn strictly_between(v: f64, a: f64, b: f64) -> bool {
    v > a.min(b) + BAND_TOLERANCE && v < a.max(b) - BAND_TOLERANCE
}

/// Where a horizontal and a vertical segment cross each other away from their ends, if they do.
fn crossing_of(flat: [P; 2], upright: [P; 2]) -> Option<P> {
    let (x, y) = (upright[0].x, flat[0].y);
    (strictly_between(x, flat[0].x, flat[1].x) && strictly_between(y, upright[0].y, upright[1].y))
        .then(|| P::new(x, y))
}

/// Whether the horizontal segment `flat` crosses a vertical segment of any of `others`.
fn crosses_upright(flat: [P; 2], others: &[Vec<P>]) -> bool {
    others.iter().any(|o| {
        o.windows(2)
            .any(|w| is_upright(w[0], w[1]) && crossing_of(flat, [w[0], w[1]]).is_some())
    })
}

/// `hopsStayInsideBand`: every hop `route` draws over `others` stays inside `band`. A hop of
/// `hop_radius` is drawn on a horizontal segment where it crosses a vertical one, rising above
/// the segment's row; a vertical segment never hops over a horizontal one.
pub fn hops_stay_inside_band(route: &[P], others: &[Vec<P>], band: &Rect, hop_radius: f64) -> bool {
    route.windows(2).all(|w| {
        let flat = [w[0], w[1]];
        let hop_top = flat[0].y - hop_radius;
        !(is_flat(w[0], w[1])
            && hop_top < band.top - BAND_TOLERANCE
            && crosses_upright(flat, others))
    })
}

/// `crossingPointsBetween`: every point where a segment of route `a` crosses a segment of route
/// `b` at a right angle.
pub fn crossing_points_between(a: &[P], b: &[P]) -> Vec<P> {
    let mut out = Vec::new();
    for f in a.windows(2) {
        for s in b.windows(2) {
            let (first, second) = ([f[0], f[1]], [s[0], s[1]]);
            let hit = if is_flat(f[0], f[1]) && is_upright(s[0], s[1]) {
                crossing_of(first, second)
            } else if is_upright(f[0], f[1]) && is_flat(s[0], s[1]) {
                crossing_of(second, first)
            } else {
                None
            };
            out.extend(hit);
        }
    }
    out
}
