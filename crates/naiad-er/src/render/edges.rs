// Ported from @mermaid-js/diagram-er 13.0.0-alpha.1, `src/render/edges.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Relationship lines (stepped routes with rounded corners) and their cardinality ends.

use naiad_core::layout::RoutePoint;
use naiad_core::svg::{Attrs, PathBuilder, SvgWriter, Value};

use crate::layout::end::{BAR, BAR_2, BAR_MANY, CIRCLE_ONE, CIRCLE_R, HALF, TOE};

// The most a corner of a stepped route is rounded by.
const RADIUS: f64 = 5.0;
// Room between two ends on one side at full size; ends drawn narrower keep it in proportion.
const END_GAP: f64 = 4.0;

#[derive(Debug, Clone, Copy)]
struct P {
    x: f64,
    y: f64,
}

fn near(a: P, b: P) -> bool {
    (a.x - b.x).abs() < 0.01 && (a.y - b.y).abs() < 0.01
}

/// Unit vector from a to b, or (0, 0) when they meet.
fn unit(a: P, b: P) -> P {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let len = dx.hypot(dy);
    if len < 1e-9 {
        P { x: 0.0, y: 0.0 }
    } else {
        P {
            x: dx / len,
            y: dy / len,
        }
    }
}

/// The route without repeated points and without points part of the way along a straight run.
fn corners(route: &[RoutePoint]) -> Vec<P> {
    let mut out: Vec<P> = Vec::new();
    for r in route {
        let p = P { x: r.x, y: r.y };
        if out.last().is_some_and(|&l| near(l, p)) {
            continue;
        }
        if out.len() >= 2 {
            let a = out[out.len() - 2];
            let b = out[out.len() - 1];
            let u = unit(a, b);
            let v = unit(b, p);
            if (u.x * v.y - u.y * v.x).abs() < 1e-6 && u.x * v.x + u.y * v.y > 0.0 {
                out.pop();
            }
        }
        out.push(p);
    }
    out
}

/// Path data along a route: straight legs, each corner rounded by up to [`RADIUS`].
pub fn route_path(route: &[RoutePoint]) -> String {
    let pts = corners(route);
    let mut b = PathBuilder::new().move_to(pts[0].x, pts[0].y);
    for i in 1..pts.len().saturating_sub(1) {
        let (prev, p, next) = (pts[i - 1], pts[i], pts[i + 1]);
        let before = (p.x - prev.x).hypot(p.y - prev.y);
        let after = (next.x - p.x).hypot(next.y - p.y);
        let r = RADIUS.min(before / 2.0).min(after / 2.0);
        let u = unit(prev, p);
        let v = unit(p, next);
        b = b
            .line_to(p.x - u.x * r, p.y - u.y * r)
            .quad_to(p.x, p.y, p.x + v.x * r, p.y + v.y * r);
    }
    let last = pts[pts.len() - 1];
    b.line_to(last.x, last.y).done()
}

/// Where a line meets an outline, pointing back along the line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineEnd {
    /// The point on the outline.
    pub x: f64,
    /// The point on the outline.
    pub y: f64,
    /// The direction into the line.
    pub dx: f64,
    /// The direction into the line.
    pub dy: f64,
    /// How much narrower than full size the end is drawn.
    pub scale: Option<f64>,
}

/// The end of a route at its first point (`start`) or its last, pointing back along it.
pub fn line_end(route: &[RoutePoint], start: bool) -> Option<LineEnd> {
    let pts = corners(route);
    if pts.len() < 2 {
        return None;
    }
    let (at, next) = if start {
        (pts[0], pts[1])
    } else {
        (pts[pts.len() - 1], pts[pts.len() - 2])
    };
    let u = unit(at, next);
    Some(LineEnd {
        x: at.x,
        y: at.y,
        dx: u.x,
        dy: u.y,
        scale: None,
    })
}

/// An end with the box it leaves.
pub struct BoxEnd<'a> {
    /// The box's layout id.
    pub boxed: &'a str,
    /// The end.
    pub end: LineEnd,
}

