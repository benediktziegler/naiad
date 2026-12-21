// Ported from @mermaid-js/core 13.0.0, `src/layout/swimlane/direction/edgeEndCrop.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! `cropEdgeEndsToShapes`: ends every edge between two nodes where it first meets each node's
//! box, so an arrowhead is never drawn inside, and hidden by, the box; and the rollbacks that
//! undo a cut which leaves a route badly placed once its endpoints are prepared.

use crate::jsnum;

use super::super::{LEdge, LNode, P, Rect};
use super::NodeMap;
use super::endpoint::CORNER_CLEARANCE;
use super::geometry::{
    collect_node_rect_entries, rect_of_node, same_point, same_x, same_y, segment_overlaps_rect,
};

/// The shapes whose outline is their box, each under every name the shape registry gives it: a
/// rectangle with square corners, framed or lined, but never rounded. A fork or join bar is
/// drawn inside a box grown by the state padding, so it is not one. A node with no shape is its
/// box too.
const BOX_SHAPES: &[&str] = &[
    "rect",
    "squareRect",
    "proc",
    "process",
    "rectangle",
    "fr-rect",
    "subroutine",
    "subprocess",
    "subproc",
    "framed-rectangle",
    "lin-rect",
    "lined-rectangle",
    "lined-process",
    "lin-proc",
    "shaded-process",
    "tag-rect",
    "tagged-rectangle",
    "tag-proc",
    "tagged-process",
    "div-rect",
    "div-proc",
    "divided-rectangle",
    "divided-process",
    "win-pane",
    "window-pane",
    "internal-storage",
    "note",
    "square",
    "datastore",
    "data-store",
];

const EPS: f64 = 1e-3;
/// Below this a segment counts as running along a row or column.
const SQUARE_EPS: f64 = 1e-6;
/// A segment that runs less than this far inside a box only touches it.
const MIN_CONTACT_LENGTH: f64 = 1.0;

/// Whether a route cut where it meets the node's box ends on what the node draws.
fn draws_its_box(node: &LNode) -> bool {
    node.shape.is_empty() || BOX_SHAPES.contains(&node.shape.as_str())
}

/// Narrows the parameter range of a segment to where one coordinate lies within `[low, high]`.
/// A segment that keeps that coordinate fixed lies within only when it is strictly between the
/// two, so one running along a face of the box does not count.
fn clip_axis(
    start: f64,
    delta: f64,
    (low, high): (f64, f64),
    (from, to): (f64, f64),
) -> Option<(f64, f64)> {
    if delta.abs() <= SQUARE_EPS {
        return (start > low && start < high).then_some((from, to));
    }
    let a = (low - start) / delta;
    let b = (high - start) / delta;
    let t0 = jsnum::max(from, jsnum::min(a, b));
    let t1 = jsnum::min(to, jsnum::max(a, b));
    (t0 <= t1).then_some((t0, t1))
}

/// Where the segment from `a` to `b` first enters `r`, when it runs on inside it.
fn first_contact(a: P, b: P, r: &Rect) -> Option<P> {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let along_x = clip_axis(a.x, dx, (r.left, r.right), (0.0, 1.0))?;
    let inside = clip_axis(a.y, dy, (r.top, r.bottom), along_x)?;
    if (inside.1 - inside.0) * jsnum::hypot(dx, dy) < MIN_CONTACT_LENGTH {
        return None;
    }
    Some(P::new(a.x + inside.0 * dx, a.y + inside.0 * dy))
}

/// Walks toward the end being cropped and discards everything beyond its first contact. `None`
/// when the route meets the box nowhere.
fn crop_at_box(points: &[P], rect: &Rect, at_start: bool) -> Option<Vec<P>> {
    let n = points.len() as isize;
    let step: isize = if at_start { -1 } else { 1 };
    let mut i: isize = if at_start { n - 1 } else { 0 };
    while i + step >= 0 && i + step < n {
        let from = points[i as usize];
        let to = points[(i + step) as usize];
        let axis_aligned = same_x(from, to, SQUARE_EPS) || same_y(from, to, SQUARE_EPS);
        if let Some(contact) = first_contact(from, to, rect).filter(|_| axis_aligned) {
            let i = i as usize;
            return Some(if at_start {
                std::iter::once(contact)
                    .chain(points[i..].iter().copied())
                    .collect()
            } else {
                points[..=i]
                    .iter()
                    .copied()
                    .chain(std::iter::once(contact))
                    .collect()
            });
        }
        i += step;
    }
    None
}

/// The indices of the nodes at the ends of an edge that is cropped; none for a self-loop or an
/// edge to a group.
fn ends_to_crop(
    edge: &LEdge,
    nodes: &[LNode],
    map: &NodeMap,
) -> Option<(Option<usize>, Option<usize>)> {
    let src = map.get(&edge.start);
    let dst = map.get(&edge.end);
    if src == dst
        || src.is_some_and(|i| nodes[i].is_group)
        || dst.is_some_and(|i| nodes[i].is_group)
    {
        return None;
    }
    Some((src, dst))
}

