// Ported from @mermaid-js/core 13.0.0-alpha.3,
// `src/layout/swimlane/direction/alignedEdgeStraightening.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! `straightenAlignedCrossLaneEdges`: an edge between two nodes in different groups whose
//! centres are aligned becomes one straight segment between their facing faces, where that is
//! clear.

use super::super::edge_routing::MIN_ARROWHEAD_SPACING;
use super::super::{LEdge, LNode, P, Rect, Side, has_vertex_faces};
use super::NodeMap;
use super::geometry::{RectEntry, collect_node_rect_entries, dedupe, rect_of_node};
use super::terminal_geometry::{EPS, Face, clear_of_nodes, clear_of_other_edges, face_is_own};

/// How far apart two node centres may sit across the line and still count as aligned.
pub const ALIGNED_CENTRE_TOLERANCE: f64 = 1.0;

struct Placed {
    node: usize,
    rect: Rect,
    cx: f64,
    cy: f64,
}

fn placed(nodes: &[LNode], i: Option<usize>) -> Option<Placed> {
    let i = i?;
    let n = &nodes[i];
    if n.is_group {
        return None;
    }
    let rect = rect_of_node(n)?;
    Some(Placed {
        node: i,
        rect,
        cx: n.x.unwrap_or(0.0),
        cy: n.y.unwrap_or(0.0),
    })
}

struct Line {
    from: Face,
    to: Face,
    points: Vec<P>,
}

fn face(nodes: &[LNode], p: &Placed, side: Side) -> Face {
    Face {
        node: nodes[p.node].id.clone(),
        rect: p.rect,
        side,
    }
}

fn vertical_line(nodes: &[LNode], src: &Placed, dst: &Placed) -> Option<Line> {
    let down = dst.rect.top > src.rect.bottom;
    if !down && dst.rect.bottom >= src.rect.top {
        return None;
    }
    let (ss, ds) = if down {
        (Side::Bottom, Side::Top)
    } else {
        (Side::Top, Side::Bottom)
    };
    Some(Line {
        from: face(nodes, src, ss),
        to: face(nodes, dst, ds),
        points: vec![
            P::new(src.cx, if down { src.rect.bottom } else { src.rect.top }),
            P::new(src.cx, if down { dst.rect.top } else { dst.rect.bottom }),
        ],
    })
}

fn horizontal_line(nodes: &[LNode], src: &Placed, dst: &Placed) -> Option<Line> {
    let right = dst.rect.left > src.rect.right;
    if !right && dst.rect.right >= src.rect.left {
        return None;
    }
    let (ss, ds) = if right {
        (Side::Right, Side::Left)
    } else {
        (Side::Left, Side::Right)
    };
    Some(Line {
        from: face(nodes, src, ss),
        to: face(nodes, dst, ds),
        points: vec![
            P::new(if right { src.rect.right } else { src.rect.left }, src.cy),
            P::new(if right { dst.rect.left } else { dst.rect.right }, src.cy),
        ],
    })
}

/// `straightLineFor`: the straight line between the facing faces of an edge's two aligned
/// nodes, when they are distinct nodes in different groups.
fn straight_line_for(e: &LEdge, nodes: &[LNode], map: &NodeMap) -> Option<Line> {
    let src = placed(nodes, map.get(&e.start))?;
    let dst = placed(nodes, map.get(&e.end))?;
    if src.node == dst.node || nodes[src.node].parent_id == nodes[dst.node].parent_id {
        return None;
    }
    if (src.cx - dst.cx).abs() <= ALIGNED_CENTRE_TOLERANCE {
        return vertical_line(nodes, &src, &dst);
    }
    if (src.cy - dst.cy).abs() <= ALIGNED_CENTRE_TOLERANCE {
        horizontal_line(nodes, &src, &dst)
    } else {
        None
    }
}

fn is_already(current: &[P], line: &[P]) -> bool {
    current.len() == line.len()
        && current
            .iter()
            .zip(line)
            .all(|(p, q)| (p.x - q.x).abs() < EPS && (p.y - q.y).abs() < EPS)
}

