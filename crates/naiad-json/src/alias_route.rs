// Ported from @mermaid-js/diagram-json 13.0.0-beta.5, `src/layout/alias-route.ts`,
// `src/layout/alias-ports.ts` and the alias parts of `src/layout/layout.ts` (`aliasSpecsOf`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Routes YAML alias edges (#1632, D870) after the layout: each one leaves its row's port on
//! the side facing its targets and enters a port of its own on its target box's side, along an
//! orthogonal route clear of every box that shares no lane with a tree edge. A route the
//! layout engine found is kept when it already does all that; any other is searched on a grid
//! of candidate lanes (Dijkstra, with costs for turns, overlaps and crossings).

use std::cell::Cell;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use naiad_core::jsnum::{hypot, max, min};
use naiad_core::layout::{
    Axis, Dir, LayoutModel, LayoutModelEdge, LayoutModelNode, RoutePoint, Side,
};

use crate::layout::{BoxView, alias_edge_id, target_port};

const EPS: f64 = 1e-4;
const LANE_CLEAR: f64 = 4.0;
const PORT_GAP: f64 = 8.0;
const PORT_MARGIN: f64 = 8.0;
const DEFAULT_STUB: f64 = 16.0;
const LANE_STEP: f64 = 8.0;
const TURN_COST: f64 = 25.0;
const OVERLAP_COST: f64 = 400.0;
const SOLID_OVERLAP_COST: f64 = 10000.0;
const CROSS_COST: f64 = 60.0;

#[derive(Debug, Clone, Copy)]
struct P {
    x: f64,
    y: f64,
}

/// One alias edge to route.
#[derive(Debug, Clone)]
pub struct AliasSpec {
    id: String,
    source: String,
    target: String,
    source_offset: f64,
    target_side: Side,
    target_offset: f64,
    row_targets: Vec<String>,
    single_target_of_box: bool,
}

fn box_has_single_target(b: &BoxView) -> bool {
    let mut targets: HashSet<&str> = HashSet::new();
    for rv in &b.rows {
        let ids = rv.row.children.as_ref().or(rv.row.aliases.as_ref());
        for id in ids.into_iter().flatten() {
            targets.insert(id);
        }
    }
    targets.len() == 1
}

/// The alias edges of the boxes, in row order (`aliasSpecsOf`).
pub fn alias_specs(boxes: &[BoxView], direction: Dir) -> Vec<AliasSpec> {
    let mut by_id: HashMap<&str, &BoxView> = HashMap::new();
    for b in boxes {
        by_id.insert(b.id.as_str(), b);
    }
    let mut specs = Vec::new();
    for b in boxes {
        let single = box_has_single_target(b);
        for rv in &b.rows {
            let Some(targets) = rv.row.aliases.as_ref().filter(|t| !t.is_empty()) else {
                continue;
            };
            let source_offset = rv.y + rv.height / 2.0;
            for id in targets {
                let Some(target_box) = by_id.get(id.as_str()) else {
                    continue;
                };
                let tp = target_port(target_box, direction);
                specs.push(AliasSpec {
                    id: alias_edge_id(&rv.row.ast, &target_box.id),
                    source: b.id.clone(),
                    target: target_box.id.clone(),
                    source_offset,
                    target_side: tp.side.unwrap_or(Side::Left),
                    target_offset: tp.offset,
                    row_targets: targets.clone(),
                    single_target_of_box: single,
                });
            }
        }
    }
    specs
}

// ---- alias-ports.ts --------------------------------------------------------------------------

/// An axis-aligned segment: `flat` ones run along x at `y = a`, the others along y at `x = a`,
/// from `b0` to `b1`.
#[derive(Debug, Clone, Copy)]
struct Wall {
    flat: bool,
    a: f64,
    b0: f64,
    b1: f64,
}

fn segment_span(u: P, v: P) -> Wall {
    let flat = (u.y - v.y).abs() < EPS;
    Wall {
        flat,
        a: if flat { u.y } else { u.x },
        b0: if flat { min(u.x, v.x) } else { min(u.y, v.y) },
        b1: if flat { max(u.x, v.x) } else { max(u.y, v.y) },
    }
}

fn add_walls(pts: &[P], walls: &mut Vec<Wall>) {
    for w in pts.windows(2) {
        let (u, v) = (w[0], w[1]);
        if (u.y - v.y).abs() < EPS || (u.x - v.x).abs() < EPS {
            walls.push(segment_span(u, v));
        }
    }
}

fn wall_overlaps(seg: &Wall, w: &Wall) -> bool {
    if w.flat != seg.flat || (seg.a - w.a).abs() >= LANE_CLEAR {
        return false;
    }
    min(seg.b1, w.b1) - max(seg.b0, w.b0) > EPS
}

fn has_wall_overlap(pts: &[P], walls: &[Wall]) -> bool {
    pts.windows(2).any(|w| {
        let seg = segment_span(w[0], w[1]);
        seg.b1 - seg.b0 >= EPS && walls.iter().any(|w| wall_overlaps(&seg, w))
    })
}

struct SideAxis {
    border: f64,
    along: f64,
    perp: f64,
    start: f64,
    len: f64,
}

fn horizontal(side: Side) -> bool {
    matches!(side, Side::Top | Side::Bottom)
}

fn side_axis(node: &LayoutModelNode, side: Side, end: P) -> SideAxis {
    if horizontal(side) {
        let border = if side == Side::Top {
            node.y - node.height / 2.0
        } else {
            node.y + node.height / 2.0
        };
        return SideAxis {
            border,
            along: end.x,
            perp: end.y,
            start: node.x - node.width / 2.0,
            len: node.width,
        };
    }
    let border = if side == Side::Left {
        node.x - node.width / 2.0
    } else {
        node.x + node.width / 2.0
    };
    SideAxis {
        border,
        along: end.y,
        perp: end.x,
        start: node.y - node.height / 2.0,
        len: node.height,
    }
}

