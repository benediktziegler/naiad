// Ported from @mermaid-js/core 13.0.0, `src/layout/swimlane/laneFit.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! `fitLanesToRoutes` and `fitLanesToTitles`: lanes hold every route, and are at least as wide
//! across the flow as their titles.

use std::collections::HashSet;

use super::helpers::top_lane_horizontal_padding;
use super::lanes::LaneModel;
use super::{LEdge, LNode, Layout, P, Rect};
use crate::jsnum::{max, min};

/// Room kept between a route and a lane's outer border: v12's least lane margin.
pub(crate) const MARGIN: f64 = 10.0;

/// The extent of a box or route along an axis.
#[derive(Clone, Copy)]
pub struct Span {
    /// The near end.
    pub lo: f64,
    /// The far end.
    pub hi: f64,
}

fn coord(n: &LNode, x: bool) -> Option<f64> {
    if x { n.x } else { n.y }
}

fn coord_mut(n: &mut LNode, x: bool) -> &mut Option<f64> {
    if x { &mut n.x } else { &mut n.y }
}

fn pc(p: &P, x: bool) -> f64 {
    if x { p.x } else { p.y }
}

fn pc_mut(p: &mut P, x: bool) -> &mut f64 {
    if x { &mut p.x } else { &mut p.y }
}

/// `spanOf`: the extent of a box along an axis.
pub fn span_of(n: &LNode, x: bool) -> Span {
    let half = if x { n.width } else { n.height }.unwrap_or(0.0) / 2.0;
    let c = coord(n, x).unwrap_or(0.0);
    Span {
        lo: c - half,
        hi: c + half,
    }
}

/// Gives `lane` the span `to` along `x` (else y), moving its title band's side with it.
fn set_span(lane: &mut LNode, x: bool, to: Span) {
    let from = span_of(lane, x);
    *coord_mut(lane, x) = Some((to.lo + to.hi) / 2.0);
    if x {
        lane.width = Some(to.hi - to.lo);
    } else {
        lane.height = Some(to.hi - to.lo);
    }
    let Some(r) = lane.group_title_rect.as_mut() else {
        return;
    };
    let (lo, hi) = if x {
        (&mut r.left, &mut r.right)
    } else {
        (&mut r.top, &mut r.bottom)
    };
    // A band that spans the lane along the axis follows both sides; one at the start moves
    // with it.
    let spans = (*lo - from.lo).abs() < 0.5 && (*hi - from.hi).abs() < 0.5;
    let shift = to.lo - from.lo;
    if spans {
        *lo = to.lo;
        *hi = to.hi;
    } else {
        *lo += shift;
        *hi += shift;
    }
}

fn same(a: P, b: P) -> bool {
    (a.x - b.x).abs() < 1e-6 && (a.y - b.y).abs() < 1e-6
}

/// What must stay inside the lanes: every route point but the ends on a group's border, and the
/// corners of edge labels.
fn route_points(data: &Layout, groups: &HashSet<&str>) -> Vec<P> {
    let mut out = Vec::new();
    for e in &data.edges {
        let pts = e.points.as_deref().unwrap_or(&[]);
        if e.is_layout_only || pts.len() < 2 {
            continue;
        }
        let mut from = 0;
        let mut to = pts.len();
        if groups.contains(e.start.as_str()) {
            while from < to && same(pts[from], pts[0]) {
                from += 1;
            }
        }
        if groups.contains(e.end.as_str()) {
            while to > from && same(pts[to - 1], pts[pts.len() - 1]) {
                to -= 1;
            }
        }
        out.extend_from_slice(&pts[from..to]);
    }
    for n in &data.nodes {
        let (true, Some(x), Some(y)) = (n.is_edge_label, n.x, n.y) else {
            continue;
        };
        let (w, h) = (n.width.unwrap_or(0.0) / 2.0, n.height.unwrap_or(0.0) / 2.0);
        out.push(P::new(x - w, y - h));
        out.push(P::new(x + w, y + h));
    }
    out
}

/// Moves one end of `pts` (and its copies) from `at` to `to` along the axis, when it lies there.
fn move_end(pts: &mut Vec<P>, at_start: bool, x: bool, at: f64, to: f64) {
    if !at_start {
        pts.reverse();
    }
    let end = pts[0];
    if (pc(&end, x) - at).abs() <= 0.5 {
        let mut copies = 1;
        while copies < pts.len() && same(pts[copies], end) {
            copies += 1;
        }
        // A leg that runs along the axis stretches to the new border; otherwise a stub joins it.
        let along = pts
            .get(copies)
            .is_some_and(|next| (pc(next, !x) - pc(&end, !x)).abs() < 0.5);
        let mut moved = end;
        *pc_mut(&mut moved, x) = to;
        if along {
            pts.splice(0..copies, [moved]);
        } else {
            pts.insert(0, moved);
        }
    }
    if !at_start {
        pts.reverse();
    }
}