fn straighten(
    k: usize,
    edges: &mut [LEdge],
    nodes: &[LNode],
    map: &NodeMap,
    real: &[RectEntry],
    labels: &[RectEntry],
) -> bool {
    let line = straight_line_for(&edges[k], nodes, map);
    let current = dedupe(edges[k].points.as_deref().unwrap_or(&[]), EPS);
    let Some(line) = line else { return false };
    if current.len() < 2 || is_already(&current, &line.points) {
        return false;
    }
    let clear = face_is_own(&line.from, k, edges, &[])
        && face_is_own(&line.to, k, edges, &[])
        && clear_of_nodes(&edges[k], &line.points, real, labels)
        && clear_of_other_edges(k, &current, &line.points, edges, &[]);
    if !clear {
        return false;
    }
    edges[k].points = Some(line.points);
    true
}

/// v13 (#636): two edges joining the same two aligned nodes in opposite directions become two
/// straight lines side by side, `MIN_ARROWHEAD_SPACING` apart about the line `straighten` would
/// draw, when both stay clear of every node and every other edge.
fn straighten_opposed_pair(
    k: usize,
    edges: &mut [LEdge],
    nodes: &[LNode],
    map: &NodeMap,
    real: &[RectEntry],
    labels: &[RectEntry],
) -> bool {
    let twins: Vec<usize> = (0..edges.len())
        .filter(|&o| {
            o != k
                && !edges[o].is_layout_only
                && edges[o].start == edges[k].end
                && edges[o].end == edges[k].start
        })
        .collect();
    let line = straight_line_for(&edges[k], nodes, map);
    let current = dedupe(edges[k].points.as_deref().unwrap_or(&[]), EPS);
    let Some(&twin) = twins.first() else {
        return false;
    };
    let twin_current = dedupe(edges[twin].points.as_deref().unwrap_or(&[]), EPS);
    let Some(line) = line else { return false };
    if twins.len() > 1
        || current.len() < 3
        || twin_current.len() < 2
        || [&line.from, &line.to].iter().any(|f| {
            map.get(&f.node)
                .is_some_and(|i| has_vertex_faces(&nodes[i].shape))
        })
    {
        return false;
    }
    if !face_is_own(&line.from, k, edges, &[twin]) || !face_is_own(&line.to, k, edges, &[twin]) {
        return false;
    }
    let x = line.points[0].x == line.points[1].x;
    let half = MIN_ARROWHEAD_SPACING / 2.0;
    let centre = if x {
        line.points[0].x
    } else {
        line.points[0].y
    };
    let fits = [line.from.rect, line.to.rect].iter().all(|r| {
        let (lo, hi) = if x {
            (r.left, r.right)
        } else {
            (r.top, r.bottom)
        };
        centre - 2.0 * half >= lo && centre + 2.0 * half <= hi
    });
    if !fits {
        return false;
    }
    let shifted = |d: f64| -> Vec<P> {
        line.points
            .iter()
            .map(|p| {
                if x {
                    P::new(p.x + d, p.y)
                } else {
                    P::new(p.x, p.y + d)
                }
            })
            .collect()
    };
    for sign in [-1.0, 1.0] {
        let mine = shifted(sign * half);
        let mut theirs = shifted(-sign * half);
        theirs.reverse();
        if clear_of_nodes(&edges[k], &mine, real, labels)
            && clear_of_nodes(&edges[twin], &theirs, real, labels)
            && clear_of_other_edges(k, &current, &mine, edges, &[twin])
            && clear_of_other_edges(twin, &twin_current, &theirs, edges, &[k])
        {
            edges[k].points = Some(mine);
            edges[twin].points = Some(theirs);
            return true;
        }
    }
    false
}

/// `straightenAlignedCrossLaneEdges`: returns whether any route changed.
pub fn straighten_aligned_cross_lane_edges(
    edges: &mut [LEdge],
    nodes: &[LNode],
    map: &NodeMap,
) -> bool {
    let (real, labels) = collect_node_rect_entries(map.values().map(|i| &nodes[i]));
    let mut changed = false;
    for k in 0..edges.len() {
        if !edges[k].is_layout_only
            && (straighten(k, edges, nodes, map, &real, &labels)
                || straighten_opposed_pair(k, edges, nodes, map, &real, &labels))
        {
            changed = true;
        }
    }
    changed
}
