// Ported from @mermaid-js/core 13.0.0-beta.6, `src/layout/layered/compound.ts`, which is itself
// ported from Pele (https://github.com/obsidianmd/pele), `src/layout/compound.ts` at 3a2f075.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License.
// Pele: Copyright (c) 2026 kepano. MIT License.
// See THIRD_PARTY_NOTICES at the repository root.
//
// Changes from upstream: the closures that share the layout's state are methods of `Compound`,
// and the cache of level layouts is left out (a level's layout depends on its inputs only, so
// the cache saves time but changes nothing). The algorithm is unchanged.

//! Layout of a graph whose nodes may be nested in groups. Each group is laid out on its own, in
//! its own direction, and then placed in its parent as a single box. An edge that crosses a
//! group's border passes through a port on the side facing its other end.

use std::collections::HashMap;

use super::layered::{
    Groups, Kind, LEdge, LNode, LayeredOptions, ease, edge_on, floor_to, layered, ledge, lnode,
    mid_cell, orient,
};
use super::types::{Dir, Side, Size};
use super::units::{EngineMetrics, PX_ENGINE};
use crate::jsnum::{cmp, hypot, sort_by};

const MAX_PORTS: usize = 40000;
// Limit repeated layouts to small graphs.
const MAX_ORDERED_PORTS: usize = 400;
const MAX_ORDERED_EDGES: usize = 500;
// Crossing tolerance before trying independent group ordering.
const FLAT_SLACK: f64 = 1.5;
const FLAT_SPARE: f64 = 4.0;
// Tolerance for collinear points.
const IN_LINE: f64 = 0.5;
const CURVE_PIECES: usize = 3;
const CORNER_PIECES: usize = 2;
// Match the renderer's corner handles.
const HANDLE: f64 = 0.62;
const MAX_INSERT: usize = 128;

/// How routes are drawn, for counting their crossings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// S-curves, rounded corners.
    Curved,
    /// Right angles.
    Stepped,
    /// Straight lines.
    Linear,
}

/// The style the options draw routes in.
pub fn style_of(opt: &LayeredOptions) -> Style {
    if opt.tracks {
        Style::Stepped
    } else if opt.straight {
        Style::Linear
    } else {
        Style::Curved
    }
}

/// A node or group of a compound graph.
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)]
pub struct CNode {
    pub w: f64,
    pub h: f64,
    /// The group it is in (-1: none).
    pub parent: i32,
    pub is_group: bool,
    /// A group's own direction.
    pub dir: Option<Dir>,
    pub pad_x: f64,
    pub pad_top: f64,
    pub pad_bottom: f64,
    /// The title sits in the bottom padding.
    pub title_low: bool,
    /// The title's side: -1 left, 1 right, 0 the middle.
    pub title_side: f64,
    pub min_w: f64,
    /// Its place in the order it was written in.
    pub seq: f64,
    pub span: f64,
    /// Room round a box for its self-loops.
    pub loop_w: f64,
    pub loop_h: f64,
    /// How far the middle of the room laid out for it lies right of (below) its own middle, where
    /// a self-loop grows it on one side only.
    pub bias_x: f64,
    pub bias_y: f64,
    /// Output: the middle.
    pub x: f64,
    pub y: f64,
}

// A node's bias across the flow of a level that runs down (`vertical`) or across.
fn bias_across(node: &CNode, vertical: bool) -> f64 {
    if vertical { node.bias_x } else { node.bias_y }
}

/// A node with upstream's defaults (`cnode`).
pub fn cnode(w: f64, h: f64, parent: i32) -> CNode {
    CNode {
        w,
        h,
        parent,
        is_group: false,
        dir: None,
        pad_x: 0.0,
        pad_top: 0.0,
        pad_bottom: 0.0,
        title_low: false,
        title_side: 0.0,
        min_w: 0.0,
        seq: 0.0,
        span: 0.0,
        loop_w: 0.0,
        loop_h: 0.0,
        bias_x: 0.0,
        bias_y: 0.0,
        x: 0.0,
        y: 0.0,
    }
}

/// An edge of a compound graph.
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs)]
pub struct CEdge {
    pub src: usize,
    pub dst: usize,
    pub minlen: f64,
    pub label_w: f64,
    pub label_h: f64,
    /// Its source end label, and the room along the edge before it (D102, D607).
    pub start: Option<(Size, f64)>,
    /// Its target end label, and the room before it.
    pub end: Option<(Size, f64)>,
    /// The ends with an arrowhead, as `LEdge::heads` (D682).
    pub heads: u8,
    /// Where its ends with a port are held across the flow (D794): `srcDx`, `dstDx`.
    pub src_dx: Option<f64>,
    pub dst_dx: Option<f64>,
    /// Output: the route, as (x, y, axis) triples; axis 0 runs along y, 1 along x.
    pub route: Vec<f64>,
    pub label_x: f64,
    pub label_y: f64,
}

#[derive(Debug, Clone, Copy, Default)]
struct Bounds {
    count: usize,
    top: f64,
    bottom: f64,
    from_x: f64,
    from_y: f64,
    to_x: f64,
    to_y: f64,
}

#[derive(Default)]
struct Segs {
    ax: Vec<f64>,
    ay: Vec<f64>,
    bx: Vec<f64>,
    by: Vec<f64>,
    low: Vec<f64>,
    high: Vec<f64>,
    owner: Vec<usize>,
    // Endpoint flags: 1 for the first segment, 2 for the last.
    ends: Vec<u8>,
}

impl Segs {
    #[allow(clippy::too_many_arguments)]
    fn add(
        &mut self,
        b: &mut Bounds,
        ei: usize,
        part: u8,
        mut x0: f64,
        mut y0: f64,
        x1: f64,
        y1: f64,
    ) {
        let on = x0 == b.to_x
            && y0 == b.to_y
            && ((y1 == y0 && b.from_y == y0) || (x1 == x0 && b.from_x == x0));
        if on
            && b.count > 0
            && self.owner[b.count - 1] == ei
            && self.ends[b.count - 1] == part
            && (x0 - b.from_x) * (x1 - x0) + (y0 - b.from_y) * (y1 - y0) > 0.0
        {
            b.count -= 1;
            x0 = b.from_x;
            y0 = b.from_y;
        }
        b.from_x = x0;
        b.from_y = y0;
        b.to_x = x1;
        b.to_y = y1;
        let c = b.count;
        for v in [
            &mut self.ax,
            &mut self.ay,
            &mut self.bx,
            &mut self.by,
            &mut self.low,
            &mut self.high,
        ] {
            v.truncate(c);
        }
        self.owner.truncate(c);
        self.ends.truncate(c);
        self.ends.push(part);
        self.ax.push(x0.min(x1));
        self.bx.push(x0.max(x1));
        self.ay.push(if x0 <= x1 { y0 } else { y1 });
        self.by.push(if x0 <= x1 { y1 } else { y0 });
        let low = y0.min(y1);
        let high = y0.max(y1);
        self.low.push(low);
        self.high.push(high);
        if low < b.top {
            b.top = low;
        }
        if high > b.bottom {
            b.bottom = high;
        }
        self.owner.push(ei);
        b.count += 1;
    }
}

