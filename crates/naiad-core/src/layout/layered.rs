// Ported from @mermaid-js/core 13.0.0-beta.6, `src/layout/layered/layered.ts`, which is itself
// ported from Pele (https://github.com/obsidianmd/pele), `src/layout/layered.ts` at 3a2f075.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License.
// Pele: Copyright (c) 2026 kepano. MIT License.
// See THIRD_PARTY_NOTICES at the repository root.
//
// Changes from upstream: typed arrays are `Vec`s, closures that share mutable state are
// methods or functions with explicit arguments, and sorts go through `jsnum::sort_by` so that
// ties break as JavaScript's stable sort breaks them. The algorithm is unchanged.

//! Layered (Sugiyama-style) layout of one flat graph. Ranks run down the y axis; callers
//! rotate the result for other directions.
//!
//! What the layout of edges aims for, most important first. Where two aims pull apart, the one
//! higher up decides, and each names where it is carried out.
//!
//! 1. Lines can be told apart. No two touch or run along each other, and none runs through a
//!    node or a label. Ends on one side of a node have places of their own (`spread`), and
//!    curves that would pass within a few pixels turn at levels of their own (`assign_tracks`).
//! 2. Lines cross as little as the order of the nodes allows (`reduce_crossings`, and the order
//!    of the levels in `assign_tracks`).
//! 3. An edge takes the shortest and simplest way: straight if it can, else one curve, else a
//!    curve with a level run (`align_labels`, `straighten`, `settle`, `snap`).
//! 4. An edge meets the middle of a side, unless the aims above move it (`settle`).
//! 5. The drawing is balanced, and what is alike is drawn alike.
//! 6. An edge leaves and reaches a node square to it (drawn by the renderer).
//! 7. Nodes keep the order they were written in, where nothing above says otherwise.
//! 8. The drawing stays compact.

use std::collections::HashMap;

use super::units::{EngineMetrics, PX_ENGINE};
use crate::jsnum::{cmp, hypot, round as js_round, sort_by};

/// What a layout node is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum Kind {
    /// A node of the graph.
    #[default]
    Node = 0,
    /// A bend of an edge that passes a rank.
    Dummy = 1,
    /// The label of an edge, laid out as a node in the middle of its edge.
    Label = 2,
    /// A port on the top border of a group: where an edge enters it.
    StartPort = 3,
    /// A port on the bottom border of a group.
    EndPort = 4,
}

/// A node to lay out. `w`, `h`, `kind`, `pin`, `hint`, `key` and `span` are inputs; `x`, `y`
/// (its middle) and `rank` are outputs.
#[derive(Debug, Clone, PartialEq)]
pub struct LNode {
    /// Width.
    pub w: f64,
    /// Height.
    pub h: f64,
    /// What the node is.
    pub kind: Kind,
    /// Nonzero keeps the node at one end of its rank: below zero first, above zero last.
    pub pin: f64,
    /// Where a port sits along its border, which keeps ports in order (NaN for none).
    pub hint: f64,
    /// The node's place in the order it was written in, used for the first order (NaN for none).
    pub key: f64,
    /// The part of its top and bottom sides that edge ends may spread along (0: they meet the middle).
    pub span: f64,
    /// How far the middle of the room laid out for the node lies right of the node's own middle:
    /// the room reaches `w / 2 - bias` left of `x` and `w / 2 + bias` right of it.
    pub bias: f64,
    /// Output: the middle, across the flow.
    pub x: f64,
    /// Output: the middle, along the flow.
    pub y: f64,
    /// Output: the rank.
    pub rank: i32,
}

/// An edge to lay out. Fields up to `head_end` are inputs (`tail_dx`/`head_dx` are rewritten);
/// `reversed`, `points`, `label_x` and `label_y` are outputs.
#[derive(Debug, Clone, PartialEq)]
pub struct LEdge {
    /// The node the edge leaves.
    pub tail: usize,
    /// The node the edge arrives at.
    pub head: usize,
    /// The least number of ranks the edge spans.
    pub minlen: f64,
    /// Label width (0: no label).
    pub label_w: f64,
    /// Label height.
    pub label_h: f64,
    /// Where the edge meets its tail, from the middle of the side.
    pub tail_dx: f64,
    /// Where the edge meets its head, from the middle of the side.
    pub head_dx: f64,
    /// The tail end is held at `tail_dx`.
    pub tail_fixed: bool,
    /// The head end is held at `head_dx`.
    pub head_fixed: bool,
    /// The room an end label at the tail needs along the flow.
    pub tail_end: f64,
    /// The room an end label at the head needs along the flow.
    pub head_end: f64,
    /// The ends with an arrowhead: 1 the head, 2 the tail, 3 both, 0 none. A label sits midway
    /// along the line that shows (D682): toward the end without one, or midway for both or none.
    pub heads: u8,
    /// The edge ends on a port (D794): its pieces keep half a track from other pieces, and take a
    /// track wherever they are not straight.
    pub port: bool,
    /// Output: the edge runs against the flow.
    pub reversed: bool,
    /// Output: the route, as x, y pairs from tail to head.
    pub points: Vec<f64>,
    /// Output: the label's middle.
    pub label_x: f64,
    /// Output: the label's middle.
    pub label_y: f64,
}

/// A node with upstream's defaults (`lnode`).
pub fn lnode(w: f64, h: f64, kind: Kind) -> LNode {
    LNode {
        w,
        h,
        kind,
        pin: 0.0,
        hint: f64::NAN,
        key: f64::NAN,
        span: 0.0,
        bias: 0.0,
        x: 0.0,
        y: 0.0,
        rank: 0,
    }
}

/// An edge with upstream's defaults (`ledge`).
pub fn ledge(tail: usize, head: usize, minlen: f64, label_w: f64, label_h: f64) -> LEdge {
    LEdge {
        tail,
        head,
        minlen,
        label_w,
        label_h,
        tail_dx: 0.0,
        head_dx: 0.0,
        tail_fixed: false,
        head_fixed: false,
        tail_end: 0.0,
        head_end: 0.0,
        heads: 1,
        port: false,
        reversed: false,
        points: Vec::new(),
        label_x: 0.0,
        label_y: 0.0,
    }
}

/// Every input `layered` reads from `nodes` and `edges`. Equal inputs and options give equal layouts.
pub fn layout_inputs(nodes: &[LNode], edges: &[LEdge]) -> Vec<f64> {
    let mut inputs = Vec::with_capacity(nodes.len() * 8 + edges.len() * 13);
    for n in nodes {
        inputs.extend([
            n.w,
            n.h,
            n.kind as u8 as f64,
            n.pin,
            n.hint,
            n.key,
            n.span,
            n.bias,
        ]);
    }
    let b = |v: bool| if v { 1.0 } else { 0.0 };
    for e in edges {
        inputs.extend([
            e.tail as f64,
            e.head as f64,
            e.minlen,
            e.label_w,
            e.label_h,
            e.tail_dx,
            e.head_dx,
            b(e.tail_fixed),
            b(e.head_fixed),
            e.tail_end,
            e.head_end,
            f64::from(e.heads),
            b(e.port),
        ]);
    }
    inputs
}

/// Groups for a compound layout: the innermost group of each node (-1 for none) and the parent
/// of each group (-1 for none).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Groups {
    /// The innermost group of each node.
    pub of: Vec<i32>,
    /// The parent of each group.
    pub parent: Vec<i32>,
}

/// Options of [`layered`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LayeredOptions {
    /// Room between two nodes in a rank.
    pub node_sep: f64,
    /// Room between two edges in a rank.
    pub edge_sep: f64,
    /// Room between two ranks.
    pub rank_sep: f64,
    /// Room between a rank of border ports and its neighbour.
    pub port_sep: f64,
    /// Every piece of an edge that does not run straight runs across its gap on a track.
    pub tracks: bool,
    /// Edges are not given levels to turn onto.
    pub straight: bool,
    /// Twin edges keep apart.
    pub apart: bool,
    /// Room kept for arrowheads, shifted towards the end of an edge with a label.
    pub head_room: Option<f64>,
    /// Groups of a compound graph, kept contiguous in each rank.
    pub groups: Option<Groups>,
    /// Only order the nodes: points come out as (rank, position) pairs.
    pub order_only: bool,
    /// Length constants (the px profile's when `None`).
    pub metrics: Option<EngineMetrics>,
    /// Puts the layout on a grid of this pitch (character cells).
    pub grid: Option<f64>,
}

/// What [`layered`] returns.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayeredResult {
    /// Width of the drawing.
    pub width: f64,
    /// Height of the drawing.
    pub height: f64,
    /// With `order_only`: the crossings left.
    pub crossings: Option<usize>,
    /// With `order_only`: the crossings in the order the nodes were given.
    pub declared: Option<usize>,
}

const MAX_SWEEPS: usize = 24;
// An edge gets a bend point in every rank it skips. Past this many, the longest edges are drawn
// as one direct curve instead, which keeps huge graphs from exhausting time and memory.
const MAX_DUMMIES: usize = 20000;
// Where edges are not given levels, a gap between ranks grows to keep the edges that cross it at
// least this steep, up to this many times its usual height.
const MIN_SLOPE: f64 = 0.125;
const MAX_GAP: f64 = 3.0;
// A curve is one plain S unless it runs more than this many times as far across as the gap is
// high, and so does another that it would run along.
const LEVEL_WIDE: f64 = 2.0;
// A gap whose curves mostly cross is made this many times as tall as its widest curve runs across.
const CROSSED_SLOPE: f64 = 0.5;
// How far out of line two points may be and still count as in line.
const IN_LINE: f64 = 0.5;
// How far apart two edges may be at both ends and still count as twins.
const TWIN: f64 = 1.0;
// Past this many edges across one gap, tracks are given out in a plain order.
const MAX_WEIGHED: usize = 400;
const SAMPLES: usize = 16;

// What a segment's end is to the node it meets: held, or free to move as an edge that leaves
// or arrives.
const HELD: u8 = 0;
const LEAVES: u8 = 1;
const ARRIVES: u8 = 2;

// ECMAScript ToInt32, as an Int32Array store applies it.
fn to_int32(v: f64) -> i32 {
    if !v.is_finite() {
        return 0;
    }
    (v.trunc().rem_euclid(4294967296.0) as u32) as i32
}

fn is_dummy(kind: Kind) -> bool {
    kind == Kind::Dummy || kind == Kind::Label
}

// The room a label or bend keeps from its neighbour: a full gap from a node or between two of a
// kind, half of one otherwise.
fn gap_between(other: Kind, own: Kind, node_sep: f64, sep: f64) -> f64 {
    if other == Kind::Node {
        return node_sep / 2.0 + sep / 2.0;
    }
    if other == own { sep } else { sep / 2.0 }
}

fn sort_range(list: &mut [usize], from: usize, to: usize, key: &[i32]) {
    for i in from + 1..to {
        let item = list[i];
        let k = key[item];
        let mut j = i as isize - 1;
        while j >= from as isize && {
            let l = list[j as usize];
            key[l] > k || (key[l] == k && l > item)
        } {
            list[(j + 1) as usize] = list[j as usize];
            j -= 1;
        }
        list[(j + 1) as usize] = item;
    }
}

// Upstream's hand-written merge sort, kept as is: its result is part of the layout.
fn sort_by_bary(
    list: &mut [usize],
    count: usize,
    bary: &[f64],
    pos: &[i32],
    right: bool,
    spare: &mut [usize],
) {
    let before = |a: usize, b: usize| {
        bary[a] < bary[b]
            || (bary[a] == bary[b]
                && if right {
                    pos[a] > pos[b]
                } else {
                    pos[a] < pos[b]
                })
    };
    const RUN: usize = 8;
    let mut s = 0;
    while s < count {
        let end = count.min(s + RUN);
        for i in s + 1..end {
            let item = list[i];
            let mut j = i as isize - 1;
            while j >= s as isize && before(item, list[j as usize]) {
                list[(j + 1) as usize] = list[j as usize];
                j -= 1;
            }
            list[(j + 1) as usize] = item;
        }
        s += RUN;
    }
    let mut in_list = true;
    let mut width = RUN;
    while width < count {
        {
            let (from, to): (&[usize], &mut [usize]) = if in_list {
                (&*list, &mut *spare)
            } else {
                (&*spare, &mut *list)
            };
            let mut s = 0;
            while s < count {
                let mid = count.min(s + width);
                let end = count.min(s + 2 * width);
                let (mut i, mut j, mut k) = (s, mid, s);
                while i < mid && j < end {
                    if before(from[j], from[i]) {
                        to[k] = from[j];
                        j += 1;
                    } else {
                        to[k] = from[i];
                        i += 1;
                    }
                    k += 1;
                }
                while i < mid {
                    to[k] = from[i];
                    k += 1;
                    i += 1;
                }
                while j < end {
                    to[k] = from[j];
                    k += 1;
                    j += 1;
                }
                s += 2 * width;
            }
        }
        in_list = !in_list;
        width *= 2;
    }
    if !in_list {
        list[..count].copy_from_slice(&spare[..count]);
    }
}

/// The graph that gets ordered and positioned: every edge cut into rank-to-rank segments.
struct G {
    n: usize,
    real: usize,
    max_rank: usize,
    w: Vec<f64>,
    /// How far each node's room reaches left of its middle (its bias taken off half its width).
    left: Vec<f64>,
    /// How far each node's room reaches right of its middle.
    right: Vec<f64>,
    kind: Vec<Kind>,
    rank: Vec<usize>,
    ef: Vec<usize>,
    et: Vec<usize>,
    efd: Vec<f64>,
    etd: Vec<f64>,
    succ_start: Vec<usize>,
    succ_e: Vec<usize>,
    pred_start: Vec<usize>,
    pred_e: Vec<usize>,
    layer_start: Vec<usize>,
    order: Vec<usize>,
    pos: Vec<i32>,
    offsets: bool,
    fixed: Vec<u8>,
    grp: Option<Vec<i32>>,
    group_parent: Option<Vec<i32>>,
    m: EngineMetrics,
}

#[derive(Default)]
struct Pieces {
    from: Vec<f64>,
    to: Vec<f64>,
    rank: Vec<usize>,
    lower: Vec<i64>,
    track: Vec<i64>,
    levels: Vec<i64>,
    wide: Vec<u8>,
    /// Whether the piece belongs to an edge with a port.
    port: Vec<bool>,
}