/// Whether a route has anything to draw: two of its points apart.
fn has_length(points: &[P]) -> bool {
    points
        .iter()
        .enumerate()
        .any(|(i, &p)| i > 0 && !same_point(p, points[i - 1], SQUARE_EPS))
}

/// Cuts each end of a route where it first meets the box of the node at that end; `None` when
/// neither end is cut.
fn crop_ends(
    points: &[P],
    src: Option<usize>,
    dst: Option<usize>,
    nodes: &[LNode],
) -> Option<Vec<P>> {
    let dst_rect = dst
        .filter(|&i| draws_its_box(&nodes[i]))
        .and_then(|i| rect_of_node(&nodes[i]));
    let to_end = dst_rect.and_then(|r| crop_at_box(points, &r, false));
    let base = to_end.as_deref().unwrap_or(points);
    let src_rect = src
        .filter(|&i| draws_its_box(&nodes[i]))
        .and_then(|i| rect_of_node(&nodes[i]));
    match src_rect.and_then(|r| crop_at_box(base, &r, true)) {
        Some(cut) => Some(cut),
        None => to_end,
    }
}

/// `cropEdgeEndsToShapes`: ends every edge between two nodes where it first meets each node's
/// box. Self-loops, edges to groups, slanted segments and ends at shapes that draw less than
/// their box are left as they are, and so is a route that cropping would leave with nothing to
/// draw.
///
/// Returns the original route of each edge that was cut, in the order the edges were cut, for
/// rollback after endpoint preparation.
pub fn crop_edge_ends_to_shapes(
    edges: &mut [LEdge],
    nodes: &[LNode],
    map: &NodeMap,
) -> Vec<(usize, Vec<P>)> {
    let mut originals = Vec::new();
    for (k, edge) in edges.iter_mut().enumerate() {
        let Some(points) = edge.points.as_deref() else {
            continue;
        };
        if edge.is_layout_only {
            continue;
        }
        let Some((src, dst)) = ends_to_crop(edge, nodes, map) else {
            continue;
        };
        let Some(cropped) = crop_ends(points, src, dst, nodes) else {
            continue;
        };
        if has_length(&cropped) {
            originals.push((k, points.to_vec()));
            edge.points = Some(cropped);
        }
    }
    originals
}

/// Whether `p` lies within the corner clearance of a corner of `r`, in both directions.
fn against_corner(p: P, r: &Rect) -> bool {
    // Endpoint preparation leaves adjustments smaller than EPS in place.
    let clear = CORNER_CLEARANCE - EPS;
    jsnum::min((p.x - r.left).abs(), (p.x - r.right).abs()) < clear
        && jsnum::min((p.y - r.top).abs(), (p.y - r.bottom).abs()) < clear
}

/// Whether a route runs through a box: one of its segments reaches into it.
fn runs_through(points: &[P], rect: &Rect) -> bool {
    points
        .windows(2)
        .any(|w| segment_overlaps_rect(w[0], w[1], rect, 0.0))
}

/// Whether either end of `points` lies against a corner of the box of the node it is at.
fn ends_against_corner(edge: &LEdge, points: &[P], nodes: &[LNode], map: &NodeMap) -> bool {
    let against = |id: &str, point: Option<&P>| {
        let rect = map.get(id).and_then(|i| rect_of_node(&nodes[i]));
        match (rect, point) {
            (Some(r), Some(p)) => against_corner(*p, &r),
            _ => false,
        }
    };
    against(&edge.start, points.first()) || against(&edge.end, points.last())
}

/// `revertUnsafeCrops`: puts back the route an edge had before its ends were cut when the cut
/// route, once its endpoints are prepared, ends against a corner of an end box or runs through
/// a node that the earlier route kept clear of.
pub fn revert_unsafe_crops(
    edges: &mut [LEdge],
    originals: &[(usize, Vec<P>)],
    nodes: &[LNode],
    map: &NodeMap,
) {
    let (real, labels) = collect_node_rect_entries(map.values().map(|i| &nodes[i]));
    for (k, old) in originals {
        let edge = &edges[*k];
        let now = edge.points.as_deref().unwrap_or(&[]);
        let unsafe_now = ends_against_corner(edge, now, nodes, map)
            || real.iter().chain(labels.iter()).any(|b| {
                edge.label_node_id.as_deref() != Some(b.id.as_str())
                    && runs_through(now, &b.rect)
                    && !runs_through(old, &b.rect)
            });
        if unsafe_now {
            edges[*k].points = Some(old.clone());
        }
    }
}

/// `restoreLabelledDetours`: a bundled route may offer no free label position, so the detour
/// that carried its label is kept.
pub fn restore_labelled_detours(
    edges: &mut [LEdge],
    originals: &[(usize, Vec<P>)],
    nodes: &[LNode],
    map: &NodeMap,
) {
    for (k, old) in originals {
        let edge = &edges[*k];
        let Some(bx) = edge
            .label_node_id
            .as_deref()
            .and_then(|l| map.get(l))
            .and_then(|i| rect_of_node(&nodes[i]))
        else {
            continue;
        };
        let now = edge.points.as_deref().unwrap_or(&[]);
        if !runs_through(now, &bx) && runs_through(old, &bx) {
            edges[*k].points = Some(old.clone());
        }
    }
}
