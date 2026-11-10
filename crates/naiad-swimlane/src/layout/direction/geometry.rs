// Ported from mermaid 12.3.0,
// `src/rendering-util/layout-algorithms/swimlanes/direction/geometry.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Polyline and rectangle helpers the clean-up passes share.

use std::collections::HashMap;

use naiad_core::jsnum;

use super::super::{LEdge, LNode, P, Rect, Side};

/// The tolerance of these helpers.
pub const EPS: f64 = 1e-3;

/// `NodeBoundsInfo`.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeInfo {
    /// The node's id.
    pub id: String,
    /// The centre.
    pub cx: f64,
    /// The centre.
    pub cy: f64,
    /// The box.
    pub rect: Rect,
}

/// `RectEntry`.
#[derive(Debug, Clone, PartialEq)]
pub struct RectEntry {
    /// The node's id.
    pub id: String,
    /// The box.
    pub rect: Rect,
}

/// `OrthogonalSegment`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Segment {
    /// The index of its first point.
    pub index: usize,
    /// Its first point.
    pub a: P,
    /// Its second point.
    pub b: P,
    /// Whether it runs along x.
    pub horizontal: bool,
    /// Whether it runs along y.
    pub vertical: bool,
}

/// `ThreeSegmentRoute`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThreeSegmentRoute {
    /// HVH (true) or VHV.
    pub hvh: bool,
    /// The points.
    pub p: [P; 4],
}

fn measured_rect(n: &LNode) -> Option<(f64, f64, Rect)> {
    let cx = n.x.unwrap_or(0.0);
    let cy = n.y.unwrap_or(0.0);
    let w = n.width.unwrap_or(0.0);
    let h = n.height.unwrap_or(0.0);
    (w > 0.0 && h > 0.0).then(|| (cx, cy, rect_from_center_size(cx, cy, w, h)))
}

/// `nodeBoundsInfoFor`.
pub fn node_info(n: &LNode) -> Option<NodeInfo> {
    if n.is_group {
        return None;
    }
    let (cx, cy, rect) = measured_rect(n)?;
    Some(NodeInfo {
        id: n.id.clone(),
        cx,
        cy,
        rect,
    })
}

/// `samePoint`.
pub fn same_point(a: P, b: P, eps: f64) -> bool {
    (a.x - b.x).abs() < eps && (a.y - b.y).abs() < eps
}

/// `sameX`.
pub fn same_x(a: P, b: P, eps: f64) -> bool {
    (a.x - b.x).abs() < eps
}

/// `sameY`.
pub fn same_y(a: P, b: P, eps: f64) -> bool {
    (a.y - b.y).abs() < eps
}

/// `isHorizontalSegment`.
pub fn is_horizontal(a: P, b: P, eps: f64) -> bool {
    same_y(a, b, eps) && (a.x - b.x).abs() > eps
}

/// `isVerticalSegment`.
pub fn is_vertical(a: P, b: P, eps: f64) -> bool {
    same_x(a, b, eps) && (a.y - b.y).abs() > eps
}

/// `overlapLength`.
pub fn overlap_length(a1: f64, a2: f64, b1: f64, b2: f64) -> f64 {
    jsnum::max(
        0.0,
        jsnum::min(jsnum::max(a1, a2), jsnum::max(b1, b2))
            - jsnum::max(jsnum::min(a1, a2), jsnum::min(b1, b2)),
    )
}

/// `sameAxisSegmentOverlapLength`.
pub fn same_axis_overlap_length(a: &Segment, b: &Segment, eps: f64) -> f64 {
    if a.horizontal && b.horizontal && same_y(a.a, b.a, eps) {
        return overlap_length(a.a.x, a.b.x, b.a.x, b.b.x);
    }
    if a.vertical && b.vertical && same_x(a.a, b.a, eps) {
        return overlap_length(a.a.y, a.b.y, b.a.y, b.b.y);
    }
    0.0
}