/// Lays out one flat graph. Writes `rank`, `x` and `y` of every node, and `reversed`,
/// `points`, `label_x`, `label_y` (and the end offsets) of every edge.
pub fn layered(nodes: &mut [LNode], edges: &mut [LEdge], opt: &LayeredOptions) -> LayeredResult {
    let mm = opt.metrics.unwrap_or(PX_ENGINE);
    let real = nodes.len();
    let plain = |width, height| LayeredResult {
        width,
        height,
        crossings: None,
        declared: None,
    };
    if real == 0 {
        return plain(0.0, 0.0);
    }
    let m = edges.len();
    if real == 1 && m == 0 && nodes[0].kind == Kind::Node {
        let node = &mut nodes[0];
        node.rank = 0;
        node.x = node.w / 2.0 - node.bias;
        node.y = node.h / 2.0;
        return plain(node.w, node.h);
    }
    // Every edge gets a middle rank of its own when labels or parallel edges need the room.
    let mut step: i32 = 1;
    if m > 0 {
        let mut seen = std::collections::HashSet::new();
        for e in edges.iter() {
            let a = e.tail.min(e.head);
            let b = e.tail.max(e.head);
            let key = a * real + b;
            if e.label_w > 0.0 || seen.contains(&key) {
                step = 2;
                break;
            }
            seen.insert(key);
        }
    }
    orient(nodes, edges);
    rank(nodes, edges, step);
    let mut span = vec![0usize; m];
    let mut dummies = 0usize;
    for ei in 0..m {
        let e = &edges[ei];
        span[ei] = (nodes[e.head].rank - nodes[e.tail].rank).unsigned_abs() as usize;
        if span[ei] > 1 {
            dummies += span[ei] - 1;
        }
    }
    let mut direct = vec![false; m];
    if dummies > MAX_DUMMIES {
        let mut longest: Vec<usize> = (0..m).filter(|&ei| span[ei] > 1).collect();
        sort_by(&mut longest, |&a, &b| span[b].cmp(&span[a]).then(a.cmp(&b)));
        for ei in longest {
            if dummies <= MAX_DUMMIES {
                break;
            }
            direct[ei] = true;
            dummies -= span[ei] - 1;
        }
    }
    let n = real + dummies;
    let mut w = vec![0.0; n];
    let mut h = vec![0.0; n];
    let mut kind = vec![Kind::Node; n];
    let mut rnk = vec![0usize; n];
    let mut max_rank = 0usize;
    for i in 0..real {
        let node = &nodes[i];
        w[i] = node.w;
        h[i] = node.h;
        kind[i] = node.kind;
        rnk[i] = node.rank as usize;
        if rnk[i] > max_rank {
            max_rank = rnk[i];
        }
    }
    let mut segments = 0;
    for ei in 0..m {
        if !direct[ei] {
            segments += span[ei];
        }
    }
    let mut ef = vec![0usize; segments];
    let mut et = vec![0usize; segments];
    let mut efd = vec![0.0; segments];
    let mut etd = vec![0.0; segments];
    let mut first_dummy = vec![-1i64; m];
    // Which way the edges with a label in each rank head: 1 down, 2 up, 3 both.
    let mut heads = vec![0u8; max_rank + 1];
    let mut label_node = vec![-1i64; m];
    let spans = (0..real).any(|i| nodes[i].span > 0.0 && nodes[i].kind == Kind::Node);
    // What each segment's end is to the node it meets, for the ends that may move along the node's side.
    let mut efk = spans.then(|| vec![HELD; segments]);
    let mut etk = spans.then(|| vec![HELD; segments]);
    let mut first_seg = vec![usize::MAX; m];
    let mut last_seg = vec![usize::MAX; m];
    // Segment ends held where their offset puts them (grid mode moves only the others).
    let mut efh = vec![0u8; segments];
    let mut eth = vec![0u8; segments];
    let mut key = vec![f64::NAN; n];
    for i in 0..real {
        key[i] = nodes[i].key;
    }
    let mut offsets = false;
    {
        let mut next = real;
        let mut ce = 0;
        for ei in 0..m {
            if direct[ei] {
                continue;
            }
            let e = &edges[ei];
            let a = if e.reversed { e.head } else { e.tail };
            let b = if e.reversed { e.tail } else { e.head };
            let a_dx = if e.reversed { e.head_dx } else { e.tail_dx };
            let b_dx = if e.reversed { e.tail_dx } else { e.head_dx };
            if a_dx != 0.0 || b_dx != 0.0 {
                offsets = true;
            }
            let ra = rnk[a] as i64;
            let rb = rnk[b] as i64;
            let mut label_rank = -1i64;
            if e.label_w > 0.0 {
                // The label goes halfway along: in a rank of nodes beside them where the edge passes
                // several, else in the rank between two neighbouring ranks.
                label_rank = ra + ((rb - ra) >> 1);
                if step == 2 && rb - ra >= 4 {
                    if (label_rank & 1) == 1 {
                        label_rank += if e.reversed { 1 } else { -1 };
                    }
                } else if step == 2 && (label_rank & 1) == 0 {
                    label_rank += if e.reversed { 1 } else { -1 };
                }
            }
            let mut prev = a;
            if rb - ra > 1 {
                first_dummy[ei] = next as i64;
            }
            first_seg[ei] = ce;
            let a_fixed = if e.reversed {
                e.head_fixed
            } else {
                e.tail_fixed
            };
            let b_fixed = if e.reversed {
                e.tail_fixed
            } else {
                e.head_fixed
            };
            efh[ce] = a_fixed as u8;
            if let Some(efk) = efk.as_mut()
                && !a_fixed
            {
                efk[ce] = if e.reversed { ARRIVES } else { LEAVES };
            }
            for r in ra + 1..rb {
                let d = next;
                next += 1;
                rnk[d] = r as usize;
                key[d] = key[a] + ((key[b] - key[a]) * (r - ra) as f64) / (rb - ra) as f64;
                if r == label_rank {
                    w[d] = e.label_w;
                    h[d] = e.label_h;
                    kind[d] = Kind::Label;
                    label_node[ei] = d as i64;
                    // 1 where the label moves up the ranks, 2 down, 3 where it stays midway.
                    heads[r as usize] |= if e.heads == 1 || e.heads == 2 {
                        if (e.heads == 2) != e.reversed { 2 } else { 1 }
                    } else {
                        3
                    };
                } else {
                    kind[d] = Kind::Dummy;
                }
                ef[ce] = prev;
                et[ce] = d;
                efd[ce] = if prev == a { a_dx } else { 0.0 };
                ce += 1;
                prev = d;
            }
            ef[ce] = prev;
            et[ce] = b;
            efd[ce] = if prev == a { a_dx } else { 0.0 };
            etd[ce] = b_dx;
            eth[ce] = b_fixed as u8;
            if let Some(etk) = etk.as_mut()
                && !b_fixed
            {
                etk[ce] = if e.reversed { LEAVES } else { ARRIVES };
            }
            last_seg[ei] = ce;
            ce += 1;
        }
    }
    // Bends belong to the innermost group containing both edge endpoints.
    let grp = opt.groups.as_ref().map(|groups| {
        let (of, parent) = (&groups.of, &groups.parent);
        let mut grp = vec![0i32; n];
        grp[..real].copy_from_slice(&of[..real]);
        let depth = |mut gr: i32| {
            let mut d = 0;
            while gr >= 0 {
                d += 1;
                gr = parent[gr as usize];
            }
            d
        };
        let lca = |mut x: i32, mut y: i32| {
            let mut dx = depth(x);
            let mut dy = depth(y);
            while dx > dy {
                x = parent[x as usize];
                dx -= 1;
            }
            while dy > dx {
                y = parent[y as usize];
                dy -= 1;
            }
            while x != y {
                x = parent[x as usize];
                y = parent[y as usize];
            }
            x
        };
        for ei in 0..m {
            if first_dummy[ei] < 0 {
                continue;
            }
            let e = &edges[ei];
            let gr = lca(of[e.tail], of[e.head]);
            let d0 = first_dummy[ei] as usize;
            for d in d0..d0 + span[ei] - 1 {
                grp[d] = gr;
            }
        }
        grp
    });
    let mut succ_start = vec![0usize; n + 1];
    let mut pred_start = vec![0usize; n + 1];
    for e in 0..segments {
        succ_start[ef[e] + 1] += 1;
        pred_start[et[e] + 1] += 1;
    }
    for i in 0..n {
        succ_start[i + 1] += succ_start[i];
        pred_start[i + 1] += pred_start[i];
    }
    let mut succ_e = vec![0usize; segments];
    let mut pred_e = vec![0usize; segments];
    {
        let mut sf = succ_start[..n].to_vec();
        let mut pf = pred_start[..n].to_vec();
        for e in 0..segments {
            succ_e[sf[ef[e]]] = e;
            sf[ef[e]] += 1;
            pred_e[pf[et[e]]] = e;
            pf[et[e]] += 1;
        }
    }
    let mut layer_start = vec![0usize; max_rank + 2];
    for i in 0..n {
        layer_start[rnk[i] + 1] += 1;
    }
    for r in 0..=max_rank {
        layer_start[r + 1] += layer_start[r];
    }
    let mut order = vec![0usize; n];
    let mut pos = vec![0i32; n];
    // Initial order: depth-first from the top so that subtrees start out contiguous.
    {
        let mut by_rank = vec![0usize; n];
        let mut fill = layer_start[..=max_rank].to_vec();
        for i in 0..n {
            by_rank[fill[rnk[i]]] = i;
            fill[rnk[i]] += 1;
        }
        fill.copy_from_slice(&layer_start[..=max_rank]);
        let mut visited = vec![false; n];
        let mut stack = Vec::new();
        for k in 0..n {
            if visited[by_rank[k]] {
                continue;
            }
            stack.push(by_rank[k]);
            while let Some(v) = stack.pop() {
                if visited[v] {
                    continue;
                }
                visited[v] = true;
                order[fill[rnk[v]]] = v;
                fill[rnk[v]] += 1;
                for j in (succ_start[v]..succ_start[v + 1]).rev() {
                    let wn = et[succ_e[j]];
                    if !visited[wn] {
                        stack.push(wn);
                    }
                }
            }
        }
    }
    let sort_rank = |order: &mut [usize], r: usize, key: &dyn Fn(usize) -> f64| -> bool {
        let s = layer_start[r];
        let e = layer_start[r + 1];
        if e - s < 2 {
            return false;
        }
        if (s..e).any(|i| key(order[i]).is_nan()) {
            return false;
        }
        let mut layer: Vec<(usize, usize)> = (s..e).map(|i| (order[i], i - s)).collect();
        sort_by(&mut layer, |a, b| {
            cmp(key(a.0) - key(b.0)).then(a.1.cmp(&b.1))
        });
        for (i, (v, _)) in layer.into_iter().enumerate() {
            order[s + i] = v;
        }
        true
    };
    for r in 0..=max_rank {
        sort_rank(&mut order, r, &|v| key[v]);
    }
    let pinned = nodes.iter().any(|node| node.pin != 0.0);
    if pinned {
        let pin_of = |v: usize| if v < real { nodes[v].pin } else { 0.0 };
        for r in 0..=max_rank {
            let s = layer_start[r];
            let mut layer: Vec<(usize, usize)> =
                (s..layer_start[r + 1]).map(|i| (order[i], i - s)).collect();
            sort_by(&mut layer, |a, b| {
                cmp(pin_of(a.0) - pin_of(b.0)).then(a.1.cmp(&b.1))
            });
            for (i, (v, _)) in layer.into_iter().enumerate() {
                order[s + i] = v;
            }
        }
    }
    // Preserve port order to avoid crossings outside the group.
    let mut fixed = vec![0u8; max_rank + 1];
    let hint = |v: usize| {
        if v < real && matches!(nodes[v].kind, Kind::StartPort | Kind::EndPort) {
            nodes[v].hint
        } else {
            f64::NAN
        }
    };
    for r in [0, max_rank] {
        if sort_rank(&mut order, r, &hint) {
            fixed[r] = 1;
        }
    }
    let set_positions = |order: &[usize], pos: &mut [i32]| {
        for r in 0..=max_rank {
            let s = layer_start[r];
            for i in s..layer_start[r + 1] {
                pos[order[i]] = (i - s) as i32;
            }
        }
    };
    set_positions(&order, &mut pos);
    let (left, right) = reach_of(nodes, &w, real, n);
    let mut g = G {
        n,
        real,
        max_rank,
        w,
        left,
        right,
        kind,
        rank: rnk,
        ef,
        et,
        efd,
        etd,
        succ_start,
        succ_e,
        pred_start,
        pred_e,
        layer_start: layer_start.clone(),
        order,
        pos,
        offsets,
        fixed,
        grp,
        group_parent: opt.groups.as_ref().map(|groups| groups.parent.clone()),
        m: mm,
    };
    let mut crossings = 0;
    let mut declared = 0;
    if segments > 0 && max_rank > 0 {
        (crossings, declared) = reduce_crossings(&mut g, nodes);
        let order = std::mem::take(&mut g.order);
        set_positions(&order, &mut g.pos);
        g.order = order;
    }
    if opt.order_only {
        // Points are (rank, cross-flow position) pairs.
        let at = position(&mut g, opt);
        for i in 0..real {
            nodes[i].x = at[i];
        }
        for ei in 0..m {
            let e = &mut edges[ei];
            let a = if e.reversed { e.head } else { e.tail };
            let b = if e.reversed { e.tail } else { e.head };
            let mut pts = vec![g.rank[a] as f64, at[a]];
            if !direct[ei] && first_dummy[ei] >= 0 {
                let d0 = first_dummy[ei] as usize;
                for d in d0..d0 + span[ei] - 1 {
                    pts.extend([g.rank[d] as f64, at[d]]);
                }
            }
            pts.extend([g.rank[b] as f64, at[b]]);
            e.points = pts;
        }
        return LayeredResult {
            width: 0.0,
            height: 0.0,
            crossings: Some(crossings),
            declared: Some(declared),
        };
    }
    if let (Some(efk), Some(etk)) = (&efk, &etk) {
        spread(&mut g, nodes, efk, etk);
    }
    let mut xs = position(&mut g, opt);
    if !opt.grid.is_some_and(|grid| grid > 0.0) {
        pull_to_held(&g, opt, &mut xs, &efh, &eth);
    }
    let empty = empty_ranks(&g);
    let empty_ref = empty.as_deref();
    if let (Some(efk), Some(etk)) = (&efk, &etk) {
        let free = free_ends(&g, efk, etk);
        align_labels(&g, nodes, &mut xs, &free, opt, empty_ref);
        settle(&mut g, nodes, &xs, efk, etk, &free, empty_ref);
        snap(&g, &mut xs, empty_ref, opt);
        for ei in 0..m {
            if direct[ei] {
                continue;
            }
            let e = &mut edges[ei];
            let a_dx = g.efd[first_seg[ei]];
            let b_dx = g.etd[last_seg[ei]];
            e.tail_dx = if e.reversed { b_dx } else { a_dx };
            e.head_dx = if e.reversed { a_dx } else { b_dx };
        }
    }
    align_ports(&g, &mut xs, empty_ref);
    let grid = match opt.grid {
        Some(grid) if grid > 0.0 => grid,
        _ => 0.0,
    };
    // In grid mode a label's line runs through the middle of a cell inside the label's box, and
    // the box itself sits on the grid: `label_at` holds the box's middle.
    let label_at = (grid != 0.0).then(|| on_grid(&mut g, nodes, &mut xs, &efh, &eth, grid));
    if grid != 0.0 {
        for ei in 0..m {
            if direct[ei] {
                continue;
            }
            let e = &mut edges[ei];
            let a_dx = g.efd[first_seg[ei]];
            let b_dx = g.etd[last_seg[ei]];
            e.tail_dx = if e.reversed { b_dx } else { a_dx };
            e.head_dx = if e.reversed { a_dx } else { b_dx };
        }
    }
    // A rank that holds nothing but the bends of edges is only there because some other edge has
    // a label or a twin. Its bends move onto the straight line between the ends of their edges,
    // and one that gets there is left out of the route.
    let mut on_line = vec![false; n];
    if let Some(empty) = empty_ref
        && !opt.tracks
    {
        let sep = if opt.apart { 0.0 } else { opt.edge_sep };
        straighten(&g, &mut xs, empty, &first_dummy, &span, sep, &mut on_line);
    }
    if !opt.tracks {
        past_labels(&g, &mut xs, &first_dummy, &span, opt.edge_sep, &mut on_line);
    }
    let G {
        left,
        right,
        kind,
        rank: rnk,
        ef,
        et,
        efd,
        etd,
        succ_start,
        pred_start,
        order,
        ..
    } = &g;
    let is_empty = |r: usize| empty_ref.is_some_and(|e| e[r] == 1);
    // An edge is cut where it passes a rank that holds something, and each piece crosses one gap.
    let mut piece_start = vec![0usize; m + 1];
    let mut pieces = (opt.tracks || (efk.is_some() && !opt.straight)).then(Pieces::default);
    let mut track_count = vec![0i64; max_rank + 1];
    if let Some(pieces) = pieces.as_mut() {
        for ei in 0..m {
            piece_start[ei] = pieces.from.len();
            if direct[ei] {
                continue;
            }
            let d0 = first_dummy[ei];
            let bends = if d0 < 0 {
                0..0
            } else {
                d0 as usize..d0 as usize + span[ei] - 1
            };
            // An edge that keeps a bend to stay clear of its twin is drawn through the bend, as it
            // is. So is one that has a bend left out in a rank of labels.
            let mut twin = false;
            for d in bends.clone() {
                let bare = is_empty(rnk[d]);
                if !opt.tracks && bare != on_line[d] {
                    twin = true;
                }
            }
            if twin {
                continue;
            }
            let port = edges[ei].port;
            let fs = first_seg[ei];
            let mut x = xs[ef[fs]] + efd[fs];
            let mut rank = rnk[ef[fs]];
            for d in bends {
                if is_empty(rnk[d]) {
                    continue;
                }
                pieces.from.push(x);
                pieces.to.push(xs[d]);
                pieces.rank.push(rank);
                pieces.lower.push(d as i64);
                pieces.port.push(port);
                x = xs[d];
                rank = rnk[d];
            }
            let ls = last_seg[ei];
            pieces.from.push(x);
            pieces.to.push(xs[et[ls]] + etd[ls]);
            pieces.rank.push(rank);
            pieces.lower.push(-1);
            pieces.port.push(port);
        }
        piece_start[m] = pieces.from.len();
    }
    // Ranks that hold only border ports or their pass-through dummies need little room of their own.
    let port_only = |r: usize, k: Kind| {
        let mut found = false;
        for i in layer_start[r]..layer_start[r + 1] {
            let ki = kind[order[i]];
            if ki == k {
                found = true;
            } else if ki != Kind::Dummy {
                return false;
            }
        }
        found
    };
    let start_ranks = if port_only(0, Kind::StartPort) {
        step as usize
    } else {
        0
    };
    let end_ranks = if port_only(max_rank, Kind::EndPort) {
        step as usize
    } else {
        0
    };
    // The longest way across that any edge travels in the gap below each rank.
    let mut run = vec![0.0; max_rank + 1];
    for e in 0..segments {
        let across = (xs[ef[e]] + efd[e] - xs[et[e]] - etd[e]).abs();
        if across > run[rnk[ef[e]]] {
            run[rnk[ef[e]]] = across;
        }
    }
    let mut band_top = vec![0.0; max_rank + 1];
    let mut band_bottom = vec![0.0; max_rank + 1];
    let stepf = step as f64;
    let usual = |r: usize| {
        (if r < start_ranks || r as i64 >= max_rank as i64 - end_ranks as i64 {
            opt.port_sep
        } else {
            opt.rank_sep
        }) / stepf
    };
    // The room under each rank. Edges that are not cut into pieces need more where they run far across.
    let mut gap_under = vec![0.0; max_rank + 1];
    for r in 0..max_rank {
        gap_under[r] = if pieces.is_some() {
            usual(r)
        } else {
            usual(r).max(((MAX_GAP * opt.rank_sep) / stepf).min(run[r] * MIN_SLOPE))
        };
    }
    // A rank between two ranks of nodes, which holds labels and bends only.
    let mut between = vec![true; max_rank + 1];
    for i in 0..real {
        between[rnk[i]] = false;
    }
    for r in 1..max_rank {
        // The grid skips the shift, not `tracks` (D682).
        if grid != 0.0 || !between[r] || (heads[r] != 1 && heads[r] != 2) {
            continue;
        }
        let shift = (opt.head_room.unwrap_or(0.0) / 2.0)
            .min(gap_under[if heads[r] == 1 { r - 1 } else { r }] / 2.0);
        gap_under[r - 1] += if heads[r] == 1 { -shift } else { shift };
        gap_under[r] += if heads[r] == 1 { shift } else { -shift };
    }
    // The rank that the pieces leaving each rank arrive at, past any that hold only bends, and the
    // room between the two, which grows to hold the gap's tracks or levels.
    let margin = if opt.tracks {
        mm.track_margin
    } else {
        mm.level_margin
    };
    let least_pitch = if opt.tracks {
        mm.track_pitch
    } else {
        mm.level_pitch
    };
    let most_pitch = if opt.tracks {
        mm.track_spread
    } else {
        mm.level_pitch
    };
    let mut below = vec![0usize; max_rank + 1];
    // Only an outer track next to a marked endpoint needs extra room. Reserve the graph's
    // theme-independent headRoom (D154) on that side of the gap.
    let mut marked: Option<Vec<u8>> =
        (opt.tracks && grid == 0.0 && opt.head_room.is_some_and(|h| h != 0.0 && !h.is_nan()))
            .then(|| vec![0u8; max_rank + 1]);
    let head_room = opt.head_room.unwrap_or(0.0);
    if let Some(pieces) = pieces.as_mut() {
        let mut room = vec![0.0; max_rank + 1];
        for r in 0..max_rank {
            if is_empty(r) {
                continue;
            }
            let mut next = r + 1;
            room[r] = gap_under[r];
            while next < max_rank && is_empty(next) {
                room[r] += gap_under[next];
                next += 1;
            }
            below[r] = next;
        }
        for k in 0..pieces.from.len() {
            let wide = (pieces.from[k] - pieces.to[k]).abs() > LEVEL_WIDE * room[pieces.rank[k]];
            pieces.wide.push(wide as u8);
        }
        let mut tall = vec![0.0; max_rank + 1];
        assign_tracks(pieces, &mut track_count, !opt.tracks, &room, &mut tall, &mm);
        if let Some(marked) = marked.as_mut() {
            mark_outer_heads(marked, pieces, &piece_start, edges, &track_count);
        }
        for r in 0..max_rank {
            if track_count[r] > 0 {
                let ends = marked.as_ref().map_or(0, |m| m[r]);
                let extra = f64::from((ends & 1) + (ends >> 1)) * head_room;
                gap_under[r] += (2.0 * margin + extra + (track_count[r] - 1) as f64 * least_pitch
                    - room[r])
                    .max(0.0);
            } else if tall[r] > 0.0 {
                gap_under[r] += ((MAX_GAP * opt.rank_sep).min(tall[r]) - room[r]).max(0.0);
            }
        }
    }
    room_for_ends(edges, rnk, &direct, empty_ref, &mut gap_under);
    if grid != 0.0 {
        for gap in gap_under.iter_mut().take(max_rank) {
            *gap = ceil_to(*gap, grid);
        }
    }
    let mut y = 0.0;
    for r in 0..=max_rank {
        let mut hh: f64 = 0.0;
        for i in layer_start[r]..layer_start[r + 1] {
            if h[order[i]] > hh {
                hh = h[order[i]];
            }
        }
        band_top[r] = y;
        band_bottom[r] = y + hh;
        y += hh + gap_under[r];
    }
    let height = y;
    // The part of its rank that an edge runs straight through at a bend or label. A bare bend
    // beside labels keeps to the middle half.
    let inset = |d: usize| {
        if kind[d] == Kind::Dummy && between[rnk[d]] && !opt.tracks {
            (band_bottom[rnk[d]] - band_top[rnk[d]]) / 4.0
        } else {
            0.0
        }
    };
    // Where a piece runs across its gap, or would on another track of its group: its tracks sit in
    // the middle of the gap, the first at the top.
    let track_at = |r: usize, count: i64, on_track: i64| {
        let top = band_bottom[r];
        let bottom = band_top[below[r]];
        let ends = marked.as_ref().map_or(0, |m| m[r]);
        let min = top + margin + f64::from(ends & 1) * head_room;
        let max = bottom - margin - f64::from(ends >> 1) * head_room;
        let pitch = if count > 1 {
            most_pitch.min((max - min).max(0.0) / (count - 1) as f64)
        } else {
            0.0
        };
        let track_width = (count - 1) as f64 * pitch;
        let first = min.max((max - track_width).min((top + bottom - track_width) / 2.0));
        if ends != 0 {
            first + on_track as f64 * pitch
        } else {
            (top + bottom) / 2.0 + (on_track as f64 - (count - 1) as f64 / 2.0) * pitch
        }
    };
    // In grid mode each track of a gap takes a row of its own, clear of the rows the ends use.
    let mut rows: HashMap<(usize, i64), Vec<f64>> = HashMap::new();
    let mut grid_track = |r: usize, count: i64, on_track: i64| {
        let list = rows.entry((r, count)).or_insert_with(|| {
            let mut list: Vec<f64> = Vec::new();
            let lo = band_bottom[r] + 1.5 * grid;
            let hi = band_top[below[r]] - 1.5 * grid;
            for t in 0..count {
                let at = mid_cell(track_at(r, count, t), grid).max(lo).min(hi);
                let t = t as usize;
                list.push(if t > 0 && at < list[t - 1] + grid {
                    list[t - 1] + grid
                } else {
                    at
                });
            }
            for t in (0..count as usize).rev() {
                if list[t] > hi {
                    list[t] = hi - (count as usize - 1 - t) as f64 * grid;
                }
            }
            list
        });
        list[on_track as usize]
    };
    let mut track_y = |pieces: &Pieces, piece: usize, on_track: i64| {
        let r = pieces.rank[piece];
        let count = if opt.tracks {
            track_count[r]
        } else {
            pieces.levels[piece]
        };
        if grid != 0.0 {
            grid_track(r, count, on_track)
        } else {
            track_at(r, count, on_track)
        }
    };
    // How far the rooms of the nodes reach each way.
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    for i in 0..n {
        if xs[i] - left[i] < min_x {
            min_x = xs[i] - left[i];
        }
        if xs[i] + right[i] > max_x {
            max_x = xs[i] + right[i];
        }
    }
    if grid != 0.0 {
        min_x = floor_to(min_x, grid);
        max_x = ceil_to(max_x, grid);
    }
    // Where edges spread along their nodes, a rank whose nodes only send edges on stands on one
    // line, and a rank whose nodes only receive them hangs from one. In any other rank the nodes
    // are centered.
    let mut arrives = vec![false; max_rank + 1];
    let mut leaves = vec![false; max_rank + 1];
    for i in 0..real {
        if kind[i] != Kind::Node || efk.is_none() {
            continue;
        }
        if pred_start[i + 1] > pred_start[i] {
            arrives[rnk[i]] = true;
        }
        if succ_start[i + 1] > succ_start[i] {
            leaves[rnk[i]] = true;
        }
    }
    for i in 0..real {
        let node = &mut nodes[i];
        let r = node.rank as usize;
        node.x = xs[i] - min_x;
        node.y = if kind[i] == Kind::Node && leaves[r] && !arrives[r] {
            band_bottom[r] - node.h / 2.0
        } else if kind[i] == Kind::Node && arrives[r] && !leaves[r] {
            band_top[r] + node.h / 2.0
        } else if grid != 0.0 {
            band_top[r]
                + floor_to((band_bottom[r] - band_top[r] - node.h) / 2.0, grid)
                + node.h / 2.0
        } else {
            (band_top[r] + band_bottom[r]) / 2.0
        };
    }
    for ei in 0..m {
        let e = &edges[ei];
        let first = &nodes[if e.reversed { e.head } else { e.tail }];
        let last = &nodes[if e.reversed { e.tail } else { e.head }];
        let mut pts = vec![
            first.x + if e.reversed { e.head_dx } else { e.tail_dx },
            first.y + first.h / 2.0,
        ];
        let d0 = first_dummy[ei];
        let has_pieces = pieces.is_some() && piece_start[ei + 1] > piece_start[ei];
        if let (true, Some(pieces)) = (has_pieces, pieces.as_ref()) {
            for k in piece_start[ei]..piece_start[ei + 1] {
                if pieces.track[k] >= 0 && (opt.tracks || pieces.wide[k] == 1) {
                    let across = track_y(pieces, k, pieces.track[k]);
                    pts.extend([pieces.from[k] - min_x, across, pieces.to[k] - min_x, across]);
                } else if pieces.track[k] > 0 {
                    // A short piece among levels runs straight until it is past the level before
                    // its own, and turns in one S from there.
                    let at = track_y(pieces, k, pieces.track[k] - 1);
                    pts.extend([pieces.from[k] - min_x, at]);
                }
                let d = pieces.lower[k];
                if d < 0 {
                    continue;
                }
                let d = d as usize;
                pts.extend([xs[d] - min_x, band_top[rnk[d]] + inset(d)]);
                if band_bottom[rnk[d]] > band_top[rnk[d]] {
                    pts.extend([xs[d] - min_x, band_bottom[rnk[d]] - inset(d)]);
                }
            }
        } else if d0 >= 0 {
            let d0 = d0 as usize;
            for d in d0..d0 + span[ei] - 1 {
                if on_line[d] {
                    continue;
                }
                let x = xs[d] - min_x;
                let top = band_top[rnk[d]];
                let bottom = band_bottom[rnk[d]];
                pts.extend([x, top + inset(d)]);
                if bottom > top {
                    pts.extend([x, bottom - inset(d)]);
                }
            }
        }
        pts.extend([
            last.x + if e.reversed { e.tail_dx } else { e.head_dx },
            last.y - last.h / 2.0,
        ]);
        let reversed = e.reversed;
        let (label_w, label_h) = (e.label_w, e.label_h);
        if reversed {
            let (mut i, mut j) = (0, pts.len() - 2);
            while i < j {
                pts.swap(i, j);
                pts.swap(i + 1, j + 1);
                i += 2;
                j -= 2;
            }
        }
        let ln = label_node[ei];
        let e = &mut edges[ei];
        if ln >= 0 {
            let ln = ln as usize;
            e.label_x = label_at.as_ref().map_or(xs[ln], |at| at[ln]) - min_x;
            e.label_y = (band_top[rnk[ln]] + band_bottom[rnk[ln]]) / 2.0;
            if grid != 0.0 {
                let top = band_top[rnk[ln]];
                e.label_y = top
                    + floor_to((band_bottom[rnk[ln]] - top - label_h) / 2.0, grid)
                    + label_h / 2.0;
            }
        } else if label_w > 0.0 {
            e.label_x = (pts[0] + pts[pts.len() - 2]) / 2.0;
            e.label_y = (pts[1] + pts[pts.len() - 1]) / 2.0;
        }
        e.points = pts;
    }
    plain(max_x - min_x, height)
}

