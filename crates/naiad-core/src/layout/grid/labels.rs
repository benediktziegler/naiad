// Ported from @mermaid-js/layout-grid 13.0.0, `src/labels.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Where every edge's labels go, once the routes are there: on a run that can carry the label,
//! clear of the boxes, the titles and the labels placed before.

use super::router::Routed;
use super::scene::{PlacedBoxes, Rect, rect_at};
use crate::jsnum::{cmp, min, sort_by};
use crate::layout::{LayoutGraph, Point, RoutePoint, Side, Size};

/// Between a label and the line or box beside it.
const CLEAR: f64 = 4.0;
/// v12's px defaults for end labels (`endLabelAlong`, `endLabelAcross`).
const ALONG: f64 = 4.0;
const ACROSS: f64 = 6.0;
/// What a run needs beyond a label's length to carry it (v12's `GRID_LABEL_CLEARANCE`, twice).
const ROOM: f64 = 12.0;
/// How far a middle label keeps from an end of its route.
const MARKER: f64 = 12.0;

/// The first of `walls` a label of `size` at `p` would cover. Strict, so a label of no width
/// inside a box still overlaps it.
fn hit(walls: &[Rect], p: Point, size: Size) -> Option<Rect> {
    let r = rect_at(p, size);
    walls
        .iter()
        .find(|w| !(w.x1 <= r.x0 || r.x1 <= w.x0 || w.y1 <= r.y0 || r.y1 <= w.y0))
        .copied()
}

fn upright(a: RoutePoint, b: RoutePoint) -> bool {
    (a.x - b.x).abs() < 0.01
}

/// The point a fraction `t` along the run from `a` to `b`.
fn along(a: RoutePoint, b: RoutePoint, t: f64) -> Point {
    Point {
        x: a.x + (b.x - a.x) * t,
        y: a.y + (b.y - a.y) * t,
    }
}

fn length(a: RoutePoint, b: RoutePoint) -> f64 {
    (a.x - b.x).abs() + (a.y - b.y).abs()
}

fn total(points: &[RoutePoint]) -> f64 {
    points
        .windows(2)
        .fold(0.0, |sum, w| sum + length(w[0], w[1]))
}

/// The first clear place on the run from `a` to `b` or beside it, the middle first, then
/// quarters and eighths.
fn spot_on(a: RoutePoint, b: RoutePoint, size: Size, walls: &[Rect]) -> Option<Point> {
    let up = upright(a, b);
    let off = if up { size.width } else { size.height } / 2.0 + CLEAR;
    [0.5, 0.25, 0.75, 0.125, 0.875]
        .into_iter()
        .flat_map(|t| {
            let c = along(a, b, t);
            [0.0, 1.0, -1.0].map(|side| {
                if up {
                    Point {
                        x: c.x + side * off,
                        y: c.y,
                    }
                } else {
                    Point {
                        x: c.x,
                        y: c.y + side * off,
                    }
                }
            })
        })
        .find(|&p| hit(walls, p, size).is_none())
}

/// The first clear place on a run of `points` or beside it, longest run first.
fn on_runs(points: &[RoutePoint], size: Size, walls: &[Rect]) -> Option<Point> {
    let mut runs: Vec<(usize, f64)> = points
        .windows(2)
        .enumerate()
        .map(|(k, w)| (k, length(w[0], w[1])))
        .collect();
    sort_by(&mut runs, |a, b| cmp(b.1 - a.1).then(a.0.cmp(&b.0)));
    runs.into_iter()
        .find_map(|(k, _)| spot_on(points[k], points[k + 1], size, walls))
}

/// A clear place for a label of `size` that would sit at `at`: there, else on or beside a run of
/// the route, else `at` moved across (sideways when `up`) past each wall in its way.
fn clear_of(points: &[RoutePoint], at: Point, up: bool, size: Size, walls: &[Rect]) -> Point {
    let Some(first) = hit(walls, at, size) else {
        return at;
    };
    if let Some(spot) = on_runs(points, size, walls) {
        return spot;
    }
    let mut p = at;
    let forward = if up {
        p.x >= (first.x0 + first.x1) / 2.0
    } else {
        p.y >= (first.y0 + first.y1) / 2.0
    };
    let mut wall = Some(first);
    // Each move passes a wall for good, unless the drawing is so large that `CLEAR` is lost.
    for _ in 0..=walls.len() {
        let Some(w) = wall else { break };
        match (up, forward) {
            (true, true) => p.x = w.x1 + size.width / 2.0 + CLEAR,
            (true, false) => p.x = w.x0 - size.width / 2.0 - CLEAR,
            (false, true) => p.y = w.y1 + size.height / 2.0 + CLEAR,
            (false, false) => p.y = w.y0 - size.height / 2.0 - CLEAR,
        }
        wall = hit(walls, p, size);
    }
    p
}

/// The point half way along `points`, and whether the run it is on is upright.
fn halfway(points: &[RoutePoint]) -> (Point, bool) {
    let mut left = total(points) / 2.0;
    for (k, w) in points.windows(2).enumerate() {
        let run = length(w[0], w[1]);
        if left <= run || k + 2 == points.len() {
            let t = if run > 0.0 { min(1.0, left / run) } else { 0.0 };
            return (along(w[0], w[1], t), upright(w[0], w[1]));
        }
        left -= run;
    }
    let p = points
        .first()
        .map_or(Point::default(), |p| Point { x: p.x, y: p.y });
    (p, true)
}