/// `orthogonalSegmentsForPoints`.
pub fn segments(points: &[P], eps: f64) -> Vec<Segment> {
    let mut out = Vec::new();
    for i in 0..points.len().saturating_sub(1) {
        let (a, b) = (points[i], points[i + 1]);
        let horizontal = is_horizontal(a, b, eps);
        let vertical = is_vertical(a, b, eps);
        if horizontal || vertical {
            out.push(Segment {
                index: i,
                a,
                b,
                horizontal,
                vertical,
            });
        }
    }
    out
}

/// `countOrthogonalBends`.
pub fn count_bends(points: &[P], eps: f64) -> usize {
    let s = segments(points, eps);
    (1..s.len())
        .filter(|&i| s[i - 1].horizontal != s[i].horizontal)
        .count()
}

fn distance_to_segment(p: P, s: &Segment) -> f64 {
    let dx = jsnum::max(
        jsnum::max(jsnum::min(s.a.x, s.b.x) - p.x, 0.0),
        p.x - jsnum::max(s.a.x, s.b.x),
    );
    let dy = jsnum::max(
        jsnum::max(jsnum::min(s.a.y, s.b.y) - p.y, 0.0),
        p.y - jsnum::max(s.a.y, s.b.y),
    );
    jsnum::hypot(dx, dy)
}

/// The bounding box (left, top, right, bottom) of points, when every coordinate is finite.
fn finite_bounds(points: &[P]) -> Option<(f64, f64, f64, f64)> {
    let mut b = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for p in points {
        if !p.x.is_finite() || !p.y.is_finite() {
            return None;
        }
        b = (b.0.min(p.x), b.1.min(p.y), b.2.max(p.x), b.3.max(p.y));
    }
    (!points.is_empty()).then_some(b)
}

/// What `routesTouchAtBend` reads of a route: its segments, its bends and (to skip routes
/// far apart) its bounding box.
#[derive(Debug, Clone)]
pub struct RouteShape {
    segs: Vec<Segment>,
    bends: Vec<P>,
    bounds: Option<(f64, f64, f64, f64)>,
}

impl RouteShape {
    /// The shape of a route.
    pub fn new(points: &[P]) -> Self {
        let segs = segments(&dedupe(points, EPS), EPS);
        let bends = (1..segs.len())
            .filter(|&i| segs[i - 1].horizontal != segs[i].horizontal)
            .map(|i| segs[i].a)
            .collect();
        Self {
            segs,
            bends,
            bounds: finite_bounds(points),
        }
    }

    /// `routesTouchAtBend` of two routes.
    pub fn touches(&self, other: &Self, tolerance: f64) -> bool {
        // Bends and segments lie in their route's bounding box, and the distance below is at
        // least the gap between those boxes: routes whose boxes are `tolerance` apart cannot
        // touch. (Only finite boxes: a NaN decides nothing here.)
        if let (Some(a), Some(b)) = (self.bounds, other.bounds)
            && (b.0 - a.2 >= tolerance
                || a.0 - b.2 >= tolerance
                || b.1 - a.3 >= tolerance
                || a.1 - b.3 >= tolerance)
        {
            return false;
        }
        let near = |bends: &[P], segs: &[Segment]| {
            bends
                .iter()
                .any(|&b| segs.iter().any(|s| distance_to_segment(b, s) < tolerance))
        };
        near(&self.bends, &other.segs) || near(&other.bends, &self.segs)
    }
}

/// `routesTouchAtBend`.
pub fn routes_touch_at_bend(first: &[P], second: &[P], tolerance: f64) -> bool {
    RouteShape::new(first).touches(&RouteShape::new(second), tolerance)
}

/// `dedupeConsecutivePoints`.
pub fn dedupe(points: &[P], eps: f64) -> Vec<P> {
    let mut out: Vec<P> = Vec::with_capacity(points.len());
    for &p in points {
        if out.last().is_none_or(|&l| !same_point(l, p, eps)) {
            out.push(p);
        }
    }
    out
}

