// Ported from @mermaid-js/core 13.0.0-alpha.3, `src/layout/swimlane/selfLoops.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! `routeSelfLoops`: Mermaid 12's router skips self-loops; v13 gives each a loop off one side of
//! its node, through its label when it has one.

use std::collections::HashSet;

use super::{LNode, Layout, P, Rect, Side};
use crate::jsnum::{max, min};

/// How far an unlabelled loop stands off its node.
const LOOP: f64 = 10.0;
/// Room kept between a loop's legs and the label they pass.
const LABEL_GAP: f64 = 3.0;
/// How far a leg keeps from the node's corners.
const CORNER: f64 = 4.0;
/// Distance under which two things count as touching.
const TOUCH: f64 = 1.0;

fn centre(n: &LNode) -> P {
    P::new(n.x.unwrap_or(0.0), n.y.unwrap_or(0.0))
}

fn rect_of(n: &LNode) -> Rect {
    let c = centre(n);
    let (w, h) = (n.width.unwrap_or(0.0) / 2.0, n.height.unwrap_or(0.0) / 2.0);
    Rect {
        left: c.x - w,
        right: c.x + w,
        top: c.y - h,
        bottom: c.y + h,
    }
}

fn overlaps(a: &Rect, b: &Rect) -> bool {
    a.left < b.right - TOUCH
        && b.left < a.right - TOUCH
        && a.top < b.bottom - TOUCH
        && b.top < a.bottom - TOUCH
}

/// Whether the segment a–b comes within `TOUCH` of `r`.
fn segment_meets(a: P, b: P, r: &Rect) -> bool {
    let s = Rect {
        left: min(a.x, b.x) - TOUCH,
        right: max(a.x, b.x) + TOUCH,
        top: min(a.y, b.y) - TOUCH,
        bottom: max(a.y, b.y) + TOUCH,
    };
    s.left < r.right && r.left < s.right && s.top < r.bottom && r.top < s.bottom
}

/// The side of `node` that faces `label`: the axis on which the gap between them is larger.
fn facing(node: &LNode, label: &LNode) -> Side {
    let n = centre(node);
    let l = centre(label);
    let gap_x = (l.x - n.x).abs() - (node.width.unwrap_or(0.0) + label.width.unwrap_or(0.0)) / 2.0;
    let gap_y =
        (l.y - n.y).abs() - (node.height.unwrap_or(0.0) + label.height.unwrap_or(0.0)) / 2.0;
    if gap_x >= gap_y {
        if l.x >= n.x { Side::Right } else { Side::Left }
    } else if l.y >= n.y {
        Side::Bottom
    } else {
        Side::Top
    }
}

fn across(side: Side) -> bool {
    matches!(side, Side::Left | Side::Right)
}

/// A point in the frame of `side`: `u` along the side, `v` out from the node.
fn to_point(side: Side, u: f64, v: f64) -> P {
    if across(side) {
        P::new(v, u)
    } else {
        P::new(u, v)
    }
}

struct Frame {
    edge: f64,
    lo: f64,
    hi: f64,
    mid: f64,
}

/// The node's side line and its span along the side.
fn side_frame(node: &LNode, side: Side) -> Frame {
    let r = rect_of(node);
    let edge = match side {
        Side::Left => r.left,
        Side::Right => r.right,
        Side::Top => r.top,
        Side::Bottom => r.bottom,
    };
    let (lo, hi) = if across(side) {
        (r.top, r.bottom)
    } else {
        (r.left, r.right)
    };
    Frame {
        edge,
        lo,
        hi,
        mid: (lo + hi) / 2.0,
    }
}

/// A loop off `side` with its far leg at `far`, legs `offset` either side of the side's middle;
/// when `through` (`(u, near)`: a `u` the far leg must reach, and the label's near edge) lies
/// beyond the legs, the loop runs out to it along the far leg and back in beside the label.
fn loop_points(
    node: &LNode,
    side: Side,
    far: f64,
    offset: f64,
    through: Option<(f64, f64)>,
) -> Vec<P> {
    let f = side_frame(node, side);
    let (a, b) = (f.mid - offset, f.mid + offset);
    let at = |u: f64, v: f64| to_point(side, u, v);
    match through {
        Some((u, near)) if !(u >= a && u <= b) => {
            let back = (f.edge + near) / 2.0;
            let (stay, turn) = if u < a { (b, a) } else { (a, b) };
            vec![
                at(stay, f.edge),
                at(stay, far),
                at(u, far),
                at(u, back),
                at(turn, back),
                at(turn, f.edge),
            ]
        }
        _ => vec![at(a, f.edge), at(a, far), at(b, far), at(b, f.edge)],
    }
}

/// The legs' offsets along the side, either side of its middle.
fn leg_offset(side_length: f64, label_across: Option<f64>) -> f64 {
    let most = max(0.0, side_length / 2.0 - CORNER);
    let wanted = match label_across {
        None => side_length / 4.0,
        Some(l) => l / 2.0 + LABEL_GAP,
    };
    min(wanted, most)
}