fn solid_port_offset(node: &LayoutModelNode, side: Side, end: P) -> Option<f64> {
    let s = side_axis(node, side, end);
    if (s.perp - s.border).abs() > 0.5 {
        return None;
    }
    if s.along < s.start - 0.5 || s.along > s.start + s.len + 0.5 {
        return None;
    }
    Some(s.along - s.start)
}

#[derive(Debug, Clone, Copy)]
struct SolidPort {
    offset: f64,
    approach_cross: f64,
}

/// Insertion-ordered groups.
struct Groups<T> {
    keys: HashMap<String, usize>,
    lists: Vec<Vec<T>>,
}

impl<T> Groups<T> {
    fn new() -> Self {
        Self {
            keys: HashMap::new(),
            lists: Vec::new(),
        }
    }

    fn push(&mut self, key: String, item: T) {
        let n = self.lists.len();
        let i = *self.keys.entry(key).or_insert(n);
        if i == n {
            self.lists.push(Vec::new());
        }
        self.lists[i].push(item);
    }

    fn get(&self, key: &str) -> Option<&Vec<T>> {
        self.keys.get(key).map(|&i| &self.lists[i])
    }
}

fn side_name(side: Side) -> &'static str {
    match side {
        Side::Top => "top",
        Side::Right => "right",
        Side::Bottom => "bottom",
        Side::Left => "left",
    }
}

fn pt(p: &RoutePoint) -> P {
    P { x: p.x, y: p.y }
}

fn collect_solid_target_ports(model: &LayoutModel, alias_ids: &HashSet<&str>) -> Groups<SolidPort> {
    let mut ports = Groups::new();
    for e in &model.edges {
        if alias_ids.contains(e.id.as_str()) || e.points.len() < 2 {
            continue;
        }
        let end = pt(&e.points[e.points.len() - 1]);
        let t_side = e.ports.1;
        let approach_cross = if horizontal(t_side) {
            e.points[0].x
        } else {
            e.points[0].y
        };
        for n in &model.nodes {
            let Some(offset) = solid_port_offset(n, t_side, end) else {
                continue;
            };
            ports.push(
                format!("{}:{}", n.id, side_name(t_side)),
                SolidPort {
                    offset,
                    approach_cross,
                },
            );
            break;
        }
    }
    ports
}

fn sort_numbers(v: &mut [f64]) {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
}

fn largest_gap_midpoint(taken: &[f64], margin: f64, max_off: f64) -> f64 {
    let mut sorted = taken.to_vec();
    sort_numbers(&mut sorted);
    let mut stops = vec![margin];
    stops.extend(sorted);
    stops.push(max_off);
    let mut best = (margin + max_off) / 2.0;
    let mut best_gap = -1.0;
    for i in 0..stops.len() - 1 {
        let gap = stops[i + 1] - stops[i];
        if gap > best_gap {
            best_gap = gap;
            best = (stops[i] + stops[i + 1]) / 2.0;
        }
    }
    best
}

struct Pick {
    base: f64,
    prefer_sign: f64,
    margin: f64,
    max_off: f64,
    step: f64,
    min_gap: f64,
}

fn pick_free_offset(taken: &[f64], p: &Pick) -> f64 {
    let clear = |c: f64| {
        c >= p.margin - EPS
            && c <= p.max_off + EPS
            && taken.iter().all(|t| (t - c).abs() >= p.min_gap)
    };
    for sign in [p.prefer_sign, -p.prefer_sign] {
        let mut k = 1.0;
        loop {
            let c = p.base + sign * k * p.step;
            if c < p.margin - EPS || c > p.max_off + EPS {
                break;
            }
            if clear(c) {
                return c;
            }
            k += 1.0;
        }
    }
    largest_gap_midpoint(taken, p.margin, p.max_off)
}

/// UTF-16 code unit order, as JavaScript compares strings.
fn by_code_unit(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

fn cmp_num(d: f64) -> Ordering {
    if d < 0.0 {
        Ordering::Less
    } else if d > 0.0 {
        Ordering::Greater
    } else {
        Ordering::Equal
    }
}

struct Prepared<'m> {
    id: String,
    target: String,
    target_side: Side,
    target_offset: f64,
    spec: &'m AliasSpec,
    t_node: &'m LayoutModelNode,
    s_side: Side,
    ps: P,
    source_cross: f64,
}