/// `classifyThreeSegmentRoute`.
pub fn classify_three_segment(points: Option<&[P]>, eps: f64) -> Option<ThreeSegmentRoute> {
    let pts = points?;
    if pts.len() != 4 {
        return None;
    }
    let p = [pts[0], pts[1], pts[2], pts[3]];
    if is_horizontal(p[0], p[1], eps)
        && is_vertical(p[1], p[2], eps)
        && is_horizontal(p[2], p[3], eps)
    {
        return Some(ThreeSegmentRoute { hvh: true, p });
    }
    (is_vertical(p[0], p[1], eps) && is_horizontal(p[1], p[2], eps) && is_vertical(p[2], p[3], eps))
        .then_some(ThreeSegmentRoute { hvh: false, p })
}

/// `segmentBoundsOverlapRect`.
pub fn segment_overlaps_rect(a: P, b: P, r: &Rect, buffer: f64) -> bool {
    let (min_x, max_x) = (jsnum::min(a.x, b.x), jsnum::max(a.x, b.x));
    let (min_y, max_y) = (jsnum::min(a.y, b.y), jsnum::max(a.y, b.y));
    max_x > r.left - buffer
        && min_x < r.right + buffer
        && max_y > r.top - buffer
        && min_y < r.bottom + buffer
}

/// `pointInsideRect`.
pub fn point_inside_rect(p: P, r: &Rect, buffer: f64) -> bool {
    p.x > r.left + buffer
        && p.x < r.right - buffer
        && p.y > r.top + buffer
        && p.y < r.bottom - buffer
}

/// `rectContainsRect`.
pub fn rect_contains_rect(outer: &Rect, inner: &Rect) -> bool {
    outer.left <= inner.left
        && outer.right >= inner.right
        && outer.top <= inner.top
        && outer.bottom >= inner.bottom
}

/// `rectsOverlap`.
pub fn rects_overlap(a: &Rect, b: &Rect) -> bool {
    a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
}

/// `inflateRect`.
pub fn inflate(r: &Rect, m: f64) -> Rect {
    Rect {
        left: r.left - m,
        right: r.right + m,
        top: r.top - m,
        bottom: r.bottom + m,
    }
}

/// `rectFromCenterSize`.
pub fn rect_from_center_size(cx: f64, cy: f64, w: f64, h: f64) -> Rect {
    Rect {
        left: cx - w / 2.0,
        right: cx + w / 2.0,
        top: cy - h / 2.0,
        bottom: cy + h / 2.0,
    }
}

/// `rectOfNodeBounds`.
pub fn rect_of_node(n: &LNode) -> Option<Rect> {
    measured_rect(n).map(|m| m.2)
}

/// `portForRectSide`.
pub fn port_for_rect_side(cx: f64, cy: f64, r: &Rect, side: Side) -> P {
    match side {
        Side::Top => P::new(cx, r.top),
        Side::Bottom => P::new(cx, r.bottom),
        Side::Left => P::new(r.left, cy),
        Side::Right => P::new(r.right, cy),
    }
}