/// How often the routes cross, drawn in `style`. Crossings within `fan` of a shared node are not
/// counted.
pub fn route_crossings(nodes: &[CNode], edges: &[CEdge], style: Style, fan: f64) -> usize {
    let mut s = Segs::default();
    let mut b = Bounds {
        top: f64::INFINITY,
        bottom: f64::NEG_INFINITY,
        from_x: f64::NAN,
        from_y: f64::NAN,
        to_x: f64::NAN,
        to_y: f64::NAN,
        ..Bounds::default()
    };
    for (ei, e) in edges.iter().enumerate() {
        if e.src == e.dst {
            continue;
        }
        let r = &e.route;
        let aligned =
            |k: usize| (r[k] - r[k - 3]).abs() < 0.01 || (r[k + 1] - r[k - 2]).abs() < 0.01;
        let length = |k: usize| (r[k] - r[k - 3]).abs() + (r[k + 1] - r[k - 2]).abs();
        let turns = |k: usize| {
            style == Style::Curved
                && k > 0
                && k + 3 < r.len()
                && aligned(k)
                && aligned(k + 3)
                && length(k) >= 0.01
                && length(k + 3) >= 0.01
                && ((r[k] - r[k - 3]).abs() < 0.01) != ((r[k + 3] - r[k]).abs() < 0.01)
        };
        if r.is_empty() {
            continue;
        }
        let mut at_x = r[0];
        let mut at_y = r[1];
        let mut k = 3;
        while k < r.len() {
            let part = u8::from(k == 3) | if k == r.len() - 3 { 2 } else { 0 };
            let (x0, y0) = (at_x, at_y);
            let (x1, y1) = (r[k], r[k + 1]);
            at_x = x1;
            at_y = y1;
            if aligned(k) || style == Style::Linear {
                if !turns(k) {
                    s.add(&mut b, ei, part, x0, y0, x1, y1);
                    k += 3;
                    continue;
                }
                // Adjacent corners share a leg, so each gets half.
                let before = if turns(k - 3) {
                    length(k) / 2.0
                } else {
                    length(k)
                };
                let after = if turns(k + 3) {
                    length(k + 3) / 2.0
                } else {
                    length(k + 3)
                };
                let ux = (x1 - r[k - 3]) / length(k);
                let uy = (y1 - r[k - 2]) / length(k);
                let vx = (r[k + 3] - x1) / length(k + 3);
                let vy = (r[k + 4] - y1) / length(k + 3);
                let sx = x1 - ux * before;
                let sy = y1 - uy * before;
                s.add(&mut b, ei, part, x0, y0, sx, sy);
                let c1x = x1 - ux * before * (1.0 - HANDLE);
                let c1y = y1 - uy * before * (1.0 - HANDLE);
                let c2x = x1 + vx * after * (1.0 - HANDLE);
                let c2y = y1 + vy * after * (1.0 - HANDLE);
                at_x = x1 + vx * after;
                at_y = y1 + vy * after;
                let turn = part | if k + 3 == r.len() - 3 { 2 } else { 0 };
                let (mut px, mut py) = (sx, sy);
                for i in 1..=CORNER_PIECES {
                    let t = i as f64 / CORNER_PIECES as f64;
                    let u = 1.0 - t;
                    let x = u * u * u * sx
                        + 3.0 * u * u * t * c1x
                        + 3.0 * u * t * t * c2x
                        + t * t * t * at_x;
                    let y = u * u * u * sy
                        + 3.0 * u * u * t * c1y
                        + 3.0 * u * t * t * c2y
                        + t * t * t * at_y;
                    s.add(&mut b, ei, turn, px, py, x, y);
                    px = x;
                    py = y;
                }
                k += 3;
                continue;
            }
            let down = r[k + 2] == 0.0;
            if style == Style::Stepped {
                let mx = if down { x0 } else { (x0 + x1) / 2.0 };
                let my = if down { (y0 + y1) / 2.0 } else { y0 };
                let (nx, ny) = if down { (x1, my) } else { (mx, y1) };
                s.add(&mut b, ei, part, x0, y0, mx, my);
                s.add(&mut b, ei, part, mx, my, nx, ny);
                s.add(&mut b, ei, part, nx, ny, x1, y1);
                k += 3;
                continue;
            }
            // Approximate the rendered S-curve with straight segments.
            let c = if down {
                ease(x1 - x0, y1 - y0)
            } else {
                ease(y1 - y0, x1 - x0)
            };
            let (mut px, mut py) = (x0, y0);
            for i in 1..=CURVE_PIECES {
                let t = i as f64 / CURVE_PIECES as f64;
                let u = 1.0 - t;
                let across = t * t * (3.0 - 2.0 * t);
                let along = 3.0 * c * t * u * u + 3.0 * (1.0 - c) * t * t * u + t * t * t;
                let x = x0 + (x1 - x0) * if down { across } else { along };
                let y = y0 + (y1 - y0) * if down { along } else { across };
                s.add(&mut b, ei, part, px, py, x, y);
                px = x;
                py = y;
            }
            k += 3;
        }
    }
    let count = b.count;
    let (top, bottom) = (b.top, b.bottom);
    // Count each pair only in the first band shared by both segments.
    let bands = if bottom > top {
        crate::jsnum::round((count as f64).sqrt()) as usize
    } else {
        1
    };
    let scale = if bottom > top {
        bands as f64 / (bottom - top)
    } else {
        0.0
    };
    let band_of = |y: f64| ((bands as f64 - 1.0).min(((y - top) * scale).floor())) as usize;
    let mut first = vec![0usize; count];
    let mut band_start = vec![0usize; bands + 1];
    for p in 0..count {
        first[p] = band_of(s.low[p]);
        for bb in first[p]..=band_of(s.high[p]) {
            band_start[bb + 1] += 1;
        }
    }
    for bb in 0..bands {
        band_start[bb + 1] += band_start[bb];
    }
    let mut fill = band_start[..bands].to_vec();
    let mut in_band = vec![0usize; band_start[bands]];
    for p in 0..count {
        for bb in first[p]..=band_of(s.high[p]) {
            in_band[fill[bb]] = p;
            fill[bb] += 1;
        }
    }
    // Edges merging into a shared endpoint run do not count as crossings.
    let mut runs = vec![0.0; edges.len() * 8];
    let in_line = |r: &[f64], a: usize, b: usize, c: usize| {
        ((r[a] - r[b]).abs() < IN_LINE && (r[a] - r[c]).abs() < IN_LINE)
            || ((r[a + 1] - r[b + 1]).abs() < IN_LINE && (r[a + 1] - r[c + 1]).abs() < IN_LINE)
    };
    for (ei, e) in edges.iter().enumerate() {
        let r = &e.route;
        if r.len() < 6 {
            continue;
        }
        let mut k = 3;
        while k + 3 < r.len() && in_line(r, 0, k, k + 3) {
            k += 3;
        }
        let last = r.len() - 3;
        let mut j = last as isize - 3;
        while j >= 3 && in_line(r, last, j as usize, j as usize - 3) {
            j -= 3;
        }
        let j = j.max(0) as usize;
        runs[ei * 8..ei * 8 + 8].copy_from_slice(&[
            r[0],
            r[1],
            r[k],
            r[k + 1],
            r[j],
            r[j + 1],
            r[last],
            r[last + 1],
        ]);
    }
    let on_run = |ei: usize, end: u8, x: f64, y: f64| {
        let o = ei * 8 + if end == 1 { 0 } else { 4 };
        let x0 = runs[o];
        let y0 = runs[o + 1];
        let dx = runs[o + 2] - x0;
        let dy = runs[o + 3] - y0;
        let length = dx * dx + dy * dy;
        let t = if length > 0.0 {
            0f64.max(1f64.min(((x - x0) * dx + (y - y0) * dy) / length))
        } else {
            0.0
        };
        hypot(x - x0 - t * dx, y - y0 - t * dy) < IN_LINE
    };
    let mut total = 0;
    for band in 0..bands {
        let band_end = band_start[band + 1];
        let bs = band_start[band];
        if band_end - bs > MAX_INSERT {
            sort_by(&mut in_band[bs..band_end], |&p, &q| {
                cmp(s.ax[p] - s.ax[q]).then(p.cmp(&q))
            });
        } else {
            for i in bs + 1..band_end {
                let p = in_band[i];
                let mut j = i;
                while j > bs && s.ax[in_band[j - 1]] > s.ax[p] {
                    in_band[j] = in_band[j - 1];
                    j -= 1;
                }
                in_band[j] = p;
            }
        }
        for si in bs..band_end {
            let p = in_band[si];
            let dx = s.bx[p] - s.ax[p];
            let dy = s.by[p] - s.ay[p];
            let here = first[p] == band;
            for &q in &in_band[si + 1..band_end] {
                if s.ax[q] > s.bx[p] {
                    break;
                }
                if s.high[q] < s.low[p]
                    || s.low[q] > s.high[p]
                    || s.owner[p] == s.owner[q]
                    || (!here && first[q] != band)
                {
                    continue;
                }
                let d1 = dx * (s.ay[q] - s.ay[p]) - dy * (s.ax[q] - s.ax[p]);
                let d2 = dx * (s.by[q] - s.ay[p]) - dy * (s.bx[q] - s.ax[p]);
                // Treat points on the line as one side to count segment-boundary crossings once.
                if (d1 > 0.0) == (d2 > 0.0) {
                    continue;
                }
                let ex = s.bx[q] - s.ax[q];
                let ey = s.by[q] - s.ay[q];
                let d3 = ex * (s.ay[p] - s.ay[q]) - ey * (s.ax[p] - s.ax[q]);
                let d4 = ex * (s.by[p] - s.ay[q]) - ey * (s.bx[p] - s.ax[q]);
                if (d3 > 0.0) == (d4 > 0.0) {
                    continue;
                }
                let ep = &edges[s.owner[p]];
                let eq = &edges[s.owner[q]];
                let at = d3 / (d3 - d4);
                let x = s.ax[p] + at * dx;
                let y = s.ay[p] + at * dy;
                // Exclude fan-in and fan-out at shared nodes.
                let fanned = |v: usize, pe: u8, qe: u8| {
                    ((s.ends[p] & pe) != 0 && (s.ends[q] & qe) != 0)
                        || ((x - nodes[v].x).abs() < nodes[v].w / 2.0 + fan
                            && (y - nodes[v].y).abs() < nodes[v].h / 2.0 + fan)
                        || (on_run(s.owner[p], pe, x, y) && on_run(s.owner[q], qe, x, y))
                };
                if ep.src == eq.src && fanned(ep.src, 1, 1) {
                    continue;
                }
                if ep.src == eq.dst && fanned(ep.src, 1, 2) {
                    continue;
                }
                if ep.dst == eq.src && fanned(ep.dst, 2, 1) {
                    continue;
                }
                if ep.dst == eq.dst && fanned(ep.dst, 2, 2) {
                    continue;
                }
                total += 1;
            }
        }
    }
    total
}

