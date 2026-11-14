// Ported from @mermaid-js/core 13.0.0-alpha.3, `src/layout/swimlane/placeholderRoutes.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! `placeholderRoute`: a right-angled route for an edge the router could not draw.

use super::super::types::{Axis, RoutePoint, Side};

/// How far a self-loop stands off its node.
const LOOP: f64 = 10.0;

/// A box by its centre and size.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BoxC {
    /// Centre x.
    pub x: f64,
    /// Centre y.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

struct Sides {
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
}

fn sides(b: &BoxC) -> Sides {
    Sides {
        left: b.x - b.width / 2.0,
        right: b.x + b.width / 2.0,
        top: b.y - b.height / 2.0,
        bottom: b.y + b.height / 2.0,
    }
}

fn pt(x: f64, y: f64, axis: Axis) -> RoutePoint {
    RoutePoint { x, y, axis }
}

/// A placed route: its points and the sides it meets.
pub type Placed = (Vec<RoutePoint>, (Side, Side));

fn vertical(s: &BoxC, t: &BoxC) -> Placed {
    let (a, b) = (sides(s), sides(t));
    let down = b.top >= a.bottom;
    let y0 = if down { a.bottom } else { a.top };
    let y1 = if down { b.top } else { b.bottom };
    let ports = if down {
        (Side::Bottom, Side::Top)
    } else {
        (Side::Top, Side::Bottom)
    };
    if (s.x - t.x).abs() < 0.5 {
        return (vec![pt(s.x, y0, Axis::V), pt(s.x, y1, Axis::V)], ports);
    }
    let mid = (y0 + y1) / 2.0;
    (
        vec![
            pt(s.x, y0, Axis::V),
            pt(s.x, mid, Axis::V),
            pt(t.x, mid, Axis::H),
            pt(t.x, y1, Axis::V),
        ],
        ports,
    )
}

fn horizontal(s: &BoxC, t: &BoxC) -> Placed {
    let (a, b) = (sides(s), sides(t));
    let right = b.left >= a.right;
    let x0 = if right { a.right } else { a.left };
    let x1 = if right { b.left } else { b.right };
    let ports = if right {
        (Side::Right, Side::Left)
    } else {
        (Side::Left, Side::Right)
    };
    if (s.y - t.y).abs() < 0.5 {
        return (vec![pt(x0, s.y, Axis::H), pt(x1, s.y, Axis::H)], ports);
    }
    let mid = (x0 + x1) / 2.0;
    (
        vec![
            pt(x0, s.y, Axis::H),
            pt(mid, s.y, Axis::H),
            pt(mid, t.y, Axis::V),
            pt(x1, t.y, Axis::H),
        ],
        ports,
    )
}

fn self_loop(s: &BoxC) -> Placed {
    let right = sides(s).right;
    let dy = s.height / 4.0;
    (
        vec![
            pt(right, s.y - dy, Axis::H),
            pt(right + LOOP, s.y - dy, Axis::H),
            pt(right + LOOP, s.y + dy, Axis::V),
            pt(right, s.y + dy, Axis::H),
        ],
        (Side::Right, Side::Right),
    )
}

fn nested(s: &BoxC, t: &BoxC) -> Placed {
    let (a, b) = (sides(s), sides(t));
    let inner_is_s = s.width * s.height <= t.width * t.height;
    let inner = if inner_is_s { s } else { t };
    let outer_top = crate::jsnum::min(a.top, b.top);
    let inner_top = crate::jsnum::max(a.top, b.top);
    let (y0, y1) = if inner_is_s {
        (inner_top, outer_top)
    } else {
        (outer_top, inner_top)
    };
    (
        vec![pt(inner.x, y0, Axis::V), pt(inner.x, y1, Axis::V)],
        (Side::Top, Side::Top),
    )
}

/// `placeholderRoute`: one elbow from `s` to `t`. Boxes apart along the flow are joined across
/// the gap along it; otherwise across the gap the other way.
pub fn placeholder_route(s: &BoxC, t: &BoxC, flow_vertical: bool, is_self_loop: bool) -> Placed {
    if is_self_loop {
        return self_loop(s);
    }
    let (a, b) = (sides(s), sides(t));
    let apart_y = b.top >= a.bottom || a.top >= b.bottom;
    let apart_x = b.left >= a.right || a.left >= b.right;
    if apart_y && (flow_vertical || !apart_x) {
        return vertical(s, t);
    }
    if apart_x {
        return horizontal(s, t);
    }
    nested(s, t)
}
