// Ported from mermaid 12.3.0,
// `src/rendering-util/layout-algorithms/swimlanes/orthogonalRouter/router.ts`, with
// @mermaid-js/core 13.0.0-beta.5's changes (track coordinates kept clear of boxes).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! `routeEdgesOrthogonal`: routes each edge as an axis-aligned polyline between ports on the
//! node borders, then spreads edges that share a corridor onto tracks.

use std::collections::{HashMap, HashSet};

use crate::jsnum;

use super::lanes::LaneModel;
use super::phases::js_sort;
use super::{EPSILON as EPS, LNode, Layout, P, Side, is_diamond_shape, is_hexagon_shape};

const NODE_PADDING: f64 = 8.0;
const HORIZONTAL_PIPE_MARGIN: f64 = 15.0;
const VERTICAL_PIPE_MARGIN: f64 = 15.0;
const ROUTING_MARGIN: f64 = 25.0;
const ANCHOR_OFFSET: f64 = 20.0;
const TRACK_SPACING: f64 = 10.0;
const CROSSING_PENALTY: f64 = 1000.0;
const MIN_PORT_SPACING: f64 = 8.0;
const MAX_PORT_SPACING: f64 = 20.0;

/// A segment of a pipe in Phase 3: (edge, segment, track, from, to).
type ClusterEntry = (usize, usize, usize, f64, f64);

fn x_of(n: &LNode) -> f64 {
    n.x.unwrap_or(0.0)
}

fn y_of(n: &LNode) -> f64 {
    n.y.unwrap_or(0.0)
}

/// `chooseOrthogonalSide`.
fn choose_side(node: &LNode, target: P, fallback: Side) -> Side {
    let dx = target.x - x_of(node);
    let dy = target.y - y_of(node);
    let (adx, ady) = (dx.abs(), dy.abs());
    if adx < EPS && ady < EPS {
        return fallback;
    }
    if ady > EPS && ady * 3.0 >= adx {
        return if dy > 0.0 { Side::Bottom } else { Side::Top };
    }
    if adx > EPS {
        return if dx > 0.0 { Side::Right } else { Side::Left };
    }
    fallback
}

/// `drawnSize`: `metadata.drawnExtent`, which the engine's nodes never carry, else the box.
fn drawn_size(node: &LNode, fallback: f64) -> (f64, f64) {
    (
        node.width.unwrap_or(fallback),
        node.height.unwrap_or(fallback),
    )
}

/// `portForSide`.
fn port_for_side(node: &LNode, side: Side) -> P {
    let (w, h) = drawn_size(node, 10.0);
    let (cx, cy) = (x_of(node), y_of(node));
    match side {
        Side::Top => P::new(cx, cy - h / 2.0),
        Side::Bottom => P::new(cx, cy + h / 2.0),
        Side::Left => P::new(cx - w / 2.0, cy),
        Side::Right => P::new(cx + w / 2.0, cy),
    }
}

/// `Number.prototype.toFixed(1)` for the A* keys.
fn to_fixed1(v: f64) -> String {
    if !v.is_finite() {
        return jsnum::to_string(v);
    }
    if v.abs() >= 1e21 {
        return jsnum::to_string(v);
    }
    let a = v.abs();
    // Exact ties (quarters) round to the larger magnitude in JavaScript, to even in Rust.
    let q = a * 4.0;
    let body = if q.fract() == 0.0 && q % 2.0 == 1.0 {
        format!("{:.1}", (a * 10.0 + 0.5) / 10.0)
    } else {
        format!("{a:.1}")
    };
    if v < 0.0 { format!("-{body}") } else { body }
}

fn key(x: f64, y: f64) -> String {
    format!("{},{}", to_fixed1(x), to_fixed1(y))
}