/// Match Mermaid: groups crossed by edges inherit their parent's direction.
pub fn inherit_crossed_directions(nodes: &mut [CNode], ends: &[(usize, usize)]) {
    let ancestors = |nodes: &[CNode], i: usize| {
        let mut set = Vec::new();
        let mut p = nodes[i].parent;
        while p >= 0 && !set.contains(&(p as usize)) {
            set.push(p as usize);
            p = nodes[p as usize].parent;
        }
        set
    };
    for &(src, dst) in ends {
        if src == dst {
            continue;
        }
        let a = ancestors(nodes, src);
        let b = ancestors(nodes, dst);
        for &g in &a {
            if !b.contains(&g) {
                nodes[g].dir = None;
            }
        }
        for &g in &b {
            if !a.contains(&g) {
                nodes[g].dir = None;
            }
        }
    }
}

// The middle of a cell on the top side of `b`, off its corners, nearest the middle and at least
// `pitch` (else one cell) from where other routes already end there.
fn free_top(b: &CNode, edges: &[CEdge], grid: f64, pitch: f64) -> f64 {
    let top = b.y - b.h / 2.0;
    let lo = b.x - b.w / 2.0 + 1.5 * grid;
    let hi = b.x + b.w / 2.0 - 1.5 * grid;
    let mut used = Vec::new();
    for e in edges {
        let r = &e.route;
        if r.len() >= 6 {
            for k in [0, r.len() - 3] {
                if (r[k + 1] - top).abs() < 1e-6 && r[k] >= lo && r[k] <= hi {
                    used.push(r[k]);
                }
            }
        }
    }
    let mid = mid_cell(b.x, grid);
    let mut cells = Vec::new();
    let mut x = lo;
    while x <= hi + 1e-6 {
        cells.push(x);
        x += grid;
    }
    sort_by(&mut cells, |&p, &q| {
        cmp((p - mid).abs() - (q - mid).abs()).then(cmp(p - q))
    });
    for gap in [pitch.max(grid), grid] {
        for &x in &cells {
            if used.iter().all(|u| (u - x).abs() >= gap - 1e-6) {
                return x;
            }
        }
    }
    mid
}

// Where a line that wants to end at `want` on the top of `member` ends, so that it is not drawn
// on another line ending there (mermaid-js/mermaid#8824): the first place `pitch` clear of every
// x in `taken`, in steps of `pitch` from `want` to the right (the labels are on that side), else
// to the left, no nearer a corner than half a pitch. With no such place it stays at `want`.
fn free_across(want: f64, taken: &[f64], pitch: f64, member: &CNode) -> f64 {
    for step in [pitch, -pitch] {
        let mut x = want;
        while taken.iter().any(|t| (t - x).abs() < pitch - 1e-6) {
            // Past the member's edge and moving away it can only fail the test below: stop
            // (upstream walks on), so many lines on one member stay linear in its width.
            if 2.0 * (x - member.x).abs() > member.w - pitch && (x - member.x) * step > 0.0 {
                break;
            }
            x += step;
        }
        if 2.0 * (x - member.x).abs() <= member.w - pitch {
            return x;
        }
    }
    want
}

// The left end of a run `w` long from `start` on, `gap` clear of every line at `xs`.
fn clear_of(start: f64, w: f64, xs: &[f64], gap: f64) -> f64 {
    let mut at = start;
    let mut sorted = xs.to_vec();
    sort_by(&mut sorted, |&p, &q| cmp(p - q));
    for x in sorted {
        if x > at - gap && x < at + w + gap {
            at = x + gap;
        }
    }
    at
}

// Where the routes run straight down (or up) through the rows from `y0` to `y1`.
fn verticals_across(edges: &[CEdge], y0: f64, y1: f64) -> Vec<f64> {
    let mut xs = Vec::new();
    for e in edges {
        let r = &e.route;
        let mut k = 3;
        while k < r.len() {
            if (r[k] - r[k - 3]).abs() <= 1e-6 {
                let lo = r[k + 1].min(r[k - 2]);
                let hi = r[k + 1].max(r[k - 2]);
                if lo < y1 - 1e-6 && hi > y0 + 1e-6 {
                    xs.push(r[k]);
                }
            }
            k += 3;
        }
    }
    xs
}

// Whether `e`'s source end (`out`) or target end lies inside group `item` rather than on it.
fn endpoint_below(item: usize, e: &CEdge, out: bool) -> bool {
    (if out { e.src } else { e.dst }) != item
}

#[derive(Debug, Clone, Copy)]
struct OwnEdge {
    ei: usize,
    group: usize,
    member: usize,
    from_group: bool,
    offset: f64,
}

// The edges between a group and its own member (`stray`), in that order.
fn own_edges_of(
    stray: &[usize],
    edges: &[CEdge],
    depth: &[i32],
    grid: f64,
    pitch: f64,
) -> Vec<OwnEdge> {
    let mut out = Vec::new();
    let mut by_member: Vec<(usize, Vec<usize>)> = Vec::new();
    for &ei in stray {
        let e = &edges[ei];
        let from_group = depth[e.src] < depth[e.dst];
        let (group, member) = if from_group {
            (e.src, e.dst)
        } else {
            (e.dst, e.src)
        };
        let own = OwnEdge {
            ei,
            group,
            member,
            from_group,
            offset: 0.0,
        };
        out.push(own);
        if grid == 0.0 {
            let idx = out.len() - 1;
            match by_member.iter_mut().find(|(m, _)| *m == member) {
                Some((_, lines)) => lines.push(idx),
                None => by_member.push((member, vec![idx])),
            }
        }
    }
    for (_, lines) in by_member {
        let len = lines.len() as f64;
        for (k, idx) in lines.into_iter().enumerate() {
            out[idx].offset = (k as f64 - (len - 1.0) / 2.0) * pitch;
        }
    }
    out
}

// Whether a vertical run at an offset from the group's centre touches its top title.
fn under_top_title(group: &CNode, width: f64, offset: f64, clearance: f64) -> bool {
    let title = 0f64.max(group.min_w - 2.0 * group.pad_x) / 2.0;
    let mid = group.title_side * (width / 2.0 - group.pad_x - title);
    !group.title_low && title > 0.0 && (offset - mid).abs() < title + clearance
}

// The height a band of `labelled` edges' labels, one a row `gap_y` apart from `band_top` below the
// group's top, adds below the group's top padding.
fn own_band_height(labelled: &[&CEdge], band_top: f64, gap_y: f64, pad_top: f64) -> f64 {
    let mut height = 0.0;
    for e in labelled {
        height += e.label_h + gap_y;
    }
    0f64.max(band_top + height - pad_top)
}

// The box width, at least `box_w`, that keeps the labels' right edge `right` (from the content's
// left) `inset` inside the frame, with the content still centred.
fn widened_for_own_labels(box_w: f64, content_w: f64, right: f64, inset: f64, grid: f64) -> f64 {
    if grid == 0.0 {
        return box_w.max(2.0 * (right + inset) - content_w);
    }
    let mut w = box_w;
    while floor_to((w - content_w) / 2.0, grid) + right > w - inset + 1e-9 {
        w += 2.0 * grid;
    }
    w
}

/// Moves every node, route and label by (`ox`, `oy`).
pub fn shift_layout(nodes: &mut [CNode], edges: &mut [CEdge], ox: f64, oy: f64) {
    for c in nodes {
        c.x += ox;
        c.y += oy;
    }
    for e in edges {
        let mut k = 0;
        while k < e.route.len() {
            e.route[k] += ox;
            e.route[k + 1] += oy;
            k += 3;
        }
        e.label_x += ox;
        e.label_y += oy;
    }
}

