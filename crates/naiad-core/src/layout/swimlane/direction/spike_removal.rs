// Ported from @mermaid-js/core 13.0.0, `src/layout/swimlane/direction/spikeRemoval.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! `collapseRouteSpikes`: cuts the spikes out of routes, the points where a route runs out
//! along a line and straight back on it.

use crate::jsnum;

use super::super::{LEdge, P};
use super::geometry::{dedupe, simplify};

const EPS: f64 = 1e-3;

/// Whether the route goes from `a` to `b` and turns straight back along the same line to `c`.
fn is_spike(a: P, b: P, c: P) -> bool {
    let (dx1, dy1) = (b.x - a.x, b.y - a.y);
    let (dx2, dy2) = (c.x - b.x, c.y - b.y);
    if dx1 * dx2 + dy1 * dy2 >= 0.0 {
        return false;
    }
    let shorter = jsnum::min(jsnum::hypot(dx1, dy1), jsnum::hypot(dx2, dy2));
    // The cross product over the shorter leg is how far the end of the longer one lies off its
    // line, the same whichever way the route is read.
    shorter > 0.0 && (dx1 * dy2 - dy1 * dx2).abs() < EPS * shorter
}

/// The index of the first point where the route doubles back on itself.
fn spike_at(points: &[P]) -> Option<usize> {
    (1..points.len().saturating_sub(1)).find(|&i| is_spike(points[i - 1], points[i], points[i + 1]))
}

/// `cutSpikes`: the route without its spikes, or `None` when it had none to cut. A cut can leave
/// a point in the middle of a straight leg, so a cut route is simplified.
fn cut_spikes(given: &[P]) -> Option<Vec<P>> {
    let mut cut: Option<Vec<P>> = None;
    loop {
        let current: &[P] = cut.as_deref().unwrap_or(given);
        let Some(at) = spike_at(current) else {
            break;
        };
        let rest: Vec<P> = current
            .iter()
            .enumerate()
            .filter(|&(i, _)| i != at)
            .map(|(_, &p)| p)
            .collect();
        cut = Some(dedupe(&rest, EPS));
    }
    cut.map(simplify)
}

/// `collapseRouteSpikes`: cuts the spikes out of every route, returning whether any route
/// changed.
pub fn collapse_route_spikes(edges: &mut [LEdge]) -> bool {
    let mut changed = false;
    for e in edges.iter_mut() {
        let Some(points) = e.points.as_deref() else {
            continue;
        };
        if e.is_layout_only || points.len() < 3 {
            continue;
        }
        let given = dedupe(points, EPS);
        let Some(collapsed) = cut_spikes(&given) else {
            continue;
        };
        // A route that only goes out and back would be left with one point, which is no route.
        if collapsed.len() >= 2 {
            e.points = Some(collapsed);
            changed = true;
        }
    }
    changed
}