#[derive(Debug, Clone, Copy)]
struct Obstacle {
    node: usize,
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
    visual_x_half_extent: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SegRef {
    edge: usize,
    seg: usize,
    from_to: (u64, u64),
}

impl SegRef {
    fn new(edge: usize, seg: usize, from: f64, to: f64) -> Self {
        Self {
            edge,
            seg,
            from_to: (from.to_bits(), to.to_bits()),
        }
    }
    fn from(&self) -> f64 {
        f64::from_bits(self.from_to.0)
    }
    fn to(&self) -> f64 {
        f64::from_bits(self.from_to.1)
    }
    fn same(&self, edge: usize, seg: usize) -> bool {
        self.edge == edge && self.seg == seg
    }
}

#[derive(Debug, Clone, Default)]
struct Track {
    index: usize,
    segments: Vec<SegRef>,
}

#[derive(Debug, Clone)]
struct Pipe {
    horizontal: bool,
    coord: f64,
    tracks: Vec<Track>,
}

#[derive(Debug, Clone, Copy)]
struct Routed {
    edge: usize,
    seg: usize,
    horizontal: bool,
    pipe: usize,
    track: usize,
    from: f64,
    to: f64,
}

fn overlap(a: (f64, f64), b: (f64, f64)) -> bool {
    a.0 < b.1 && b.0 < a.1
}

#[derive(Debug, Clone, Copy)]
struct SideInfo {
    src: usize,
    dst: usize,
    src_side: Side,
    dst_side: Side,
    abs_dx: f64,
    abs_dy: f64,
    dx_sign: f64,
    dy_sign: f64,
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

/// An insertion-ordered map, as JavaScript's `Map` iterates.
#[derive(Debug, Clone)]
struct OrderedMap<K, V> {
    keys: Vec<K>,
    values: Vec<V>,
    index: HashMap<K, usize>,
}

impl<K: std::hash::Hash + Eq + Clone, V> OrderedMap<K, V> {
    fn new() -> Self {
        Self {
            keys: Vec::new(),
            values: Vec::new(),
            index: HashMap::new(),
        }
    }
    fn entry(&mut self, k: K, default: impl FnOnce() -> V) -> &mut V {
        let i = match self.index.get(&k) {
            Some(&i) => i,
            None => {
                self.keys.push(k.clone());
                self.values.push(default());
                self.index.insert(k, self.keys.len() - 1);
                self.keys.len() - 1
            }
        };
        &mut self.values[i]
    }
    fn get(&self, k: &K) -> Option<&V> {
        self.index.get(k).map(|&i| &self.values[i])
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Role {
    Src,
    Dst,
}

struct Router {
    pipes: Vec<Pipe>,
    /// The pipes `getOrAddPipe` searches (the fast path's pipes are not among them).
    listed: Vec<usize>,
    segs: Vec<Routed>,
    edge_segs: Vec<Vec<usize>>,
}

impl Router {
    fn get_or_add_pipe(&mut self, horizontal: bool, coord: f64) -> usize {
        if let Some(&p) = self.listed.iter().find(|&&p| {
            self.pipes[p].horizontal == horizontal && (self.pipes[p].coord - coord).abs() < 1.0
        }) {
            return p;
        }
        self.pipes.push(Pipe {
            horizontal,
            coord,
            tracks: Vec::new(),
        });
        self.listed.push(self.pipes.len() - 1);
        self.pipes.len() - 1
    }

    fn crossing_penalty(&self, edge: usize, from: P, to: P) -> f64 {
        if self.segs.is_empty() {
            return 0.0;
        }
        let is_h = (from.y - to.y).abs() < EPS;
        let is_v = (from.x - to.x).abs() < EPS;
        let mut penalties = 0.0;
        if is_h {
            let y = from.y;
            let min_x = from.x.min(to.x) - EPS;
            let max_x = from.x.max(to.x) + EPS;
            if max_x <= min_x {
                return 0.0;
            }
            for s in &self.segs {
                if s.edge == edge || s.horizontal {
                    continue;
                }
                let c = self.pipes[s.pipe].coord;
                if c < min_x || c > max_x {
                    continue;
                }
                if s.from - EPS <= y && s.to + EPS >= y {
                    penalties += CROSSING_PENALTY;
                }
            }
        } else if is_v {
            let x = from.x;
            let min_y = from.y.min(to.y) - EPS;
            let max_y = from.y.max(to.y) + EPS;
            if max_y <= min_y {
                return 0.0;
            }
            for s in &self.segs {
                if s.edge == edge || !s.horizontal {
                    continue;
                }
                let c = self.pipes[s.pipe].coord;
                if c < min_y || c > max_y {
                    continue;
                }
                if s.from - EPS <= x && s.to + EPS >= x {
                    penalties += CROSSING_PENALTY;
                }
            }
        }
        penalties
    }

    fn track_segments(&mut self, pipe: usize, track: usize) -> &mut Vec<SegRef> {
        &mut self.pipes[pipe].tracks[track].segments
    }

    /// `trySwapSegmentsAcrossTracks`, with the two tracks as shared objects (they may be one).
    fn try_swap(&mut self, s1: usize, s2: usize) -> bool {
        let a = self.segs[s1];
        let b = self.segs[s2];
        let (t1, t2) = ((a.pipe, a.track), (b.pipe, b.track));
        let can1 = !self.pipes[t2.0].tracks[t2.1]
            .segments
            .iter()
            .any(|r| !r.same(b.edge, b.seg) && overlap((r.from(), r.to()), (a.from, a.to)));
        let can2 = !self.pipes[t1.0].tracks[t1.1]
            .segments
            .iter()
            .any(|r| !r.same(a.edge, a.seg) && overlap((r.from(), r.to()), (b.from, b.to)));
        if can1 && can2 {
            let i1 = self.pipes[t1.0].tracks[t1.1].index;
            let i2 = self.pipes[t2.0].tracks[t2.1].index;
            self.segs[s1].track = i2;
            self.segs[s2].track = i1;
            let v = self.track_segments(t1.0, t1.1);
            v.retain(|r| !r.same(a.edge, a.seg));
            v.push(SegRef::new(b.edge, b.seg, b.from, b.to));
            let v = self.track_segments(t2.0, t2.1);
            v.retain(|r| !r.same(b.edge, b.seg));
            v.push(SegRef::new(a.edge, a.seg, a.from, a.to));
            return true;
        }
        false
    }

    fn create_track(&mut self, pipe: usize) -> usize {
        let idx = self.pipes[pipe].tracks.len();
        self.pipes[pipe].tracks.push(Track {
            index: idx,
            segments: Vec::new(),
        });
        idx
    }

    fn move_to_track(&mut self, s: usize, track: usize) {
        let seg = self.segs[s];
        self.track_segments(seg.pipe, seg.track)
            .retain(|r| !r.same(seg.edge, seg.seg));
        self.segs[s].track = track;
        self.track_segments(seg.pipe, track)
            .push(SegRef::new(seg.edge, seg.seg, seg.from, seg.to));
    }

    fn move_chain_to_track(&mut self, s: usize, track: usize) {
        let seg = self.segs[s];
        let indices = self.edge_segs[seg.edge].clone();
        for idx in indices {
            if self.segs[idx].pipe == seg.pipe {
                self.move_to_track(idx, track);
            }
        }
    }

    fn adjacent(&self, s: usize) -> Vec<usize> {
        let indices = &self.edge_segs[self.segs[s].edge];
        let Some(pos) = indices.iter().position(|&i| i == s) else {
            // `indexOf` gives -1: the first segment is "next".
            return indices.first().copied().into_iter().collect();
        };
        let mut adj = Vec::new();
        if pos > 0 {
            adj.push(indices[pos - 1]);
        }
        if pos + 1 < indices.len() {
            adj.push(indices[pos + 1]);
        }
        adj
    }

    fn have_any_crossing(&self, a: usize, b: usize) -> bool {
        let (sa, sb) = (self.segs[a], self.segs[b]);
        if sa.horizontal == sb.horizontal {
            return false;
        }
        let (h, v) = if sa.horizontal { (sa, sb) } else { (sb, sa) };
        let vc = self.pipes[v.pipe].coord;
        let hc = self.pipes[h.pipe].coord;
        vc > h.from && vc < h.to && hc > v.from && hc < v.to
    }

    fn find_available_track(&self, pipe: usize, s: usize) -> Option<usize> {
        let seg = self.segs[s];
        self.pipes[pipe]
            .tracks
            .iter()
            .find(|t| {
                !t.segments.iter().any(|r| {
                    !r.same(seg.edge, seg.seg) && overlap((r.from(), r.to()), (seg.from, seg.to))
                })
            })
            .map(|t| t.index)
    }

    fn conflict(&self, s1: usize, s2: usize) -> bool {
        let (a, b) = (self.segs[s1], self.segs[s2]);
        if a.track == b.track {
            return overlap((a.from, a.to), (b.from, b.to));
        }
        let adj1 = self.adjacent(s1);
        let adj2 = self.adjacent(s2);
        adj1.iter()
            .any(|&x| adj2.iter().any(|&y| self.have_any_crossing(x, y)))
    }

    fn resolve_conflict(&mut self, s1: usize, s2: usize, chain: bool) {
        if self.try_swap(s1, s2) {
            return;
        }
        let pipe = self.segs[s1].pipe;
        let track = match self.find_available_track(pipe, s2) {
            Some(t) => t,
            None => self.create_track(pipe),
        };
        if chain {
            self.move_chain_to_track(s2, track);
        } else {
            self.move_to_track(s2, track);
        }
    }

    fn resolve_handle_conflicts(&mut self, handles: &[usize]) -> usize {
        let mut crossings = 0;
        for i in 0..handles.len() {
            for j in i + 1..handles.len() {
                let (h1, h2) = (handles[i], handles[j]);
                if self.segs[h1].pipe != self.segs[h2].pipe {
                    continue;
                }
                if self.conflict(h1, h2) {
                    crossings += 1;
                    self.resolve_conflict(h1, h2, true);
                }
            }
        }
        crossings
    }

    /// `getDestInfo`: (dest, deviation, delta).
    fn dest_info(&self, edge: usize) -> (f64, f64, f64) {
        let indices = &self.edge_segs[edge];
        if indices.is_empty() {
            return (0.0, 0.0, 0.0);
        }
        let base = self.pipes[self.segs[indices[0]].pipe].coord;
        let mut dest = base;
        for &idx in &indices[1..] {
            let s = self.segs[idx];
            if s.horizontal {
                dest = if (s.from - base).abs() > (s.to - base).abs() {
                    s.from
                } else {
                    s.to
                };
                break;
            }
        }
        (dest, (dest - base).abs(), dest - base)
    }
}

/// `routeEdgesOrthogonal`.
pub fn route_edges_orthogonal(layout: &mut Layout, direction: &str) {
    let by_id = layout.index();
    let nodes = std::mem::take(&mut layout.nodes);
    let is_lr = direction == "LR";

    // The routing view: every edge but the layout-only ones.
    let edges: Vec<usize> = (0..layout.edges.len())
        .filter(|&i| !layout.edges[i].is_layout_only)
        .collect();
    let ends: Vec<(Option<usize>, Option<usize>)> = edges
        .iter()
        .map(|&i| {
            let e = &layout.edges[i];
            (by_id.get(&e.start).copied(), by_id.get(&e.end).copied())
        })
        .collect();
    let has_ends = |k: usize| {
        !layout.edges[edges[k]].start.is_empty() && !layout.edges[edges[k]].end.is_empty()
    };
    let is_self = |k: usize| layout.edges[edges[k]].start == layout.edges[edges[k]].end;

    // Lanes: every descendant of a top-level group.
    let lane_model = LaneModel::build(&nodes);
    let mut children: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, n) in nodes.iter().enumerate() {
        if let Some(p) = &n.parent_id {
            children.entry(p.as_str()).or_default().push(i);
        }
    }
    let mut lane_by_node: HashMap<&str, &str> = HashMap::new();
    for g in nodes.iter().filter(|n| lane_model.is_lane(&n.id)) {
        let mut stack = vec![g];
        let mut seen: HashSet<*const LNode> = HashSet::new();
        while let Some(n) = stack.pop() {
            if !seen.insert(n as *const LNode) {
                continue;
            }
            lane_by_node.insert(&n.id, &g.id);
            if let Some(c) = children.get(n.id.as_str()) {
                for &ci in c.iter().rev() {
                    stack.push(&nodes[ci]);
                }
            }
        }
    }

    let obstacles: Vec<Obstacle> = nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| !n.is_group && !n.is_edge_label)
        .map(|(i, n)| {
            let w = n.width.unwrap_or(10.0);
            let h = n.height.unwrap_or(10.0);
            let (x, y) = (x_of(n), y_of(n));
            Obstacle {
                node: i,
                min_x: x - w / 2.0 - NODE_PADDING,
                max_x: x + w / 2.0 + NODE_PADDING,
                min_y: y - h / 2.0 - NODE_PADDING,
                max_y: y + h / 2.0 + NODE_PADDING,
                visual_x_half_extent: if is_lr {
                    h / 2.0 + NODE_PADDING
                } else {
                    w / 2.0 + NODE_PADDING
                },
            }
        })
        .collect();
    // Obstacles exclude endpoints by id, as upstream compares `obs.nodeId`.
    let obstacle_id = |o: &Obstacle| nodes[o.node].id.as_str();

    let mut r = Router {
        pipes: Vec::new(),
        listed: Vec::new(),
        segs: Vec::new(),
        edge_segs: vec![Vec::new(); edges.len()],
    };
    let mut points: Vec<Option<Vec<P>>> = vec![None; edges.len()];
    let mut straight: HashSet<usize> = HashSet::new();