/// Moves the ends of `edges` that lay on `lane`'s old side `at` along the axis onto `to`.
pub fn follow_border(edges: &mut [LEdge], lane: &str, x: bool, at: f64, to: f64) {
    for e in edges {
        let (start, end) = (e.start == lane, e.end == lane);
        let Some(pts) = e.points.as_mut() else {
            continue;
        };
        if pts.len() < 2 {
            continue;
        }
        if start {
            move_end(pts, true, x, at, to);
        }
        if end {
            move_end(pts, false, x, at, to);
        }
    }
}

fn sorted_by_cross(data: &Layout, mut lanes: Vec<usize>, cross_x: bool) -> Vec<usize> {
    lanes.sort_by(|&a, &b| {
        let d = coord(&data.nodes[a], cross_x).unwrap_or(0.0)
            - coord(&data.nodes[b], cross_x).unwrap_or(0.0);
        d.partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal)
    });
    lanes
}

/// `fitLanesToRoutes`: grows the lanes of `data` (final coordinates) so every route keeps
/// `MARGIN` inside them.
pub fn fit_lanes_to_routes(data: &mut Layout) {
    let model = LaneModel::build(&data.nodes);
    let lanes: Vec<usize> = (0..data.nodes.len())
        .filter(|&i| {
            let n = &data.nodes[i];
            model.is_lane(&n.id) && n.width.unwrap_or(0.0) > 0.0 && n.height.unwrap_or(0.0) > 0.0
        })
        .collect();
    if lanes.is_empty() {
        return;
    }
    let groups: HashSet<&str> = data
        .nodes
        .iter()
        .filter(|n| n.is_group)
        .map(|n| n.id.as_str())
        .collect();
    let points = route_points(data, &groups);
    if points.is_empty() {
        return;
    }
    let sideways = data.direction == "LR" || data.direction == "RL";
    let flow_x = sideways;
    let cross_x = !sideways;
    // Along the flow: every lane shares one extent; the title band stays at its start.
    let fold =
        |init: f64, f: fn(f64, f64) -> f64, it: &mut dyn Iterator<Item = f64>| it.fold(init, f);
    let lo = fold(
        f64::INFINITY,
        min,
        &mut lanes.iter().map(|&l| span_of(&data.nodes[l], flow_x).lo),
    );
    let hi = fold(
        f64::NEG_INFINITY,
        max,
        &mut lanes.iter().map(|&l| span_of(&data.nodes[l], flow_x).hi),
    );
    let band = fold(
        0.0,
        max,
        &mut lanes.iter().map(|&l| {
            data.nodes[l].group_title_rect.map_or(0.0, |r| {
                if sideways {
                    r.right - r.left
                } else {
                    r.bottom - r.top
                }
            })
        }),
    );
    let first = fold(
        f64::INFINITY,
        min,
        &mut points.iter().map(|p| pc(p, flow_x)),
    );
    let last = fold(
        f64::NEG_INFINITY,
        max,
        &mut points.iter().map(|p| pc(p, flow_x)),
    );
    let grown = Span {
        lo: min(lo, first - MARGIN - band),
        hi: max(hi, last + MARGIN),
    };
    if grown.lo < lo || grown.hi > hi {
        for &l in &lanes {
            let old = span_of(&data.nodes[l], flow_x);
            set_span(&mut data.nodes[l], flow_x, grown);
            let id = data.nodes[l].id.clone();
            follow_border(&mut data.edges, &id, flow_x, old.lo, grown.lo);
            follow_border(&mut data.edges, &id, flow_x, old.hi, grown.hi);
        }
    }
    // Across the flow: the outermost lanes grow outward.
    let ordered = sorted_by_cross(data, lanes, cross_x);
    let near = ordered[0];
    let far = ordered[ordered.len() - 1];
    let near_span = span_of(&data.nodes[near], cross_x);
    let low = fold(
        f64::INFINITY,
        min,
        &mut points.iter().map(|p| pc(p, cross_x)),
    ) - MARGIN;
    if low < near_span.lo {
        set_span(
            &mut data.nodes[near],
            cross_x,
            Span {
                lo: low,
                hi: near_span.hi,
            },
        );
        let id = data.nodes[near].id.clone();
        follow_border(&mut data.edges, &id, cross_x, near_span.lo, low);
    }
    let far_span = span_of(&data.nodes[far], cross_x);
    let high = fold(
        f64::NEG_INFINITY,
        max,
        &mut points.iter().map(|p| pc(p, cross_x)),
    ) + MARGIN;
    if high > far_span.hi {
        set_span(
            &mut data.nodes[far],
            cross_x,
            Span {
                lo: far_span.lo,
                hi: high,
            },
        );
        let id = data.nodes[far].id.clone();
        follow_border(&mut data.edges, &id, cross_x, far_span.hi, high);
    }
}

/// `isPlaced`: whether a node has a size.
pub fn is_placed(n: &LNode) -> bool {
    n.width.unwrap_or(0.0) > 0.0 && n.height.unwrap_or(0.0) > 0.0
}