/// The faces an unlabelled loop tries, in order: across the flow, then in, then out.
fn preferred_sides(direction: &str) -> [Side; 4] {
    use Side::{Bottom, Left, Right, Top};
    match direction {
        "LR" => [Bottom, Top, Left, Right],
        "RL" => [Bottom, Top, Right, Left],
        "BT" => [Right, Left, Bottom, Top],
        _ => [Right, Left, Top, Bottom],
    }
}

/// The side of `node` that `p` lies on, if it lies on the node's border.
fn side_at(node: &LNode, p: P) -> Option<Side> {
    let r = rect_of(node);
    if (p.x - r.left).abs() <= TOUCH {
        Some(Side::Left)
    } else if (p.x - r.right).abs() <= TOUCH {
        Some(Side::Right)
    } else if (p.y - r.top).abs() <= TOUCH {
        Some(Side::Top)
    } else if (p.y - r.bottom).abs() <= TOUCH {
        Some(Side::Bottom)
    } else {
        None
    }
}

/// Whether a loop's points stay clear of every other node, label and route.
fn clear(data: &Layout, node: usize, points: &[P]) -> bool {
    for (i, n) in data.nodes.iter().enumerate() {
        if i == node || n.is_group || n.x.is_none() {
            continue;
        }
        let r = rect_of(n);
        if points.windows(2).any(|w| segment_meets(w[0], w[1], &r)) {
            return false;
        }
    }
    for e in &data.edges {
        if e.is_layout_only || e.start == e.end {
            continue;
        }
        for cd in e.points.as_deref().unwrap_or(&[]).windows(2) {
            let (c, d) = (cd[0], cd[1]);
            let seg = Rect {
                left: min(c.x, d.x),
                right: max(c.x, d.x),
                top: min(c.y, d.y),
                bottom: max(c.y, d.y),
            };
            if points.windows(2).any(|w| segment_meets(w[0], w[1], &seg)) {
                return false;
            }
        }
    }
    true
}

fn unlabelled_loop(data: &Layout, node: usize) -> Vec<P> {
    let n = &data.nodes[node];
    let mut used = HashSet::new();
    for e in &data.edges {
        let Some(pts) = e.points.as_deref() else {
            continue;
        };
        if e.is_layout_only || e.start == e.end || pts.is_empty() {
            continue;
        }
        if e.start == n.id {
            used.insert(side_at(n, pts[0]).unwrap_or(Side::Top));
        }
        if e.end == n.id {
            used.insert(side_at(n, pts[pts.len() - 1]).unwrap_or(Side::Top));
        }
    }
    let loop_for = |side: Side| {
        let f = side_frame(n, side);
        let out = if matches!(side, Side::Right | Side::Bottom) {
            1.0
        } else {
            -1.0
        };
        loop_points(
            n,
            side,
            f.edge + out * LOOP,
            leg_offset(f.hi - f.lo, None),
            None,
        )
    };
    let sides = preferred_sides(&data.direction);
    for side in sides {
        let points = loop_for(side);
        if !used.contains(&side) && clear(data, node, &points) {
            return points;
        }
    }
    loop_for(sides[0])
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

fn labelled_loop(data: &mut Layout, node: usize, label: usize) -> Vec<P> {
    let side = facing(&data.nodes[node], &data.nodes[label]);
    let f = side_frame(&data.nodes[node], side);
    // The label rides the far leg: centred on it, level with the node's centre where nothing is
    // in the way, else where the phases put it.
    let mut moved = data.nodes[label].clone();
    if across(side) {
        moved.y = Some(f.mid);
    } else {
        moved.x = Some(f.mid);
    }
    let moved_rect = rect_of(&moved);
    let blocked = data.nodes.iter().enumerate().any(|(i, n)| {
        i != label
            && i != node
            && !n.is_group
            && n.x.is_some()
            && overlaps(&moved_rect, &rect_of(n))
    });
    if !blocked {
        data.nodes[label].x = moved.x;
        data.nodes[label].y = moved.y;
    }
    let lab = &data.nodes[label];
    let l = centre(lab);
    let (far, u) = if across(side) { (l.x, l.y) } else { (l.y, l.x) };
    let label_out = if across(side) { lab.width } else { lab.height }.unwrap_or(0.0);
    let near = far - sign(far - f.edge) * (label_out / 2.0 + LABEL_GAP);
    let offset = leg_offset(
        f.hi - f.lo,
        Some(if across(side) { lab.height } else { lab.width }.unwrap_or(0.0)),
    );
    loop_points(&data.nodes[node], side, far, offset, Some((u, near)))
}

/// `routeSelfLoops`: gives every self-loop of `data` its route, through its label when it has
/// one.
pub fn route_self_loops(data: &mut Layout) {
    let by_id = data.index();
    for k in 0..data.edges.len() {
        let e = &data.edges[k];
        if e.is_layout_only || e.start != e.end {
            continue;
        }
        let Some(&node) = by_id.get(&e.start) else {
            continue;
        };
        let label = e
            .label_node_id
            .as_ref()
            .and_then(|id| by_id.get(id))
            .copied();
        let points = match label {
            Some(label) => labelled_loop(data, node, label),
            None => unlabelled_loop(data, node),
        };
        data.edges[k].points = Some(points);
    }
}