    // Phase 1 order: cross-lane edges first, then shorter ones.
    let mut order: Vec<(usize, i32, f64, f64)> = (0..edges.len())
        .map(|k| {
            let e = &layout.edges[edges[k]];
            if !has_ends(k) {
                return (k, 0, 0.0, 0.0);
            }
            let sl = lane_by_node.get(e.start.as_str());
            let dl = lane_by_node.get(e.end.as_str());
            let cross = i32::from(matches!((sl, dl), (Some(a), Some(b)) if a != b));
            let (dx, dy) = match ends[k] {
                (Some(s), Some(d)) => (
                    (x_of(&nodes[d]) - x_of(&nodes[s])).abs(),
                    (y_of(&nodes[d]) - y_of(&nodes[s])).abs(),
                ),
                _ => (0.0, 0.0),
            };
            (k, cross, dx, dy)
        })
        .collect();
    js_sort(&mut order, |a, b| {
        if a.1 != b.1 {
            return b.1.cmp(&a.1);
        }
        let (ad, bd) = (a.2 + a.3, b.2 + b.3);
        if (ad - bd).abs() > 1.0 {
            return jsnum::cmp(ad - bd);
        }
        a.0.cmp(&b.0)
    });

    let is_segment_blocked = |p1: P, p2: P, ex_start: &str, ex_end: &str| -> bool {
        let (smin_x, smax_x) = (p1.x.min(p2.x), p1.x.max(p2.x));
        let (smin_y, smax_y) = (p1.y.min(p2.y), p1.y.max(p2.y));
        obstacles.iter().any(|o| {
            let id = obstacle_id(o);
            if !ex_start.is_empty() && id == ex_start || !ex_end.is_empty() && id == ex_end {
                return false;
            }
            if (p1.x - p2.x).abs() > EPS {
                o.min_y < p1.y && o.max_y > p1.y && o.max_x > smin_x && o.min_x < smax_x
            } else {
                o.min_x < p1.x && o.max_x > p1.x && o.max_y > smin_y && o.min_y < smax_y
            }
        })
    };

    // Step 6: port pre-assignment.
    let mut incident: HashMap<&str, usize> = HashMap::new();
    for k in 0..edges.len() {
        if !has_ends(k) || is_self(k) {
            continue;
        }
        let e = &layout.edges[edges[k]];
        *incident.entry(e.start.as_str()).or_default() += 1;
        *incident.entry(e.end.as_str()).or_default() += 1;
    }

    // 6.1: initial sides, in edge order.
    let mut side_info: OrderedMap<usize, SideInfo> = OrderedMap::new();
    for k in 0..edges.len() {
        if !has_ends(k) || is_self(k) {
            continue;
        }
        let (Some(s), Some(d)) = ends[k] else {
            continue;
        };
        let (src, dst) = (&nodes[s], &nodes[d]);
        let dx = x_of(dst) - x_of(src);
        let dy = y_of(dst) - y_of(src);
        side_info.entry(k, || SideInfo {
            src: s,
            dst: d,
            src_side: choose_side(src, P::new(x_of(dst), y_of(dst)), Side::Bottom),
            dst_side: choose_side(dst, P::new(x_of(src), y_of(src)), Side::Bottom),
            abs_dx: dx.abs(),
            abs_dy: dy.abs(),
            dx_sign: sign(dx),
            dy_sign: sign(dy),
        });
    }
    let node_key = |i: usize| nodes[i].id.as_str();

    // 6.2: sibling side-splitting.
    let strength = |i: &SideInfo| -> f64 {
        if i.src_side.is_horizontal() {
            if i.abs_dx == 0.0 {
                f64::INFINITY
            } else {
                i.abs_dy / i.abs_dx
            }
        } else if i.abs_dy == 0.0 {
            f64::INFINITY
        } else {
            i.abs_dx / i.abs_dy
        }
    };
    let secondary_sides = |i: &SideInfo| -> Vec<Side> {
        if i.src_side.is_horizontal() {
            if i.dx_sign == 0.0 {
                return vec![Side::Right, Side::Left];
            }
            return vec![if i.dx_sign > 0.0 {
                Side::Right
            } else {
                Side::Left
            }];
        }
        if i.dy_sign == 0.0 {
            return vec![Side::Bottom, Side::Top];
        }
        vec![if i.dy_sign > 0.0 {
            Side::Bottom
        } else {
            Side::Top
        }]
    };
    let mut groups: OrderedMap<(String, Side), Vec<usize>> = OrderedMap::new();
    for (pos, info) in side_info.values.iter().enumerate() {
        groups
            .entry((node_key(info.src).to_owned(), info.src_side), Vec::new)
            .push(pos);
    }
    let mut load: HashMap<(String, Side), i64> = HashMap::new();
    let get_load = |load: &HashMap<(String, Side), i64>, n: usize, s: Side| {
        load.get(&(node_key(n).to_owned(), s)).copied().unwrap_or(0)
    };
    for info in &side_info.values {
        *load
            .entry((node_key(info.src).to_owned(), info.src_side))
            .or_default() += 1;
        *load
            .entry((node_key(info.dst).to_owned(), info.dst_side))
            .or_default() += 1;
    }
    for gi in 0..groups.values.len() {
        let mut group = groups.values[gi].clone();
        if group.len() < 2 {
            continue;
        }
        let snapshot: Vec<(f64, usize)> = group
            .iter()
            .map(|&p| (strength(&side_info.values[p]), side_info.keys[p]))
            .collect();
        let pos_of: HashMap<usize, usize> =
            group.iter().enumerate().map(|(j, &p)| (p, j)).collect();
        js_sort(&mut group, |&a, &b| {
            let (sa, ea) = snapshot[pos_of[&a]];
            let (sb, eb) = snapshot[pos_of[&b]];
            // `Infinity - Infinity` is NaN, which is not above the tolerance.
            if (sa - sb).abs() > 1e-9 {
                return jsnum::cmp(sb - sa);
            }
            ea.cmp(&eb)
        });
        for &p in &group[1..] {
            let info = side_info.values[p];
            let primary = get_load(&load, info.src, info.src_side);
            let sides = secondary_sides(&info);
            let mut secondary = sides[0];
            for &s in &sides[1..] {
                if get_load(&load, info.src, s) < get_load(&load, info.src, secondary) {
                    secondary = s;
                }
            }
            let sec_load = get_load(&load, info.src, secondary);
            if sec_load >= primary {
                continue;
            }
            load.insert((node_key(info.src).to_owned(), info.src_side), primary - 1);
            load.insert((node_key(info.src).to_owned(), secondary), sec_load + 1);
            side_info.values[p].src_side = secondary;
        }
    }

    // 6.2b: bimodal in/out de-collision for diamonds.
    let is_diamond = |n: usize| is_diamond_shape(&nodes[n].shape);
    let mut in_sides: HashMap<String, HashSet<Side>> = HashMap::new();
    for info in &side_info.values {
        in_sides
            .entry(node_key(info.dst).to_owned())
            .or_default()
            .insert(info.dst_side);
    }
    for p in 0..side_info.values.len() {
        let info = side_info.values[p];
        if !is_diamond(info.src) {
            continue;
        }
        let Some(ins) = in_sides.get(node_key(info.src)) else {
            continue;
        };
        if !ins.contains(&info.src_side) {
            continue;
        }
        let secondary = secondary_sides(&info)[0];
        if ins.contains(&secondary) || get_load(&load, info.src, secondary) > 0 {
            continue;
        }
        let primary = get_load(&load, info.src, info.src_side);
        load.insert(
            (node_key(info.src).to_owned(), info.src_side),
            (primary - 1).max(0),
        );
        load.insert((node_key(info.src).to_owned(), secondary), 1);
        side_info.values[p].src_side = secondary;
    }

    // 6.2c: keep an in-edge off the face an out-edge leaves (hexagons).
    let has_vertex_faces = |n: usize| is_hexagon_shape(&nodes[n].shape);
    let mut out_sides: HashMap<String, HashSet<Side>> = HashMap::new();
    for info in &side_info.values {
        out_sides
            .entry(node_key(info.src).to_owned())
            .or_default()
            .insert(info.src_side);
    }
    for p in 0..side_info.values.len() {
        let info = side_info.values[p];
        if !has_vertex_faces(info.dst) {
            continue;
        }
        let Some(outs) = out_sides.get(node_key(info.dst)) else {
            continue;
        };
        if !outs.contains(&info.dst_side) {
            continue;
        }
        let secondary = if info.dst_side.is_horizontal() {
            if info.dx_sign >= 0.0 {
                Side::Left
            } else {
                Side::Right
            }
        } else if info.dy_sign >= 0.0 {
            Side::Top
        } else {
            Side::Bottom
        };
        if outs.contains(&secondary) || get_load(&load, info.dst, secondary) > 0 {
            continue;
        }
        let primary = get_load(&load, info.dst, info.dst_side);
        load.insert(
            (node_key(info.dst).to_owned(), info.dst_side),
            (primary - 1).max(0),
        );
        load.insert((node_key(info.dst).to_owned(), secondary), 1);
        side_info.values[p].dst_side = secondary;
        let facing = if info.dy_sign >= 0.0 {
            Side::Bottom
        } else {
            Side::Top
        };
        let src_in = in_sides.get(node_key(info.src));
        if secondary.is_horizontal()
            && src_in.is_some_and(|s| s.contains(&info.src_side))
            && !src_in.is_some_and(|s| s.contains(&facing))
            && get_load(&load, info.src, facing) == 0
        {
            let sl = get_load(&load, info.src, info.src_side);
            load.insert(
                (node_key(info.src).to_owned(), info.src_side),
                (sl - 1).max(0),
            );
            load.insert((node_key(info.src).to_owned(), facing), 1);
            side_info.values[p].src_side = facing;
        }
    }

