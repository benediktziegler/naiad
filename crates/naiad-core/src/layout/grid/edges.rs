// Ported from @mermaid-js/layout-grid 13.0.0, `src/edges.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Direct routes at right angles, for an edge the router's budget has no search left for.

use super::scene::Rect;
use crate::jsnum::{max, min};
use crate::layout::{Axis, Point, RoutePoint, Side};

fn mid(a: f64, b: f64) -> f64 {
    (a + b) / 2.0
}

fn points(flat: [f64; 4]) -> Vec<Point> {
    let [a, b, c, d] = flat;
    vec![Point { x: a, y: b }, Point { x: c, y: d }]
}

/// Boxes apart on both axes: out, across the middle of the wider gap, and in.
fn turning(s: Rect, t: Rect) -> (Vec<Point>, (Side, Side)) {
    let right = t.x0 >= s.x1;
    let down = t.y0 >= s.y1;
    let gap_x = if right { t.x0 - s.x1 } else { s.x0 - t.x1 };
    let gap_y = if down { t.y0 - s.y1 } else { s.y0 - t.y1 };
    let (sx, sy) = (mid(s.x0, s.x1), mid(s.y0, s.y1));
    let (tx, ty) = (mid(t.x0, t.x1), mid(t.y0, t.y1));
    if gap_y >= gap_x {
        let (from, to, ports) = if down {
            (s.y1, t.y0, (Side::Bottom, Side::Top))
        } else {
            (s.y0, t.y1, (Side::Top, Side::Bottom))
        };
        let y = mid(from, to);
        let mut out = points([sx, from, sx, y]);
        out.extend(points([tx, y, tx, to]));
        return (out, ports);
    }
    let (from, to, ports) = if right {
        (s.x1, t.x0, (Side::Right, Side::Left))
    } else {
        (s.x0, t.x1, (Side::Left, Side::Right))
    };
    let x = mid(from, to);
    let mut out = points([from, sy, x, sy]);
    out.extend(points([x, ty, to, ty]));
    (out, ports)
}

/// A route at right angles from box `s` to another box `t`, and the sides it leaves and reaches.
pub(super) fn direct(s: Rect, t: Rect) -> (Vec<Point>, (Side, Side)) {
    let (x0, x1) = (max(s.x0, t.x0), min(s.x1, t.x1));
    let (y0, y1) = (max(s.y0, t.y0), min(s.y1, t.y1));
    match (x0 <= x1, y0 <= y1) {
        // One box holds the other (a group and its member): down to the bottom of the outer box.
        (true, true) => {
            let x = mid(x0, x1);
            (points([x, s.y1, x, t.y1]), (Side::Bottom, Side::Bottom))
        }
        (true, false) => {
            let x = mid(x0, x1);
            if t.y0 >= s.y1 {
                (points([x, s.y1, x, t.y0]), (Side::Bottom, Side::Top))
            } else {
                (points([x, s.y0, x, t.y1]), (Side::Top, Side::Bottom))
            }
        }
        (false, true) => {
            let y = mid(y0, y1);
            if t.x0 >= s.x1 {
                (points([s.x1, y, t.x0, y]), (Side::Right, Side::Left))
            } else {
                (points([s.x0, y, t.x1, y]), (Side::Left, Side::Right))
            }
        }
        (false, false) => turning(s, t),
    }
}

/// Points as route points, each with the axis the route runs into it along.
pub(super) fn to_route(p: &[Point]) -> Vec<RoutePoint> {
    (0..p.len())
        .map(|i| {
            // The first point takes the axis of the run that leaves it.
            let j = i.max(1).min(p.len() - 1);
            let axis = if (p[j.saturating_sub(1)].x - p[j].x).abs() < 0.01 {
                Axis::V
            } else {
                Axis::H
            };
            RoutePoint {
                x: p[i].x,
                y: p[i].y,
                axis,
            }
        })
        .collect()
}