fn start_side(dir: Dir) -> Side {
    match dir {
        Dir::TB => Side::Top,
        Dir::BT => Side::Bottom,
        Dir::LR => Side::Left,
        Dir::RL => Side::Right,
    }
}

#[derive(Debug, Clone)]
struct Port {
    e: usize,
    inner: usize,
    out: bool,
    side: Side,
    // On the top side of the group its edge's own member is in: it ends below the title (#415).
    below: bool,
    hint: f64,
    px: f64,
    py: f64,
    route: Vec<f64>,
}

#[derive(Debug, Clone, Copy)]
struct LevelEdge {
    e: usize,
    a: usize,
    b: usize,
}

#[derive(Debug, Clone)]
struct Level {
    id: i32,
    dir: Dir,
    items: Vec<usize>,
    edges: Vec<LevelEdge>,
    // The unlabelled edges between this level's group and its own member, in px (#405, #415).
    own: Vec<LevelEdge>,
    ports: Vec<Port>,
    // Port index by `edge * 2 + (out ? 0 : 1)`.
    port_of: HashMap<usize, usize>,
    routes: HashMap<usize, Vec<f64>>,
    x: f64,
    y: f64,
}

struct Built {
    lnodes: Vec<LNode>,
    ledges: Vec<LEdge>,
    dummies: Vec<i64>,
}

struct FarHint {
    ledge_of: Vec<i64>,
    points: Vec<Vec<f64>>,
    last: Vec<i32>,
}

// A level's place and its ports' places.
type LevelPlace = (f64, f64, Vec<(f64, f64)>);

struct Snapshot {
    nodes: Vec<(f64, f64, f64, f64)>,
    edges: Vec<(Vec<f64>, f64, f64)>,
    levels: Vec<LevelPlace>,
    total: (f64, f64),
}

struct Compound<'a> {
    nodes: &'a mut [CNode],
    edges: &'a mut [CEdge],
    opt: &'a LayeredOptions,
    mm: EngineMetrics,
    grid: f64,
    order: Vec<Level>,
    level_of: HashMap<i32, usize>,
    local: Vec<usize>,
    key: Vec<f64>,
    keyed: bool,
    far: Option<FarHint>,
    own_by_group: Vec<(usize, Vec<OwnEdge>)>,
    own_gap_x: f64,
    own_gap_y: f64,
    total: (f64, f64),
}