    // 6.3: port groups.
    let mut port_groups: OrderedMap<(String, Side, Role), Vec<(usize, f64)>> = OrderedMap::new();
    for p in 0..side_info.values.len() {
        let k = side_info.keys[p];
        let info = side_info.values[p];
        let (src, dst) = (&nodes[info.src], &nodes[info.dst]);
        let dc = if info.src_side.is_horizontal() {
            x_of(dst)
        } else {
            y_of(dst)
        };
        port_groups
            .entry((src.id.clone(), info.src_side, Role::Src), Vec::new)
            .push((k, dc));
        let sc = if info.dst_side.is_horizontal() {
            x_of(src)
        } else {
            y_of(src)
        };
        port_groups
            .entry((dst.id.clone(), info.dst_side, Role::Dst), Vec::new)
            .push((k, sc));
    }
    let mut port_offsets: HashMap<(usize, Role), f64> = HashMap::new();
    for gi in 0..port_groups.values.len() {
        if port_groups.values[gi].len() < 2 {
            continue;
        }
        js_sort(&mut port_groups.values[gi], |a, b| jsnum::cmp(a.1 - b.1));
        let (node_id, side, role) = port_groups.keys[gi].clone();
        let Some(&ni) = by_id.get(&node_id) else {
            continue;
        };
        let node = &nodes[ni];
        let (w, h) = drawn_size(node, 10.0);
        let side_length = if side.is_horizontal() { w } else { h };
        let effective = if is_diamond(ni) {
            side_length * 0.3
        } else {
            side_length
        };
        let group = &port_groups.values[gi];
        let n = group.len() as f64;
        let spacing = jsnum::min(
            jsnum::min(MAX_PORT_SPACING, effective / (n - 1.0)),
            jsnum::max(MIN_PORT_SPACING, effective / (n + 1.0)),
        );
        let start = -(spacing * (n - 1.0)) / 2.0;
        for (j, &(k, _)) in group.iter().enumerate() {
            port_offsets.insert((k, role), start + j as f64 * spacing);
        }
    }
    let face_count = |id: &str, side: Side, role: Role| {
        port_groups
            .get(&(id.to_owned(), side, role))
            .map_or(0, Vec::len)
    };
    let face_has_label = |id: &str, side: Side| {
        [Role::Src, Role::Dst].iter().any(|&role| {
            port_groups
                .get(&(id.to_owned(), side, role))
                .is_some_and(|g| {
                    g.iter()
                        .any(|&(k, _)| layout.edges[edges[k]].label_node_id.is_some())
                })
        })
    };
    let side_pos: HashMap<usize, usize> = side_info
        .keys
        .iter()
        .enumerate()
        .map(|(p, &k)| (k, p))
        .collect();
    let ports_for_edge = |k: usize, src: &LNode, dst: &LNode| -> (P, P, Side, Side) {
        let info = side_pos.get(&k).map(|&p| side_info.values[p]);
        let st = P::new(x_of(dst), y_of(dst));
        let dt = P::new(x_of(src), y_of(src));
        let ss = info.map_or_else(|| choose_side(src, st, Side::Bottom), |i| i.src_side);
        let ds = info.map_or_else(|| choose_side(dst, dt, Side::Bottom), |i| i.dst_side);
        let mut sp = match info {
            Some(i) => port_for_side(src, i.src_side),
            None => port_for_side(src, choose_side(src, st, Side::Bottom)),
        };
        let mut dp = match info {
            Some(i) => port_for_side(dst, i.dst_side),
            None => port_for_side(dst, choose_side(dst, dt, Side::Top)),
        };
        let apply = |p: P, side: Side, off: f64| {
            if side.is_horizontal() {
                P::new(p.x + off, p.y)
            } else {
                P::new(p.x, p.y + off)
            }
        };
        if let Some(&o) = port_offsets.get(&(k, Role::Src)) {
            sp = apply(sp, ss, o);
        }
        if let Some(&o) = port_offsets.get(&(k, Role::Dst)) {
            dp = apply(dp, ds, o);
        }
        (sp, dp, ss, ds)
    };

