// Ported from @mermaid-js/diagram-c4 13.0.0-alpha.4, `src/layout/channels.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The C4 router's last search before a straight line: an orthogonal path through the channels
//! between the shapes, for a relation that no elbow of two bends clears. The lanes run down the
//! middle between each two neighbouring shape edges (and a lane out past the drawing on each
//! side). The path with the least length, bends and crossings of the lines already routed is
//! found with Dijkstra's search. Every lane crossing and every step of the search is charged to
//! the router's work budget: when it is spent the search stops.

use std::collections::{BinaryHeap, HashMap};

use crate::route::Work;
use crate::shapes::{Outline, m};

/// The four ways, as steps along x and y; a way and its reverse are `d` and `d ^ 1`.
const WAYS: [(i64, i64); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

fn way_of(dx: f64, dy: f64) -> usize {
    WAYS.iter()
        .position(|&(x, y)| x as f64 == dx && y as f64 == dy)
        .unwrap_or(usize::MAX)
}

/// Where a line leaves or reaches a shape, and the way it faces.
#[derive(Debug, Clone, Copy)]
pub struct Port {
    pub x: f64,
    pub y: f64,
    pub dx: f64,
    pub dy: f64,
    pub at: f64,
}

fn sorted_unique(mut v: Vec<f64>) -> Vec<f64> {
    v.sort_by(|p, q| p.total_cmp(q));
    v.dedup_by(|a, b| a == b);
    v
}

/// The lanes along one axis: the middle between each two neighbouring edges, one lane out past
/// the first and the last edge, and the ports' own lines; sorted, each once.
fn lanes_of(edges: Vec<f64>, ports: Vec<f64>) -> Vec<f64> {
    let sorted = sorted_unique(edges);
    let mut out = ports;
    if let (Some(first), Some(last)) = (sorted.first(), sorted.last()) {
        out.push(first - m::LANE);
        out.push(last + m::LANE);
    }
    for i in 1..sorted.len() {
        out.push((sorted[i - 1] + sorted[i]) / 2.0);
    }
    sorted_unique(out)
}

/// The first index in sorted `list` at or past `v` (past it when `past`).
fn lower_bound(list: &[f64], v: f64, past: bool) -> usize {
    let mut lo = 0;
    let mut hi = list.len();
    while lo < hi {
        let mid = (lo + hi) >> 1;
        if list[mid] < v || (past && list[mid] == v) {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    lo
}

/// A heap entry: cost, then the order pushed, so the search is deterministic.
#[derive(PartialEq)]
struct Entry(f64, u64, usize);

impl Eq for Entry {}

impl Ord for Entry {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        // Reversed: `BinaryHeap` is a max-heap.
        other
            .0
            .total_cmp(&self.0)
            .then_with(|| other.1.cmp(&self.1))
    }
}

impl PartialOrd for Entry {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

struct Grid {
    xs: Vec<f64>,
    ys: Vec<f64>,
    blocked: Vec<bool>,
    down: Vec<u16>,
    across: Vec<u16>,
}

/// The stretches the routes so far take: upright ones as x, top, bottom; level ones as y, left,
/// right.
pub struct Taken<'a> {
    pub upright: &'a [f64],
    pub level: &'a [f64],
}

/// Counts each of `stretches` (at, from, to) across the steps it cuts.
fn mark(
    count: &mut [u16],
    stretches: &[f64],
    along: &[f64],
    other: &[f64],
    index: impl Fn(usize, usize) -> usize,
    work: &mut Work,
) {
    work.charge(stretches.len() as f64 / 3.0);
    let mut k = 0;
    while k + 2 < stretches.len() {
        let j = lower_bound(other, stretches[k], false);
        if j == 0 || j >= other.len() {
            k += 3;
            continue;
        }
        let j = j - 1;
        let i1 = lower_bound(along, stretches[k + 2], false);
        for i in lower_bound(along, stretches[k + 1], true)..i1 {
            let c = &mut count[index(i, j)];
            *c = c.wrapping_add(1);
        }
        k += 3;
    }
}

fn grid_of(
    starts: &[Port],
    ends: &[Port],
    blocks: &[&Outline],
    taken: &Taken<'_>,
    work: &mut Work,
) -> Option<Grid> {
    let ports: Vec<&Port> = starts.iter().chain(ends).collect();
    let xs = lanes_of(
        blocks.iter().flat_map(|b| [b.x, b.x + b.width]).collect(),
        ports.iter().map(|p| p.x).collect(),
    );
    let ys = lanes_of(
        blocks.iter().flat_map(|b| [b.y, b.y + b.height]).collect(),
        ports.iter().map(|p| p.y).collect(),
    );
    // The grid is charged before it is built, so a budget too small for it is never overrun.
    work.charge((xs.len() * ys.len() + blocks.len()) as f64);
    if work.done() {
        return None;
    }
    let ny = ys.len();
    let mut blocked = vec![false; xs.len() * ny];
    for b in blocks {
        let i1 = lower_bound(&xs, b.x + b.width, true);
        let j0 = lower_bound(&ys, b.y, false);
        let j1 = lower_bound(&ys, b.y + b.height, true);
        for i in lower_bound(&xs, b.x, false)..i1 {
            for j in j0..j1 {
                blocked[i * ny + j] = true;
            }
        }
    }
    for p in &ports {
        blocked[lower_bound(&xs, p.x, false) * ny + lower_bound(&ys, p.y, false)] = false;
    }
    let mut down = vec![0u16; blocked.len()];
    let mut across = vec![0u16; blocked.len()];
    mark(&mut down, taken.level, &xs, &ys, |i, j| i * ny + j, work);
    mark(
        &mut across,
        taken.upright,
        &ys,
        &xs,
        |j, i| i * ny + j,
        work,
    );
    Some(Grid {
        xs,
        ys,
        blocked,
        down,
        across,
    })
}

/// The corners of a path through grid crossings `nodes`, as x, y pairs: its ends and its bends.
fn corners_of(nodes: &[usize], grid: &Grid) -> Vec<f64> {
    let ny = grid.ys.len();
    let at: Vec<(f64, f64)> = nodes
        .iter()
        .map(|&n| (grid.xs[n / ny], grid.ys[n % ny]))
        .collect();
    let mut out = Vec::new();
    for (k, &(x, y)) in at.iter().enumerate() {
        if k > 0 && k + 1 < at.len() {
            let prev = at[k - 1];
            let next = at[k + 1];
            if (prev.0 == x && x == next.0) || (prev.1 == y && y == next.1) {
                continue;
            }
        }
        out.push(x);
        out.push(y);
    }
    out
}

/// A path found through the channels: its corners, and which start and end it took.
pub struct Found {
    pub points: Vec<f64>,
    pub start: usize,
    pub end: usize,
}

/// The path with the least length, bends and crossings from one of `starts` to one of `ends`,
/// along the lanes between `blocks`: it leaves a start the way the port faces, and reaches an
/// end against the way its port faces. None when no path is clear, or when the work budget is
/// spent.
pub fn channel_path(
    starts: &[Port],
    ends: &[Port],
    blocks: &[&Outline],
    taken: &Taken<'_>,
    work: &mut Work,
) -> Option<Found> {
    let grid = grid_of(starts, ends, blocks, taken, work)?;
    let nx = grid.xs.len();
    let ny = grid.ys.len();
    let node =
        |p: &Port| lower_bound(&grid.xs, p.x, false) * ny + lower_bound(&grid.ys, p.y, false);
    let mut best = vec![f64::INFINITY; nx * ny * 4];
    let mut from = vec![usize::MAX; best.len()];
    let mut heap = BinaryHeap::new();
    let mut seq = 0u64;
    for p in starts {
        let s = node(p) * 4 + way_of(p.dx, p.dy);
        best[s] = 0.0;
        heap.push(Entry(0.0, seq, s));
        seq += 1;
    }
    let mut goal = HashMap::new();
    for (k, p) in ends.iter().enumerate() {
        goal.insert(node(p) * 4 + way_of(-p.dx, -p.dy), k);
    }
    while let Some(Entry(cost, _, state)) = heap.pop() {
        work.charge(1.0);
        if work.done() {
            return None;
        }
        if cost > best[state] {
            continue;
        }
        if let Some(&end) = goal.get(&state) {
            let mut nodes = Vec::new();
            let mut s = state;
            while s != usize::MAX {
                nodes.push(s >> 2);
                s = from[s];
            }
            nodes.reverse();
            let start = starts
                .iter()
                .position(|p| node(p) == nodes[0])
                .unwrap_or(usize::MAX);
            return Some(Found {
                points: corners_of(&nodes, &grid),
                start,
                end,
            });
        }
        // Steps to each open neighbour, not back.
        let n = state >> 2;
        let way = state & 3;
        let i = n / ny;
        let j = n % ny;
        for (next, &(dx, dy)) in WAYS.iter().enumerate() {
            let ni = i as i64 + dx;
            let nj = j as i64 + dy;
            if next == (way ^ 1) || ni < 0 || nj < 0 || ni >= nx as i64 || nj >= ny as i64 {
                continue;
            }
            let (ni, nj) = (ni as usize, nj as usize);
            let mm = ni * ny + nj;
            if grid.blocked[mm] {
                continue;
            }
            let bend = if next == way { 0.0 } else { m::CHANNEL_BEND };
            let cut = if dx != 0 {
                grid.across[i.min(ni) * ny + j]
            } else {
                grid.down[i * ny + j.min(nj)]
            };
            let total = cost
                + (grid.xs[ni] - grid.xs[i]).abs()
                + (grid.ys[nj] - grid.ys[j]).abs()
                + bend
                + f64::from(cut) * m::CHANNEL_CROSSING;
            let t = mm * 4 + next;
            if total < best[t] {
                best[t] = total;
                from[t] = state;
                heap.push(Entry(total, seq, t));
                seq += 1;
            }
        }
    }
    None
}
