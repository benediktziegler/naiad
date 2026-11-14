// Ported from @mermaid-js/core 13.0.0-alpha.3, `src/layout/swimlane/terminalReattach.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! `reattachTerminals`: every route end that lies off its box goes back on it.

use super::{LNode, Layout, P, Rect};

/// How far off its box an end may be and still count as on it.
const ON: f64 = 0.5;
/// How far a stub keeps from the box's corners.
const CORNER: f64 = 4.0;

fn box_of(n: &LNode) -> Rect {
    let (x, y) = (n.x.unwrap_or(0.0), n.y.unwrap_or(0.0));
    let (w, h) = (n.width.unwrap_or(0.0) / 2.0, n.height.unwrap_or(0.0) / 2.0);
    Rect {
        left: x - w,
        right: x + w,
        top: y - h,
        bottom: y + h,
    }
}

fn within(v: f64, lo: f64, hi: f64) -> bool {
    v >= lo - ON && v <= hi + ON
}

fn on_boundary(p: P, b: &Rect) -> bool {
    let in_x = within(p.x, b.left, b.right);
    let in_y = within(p.y, b.top, b.bottom);
    let on_x = (p.x - b.left).abs() <= ON || (p.x - b.right).abs() <= ON;
    let on_y = (p.y - b.top).abs() <= ON || (p.y - b.bottom).abs() <= ON;
    (on_x && in_y) || (on_y && in_x)
}

fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    if lo > hi {
        (lo + hi) / 2.0
    } else {
        crate::jsnum::min(hi, crate::jsnum::max(lo, v))
    }
}

/// The route from `b` to the rest of `route` (whose first point is the loose end), or `None`
/// when the end lies inside the box.
fn reattach(route: &[P], b: &Rect) -> Option<Vec<P>> {
    let p = route[0];
    let q = route.iter().find(|r| r.x != p.x || r.y != p.y).copied();
    let in_x = within(p.x, b.left, b.right);
    let in_y = within(p.y, b.top, b.bottom);
    if in_x && in_y {
        return None;
    }
    let with = |head: &[P], rest: &[P]| -> Vec<P> { head.iter().chain(rest).copied().collect() };
    if in_x {
        let above = p.y < b.top;
        let side = if above { b.top } else { b.bottom };
        if let Some(q) = q
            && (if above { q.y <= p.y } else { q.y >= p.y })
            && (q.x - p.x).abs() <= ON
        {
            return Some(with(&[P::new(p.x, side)], &route[1..]));
        }
        return Some(with(&[P::new(p.x, side)], route));
    }
    if in_y {
        let before = p.x < b.left;
        let side = if before { b.left } else { b.right };
        if let Some(q) = q
            && (if before { q.x <= p.x } else { q.x >= p.x })
            && (q.y - p.y).abs() <= ON
        {
            return Some(with(&[P::new(side, p.y)], &route[1..]));
        }
        return Some(with(&[P::new(side, p.y)], route));
    }
    let x = clamp(p.x, b.left + CORNER, b.right - CORNER);
    let side = if p.y < b.top { b.top } else { b.bottom };
    Some(with(&[P::new(x, side), P::new(x, p.y)], route))
}

/// `reattachTerminals`: puts every route end of `data` that lies off its box back on it.
pub fn reattach_terminals(data: &mut Layout) {
    let by_id = data.index();
    for e in &mut data.edges {
        let (Some(&si), Some(&di)) = (by_id.get(&e.start), by_id.get(&e.end)) else {
            continue;
        };
        let Some(pts) = e.points.as_ref() else {
            continue;
        };
        if e.is_layout_only || pts.len() < 2 {
            continue;
        }
        let mut route = pts.clone();
        let mut changed = false;
        let sb = box_of(&data.nodes[si]);
        if !on_boundary(route[0], &sb)
            && let Some(r) = reattach(&route, &sb)
        {
            route = r;
            changed = true;
        }
        let db = box_of(&data.nodes[di]);
        if !on_boundary(route[route.len() - 1], &db) {
            let mut rev = route.clone();
            rev.reverse();
            if let Some(mut back) = reattach(&rev, &db) {
                back.reverse();
                route = back;
                changed = true;
            }
        }
        if changed {
            e.points = Some(route);
        }
    }
}