/// Each end with the scale it fits at: the ends that leave one side of one box are drawn
/// narrower when a neighbour is closer than a full span plus [`END_GAP`].
pub fn fit_ends<'a>(ends: &[BoxEnd<'a>]) -> Vec<LineEnd> {
    let side = |e: &BoxEnd<'a>| -> (&'a str, i64, i64) {
        (
            e.boxed,
            naiad_core::jsnum::round(e.end.dx) as i64,
            naiad_core::jsnum::round(e.end.dy) as i64,
        )
    };
    let mut groups: std::collections::HashMap<(&str, i64, i64), Vec<usize>> =
        std::collections::HashMap::new();
    for (i, e) in ends.iter().enumerate() {
        groups.entry(side(e)).or_default().push(i);
    }
    ends.iter()
        .enumerate()
        .map(|(i, e)| {
            let mut nearest = f64::INFINITY;
            for &j in &groups[&side(e)] {
                if j == i {
                    continue;
                }
                let o = &ends[j].end;
                // Distance across the line, along the side.
                let d = ((o.x - e.end.x) * -e.end.dy + (o.y - e.end.y) * e.end.dx).abs();
                // Ends the layout puts in one place are drawn over each other, at full size.
                if d > 0.01 {
                    nearest = nearest.min(d);
                }
            }
            let fit = nearest / (2.0 * HALF + END_GAP);
            if fit >= 1.0 {
                e.end
            } else {
                LineEnd {
                    scale: Some(fit),
                    ..e.end
                }
            }
        })
        .collect()
}

/// What the ends are painted with.
pub struct EndPaint {
    /// `stroke` and `stroke-width` of the line.
    pub line: Attrs,
    /// The zero circle's fill.
    pub circle_fill: Option<String>,
    /// The zero circle's centre behind a crow's foot.
    pub many_circle: f64,
}

/// Draws the end for `card` where the line meets the outline at `end`. `mdParent` draws
/// nothing: v12 has no marker for it.
pub fn draw_end(w: &mut SvgWriter, card: &str, end: &LineEnd, paint: &EndPaint) {
    let class = match card {
        "onlyOne" => "marker onlyOne",
        "zeroOrOne" => "marker zeroOrOne",
        "oneOrMore" => "marker oneOrMore",
        "zeroOrMore" => "marker zeroOrMore",
        _ => return,
    };
    let LineEnd { x, y, dx, dy, .. } = *end;
    let k = end.scale.unwrap_or(1.0);
    // A point `d` out along the line and `s` across it (scaled to the room the end has).
    let px = |d: f64, s: f64| x + dx * d - dy * s * k;
    let py = |d: f64, s: f64| y + dy * d + dx * s * k;
    let bar = |b: PathBuilder, d: f64| {
        b.move_to(px(d, -HALF), py(d, -HALF))
            .line_to(px(d, HALF), py(d, HALF))
    };
    // The visible half of v12's lens: from the outline at ±HALF to the toe, bowing out.
    let foot = |mut b: PathBuilder| {
        for s in [-HALF, HALF] {
            b = b.move_to(px(0.0, s), py(0.0, s)).quad_to(
                px(TOE / 2.0, s),
                py(TOE / 2.0, s),
                px(TOE, 0.0),
                py(TOE, 0.0),
            );
        }
        b
    };
    let b = PathBuilder::new();
    let (b, circle) = match card {
        "onlyOne" => (bar(bar(b, BAR), BAR_2), None),
        "zeroOrOne" => (bar(b, BAR), Some(CIRCLE_ONE)),
        "oneOrMore" => (bar(foot(b), BAR_MANY), None),
        _ => (foot(b), Some(paint.many_circle)),
    };
    w.open("g", &[("class", Some(Value::Str(class.into())))]);
    let path = Attrs::new()
        .with("d", Value::Str(b.done()))
        .with("fill", Value::Str("none".into()))
        .spread(&paint.line);
    w.leaf("path", &path);
    if let Some(c) = circle {
        let attrs = Attrs::new()
            .with("cx", Value::Num(px(c, 0.0)))
            .with("cy", Value::Num(py(c, 0.0)))
            .with("r", Value::Num(CIRCLE_R * k))
            .with("fill", paint.circle_fill.clone().map(Value::Str))
            .spread(&paint.line);
        w.leaf("circle", &attrs);
    }
    w.close();
}