fn assign_group_target_offsets(
    group: &[&Prepared<'_>],
    solid_ports: &[SolidPort],
    out: &mut HashMap<String, f64>,
) {
    let first = group[0];
    if solid_ports.is_empty() && group.len() == 1 {
        out.insert(first.id.clone(), first.target_offset);
        return;
    }
    let side_len = if horizontal(first.target_side) {
        first.t_node.width
    } else {
        first.t_node.height
    };
    let total = (solid_ports.len() + group.len()) as f64;
    let margin = min(PORT_MARGIN, max(2.0, side_len / (2.0 * total + 2.0)));
    let avail = max(1.0, side_len - 2.0 * margin);
    let step = min(PORT_GAP, avail / max(1.0, total - 1.0));
    if solid_ports.is_empty() {
        let mut sorted: Vec<&Prepared<'_>> = group.to_vec();
        sorted.sort_by(|a, b| {
            cmp_num(a.source_cross - b.source_cross).then_with(|| by_code_unit(&a.id, &b.id))
        });
        let span = (sorted.len() - 1) as f64 * step;
        let start = max(
            margin,
            min(side_len - margin - span, first.target_offset - span / 2.0),
        );
        for (idx, p) in sorted.iter().enumerate() {
            out.insert(p.id.clone(), start + idx as f64 * step);
        }
        return;
    }
    let mut taken: Vec<f64> = solid_ports.iter().map(|s| s.offset).collect();
    let base = solid_ports[0].offset;
    let pivot_cross = solid_ports[0].approach_cross;
    let min_gap = max(3.05, step * 0.85);
    let max_off = side_len - margin;
    let mut minus: Vec<&Prepared<'_>> = group
        .iter()
        .copied()
        .filter(|p| p.source_cross < pivot_cross)
        .collect();
    minus.sort_by(|a, b| {
        cmp_num(b.source_cross - a.source_cross).then_with(|| by_code_unit(&a.id, &b.id))
    });
    let mut plus: Vec<&Prepared<'_>> = group
        .iter()
        .copied()
        .filter(|p| p.source_cross >= pivot_cross)
        .collect();
    plus.sort_by(|a, b| {
        cmp_num(a.source_cross - b.source_cross).then_with(|| by_code_unit(&a.id, &b.id))
    });
    for (list, sign) in [(minus, -1.0), (plus, 1.0)] {
        for p in list {
            let off = pick_free_offset(
                &taken,
                &Pick {
                    base,
                    prefer_sign: sign,
                    margin,
                    max_off,
                    step,
                    min_gap,
                },
            );
            taken.push(off);
            out.insert(p.id.clone(), off);
        }
    }
}

/// Distinct target-side port offsets for the alias edges that share a side.
fn assign_target_offsets(
    prepared: &[Prepared<'_>],
    model: &LayoutModel,
    alias_ids: &HashSet<&str>,
) -> HashMap<String, f64> {
    let solid = collect_solid_target_ports(model, alias_ids);
    let mut by_target: Groups<&Prepared<'_>> = Groups::new();
    for p in prepared {
        by_target.push(format!("{}:{}", p.target, side_name(p.target_side)), p);
    }
    let mut offsets = HashMap::new();
    let mut keys: Vec<(&String, &usize)> = by_target.keys.iter().collect();
    keys.sort_by_key(|(_, i)| **i);
    for (key, &i) in keys {
        let ports = solid.get(key).map_or(&[][..], Vec::as_slice);
        assign_group_target_offsets(&by_target.lists[i], ports, &mut offsets);
    }
    offsets
}

// ---- alias-route.ts --------------------------------------------------------------------------

fn outward(side: Side) -> (i32, i32) {
    match side {
        Side::Left => (-1, 0),
        Side::Right => (1, 0),
        Side::Top => (0, -1),
        Side::Bottom => (0, 1),
    }
}

fn port_point(b: &LayoutModelNode, side: Side, offset: f64) -> P {
    let l = b.x - b.width / 2.0;
    let t = b.y - b.height / 2.0;
    match side {
        Side::Left => P {
            x: l,
            y: t + offset,
        },
        Side::Right => P {
            x: l + b.width,
            y: t + offset,
        },
        Side::Top => P {
            x: l + offset,
            y: t,
        },
        Side::Bottom => P {
            x: l + offset,
            y: t + b.height,
        },
    }
}

fn facing_side(
    spec: &AliasSpec,
    model: &LayoutModel,
    nodes: &HashMap<&str, &LayoutModelNode>,
) -> Side {
    let src = nodes[spec.source.as_str()];
    let xs: Vec<f64> = spec
        .row_targets
        .iter()
        .filter_map(|id| nodes.get(id.as_str()).map(|n| n.x))
        .collect();
    let mid = if xs.is_empty() {
        src.x
    } else {
        xs.iter().fold(0.0, |a, b| a + b) / xs.len() as f64
    };
    if matches!(model.direction, Dir::TB | Dir::BT) {
        return if spec.single_target_of_box || mid >= src.x {
            Side::Right
        } else {
            Side::Left
        };
    }
    if mid > src.x + EPS {
        return Side::Right;
    }
    if mid < src.x - EPS {
        return Side::Left;
    }
    if model.direction == Dir::RL {
        Side::Left
    } else {
        Side::Right
    }
}

#[derive(Debug, Clone)]
struct Rect {
    id: String,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

fn rect_of(n: &LayoutModelNode) -> Rect {
    Rect {
        id: n.id.clone(),
        x0: n.x - n.width / 2.0,
        y0: n.y - n.height / 2.0,
        x1: n.x + n.width / 2.0,
        y1: n.y + n.height / 2.0,
    }
}

fn seg_hits_rect(u: P, v: P, r: &Rect, pad: f64) -> bool {
    min(u.x, v.x) < r.x1 + pad
        && max(u.x, v.x) > r.x0 - pad
        && min(u.y, v.y) < r.y1 + pad
        && max(u.y, v.y) > r.y0 - pad
}

fn sign(v: f64) -> i32 {
    if v > 0.0 {
        1
    } else if v < 0.0 {
        -1
    } else {
        0
    }
}

fn segment_dir(u: P, v: P) -> Option<(i32, i32)> {
    let dx = v.x - u.x;
    let dy = v.y - u.y;
    if dx.abs() < EPS && dy.abs() < EPS {
        return None;
    }
    Some((
        if dx.abs() < EPS { 0 } else { sign(dx) },
        if dy.abs() < EPS { 0 } else { sign(dy) },
    ))
}

fn endpoints_match(pts: &[P], ps: P, s_side: Side, ptt: P, t_side: Side) -> bool {
    let last = pts[pts.len() - 1];
    if hypot(pts[0].x - ps.x, pts[0].y - ps.y) > 0.5 {
        return false;
    }
    if hypot(last.x - ptt.x, last.y - ptt.y) > 0.5 {
        return false;
    }
    let first_dir = pts[1..].iter().find_map(|&p| segment_dir(pts[0], p));
    let last_dir = pts[..pts.len() - 1]
        .iter()
        .rev()
        .find_map(|&p| segment_dir(p, last));
    let out_s = outward(s_side);
    let out_t = outward(t_side);
    match (first_dir, last_dir) {
        (Some(f), Some(l)) => f == out_s && l == (-out_t.0, -out_t.1),
        _ => false,
    }
}

fn is_axis_aligned(u: P, v: P) -> bool {
    (u.x - v.x).abs() < 0.01 || (u.y - v.y).abs() < 0.01
}

fn segments_clear(pts: &[P], source: &str, target: &str, rects: &[Rect]) -> bool {
    let mut prev: Option<(i32, i32)> = None;
    for i in 0..pts.len() - 1 {
        let (u, v) = (pts[i], pts[i + 1]);
        if !is_axis_aligned(u, v) {
            return false;
        }
        let dir = segment_dir(u, v);
        if let (Some(d), Some(p)) = (dir, prev)
            && d.0 * p.0 + d.1 * p.1 < 0
        {
            return false;
        }
        if dir.is_some() {
            prev = dir;
        }
        let allow = |id: &str| (i == 0 && id == source) || (i + 1 == pts.len() - 1 && id == target);
        if rects
            .iter()
            .any(|r| seg_hits_rect(u, v, r, if allow(&r.id) { -0.5 } else { 0.5 }))
        {
            return false;
        }
    }
    true
}

struct Walls {
    solid: Vec<Wall>,
    alias: Vec<Wall>,
}

fn is_valid_existing(
    route: Option<&LayoutModelEdge>,
    spec: &AliasSpec,
    (s_side, ps, ptt): (Side, P, P),
    rects: &[Rect],
    walls: &Walls,
) -> bool {
    let Some(route) = route else { return false };
    if spec.source == spec.target || route.points.len() < 2 {
        return false;
    }
    if route.ports.0 != s_side || route.ports.1 != spec.target_side {
        return false;
    }
    let pts: Vec<P> = route.points.iter().map(pt).collect();
    if !endpoints_match(&pts, ps, s_side, ptt, spec.target_side) {
        return false;
    }
    if has_wall_overlap(&pts, &walls.solid) || has_wall_overlap(&pts, &walls.alias) {
        return false;
    }
    segments_clear(&pts, &spec.source, &spec.target, rects)
}

struct Slice {
    cross: f64,
    c0: f64,
    c1: f64,
    main: f64,
    sign: f64,
    b0: f64,
    b1: f64,
}

fn axis_slice(p: P, out: (i32, i32), r: &Rect) -> Slice {
    if out.0 != 0 {
        return Slice {
            cross: p.y,
            c0: r.y0,
            c1: r.y1,
            main: p.x,
            sign: f64::from(out.0),
            b0: r.x0,
            b1: r.x1,
        };
    }
    Slice {
        cross: p.x,
        c0: r.x0,
        c1: r.x1,
        main: p.y,
        sign: f64::from(out.1),
        b0: r.y0,
        b1: r.y1,
    }
}

fn clearance_ahead(p: P, out: (i32, i32), r: &Rect) -> Option<f64> {
    let s = axis_slice(p, out, r);
    if s.cross < s.c0 - 2.0 || s.cross > s.c1 + 2.0 {
        return None;
    }
    let d = if s.sign > 0.0 {
        s.b0 - s.main
    } else {
        s.main - s.b1
    };
    (d >= 0.0).then_some(d - 3.0)
}

fn parallel_wall_ahead(p: P, out: (i32, i32), w: &Wall) -> Option<f64> {
    let stub_flat = out.0 != 0;
    if w.flat != stub_flat {
        return None;
    }
    let cross = if stub_flat { p.y } else { p.x };
    if (cross - w.a).abs() >= LANE_CLEAR {
        return None;
    }
    let main = if stub_flat { p.x } else { p.y };
    let dist = if out.0 + out.1 > 0 {
        w.b0 - main
    } else {
        main - w.b1
    };
    (dist >= 2.0).then_some(dist - 2.0)
}

fn safe_stub(p: P, side: Side, self_id: &str, desired: f64, rects: &[Rect], solid: &[Wall]) -> f64 {
    let mut limit = f64::INFINITY;
    let out = outward(side);
    for r in rects {
        if r.id == self_id {
            continue;
        }
        if let Some(gap) = clearance_ahead(p, out, r) {
            limit = min(limit, gap);
        }
    }
    for w in solid {
        if let Some(gap) = parallel_wall_ahead(p, out, w) {
            limit = min(limit, gap);
        }
    }
    max(
        2.0,
        min(desired, if limit.is_finite() { limit } else { desired }),
    )
}

fn step_out(p: P, side: Side, dist: f64) -> P {
    let out = outward(side);
    P {
        x: p.x + f64::from(out.0) * dist,
        y: p.y + f64::from(out.1) * dist,
    }
}

fn keep_coord(prev: Option<f64>, v: f64, keep_a: f64, keep_b: f64) -> bool {
    if let Some(prev) = prev
        && (v - prev).abs() < EPS
    {
        return false;
    }
    match prev {
        None => true,
        Some(prev) => v - prev >= 0.5 || (v - keep_a).abs() < EPS || (v - keep_b).abs() < EPS,
    }
}

fn dedupe_coords(values: &[f64], keep_a: f64, keep_b: f64) -> Vec<f64> {
    let mut sorted = values.to_vec();
    sort_numbers(&mut sorted);
    let mut out: Vec<f64> = Vec::new();
    for v in sorted {
        if keep_coord(out.last().copied(), v, keep_a, keep_b) {
            out.push(v);
        }
    }
    out
}

fn add_gap_mids(rects: &[Rect], x_axis: bool, out: &mut Vec<f64>) {
    let distinct = |f: &dyn Fn(&Rect) -> f64| {
        let mut v: Vec<f64> = Vec::new();
        for r in rects {
            let x = f(r);
            if !v.contains(&x) {
                v.push(x);
            }
        }
        sort_numbers(&mut v);
        v
    };
    let starts = distinct(&|r| if x_axis { r.x0 } else { r.y0 });
    let ends = distinct(&|r| if x_axis { r.x1 } else { r.y1 });
    for e in ends {
        if let Some(next) = starts.iter().find(|&&s| s > e + 4.0) {
            out.push((e + next) / 2.0);
        }
    }
}

fn build_coords(qs: P, qt: P, rects: &[Rect], walls: &Walls) -> (Vec<f64>, Vec<f64>) {
    let mut xs = vec![
        qs.x,
        qt.x,
        qs.x - LANE_STEP,
        qs.x + LANE_STEP,
        qt.x - LANE_STEP,
        qt.x + LANE_STEP,
        qs.x - 12.0,
        qs.x + 12.0,
        qt.x - 12.0,
        qt.x + 12.0,
    ];
    let mut ys = vec![
        qs.y,
        qt.y,
        qs.y - LANE_STEP,
        qs.y + LANE_STEP,
        qt.y - LANE_STEP,
        qt.y + LANE_STEP,
        qs.y - 12.0,
        qs.y + 12.0,
        qt.y - 12.0,
        qt.y + 12.0,
    ];
    let mut min_x = min(qs.x, qt.x);
    let mut max_x = max(qs.x, qt.x);
    let mut min_y = min(qs.y, qt.y);
    let mut max_y = max(qs.y, qt.y);
    for r in rects {
        min_x = min(min_x, r.x0);
        max_x = max(max_x, r.x1);
        min_y = min(min_y, r.y0);
        max_y = max(max_y, r.y1);
        xs.extend([r.x0 - 12.0, r.x1 + 12.0, r.x0 - 20.0, r.x1 + 20.0]);
        ys.extend([r.y0 - 12.0, r.y1 + 12.0, r.y0 - 20.0, r.y1 + 20.0]);
    }
    for w in walls.solid.iter().chain(&walls.alias) {
        if w.flat {
            ys.extend([w.a - LANE_STEP, w.a + LANE_STEP]);
        } else {
            xs.extend([w.a - LANE_STEP, w.a + LANE_STEP]);
        }
    }
    xs.extend([min_x - 28.0, max_x + 28.0]);
    ys.extend([min_y - 28.0, max_y + 28.0]);
    add_gap_mids(rects, true, &mut xs);
    add_gap_mids(rects, false, &mut ys);
    (
        dedupe_coords(&xs, qs.x, qt.x),
        dedupe_coords(&ys, qs.y, qt.y),
    )
}

fn wall_penalty(w: &Wall, seg: &Wall) -> f64 {
    if w.flat == seg.flat {
        return if (seg.a - w.a).abs() < LANE_CLEAR && seg.b1 > w.b0 - 2.0 && seg.b0 < w.b1 + 2.0 {
            OVERLAP_COST
        } else {
            0.0
        };
    }
    if w.a > seg.b0 && w.a < seg.b1 && seg.a > w.b0 && seg.a < w.b1 {
        CROSS_COST
    } else {
        0.0
    }
}

fn solid_wall_penalty(w: &Wall, seg: &Wall) -> f64 {
    if w.flat == seg.flat {
        return if wall_overlaps(seg, w) {
            SOLID_OVERLAP_COST
        } else {
            0.0
        };
    }
    if w.a > seg.b0 && w.a < seg.b1 && seg.a > w.b0 && seg.a < w.b1 {
        CROSS_COST
    } else {
        0.0
    }
}

fn segment_wall_cost(seg: &Wall, walls: &Walls) -> f64 {
    let mut cost = 0.0;
    for w in &walls.alias {
        cost += wall_penalty(w, seg);
    }
    for w in &walls.solid {
        cost += solid_wall_penalty(w, seg);
    }
    cost
}

fn heap_push(heap: &mut Vec<usize>, costs: &[f64], state: usize) {
    let mut i = heap.len();
    heap.push(state);
    while i > 0 {
        let p = (i - 1) >> 1;
        if costs[heap[p]] <= costs[state] {
            break;
        }
        heap[i] = heap[p];
        i = p;
    }
    heap[i] = state;
}

fn heap_pop(heap: &mut Vec<usize>, costs: &[f64]) -> usize {
    let top = heap[0];
    let last = heap.pop().expect("a state");
    if !heap.is_empty() {
        let mut i = 0;
        let n = heap.len();
        let mut l = 1;
        while l < n {
            let r = l + 1;
            let best = if r < n && costs[heap[r]] < costs[heap[l]] {
                r
            } else {
                l
            };
            if costs[last] <= costs[heap[best]] {
                break;
            }
            heap[i] = heap[best];
            i = best;
            l = 2 * i + 1;
        }
        heap[i] = last;
    }
    top
}

const DIR_H: usize = 0;
const DIR_V: usize = 1;
const DIR_NONE: usize = 2;
const DIR_COUNT: usize = 3;
const STEP_DIRS: [(i32, i32, usize); 4] =
    [(1, 0, DIR_H), (-1, 0, DIR_H), (0, 1, DIR_V), (0, -1, DIR_V)];

struct Stub {
    flat: bool,
    fixed: f64,
    lo: f64,
    hi: f64,
    tip_main: f64,
}

fn stub_seg(box_pt: P, tip: P) -> Stub {
    let flat = (box_pt.y - tip.y).abs() < EPS;
    let a_main = if flat { box_pt.x } else { box_pt.y };
    let tip_main = if flat { tip.x } else { tip.y };
    Stub {
        flat,
        fixed: if flat { tip.y } else { tip.x },
        lo: min(a_main, tip_main),
        hi: max(a_main, tip_main),
        tip_main,
    }
}

fn parallel_hits_stub(u: P, v: P, s: &Stub) -> bool {
    let step_fixed = if s.flat { u.y } else { u.x };
    if (step_fixed - s.fixed).abs() >= 0.5 {
        return false;
    }
    let (u_lo, u_hi) = if s.flat {
        (min(u.x, v.x), max(u.x, v.x))
    } else {
        (min(u.y, v.y), max(u.y, v.y))
    };
    min(u_hi, s.hi) - max(u_lo, s.lo) > EPS
}

fn perp_hits_stub(u: P, v: P, s: &Stub) -> bool {
    let c = if s.flat { u.x } else { u.y };
    if c < s.lo - EPS || c > s.hi + EPS {
        return false;
    }
    let (v_lo, v_hi) = if s.flat {
        (min(u.y, v.y), max(u.y, v.y))
    } else {
        (min(u.x, v.x), max(u.x, v.x))
    };
    if v_lo > s.fixed + EPS || v_hi < s.fixed - EPS {
        return false;
    }
    let at_tip = (c - s.tip_main).abs() < EPS && !(v_lo < s.fixed - EPS && v_hi > s.fixed + EPS);
    !at_tip
}

fn step_hits_stub(u: P, v: P, s: &Stub) -> bool {
    let step_flat = (u.y - v.y).abs() < EPS;
    if step_flat == s.flat {
        parallel_hits_stub(u, v, s)
    } else {
        perp_hits_stub(u, v, s)
    }
}

/// Obstacle tests or search states per step of `Limits::max_layout_work`: the default
/// 1,500,000 steps allow about two seconds of routing (twenty aliases between twenty boxes take
/// about 1.5 s; upstream needs 7 s for them and minutes for forty).
const TESTS_PER_STEP: f64 = 1000.0;

/// The routing work done so far, in obstacle tests and search states, against the render's
/// layout budget (`Limits::max_layout_work`, naiad's own: upstream routes without a limit).
pub(crate) struct Work {
    done: Cell<f64>,
    budget: f64,
}

impl Work {
    pub(crate) fn new(max_layout_work: f64) -> Self {
        Self {
            done: Cell::new(0.0),
            budget: max_layout_work * TESTS_PER_STEP,
        }
    }

    /// Spends `n` units; true once the budget is spent.
    fn spend(&self, n: usize) -> bool {
        self.done.set(self.done.get() + n as f64);
        self.exhausted()
    }

    fn exhausted(&self) -> bool {
        self.done.get() > self.budget
    }
}

struct Search<'a> {
    work: &'a Work,
    xs: &'a [f64],
    ys: &'a [f64],
    qs: P,
    qt: P,
    s_side: Side,
    t_side: Side,
    rects: &'a [Rect],
    stubs: &'a [Stub],
    walls: &'a Walls,
    strict_solid: bool,
    pad: f64,
}

fn dijkstra_path(p: &Search<'_>) -> Option<Vec<P>> {
    let (xs, ys) = (p.xs, p.ys);
    let w = xs.len();
    let h = ys.len();
    let sx = xs.iter().position(|x| (x - p.qs.x).abs() < EPS)?;
    let sy = ys.iter().position(|y| (y - p.qs.y).abs() < EPS)?;
    let tx = xs.iter().position(|x| (x - p.qt.x).abs() < EPS)?;
    let ty = ys.iter().position(|y| (y - p.qt.y).abs() < EPS)?;
    // Each relaxation tests every rect, stub and wall.
    let per_step = 1 + p.rects.len() + p.stubs.len() + p.walls.solid.len() + p.walls.alias.len();
    if p.work.spend(w * h * DIR_COUNT) {
        return None;
    }
    let mut dist = vec![f64::INFINITY; w * h * DIR_COUNT];
    let mut prev = vec![-1i64; w * h * DIR_COUNT];
    let mut heap: Vec<usize> = Vec::new();
    let start = (sy * w + sx) * DIR_COUNT + DIR_NONE;
    dist[start] = 0.0;
    heap_push(&mut heap, &dist, start);
    let back_start = outward(p.s_side);
    let bad_end = outward(p.t_side);
    while !heap.is_empty() {
        let cur = heap_pop(&mut heap, &dist);
        let d = cur % DIR_COUNT;
        let cell = (cur - d) / DIR_COUNT;
        let xi = cell % w;
        let yi = (cell - xi) / w;
        if xi == tx && yi == ty {
            let mut rev = Vec::new();
            let mut s = cur as i64;
            while s >= 0 {
                let cell = s as usize / DIR_COUNT;
                let xi = cell % w;
                rev.push(P {
                    x: xs[xi],
                    y: ys[(cell - xi) / w],
                });
                s = prev[s as usize];
            }
            rev.reverse();
            return Some(rev);
        }
        for &(dx, dy, nd) in &STEP_DIRS {
            // `canStep`
            if d == DIR_NONE && dx == -back_start.0 && dy == -back_start.1 {
                continue;
            }
            let nx = xi as i64 + i64::from(dx);
            let ny = yi as i64 + i64::from(dy);
            if nx < 0 || nx >= w as i64 || ny < 0 || ny >= h as i64 {
                continue;
            }
            let (nx, ny) = (nx as usize, ny as usize);
            if nx == tx && ny == ty && dx == bad_end.0 && dy == bad_end.1 {
                continue;
            }
            // `relaxStep`
            if p.work.spend(per_step) {
                return None;
            }
            let u = P {
                x: xs[xi],
                y: ys[yi],
            };
            let v = P {
                x: xs[nx],
                y: ys[ny],
            };
            if p.rects.iter().any(|r| seg_hits_rect(u, v, r, p.pad))
                || p.stubs.iter().any(|s| step_hits_stub(u, v, s))
            {
                continue;
            }
            let seg = segment_span(u, v);
            if p.strict_solid && p.walls.solid.iter().any(|w| wall_overlaps(&seg, w)) {
                continue;
            }
            let turn = if d != DIR_NONE && d != nd {
                TURN_COST
            } else {
                0.0
            };
            let next_cost = dist[cur] + (seg.b1 - seg.b0 + turn + segment_wall_cost(&seg, p.walls));
            let next = (ny * w + nx) * DIR_COUNT + nd;
            if next_cost >= dist[next] {
                continue;
            }
            dist[next] = next_cost;
            prev[next] = cur as i64;
            heap_push(&mut heap, &dist, next);
        }
    }
    None
}

fn is_collinear(pp: P, prev: P, p: P) -> bool {
    ((pp.x - prev.x).abs() < EPS && (prev.x - p.x).abs() < EPS)
        || ((pp.y - prev.y).abs() < EPS && (prev.y - p.y).abs() < EPS)
}

fn simplify(pts: &[P], s_side: Side) -> Vec<RoutePoint> {
    let mut out: Vec<P> = Vec::new();
    for &p in pts {
        if let Some(&prev) = out.last()
            && hypot(p.x - prev.x, p.y - prev.y) < EPS
        {
            continue;
        }
        if out.len() >= 2 && is_collinear(out[out.len() - 2], out[out.len() - 1], p) {
            out.pop();
        }
        out.push(p);
    }
    let s_axis = if outward(s_side).0 != 0 {
        Axis::H
    } else {
        Axis::V
    };
    out.iter()
        .enumerate()
        .map(|(i, p)| RoutePoint {
            x: p.x,
            y: p.y,
            axis: if i == 0 {
                s_axis
            } else if (out[i].y - out[i - 1].y).abs() < EPS {
                Axis::H
            } else {
                Axis::V
            },
        })
        .collect()
}

struct RouteReq<'a> {
    ps: P,
    s_side: Side,
    s_box: &'a str,
    s_lane: usize,
    pt: P,
    t_side: Side,
    t_box: &'a str,
    t_lane: usize,
    rects: &'a [Rect],
    walls: &'a Walls,
    work: &'a Work,
}

fn route_one(req: &RouteReq<'_>) -> Vec<RoutePoint> {
    let qs = step_out(
        req.ps,
        req.s_side,
        safe_stub(
            req.ps,
            req.s_side,
            req.s_box,
            DEFAULT_STUB + req.s_lane as f64 * LANE_STEP,
            req.rects,
            &req.walls.solid,
        ),
    );
    let qt = step_out(
        req.pt,
        req.t_side,
        safe_stub(
            req.pt,
            req.t_side,
            req.t_box,
            DEFAULT_STUB + req.t_lane as f64 * LANE_STEP,
            req.rects,
            &req.walls.solid,
        ),
    );
    let (xs, ys) = build_coords(qs, qt, req.rects, req.walls);
    let stubs = [stub_seg(req.ps, qs), stub_seg(req.pt, qt)];
    let mut search = Search {
        work: req.work,
        xs: &xs,
        ys: &ys,
        qs,
        qt,
        s_side: req.s_side,
        t_side: req.t_side,
        rects: req.rects,
        stubs: &stubs,
        walls: req.walls,
        strict_solid: true,
        pad: 2.0,
    };
    let path = dijkstra_path(&search)
        .or_else(|| {
            search.pad = 0.5;
            dijkstra_path(&search)
        })
        .or_else(|| {
            search.strict_solid = false;
            dijkstra_path(&search)
        })
        .unwrap_or_else(|| vec![qs, qt]);
    let mut pts = vec![req.ps];
    pts.extend(path);
    pts.push(req.pt);
    simplify(&pts, req.s_side)
}

fn grow_bounds(mut model: LayoutModel, padding: f64) -> LayoutModel {
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    let mut expand = |x: f64, y: f64| {
        min_x = min(min_x, x);
        max_x = max(max_x, x);
        min_y = min(min_y, y);
        max_y = max(max_y, y);
    };
    for n in &model.nodes {
        expand(n.x - n.width / 2.0, n.y - n.height / 2.0);
        expand(n.x + n.width / 2.0, n.y + n.height / 2.0);
    }
    for e in &model.edges {
        for p in &e.points {
            expand(p.x, p.y);
        }
    }
    if !min_x.is_finite() {
        return model;
    }
    let dx = max(0.0, padding - min_x);
    let dy = max(0.0, padding - min_y);
    let width = max(model.width + dx, max_x + dx + padding);
    let height = max(model.height + dy, max_y + dy + padding);
    if dx == 0.0 && dy == 0.0 && width == model.width && height == model.height {
        return model;
    }
    for n in &mut model.nodes {
        n.x += dx;
        n.y += dy;
    }
    for e in &mut model.edges {
        for p in &mut e.points {
            p.x += dx;
            p.y += dy;
        }
    }
    model.width = width;
    model.height = height;
    model
}

struct ToRoute<'m> {
    spec: &'m AliasSpec,
    s_side: Side,
    ps: P,
    pt: P,
}