    for &(k, ..) in &order {
        if !has_ends(k) || is_self(k) {
            continue;
        }
        let (Some(si), Some(di)) = ends[k] else {
            continue;
        };
        let (src, dst) = (&nodes[si], &nodes[di]);
        let e_start = layout.edges[edges[k]].start.as_str();
        let e_end = layout.edges[edges[k]].end.as_str();
        let (p_src_port, p_dst_port, src_side, dst_side) = ports_for_edge(k, src, dst);
        let mut src_anchor = p_src_port;
        let mut dst_anchor = p_dst_port;
        let src_vertical = src_side.is_horizontal();
        let dst_vertical = dst_side.is_horizontal();
        if src_vertical {
            src_anchor.y = if p_src_port.y > y_of(src) {
                p_src_port.y + ANCHOR_OFFSET
            } else {
                p_src_port.y - ANCHOR_OFFSET
            };
        } else {
            src_anchor.x = if p_src_port.x > x_of(src) {
                p_src_port.x + ANCHOR_OFFSET
            } else {
                p_src_port.x - ANCHOR_OFFSET
            };
        }
        if dst_vertical {
            dst_anchor.y = if p_dst_port.y > y_of(dst) {
                p_dst_port.y + ANCHOR_OFFSET
            } else {
                p_dst_port.y - ANCHOR_OFFSET
            };
        } else {
            dst_anchor.x = if p_dst_port.x > x_of(dst) {
                p_dst_port.x + ANCHOR_OFFSET
            } else {
                p_dst_port.x - ANCHOR_OFFSET
            };
        }

        let in_obstacle = |pt: P| -> Option<Obstacle> {
            obstacles
                .iter()
                .find(|o| {
                    let id = obstacle_id(o);
                    id != e_start
                        && id != e_end
                        && pt.x > o.min_x
                        && pt.x < o.max_x
                        && pt.y > o.min_y
                        && pt.y < o.max_y
                })
                .copied()
        };
        // `obstacleDetour`: (x, y, leavesPositiveSide).
        let detour = |port: P,
                      node: &LNode,
                      opposite: &LNode,
                      o: &Obstacle,
                      vertical: bool|
         -> (f64, f64, bool) {
            if vertical {
                let pos = port.y > y_of(node);
                let right = x_of(opposite) >= port.x;
                (
                    if right {
                        o.max_x + HORIZONTAL_PIPE_MARGIN
                    } else {
                        o.min_x - HORIZONTAL_PIPE_MARGIN
                    },
                    if pos {
                        o.max_y + VERTICAL_PIPE_MARGIN
                    } else {
                        o.min_y - VERTICAL_PIPE_MARGIN
                    },
                    pos,
                )
            } else {
                let pos = port.x > x_of(node);
                let down = y_of(opposite) >= port.y;
                (
                    if pos {
                        o.max_x + HORIZONTAL_PIPE_MARGIN
                    } else {
                        o.min_x - HORIZONTAL_PIPE_MARGIN
                    },
                    if down {
                        o.max_y + VERTICAL_PIPE_MARGIN
                    } else {
                        o.min_y - VERTICAL_PIPE_MARGIN
                    },
                    pos,
                )
            }
        };

        let mut src_way: Vec<P> = Vec::new();
        if let Some(o) = in_obstacle(src_anchor) {
            if src_vertical {
                let (dx, dy, pos) = detour(p_src_port, src, dst, &o, true);
                src_anchor = P::new(dx, dy);
                let gap_y = if pos {
                    (o.min_y - 2.0).min(p_src_port.y + ANCHOR_OFFSET)
                } else {
                    (o.max_y + 2.0).max(p_src_port.y - ANCHOR_OFFSET)
                };
                src_way = vec![
                    P::new(p_src_port.x, gap_y),
                    P::new(dx, gap_y),
                    P::new(dx, dy),
                ];
            } else {
                let (dx, dy, pos) = detour(p_src_port, src, dst, &o, false);
                let gap_x = if pos {
                    (o.min_x - 2.0).min(p_src_port.x + ANCHOR_OFFSET)
                } else {
                    (o.max_x + 2.0).max(p_src_port.x - ANCHOR_OFFSET)
                };
                src_anchor = P::new(dx, dy);
                src_way = vec![
                    P::new(gap_x, p_src_port.y),
                    P::new(gap_x, dy),
                    P::new(dx, dy),
                ];
            }
        }
        let mut dst_way: Vec<P> = Vec::new();
        if let Some(o) = in_obstacle(dst_anchor) {
            if dst_vertical {
                let (dx, dy, _) = detour(p_dst_port, dst, src, &o, true);
                dst_anchor = P::new(dx, dy);
                dst_way = vec![P::new(dx, dy), P::new(p_dst_port.x, dy)];
            } else {
                let (dx, dy, _) = detour(p_dst_port, dst, src, &o, false);
                dst_anchor = P::new(dx, dy);
                dst_way = vec![P::new(dx, dy), P::new(dx, p_dst_port.y)];
            }
        }

        // The centered straight-line fast path.
        if src_way.is_empty() && dst_way.is_empty() {
            let same_x = (src_anchor.x - dst_anchor.x).abs() < HORIZONTAL_PIPE_MARGIN;
            let same_y = (src_anchor.y - dst_anchor.y).abs() < HORIZONTAL_PIPE_MARGIN;
            let has_offset = port_offsets.contains_key(&(k, Role::Src))
                || port_offsets.contains_key(&(k, Role::Dst));
            let src_face =
                face_count(e_start, src_side, Role::Src) + face_count(e_start, src_side, Role::Dst);
            let dst_face =
                face_count(e_end, dst_side, Role::Src) + face_count(e_end, dst_side, Role::Dst);
            let contested = src_face > 1 || dst_face > 1;
            let src_inc = incident.get(e_start).copied().unwrap_or(0);
            let dst_inc = incident.get(e_end).copied().unwrap_or(0);
            let contested_label =
                (src_face > 1 && !e_start.is_empty() && face_has_label(e_start, src_side))
                    || (dst_face > 1 && !e_end.is_empty() && face_has_label(e_end, dst_side));
            let simple = contested
                && !contested_label
                && (src_face <= 1 || src_inc <= 2)
                && (dst_face <= 1 || dst_inc <= 2);
            if (same_x || same_y)
                && !has_offset
                && (!contested || simple)
                && !is_segment_blocked(p_src_port, p_dst_port, e_start, e_end)
            {
                points[k] = Some(vec![p_src_port, src_anchor, dst_anchor, p_dst_port]);
                straight.insert(k);
                let horizontal = same_y;
                let coord = if same_y { p_src_port.y } else { p_src_port.x };
                let from = if same_y {
                    p_src_port.x.min(p_dst_port.x)
                } else {
                    p_src_port.y.min(p_dst_port.y)
                };
                let to = if same_y {
                    p_src_port.x.max(p_dst_port.x)
                } else {
                    p_src_port.y.max(p_dst_port.y)
                };
                r.pipes.push(Pipe {
                    horizontal,
                    coord,
                    tracks: Vec::new(),
                });
                let pipe = r.pipes.len() - 1;
                r.segs.push(Routed {
                    edge: k,
                    seg: 0,
                    horizontal,
                    pipe,
                    track: 0,
                    from,
                    to,
                });
                continue;
            }
        }

        let sp = r.get_or_add_pipe(false, src_anchor.x);
        src_anchor.x = r.pipes[sp].coord;
        let dp = r.get_or_add_pipe(false, dst_anchor.x);
        dst_anchor.x = r.pipes[dp].coord;

        let mut bb_min_x = jsnum::min(src_anchor.x, dst_anchor.x) - 50.0;
        let mut bb_max_x = jsnum::max(src_anchor.x, dst_anchor.x) + 50.0;
        let mut bb_min_y = jsnum::min(src_anchor.y, dst_anchor.y) - 50.0;
        let mut bb_max_y = jsnum::max(src_anchor.y, dst_anchor.y) + 50.0;
        for o in &obstacles {
            let (pmin_x, pmax_x) = (
                src_anchor.x.min(dst_anchor.x),
                src_anchor.x.max(dst_anchor.x),
            );
            let (pmin_y, pmax_y) = (
                src_anchor.y.min(dst_anchor.y),
                src_anchor.y.max(dst_anchor.y),
            );
            if o.min_x < pmax_x && o.max_x > pmin_x && o.min_y < pmax_y && o.max_y > pmin_y {
                bb_min_x = jsnum::min(bb_min_x, o.min_x - ROUTING_MARGIN);
                bb_max_x = jsnum::max(bb_max_x, o.max_x + ROUTING_MARGIN);
                bb_min_y = jsnum::min(bb_min_y, o.min_y - ROUTING_MARGIN);
                bb_max_y = jsnum::max(bb_max_y, o.max_y + ROUTING_MARGIN);
            }
        }
        for o in &obstacles {
            if o.max_x < bb_min_x || o.min_x > bb_max_x || o.max_y < bb_min_y || o.min_y > bb_max_y
            {
                continue;
            }
            r.get_or_add_pipe(true, o.min_y - HORIZONTAL_PIPE_MARGIN);
            r.get_or_add_pipe(true, o.max_y + HORIZONTAL_PIPE_MARGIN);
            r.get_or_add_pipe(false, o.min_x - VERTICAL_PIPE_MARGIN);
            r.get_or_add_pipe(false, o.max_x + VERTICAL_PIPE_MARGIN);
        }
        r.get_or_add_pipe(true, src_anchor.y);
        r.get_or_add_pipe(true, dst_anchor.y);

        let blocked = |a: P, b: P| is_segment_blocked(a, b, e_start, e_end);
        let mut found: Vec<P> = Vec::new();
        let corner_hv = P::new(dst_anchor.x, src_anchor.y);
        let hv_blocked = blocked(src_anchor, corner_hv) || blocked(corner_hv, dst_anchor);
        let corner_vh = P::new(src_anchor.x, dst_anchor.y);
        let vh_blocked = blocked(src_anchor, corner_vh) || blocked(corner_vh, dst_anchor);
        if !hv_blocked {
            if (src_anchor.y - dst_anchor.y).abs() < EPS
                || (src_anchor.x - dst_anchor.x).abs() < EPS
            {
                found = vec![src_anchor, dst_anchor];
            } else {
                found = vec![src_anchor, corner_hv, dst_anchor];
            }
        } else if !vh_blocked {
            if (src_anchor.x - dst_anchor.x).abs() < EPS {
                found = vec![src_anchor, dst_anchor];
            } else {
                found = vec![src_anchor, corner_vh, dst_anchor];
            }
        }

        if found.is_empty() {
            found = astar(
                &r,
                &obstacles,
                &nodes,
                k,
                src_anchor,
                dst_anchor,
                e_start,
                e_end,
                (bb_min_x, bb_max_x, bb_min_y, bb_max_y),
            );
        }
        if found.is_empty() {
            found = vec![src_anchor, P::new(src_anchor.x, dst_anchor.y), dst_anchor];
        }

        if found.len() > 4 {
            found = simplify_detour(found, &obstacles, is_lr, &blocked);
        }

        let mut full: Vec<P> = Vec::with_capacity(found.len() + 6);
        full.push(p_src_port);
        full.extend_from_slice(&src_way);
        full.extend_from_slice(&found);
        full.extend(dst_way.iter().rev());
        full.push(p_dst_port);

        if full.len() >= 3 {
            let n = full.len();
            let (a, b, c) = (full[n - 3], full[n - 2], full[n - 1]);
            let is_h = (a.y - b.y).abs() < EPS && (b.y - c.y).abs() < EPS;
            let is_v = (a.x - b.x).abs() < EPS && (b.x - c.x).abs() < EPS;
            if is_h {
                let (sab, sac) = (sign(b.x - a.x), sign(c.x - a.x));
                if sab != 0.0 && sab == sac && (b.x - a.x).abs() > (c.x - a.x).abs() {
                    full.remove(n - 2);
                }
            } else if is_v {
                let (sab, sac) = (sign(b.y - a.y), sign(c.y - a.y));
                if sab != 0.0 && sab == sac && (b.y - a.y).abs() > (c.y - a.y).abs() {
                    full.remove(n - 2);
                }
            }
        }

        let mut simplified: Vec<P> = vec![full[0]];
        for m in 1..full.len() - 1 {
            if m == 1 {
                simplified.push(full[m]);
                continue;
            }
            let prev = *simplified.last().unwrap_or(&full[0]);
            let (curr, next) = (full[m], full[m + 1]);
            if (prev.y - curr.y).abs() < EPS && (curr.y - next.y).abs() < EPS {
                if (curr.x > prev.x) != (next.x > curr.x) {
                    simplified.push(curr);
                }
                continue;
            }
            if (prev.x - curr.x).abs() < EPS && (curr.x - next.x).abs() < EPS {
                if (curr.y > prev.y) != (next.y > curr.y) {
                    simplified.push(curr);
                }
                continue;
            }
            simplified.push(curr);
        }
        simplified.push(full[full.len() - 1]);

        for m in 0..simplified.len() - 1 {
            let (p1, p2) = (simplified[m], simplified[m + 1]);
            // Not below EPS, NaN included.
            let horizontal =
                (p1.x - p2.x).abs().partial_cmp(&EPS) != Some(std::cmp::Ordering::Less);
            let coord = if horizontal { p1.y } else { p1.x };
            let (from, to) = if horizontal {
                (jsnum::min(p1.x, p2.x), jsnum::max(p1.x, p2.x))
            } else {
                (jsnum::min(p1.y, p2.y), jsnum::max(p1.y, p2.y))
            };
            let pipe = r.get_or_add_pipe(horizontal, coord);
            r.segs.push(Routed {
                edge: k,
                seg: m,
                horizontal,
                pipe,
                track: 0,
                from,
                to,
            });
            let idx = r.segs.len() - 1;
            r.edge_segs[k].push(idx);
            if r.pipes[pipe].tracks.is_empty() {
                r.pipes[pipe].tracks.push(Track {
                    index: 0,
                    segments: Vec::new(),
                });
            }
            r.pipes[pipe].tracks[0]
                .segments
                .push(SegRef::new(k, m, from, to));
        }
    }