/// `buildOrthogonalPortPath`.
pub fn build_port_path(
    src: P,
    src_side: Side,
    dst: P,
    dst_side: Side,
    anchor: f64,
    eps: f64,
) -> Option<Vec<P>> {
    let src_h = !src_side.is_horizontal();
    let dst_h = !dst_side.is_horizontal();
    if src_h && dst_h {
        let opposing = (src_side == Side::Right && dst_side == Side::Left && src.x < dst.x)
            || (src_side == Side::Left && dst_side == Side::Right && src.x > dst.x);
        if opposing {
            if same_y(src, dst, eps) {
                return Some(vec![src, dst]);
            }
            let mid = (src.x + dst.x) / 2.0;
            return Some(vec![src, P::new(mid, src.y), P::new(mid, dst.y), dst]);
        }
        if src_side == dst_side {
            if same_y(src, dst, eps) {
                return None;
            }
            let x = if src_side == Side::Left {
                jsnum::min(src.x, dst.x) - anchor
            } else {
                jsnum::max(src.x, dst.x) + anchor
            };
            return Some(vec![src, P::new(x, src.y), P::new(x, dst.y), dst]);
        }
        return None;
    }
    if !src_h && !dst_h {
        if src_side == dst_side {
            if same_x(src, dst, eps) {
                return None;
            }
            let y = if src_side == Side::Top {
                jsnum::min(src.y, dst.y) - anchor
            } else {
                jsnum::max(src.y, dst.y) + anchor
            };
            return Some(vec![src, P::new(src.x, y), P::new(dst.x, y), dst]);
        }
        let same_dir = (src_side == Side::Bottom && dst_side == Side::Top && src.y < dst.y)
            || (src_side == Side::Top && dst_side == Side::Bottom && src.y > dst.y);
        if !same_dir {
            return None;
        }
        if same_x(src, dst, eps) {
            return Some(vec![src, dst]);
        }
        let mid = (src.y + dst.y) / 2.0;
        return Some(vec![src, P::new(src.x, mid), P::new(dst.x, mid), dst]);
    }
    if src_h && !dst_h {
        let a =
            (src_side == Side::Right && dst.x > src.x) || (src_side == Side::Left && dst.x < src.x);
        let b =
            (dst_side == Side::Top && src.y < dst.y) || (dst_side == Side::Bottom && src.y > dst.y);
        return (a && b).then(|| vec![src, P::new(dst.x, src.y), dst]);
    }
    let a = (src_side == Side::Bottom && dst.y > src.y) || (src_side == Side::Top && dst.y < src.y);
    let b = (dst_side == Side::Left && src.x < dst.x) || (dst_side == Side::Right && src.x > dst.x);
    (a && b).then(|| vec![src, P::new(src.x, dst.y), dst])
}

/// `buildSameSideTrackPath`.
pub fn build_same_side_track_path(src: P, side: Side, dst: P, track: f64) -> Vec<P> {
    if side.is_horizontal() {
        vec![src, P::new(src.x, track), P::new(dst.x, track), dst]
    } else {
        vec![src, P::new(track, src.y), P::new(track, dst.y), dst]
    }
}

/// `collectRealNodeBounds`: the info by id (last wins) and the boxes in node order.
pub fn collect_real_node_bounds<'a>(
    nodes: impl IntoIterator<Item = &'a LNode>,
) -> (HashMap<String, NodeInfo>, Vec<RectEntry>) {
    let mut by_id = HashMap::new();
    let mut rects = Vec::new();
    for n in nodes {
        if n.is_edge_label {
            continue;
        }
        let Some(info) = node_info(n) else { continue };
        rects.push(RectEntry {
            id: info.id.clone(),
            rect: info.rect,
        });
        by_id.insert(info.id.clone(), info);
    }
    (by_id, rects)
}

/// `collectNodeRectEntries`: (real nodes, label nodes).
pub fn collect_node_rect_entries<'a>(
    nodes: impl IntoIterator<Item = &'a LNode>,
) -> (Vec<RectEntry>, Vec<RectEntry>) {
    let mut real = Vec::new();
    let mut labels = Vec::new();
    for n in nodes {
        let Some(info) = node_info(n) else { continue };
        let entry = RectEntry {
            id: info.id,
            rect: info.rect,
        };
        if n.is_edge_label {
            labels.push(entry);
        } else {
            real.push(entry);
        }
    }
    (real, labels)
}

/// `collectLayoutNodeRects`.
pub fn collect_layout_node_rects<'a>(
    nodes: impl IntoIterator<Item = &'a LNode>,
    include_edge_labels: bool,
) -> Vec<RectEntry> {
    nodes
        .into_iter()
        .filter(|n| !(n.is_group || !include_edge_labels && n.is_edge_label))
        .map(|n| RectEntry {
            id: n.id.clone(),
            rect: rect_from_center_size(
                n.x.unwrap_or(0.0),
                n.y.unwrap_or(0.0),
                n.width.unwrap_or(0.0),
                n.height.unwrap_or(0.0),
            ),
        })
        .collect()
}

