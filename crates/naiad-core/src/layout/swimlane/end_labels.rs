// Ported from @mermaid-js/core 13.0.0-alpha.3, `src/layout/swimlane/endLabels.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! `placeEndLabels`: places every edge's start and end labels beside its route's ends.

use super::super::types::{EndMarker, LayoutGraph, LayoutModel, Point, RoutePoint, Side, Size};
use super::super::units::PX_ENGINE;

#[derive(Debug, Clone, Copy)]
struct B {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

fn outward(side: Side) -> (bool, f64) {
    match side {
        Side::Top => (false, -1.0),
        Side::Bottom => (false, 1.0),
        Side::Left => (true, -1.0),
        Side::Right => (true, 1.0),
    }
}

fn rect_of(x: f64, y: f64, w: f64, h: f64) -> B {
    B {
        x0: x - w / 2.0,
        y0: y - h / 2.0,
        x1: x + w / 2.0,
        y1: y + h / 2.0,
    }
}

// Overlap by more than float noise; boxes that share an edge are clear.
fn hits(a: &B, b: &B) -> bool {
    let e = 1e-6;
    a.x0 < b.x1 - e && b.x0 < a.x1 - e && a.y0 < b.y1 - e && b.y0 < a.y1 - e
}

/// The room an end marker takes: `length` out along the route from its end, `width` across.
fn marker_rect(end: &RoutePoint, side: Side, m: EndMarker) -> B {
    let (x_axis, sign) = outward(side);
    if x_axis {
        rect_of(end.x + sign * m.length / 2.0, end.y, m.length, m.width)
    } else {
        rect_of(end.x, end.y + sign * m.length / 2.0, m.width, m.length)
    }
}

fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        v
    }
}

// The centre of a label of `size` at the end `points[0]`, whose route leaves through `side`.
fn end_label_at(
    points: &[RoutePoint],
    side: Side,
    size: Size,
    (along, across): (f64, f64),
    walls: &[B],
    taken: &[B],
) -> Point {
    let p = points[0];
    let (x_axis, sgn) = outward(side);
    let cross_of = |q: &RoutePoint| if x_axis { q.y } else { q.x };
    let mut lean = 0.0;
    for q in points {
        let d = cross_of(q) - cross_of(&p);
        if d.abs() > 1e-6 {
            lean = sign(d);
            break;
        }
    }
    let deep = if x_axis { size.width } else { size.height };
    let wide = if x_axis { size.height } else { size.width };
    let along_of = if x_axis { p.x } else { p.y };
    let at = |away: f64, push: f64| {
        let out = along_of + sgn * (along + push + deep / 2.0);
        let off = cross_of(&p) + away * (across + wide / 2.0);
        if x_axis {
            Point { x: out, y: off }
        } else {
            Point { x: off, y: out }
        }
    };
    // How far out the label must move on side `away` to clear what is taken, or None where that
    // runs into a wall.
    let push_for = |away: f64| -> Option<f64> {
        let mut push = 0.0;
        for _ in 0..=taken.len() {
            let c = at(away, push);
            let r = rect_of(c.x, c.y, size.width, size.height);
            if walls.iter().any(|w| hits(&r, w)) {
                return None;
            }
            let Some(hit) = taken.iter().find(|t| hits(&r, t)) else {
                return Some(push);
            };
            let (r_lo, r_hi, h_lo, h_hi) = if x_axis {
                (r.x0, r.x1, hit.x0, hit.x1)
            } else {
                (r.y0, r.y1, hit.y0, hit.y1)
            };
            push += if sgn > 0.0 { h_hi - r_lo } else { r_hi - h_lo };
        }
        None
    };
    let first = if lean > 0.0 { -1.0 } else { 1.0 };
    let a = push_for(first);
    let b = push_for(-first);
    match (a, b) {
        (Some(a), b) if b.is_none_or(|b| a <= b) => at(first, a),
        (_, Some(b)) => at(-first, b),
        _ => at(first, 0.0),
    }
}

/// `placeEndLabels`: places every edge's `startLabel` and `endLabel` on `model`, whose routes
/// are final. `model.edges` are in the order of `graph.edges`.
pub fn place_end_labels(graph: &LayoutGraph, model: &mut LayoutModel) {
    if !graph
        .edges
        .iter()
        .any(|e| e.start_label.is_some() || e.end_label.is_some())
    {
        return;
    }
    let mm = graph.metrics.unwrap_or(PX_ENGINE);
    let head_room = graph.head_room.unwrap_or(0.0);
    let mut walls: Vec<B> = model
        .nodes
        .iter()
        .map(|b| rect_of(b.x, b.y, b.width, b.height))
        .collect();
    for g in &graph.groups {
        if let (Some(title), Some(placed)) = (g.title, model.groups.iter().find(|p| p.id == g.id)) {
            walls.push(rect_of(
                placed.title.x,
                placed.title.y,
                title.width,
                title.height,
            ));
        }
    }
    let mut taken = Vec::new();
    for (k, e) in graph.edges.iter().enumerate() {
        let placed = &model.edges[k];
        if placed.points.len() < 2 {
            continue;
        }
        if let (Some(l), Some(at)) = (e.label, placed.label) {
            taken.push(rect_of(at.x, at.y, l.width, l.height));
        }
        if let Some(m) = e.start_marker {
            taken.push(marker_rect(&placed.points[0], placed.ports.0, m));
        }
        if let Some(m) = e.end_marker {
            taken.push(marker_rect(
                &placed.points[placed.points.len() - 1],
                placed.ports.1,
                m,
            ));
        }
    }
    let room = (mm.end_label_along, mm.end_label_across);
    for (k, e) in graph.edges.iter().enumerate() {
        if model.edges[k].points.len() < 2 {
            continue;
        }
        let points = model.edges[k].points.clone();
        let ports = model.edges[k].ports;
        if let Some(size) = e.start_label {
            let at = end_label_at(&points, ports.0, size, room, &walls, &taken);
            model.edges[k].start_label = Some(at);
            taken.push(rect_of(at.x, at.y, size.width, size.height));
        }
        if let Some(size) = e.end_label {
            let back: Vec<RoutePoint> = points.iter().rev().copied().collect();
            let head = (room.0 + head_room, room.1);
            let at = end_label_at(&back, ports.1, size, head, &walls, &taken);
            model.edges[k].end_label = Some(at);
            taken.push(rect_of(at.x, at.y, size.width, size.height));
        }
    }
}