// Edge-end labels sit beside an edge next to its ends, each in the stretch of gaps between its
// end's rank and the next rank that holds more than bends. A stretch too short for its labels
// grows, at the gap next to the end.
fn room_for_ends(
    edges: &[LEdge],
    rnk: &[usize],
    direct: &[bool],
    empty: Option<&[u8]>,
    gap_under: &mut [f64],
) {
    let room = |gap_under: &[f64], lo: usize, hi: usize| {
        let mut sum = 0.0;
        for gap in &gap_under[lo..hi] {
            sum += gap;
        }
        sum
    };
    let grow = |gap_under: &mut [f64], lo: usize, hi: usize, need: f64, at: usize| {
        let short = need - room(gap_under, lo, hi);
        if short > 0.0 {
            gap_under[at] += short;
        }
    };
    // The labels at the ends below and above each node may have to stand one past the other, so
    // each end makes room for all of them.
    let mut below: HashMap<usize, f64> = HashMap::new();
    let mut above: HashMap<usize, f64> = HashMap::new();
    let add = |m: &mut HashMap<usize, f64>, node: usize, v: f64| {
        if v > 0.0 {
            *m.entry(node).or_insert(0.0) += v;
        }
    };
    for (ei, e) in edges.iter().enumerate() {
        if direct[ei] {
            continue;
        }
        add(
            &mut below,
            if e.reversed { e.head } else { e.tail },
            if e.reversed { e.head_end } else { e.tail_end },
        );
        add(
            &mut above,
            if e.reversed { e.tail } else { e.head },
            if e.reversed { e.tail_end } else { e.head_end },
        );
    }
    let is_empty = |r: usize| empty.is_some_and(|e| e[r] == 1);
    for (ei, e) in edges.iter().enumerate() {
        if direct[ei] || (e.tail_end <= 0.0 && e.head_end <= 0.0) {
            continue;
        }
        let a = if e.reversed { e.head } else { e.tail };
        let b = if e.reversed { e.tail } else { e.head };
        let ra = rnk[a];
        let rb = rnk[b];
        // Every edge runs from a lower rank to a higher one once `orient` has run.
        if rb <= ra {
            continue;
        }
        let upper = below.get(&a).copied().unwrap_or(0.0);
        let lower = above.get(&b).copied().unwrap_or(0.0);
        let mut next = ra + 1;
        while next < rb && is_empty(next) {
            next += 1;
        }
        let mut prev = rb - 1;
        while prev > ra && is_empty(prev) {
            prev -= 1;
        }
        if next == rb {
            grow(gap_under, ra, rb, upper + lower, ra);
        } else {
            grow(gap_under, ra, next, upper, ra);
            grow(gap_under, prev, rb, lower, rb - 1);
        }
    }
}

// Grid helpers: `drop_noise` drops float noise so that values that agree keep agreeing,
// `floor_to`/`ceil_to` round to the grid, `edge_on` puts a box edge on it and `mid_cell` puts a
// line in the middle of a cell (ties go up, so equal inputs give equal cells).
fn drop_noise(v: f64) -> f64 {
    js_round(v * 1e6) / 1e6
}

/// Rounds down to the grid.
pub fn floor_to(v: f64, grid: f64) -> f64 {
    grid * drop_noise(v / grid).floor()
}

fn ceil_to(v: f64, grid: f64) -> f64 {
    grid * drop_noise(v / grid).ceil()
}

/// Puts a box edge on the grid.
pub fn edge_on(v: f64, grid: f64) -> f64 {
    grid * js_round(drop_noise(v / grid))
}