/// `NodePairGeometry`.
#[derive(Debug, Clone)]
pub struct NodePair<'a> {
    /// The source's info.
    pub src: &'a NodeInfo,
    /// The target's info.
    pub dst: &'a NodeInfo,
    /// Whether the centres share x.
    pub collinear_x: bool,
    /// Whether the centres share y.
    pub collinear_y: bool,
}

/// `getNodePairGeometry`.
pub fn node_pair<'a>(
    e: &LEdge,
    by_id: &'a HashMap<String, NodeInfo>,
    eps: f64,
) -> Option<NodePair<'a>> {
    if e.start.is_empty() || e.end.is_empty() {
        return None;
    }
    let src = by_id.get(&e.start)?;
    let dst = by_id.get(&e.end)?;
    Some(NodePair {
        src,
        dst,
        collinear_x: (src.cx - dst.cx).abs() < eps,
        collinear_y: (src.cy - dst.cy).abs() < eps,
    })
}

/// `segmentHitsAnyRect`.
pub fn segment_hits_any_rect(
    a: P,
    b: P,
    rects: &[RectEntry],
    exclude: &[&str],
    shrink: f64,
) -> bool {
    rects
        .iter()
        .any(|r| !exclude.contains(&r.id.as_str()) && segment_overlaps_rect(a, b, &r.rect, -shrink))
}

/// `orthogonalSegmentsCross`.
pub fn segments_cross(a1: P, b1: P, a2: P, b2: P, eps: f64, endpoint_tolerance: f64) -> bool {
    let (s1h, s1v) = (same_y(a1, b1, eps), same_x(a1, b1, eps));
    let (s2h, s2v) = (same_y(a2, b2, eps), same_x(a2, b2, eps));
    if (s1h && s2h) || (s1v && s2v) {
        return false;
    }
    if !(s1h || s1v) || !(s2h || s2v) {
        return false;
    }
    let (ha, hb) = if s1h { (a1, b1) } else { (a2, b2) };
    let (va, vb) = if s1v { (a1, b1) } else { (a2, b2) };
    let hy = ha.y;
    let (hx1, hx2) = (jsnum::min(ha.x, hb.x), jsnum::max(ha.x, hb.x));
    let vx = va.x;
    let (vy1, vy2) = (jsnum::min(va.y, vb.y), jsnum::max(va.y, vb.y));
    if vx < hx1 || vx > hx2 || hy < vy1 || hy > vy2 {
        return false;
    }
    let t = endpoint_tolerance;
    let near = |p: P| (vx - p.x).abs() < t && (hy - p.y).abs() < t;
    !((near(ha) || near(hb)) && (near(va) || near(vb)))
}

/// `sameAxisSegmentsOverlap`.
pub fn same_axis_segments_overlap(a1: P, b1: P, a2: P, b2: P, eps: f64) -> bool {
    let (s1h, s1v) = (same_y(a1, b1, eps), same_x(a1, b1, eps));
    let (s2h, s2v) = (same_y(a2, b2, eps), same_x(a2, b2, eps));
    if s1v && s2v && same_x(a1, a2, eps) {
        return overlap_length(a1.y, b1.y, a2.y, b2.y) > eps;
    }
    if s1h && s2h && same_y(a1, a2, eps) {
        return overlap_length(a1.x, b1.x, a2.x, b2.x) > eps;
    }
    false
}

/// `segmentConflictsWithAnyEdge`, with the edge to leave out by index.
pub fn segment_conflicts_with_any_edge(
    a: P,
    b: P,
    edges: &[LEdge],
    exclude: Option<usize>,
    eps: f64,
    skip_degenerate_other: bool,
) -> bool {
    for (i, other) in edges.iter().enumerate() {
        if Some(i) == exclude || other.is_layout_only {
            continue;
        }
        let Some(pts) = other.points.as_deref() else {
            continue;
        };
        if pts.len() < 2 {
            continue;
        }
        for w in pts.windows(2) {
            if skip_degenerate_other && same_point(w[0], w[1], eps) {
                continue;
            }
            if segments_cross(a, b, w[0], w[1], eps, 1e-6)
                || same_axis_segments_overlap(a, b, w[0], w[1], eps)
            {
                return true;
            }
        }
    }
    false
}