    // Phase 2: crossing reduction.
    let edge_distance = |k: usize| -> f64 {
        if !has_ends(k) {
            return 0.0;
        }
        match ends[k] {
            (Some(s), Some(d)) => {
                (x_of(&nodes[d]) - x_of(&nodes[s])).abs()
                    + (y_of(&nodes[d]) - y_of(&nodes[s])).abs()
            }
            _ => 0.0,
        }
    };
    for _ in 0..10 {
        let mut changed = 0;
        // Source handles.
        let mut by_source: OrderedMap<String, Vec<usize>> = OrderedMap::new();
        for k in 0..edges.len() {
            let e = &layout.edges[edges[k]];
            if r.edge_segs[k].is_empty() || e.start.is_empty() {
                continue;
            }
            by_source.entry(e.start.clone(), Vec::new).push(k);
        }
        for gi in 0..by_source.values.len() {
            let mut grp = by_source.values[gi].clone();
            js_sort(&mut grp, |&a, &b| {
                let ia = r.dest_info(a);
                let ib = r.dest_info(b);
                if (ia.1 - ib.1).abs() > 1.0 {
                    return jsnum::cmp(ia.1 - ib.1);
                }
                if (ia.0 - ib.0).abs() > 1.0 {
                    return jsnum::cmp(ia.0 - ib.0);
                }
                let (da, db) = (edge_distance(a), edge_distance(b));
                if (da - db).abs() > 1.0 {
                    return jsnum::cmp(db - da);
                }
                let (la, lb) = (r.edge_segs[a].len(), r.edge_segs[b].len());
                if la != lb {
                    return la.cmp(&lb);
                }
                if la == 1 {
                    let sa = r.segs[r.edge_segs[a][0]];
                    let sb = r.segs[r.edge_segs[b][0]];
                    let (da, db) = ((sa.to - sa.from).abs(), (sb.to - sb.from).abs());
                    if (da - db).abs() > 1.0 {
                        return jsnum::cmp(da - db);
                    }
                }
                std::cmp::Ordering::Equal
            });
            let handles: Vec<usize> = grp.iter().map(|&k| r.edge_segs[k][0]).collect();
            changed += r.resolve_handle_conflicts(&handles);
        }
        // Target handles.
        let mut by_target: OrderedMap<String, Vec<usize>> = OrderedMap::new();
        for k in 0..edges.len() {
            let e = &layout.edges[edges[k]];
            if r.edge_segs[k].is_empty() || e.end.is_empty() {
                continue;
            }
            by_target.entry(e.end.clone(), Vec::new).push(k);
        }
        for gi in 0..by_target.values.len() {
            let mut grp = by_target.values[gi].clone();
            let dist = |k: usize| {
                let idx = &r.edge_segs[k];
                if idx.len() < 2 {
                    return 0.0;
                }
                let prev = r.segs[idx[idx.len() - 2]];
                (prev.to - prev.from).abs()
            };
            js_sort(&mut grp, |&a, &b| {
                let (sa, sb) = (dist(a), dist(b));
                if (sa - sb).abs() > 0.1 {
                    return jsnum::cmp(sa - sb);
                }
                a.cmp(&b)
            });
            let handles: Vec<usize> = grp
                .iter()
                .map(|&k| *r.edge_segs[k].last().unwrap_or(&0))
                .collect();
            changed += r.resolve_handle_conflicts(&handles);
        }
        // Pipes.
        for li in 0..r.listed.len() {
            let pipe = r.listed[li];
            let mut pipe_segs: Vec<usize> = Vec::new();
            for t in &r.pipes[pipe].tracks {
                for rf in &t.segments {
                    if let Some(&idx) = r.edge_segs[rf.edge]
                        .iter()
                        .find(|&&ix| r.segs[ix].seg == rf.seg)
                    {
                        pipe_segs.push(idx);
                    }
                }
            }
            js_sort(&mut pipe_segs, |&a, &b| {
                let (sa, sb) = (r.segs[a], r.segs[b]);
                sa.edge.cmp(&sb.edge).then(sa.seg.cmp(&sb.seg))
            });
            for i in 0..pipe_segs.len() {
                for j in i + 1..pipe_segs.len() {
                    if r.conflict(pipe_segs[i], pipe_segs[j]) {
                        changed += 1;
                        r.resolve_conflict(pipe_segs[i], pipe_segs[j], false);
                    }
                }
            }
        }
        if changed == 0 {
            break;
        }
    }

    // Phase 3: track coordinates.
    let mut seg_coords: HashMap<(usize, usize), f64> = HashMap::new();
    for &pipe in &r.listed {
        let pc = r.pipes[pipe].coord;
        // (edge, seg, track, from, to)
        let mut segments: Vec<ClusterEntry> = Vec::new();
        for t in &r.pipes[pipe].tracks {
            for s in &t.segments {
                segments.push((s.edge, s.seg, t.index, s.from(), s.to()));
            }
        }
        js_sort(&mut segments, |a, b| jsnum::cmp(a.3 - b.3));
        let mut clusters: Vec<Vec<ClusterEntry>> = Vec::new();
        if let Some(&first) = segments.first() {
            let mut current = vec![first];
            let mut end = first.4;
            for &s in &segments[1..] {
                if s.3 < end {
                    current.push(s);
                    end = jsnum::max(end, s.4);
                } else {
                    clusters.push(std::mem::replace(&mut current, vec![s]));
                    end = s.4;
                }
            }
            clusters.push(current);
        }
        for cluster in &clusters {
            let mut used: Vec<usize> = Vec::new();
            for s in cluster {
                if !used.contains(&s.2) {
                    used.push(s.2);
                }
            }
            let mut scores: HashMap<usize, f64> = HashMap::new();
            for s in cluster {
                *scores.entry(s.2).or_insert(0.0) += r.dest_info(s.0).2;
            }
            let score = |t: usize| scores.get(&t).copied().unwrap_or(0.0);
            let mut left: Vec<usize> = used.iter().copied().filter(|&t| score(t) < -1.0).collect();
            let mut right: Vec<usize> = used.iter().copied().filter(|&t| score(t) > 1.0).collect();
            let mut neutral: Vec<usize> = used
                .iter()
                .copied()
                .filter(|&t| score(t).abs() <= 1.0)
                .collect();
            js_sort(&mut left, |&a, &b| jsnum::cmp(score(b) - score(a)));
            js_sort(&mut right, |&a, &b| jsnum::cmp(score(a) - score(b)));
            // v13 (#1426): the coordinate a segment takes on its track, kept clear of the boxes
            // the search routed it around: else the same offset on the pipe's other side, or
            // the pipe itself. A track may pass the edge's own two boxes, as the search's may,
            // but not run through their inside.
            let vertical = !r.pipes[pipe].horizontal;
            let clear_track_coord = |s: &ClusterEntry, coord: f64| {
                let e = &layout.edges[edges[s.0]];
                let (start, end) = (e.start.as_str(), e.end.as_str());
                let inside = |a: P, b: P| {
                    obstacles.iter().any(|o| {
                        let id = obstacle_id(o);
                        (id == start || id == end)
                            && a.x.max(b.x) > o.min_x + NODE_PADDING + 1.0
                            && a.x.min(b.x) < o.max_x - NODE_PADDING - 1.0
                            && a.y.max(b.y) > o.min_y + NODE_PADDING + 1.0
                            && a.y.min(b.y) < o.max_y - NODE_PADDING - 1.0
                    })
                };
                let blocked = |c: f64| {
                    let (a, b) = if vertical {
                        (P::new(c, s.3), P::new(c, s.4))
                    } else {
                        (P::new(s.3, c), P::new(s.4, c))
                    };
                    is_segment_blocked(a, b, start, end) || inside(a, b)
                };
                if !blocked(coord) {
                    return coord;
                }
                let mirrored = 2.0 * pc - coord;
                if blocked(mirrored) { pc } else { mirrored }
            };
            let mut assign = |track: usize, coord: f64| {
                for s in cluster.iter().filter(|s| s.2 == track) {
                    let c = if straight.contains(&s.0) {
                        pc
                    } else {
                        clear_track_coord(s, coord)
                    };
                    seg_coords.insert((s.0, s.1), c);
                }
            };
            let mut count = 0.0;
            for &t in &left {
                count += 1.0;
                assign(t, pc - count * TRACK_SPACING);
            }
            if neutral.is_empty() && !used.is_empty() {
                let mut by_abs = used.clone();
                js_sort(&mut by_abs, |&a, &b| {
                    jsnum::cmp(score(a).abs() - score(b).abs())
                });
                let best = by_abs[0];
                if let Some(i) = left.iter().position(|&t| t == best) {
                    left.remove(i);
                }
                if let Some(i) = right.iter().position(|&t| t == best) {
                    right.remove(i);
                }
                neutral.push(best);
            }
            for (n, &t) in neutral.iter().enumerate() {
                if n == 0 {
                    assign(t, pc);
                } else {
                    let dir = if n % 2 == 1 { 1.0 } else { -1.0 };
                    let magnitude = n.div_ceil(2) as f64;
                    assign(t, pc + dir * magnitude * TRACK_SPACING * 0.5);
                }
            }
            let mut count = 0.0;
            for &t in &right {
                count += 1.0;
                assign(t, pc + count * TRACK_SPACING);
            }
        }
    }