/// Puts a line in the middle of a grid cell.
pub fn mid_cell(v: f64, grid: f64) -> f64 {
    grid * (js_round(drop_noise(v / grid - 0.5)) + 0.5)
}

// Puts the cross-flow positions on the grid: box edges on it, bends and port nodes on the middle
// of a cell, and each edge end on a cell of its own along its node's side. Returns the middle of
// each label's box.
fn on_grid(
    g: &mut G,
    nodes: &[LNode],
    xs: &mut [f64],
    efh: &[u8],
    eth: &[u8],
    grid: f64,
) -> Vec<f64> {
    let n = g.n;
    let was = xs.to_vec();
    let mut label_at = vec![0.0; n];
    for i in 0..n {
        if g.kind[i] == Kind::Label {
            xs[i] = mid_cell(was[i], grid);
            label_at[i] = edge_on(xs[i] - g.w[i] / 2.0, grid) + g.w[i] / 2.0;
        } else if g.w[i] > 0.0 {
            xs[i] = edge_on(was[i] - g.w[i] / 2.0, grid) + g.w[i] / 2.0;
        } else {
            xs[i] = mid_cell(was[i], grid);
        }
    }
    let pitch = grid.max(edge_on(g.m.port_pitch, grid));
    for v in 0..g.real {
        if g.w[v] <= 0.0 || nodes[v].kind != Kind::Node {
            continue;
        }
        // The box itself, not the room laid out for it.
        let half = (g.w[v] / 2.0).min(nodes[v].span / 2.0 + g.m.corner);
        let lo = xs[v] - half + 1.5 * grid;
        let hi = lo.max(xs[v] + half - 1.5 * grid);
        for side in 0..2 {
            let (start, list) = if side == 0 {
                (&g.pred_start, &g.pred_e)
            } else {
                (&g.succ_start, &g.succ_e)
            };
            let mut ends: Vec<usize> = list[start[v]..start[v + 1]].to_vec();
            if ends.is_empty() {
                continue;
            }
            let (dx, held) = if side == 0 {
                (&mut g.etd, eth)
            } else {
                (&mut g.efd, efh)
            };
            let want = |e: usize, dx: &[f64]| mid_cell(was[v] + dx[e], grid);
            sort_by(&mut ends, |&a, &b| {
                cmp(want(a, dx) - want(b, dx))
                    .then(cmp(dx[a] - dx[b]))
                    .then(a.cmp(&b))
            });
            // A held end moves with its node: its offset leads to a cell the caller placed.
            let fixed: Vec<bool> = ends.iter().map(|&e| held[e] == 1).collect();
            let mut at: Vec<f64> = ends
                .iter()
                .enumerate()
                .map(|(i, &e)| {
                    if fixed[i] {
                        xs[v] + dx[e]
                    } else {
                        want(e, dx).max(lo).min(hi)
                    }
                })
                .collect();
            spread_on_grid(&mut at, &fixed, lo, hi, pitch, grid);
            for (i, &e) in ends.iter().enumerate() {
                dx[e] = at[i] - xs[v];
            }
        }
    }
    label_at
}

// Spreads the ends along one side, in order, between the cells `lo` and `hi`: at `pitch` where
// every free end fits between the held ones, else one cell apart.
fn spread_on_grid(at: &mut [f64], fixed: &[bool], lo: f64, hi: f64, pitch: f64, grid: f64) {
    let fits = |step: f64| {
        let mut fit = at.to_vec();
        for i in 1..fit.len() {
            if !fixed[i] && fit[i] < fit[i - 1] + step {
                fit[i] = fit[i - 1] + step;
            }
        }
        let mut ok = true;
        for i in (0..fit.len()).rev() {
            if fixed[i] {
                continue;
            }
            let cap = if i + 1 < fit.len() {
                hi.min(fit[i + 1] - step)
            } else {
                hi
            };
            fit[i] = fit[i].min(cap);
            if fit[i] < lo || (i > 0 && fit[i] < fit[i - 1] + step) {
                ok = false;
            }
        }
        (fit, ok)
    };
    let wide = (pitch > grid).then(|| fits(pitch));
    let fit = match wide {
        Some((fit, true)) => fit,
        _ => fits(grid).0,
    };
    for i in 0..at.len() {
        if !fixed[i] {
            at[i] = lo.max(hi.min(fit[i]));
        }
    }
}

/// Reverses the edges that close a cycle, found by depth-first search (#1215, D717). The search
/// starts from the sources, in the order their first edge was written, then from the nodes not yet
/// reached, in declaration order: a node declared before the edge into it no longer becomes the
/// top of its cycle, and a cycle with no source is oriented from its node declared first, as
/// before. An acyclic graph has no edge to reverse, so the order of the roots does not change it.
pub fn orient(nodes: &[LNode], edges: &mut [LEdge]) {
    let n = nodes.len();
    let m = edges.len();
    let mut start = vec![0usize; n + 1];
    // Set for a node with an incoming edge: not a source.
    let mut fed = vec![false; n];
    for e in edges.iter_mut() {
        e.reversed = nodes[e.head].kind == Kind::StartPort || nodes[e.tail].kind == Kind::EndPort;
        if !e.reversed {
            start[e.tail + 1] += 1;
            fed[e.head] = true;
        }
    }
    for i in 0..n {
        start[i + 1] += start[i];
    }
    let mut out = vec![0usize; start[n]];
    {
        let mut fill = start[..n].to_vec();
        for (i, e) in edges.iter().enumerate() {
            if !e.reversed {
                out[fill[e.tail]] = i;
                fill[e.tail] += 1;
            }
        }
    }
    let mut state = vec![0u8; n];
    let mut cursor = start[..n].to_vec();
    let mut stack = Vec::new();
    // The sources first, in the order of their first edge, then every node not yet reached.
    for k in 0..m + n {
        let root = if k < m { edges[k].tail } else { k - m };
        if state[root] != 0 || (k < m && fed[root]) {
            continue;
        }
        stack.push(root);
        state[root] = 1;
        while let Some(&v) = stack.last() {
            if cursor[v] < start[v + 1] {
                let e = &mut edges[out[cursor[v]]];
                cursor[v] += 1;
                let w = e.head;
                if state[w] == 1 {
                    e.reversed = true;
                } else if state[w] == 0 {
                    state[w] = 1;
                    stack.push(w);
                }
            } else {
                state[v] = 2;
                stack.pop();
            }
        }
    }
}