fn lane_order(items: &[ToRoute<'_>]) -> HashMap<String, usize> {
    let mut lanes = HashMap::new();
    let mut by_side: Groups<&ToRoute<'_>> = Groups::new();
    for item in items {
        by_side.push(
            format!("{}:{}", item.spec.source, side_name(item.s_side)),
            item,
        );
    }
    for list in &by_side.lists {
        let horiz = matches!(list[0].s_side, Side::Left | Side::Right);
        let ahead = |i: &ToRoute<'_>| {
            if horiz {
                i.pt.y < i.ps.y
            } else {
                i.pt.x < i.ps.x
            }
        };
        let axis_val = |i: &ToRoute<'_>| if horiz { i.ps.y } else { i.ps.x };
        let mut up: Vec<&ToRoute<'_>> = list.iter().copied().filter(|i| ahead(i)).collect();
        let mut down: Vec<&ToRoute<'_>> = list.iter().copied().filter(|i| !ahead(i)).collect();
        up.sort_by(|a, b| cmp_num(axis_val(a) - axis_val(b)));
        down.sort_by(|a, b| cmp_num(axis_val(b) - axis_val(a)));
        for (idx, item) in up.iter().enumerate() {
            lanes.insert(item.spec.id.clone(), idx);
        }
        for (idx, item) in down.iter().enumerate() {
            lanes.insert(item.spec.id.clone(), up.len() + idx);
        }
    }
    lanes
}