    for k in 0..edges.len() {
        let indices = &r.edge_segs[k];
        if indices.is_empty() {
            continue;
        }
        let (Some(si), Some(di)) = ends[k] else {
            continue;
        };
        let (p_src, p_dst, ..) = ports_for_edge(k, &nodes[si], &nodes[di]);
        // (vertical, coord, from, to)
        let lines: Vec<(bool, f64, f64, f64)> = indices
            .iter()
            .map(|&idx| {
                let s = r.segs[idx];
                let c = seg_coords
                    .get(&(s.edge, s.seg))
                    .copied()
                    .unwrap_or(r.pipes[s.pipe].coord);
                (!s.horizontal, c, s.from, s.to)
            })
            .collect();
        let on = |l: (bool, f64, f64, f64), along: f64| {
            if l.0 {
                P::new(l.1, along)
            } else {
                P::new(along, l.1)
            }
        };
        let shared = |l: (bool, f64, f64, f64), n: (bool, f64, f64, f64)| {
            if (l.3 - n.2).abs() < EPS || (l.3 - n.3).abs() < EPS {
                l.3
            } else {
                l.2
            }
        };
        let mut np: Vec<P> = vec![p_src];
        for m in 0..lines.len() {
            let line = lines[m];
            let prev = np[np.len() - 1];
            let prev_along = if line.0 { prev.y } else { prev.x };
            let prev_track = if line.0 { prev.x } else { prev.y };
            if (prev_track - line.1).abs() > EPS {
                np.push(on(line, prev_along));
            }
            if m + 1 < lines.len() {
                let next = lines[m + 1];
                if next.0 == line.0 {
                    if (line.1 - next.1).abs() > EPS {
                        let j = if line.0 {
                            (prev_along + next.2) / 2.0
                        } else {
                            shared(line, next)
                        };
                        np.push(on(line, j));
                        np.push(on(next, j));
                    } else if m == 0 || m == lines.len() - 2 {
                        np.push(on(line, shared(line, next)));
                    }
                } else {
                    np.push(on(line, next.1));
                }
            } else {
                let end = if (line.2 - prev_along).abs() < (line.3 - prev_along).abs() {
                    line.3
                } else {
                    line.2
                };
                np.push(on(line, end));
            }
        }
        let last = np[np.len() - 1];
        if (last.x - p_dst.x).abs() > EPS || (last.y - p_dst.y).abs() > EPS {
            np.push(p_dst);
        }
        let first = np[0];
        if (first.x - p_src.x).abs() > EPS || (first.y - p_src.y).abs() > EPS {
            np.insert(0, p_src);
        }
        let mut filtered: Vec<P> = vec![np[0]];
        for &p in &np[1..] {
            let prev = filtered[filtered.len() - 1];
            if (p.x - prev.x).abs() > EPS || (p.y - prev.y).abs() > EPS {
                filtered.push(p);
            }
        }
        points[k] = Some(filtered);
    }
    drop(r);

    for (k, pts) in points.into_iter().enumerate() {
        if let Some(pts) = pts {
            layout.edges[edges[k]].points = Some(pts);
        }
    }
    layout.edges.retain(|e| !e.is_layout_only);