impl Compound<'_> {
    fn level(&self, id: usize) -> &Level {
        &self.order[self.level_of[&(id as i32)]]
    }

    fn inner_port(&self, item: usize, ei: usize, out: bool) -> &Port {
        let level = self.level(item);
        &level.ports[level.port_of[&(ei * 2 + usize::from(!out))]]
    }

    fn inner_port_mut(&mut self, item: usize, ei: usize, out: bool) -> &mut Port {
        let q = self.level_of[&(item as i32)];
        let level = &mut self.order[q];
        let idx = level.port_of[&(ei * 2 + usize::from(!out))];
        &mut level.ports[idx]
    }

    // Where the band of a group's own-edge labels starts below its top: on the grid the title is
    // on the border row.
    fn band_top(&self, g: &CNode) -> f64 {
        if self.grid != 0.0 {
            self.grid
        } else {
            g.pad_top
        }
    }

    // The room an edge-end label takes along the flow of its level, with the room before it (D102).
    fn end_room(&self, size: Option<(Size, f64)>, vertical: bool) -> f64 {
        match size {
            Some((size, along)) => (if vertical { size.height } else { size.width }) + along,
            None => 0.0,
        }
    }

    // Order outgoing ports at the group's last rank; break ties using the next rank.
    fn far_hint(&self, q: usize, port: &Port) -> f64 {
        let Some(far) = &self.far else {
            return f64::NAN;
        };
        let level = &self.order[q];
        let le = far.ledge_of[port.e];
        if le < 0 || level.id < 0 || !port.out || port.side != start_side(level.dir).opposite() {
            return f64::NAN;
        }
        let points = &far.points[le as usize];
        let last = far.last[level.id as usize] as f64;
        let mut inside = self.key[self.edges[port.e].src];
        let mut outside = 0.0;
        let mut k = 0;
        while k < points.len() {
            if points[k] == last {
                inside = points[k + 1];
            }
            if points[k] == last + 1.0 {
                outside = points[k + 1];
            }
            k += 2;
        }
        inside + outside * 1e-6
    }

    fn held(&self, item: usize, ei: usize, out: bool) -> bool {
        self.nodes[item].is_group && endpoint_below(item, &self.edges[ei], out)
    }

    fn offset(&self, item: usize, ei: usize, out: bool, sized: bool, vertical: bool) -> f64 {
        if !sized || !self.nodes[item].is_group || !endpoint_below(item, &self.edges[ei], out) {
            return 0.0;
        }
        let port = self.inner_port(item, ei, out);
        if vertical {
            port.px - self.nodes[item].w / 2.0
        } else {
            port.py - self.nodes[item].h / 2.0
        }
    }

    fn build(&mut self, q: usize, sized: bool) -> Built {
        let dir = self.order[q].dir;
        let vertical = dir.vertical();
        let start = start_side(dir);
        let grid = self.grid;
        let mut lnodes = Vec::new();
        let mut ledges = Vec::new();
        let items = self.order[q].items.clone();
        for (i, &item) in items.iter().enumerate() {
            self.local[item] = i;
            let node = &self.nodes[item];
            let sw = node.w + node.loop_w;
            let sh = node.h + node.loop_h;
            let mut ln = if sized {
                // The room laid out for the node, and the bias of its middle.
                let mut ln = lnode(
                    if vertical { sw } else { sh },
                    if vertical { sh } else { sw },
                    Kind::Node,
                );
                ln.bias = bias_across(node, vertical);
                ln
            } else {
                lnode(0.0, 0.0, Kind::Node)
            };
            // On the grid a group's ends may use its whole side off the corners, which it grows for.
            let inset = if grid != 0.0 {
                self.mm.corner
            } else {
                node.pad_x
            };
            ln.span = if node.is_group {
                node.span
                    .min((if vertical { node.w } else { node.h }) - 2.0 * inset)
            } else {
                node.span
            };
            ln.key = if self.keyed { self.key[item] } else { f64::NAN };
            lnodes.push(ln);
        }
        let level_edges = self.order[q].edges.clone();
        for le in &level_edges {
            let e = &self.edges[le.e];
            let mut edge = ledge(self.local[le.a], self.local[le.b], e.minlen, 0.0, 0.0);
            if sized {
                edge.label_w = if vertical { e.label_w } else { e.label_h };
                edge.label_h = if vertical { e.label_h } else { e.label_w };
                edge.heads = e.heads;
                let tail = if le.a == e.src { e.src_dx } else { None };
                let head = if le.b == e.dst { e.dst_dx } else { None };
                edge.tail_dx = match tail {
                    Some(dx) => dx,
                    None => self.offset(le.a, le.e, true, sized, vertical),
                };
                edge.head_dx = match head {
                    Some(dx) => dx,
                    None => self.offset(le.b, le.e, false, sized, vertical),
                };
                edge.tail_fixed = tail.is_some() || self.held(le.a, le.e, true);
                edge.port = tail.is_some() || head.is_some();
                edge.head_fixed = head.is_some() || self.held(le.b, le.e, false);
                if le.a == e.src {
                    edge.tail_end = self.end_room(e.start, vertical);
                }
                if le.b == e.dst {
                    edge.head_end = self.end_room(e.end, vertical);
                }
            }
            ledges.push(edge);
        }
        let ports = self.order[q].ports.clone();
        let mut dummies = vec![-1i64; ports.len()];
        for (i, port) in ports.iter().enumerate() {
            if port.side == start || port.side == start.opposite() {
                let d = lnodes.len();
                let mut ln = lnode(
                    0.0,
                    0.0,
                    if port.side == start {
                        Kind::StartPort
                    } else {
                        Kind::EndPort
                    },
                );
                let e = &self.edges[port.e];
                ln.key = if self.keyed {
                    self.key[if port.out { e.dst } else { e.src }]
                } else {
                    f64::NAN
                };
                ln.hint = if port.hint.is_nan() && self.keyed && self.far.is_some() {
                    self.far_hint(q, port)
                } else {
                    port.hint
                };
                lnodes.push(ln);
                dummies[i] = d as i64;
                let mut edge = if port.out {
                    ledge(self.local[port.inner], d, 1.0, 0.0, 0.0)
                } else {
                    ledge(d, self.local[port.inner], 1.0, 0.0, 0.0)
                };
                // An end with a port (D794) on the item, held where its plan puts it.
                let (item, dx) = if port.out {
                    (e.src, e.src_dx)
                } else {
                    (e.dst, e.dst_dx)
                };
                let held = if sized && port.inner == item {
                    dx
                } else {
                    None
                };
                if port.out {
                    edge.tail_dx = match held {
                        Some(dx) => dx,
                        None => self.offset(port.inner, port.e, true, sized, vertical),
                    };
                    edge.tail_fixed = held.is_some() || self.held(port.inner, port.e, true);
                    if sized && port.inner == e.src {
                        edge.tail_end = self.end_room(e.start, vertical);
                    }
                } else {
                    edge.head_dx = match held {
                        Some(dx) => dx,
                        None => self.offset(port.inner, port.e, false, sized, vertical),
                    };
                    edge.head_fixed = held.is_some() || self.held(port.inner, port.e, false);
                    if sized && port.inner == e.dst {
                        edge.head_end = self.end_room(e.end, vertical);
                    }
                }
                ledges.push(edge);
            } else {
                lnodes[self.local[port.inner]].pin =
                    if port.side == Side::Top || port.side == Side::Left {
                        -1.0
                    } else {
                        1.0
                    };
            }
        }
        Built {
            lnodes,
            ledges,
            dummies,
        }
    }

    // The member's middle in the box, through the item of this level that holds it, and the
    // rightmost x where a line of `own` may land on its member's top.
    fn rightmost_own_line(
        &self,
        q: usize,
        lnodes: &[LNode],
        box_x: &dyn Fn(&LNode) -> f64,
        own: &[OwnEdge],
    ) -> f64 {
        let level = &self.order[q];
        let grid = self.grid;
        let mut rightmost = f64::NEG_INFINITY;
        for o in own {
            let m = o.member;
            let mut d = m;
            let mut x = 0.0;
            while self.nodes[d].parent != level.id {
                x += self.nodes[d].x - if d == m { 0.0 } else { self.nodes[d].w / 2.0 };
                d = self.nodes[d].parent as usize;
            }
            let idx = level
                .items
                .iter()
                .position(|&it| it == d)
                .expect("an item of the level");
            let dx = box_x(&lnodes[idx]);
            let mid = if d == m {
                dx
            } else {
                dx - self.nodes[d].w / 2.0 + x
            };
            let half = self.nodes[m].w / 2.0;
            let line_x = if grid != 0.0 {
                mid + half
                    - if self.nodes[m].w >= 3.0 * grid {
                        1.5 * grid
                    } else {
                        grid / 2.0
                    }
            } else {
                mid + o.offset
            };
            rightmost = rightmost.max(line_x);
        }
        rightmost
    }

    // Where the lines into the level's members through its top border cross the band.
    fn top_border_crossings(
        &self,
        q: usize,
        lnodes: &[LNode],
        box_x: &dyn Fn(&LNode) -> f64,
        dummies: &[i64],
    ) -> Vec<f64> {
        let level = &self.order[q];
        let mut crossing = Vec::new();
        for (i, port) in level.ports.iter().enumerate() {
            if port.side != Side::Top {
                continue;
            }
            let d = dummies[i];
            if d >= 0 {
                crossing.push(box_x(&lnodes[d as usize]));
                continue;
            }
            let idx = level
                .items
                .iter()
                .position(|&it| it == port.inner)
                .expect("an item");
            let mut x = box_x(&lnodes[idx]);
            let item = &self.nodes[port.inner];
            if item.is_group && endpoint_below(port.inner, &self.edges[port.e], port.out) {
                x += self.inner_port(port.inner, port.e, port.out).px - item.w / 2.0;
            }
            crossing.push(x);
        }
        crossing
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            nodes: self.nodes.iter().map(|c| (c.x, c.y, c.w, c.h)).collect(),
            edges: self
                .edges
                .iter()
                .map(|e| (e.route.clone(), e.label_x, e.label_y))
                .collect(),
            levels: self
                .order
                .iter()
                .map(|l| (l.x, l.y, l.ports.iter().map(|p| (p.px, p.py)).collect()))
                .collect(),
            total: self.total,
        }
    }

    fn restore(&mut self, s: Snapshot) {
        for (c, &(x, y, w, h)) in self.nodes.iter_mut().zip(&s.nodes) {
            c.x = x;
            c.y = y;
            c.w = w;
            c.h = h;
        }
        for (e, (route, lx, ly)) in self.edges.iter_mut().zip(s.edges) {
            e.route = route;
            e.label_x = lx;
            e.label_y = ly;
        }
        for (level, (x, y, ports)) in self.order.iter_mut().zip(s.levels) {
            level.x = x;
            level.y = y;
            for (port, (px, py)) in level.ports.iter_mut().zip(ports) {
                port.px = px;
                port.py = py;
            }
        }
        self.total = s.total;
    }

    fn place(&mut self) {
        // Rank parents first to determine which group sides edges cross.
        for q in 0..self.order.len() {
            let ports = self.order[q].ports.clone();
            for port in &ports {
                if self.nodes[port.inner].is_group
                    && endpoint_below(port.inner, &self.edges[port.e], port.out)
                {
                    self.inner_port_mut(port.inner, port.e, port.out).side = port.side;
                }
            }
            if self.order[q].edges.is_empty() {
                continue;
            }
            let needed = self.order[q].edges.iter().any(|le| {
                let e = &self.edges[le.e];
                (self.nodes[le.a].is_group && e.src != le.a)
                    || (self.nodes[le.b].is_group && e.dst != le.b)
            });
            if !needed {
                continue;
            }
            let Built {
                lnodes, mut ledges, ..
            } = self.build(q, false);
            orient(&lnodes, &mut ledges);
            let start = start_side(self.order[q].dir);
            let level_edges = self.order[q].edges.clone();
            for (i, le) in level_edges.iter().enumerate() {
                let (src, dst) = (self.edges[le.e].src, self.edges[le.e].dst);
                let a_above = !ledges[i].reversed;
                if self.nodes[le.a].is_group && src != le.a {
                    self.inner_port_mut(le.a, le.e, true).side =
                        if a_above { start.opposite() } else { start };
                }
                if self.nodes[le.b].is_group && dst != le.b {
                    self.inner_port_mut(le.b, le.e, false).side =
                        if a_above { start } else { start.opposite() };
                }
            }
        }
        // Lay out children first so their sizes are known.
        let grid = self.grid;
        for q in (0..self.order.len()).rev() {
            let level_id = self.order[q].id;
            let group_idx = (level_id >= 0).then_some(level_id as usize);
            let dir = self.order[q].dir;
            let vertical = dir.vertical();
            let flip = matches!(dir, Dir::BT | Dir::RL);
            let built = self.build(q, true);
            let dummies = built.dummies;
            let mut lnodes = built.lnodes;
            let mut ledges = built.ledges;
            let size = layered(&mut lnodes, &mut ledges, self.opt);
            let content_w = if vertical { size.width } else { size.height };
            let content_h = if vertical { size.height } else { size.width };
            let group = group_idx.map(|g| self.nodes[g].clone());
            let pad_x = group.as_ref().map_or(0.0, |g| g.pad_x);
            let pad_top = group.as_ref().map_or(0.0, |g| g.pad_top);
            let mut box_w = (content_w + 2.0 * pad_x).max(group.as_ref().map_or(0.0, |g| g.min_w));
            // On the grid a frame wider than its content keeps the content centred.
            if grid != 0.0
                && !self.order[q].items.is_empty()
                && (crate::jsnum::round((box_w - content_w) / grid) as i64) % 2 != 0
            {
                box_w += grid;
            }
            let across = |ly: f64| if flip { size.height - ly } else { ly };
            // Room for the labels of the group's edges to its own members.
            let mut band_h = 0.0;
            let own = group_idx.and_then(|g| {
                self.own_by_group
                    .iter()
                    .find(|(id, _)| *id == g)
                    .map(|(_, own)| own.clone())
            });
            let labelled: Vec<usize> = own
                .as_ref()
                .map(|own| {
                    own.iter()
                        .filter(|o| self.edges[o.ei].label_w > 0.0)
                        .map(|o| o.ei)
                        .collect()
                })
                .unwrap_or_default();
            if let (Some(group), Some(own)) = (group.as_ref(), own.as_ref())
                && !labelled.is_empty()
            {
                let box_x = |ln: &LNode| if vertical { ln.x } else { across(ln.y) };
                let labelled_edges: Vec<&CEdge> =
                    labelled.iter().map(|&ei| &self.edges[ei]).collect();
                band_h = own_band_height(
                    &labelled_edges,
                    self.band_top(group),
                    self.own_gap_y,
                    pad_top,
                );
                let mut widest: f64 = 0.0;
                for e in &labelled_edges {
                    widest = widest.max(e.label_w);
                }
                let crossing = self.top_border_crossings(q, &lnodes, &box_x, &dummies);
                let lines = self.rightmost_own_line(q, &lnodes, &box_x, own);
                let right =
                    clear_of(lines + self.own_gap_x, widest, &crossing, self.own_gap_x) + widest;
                box_w = widened_for_own_labels(
                    box_w,
                    content_w,
                    right,
                    if grid != 0.0 { grid } else { pad_x },
                    grid,
                );
            }
            if self.order[q].ports.iter().any(|p| p.below) {
                band_h += self.opt.port_sep;
            }
            let box_h = content_h + pad_top + band_h + group.as_ref().map_or(0.0, |g| g.pad_bottom);
            let off_x = if grid != 0.0 {
                floor_to((box_w - content_w) / 2.0, grid)
            } else {
                (box_w - content_w) / 2.0
            };
            let off_y = pad_top + band_h;
            let tx = |lx: f64, ly: f64| off_x + if vertical { lx } else { across(ly) };
            let ty = |lx: f64, ly: f64| off_y + if vertical { across(ly) } else { lx };
            let axis = if vertical { 0.0 } else { 1.0 };
            let convert = |points: &[f64]| {
                let mut out = Vec::with_capacity(points.len() / 2 * 3);
                let mut i = 0;
                while i < points.len() {
                    out.extend([
                        tx(points[i], points[i + 1]),
                        ty(points[i], points[i + 1]),
                        axis,
                    ]);
                    i += 2;
                }
                out
            };
            let items = self.order[q].items.clone();
            for (i, &item) in items.iter().enumerate() {
                self.nodes[item].x = tx(lnodes[i].x, lnodes[i].y);
                self.nodes[item].y = ty(lnodes[i].x, lnodes[i].y);
            }
            let level_edges = self.order[q].edges.clone();
            for (i, le) in level_edges.iter().enumerate() {
                let edge = &ledges[i];
                self.order[q].routes.insert(le.e, convert(&edge.points));
                let e = &mut self.edges[le.e];
                if e.label_w > 0.0 {
                    e.label_x = tx(edge.label_x, edge.label_y);
                    e.label_y = ty(edge.label_x, edge.label_y);
                }
            }
            let mut k = level_edges.len();
            for i in 0..self.order[q].ports.len() {
                let port = self.order[q].ports[i].clone();
                let item = self.nodes[port.inner].clone();
                if dummies[i] >= 0 {
                    let mut route = convert(&ledges[k].points);
                    k += 1;
                    let at = if port.out { route.len() - 3 } else { 0 };
                    let mut bx = route[at];
                    let mut by = route[at + 1];
                    match port.side {
                        Side::Top => {
                            let blocked = port.below
                                && group.as_ref().is_some_and(|g| {
                                    under_top_title(
                                        g,
                                        box_w,
                                        bx - box_w / 2.0,
                                        self.mm.end_label_across,
                                    )
                                });
                            by = if blocked { pad_top } else { 0.0 };
                        }
                        Side::Bottom => by = box_h,
                        Side::Left => bx = 0.0,
                        Side::Right => bx = box_w,
                    }
                    if port.out {
                        route.extend([bx, by, axis]);
                    } else {
                        route.splice(0..0, [bx, by, axis]);
                    }
                    let p = &mut self.order[q].ports[i];
                    p.px = bx;
                    p.py = by;
                    p.route = route;
                    continue;
                }
                let mut ix = item.x;
                let mut iy = item.y;
                let below =
                    item.is_group && endpoint_below(port.inner, &self.edges[port.e], port.out);
                if below {
                    let inner = self.inner_port(port.inner, port.e, port.out);
                    ix += inner.px - item.w / 2.0;
                    iy += inner.py - item.h / 2.0;
                } else {
                    match port.side {
                        Side::Top => iy -= item.h / 2.0,
                        Side::Bottom => iy += item.h / 2.0,
                        Side::Left => ix -= item.w / 2.0,
                        Side::Right => ix += item.w / 2.0,
                    }
                }
                // On the grid, a line runs through the middle of a cell.
                if grid != 0.0 && !below {
                    if port.side == Side::Top || port.side == Side::Bottom {
                        ix = mid_cell(ix, grid);
                    } else {
                        iy = mid_cell(iy, grid);
                    }
                }
                let mut bx = ix;
                let mut by = iy;
                match port.side {
                    Side::Top => by = 0.0,
                    Side::Bottom => by = box_h,
                    Side::Left => bx = 0.0,
                    Side::Right => bx = box_w,
                }
                let a = if port.side == Side::Top || port.side == Side::Bottom {
                    0.0
                } else {
                    1.0
                };
                let p = &mut self.order[q].ports[i];
                p.px = bx;
                p.py = by;
                p.route = if port.out {
                    vec![ix, iy, a, bx, by, a]
                } else {
                    vec![bx, by, a, ix, iy, a]
                };
            }
            match group_idx {
                Some(g) => {
                    self.nodes[g].w = box_w;
                    self.nodes[g].h = box_h;
                }
                None => self.total = (box_w, box_h),
            }
        }
        for q in 0..self.order.len() {
            let (ox, oy) = (self.order[q].x, self.order[q].y);
            let items = self.order[q].items.clone();
            for item in items {
                let node = &mut self.nodes[item];
                node.x += ox;
                node.y += oy;
                if node.is_group {
                    let (cx, cy) = (node.x - node.w / 2.0, node.y - node.h / 2.0);
                    let c = self.level_of[&(item as i32)];
                    self.order[c].x = cx;
                    self.order[c].y = cy;
                }
            }
        }
        let append = |route: &mut Vec<f64>, part: &[f64], ox: f64, oy: f64| {
            let mut i = 0;
            while i < part.len() {
                let x = part[i] + ox;
                let y = part[i + 1] + oy;
                let len = route.len();
                if !(len >= 3
                    && (route[len - 3] - x).abs() < 0.01
                    && (route[len - 2] - y).abs() < 0.01)
                {
                    route.extend([x, y, part[i + 2]]);
                }
                i += 3;
            }
        };
        for q in 0..self.order.len() {
            let level = &self.order[q];
            // An edge between a group and its own member runs only through its ports: from the
            // group's border inwards, level by level, or outwards to it (#415).
            for le in level.edges.iter().chain(&level.own) {
                let e = &self.edges[le.e];
                let mut route = Vec::new();
                let mut item = e.src;
                while item as i32 != level.id && self.nodes[item].parent != level.id {
                    let lv = self.level(self.nodes[item].parent as usize);
                    let port = &lv.ports[lv.port_of[&(le.e * 2)]];
                    append(&mut route, &port.route, lv.x, lv.y);
                    item = self.nodes[item].parent as usize;
                }
                let own = || {
                    let k = le.e * 2 + usize::from(e.src as i32 == level.id);
                    &level.ports[level.port_of[&k]].route
                };
                let part = level.routes.get(&le.e).unwrap_or_else(own);
                append(&mut route, part, level.x, level.y);
                let mut inward = Vec::new();
                let mut item = e.dst;
                while item as i32 != level.id && self.nodes[item].parent != level.id {
                    inward.push(self.nodes[item].parent as usize);
                    item = self.nodes[item].parent as usize;
                }
                for &g in inward.iter().rev() {
                    let lv = self.level(g);
                    let port = &lv.ports[lv.port_of[&(le.e * 2 + 1)]];
                    append(&mut route, &port.route, lv.x, lv.y);
                }
                let (lx, ly) = (level.x, level.y);
                let e = &mut self.edges[le.e];
                e.route = route;
                if e.label_w > 0.0 {
                    e.label_x += lx;
                    e.label_y += ly;
                }
            }
        }
    }
}