/// Routes every alias edge from its row's port to a port of its own on its target box, clear
/// of all boxes and never sharing a lane with a tree edge, then grows the drawing to hold the
/// routes. `None` when routing would take more than `max_work` (`Limits::max_layout_work`).
pub fn route_aliases(
    model: LayoutModel,
    specs: &[AliasSpec],
    padding: f64,
    max_work: f64,
) -> Option<LayoutModel> {
    if specs.is_empty() {
        return Some(model);
    }
    let work = Work::new(max_work);
    let rects: Vec<Rect> = model.nodes.iter().map(rect_of).collect();
    let alias_ids: HashSet<&str> = specs.iter().map(|s| s.id.as_str()).collect();
    let mut walls = Walls {
        solid: Vec::new(),
        alias: Vec::new(),
    };
    for e in &model.edges {
        if !alias_ids.contains(e.id.as_str()) {
            let pts: Vec<P> = e.points.iter().map(pt).collect();
            add_walls(&pts, &mut walls.solid);
        }
    }
    let mut nodes: HashMap<&str, &LayoutModelNode> = HashMap::new();
    for n in &model.nodes {
        nodes.insert(n.id.as_str(), n);
    }
    // `prepareSpecs`
    let mut prepared = Vec::new();
    for spec in specs {
        let (Some(_), Some(&t_node)) = (
            nodes.get(spec.source.as_str()),
            nodes.get(spec.target.as_str()),
        ) else {
            continue;
        };
        let s_node = nodes[spec.source.as_str()];
        let s_side = facing_side(spec, &model, &nodes);
        let ps = port_point(s_node, s_side, spec.source_offset);
        prepared.push(Prepared {
            id: spec.id.clone(),
            target: spec.target.clone(),
            target_side: spec.target_side,
            target_offset: spec.target_offset,
            spec,
            t_node,
            s_side,
            ps,
            source_cross: if horizontal(spec.target_side) {
                ps.x
            } else {
                ps.y
            },
        });
    }
    let offsets = assign_target_offsets(&prepared, &model, &alias_ids);
    let mut edge_at: HashMap<&str, usize> = HashMap::new();
    for (i, e) in model.edges.iter().enumerate() {
        edge_at.insert(e.id.as_str(), i);
    }
    let mut to_route = Vec::new();
    for item in &prepared {
        let spec = item.spec;
        let ptt = port_point(
            item.t_node,
            spec.target_side,
            offsets.get(&spec.id).copied().unwrap_or(spec.target_offset),
        );
        let placed = edge_at.get(spec.id.as_str()).map(|&i| &model.edges[i]);
        if is_valid_existing(placed, spec, (item.s_side, item.ps, ptt), &rects, &walls) {
            if let Some(placed) = placed {
                let pts: Vec<P> = placed.points.iter().map(pt).collect();
                add_walls(&pts, &mut walls.alias);
            }
            continue;
        }
        to_route.push(ToRoute {
            spec,
            s_side: item.s_side,
            ps: item.ps,
            pt: ptt,
        });
    }
    // `routePending`
    let lanes = lane_order(&to_route);
    let mut tgt_count: HashMap<String, usize> = HashMap::new();
    let mut routed: Vec<(String, Vec<RoutePoint>, (Side, Side))> = Vec::new();
    for item in &to_route {
        let key = format!("{}:{}", item.spec.target, side_name(item.spec.target_side));
        let s_lane = lanes.get(&item.spec.id).copied().unwrap_or(0);
        let t_lane = tgt_count.get(&key).copied().unwrap_or(0);
        tgt_count.insert(key, t_lane + 1);
        let points = route_one(&RouteReq {
            ps: item.ps,
            s_side: item.s_side,
            s_box: &item.spec.source,
            s_lane,
            pt: item.pt,
            t_side: item.spec.target_side,
            t_box: &item.spec.target,
            t_lane,
            rects: &rects,
            walls: &walls,
            work: &work,
        });
        if work.exhausted() {
            return None;
        }
        let pts: Vec<P> = points.iter().map(pt).collect();
        add_walls(&pts, &mut walls.alias);
        routed.push((
            item.spec.id.clone(),
            points,
            (item.s_side, item.spec.target_side),
        ));
    }
    drop(edge_at);
    drop(nodes);
    let mut model = model;
    for (id, points, ports) in routed {
        let edge = LayoutModelEdge {
            curve: None,
            radius: None,
            id: id.clone(),
            points,
            label: None,
            start_label: None,
            end_label: None,
            ports,
        };
        match model.edges.iter_mut().find(|e| e.id == id) {
            Some(e) => *e = edge,
            None => model.edges.push(edge),
        }
    }
    Some(grow_bounds(model, padding))
}