    let clamp = |p: P, node: &LNode| -> P {
        let (cx, cy) = (x_of(node), y_of(node));
        let (w, h) = drawn_size(node, 0.0);
        if w <= 0.0 || h <= 0.0 {
            return p;
        }
        let (left, right, top, bottom) = (cx - w / 2.0, cx + w / 2.0, cy - h / 2.0, cy + h / 2.0);
        if p.x < left || p.x > right || p.y < top || p.y > bottom {
            return p;
        }
        let (dl, dr, dt, db) = (p.x - left, right - p.x, p.y - top, bottom - p.y);
        let min = jsnum::min(jsnum::min(dl, dr), jsnum::min(dt, db));
        if min == dl {
            P::new(left, p.y)
        } else if min == dr {
            P::new(right, p.y)
        } else if min == dt {
            P::new(p.x, top)
        } else {
            P::new(p.x, bottom)
        }
    };
    for e in &mut layout.edges {
        let Some(pts) = e.points.as_mut() else {
            continue;
        };
        if pts.len() < 2 {
            continue;
        }
        if let Some(&s) = by_id.get(&e.start) {
            pts[0] = clamp(pts[0], &nodes[s]);
        }
        if let Some(&d) = by_id.get(&e.end) {
            let n = pts.len();
            pts[n - 1] = clamp(pts[n - 1], &nodes[d]);
        }
    }
    layout.nodes = nodes;
}

/// The A* search over the pipe grid.
#[allow(clippy::too_many_arguments)]
fn astar(
    r: &Router,
    obstacles: &[Obstacle],
    nodes: &[LNode],
    k: usize,
    src: P,
    dst: P,
    e_start: &str,
    e_end: &str,
    bb: (f64, f64, f64, f64),
) -> Vec<P> {
    let (bb_min_x, bb_max_x, bb_min_y, bb_max_y) = bb;
    let mut h_pipes: Vec<f64> = r
        .listed
        .iter()
        .map(|&p| &r.pipes[p])
        .filter(|p| p.horizontal && p.coord >= bb_min_y && p.coord <= bb_max_y)
        .map(|p| p.coord)
        .collect();
    let mut v_pipes: Vec<f64> = r
        .listed
        .iter()
        .map(|&p| &r.pipes[p])
        .filter(|p| !p.horizontal && p.coord >= bb_min_x && p.coord <= bb_max_x)
        .map(|p| p.coord)
        .collect();
    jsnum::sort_by(&mut v_pipes, |a, b| jsnum::cmp(a - b));
    jsnum::sort_by(&mut h_pipes, |a, b| jsnum::cmp(a - b));

    let start_key = key(src.x, src.y);
    let end_key = key(dst.x, dst.y);
    let mut g_score: HashMap<String, f64> = HashMap::new();
    let mut came_from: HashMap<String, P> = HashMap::new();
    // 0 = none, 1 = horizontal, 2 = vertical.
    let mut arrival: HashMap<String, u8> = HashMap::new();
    let mut open_set: HashSet<String> = HashSet::new();
    struct Entry {
        key: String,
        f: f64,
        pt: P,
    }
    let mut entries: Vec<Entry> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    g_score.insert(start_key.clone(), 0.0);
    arrival.insert(start_key.clone(), 0);
    entries.push(Entry {
        key: start_key.clone(),
        f: jsnum::hypot(dst.x - src.x, dst.y - src.y),
        pt: src,
    });
    open.push(0);
    open_set.insert(start_key);

    while !open.is_empty() {
        jsnum::sort_by(&mut open, |&a, &b| jsnum::cmp(entries[a].f - entries[b].f));
        let ci = open.remove(0);
        let ckey = entries[ci].key.clone();
        let cpt = entries[ci].pt;
        open_set.remove(&ckey);
        if ckey == end_key {
            let mut path = vec![dst];
            let mut curr = end_key;
            let mut guard = came_from.len() + 1;
            while let Some(&prev) = came_from.get(&curr) {
                path.push(prev);
                curr = key(prev.x, prev.y);
                guard -= 1;
                if guard == 0 {
                    break;
                }
            }
            path.reverse();
            return path;
        }
        let (cx, cy) = (cpt.x, cpt.y);
        let v_idx = v_pipes.iter().position(|&c| (c - cx).abs() < 1.0);
        let h_idx = h_pipes.iter().position(|&c| (c - cy).abs() < 1.0);
        let mut neighbors: Vec<P> = Vec::with_capacity(4);
        if let Some(v) = v_idx {
            if v > 0 {
                neighbors.push(P::new(v_pipes[v - 1], cy));
            }
            if v + 1 < v_pipes.len() {
                neighbors.push(P::new(v_pipes[v + 1], cy));
            }
        }
        if let Some(h) = h_idx {
            if h > 0 {
                neighbors.push(P::new(cx, h_pipes[h - 1]));
            }
            if h + 1 < h_pipes.len() {
                neighbors.push(P::new(cx, h_pipes[h + 1]));
            }
        }
        for nb in neighbors {
            let (min_x, max_x) = (jsnum::min(cx, nb.x), jsnum::max(cx, nb.x));
            let (min_y, max_y) = (jsnum::min(cy, nb.y), jsnum::max(cy, nb.y));
            let is_blocked = obstacles.iter().any(|o| {
                let id = nodes[o.node].id.as_str();
                if id == e_start || id == e_end {
                    return false;
                }
                if min_x != max_x {
                    o.min_y < cy && o.max_y > cy && o.max_x > min_x && o.min_x < max_x
                } else {
                    o.min_x < cx && o.max_x > cx && o.max_y > min_y && o.min_y < max_y
                }
            });
            if is_blocked {
                continue;
            }
            let nkey = key(nb.x, nb.y);
            let dist = (nb.x - cx).abs() + (nb.y - cy).abs();
            let penalty = r.crossing_penalty(k, cpt, nb);
            let (dest_dx, dest_dy) = (dst.x - src.x, dst.y - src.y);
            let (move_dx, move_dy) = (nb.x - cx, nb.y - cy);
            let mut dir_penalty = 0.0;
            if (dest_dy > 10.0 && move_dy < -5.0) || (dest_dy < -10.0 && move_dy > 5.0) {
                dir_penalty = move_dy.abs() * 100.0;
            }
            if (dest_dx > 10.0 && move_dx < -5.0) || (dest_dx < -10.0 && move_dx > 5.0) {
                dir_penalty += move_dx.abs() * 50.0;
            }
            let current_dir = arrival.get(&ckey).copied().unwrap_or(0);
            let move_dir = if move_dx.abs() > EPS { 1 } else { 2 };
            let bend = if current_dir != 0 && current_dir != move_dir {
                50.0
            } else {
                0.0
            };
            let step = dist + penalty + dir_penalty + bend;
            let tentative = g_score.get(&ckey).copied().unwrap_or(f64::INFINITY) + step;
            let h = (dst.x - nb.x).abs() + (dst.y - nb.y).abs();
            if tentative < g_score.get(&nkey).copied().unwrap_or(f64::INFINITY) {
                came_from.insert(nkey.clone(), cpt);
                g_score.insert(nkey.clone(), tentative);
                arrival.insert(nkey.clone(), move_dir);
                if open_set.contains(&nkey) {
                    if let Some(&i) = open.iter().find(|&&i| entries[i].key == nkey) {
                        entries[i].f = tentative + h;
                    }
                } else {
                    entries.push(Entry {
                        key: nkey.clone(),
                        f: tentative + h,
                        pt: nb,
                    });
                    open.push(entries.len() - 1);
                    open_set.insert(nkey);
                }
            }
        }
    }
    Vec::new()
}

/// Rebuilds a detour from the path's extreme coordinates.
fn simplify_detour(
    found: Vec<P>,
    obstacles: &[Obstacle],
    is_lr: bool,
    blocked: &dyn Fn(P, P) -> bool,
) -> Vec<P> {
    let start = found[0];
    let end = found[found.len() - 1];
    let mut min_x = jsnum::min(start.x, end.x);
    let mut max_x = jsnum::max(start.x, end.x);
    for p in &found {
        min_x = jsnum::min(min_x, p.x);
        max_x = jsnum::max(max_x, p.x);
    }
    let went_right = max_x > jsnum::max(start.x, end.x);
    let went_left = min_x < jsnum::min(start.x, end.x);
    if is_lr {
        let margin = VERTICAL_PIPE_MARGIN;
        if went_right {
            let path_x = jsnum::max(start.x, end.x);
            let (pmin_y, pmax_y) = (jsnum::min(start.y, end.y), jsnum::max(start.y, end.y));
            let det: Vec<&Obstacle> = obstacles
                .iter()
                .filter(|o| {
                    o.min_x < path_x && o.max_x > path_x && o.min_y < pmax_y && o.max_y > pmin_y
                })
                .collect();
            if !det.is_empty() {
                let mut visual = jsnum::max(start.x, end.x);
                for o in det {
                    if o.visual_x_half_extent.is_nan() {
                        continue;
                    }
                    visual = jsnum::max(
                        visual,
                        (o.min_x + o.max_x) / 2.0 + o.visual_x_half_extent + margin,
                    );
                }
                if !visual.is_nan() {
                    max_x = visual;
                }
            }
        }
        if went_left {
            let det: Vec<&Obstacle> = obstacles
                .iter()
                .filter(|o| {
                    o.min_x < jsnum::min(start.x, end.x) + margin
                        && o.min_y < jsnum::max(start.y, end.y)
                        && o.max_y > jsnum::min(start.y, end.y)
                })
                .collect();
            if !det.is_empty() {
                let mut visual = jsnum::min(start.x, end.x);
                for o in det {
                    visual = jsnum::min(
                        visual,
                        (o.min_x + o.max_x) / 2.0 - o.visual_x_half_extent - margin,
                    );
                }
                min_x = visual;
            }
        }
    }
    let best_return_y = |detour_x: f64| -> f64 {
        let going_down = end.y > start.y;
        let relevant: Vec<&Obstacle> = obstacles
            .iter()
            .filter(|o| {
                jsnum::min(start.x, end.x) < o.max_x
                    && jsnum::max(start.x, end.x) > o.min_x
                    && jsnum::min(start.y, end.y) < o.max_y
                    && jsnum::max(start.y, end.y) > o.min_y
            })
            .collect();
        let mut filtered = relevant.clone();
        if is_lr && !relevant.is_empty() {
            let at: Vec<&Obstacle> = relevant
                .iter()
                .copied()
                .filter(|o| o.min_x < detour_x && o.max_x > detour_x)
                .collect();
            if !at.is_empty() {
                filtered = at;
            }
        }
        if filtered.is_empty() {
            return end.y;
        }
        if going_down {
            let lowest = filtered
                .iter()
                .fold(f64::NEG_INFINITY, |m, o| jsnum::max(m, o.max_y));
            let best = lowest + HORIZONTAL_PIPE_MARGIN;
            if best < end.y - EPS {
                return best;
            }
        } else {
            let highest = filtered
                .iter()
                .fold(f64::INFINITY, |m, o| jsnum::min(m, o.min_y));
            let best = highest - HORIZONTAL_PIPE_MARGIN;
            if best > end.y + EPS {
                return best;
            }
        }
        end.y
    };
    let try_x = |detour_x: f64| -> Option<Vec<P>> {
        let best_y = best_return_y(detour_x);
        let c1 = P::new(detour_x, start.y);
        let c2 = P::new(detour_x, best_y);
        let c3 = P::new(end.x, best_y);
        let s4 = if best_y != end.y {
            blocked(c3, end)
        } else {
            false
        };
        if !blocked(start, c1) && !blocked(c1, c2) && !blocked(c2, c3) && !s4 {
            if (best_y - end.y).abs() < EPS {
                return Some(vec![start, c1, c2, end]);
            }
            return Some(vec![start, c1, c2, c3, end]);
        }
        None
    };
    let simplified = if went_right && !went_left {
        try_x(max_x)
    } else if went_left && !went_right {
        try_x(min_x)
    } else {
        None
    };
    simplified.unwrap_or(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_fixed1_matches_javascript() {
        assert_eq!(to_fixed1(0.25), "0.3");
        assert_eq!(to_fixed1(0.75), "0.8");
        assert_eq!(to_fixed1(-0.25), "-0.3");
        assert_eq!(to_fixed1(0.05), "0.1");
        assert_eq!(to_fixed1(-0.0), "0.0");
        assert_eq!(to_fixed1(-0.04), "-0.0");
        assert_eq!(to_fixed1(12.0), "12.0");
        assert_eq!(to_fixed1(-3.24), "-3.2");
    }
}