/// `shiftBeyond`: moves everything at or beyond `at` along the axis on by `by`: boxes by centre
/// (with their title bands), and route points. Lanes not placed yet have no size to move.
pub fn shift_beyond(data: &mut Layout, x: bool, at: f64, by: f64) {
    for n in &mut data.nodes {
        let Some(v) = coord(n, x) else { continue };
        if v < at || (n.is_group && !is_placed(n)) {
            continue;
        }
        *coord_mut(n, x) = Some(v + by);
        if let Some(r) = n.group_title_rect.as_mut() {
            if x {
                r.left += by;
                r.right += by;
            } else {
                r.top += by;
                r.bottom += by;
            }
        }
    }
    for e in &mut data.edges {
        for p in e.points.iter_mut().flatten() {
            let c = pc_mut(p, x);
            if *c >= at {
                *c += by;
            }
        }
    }
}

/// Which border of a lane along an axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaneSide {
    /// The low border (left or top).
    Lo,
    /// The high border (right or bottom).
    Hi,
}

/// `widenLaneSide`: widens `lane` by `grow` on its `side` along the axis, moving everything
/// beyond that border on by `grow` so right-angled routes stay right-angled and the lane's title
/// band stretches with it.
pub fn widen_lane_side(data: &mut Layout, lane: usize, x: bool, side: LaneSide, grow: f64) {
    if grow <= 0.0 {
        return;
    }
    let span = span_of(&data.nodes[lane], x);
    let (centre, rect) = (
        coord(&data.nodes[lane], x),
        data.nodes[lane].group_title_rect,
    );
    let at = match side {
        LaneSide::Lo => span.lo + 0.5,
        LaneSide::Hi => span.hi - 0.5,
    };
    shift_beyond(data, x, at, grow);
    let n = &mut data.nodes[lane];
    *coord_mut(n, x) = centre;
    if rect.is_some() {
        n.group_title_rect = rect;
    }
    set_span(
        n,
        x,
        Span {
            lo: span.lo,
            hi: span.hi + grow,
        },
    );
}

/// `growGroupToBox`: grows a nested group so its box holds `bx` with `margin` on each side (the
/// top keeps the title's padding).
pub fn grow_group_to_box(data: &mut Layout, group: usize, bx: &Rect, margin: f64) {
    if !is_placed(&data.nodes[group]) {
        return;
    }
    let id = data.nodes[group].id.clone();
    let pad_top = max(
        margin,
        data.nodes[group]
            .padding_box
            .as_ref()
            .map_or(margin, |p| p.top),
    );
    let old_x = span_of(&data.nodes[group], true);
    let new_x = Span {
        lo: min(old_x.lo, bx.left - margin),
        hi: max(old_x.hi, bx.right + margin),
    };
    if new_x.lo < old_x.lo || new_x.hi > old_x.hi {
        set_span(&mut data.nodes[group], true, new_x);
        if new_x.lo < old_x.lo {
            follow_border(&mut data.edges, &id, true, old_x.lo, new_x.lo);
        }
        if new_x.hi > old_x.hi {
            follow_border(&mut data.edges, &id, true, old_x.hi, new_x.hi);
        }
    }
    let old_y = span_of(&data.nodes[group], false);
    let new_y = Span {
        lo: min(old_y.lo, bx.top - pad_top),
        hi: max(old_y.hi, bx.bottom + margin),
    };
    if new_y.lo < old_y.lo || new_y.hi > old_y.hi {
        set_span(&mut data.nodes[group], false, new_y);
        if new_y.lo < old_y.lo {
            follow_border(&mut data.edges, &id, false, old_y.lo, new_y.lo);
        }
        if new_y.hi > old_y.hi {
            follow_border(&mut data.edges, &id, false, old_y.hi, new_y.hi);
        }
    }
}

/// `fitLanesToTitles`: widens each lane whose title is longer than the lane is across the flow;
/// what lies inside it moves by half the growth, so its content stays centred, and what lies
/// beyond it by the whole.
pub fn fit_lanes_to_titles(data: &mut Layout) {
    let model = LaneModel::build(&data.nodes);
    let sideways = data.direction == "LR" || data.direction == "RL";
    let cross_x = !sideways;
    let lanes: Vec<usize> = (0..data.nodes.len())
        .filter(|&i| {
            let n = &data.nodes[i];
            model.is_lane(&n.id) && n.title_size.is_some() && is_placed(n)
        })
        .collect();
    for l in sorted_by_cross(data, lanes, cross_x) {
        let lane = &data.nodes[l];
        let span = span_of(lane, cross_x);
        let side = top_lane_horizontal_padding(lane);
        let title_width = lane.title_size.map_or(0.0, |t| t.0);
        let grow = title_width + 2.0 * side - (span.hi - span.lo);
        if grow <= 0.0 {
            continue;
        }
        let (centre, rect) = (coord(lane, cross_x), lane.group_title_rect);
        shift_beyond(data, cross_x, span.lo + 0.5, grow / 2.0);
        shift_beyond(data, cross_x, span.hi + grow / 2.0 - 0.5, grow / 2.0);
        // The lane itself keeps its near border and grows at the far one.
        let lane = &mut data.nodes[l];
        *coord_mut(lane, cross_x) = centre;
        if rect.is_some() {
            lane.group_title_rect = rect;
        }
        set_span(
            lane,
            cross_x,
            Span {
                lo: span.lo,
                hi: span.hi + grow,
            },
        );
    }
}
