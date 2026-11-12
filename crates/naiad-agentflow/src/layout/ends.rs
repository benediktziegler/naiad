// Ported from @mermaid-js/diagram-agentflow 13.0.0-alpha.1, `src/layout/ends.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Where a route's ends meet the outline of the node or frame they end on.

use naiad_core::jsnum;
use naiad_core::layout::{Axis, RoutePoint};

use super::shapes::P;

/// A laid-out box: its centre and size.
#[derive(Debug, Clone, Copy)]
#[allow(missing_docs)]
pub struct BoxRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// What a route ends on: the box, and the outline drawn in it (in its own frame).
pub struct EndShape {
    /// The laid-out box.
    pub rect: BoxRect,
    /// The outline, centred on the box.
    pub outline: Vec<P>,
    /// Whether it is a flow's frame.
    pub frame: bool,
}

/// Where the ray `o + k d` (k ≥ 0) first meets the closed polygon `poly`, if it does.
fn first_hit(o: P, d: P, poly: &[P]) -> Option<P> {
    let mut best = f64::INFINITY;
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        let ex = b.x - a.x;
        let ey = b.y - a.y;
        let den = d.x * ey - d.y * ex;
        if den == 0.0 {
            continue;
        }
        let ax = a.x - o.x;
        let ay = a.y - o.y;
        let k = (ax * ey - ay * ex) / den;
        let s = (ax * d.y - ay * d.x) / den;
        if k >= 0.0 && (0.0..=1.0).contains(&s) && k < best {
            best = k;
        }
    }
    (best != f64::INFINITY).then_some(P {
        x: o.x + best * d.x,
        y: o.y + best * d.y,
    })
}

/// The point of segment `ab` nearest to `p`.
fn nearest_on_segment(p: P, a: P, b: P) -> P {
    let ex = b.x - a.x;
    let ey = b.y - a.y;
    let len = ex * ex + ey * ey;
    let t = if len == 0.0 {
        0.0
    } else {
        jsnum::max(
            0.0,
            jsnum::min(1.0, ((p.x - a.x) * ex + (p.y - a.y) * ey) / len),
        )
    };
    P {
        x: a.x + t * ex,
        y: a.y + t * ey,
    }
}

/// The point of the closed polygon `poly`'s boundary nearest to `p`.
fn nearest_on_outline(p: P, poly: &[P]) -> P {
    let mut best = p;
    let mut dist = f64::INFINITY;
    for i in 0..poly.len() {
        let q = nearest_on_segment(p, poly[i], poly[(i + 1) % poly.len()]);
        let d = jsnum::hypot(q.x - p.x, q.y - p.y);
        if d < dist {
            dist = d;
            best = q;
        }
    }
    best
}

/// A `w` × `h` rectangle's outline in its own frame: a flow's frame.
pub fn frame_outline(w: f64, h: f64) -> Vec<P> {
    vec![
        P {
            x: -w / 2.0,
            y: -h / 2.0,
        },
        P {
            x: w / 2.0,
            y: -h / 2.0,
        },
        P {
            x: w / 2.0,
            y: h / 2.0,
        },
        P {
            x: -w / 2.0,
            y: h / 2.0,
        },
    ]
}

/// `p` (a route end on `end`, `next` the route's next point other than `p`) moved onto the
/// outline: from a side (within `on_side`) straight in; from inside the box along the route
/// to where it leaves the outline. Any other point is left where it is.
pub fn end_on_outline(
    p: RoutePoint,
    next: Option<RoutePoint>,
    end: &EndShape,
    on_side: f64,
) -> RoutePoint {
    let b = end.rect;
    let outline = &end.outline;
    let local = P {
        x: p.x - b.x,
        y: p.y - b.y,
    };
    let hw = b.width / 2.0;
    let hh = b.height / 2.0;
    let mut at;
    if (local.y.abs() - hh).abs() < on_side && local.x.abs() <= hw + on_side {
        let dy = if local.y < 0.0 { 1.0 } else { -1.0 };
        at = first_hit(
            P {
                x: local.x,
                y: -dy * (hh + on_side),
            },
            P { x: 0.0, y: dy },
            outline,
        );
    } else if (local.x.abs() - hw).abs() < on_side && local.y.abs() <= hh + on_side {
        let dx = if local.x < 0.0 { 1.0 } else { -1.0 };
        at = first_hit(
            P {
                x: -dx * (hw + on_side),
                y: local.y,
            },
            P { x: dx, y: 0.0 },
            outline,
        );
    } else if local.x.abs() < hw && local.y.abs() < hh {
        let d = next.map_or(P { x: 0.0, y: 0.0 }, |n| P {
            x: n.x - p.x,
            y: n.y - p.y,
        });
        let len = jsnum::hypot(d.x, d.y);
        at = None;
        // A route that does not move leaves by the nearest side.
        if len > 0.0 {
            at = first_hit(
                local,
                P {
                    x: d.x / len,
                    y: d.y / len,
                },
                outline,
            );
        }
    } else {
        return p;
    }
    let at = at.unwrap_or_else(|| nearest_on_outline(local, outline));
    RoutePoint {
        x: at.x + b.x,
        y: at.y + b.y,
        ..p
    }
}

/// Whether box `inner` lies within box `outer`.
pub fn within(inner: &BoxRect, outer: &BoxRect) -> bool {
    (inner.x - outer.x).abs() + inner.width / 2.0 <= outer.width / 2.0
        && (inner.y - outer.y).abs() + inner.height / 2.0 <= outer.height / 2.0
}

/// The route of an edge between `member` and the frame `frame` that holds it: straight out of
/// the member through the side nearest the frame's border, to that border.
pub fn member_to_frame(member: &EndShape, frame: &BoxRect, on_side: f64) -> Vec<RoutePoint> {
    let m = member.rect;
    let gaps = [
        (
            m.y - m.height / 2.0 - (frame.y - frame.height / 2.0),
            (0.0, -1.0),
        ),
        (
            frame.x + frame.width / 2.0 - (m.x + m.width / 2.0),
            (1.0, 0.0),
        ),
        (
            frame.y + frame.height / 2.0 - (m.y + m.height / 2.0),
            (0.0, 1.0),
        ),
        (
            m.x - m.width / 2.0 - (frame.x - frame.width / 2.0),
            (-1.0, 0.0),
        ),
    ];
    let (mut gap, mut d) = gaps[0];
    for (g, dir) in gaps {
        if g < gap {
            gap = g;
            d = dir;
        }
    }
    let axis = if d.0 == 0.0 { Axis::V } else { Axis::H };
    let side = RoutePoint {
        x: m.x + (d.0 * m.width) / 2.0,
        y: m.y + (d.1 * m.height) / 2.0,
        axis,
    };
    let start = end_on_outline(side, None, member, on_side);
    let end = RoutePoint {
        x: if d.0 == 0.0 {
            start.x
        } else {
            frame.x + (d.0 * frame.width) / 2.0
        },
        y: if d.1 == 0.0 {
            start.y
        } else {
            frame.y + (d.1 * frame.height) / 2.0
        },
        axis,
    };
    vec![RoutePoint { axis, ..start }, end]
}