/// Lays out a graph whose nodes may be nested in groups. Returns the drawing's size.
pub fn compound_layout(
    nodes: &mut [CNode],
    edges: &mut [CEdge],
    root_dir: Dir,
    opt: &LayeredOptions,
) -> (f64, f64) {
    let mm = opt.metrics.unwrap_or(PX_ENGINE);
    let grid = match opt.grid {
        Some(g) if g > 0.0 => g,
        _ => 0.0,
    };
    let n = nodes.len();
    let mut order: Vec<Level> = Vec::new();
    let mut level_of: HashMap<i32, usize> = HashMap::new();
    let make_level = |order: &mut Vec<Level>,
                      level_of: &mut HashMap<i32, usize>,
                      id: i32,
                      dir: Dir,
                      items: Vec<usize>| {
        level_of.insert(id, order.len());
        order.push(Level {
            id,
            dir,
            items,
            edges: Vec::new(),
            ports: Vec::new(),
            own: Vec::new(),
            port_of: HashMap::new(),
            routes: HashMap::new(),
            x: 0.0,
            y: 0.0,
        });
    };
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut root_items = Vec::new();
    for i in 0..n {
        let p = nodes[i].parent;
        if p >= 0 && (p as usize) < n && p as usize != i && nodes[p as usize].is_group {
            children[p as usize].push(i);
        } else {
            nodes[i].parent = -1;
            root_items.push(i);
        }
    }
    make_level(&mut order, &mut level_of, -1, root_dir, root_items);
    let mut depth = vec![0i32; n];
    let mut placed = vec![false; n];
    let descend = |order: &mut Vec<Level>,
                   level_of: &mut HashMap<i32, usize>,
                   depth: &mut Vec<i32>,
                   placed: &mut Vec<bool>,
                   children: &Vec<Vec<usize>>,
                   nodes: &[CNode],
                   from: usize| {
        let mut q = from;
        while q < order.len() {
            let (id, dir, items) = (order[q].id, order[q].dir, order[q].items.clone());
            for item in items {
                placed[item] = true;
                depth[item] = if id < 0 { 0 } else { depth[id as usize] + 1 };
                if nodes[item].is_group {
                    make_level(
                        order,
                        level_of,
                        item as i32,
                        nodes[item].dir.unwrap_or(dir),
                        children[item].clone(),
                    );
                }
            }
            q += 1;
        }
    };
    descend(
        &mut order,
        &mut level_of,
        &mut depth,
        &mut placed,
        &children,
        nodes,
        0,
    );
    // Groups that contain each other are unreachable from the root; lift them out.
    for i in 0..n {
        if placed[i] {
            continue;
        }
        let former = nodes[i].parent as usize;
        children[former].retain(|&c| c != i);
        nodes[i].parent = -1;
        order[0].items.push(i);
        placed[i] = true;
        depth[i] = 0;
        if nodes[i].is_group {
            let from = order.len();
            make_level(
                &mut order,
                &mut level_of,
                i as i32,
                nodes[i].dir.unwrap_or(root_dir),
                children[i].clone(),
            );
            descend(
                &mut order,
                &mut level_of,
                &mut depth,
                &mut placed,
                &children,
                nodes,
                from,
            );
        }
    }
    for q in (1..order.len()).rev() {
        let mut seq = f64::INFINITY;
        for &item in &order[q].items {
            if nodes[item].seq < seq {
                seq = nodes[item].seq;
            }
        }
        if seq != f64::INFINITY {
            nodes[order[q].id as usize].seq = seq;
        }
    }
    for level in order.iter_mut() {
        sort_by(&mut level.items, |&a, &b| {
            cmp(nodes[a].seq - nodes[b].seq).then(a.cmp(&b))
        });
    }
    // Every group border an edge crosses costs a port. Past the budget, an edge is drawn between
    // the groups that hold its ends, at the level they share.
    let mut ports = 0usize;
    let mut own_ports = 0usize;
    for e in edges.iter_mut() {
        let mut a = e.src;
        let mut b = e.dst;
        let mut crossed = 0;
        while depth[a] > depth[b] {
            a = nodes[a].parent as usize;
            crossed += 1;
        }
        while depth[b] > depth[a] {
            b = nodes[b].parent as usize;
            crossed += 1;
        }
        while a != b && nodes[a].parent != nodes[b].parent {
            a = nodes[a].parent as usize;
            b = nodes[b].parent as usize;
            crossed += 2;
        }
        // An unlabelled edge between a group and its own member (px) takes a port in every
        // level down to the member too: it counts against the budget, though not towards
        // `ports`, which decides the ordering below as upstream counts it.
        let own = a == b;
        if own && (grid != 0.0 || e.label_w > 0.0) {
            continue;
        }
        if ports + own_ports + crossed > MAX_PORTS {
            e.src = a;
            e.dst = b;
        } else if own {
            own_ports += crossed;
        } else {
            ports += crossed;
        }
    }
    let mut loops = Vec::new();
    let mut stray = Vec::new();
    for ei in 0..edges.len() {
        let e = &mut edges[ei];
        e.route = Vec::new();
        if e.src == e.dst {
            loops.push(ei);
            continue;
        }
        let mut a = e.src;
        let mut b = e.dst;
        let mut a_path = Vec::new();
        let mut b_path = Vec::new();
        while depth[a] > depth[b] {
            a_path.push(a);
            a = nodes[a].parent as usize;
        }
        while depth[b] > depth[a] {
            b_path.push(b);
            b = nodes[b].parent as usize;
        }
        if a == b {
            // Unlabelled edges between a group and its own member, in px (#405, #415).
            if grid != 0.0 || e.label_w > 0.0 {
                stray.push(ei);
                continue;
            }
            order[level_of[&(a as i32)]]
                .own
                .push(LevelEdge { e: ei, a, b });
        } else {
            while nodes[a].parent != nodes[b].parent {
                a_path.push(a);
                b_path.push(b);
                a = nodes[a].parent as usize;
                b = nodes[b].parent as usize;
            }
            let q = level_of[&nodes[a].parent];
            order[q].edges.push(LevelEdge { e: ei, a, b });
        }
        // A port in each level the edge crosses a border of. An edge between a group and its own
        // member (`a` = `b`, the group) has one in every level from the group down to the member,
        // so it is laid out inside the group like an edge that crosses it: in through the side the
        // levels start at, or out through the side they end at.
        for (path, out) in [(&a_path, true), (&b_path, false)] {
            for &inner in path {
                let q = level_of[&nodes[inner].parent];
                let level = &mut order[q];
                let mut side = Side::Top;
                if a == b {
                    side = start_side(level.dir);
                    if out {
                        side = side.opposite();
                    }
                }
                let below = a == b && level.id == a as i32 && side == Side::Top;
                level
                    .port_of
                    .insert(ei * 2 + usize::from(!out), level.ports.len());
                level.ports.push(Port {
                    e: ei,
                    inner,
                    out,
                    side,
                    below,
                    hint: f64::NAN,
                    px: 0.0,
                    py: 0.0,
                    route: Vec::new(),
                });
            }
        }
    }
    // Edges between a group and its own member, by group.
    let own_edges = own_edges_of(&stray, edges, &depth, grid, mm.port_pitch);
    let mut own_by_group: Vec<(usize, Vec<OwnEdge>)> = Vec::new();
    for own in &own_edges {
        match own_by_group.iter_mut().find(|(g, _)| *g == own.group) {
            Some((_, list)) => list.push(*own),
            None => own_by_group.push((own.group, vec![*own])),
        }
    }
    let own_gap_x = if grid != 0.0 {
        grid / 2.0
    } else {
        mm.end_label_across.max(mm.port_pitch / 2.0)
    };
    let own_gap_y = if grid != 0.0 { 0.0 } else { mm.loop_gap };
    let ordered = ports > 1 && ports <= MAX_ORDERED_PORTS && edges.len() <= MAX_ORDERED_EDGES;
    // Use a flat layout to coordinate node and port order across groups.
    let mut key = vec![f64::NAN; n];
    let mut flat_crossings = 0usize;
    let mut far: Option<FarHint> = None;
    let flat = order.len() > 1 && ordered && order.iter().all(|level| level.dir == root_dir);
    if flat {
        let vertical = root_dir.vertical();
        let mut leaf = vec![-1i64; n];
        let mut group = vec![-1i32; n];
        let mut lnodes = Vec::new();
        let mut of = Vec::new();
        let mut parent: Vec<i32> = Vec::new();
        for i in 0..n {
            if !nodes[i].is_group {
                continue;
            }
            group[i] = parent.len() as i32;
            parent.push(-1);
        }
        for i in 0..n {
            let p = nodes[i].parent;
            if nodes[i].is_group {
                parent[group[i] as usize] = if p >= 0 { group[p as usize] } else { -1 };
            } else {
                leaf[i] = lnodes.len() as i64;
                let mut ln = lnode(
                    if vertical { nodes[i].w } else { nodes[i].h },
                    if vertical { nodes[i].h } else { nodes[i].w },
                    Kind::Node,
                );
                ln.bias = bias_across(&nodes[i], vertical);
                lnodes.push(ln);
                of.push(if p >= 0 { group[p as usize] } else { -1 });
            }
        }
        let mut ledges = Vec::new();
        let mut ledge_of = vec![-1i64; edges.len()];
        for (ei, e) in edges.iter().enumerate() {
            if e.src == e.dst || leaf[e.src] < 0 || leaf[e.dst] < 0 {
                continue;
            }
            ledge_of[ei] = ledges.len() as i64;
            ledges.push(ledge(
                leaf[e.src] as usize,
                leaf[e.dst] as usize,
                e.minlen,
                if vertical { e.label_w } else { e.label_h },
                if vertical { e.label_h } else { e.label_w },
            ));
        }
        let flat_opt = LayeredOptions {
            groups: Some(Groups { of, parent }),
            order_only: true,
            ..opt.clone()
        };
        let flat_layout = layered(&mut lnodes, &mut ledges, &flat_opt);
        flat_crossings = flat_layout
            .crossings
            .unwrap_or(0)
            .min(flat_layout.declared.unwrap_or(0));
        let mut sum = vec![0.0; n];
        let mut count = vec![0i32; n];
        // Last rank occupied by each group.
        let mut last = vec![-1i32; n];
        for i in 0..n {
            if leaf[i] < 0 {
                continue;
            }
            let ln = &lnodes[leaf[i] as usize];
            key[i] = ln.x;
            let mut p = nodes[i].parent;
            while p >= 0 {
                let pu = p as usize;
                sum[pu] += key[i];
                count[pu] += 1;
                last[pu] = last[pu].max(ln.rank);
                p = nodes[pu].parent;
            }
        }
        for i in 0..n {
            if count[i] > 0 {
                key[i] = sum[i] / count[i] as f64;
            }
        }
        far = Some(FarHint {
            ledge_of,
            points: ledges.into_iter().map(|e| e.points).collect(),
            last,
        });
    }
    let mut c = Compound {
        nodes,
        edges,
        opt,
        mm,
        grid,
        order,
        level_of,
        local: vec![0; n],
        key,
        keyed: flat,
        far,
        own_by_group,
        own_gap_x,
        own_gap_y,
        total: (0.0, 0.0),
    };
    // The flat layout ignores group boxes, so independent ordering may yield fewer crossings.
    let style = style_of(opt);
    c.place();
    let mut crossings: i64 = -1;
    if flat {
        let found = route_crossings(c.nodes, c.edges, style, mm.fan);
        crossings = found as i64;
        if found as f64 > flat_crossings as f64 * FLAT_SLACK + FLAT_SPARE {
            let first = c.snapshot();
            c.keyed = false;
            c.place();
            let own = route_crossings(c.nodes, c.edges, style, mm.fan);
            if own >= found {
                c.keyed = true;
                c.restore(first);
            } else {
                crossings = own as i64;
            }
        }
    }
    // Refine port order using routes outside each group. Skip this if independent ordering won.
    if c.keyed == flat && ordered {
        let mut again = false;
        for q in 0..c.order.len() {
            let level_id = c.order[q].id;
            if level_id < 0 {
                continue;
            }
            let bx0 = c.nodes[level_id as usize].clone();
            let vertical = c.order[q].dir.vertical();
            let end = start_side(c.order[q].dir).opposite();
            let mut seen: Vec<(f64, f64)> = Vec::new();
            let (lx, ly) = (c.order[q].x, c.order[q].y);
            for pi in 0..c.order[q].ports.len() {
                let port = &c.order[q].ports[pi];
                if port.side != end {
                    continue;
                }
                // Skip the straight run out of the port to find where the edge turns.
                let route = &c.edges[port.e].route;
                let bx = lx + port.px;
                let by = ly + port.py;
                let mut at: i64 = -1;
                let mut k = 0;
                while k < route.len() && (at < 0 || port.out) {
                    if (route[k] - bx).abs() < 0.01 && (route[k + 1] - by).abs() < 0.01 {
                        at = k as i64;
                    }
                    k += 3;
                }
                if at < 0 {
                    continue;
                }
                let a = if vertical { 0 } else { 1 };
                let step: i64 = if port.out { 3 } else { -3 };
                let mut next = at + step;
                while next >= 0
                    && (next as usize) < route.len()
                    && (route[next as usize + a] - route[at as usize + a]).abs() < IN_LINE
                {
                    next += step;
                }
                if next < 0 || next as usize >= route.len() {
                    continue;
                }
                let hint = route[next as usize + a]
                    - if vertical {
                        bx0.x - bx0.w / 2.0
                    } else {
                        bx0.y - bx0.h / 2.0
                    };
                let along = if vertical { port.px } else { port.py };
                c.order[q].ports[pi].hint = hint;
                seen.push((along, hint));
            }
            sort_by(&mut seen, |p, q| cmp(p.0 - q.0));
            for i in 1..seen.len() {
                if seen[i - 1].1 > seen[i].1 {
                    again = true;
                }
            }
        }
        if again {
            let before = if crossings >= 0 {
                crossings as usize
            } else {
                route_crossings(c.nodes, c.edges, style, mm.fan)
            };
            if before > 0 {
                let first = c.snapshot();
                c.place();
                if route_crossings(c.nodes, c.edges, style, mm.fan) >= before {
                    c.restore(first);
                }
            }
        }
    }
    let total = c.total;
    let band_tops: Vec<(usize, f64)> = c
        .own_by_group
        .iter()
        .map(|(g, _)| (*g, c.band_top(&c.nodes[*g])))
        .collect();
    let own_by_group = std::mem::take(&mut c.own_by_group);
    let (nodes, edges) = (c.nodes, c.edges);
    for o in &own_edges {
        // Between a group and its own member, either way: down from the group's top to the
        // member's top.
        let group = &nodes[o.group];
        let member = &nodes[o.member];
        let top = member.y - member.h / 2.0;
        let (x, frame);
        if grid != 0.0 {
            x = free_top(member, edges, grid, edge_on(mm.port_pitch, grid));
            frame = group.y - group.h / 2.0 + grid;
        } else {
            // Where the other edges of the member, the own ones placed before this one too, end
            // on its top.
            let m = o.member;
            let taken: Vec<f64> = edges
                .iter()
                .enumerate()
                .filter_map(|(oi, e)| {
                    let r = &e.route;
                    let k = if e.dst == m {
                        r.len().checked_sub(3)?
                    } else if e.src == m {
                        0
                    } else {
                        return None;
                    };
                    (oi != o.ei && r.len() > k + 1 && (r[k + 1] - top).abs() < 1e-6).then(|| r[k])
                })
                .collect();
            x = free_across(member.x + o.offset, &taken, mm.port_pitch, member);
            let mut f = group.y - group.h / 2.0;
            if under_top_title(group, group.w, x - group.x, mm.end_label_across) {
                f += group.pad_top;
            }
            frame = f;
        }
        edges[o.ei].route = if o.from_group {
            vec![x, frame, 0.0, x, top, 0.0]
        } else {
            vec![x, top, 0.0, x, frame, 0.0]
        };
    }
    // Their labels: one a row in the band below the group's title, right of all its such lines.
    for (g, own) in &own_by_group {
        let group = &nodes[*g];
        let mut rightmost_line = f64::NEG_INFINITY;
        for o in own {
            rightmost_line = rightmost_line.max(edges[o.ei].route[0]);
        }
        let band_top = band_tops
            .iter()
            .find(|(id, _)| id == g)
            .map_or(0.0, |b| b.1);
        let mut y = group.y - group.h / 2.0 + band_top;
        for o in own {
            let (label_w, label_h) = (edges[o.ei].label_w, edges[o.ei].label_h);
            if label_w <= 0.0 {
                continue;
            }
            let crossing = verticals_across(edges, y, y + label_h);
            let e = &mut edges[o.ei];
            e.label_x =
                clear_of(rightmost_line + own_gap_x, label_w, &crossing, own_gap_x) + label_w / 2.0;
            e.label_y = y + label_h / 2.0;
            y += label_h + own_gap_y;
        }
    }
    for &ei in &loops {
        let node = &nodes[edges[ei].src];
        let (x, y, w) = (node.x, node.y, node.w);
        let e = &mut edges[ei];
        e.label_x = x + w / 2.0 + mm.loop_label + e.label_w / 2.0;
        e.label_y = y;
    }
    total
}