/// Longest-path ranking, then each node moved towards the side that has more edges.
pub fn rank(nodes: &mut [LNode], edges: &[LEdge], step: i32) {
    let n = nodes.len();
    let m = edges.len();
    let mut from = vec![0usize; m];
    let mut to = vec![0usize; m];
    let mut len = vec![0i32; m];
    let mut out_start = vec![0usize; n + 1];
    let mut in_start = vec![0usize; n + 1];
    for (i, e) in edges.iter().enumerate() {
        let a = if e.reversed { e.head } else { e.tail };
        let b = if e.reversed { e.tail } else { e.head };
        from[i] = a;
        to[i] = b;
        // Stored in an Int32Array upstream: `Math.max` passes NaN on, and ToInt32 wraps.
        len[i] = to_int32(
            if e.minlen.is_nan() {
                f64::NAN
            } else {
                1f64.max(e.minlen)
            } * step as f64,
        );
        out_start[a + 1] += 1;
        in_start[b + 1] += 1;
    }
    for i in 0..n {
        out_start[i + 1] += out_start[i];
        in_start[i + 1] += in_start[i];
    }
    let mut out_e = vec![0usize; m];
    let mut in_e = vec![0usize; m];
    {
        let mut of = out_start[..n].to_vec();
        let mut inf = in_start[..n].to_vec();
        for i in 0..m {
            out_e[of[from[i]]] = i;
            of[from[i]] += 1;
            in_e[inf[to[i]]] = i;
            inf[to[i]] += 1;
        }
    }
    let mut r = vec![0i32; n];
    // Start ports go above every node later, so they don't push their targets down a rank.
    for i in 0..n {
        if nodes[i].kind == Kind::StartPort {
            r[i] = -step;
        }
    }
    let mut indeg: Vec<usize> = (0..n).map(|i| in_start[i + 1] - in_start[i]).collect();
    let mut topo = vec![0usize; n];
    let mut count = 0;
    for i in 0..n {
        if indeg[i] == 0 {
            topo[count] = i;
            count += 1;
        }
    }
    let mut q = 0;
    while q < count {
        let v = topo[q];
        for k in out_start[v]..out_start[v + 1] {
            let ei = out_e[k];
            let w = to[ei];
            // Sums are doubles upstream, wrapped only where an Int32Array stores them.
            if r[v] as i64 + len[ei] as i64 > r[w] as i64 {
                r[w] = (r[v] as i64 + len[ei] as i64) as i32;
            }
            indeg[w] -= 1;
            if indeg[w] == 0 {
                topo[count] = w;
                count += 1;
            }
        }
        q += 1;
    }
    // Longest-path ranking leaves loosely attached nodes far from their neighbours.
    for _pass in 0..8 {
        let mut changed = false;
        for q in (0..count).rev() {
            let v = topo[q];
            let ins = in_start[v + 1] - in_start[v];
            let outs = out_start[v + 1] - out_start[v];
            if ins == 0 && outs == 0 {
                continue;
            }
            let mut lo: Option<i64> = None;
            let mut hi: Option<i64> = None;
            for &ei in &in_e[in_start[v]..in_start[v + 1]] {
                let c = r[from[ei]] as i64 + len[ei] as i64;
                lo = Some(lo.map_or(c, |l| l.max(c)));
            }
            for &ei in &out_e[out_start[v]..out_start[v + 1]] {
                let c = r[to[ei]] as i64 - len[ei] as i64;
                hi = Some(hi.map_or(c, |h| h.min(c)));
            }
            let mut next = r[v] as i64;
            if let (true, Some(hi)) = (outs > ins, hi) {
                next = hi;
            } else if let (true, Some(lo)) = (ins > outs, lo) {
                next = lo;
            }
            if next != r[v] as i64 {
                r[v] = next as i32;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let mut min = i32::MAX;
    let mut max = i32::MIN;
    let mut start_ports = false;
    for i in 0..n {
        let kind = nodes[i].kind;
        if kind == Kind::StartPort {
            start_ports = true;
        }
        if kind == Kind::StartPort || kind == Kind::EndPort {
            continue;
        }
        min = min.min(r[i]);
        max = max.max(r[i]);
    }
    if min == i32::MAX {
        min = 0;
        max = 0;
    }
    for i in 0..n {
        if nodes[i].kind == Kind::StartPort {
            r[i] = min - step;
        } else if nodes[i].kind == Kind::EndPort {
            r[i] = max + step;
        }
    }
    if start_ports {
        min -= step;
    }
    for i in 0..n {
        nodes[i].rank = r[i] - min;
    }
}

// The ends of edges that may move along one side of a node (0 the side its edges arrive at, 1
// the other), ordered by their opposite nodes to avoid crossings. `ids` receives the ends;
// `room` receives their minimum gaps. Returns the sum of the gaps.
fn side_ends(
    g: &G,
    v: usize,
    side: usize,
    span: f64,
    kinds: &[u8],
    ids: &mut Vec<usize>,
    room: &mut Vec<f64>,
) -> f64 {
    let (start, list, other) = if side == 0 {
        (&g.pred_start, &g.pred_e, &g.ef)
    } else {
        (&g.succ_start, &g.succ_e, &g.et)
    };
    for &e in &list[start[v]..start[v + 1]] {
        if kinds[e] != HELD {
            ids.push(e);
        }
    }
    if ids.len() < 2 {
        return 0.0;
    }
    let pos = &g.pos;
    sort_by(ids, |&a, &b| {
        pos[other[a]].cmp(&pos[other[b]]).then(a.cmp(&b))
    });
    let fill = |room: &mut Vec<f64>, share: &dyn Fn(bool, bool) -> f64| {
        let mut total = 0.0;
        room.clear();
        room.push(0.0);
        for k in 1..ids.len() {
            let same = kinds[ids[k]] == kinds[ids[k - 1]];
            let r = share(same && kinds[ids[k]] == LEAVES, same);
            room.push(r);
            total += r;
        }
        total
    };
    let mut total = fill(room, &|_, _| 1.0);
    if span / total < g.m.min_pitch {
        total = fill(room, &|leaves, _| if leaves { 0.5 } else { 1.0 });
    }
    if span / total < g.m.min_pitch {
        total = fill(room, &|_, same| if same { 0.0 } else { 1.0 });
    }
    if total == 0.0 {
        return 0.0;
    }
    let pitch = g.m.port_pitch.min(span / total);
    for r in room.iter_mut().skip(1) {
        *r *= pitch;
    }
    total * pitch
}

// Gives the edges that meet one side of a node places of their own along it, around its middle.
fn spread(g: &mut G, nodes: &[LNode], efk: &[u8], etk: &[u8]) {
    for v in 0..g.real {
        let span = nodes[v].span.min(g.w[v]);
        if span <= 0.0 || nodes[v].kind != Kind::Node {
            continue;
        }
        for side in 0..2 {
            let mut ids = Vec::new();
            let mut room = Vec::new();
            let total = side_ends(
                g,
                v,
                side,
                span,
                if side == 0 { etk } else { efk },
                &mut ids,
                &mut room,
            );
            if total == 0.0 {
                continue;
            }
            let dx = if side == 0 { &mut g.etd } else { &mut g.efd };
            let mut at = -total / 2.0;
            for k in 0..ids.len() {
                at += room[k];
                dx[ids[k]] = at;
            }
        }
    }
}

// The segment of an edge that reaches the next point held in place, on the way up from segment
// `e` (side 0) or down: past the bends in ranks that hold nothing else.
fn follow(g: &G, empty: Option<&[u8]>, mut e: usize, side: usize) -> usize {
    let Some(empty) = empty else {
        return e;
    };
    for _ in 0..100000 {
        let u = if side == 0 { g.ef[e] } else { g.et[e] };
        if g.kind[u] != Kind::Dummy || empty[g.rank[u]] == 0 {
            break;
        }
        e = if side == 0 {
            g.pred_e[g.pred_start[u]]
        } else {
            g.succ_e[g.succ_start[u]]
        };
    }
    e
}

// Aligns border ports with the ends on their nodes so edges run straight across the gap. Leaves
// a rank alone unless every port can move without passing or meeting its neighbors.
fn align_ports(g: &G, xs: &mut [f64], empty: Option<&[u8]>) {
    for (r, kind) in [(0, Kind::StartPort), (g.max_rank, Kind::EndPort)] {
        let s = g.layer_start[r];
        let end = g.layer_start[r + 1];
        let mut to: Vec<f64> = Vec::new();
        for i in s..end {
            let v = g.order[i];
            let start = kind == Kind::StartPort;
            let degree = if start {
                g.succ_start[v + 1] - g.succ_start[v]
            } else {
                g.pred_start[v + 1] - g.pred_start[v]
            };
            if g.kind[v] != kind || degree != 1 {
                break;
            }
            let e = follow(
                g,
                empty,
                if start {
                    g.succ_e[g.succ_start[v]]
                } else {
                    g.pred_e[g.pred_start[v]]
                },
                if start { 1 } else { 0 },
            );
            let at = if start {
                xs[g.et[e]] + g.etd[e]
            } else {
                xs[g.ef[e]] + g.efd[e]
            };
            if let Some(&last) = to.last()
                && at < last + TWIN
            {
                break;
            }
            to.push(at);
        }
        if to.is_empty() || to.len() != end - s {
            continue;
        }
        for i in s..end {
            xs[g.order[i]] = to[i - s];
        }
    }
}

// How many ends that may move along it each node has on the side its edges arrive at, and on
// the other.
fn free_ends(g: &G, efk: &[u8], etk: &[u8]) -> [Vec<i32>; 2] {
    let mut free = [vec![0i32; g.n], vec![0i32; g.n]];
    for e in 0..g.ef.len() {
        if etk[e] != HELD {
            free[0][g.et[e]] += 1;
        }
        if efk[e] != HELD {
            free[1][g.ef[e]] += 1;
        }
    }
    free
}

/// How far along the flow the handles of a plain S reach, as a share of the way it travels
/// along it. Half gives an even S; one that runs far across turns sooner, down to a quarter.
pub fn ease(across: f64, along: f64) -> f64 {
    let a = across.abs();
    let a = if a == 0.0 || a.is_nan() { 1.0 } else { a };
    0.25f64.max(0.5f64.min((4.0 * along.abs()) / a))
}

// Brings the labels and bends of each edge into line with an end of the edge, so that it runs
// straight from that end and turns once, at the other.
fn align_labels(
    g: &G,
    nodes: &[LNode],
    xs: &mut [f64],
    free: &[Vec<i32>; 2],
    opt: &LayeredOptions,
    empty: Option<&[u8]>,
) {
    let sep = opt.edge_sep;
    let G {
        n,
        real,
        max_rank,
        kind,
        rank: rnk,
        w,
        left,
        right,
        ef,
        et,
        efd,
        etd,
        succ_start,
        succ_e,
        pred_start,
        pred_e,
        layer_start,
        order,
        pos,
        ..
    } = g;
    let placed = |v: usize| {
        kind[v] == Kind::Label || (kind[v] == Kind::Dummy && !empty.is_some_and(|e| e[rnk[v]] == 1))
    };
    // Where segment `e` ends on the way up (side 0) or down, and how many ends share that side of
    // the node there.
    let end = |xs: &[f64], e: usize, side: usize| -> (f64, i32) {
        let u = if side == 0 { ef[e] } else { et[e] };
        let x = if side == 0 {
            xs[u] + efd[e]
        } else {
            xs[u] + etd[e]
        };
        (
            x,
            if u < *real && nodes[u].kind == Kind::Node {
                free[1 - side][u]
            } else {
                0
            },
        )
    };
    // The room the neighbours in its rank leave a label or bend. A label or bend has no bias of its
    // own; a neighbour's room reaches towards it.
    let room = |xs: &[f64], v: usize| -> (f64, f64) {
        let s = layer_start[rnk[v]];
        let i = s + pos[v] as usize;
        let clear = |other: usize, reach: f64| {
            reach + w[v] / 2.0 + gap_between(kind[other], kind[v], opt.node_sep, sep)
        };
        (
            if i > s {
                xs[order[i - 1]] + clear(order[i - 1], right[order[i - 1]])
            } else {
                f64::NEG_INFINITY
            },
            if i + 1 < layer_start[rnk[v] + 1] {
                xs[order[i + 1]] - clear(order[i + 1], left[order[i + 1]])
            } else {
                f64::INFINITY
            },
        )
    };
    // The place between `lo` and `hi` that is in line with one of two ends, or else nearest the first choice.
    let choose = |x: f64, up: (f64, i32), down: (f64, i32), lo: f64, hi: f64| {
        let up_first = if up.1 != down.1 {
            up.1 < down.1
        } else {
            (up.0 - x).abs() <= (down.0 - x).abs()
        };
        let choices = if up_first {
            [up.0, down.0]
        } else {
            [down.0, up.0]
        };
        choices
            .into_iter()
            .find(|&c| c >= lo && c <= hi)
            .unwrap_or_else(|| lo.max(hi.min(choices[0])))
    };
    let mut done = vec![false; *n];
    let mut chain: Vec<usize> = Vec::new();
    for r in 1..*max_rank {
        for i in layer_start[r]..layer_start[r + 1] {
            if !placed(order[i]) || done[order[i]] {
                continue;
            }
            // The edge's labels and bends from its first node to its last, and the room they share.
            let mut top = order[i];
            while is_dummy(kind[ef[pred_e[pred_start[top]]]]) {
                top = ef[pred_e[pred_start[top]]];
            }
            let mut bottom = top;
            let mut lo = f64::NEG_INFINITY;
            let mut hi = f64::INFINITY;
            chain.clear();
            let mut d = top;
            while is_dummy(kind[d]) {
                bottom = d;
                if placed(d) {
                    done[d] = true;
                    chain.push(d);
                    let (least, most) = room(xs, d);
                    if least > lo {
                        lo = least;
                    }
                    if most < hi {
                        hi = most;
                    }
                }
                d = et[succ_e[succ_start[d]]];
            }
            if lo <= hi {
                let x = choose(
                    xs[chain[0]],
                    end(xs, pred_e[pred_start[top]], 0),
                    end(xs, succ_e[succ_start[bottom]], 1),
                    lo,
                    hi,
                );
                for &d in &chain {
                    xs[d] = x;
                }
                continue;
            }
            for &d in &chain {
                let (least, most) = room(xs, d);
                if least > most {
                    continue;
                }
                let up = end(xs, follow(g, empty, pred_e[pred_start[d]], 0), 0);
                let down = end(xs, follow(g, empty, succ_e[succ_start[d]], 1), 1);
                xs[d] = choose(xs[d], up, down, least, most);
            }
        }
    }
}

struct Side {
    v: usize,
    side: usize,
    span: f64,
    ids: Vec<usize>,
    room: Vec<f64>,
    all: Vec<usize>,
}

// Once the nodes have their places, moves an end along its side when that lets its edge run
// straight. Any other end leans towards the point its edge runs to, where its side is long
// enough, and an end with a side to itself stays in the middle.
fn settle(
    g: &mut G,
    nodes: &[LNode],
    xs: &[f64],
    efk: &[u8],
    etk: &[u8],
    free: &[Vec<i32>; 2],
    empty: Option<&[u8]>,
) {
    let mm = g.m;
    // Where the end of segment `e` on node `v` should be, from the middle of its side.
    let wanted = |g: &G, e: usize, side: usize, v: usize, span: f64, again: bool| -> f64 {
        if free[side][v] < 2 {
            return 0.0;
        }
        let e = follow(g, empty, e, side);
        let u = if side == 0 { g.ef[e] } else { g.et[e] };
        let point = if side == 0 {
            xs[u] + g.efd[e]
        } else {
            xs[u] + g.etd[e]
        };
        // Once the other end has its place, this one comes into line with it if it can.
        if again && (point - xs[v]).abs() <= span / 2.0 + IN_LINE {
            return (-span / 2.0).max((span / 2.0).min(point - xs[v]));
        }
        // The part of the other side that its end may move along, if it may move.
        let mut middle = point;
        let mut width = 0.0;
        if u < g.real
            && nodes[u].kind == Kind::Node
            && (if side == 0 { efk } else { etk })[e] != HELD
            && free[1 - side][u] >= 2
        {
            width = 0f64.max(nodes[u].span.min(g.w[u]));
            if width > 0.0 {
                middle = xs[u];
            }
        }
        let lo = (xs[v] - span / 2.0).max(middle - width / 2.0);
        let hi = (xs[v] + span / 2.0).min(middle + width / 2.0);
        // Two sides with no part in line: the end leans towards the other, if its side is long enough.
        if lo > hi + IN_LINE {
            let lean = 0f64.max(span / 2.0 - mm.lean_clear);
            return (-lean).max(lean.min(point - xs[v]));
        }
        // Both ends settle on one place in the part the two sides share: nearer the middle of the narrower.
        let place = (xs[v] * width + middle * span) / (width + span);
        lo.max(hi.min(place)) - xs[v]
    };
    // End order and spacing stay fixed across passes; held ends divide free ends into runs.
    let mut sides: Vec<Side> = Vec::new();
    for v in 0..g.real {
        let span = nodes[v].span.min(g.w[v]);
        if span <= 0.0 || nodes[v].kind != Kind::Node {
            continue;
        }
        for side in 0..2 {
            let mut ids = Vec::new();
            let mut room = Vec::new();
            side_ends(
                g,
                v,
                side,
                span,
                if side == 0 { etk } else { efk },
                &mut ids,
                &mut room,
            );
            if ids.is_empty() {
                continue;
            }
            if ids.len() == 1 {
                room = vec![0.0];
            }
            let (other, start, list) = if side == 0 {
                (&g.ef, &g.pred_start, &g.pred_e)
            } else {
                (&g.et, &g.succ_start, &g.succ_e)
            };
            let mut all: Vec<usize> = list[start[v]..start[v + 1]].to_vec();
            let pos = &g.pos;
            sort_by(&mut all, |&a, &b| {
                pos[other[a]].cmp(&pos[other[b]]).then(a.cmp(&b))
            });
            sides.push(Side {
                v,
                side,
                span,
                ids,
                room,
                all,
            });
        }
    }
    // The ends of an edge follow each other, so the nodes are gone over until none moves.
    let mut moved = true;
    let mut pass = 0;
    while moved && pass < 6 {
        moved = false;
        for Side {
            v,
            side,
            span,
            ids,
            room,
            all,
        } in &sides
        {
            let (v, side, span) = (*v, *side, *span);
            let kinds = if side == 0 { etk } else { efk };
            let mut k = 0;
            let mut lo = -span / 2.0;
            for i in 0..=all.len() {
                let held = i < all.len() && kinds[all[i]] == HELD;
                if i < all.len() && !held {
                    continue;
                }
                // Free ends since the last held end occupy ids[k..k + size).
                let mut size = 0;
                let mut j = i as isize - 1;
                while j >= 0 && kinds[all[j as usize]] != HELD {
                    size += 1;
                    j -= 1;
                }
                let hi = if held {
                    (if side == 0 { &g.etd } else { &g.efd })[all[i]] - mm.port_pitch
                } else {
                    span / 2.0
                };
                if size > 0 {
                    // Isotonic fitting preserves order and spacing by pooling neighbours that are too close.
                    let mut sum: Vec<f64> = Vec::new();
                    let mut count: Vec<i32> = Vec::new();
                    let mut before = 0.0;
                    for j in 0..size {
                        if j > 0 {
                            before += room[k + j];
                        }
                        sum.push(wanted(g, ids[k + j], side, v, span, pass > 0) - before);
                        count.push(1);
                        // Keep ends together when spacing forced them to share a place.
                        let mut together = j > 0 && room[k + j] == 0.0;
                        while sum.len() > 1
                            && (together
                                || sum[sum.len() - 2] / count[count.len() - 2] as f64
                                    > sum[sum.len() - 1] / count[count.len() - 1] as f64)
                        {
                            together = false;
                            let top = sum.pop().unwrap_or(0.0);
                            let pooled = count.pop().unwrap_or(0);
                            *sum.last_mut().expect("two or more") += top;
                            *count.last_mut().expect("two or more") += pooled;
                        }
                    }
                    let total = before;
                    let mut j = 0;
                    before = 0.0;
                    let dx = if side == 0 { &mut g.etd } else { &mut g.efd };
                    for b in 0..sum.len() {
                        // Center the run if it cannot fit between held ends.
                        let level = if hi - total < lo {
                            (lo + hi - total) / 2.0
                        } else {
                            lo.max((hi - total).min(sum[b] / count[b] as f64))
                        };
                        for _ in 0..count[b] {
                            if j > 0 {
                                before += room[k + j];
                            }
                            if (dx[ids[k + j]] - level - before).abs() > 0.01 {
                                moved = true;
                            }
                            dx[ids[k + j]] = level + before;
                            j += 1;
                        }
                    }
                    k += size;
                }
                if held {
                    lo = (if side == 0 { &g.etd } else { &g.efd })[all[i]] + mm.port_pitch;
                }
            }
        }
        pass += 1;
    }
}

// Brings edges that are nearly straight into line, by moving a node or bend a little across the
// flow along with everything it is in line with already, where the nodes beside them leave room.
fn snap(g: &G, xs: &mut [f64], empty: Option<&[u8]>, opt: &LayeredOptions) {
    let G {
        n,
        kind,
        rank: rnk,
        ef,
        et,
        efd,
        etd,
        layer_start,
        order,
        pos,
        m: mm,
        ..
    } = g;
    let passed = |u: usize| empty.is_some_and(|e| kind[u] == Kind::Dummy && e[rnk[u]] == 1);
    // Each edge from one point that is held in place to the next.
    let mut a = Vec::new();
    let mut b = Vec::new();
    let mut da = Vec::new();
    let mut db = Vec::new();
    for e in 0..ef.len() {
        if passed(ef[e]) {
            continue;
        }
        let f = follow(g, empty, e, 1);
        a.push(ef[e]);
        b.push(et[f]);
        da.push(efd[e]);
        db.push(etd[f]);
    }
    let off = |xs: &[f64], k: usize| xs[b[k]] + db[k] - xs[a[k]] - da[k];
    // The nodes in line with each other move as one.
    let mut block: Vec<usize> = (0..*n).collect();
    let mut members: Vec<Vec<usize>> = (0..*n).map(|i| vec![i]).collect();
    let join = |block: &mut Vec<usize>, members: &mut Vec<Vec<usize>>, x: usize, y: usize| {
        let mut keep = block[x];
        let mut drop = block[y];
        if keep == drop {
            return;
        }
        if members[keep].len() < members[drop].len() {
            std::mem::swap(&mut keep, &mut drop);
        }
        let moved = std::mem::take(&mut members[drop]);
        for &v in &moved {
            block[v] = keep;
        }
        members[keep].extend(moved);
    };
    let mut near = Vec::new();
    for k in 0..a.len() {
        let d = off(xs, k).abs();
        if d < 0.01 {
            join(&mut block, &mut members, a[k], b[k]);
        } else if d <= mm.bend_snap {
            near.push(k);
        }
    }
    if near.is_empty() {
        return;
    }
    {
        let xs: &[f64] = xs;
        sort_by(&mut near, |&x, &y| {
            cmp(off(xs, x).abs() - off(xs, y).abs()).then(x.cmp(&y))
        });
    }
    // The room between `v` and its neighbour `w` on `side` (-1 left, 1 right).
    let gap =
        |v: usize, w: usize, side: i32| half_room(g, opt, v, side) + half_room(g, opt, w, -side);
    // Whether every node of a block can move by `shift` and keep its room from those beside it.
    let free = |xs: &[f64], block: &[usize], members: &[Vec<usize>], id: usize, shift: f64| {
        for &v in &members[id] {
            let s = layer_start[rnk[v]];
            let end = layer_start[rnk[v] + 1];
            let i = s + pos[v] as usize;
            if i > s
                && block[order[i - 1]] != id
                && xs[v] + shift - xs[order[i - 1]] < gap(v, order[i - 1], -1) - 0.01
            {
                return false;
            }
            if i + 1 < end
                && block[order[i + 1]] != id
                && xs[order[i + 1]] - xs[v] - shift < gap(v, order[i + 1], 1) - 0.01
            {
                return false;
            }
        }
        true
    };
    for k in near {
        let d = off(xs, k);
        if d.abs() < 0.01 {
            join(&mut block, &mut members, a[k], b[k]);
            continue;
        }
        if d.abs() > mm.bend_snap || block[a[k]] == block[b[k]] {
            continue;
        }
        // The smaller of the two blocks moves, if it can; else the other.
        let upper = block[a[k]];
        let lower = block[b[k]];
        let first = if members[upper].len() <= members[lower].len() {
            upper
        } else {
            lower
        };
        for id in [first, if first == upper { lower } else { upper }] {
            let shift = if id == upper { d } else { -d };
            if d.abs() > mm.snap && !members[id].iter().all(|&v| kind[v] == Kind::Dummy) {
                continue;
            }
            if !free(xs, &block, &members, id, shift) {
                continue;
            }
            for &v in &members[id] {
                xs[v] += shift;
            }
            join(&mut block, &mut members, a[k], b[k]);
            break;
        }
    }
}

// Marks the ranks that hold nothing but the bends of edges, if there are any.
fn empty_ranks(g: &G) -> Option<Vec<u8>> {
    let mut empty = vec![0u8; g.max_rank + 1];
    let mut any = false;
    for r in 1..g.max_rank {
        let range = g.layer_start[r]..g.layer_start[r + 1];
        let only =
            !range.is_empty() && range.into_iter().all(|i| g.kind[g.order[i]] == Kind::Dummy);
        if only {
            empty[r] = 1;
            any = true;
        }
    }
    any.then_some(empty)
}

// A gap can contain pieces of long edges. Count a marker only at the piece touching its node,
// and only if its track is the one nearest that node.
fn mark_outer_heads(
    marked: &mut [u8],
    pieces: &Pieces,
    starts: &[usize],
    edges: &[LEdge],
    counts: &[i64],
) {
    for (i, edge) in edges.iter().enumerate() {
        let first = starts[i];
        let last = starts[i + 1];
        if last <= first {
            continue;
        }
        let last = last - 1;
        let top = pieces.rank[first];
        let bottom = pieces.rank[last];
        let top_bit = if edge.reversed { 1 } else { 2 };
        if counts[top] > 1 && pieces.track[first] == 0 && edge.heads & top_bit != 0 {
            marked[top] |= 1;
        }
        let bottom_bit = if edge.reversed { 2 } else { 1 };
        if counts[bottom] > 1
            && pieces.track[last] == counts[bottom] - 1
            && edge.heads & bottom_bit != 0
        {
            marked[bottom] |= 2;
        }
    }
}

// Gives every piece that does not run straight down a track across its gap, and counts the
// tracks of each gap. With `curved`, the tracks are levels for curves to turn onto, and only the
// pieces that would run along or too near another get one. `room` is the height of the gap under
// each rank, and `tall` receives the height that a gap whose curves mostly cross should have.
fn assign_tracks(
    pieces: &mut Pieces,
    track_count: &mut [i64],
    curved: bool,
    room: &[f64],
    tall: &mut [f64],
    mm: &EngineMetrics,
) {
    // How near pieces of an edge with a port (D794) may come to another piece, across the flow,
    // and still count as apart: half a track pitch, where other pieces need only not overlap. Pairs
    // that far apart are compared too.
    let half = mm.track_pitch / 2.0;
    let total = pieces.from.len();
    let mut by_rank: Vec<(usize, Vec<usize>)> = Vec::new();
    let mut slot: HashMap<usize, usize> = HashMap::new();
    for k in 0..total {
        pieces.track.push(-1);
        pieces.levels.push(0);
        // A piece of an edge with a port (D794) runs straight only when it is: one less than
        // `IN_LINE` across gets a track too, so that its route stays square (#1541).
        let straight = if pieces.port[k] { 1e-9 } else { IN_LINE };
        if (pieces.from[k] - pieces.to[k]).abs() < straight {
            continue;
        }
        match slot.get(&pieces.rank[k]) {
            Some(&s) => by_rank[s].1.push(k),
            None => {
                slot.insert(pieces.rank[k], by_rank.len());
                by_rank.push((pieces.rank[k], vec![k]));
            }
        }
    }
    if by_rank.is_empty() {
        return;
    }
    let Pieces {
        from,
        to,
        track,
        levels,
        wide,
        port,
        ..
    } = pieces;
    let (from, to, wide, port): (&[f64], &[f64], &[u8], &[bool]) = (from, to, wide, port);
    // Where each piece begins and ends across the flow.
    let lo_: Vec<f64> = (0..total).map(|k| from[k].min(to[k])).collect();
    let hi_: Vec<f64> = (0..total).map(|k| from[k].max(to[k])).collect();
    let (lo_, hi_) = (&lo_[..], &hi_[..]);
    // Whether `x`, an end of piece `o`, lies within piece `k`.
    let within = |x: f64, k: usize, o: usize| {
        let d = if port[k] || port[o] { half } else { IN_LINE };
        (x >= lo_[k] - d && x <= hi_[k] + d) as i32
    };
    let mates =
        |a: usize, b: usize| (from[a] - from[b]).abs() < IN_LINE || (to[a] - to[b]).abs() < IN_LINE;
    let overlap = |a: usize, b: usize| {
        let d = if port[a] || port[b] { half } else { -IN_LINE };
        lo_[a] < hi_[b] + d && lo_[b] < hi_[a] + d
    };
    // Whether a and b need tracks of their own.
    let clash = |a: usize, b: usize| overlap(a, b) && !mates(a, b);
    // Whether one of a and b could cross the other, depending on which is above.
    let meet = |a: usize, b: usize| {
        overlap(a, b)
            || within(to[a], b, a)
                + within(from[b], a, b)
                + within(to[b], a, b)
                + within(from[a], b, a)
                > 0
    };
    // How often a and b cross with a on the higher track.
    let crossings = |a: usize, b: usize| within(to[a], b, a) + within(from[b], a, b);
    // Returns pairs of list indices, smaller first. Omitted pairs cannot meet or clash.
    let near_pairs = |list: &[usize]| -> Vec<usize> {
        let mut by_lo: Vec<usize> = (0..list.len()).collect();
        sort_by(&mut by_lo, |&a, &b| cmp(lo_[list[a]] - lo_[list[b]]));
        let mut pairs = Vec::new();
        for x in 0..by_lo.len() {
            let i = by_lo[x];
            let reach = hi_[list[i]] + (4.0 * IN_LINE).max(half);
            let mut y = x + 1;
            while y < by_lo.len() && lo_[list[by_lo[y]]] <= reach {
                let j = by_lo[y];
                pairs.push(i.min(j));
                pairs.push(i.max(j));
                y += 1;
            }
        }
        pairs
    };
    // Gives the pieces of one gap in `list` their tracks, and each the number of tracks that the
    // pieces it has to do with take between them. Returns the number of tracks.
    let lay = |list: &mut Vec<usize>, track: &mut Vec<i64>, levels: &mut Vec<i64>| -> i64 {
        // The pieces that reach furthest go first, so that those of one fan nest.
        sort_by(list, |&a, &b| {
            cmp(hi_[b] - lo_[b] - (hi_[a] - lo_[a]))
                .then(cmp(lo_[a] - lo_[b]))
                .then(a.cmp(&b))
        });
        let count = list.len();
        let mut above: Vec<Vec<usize>> = Vec::new();
        let mut group: Vec<usize> = (0..count).collect();
        fn find(group: &mut [usize], mut i: usize) -> usize {
            while group[i] != i {
                group[i] = group[group[i]];
                i = group[i];
            }
            i
        }
        let weighed = count <= MAX_WEIGHED;
        let pairs = if weighed {
            near_pairs(list)
        } else {
            Vec::new()
        };
        let mut clashes: Vec<Vec<usize>> = if weighed {
            vec![Vec::new(); count]
        } else {
            Vec::new()
        };
        for p in (0..pairs.len()).step_by(2) {
            let (i, j) = (pairs[p], pairs[p + 1]);
            if !clash(list[i], list[j]) {
                continue;
            }
            clashes[i].push(j);
            clashes[j].push(i);
        }
        let mut sequence: Vec<usize> = (0..count).collect();
        if weighed {
            // above[j] lists the pieces that should be above list[j]. A piece is placed once all
            // that should be above it are, and when none is free, the one with the fewest waiting.
            let mut waiting = vec![0i32; count];
            let mut after: Vec<Vec<usize>> = vec![Vec::new(); count];
            above = vec![Vec::new(); count];
            for p in (0..pairs.len()).step_by(2) {
                let (i, j) = (pairs[p], pairs[p + 1]);
                let (a, b) = (list[i], list[j]);
                if !meet(a, b) {
                    continue;
                }
                let (fi, fj) = (find(&mut group, i), find(&mut group, j));
                group[fi] = fj;
                let ab = crossings(a, b);
                let ba = crossings(b, a);
                if ab == ba {
                    continue;
                }
                let (first, second) = if ab < ba { (i, j) } else { (j, i) };
                above[second].push(first);
                after[first].push(second);
                waiting[second] += 1;
            }
            let mut placed = vec![false; count];
            sequence.clear();
            for _ in 0..count {
                let mut pick: Option<usize> = None;
                for i in 0..count {
                    if placed[i] {
                        continue;
                    }
                    if pick.is_none_or(|p| waiting[i] < waiting[p]) {
                        pick = Some(i);
                    }
                    if waiting[i] == 0 {
                        break;
                    }
                }
                let pick = pick.expect("an unplaced piece");
                placed[pick] = true;
                sequence.push(pick);
                for &j in &after[pick] {
                    waiting[j] -= 1;
                }
            }
        }
        let mut taken = std::collections::HashSet::new();
        let mut on_track: Vec<Vec<usize>> = Vec::new();
        let mut rows = 0i64;
        for &at in &sequence {
            let k = list[at];
            let mut t = 0i64;
            if let Some(above) = above.get(at) {
                for &i in above {
                    if track[list[i]] >= t {
                        t = track[list[i]] + 1;
                    }
                }
            }
            if weighed {
                taken.clear();
                for &i in &clashes[at] {
                    taken.insert(track[list[i]]);
                }
                while taken.contains(&t) {
                    t += 1;
                }
            } else {
                while on_track
                    .get(t as usize)
                    .is_some_and(|others| others.iter().any(|&other| clash(k, other)))
                {
                    t += 1;
                }
                if on_track.len() <= t as usize {
                    on_track.resize(t as usize + 1, Vec::new());
                }
                on_track[t as usize].push(k);
            }
            track[k] = t;
            if t >= rows {
                rows = t + 1;
            }
        }
        let mut first = vec![rows; count];
        let mut last = vec![-1i64; count];
        for i in 0..count {
            let root = find(&mut group, i);
            first[root] = first[root].min(track[list[i]]);
            last[root] = last[root].max(track[list[i]]);
        }
        for i in 0..count {
            let root = find(&mut group, i);
            levels[list[i]] = last[root] - first[root] + 1;
            if curved {
                track[list[i]] -= first[root];
            }
        }
        rows
    };
    let sample = |k: usize, h: f64, out: &mut [f64; 2 * SAMPLES + 2]| {
        let c = ease(to[k] - from[k], h);
        for i in 0..=SAMPLES {
            let t = i as f64 / SAMPLES as f64;
            let u = 1.0 - t;
            out[2 * i] = from[k] + (to[k] - from[k]) * t * t * (3.0 - 2.0 * t);
            out[2 * i + 1] = h * (3.0 * c * t * u * u + 3.0 * (1.0 - c) * t * t * u + t * t * t);
        }
    };
    let reaches = |points: &[f64], line: &[f64], limit: f64| {
        // Allow rounding error in the cheap distance check before calling hypot.
        let bound = limit * limit * (1.0 + 1e-9);
        for i in 0..=SAMPLES {
            let px = points[2 * i];
            let py = points[2 * i + 1];
            for j in 0..SAMPLES {
                let dx = line[2 * j + 2] - line[2 * j];
                let dy = line[2 * j + 3] - line[2 * j + 1];
                let dd = dx * dx + dy * dy;
                let dd = if dd == 0.0 || dd.is_nan() { 1.0 } else { dd };
                let t = 0f64
                    .max(1f64.min(((px - line[2 * j]) * dx + (py - line[2 * j + 1]) * dy) / dd));
                let ex = px - line[2 * j] - t * dx;
                let ey = py - line[2 * j + 1] - t * dy;
                if ex * ex + ey * ey < bound && hypot(ex, ey) < limit {
                    return true;
                }
            }
        }
        false
    };
    let near = |a: usize, b: usize, height: f64, limit: f64| {
        let h = (height / 2.0).max(height - 2.0 * mm.level_lead);
        let mut line_a = [0.0; 2 * SAMPLES + 2];
        let mut line_b = [0.0; 2 * SAMPLES + 2];
        sample(a, h, &mut line_a);
        sample(b, h, &mut line_b);
        reaches(&line_a, &line_b, limit) || reaches(&line_b, &line_a, limit)
    };
    for (r, mut all) in by_rank {
        if !curved {
            track_count[r] = lay(&mut all, track, levels);
            continue;
        }
        if all.len() > MAX_WEIGHED {
            continue;
        }
        // The pieces that turn onto levels: first those that run far across and have another such
        // piece to be told apart from, then any two that would pass too near each other.
        let mut far: Vec<usize> = all.iter().copied().filter(|&k| wide[k] == 1).collect();
        lay(&mut far, track, levels);
        let mut level: std::collections::HashSet<usize> =
            far.iter().copied().filter(|&k| levels[k] > 1).collect();
        let pairs = near_pairs(&all);
        for p in (0..pairs.len()).step_by(2) {
            let a = all[pairs[p]];
            let b = all[pairs[p + 1]];
            if (level.contains(&a) && level.contains(&b))
                || !clash(a, b)
                || (from[a] < to[a]) != (from[b] < to[b])
            {
                continue;
            }
            let limit = if wide[a] == 1 || wide[b] == 1 {
                mm.level_clear
            } else {
                mm.level_touch
            };
            if near(a, b, room[r], limit) {
                level.insert(a);
                level.insert(b);
            }
        }
        for &k in &far {
            track[k] = -1;
            levels[k] = 0;
        }
        if level.is_empty() {
            continue;
        }
        let mut crossing = 0;
        let mut alongside = 0;
        let mut beside = std::collections::HashSet::new();
        for p in (0..pairs.len()).step_by(2) {
            let a = all[pairs[p]];
            let b = all[pairs[p + 1]];
            if level.contains(&a) && level.contains(&b) {
                if !overlap(a, b) {
                    continue;
                }
                if (from[a] < to[a]) != (from[b] < to[b]) {
                    crossing += 1;
                } else if !mates(a, b) {
                    alongside += 1;
                }
            } else if (level.contains(&a) || level.contains(&b)) && meet(a, b) {
                beside.insert(a);
                beside.insert(b);
            }
        }
        if crossing > alongside {
            for &k in &all {
                if (hi_[k] - lo_[k]) * CROSSED_SLOPE > tall[r] {
                    tall[r] = (hi_[k] - lo_[k]) * CROSSED_SLOPE;
                }
            }
            continue;
        }
        // With them go the short pieces that could cross one of them.
        let mut members: Vec<usize> = all
            .iter()
            .copied()
            .filter(|k| level.contains(k) || (wide[*k] != 1 && beside.contains(k)))
            .collect();
        lay(&mut members, track, levels);
        let mut most = 0;
        for &k in &members {
            if levels[k] > most {
                most = levels[k];
            }
        }
        track_count[r] = most;
    }
}

// Moves the bends in ranks that hold only bends onto the straight line between the nearest
// points of their edges that are held in place, and marks the ones that can be left out of the
// route. `sep` is the room kept between the bends of twin edges, or 0 to leave those out as well.
fn straighten(
    g: &G,
    xs: &mut [f64],
    empty: &[u8],
    first_dummy: &[i64],
    span: &[usize],
    sep: f64,
    on_line: &mut [bool],
) {
    let nn = xs.len();
    let mut want = vec![0.0; nn];
    // The points that each bend's edge runs between, across the ranks that hold only bends.
    let mut from = vec![0.0; nn];
    let mut to = vec![0.0; nn];
    for ei in 0..first_dummy.len() {
        let d0 = first_dummy[ei];
        if d0 < 0 {
            continue;
        }
        let d0 = d0 as usize;
        let end = d0 + span[ei] - 1;
        // A bend's rank is its place in the run, counted from the rank after the edge's first node.
        let base = g.rank[d0];
        let mut d = d0;
        while d < end {
            if empty[base + d - d0] == 0 {
                d += 1;
                continue;
            }
            let mut last = d;
            while last + 1 < end && empty[base + last + 1 - d0] == 1 {
                last += 1;
            }
            let above = g.pred_e[g.pred_start[d]];
            let below = g.succ_e[g.succ_start[last]];
            let x0 = xs[g.ef[above]] + g.efd[above];
            let x1 = xs[g.et[below]] + g.etd[below];
            let steps = (last - d + 2) as f64;
            for k in d..=last {
                want[k] = x0 + ((x1 - x0) * (k - d + 1) as f64) / steps;
                from[k] = x0;
                to[k] = x1;
            }
            d = last + 1;
        }
    }
    // Nothing in such a rank is in a bend's way, so each one goes onto its line and out of the
    // route. Only twins stay, a little apart around the line.
    let mut twins: Vec<usize> = Vec::new();
    for r in 1..g.max_rank {
        if empty[r] == 0 {
            continue;
        }
        let mut row: Vec<usize> = g.order[g.layer_start[r]..g.layer_start[r + 1]].to_vec();
        sort_by(&mut row, |&a, &b| {
            cmp(from[a] - from[b])
                .then(cmp(to[a] - to[b]))
                .then(a.cmp(&b))
        });
        let mut i = 0;
        while i < row.len() {
            twins.clear();
            let mut j = i;
            while j < row.len()
                && (from[row[j]] - from[row[i]]).abs() < TWIN
                && (to[row[j]] - to[row[i]]).abs() < TWIN
            {
                twins.push(row[j]);
                j += 1;
            }
            // The twins keep the order the rank gave them.
            sort_by(&mut twins, |&a, &b| g.pos[a].cmp(&g.pos[b]));
            let len = twins.len();
            for (k, &d) in twins.iter().enumerate() {
                xs[d] = want[d] + (k as f64 - (len as f64 - 1.0) / 2.0) * sep;
                if len == 1 || sep == 0.0 {
                    on_line[d] = true;
                }
            }
            i = j;
        }
    }
}

// In a rank that holds labels and bends but no nodes, a bend is left out where the edge would
// pass clear of every label anyway, and the edge turns in the whole height between the ranks on
// either side.
fn past_labels(
    g: &G,
    xs: &mut [f64],
    first_dummy: &[i64],
    span: &[usize],
    clear: f64,
    on_line: &mut [bool],
) {
    let mut labelled = vec![false; g.max_rank + 1];
    let mut any = false;
    for r in 1..g.max_rank {
        let mut labels = false;
        let mut others = false;
        for i in g.layer_start[r]..g.layer_start[r + 1] {
            let kind = g.kind[g.order[i]];
            if kind == Kind::Label {
                labels = true;
            } else if kind != Kind::Dummy {
                others = true;
            }
        }
        if labels && !others {
            labelled[r] = true;
            any = true;
        }
    }
    if !any {
        return;
    }
    for ei in 0..first_dummy.len() {
        let d0 = first_dummy[ei];
        if d0 < 0 {
            continue;
        }
        let d0 = d0 as usize;
        let end = d0 + span[ei] - 1;
        for d in d0..end {
            if g.kind[d] != Kind::Dummy || !labelled[g.rank[d]] {
                continue;
            }
            // The points on either side that the edge is held at, past any bends already left out.
            let mut first = d;
            let mut last = d;
            while first > d0 && on_line[first - 1] {
                first -= 1;
            }
            while last + 1 < end && on_line[last + 1] {
                last += 1;
            }
            let above = g.pred_e[g.pred_start[first]];
            let below = g.succ_e[g.succ_start[last]];
            let from = xs[g.ef[above]] + g.efd[above];
            let to = xs[g.et[below]] + g.etd[below];
            let lo = from.min(to) - clear;
            let hi = from.max(to) + clear;
            let r = g.rank[d];
            let free = (g.layer_start[r]..g.layer_start[r + 1]).all(|i| {
                let label = g.order[i];
                !(g.kind[label] == Kind::Label
                    && xs[label] + g.w[label] / 2.0 > lo
                    && xs[label] - g.w[label] / 2.0 < hi)
            });
            if !free {
                continue;
            }
            on_line[d] = true;
            // The bends left out between the two points lie on the line between them.
            let steps = (last - first + 2) as f64;
            for k in first..=last {
                xs[k] = from + ((to - from) * (k - first + 1) as f64) / steps;
            }
        }
    }
}

/// The state of [`reduce_crossings`].
struct Crossings<'a> {
    g: &'a mut G,
    nodes: &'a [LNode],
    place: Option<Vec<usize>>,
    place_in: Vec<usize>,
    places: Vec<usize>,
    leaving: Vec<usize>,
    mixed: Vec<bool>,
    tree: Vec<i64>,
    targets: Vec<usize>,
    bary: Vec<f64>,
    moving: Vec<usize>,
    spare: Vec<usize>,
    depth: Vec<i32>,
    group_sum: Vec<f64>,
    group_count: Vec<i32>,
    group_first: Vec<usize>,
}

impl Crossings<'_> {
    fn count(&mut self) -> usize {
        let g = &*self.g;
        let mut total = 0usize;
        for r in 0..g.max_rank {
            let mut south_len = g.layer_start[r + 2] - g.layer_start[r + 1];
            if let Some(place) = self.place.as_mut() {
                let mut next = 0;
                for i in g.layer_start[r + 1]..g.layer_start[r + 2] {
                    let v = g.order[i];
                    for k in g.pred_start[v]..g.pred_start[v + 1] {
                        place[g.pred_e[k]] = next + self.place_in[g.pred_e[k]];
                    }
                    next += self.places[v];
                }
                south_len = next;
            }
            if south_len < 2 {
                continue;
            }
            let targets = &mut self.targets;
            let mut t = 0;
            for i in g.layer_start[r]..g.layer_start[r + 1] {
                let v = g.order[i];
                let from = g.succ_start[v];
                let to = g.succ_start[v + 1];
                let t0 = t;
                for k in from..to {
                    targets[t] = match &self.place {
                        Some(place) => place[self.leaving[k]],
                        None => g.pos[g.et[g.succ_e[k]]] as usize,
                    };
                    t += 1;
                }
                let d = t - t0;
                if d < 2 {
                    continue;
                }
                if self.place.is_some() && self.mixed[v] {
                    // Sort equal-offset edges by destination to avoid counting shared endpoints as crossings.
                    for a in t0 + 1..t {
                        let item = targets[a];
                        let dx = g.efd[self.leaving[from + a - t0]];
                        let mut b = a as isize - 1;
                        while b >= t0 as isize
                            && g.efd[self.leaving[from + b as usize - t0]] == dx
                            && targets[b as usize] > item
                        {
                            targets[(b + 1) as usize] = targets[b as usize];
                            b -= 1;
                        }
                        targets[(b + 1) as usize] = item;
                    }
                } else if d <= 12 {
                    for a in t0 + 1..t {
                        let item = targets[a];
                        let mut b = a as isize - 1;
                        while b >= t0 as isize && targets[b as usize] > item {
                            targets[(b + 1) as usize] = targets[b as usize];
                            b -= 1;
                        }
                        targets[(b + 1) as usize] = item;
                    }
                } else {
                    targets[t0..t].sort_unstable();
                }
            }
            if t < 2 {
                continue;
            }
            let mut leaves = 1;
            while leaves < south_len {
                leaves <<= 1;
            }
            let tree = &mut self.tree;
            tree[..2 * leaves].fill(0);
            for &target in &targets[..t] {
                let mut i = target + leaves;
                tree[i] += 1;
                while i > 1 {
                    if (i & 1) == 0 {
                        total += tree[i + 1] as usize;
                    }
                    i >>= 1;
                    tree[i] += 1;
                }
            }
        }
        total
    }

    // Keep groups contiguous, ordering each by its mean key.
    fn arrange(&mut self, r: usize, key: &[f64]) {
        let g = &mut *self.g;
        let (Some(grp), Some(parent)) = (g.grp.as_ref(), g.group_parent.as_ref()) else {
            return;
        };
        let n = g.n;
        let s = g.layer_start[r];
        let e = g.layer_start[r + 1];
        for i in s..e {
            let mut gr = grp[g.order[i]];
            while gr >= 0 {
                self.group_sum[gr as usize] = 0.0;
                self.group_count[gr as usize] = 0;
                gr = parent[gr as usize];
            }
        }
        for i in s..e {
            let v = g.order[i];
            let mut gr = grp[v];
            while gr >= 0 {
                let gu = gr as usize;
                if self.group_count[gu] == 0 {
                    self.group_first[gu] = i;
                }
                self.group_sum[gu] += key[v];
                self.group_count[gu] += 1;
                gr = parent[gu];
            }
        }
        let (group_sum, group_count, group_first, depth) = (
            &self.group_sum,
            &self.group_count,
            &self.group_first,
            &self.depth,
        );
        let pos = &g.pos;
        // Compare siblings in their nearest common group; group items use n + group ID.
        let value = |item: usize| {
            if item >= n {
                group_sum[item - n] / group_count[item - n] as f64
            } else {
                key[item]
            }
        };
        let first = |item: usize| {
            if item >= n {
                group_first[item - n]
            } else {
                s + pos[item] as usize
            }
        };
        let compare = |&a: &usize, &b: &usize| {
            let (mut ia, mut ib) = (a, b);
            let (mut ca, mut cb) = (grp[a], grp[b]);
            let mut da = if ca < 0 { 0 } else { depth[ca as usize] };
            let mut db = if cb < 0 { 0 } else { depth[cb as usize] };
            while da > db {
                ia = n + ca as usize;
                ca = parent[ca as usize];
                da -= 1;
            }
            while db > da {
                ib = n + cb as usize;
                cb = parent[cb as usize];
                db -= 1;
            }
            while ca != cb {
                ia = n + ca as usize;
                ca = parent[ca as usize];
                ib = n + cb as usize;
                cb = parent[cb as usize];
            }
            cmp(value(ia) - value(ib)).then(cmp(first(ia) as f64 - first(ib) as f64))
        };
        let mut row = g.order[s..e].to_vec();
        sort_by(&mut row, compare);
        g.order[s..e].copy_from_slice(&row);
        for i in s..e {
            g.pos[g.order[i]] = (i - s) as i32;
        }
    }

    fn sweep(&mut self, down: bool, bias_right: bool) {
        let max_rank = self.g.max_rank;
        let has_grp = self.g.grp.is_some();
        for step in 1..=max_rank {
            let r = if down { step } else { max_rank - step };
            if self.g.fixed[r] != 0 {
                continue;
            }
            let g = &*self.g;
            let (start, list, other, other_dx) = if down {
                (&g.pred_start, &g.pred_e, &g.ef, &g.efd)
            } else {
                (&g.succ_start, &g.succ_e, &g.et, &g.etd)
            };
            let s = g.layer_start[r];
            let e = g.layer_start[r + 1];
            let mut movable = 0;
            for i in s..e {
                let v = g.order[i];
                let pin = if v < g.real { self.nodes[v].pin } else { 0.0 };
                if pin != 0.0 {
                    self.bary[v] = pin * 1e9;
                    self.moving[movable] = v;
                    movable += 1;
                    continue;
                }
                let from = start[v];
                let to = start[v + 1];
                if from == to {
                    if has_grp {
                        // Preserve relative position when there are no neighbours in the adjacent rank.
                        let across = if down {
                            g.layer_start[r] - g.layer_start[r - 1]
                        } else {
                            g.layer_start[r + 2] - g.layer_start[r + 1]
                        };
                        self.bary[v] = ((i - s) * across) as f64 / (e - s) as f64;
                        continue;
                    }
                    self.bary[v] = -1.0;
                    continue;
                }
                let mut sum = 0.0;
                for k in from..to {
                    let u = other[list[k]];
                    sum += g.pos[u] as f64;
                    if g.offsets && g.w[u] > 0.0 {
                        sum += other_dx[list[k]] / g.w[u];
                    }
                }
                self.bary[v] = sum / (to - from) as f64;
                self.moving[movable] = v;
                movable += 1;
            }
            if has_grp {
                let bary = std::mem::take(&mut self.bary);
                self.arrange(r, &bary);
                self.bary = bary;
                continue;
            }
            if movable < 2 {
                continue;
            }
            let g = &mut *self.g;
            sort_by_bary(
                &mut self.moving,
                movable,
                &self.bary,
                &g.pos,
                bias_right,
                &mut self.spare,
            );
            let mut k = 0;
            for i in s..e {
                if self.bary[g.order[i]] != -1.0 {
                    g.order[i] = self.moving[k];
                    k += 1;
                }
            }
            for i in s..e {
                g.pos[g.order[i]] = (i - s) as i32;
            }
        }
    }

    // How many pairs of nodes in one rank are not in the order they were given.
    fn out_of_order(&self) -> usize {
        let g = &*self.g;
        let mut total = 0;
        for r in 0..=g.max_rank {
            for i in g.layer_start[r]..g.layer_start[r + 1] {
                if g.order[i] >= g.real {
                    continue;
                }
                for j in i + 1..g.layer_start[r + 1] {
                    if g.order[j] < g.order[i] {
                        total += 1;
                    }
                }
            }
        }
        total
    }

    fn settle_positions(&mut self) {
        let g = &mut *self.g;
        for r in 0..=g.max_rank {
            for i in g.layer_start[r]..g.layer_start[r + 1] {
                g.pos[g.order[i]] = (i - g.layer_start[r]) as i32;
            }
        }
    }

    fn at(&self, e: usize, up: bool) -> f64 {
        let g = &*self.g;
        let u = if up { g.ef[e] } else { g.et[e] };
        if g.offsets && g.w[u] > 0.0 {
            g.pos[u] as f64 + (if up { g.efd[e] } else { g.etd[e] }) / g.w[u]
        } else {
            g.pos[u] as f64
        }
    }

    // Crossings between a and b, assuming a is left of b.
    fn between(&self, a: usize, b: usize) -> usize {
        let g = &*self.g;
        let mut c = 0;
        for k in g.pred_start[a]..g.pred_start[a + 1] {
            let x = self.at(g.pred_e[k], true);
            for j in g.pred_start[b]..g.pred_start[b + 1] {
                if x > self.at(g.pred_e[j], true) {
                    c += 1;
                }
            }
        }
        for k in g.succ_start[a]..g.succ_start[a + 1] {
            let x = self.at(g.succ_e[k], false);
            for j in g.succ_start[b]..g.succ_start[b + 1] {
                if x > self.at(g.succ_e[j], false) {
                    c += 1;
                }
            }
        }
        c
    }

    // Adjacent swaps can remove crossings missed by barycenter sweeps.
    fn transpose(&mut self) {
        let pin_of =
            |nodes: &[LNode], real: usize, v: usize| if v < real { nodes[v].pin } else { 0.0 };
        for _pass in 0..8 {
            let mut improved = false;
            for r in 0..=self.g.max_rank {
                if self.g.fixed[r] != 0 {
                    continue;
                }
                let s = self.g.layer_start[r];
                let mut i = s;
                while i + 1 < self.g.layer_start[r + 1] {
                    let a = self.g.order[i];
                    let b = self.g.order[i + 1];
                    let real = self.g.real;
                    let same_group = self.g.grp.as_ref().is_none_or(|grp| grp[a] == grp[b]);
                    if pin_of(self.nodes, real, a) != pin_of(self.nodes, real, b)
                        || !same_group
                        || self.between(b, a) >= self.between(a, b)
                    {
                        i += 1;
                        continue;
                    }
                    let g = &mut *self.g;
                    g.order[i] = b;
                    g.order[i + 1] = a;
                    g.pos[b] = (i - s) as i32;
                    g.pos[a] = (i + 1 - s) as i32;
                    improved = true;
                    i += 1;
                }
            }
            if !improved {
                break;
            }
        }
    }
}

// Returns (final crossings, crossings before grouping or reordering).
fn reduce_crossings(g: &mut G, nodes: &[LNode]) -> (usize, usize) {
    let n = g.n;
    let mut widest = 0;
    for r in 0..=g.max_rank {
        widest = widest.max(g.layer_start[r + 1] - g.layer_start[r]);
    }
    if widest < 2 {
        return (0, 0);
    }
    let segs = g.ef.len();
    // With offsets, edges that reach one node at different offsets take separate places along it.
    let has_place = g.offsets;
    let place = has_place.then(|| vec![0usize; segs]);
    let mut place_in = vec![0usize; if has_place { segs } else { 0 }];
    let mut places = vec![0usize; if has_place { n } else { 0 }];
    let mut leaving = g.succ_e.clone();
    let mut mixed = vec![false; if has_place { n } else { 0 }];
    if has_place {
        let mut arriving = g.pred_e.clone();
        let by_offset = |list: &mut [usize], from: usize, to: usize, dx: &[f64]| {
            for k in from + 1..to {
                if dx[list[k]] == dx[list[from]] {
                    continue;
                }
                sort_by(&mut list[from..to], |&a, &b| cmp(dx[a] - dx[b]));
                return true;
            }
            false
        };
        for v in 0..n {
            places[v] = 1;
            if by_offset(&mut arriving, g.pred_start[v], g.pred_start[v + 1], &g.etd) {
                for k in g.pred_start[v] + 1..g.pred_start[v + 1] {
                    if g.etd[arriving[k]] != g.etd[arriving[k - 1]] {
                        places[v] += 1;
                    }
                    place_in[arriving[k]] = places[v] - 1;
                }
            }
            if by_offset(&mut leaving, g.succ_start[v], g.succ_start[v + 1], &g.efd) {
                mixed[v] = true;
            }
        }
    }
    let mut size = 1;
    while size < (if has_place { widest + segs } else { widest }) {
        size <<= 1;
    }
    let groups = g.group_parent.as_ref().map_or(0, |p| p.len());
    let mut depth = vec![0i32; groups];
    if let Some(parent) = g.group_parent.as_ref() {
        for (gr, d) in depth.iter_mut().enumerate() {
            let mut p = gr as i32;
            while p >= 0 {
                *d += 1;
                p = parent[p as usize];
            }
        }
    }
    let has_grp = g.grp.is_some();
    let max_rank = g.max_rank;
    let real = g.real;
    let mut c = Crossings {
        g,
        nodes,
        place,
        place_in,
        places,
        leaving,
        mixed,
        tree: vec![0; 2 * size],
        targets: vec![0; segs],
        bary: vec![0.0; n],
        moving: vec![0; widest],
        spare: vec![0; widest],
        depth,
        group_sum: vec![0.0; groups],
        group_count: vec![0; groups],
        group_first: vec![0; groups],
    };
    let declared = c.count();
    if has_grp {
        let mut at = vec![0.0; n];
        for r in 0..=max_rank {
            let s = c.g.layer_start[r];
            for i in s..c.g.layer_start[r + 1] {
                at[c.g.order[i]] = (i - s) as f64;
            }
            c.arrange(r, &at);
        }
    }
    let mut best = if has_grp { c.count() } else { declared };
    if best == 0 {
        return (0, declared);
    }
    let mut best_order = c.g.order.clone();
    // Require improvements over both the grouped and ungrouped starting orders.
    let start = best.min(declared);
    // The sweeps are run twice from the same start, going down first and going up first; of
    // equal results, the one that keeps more of the nodes in the order they were given wins.
    let initial = c.g.order.clone();
    let small = n <= 600;
    let mut chosen = best_order.clone();
    let mut chosen_out = usize::MAX;
    for attempt in 0..(if small { 2 } else { 1 }) {
        if attempt > 0 {
            c.g.order.copy_from_slice(&initial);
            c.settle_positions();
        }
        let mut found = start;
        let mut found_order = initial.clone();
        let mut i = 0;
        let mut stale = 0;
        while stale < 4 && i < MAX_SWEEPS {
            c.sweep((i + attempt) % 2 == 0, i % 4 >= 2);
            let cnt = c.count();
            if cnt < found {
                found = cnt;
                found_order.copy_from_slice(&c.g.order);
                stale = 0;
                if cnt == 0 {
                    break;
                }
            }
            i += 1;
            stale += 1;
        }
        c.g.order.copy_from_slice(&found_order);
        if small && found > 0 {
            c.settle_positions();
            c.transpose();
            let cnt = c.count();
            if cnt < found {
                found = cnt;
                found_order.copy_from_slice(&c.g.order);
            }
        }
        let out = if small { c.out_of_order() } else { 0 };
        if attempt == 0 || found < best || (found == best && out < chosen_out) {
            best = found;
            chosen = found_order;
            chosen_out = out;
        }
    }
    c.g.order.copy_from_slice(&chosen);
    c.settle_positions();
    best_order.copy_from_slice(&chosen);
    // The retained grouped order may exceed the ungrouped threshold; recount it.
    if has_grp {
        best = c.count();
    }
    // A drawing and its mirror image cross as often too. Of those two, likewise.
    if !small {
        return (best, declared);
    }
    if nodes[..real].iter().any(|node| node.pin != 0.0) {
        return (best, declared);
    }
    if chosen_out == 0 || c.g.fixed[0] != 0 || c.g.fixed[max_rank] != 0 {
        return (best, declared);
    }
    for r in 0..=max_rank {
        let (s, e) = (c.g.layer_start[r], c.g.layer_start[r + 1]);
        c.g.order[s..e].reverse();
    }
    c.settle_positions();
    if c.count() > best || c.out_of_order() >= chosen_out {
        c.g.order.copy_from_slice(&best_order);
    }
    (best, declared)
}

// Half the room a node, bend or port takes across the flow, with its share of the gap beside it.
/// Pulls what leads to a held end towards it (#650, new in v13). Brandes-Köpf lines up only one
/// bend with each node, so the ends held along a group's side leave the rest of their bends
/// packed together. Sweeping up the ranks from the held heads, then down from the held tails: a
/// bend, or a node with no edges on the far side, moves to the median of where its edges end on
/// the near side, when one of those is held or was pulled in the same sweep. A rank with
/// something more than `IN_LINE` out of place is then placed again, in order and no closer than
/// `position` keeps it: each node goes as far towards its place as it can pushed from the left,
/// and from the right, and takes the middle of the two.
fn pull_to_held(g: &G, opt: &LayeredOptions, xs: &mut [f64], efh: &[u8], eth: &[u8]) {
    if !efh.contains(&1) && !eth.contains(&1) {
        return;
    }
    let mut pulled = vec![0u8; g.n];
    let gap = |i: usize| half_room(g, opt, g.order[i - 1], 1) + half_room(g, opt, g.order[i], -1);
    for bit in [1u8, 2] {
        let down = bit > 1;
        // The side the pull comes from, and the one a node must have no edges on to be pulled.
        let (from, list, other, held, away) = if down {
            (&g.pred_start, &g.pred_e, &g.ef, efh, &g.succ_start)
        } else {
            (&g.succ_start, &g.succ_e, &g.et, eth, &g.pred_start)
        };
        for step in 1..=g.max_rank {
            let r = if down { step } else { g.max_rank - step };
            let s = g.layer_start[r];
            let end = g.layer_start[r + 1];
            let mut lo = Vec::with_capacity(end - s);
            let mut any = false;
            for i in s..end {
                let v = g.order[i];
                lo.push(xs[v]);
                let kind = g.kind[v];
                if pulled[v] != 0
                    || kind as u8 > Kind::Label as u8
                    || (kind == Kind::Node && away[v + 1] > away[v])
                {
                    continue;
                }
                let mut ends = Vec::new();
                let mut pull = false;
                for &e in &list[from[v]..from[v + 1]] {
                    let w = other[e];
                    if held[e] != 0 || pulled[w] == bit {
                        pull = true;
                    }
                    ends.push(
                        xs[w]
                            + if down {
                                g.efd[e] - g.etd[e]
                            } else {
                                g.etd[e] - g.efd[e]
                            },
                    );
                }
                if !pull {
                    continue;
                }
                ends.sort_by(f64::total_cmp);
                let k = ends.len();
                lo[i - s] = (ends[(k - 1) >> 1] + ends[k >> 1]) / 2.0;
                pulled[v] = bit;
                if (lo[i - s] - xs[v]).abs() > IN_LINE {
                    any = true;
                }
            }
            if !any {
                continue;
            }
            let mut hi = lo.clone();
            for i in s + 1..end {
                lo[i - s] = lo[i - s].max(lo[i - s - 1] + gap(i));
            }
            for i in (s + 1..end).rev() {
                hi[i - s - 1] = hi[i - s - 1].min(hi[i - s] - gap(i));
            }
            for i in s..end {
                xs[g.order[i]] = (lo[i - s] + hi[i - s]) / 2.0;
            }
        }
    }
}

// How far each node's room reaches left and right of its middle (`G.left`, `right`), from its
// width `w` and, for the first `real`, its bias.
fn reach_of(nodes: &[LNode], w: &[f64], real: usize, n: usize) -> (Vec<f64>, Vec<f64>) {
    let mut left = vec![0.0; n];
    let mut right = vec![0.0; n];
    for i in 0..n {
        let half = w[i] / 2.0;
        let bias = if i < real { nodes[i].bias } else { 0.0 };
        left[i] = half - bias;
        right[i] = half + bias;
    }
    (left, right)
}

// The room a node, bend or port takes across the flow from its middle towards `side` (-1 left, 1
// right), with its share of the gap beside it. A port on a group's border is a point that an
// edge passes through, and needs no more than a bend.
fn half_room(g: &G, opt: &LayeredOptions, v: usize, side: i32) -> f64 {
    let sep = if g.kind[v] == Kind::Node {
        opt.node_sep
    } else {
        opt.edge_sep
    };
    (if side < 0 { g.left[v] } else { g.right[v] }) + sep / 2.0
}

// Brandes-Köpf horizontal coordinate assignment: four aligned layouts, balanced.
fn position(g: &mut G, opt: &LayeredOptions) -> Vec<f64> {
    let n = g.n;
    let max_rank = g.max_rank;
    let segments = g.ef.len();
    // The room each node takes towards its left and right neighbour.
    let gap_l: Vec<f64> = (0..n).map(|i| half_room(g, opt, i, -1)).collect();
    let gap_r: Vec<f64> = (0..n).map(|i| half_room(g, opt, i, 1)).collect();
    // Neighbours in left-to-right order, so the medians can be read off directly.
    let mut key = vec![0i32; segments];
    for e in 0..segments {
        key[e] = g.pos[g.et[e]];
    }
    for v in 0..n {
        if g.succ_start[v + 1] - g.succ_start[v] > 1 {
            sort_range(&mut g.succ_e, g.succ_start[v], g.succ_start[v + 1], &key);
        }
    }
    for e in 0..segments {
        key[e] = g.pos[g.ef[e]];
    }
    for v in 0..n {
        if g.pred_start[v + 1] - g.pred_start[v] > 1 {
            sort_range(&mut g.pred_e, g.pred_start[v], g.pred_start[v + 1], &key);
        }
    }
    let G {
        kind,
        ef,
        et,
        efd,
        etd,
        succ_start,
        succ_e,
        pred_start,
        pred_e,
        layer_start,
        order,
        pos,
        ..
    } = &*g;
    // An edge between two real nodes may not cross a dummy-to-dummy segment; mark those that would.
    let mut conflict = vec![false; segments];
    for r in 1..=max_rank {
        let prev_len = (layer_start[r] - layer_start[r - 1]) as i32;
        let s = layer_start[r];
        let end = layer_start[r + 1];
        let mut k0 = 0;
        let mut scan = s;
        for i in s..end {
            let v = order[i];
            let mut inner: Option<usize> = None;
            if is_dummy(kind[v]) {
                let u = ef[pred_e[pred_start[v]]];
                if is_dummy(kind[u]) {
                    inner = Some(u);
                }
            }
            let k1 = inner.map_or(prev_len, |u| pos[u]);
            if inner.is_some() || i == end - 1 {
                for j in scan..=i {
                    let wn = order[j];
                    let w_dummy = is_dummy(kind[wn]);
                    for &e in &pred_e[pred_start[wn]..pred_start[wn + 1]] {
                        let up = pos[ef[e]];
                        if (up < k0 || k1 < up) && !(w_dummy && is_dummy(kind[ef[e]])) {
                            conflict[e] = true;
                        }
                    }
                }
                scan = i + 1;
                k0 = k1;
            }
        }
    }
    // Scratch indices are u32 (graphs stay far below 2^32 nodes): half the memory of usize.
    let mut results: Vec<Vec<f64>> = Vec::with_capacity(4);
    let mut root = vec![0u32; n];
    let mut align = vec![0u32; n];
    // Offset of each node from its block's root, so that aligned edges meet at their attachment points.
    let mut shift = vec![0.0; n];
    let mut e_from = vec![0u32; n];
    let mut e_to = vec![0u32; n];
    let mut e_w = vec![0.0; n];
    let mut indeg = vec![0u32; n];
    let mut out_start = vec![0u32; n + 1];
    let mut out_e = vec![0u32; n];
    let mut fill = vec![0u32; n];
    let mut topo = vec![0u32; n];
    let mut x = vec![0.0; n];
    for variant in 0..4 {
        let up = variant < 2;
        let right = (variant & 1) == 1;
        let (start, list, other, own_dx, other_dx) = if up {
            (pred_start, pred_e, ef, etd, efd)
        } else {
            (succ_start, succ_e, et, efd, etd)
        };
        for i in 0..n {
            root[i] = i as u32;
            align[i] = i as u32;
            shift[i] = 0.0;
            indeg[i] = 0;
            out_start[i + 1] = 0;
            x[i] = 0.0;
        }
        for step in 0..=max_rank {
            let r = if up { step } else { max_rank - step };
            let s = layer_start[r];
            let end = layer_start[r + 1];
            let adjacent = if up { r as i64 - 1 } else { r as i64 + 1 };
            let adjacent_last = if adjacent >= 0 && adjacent <= max_rank as i64 {
                let a = adjacent as usize;
                layer_start[a + 1] as i32 - layer_start[a] as i32 - 1
            } else {
                0
            };
            let mut prev_idx = -1i32;
            let len = end - s;
            for step_i in 0..len {
                let i = if right { end - 1 - step_i } else { s + step_i };
                let v = order[i];
                let from = start[v];
                let d = start[v + 1] - from;
                if d == 0 {
                    continue;
                }
                let lo = from + ((d - 1) >> 1);
                let hi = from + (d >> 1);
                for pass in 0..2 {
                    if pass == 1 && lo == hi {
                        break;
                    }
                    let e = list[if (pass == 0) != right { lo } else { hi }];
                    let wn = other[e];
                    let idx = if right {
                        adjacent_last - pos[wn]
                    } else {
                        pos[wn]
                    };
                    if align[v] as usize == v && prev_idx < idx && !conflict[e] {
                        align[wn] = v as u32;
                        root[v] = root[wn];
                        align[v] = root[v];
                        shift[v] = shift[wn] + other_dx[e] - own_dx[e];
                        prev_idx = idx;
                    }
                }
            }
        }
        let mut block_edges = 0;
        for r in 0..=max_rank {
            let s = layer_start[r];
            let end = layer_start[r + 1];
            for i in s + 1..end {
                let a = if right { order[i] } else { order[i - 1] };
                let b = if right { order[i - 1] } else { order[i] };
                let sep = gap_r[order[i - 1]] + gap_l[order[i]];
                e_from[block_edges] = root[a];
                e_to[block_edges] = root[b];
                e_w[block_edges] = if right {
                    sep - shift[a] + shift[b]
                } else {
                    sep + shift[a] - shift[b]
                };
                indeg[root[b] as usize] += 1;
                out_start[root[a] as usize + 1] += 1;
                block_edges += 1;
            }
        }
        for i in 0..n {
            out_start[i + 1] += out_start[i];
        }
        fill.copy_from_slice(&out_start[..n]);
        for e in 0..block_edges {
            out_e[fill[e_from[e] as usize] as usize] = e as u32;
            fill[e_from[e] as usize] += 1;
        }
        let mut count = 0;
        for i in 0..n {
            if root[i] as usize == i && indeg[i] == 0 {
                topo[count] = i as u32;
                count += 1;
            }
        }
        let mut q = 0;
        while q < count {
            let v = topo[q] as usize;
            for k in out_start[v] as usize..out_start[v + 1] as usize {
                let e = out_e[k] as usize;
                let wn = e_to[e] as usize;
                if x[v] + e_w[e] > x[wn] {
                    x[wn] = x[v] + e_w[e];
                }
                indeg[wn] -= 1;
                if indeg[wn] == 0 {
                    topo[count] = wn as u32;
                    count += 1;
                }
            }
            q += 1;
        }
        for q in (0..count).rev() {
            let v = topo[q] as usize;
            let mut min = f64::INFINITY;
            for k in out_start[v] as usize..out_start[v + 1] as usize {
                let e = out_e[k] as usize;
                let cand = x[e_to[e] as usize] - e_w[e];
                if cand < min {
                    min = cand;
                }
            }
            if min != f64::INFINITY && min > x[v] {
                x[v] = min;
            }
        }
        let xs: Vec<f64> = (0..n)
            .map(|i| {
                (if right {
                    -x[root[i] as usize]
                } else {
                    x[root[i] as usize]
                }) + shift[i]
            })
            .collect();
        results.push(xs);
    }
    let mut narrowest = 0;
    let mut best_width = f64::INFINITY;
    let mut mins = [0.0; 4];
    let mut maxs = [0.0; 4];
    for k in 0..4 {
        // How far the rooms of this placement reach each way.
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        let placed = &results[k];
        for i in 0..n {
            if placed[i] - g.left[i] < lo {
                lo = placed[i] - g.left[i];
            }
            if placed[i] + g.right[i] > hi {
                hi = placed[i] + g.right[i];
            }
        }
        mins[k] = lo;
        maxs[k] = hi;
        if hi - lo < best_width {
            best_width = hi - lo;
            narrowest = k;
        }
    }
    for k in 0..4 {
        let delta = if (k & 1) == 0 {
            mins[narrowest] - mins[k]
        } else {
            maxs[narrowest] - maxs[k]
        };
        if delta != 0.0 {
            for v in results[k].iter_mut() {
                *v += delta;
            }
        }
    }
    let mut out = vec![0.0; n];
    for i in 0..n {
        let (mut a, mut b, mut c, mut d) =
            (results[0][i], results[1][i], results[2][i], results[3][i]);
        if a > b {
            std::mem::swap(&mut a, &mut b);
        }
        if c > d {
            std::mem::swap(&mut c, &mut d);
        }
        if a > c {
            std::mem::swap(&mut a, &mut c);
        }
        if b > d {
            b = d;
        }
        if b > c {
            std::mem::swap(&mut b, &mut c);
        }
        let _ = a;
        out[i] = (b + c) / 2.0;
    }
    out
}