/// The middle of each run of `points` that can carry a label of `size`, nearest the middle of
/// the route first: the run, less `MARKER` at an end of the route, is `ROOM` longer than the
/// label.
fn carriers(points: &[RoutePoint], size: Size) -> Vec<Point> {
    let middle = total(points) / 2.0;
    let mut out = Vec::new();
    let mut before = 0.0;
    for (k, w) in points.windows(2).enumerate() {
        let (a, b) = (w[0], w[1]);
        let run = length(a, b);
        let lo = if k == 0 { MARKER } else { 0.0 };
        let hi = run - if k + 2 == points.len() { MARKER } else { 0.0 };
        let need = if upright(a, b) {
            size.height
        } else {
            size.width
        } + ROOM;
        if run > 0.0 && hi - lo >= need {
            let mid = (lo + hi) / 2.0;
            out.push((along(a, b, mid / run), (before + mid - middle).abs()));
        }
        before += run;
    }
    sort_by(&mut out, |x, y| cmp(x.1 - y.1));
    out.into_iter().map(|(at, _)| at).collect()
}

/// Whether `side` faces left or right.
fn sideways(side: Side) -> bool {
    matches!(side, Side::Left | Side::Right)
}

/// Where an end label goes before it is cleared: beside the run that leaves the end `points[0]`
/// through `side`, `out` from the box, `ACROSS` off the line on the side the route does not turn
/// to.
fn beside_end(points: &[RoutePoint], side: Side, size: Size, out: f64) -> Point {
    let p = points[0];
    let across = |lean: f64, wide: f64| -lean * (ACROSS + wide / 2.0);
    let sign = |d: Option<f64>| match d {
        Some(d) if d < 0.0 => -1.0,
        _ => 1.0,
    };
    let dir = match side {
        Side::Top | Side::Left => -1.0,
        Side::Bottom | Side::Right => 1.0,
    };
    if sideways(side) {
        let turn = points.iter().find(|q| q.y != p.y).map(|q| q.y - p.y);
        Point {
            x: p.x + dir * (out + size.width / 2.0),
            y: p.y + across(sign(turn), size.height),
        }
    } else {
        let turn = points.iter().find(|q| q.x != p.x).map(|q| q.x - p.x);
        Point {
            x: p.x + across(sign(turn), size.width),
            y: p.y + dir * (out + size.height / 2.0),
        }
    }
}

/// A middle label's place on the route `points`; the first `nodes` of `walls` are nodes.
fn middle(points: &[RoutePoint], size: Size, walls: &[Rect], nodes: usize) -> Point {
    let spots = carriers(points, size);
    let nodes = &walls[..nodes];
    let clear = |walls: &[Rect]| {
        spots
            .iter()
            .copied()
            .find(|&p| hit(walls, p, size).is_none())
    };
    if let Some(spot) = clear(walls).or_else(|| clear(nodes)) {
        return spot;
    }
    let (at, up) = halfway(points);
    clear_of(points, at, up, size, nodes)
}

/// Places every edge's labels on `edges`, whose routes are final. `loops` has the place each
/// self-loop was made to carry its label at.
pub(super) fn place_labels(
    graph: &LayoutGraph,
    placed: &PlacedBoxes,
    edges: &mut [Option<Routed>],
    loops: &[Option<Point>],
) {
    let mut walls: Vec<Rect> = placed.nodes.iter().map(|n| rect_at(n.at, n.size)).collect();
    let nodes = walls.len();
    for (g, at) in graph.groups.iter().zip(&placed.groups) {
        walls.extend(g.title.map(|size| rect_at(at.title, size)));
    }
    let titled = walls.len();
    for ((e, routed), at) in graph.edges.iter().zip(edges.iter_mut()).zip(loops) {
        let (Some(size), Some(routed)) = (e.label, routed) else {
            continue;
        };
        let spot = match at {
            Some(at) => clear_of(
                &routed.points,
                *at,
                sideways(routed.ports.0),
                size,
                &walls[..nodes],
            ),
            None => middle(&routed.points, size, &walls, nodes),
        };
        routed.label = Some(spot);
        walls.push(rect_at(spot, size));
    }
    // An end label clears the nodes and every label, but not a title: it sits at its box.
    walls.drain(nodes..titled);
    let out = graph.metrics.map_or(ALONG, |m| m.end_label_along);
    let head = graph.head_room.unwrap_or(0.0);
    for (e, routed) in graph.edges.iter().zip(edges.iter_mut()) {
        let Some(routed) = routed else { continue };
        if routed.points.len() < 2 {
            continue;
        }
        let mut place = |points: &[RoutePoint], side: Side, size: Size, room: f64| {
            let at = beside_end(points, side, size, room);
            let spot = clear_of(points, at, upright(points[0], points[1]), size, &walls);
            walls.push(rect_at(spot, size));
            spot
        };
        if let Some(size) = e.start_label {
            routed.start_label = Some(place(&routed.points, routed.ports.0, size, out));
        }
        if let Some(size) = e.end_label {
            let back: Vec<RoutePoint> = routed.points.iter().rev().copied().collect();
            routed.end_label = Some(place(&back, routed.ports.1, size, out + head));
        }
    }
}