/// `orthogonalSegmentsStrictlyCross`.
pub fn segments_strictly_cross(a1: P, b1: P, a2: P, b2: P, eps: f64) -> bool {
    let (ah, av) = (same_y(a1, b1, eps), same_x(a1, b1, eps));
    let (bh, bv) = (same_y(a2, b2, eps), same_x(a2, b2, eps));
    if !((ah && bv) || (av && bh)) {
        return false;
    }
    let (ha, hb) = if ah { (a1, b1) } else { (a2, b2) };
    let (va, vb) = if ah { (a2, b2) } else { (a1, b1) };
    let hy = ha.y;
    let (hmin, hmax) = (jsnum::min(ha.x, hb.x), jsnum::max(ha.x, hb.x));
    let vx = va.x;
    let (vmin, vmax) = (jsnum::min(va.y, vb.y), jsnum::max(va.y, vb.y));
    vx > hmin + eps && vx < hmax - eps && hy > vmin + eps && hy < vmax - eps
}

fn strictly_between(v: f64, a: f64, b: f64) -> bool {
    v > jsnum::min(a, b) + EPS && v < jsnum::max(a, b) - EPS
}

fn is_collinear_intermediate(prev: P, cur: P, next: P) -> bool {
    if same_x(prev, cur, EPS) && same_x(cur, next, EPS) {
        return strictly_between(cur.y, prev.y, next.y);
    }
    if same_y(prev, cur, EPS) && same_y(cur, next, EPS) {
        return strictly_between(cur.x, prev.x, next.x);
    }
    false
}

fn simplify_once(points: &[P]) -> (Vec<P>, bool) {
    let mut changed = false;
    let mut out: Vec<P> = Vec::with_capacity(points.len());
    let mut i = 0;
    while i < points.len() {
        let cur = points[i];
        if let (Some(&prev), Some(&next)) = (out.last(), points.get(i + 1)) {
            if same_point(prev, next, EPS) {
                i += 2;
                changed = true;
                continue;
            }
            if is_collinear_intermediate(prev, cur, next) {
                changed = true;
                i += 1;
                continue;
            }
        }
        out.push(cur);
        i += 1;
    }
    (out, changed)
}

/// `orthogonalizePolyline`: L-bends between points that share no axis, then duplicates out.
pub fn orthogonalize(pts: &[P]) -> Vec<P> {
    let Some(&first) = pts.first() else {
        return Vec::new();
    };
    let mut cleaned = vec![first];
    for &curr in &pts[1..] {
        let prev = cleaned[cleaned.len() - 1];
        if !same_x(prev, curr, EPS) && !same_y(prev, curr, EPS) {
            let incoming_vertical =
                cleaned.len() >= 2 && same_x(cleaned[cleaned.len() - 2], prev, EPS);
            cleaned.push(if incoming_vertical {
                P::new(prev.x, curr.y)
            } else {
                P::new(curr.x, prev.y)
            });
        }
        cleaned.push(curr);
    }
    let mut out: Vec<P> = Vec::with_capacity(cleaned.len());
    for p in cleaned {
        if out.last().is_none_or(|&l| !same_point(l, p, EPS)) {
            out.push(p);
        }
    }
    out
}

/// `simplifyPolyline`.
pub fn simplify(pts: Vec<P>) -> Vec<P> {
    if pts.len() < 3 {
        return pts;
    }
    let mut work = pts;
    for _ in 0..32 {
        let (next, changed) = simplify_once(&work);
        work = next;
        if !changed {
            break;
        }
    }
    work
}
