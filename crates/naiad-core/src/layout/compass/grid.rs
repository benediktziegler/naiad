// Ported from @mermaid-js/core 13.0.0-alpha.3, `src/layout/compass/grid.ts`, which ports Pele
// (https://github.com/obsidianmd/pele, `src/diagrams/architecture/layout.ts`, `placeOnGrid`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// Pele: Copyright (c) 2026 kepano. MIT License (see THIRD_PARTY_NOTICES).

//! Grid placement for `compass`: every node takes a cell, an edge `a:R -- L:b` puts `b` in the
//! cell to the right of `a`, and a group is a solid rectangle of cells. Each container (every
//! group, innermost first, then the diagram) is laid out on its own, and a finished group is
//! placed in its parent as one block. Integer arithmetic only.

use std::collections::HashMap;

/// Side index: left.
pub const LEFT: usize = 0;
/// Side index: right.
pub const RIGHT: usize = 1;
/// Side index: top.
pub const TOP: usize = 2;
/// Side index: bottom.
pub const BOTTOM: usize = 3;
/// Each side's step across columns.
pub const DX: [i64; 4] = [-1, 1, 0, 0];
/// Each side's step across rows.
pub const DY: [i64; 4] = [0, 0, -1, 1];

/// Blocks up to this many cells are found through the cell map; larger ones one by one.
const SMALL: i64 = 64;
const OFFSET: i64 = 1 << 25;
const SPAN: i64 = 1 << 26;
const SIZE: i64 = 1 << 24;

fn slide_key(rw: i64, rh: i64, sx: i64, sy: i64) -> i64 {
    ((rw * SIZE + rh) * 3 + sx + 1) * 3 + sy + 1
}

fn cell_key(x: i64, y: i64) -> i64 {
    (x + OFFSET) * SPAN + y + OFFSET
}

/// One edge as the grid sees it: its two items (a node, or `N` + a group) and side indexes.
#[derive(Clone, Copy, Debug)]
pub struct GridEdge {
    /// The source item.
    pub a: usize,
    /// The target item.
    pub b: usize,
    /// The source's side.
    pub sa: usize,
    /// The target's side.
    pub sb: usize,
}

/// An alignment hint between two nodes: `b` right of `a` (a row) or below it (a column).
#[derive(Clone, Copy, Debug)]
pub struct GridHint {
    /// Whether the two share a row.
    pub row: bool,
    /// The first node.
    pub a: usize,
    /// The next node.
    pub b: usize,
}

/// What the grid places.
pub struct GridInput<'a> {
    /// The number of nodes.
    pub nodes: usize,
    /// Each node's group, -1 for none.
    pub node_parent: &'a [i64],
    /// Each group's parent group (before it), -1 for none.
    pub group_parent: &'a [i64],
    /// The edges.
    pub edges: &'a [GridEdge],
    /// The alignment hints.
    pub hints: &'a [GridHint],
}

/// Where everything landed, in grid cells.
pub struct GridResult {
    /// Each node's column.
    pub col: Vec<i64>,
    /// Each node's row.
    pub row: Vec<i64>,
    /// Each group's first column.
    pub group_col: Vec<i64>,
    /// Each group's first row.
    pub group_row: Vec<i64>,
    /// Each group's width in columns.
    pub group_cols: Vec<i64>,
    /// Each group's height in rows.
    pub group_rows: Vec<i64>,
    /// Whether a group holds nothing.
    pub group_empty: Vec<bool>,
}

struct Placer {
    n: usize,
    g: usize,
    root: usize,
    parent: Vec<usize>,
    depth: Vec<i64>,
    kids: Vec<Vec<usize>>,
    link_a: Vec<usize>,
    link_b: Vec<usize>,
    side_a: Vec<usize>,
    side_b: Vec<usize>,
    item_a: Vec<usize>,
    item_b: Vec<usize>,
    hint_links: Vec<Vec<usize>>,
    edge_links: Vec<Vec<usize>>,
    x: Vec<i64>,
    y: Vec<i64>,
    w: Vec<i64>,
    h: Vec<i64>,
    placed: Vec<bool>,
    order: Vec<usize>,
    cells: HashMap<i64, usize>,
    large: Vec<usize>,
    reach: HashMap<i64, HashMap<i64, i64>>,
    first: usize,
    ax: i64,
    ay: i64,
}

#[derive(Clone, Copy)]
enum Lists {
    Hint,
    Edge,
}

impl Placer {
    fn new(input: &GridInput) -> Placer {
        let n = input.nodes;
        let g = input.group_parent.len();
        let mut p = Placer {
            n,
            g,
            root: g,
            parent: vec![g; n + g],
            depth: vec![0; g + 1],
            kids: vec![Vec::new(); g + 1],
            link_a: Vec::new(),
            link_b: Vec::new(),
            side_a: Vec::new(),
            side_b: Vec::new(),
            item_a: Vec::new(),
            item_b: Vec::new(),
            hint_links: vec![Vec::new(); n + g],
            edge_links: vec![Vec::new(); n + g],
            x: vec![0; n + g],
            y: vec![0; n + g],
            w: vec![1; n + g],
            h: vec![1; n + g],
            placed: vec![false; n + g],
            order: Vec::new(),
            cells: HashMap::new(),
            large: Vec::new(),
            reach: HashMap::new(),
            first: 0,
            ax: 0,
            ay: 0,
        };
        for k in 0..g {
            let q = input.group_parent[k];
            if q >= 0 && q as usize != k {
                let q = q as usize;
                p.parent[n + k] = q;
                p.depth[k] = p.depth[q] + 1;
            } else {
                p.depth[k] = 1;
            }
        }
        for i in 0..n {
            let q = input.node_parent[i];
            if q >= 0 {
                p.parent[i] = q as usize;
            }
            let c = p.parent[i];
            p.kids[c].push(i);
        }
        for k in 0..g {
            let c = p.parent[n + k];
            p.kids[c].push(n + k);
        }
        p
    }

    fn add_link(&mut self, a: usize, b: usize, sa: usize, sb: usize, lists: Lists) {
        if a == b {
            return;
        }
        let n = self.n;
        let (mut ia, mut ib) = (a, b);
        let (mut ca, mut cb) = (self.parent[a], self.parent[b]);
        while ca != cb {
            if self.depth[ca] >= self.depth[cb] {
                ia = n + ca;
                ca = self.parent[ia];
            } else {
                ib = n + cb;
                cb = self.parent[ib];
            }
        }
        let k = self.link_a.len();
        self.link_a.push(a);
        self.link_b.push(b);
        self.side_a.push(sa);
        self.side_b.push(sb);
        self.item_a.push(ia);
        self.item_b.push(ib);
        let lists = match lists {
            Lists::Hint => &mut self.hint_links,
            Lists::Edge => &mut self.edge_links,
        };
        lists[ia].push(k);
        lists[ib].push(k);
    }

    /// Sets `ax`, `ay` to `node`'s offset inside `item`, which holds it.
    fn anchor(&mut self, node: usize, item: usize) {
        self.ax = 0;
        self.ay = 0;
        let mut cur = node;
        while cur != item {
            self.ax += self.x[cur];
            self.ay += self.y[cur];
            cur = self.n + self.parent[cur];
        }
    }

    fn put(&mut self, item: usize, px: i64, py: i64) {
        self.x[item] = px;
        self.y[item] = py;
        self.placed[item] = true;
        self.order.push(item);
        if self.w[item] * self.h[item] > SMALL {
            self.large.push(item);
            return;
        }
        for cy in py..py + self.h[item] {
            for cx in px..px + self.w[item] {
                self.cells.insert(cell_key(cx, cy), item);
            }
        }
    }

    fn overlaps(&self, item: usize, rx: i64, ry: i64, rw: i64, rh: i64) -> bool {
        self.x[item] < rx + rw
            && rx < self.x[item] + self.w[item]
            && self.y[item] < ry + rh
            && ry < self.y[item] + self.h[item]
    }

    fn collide(&self, rx: i64, ry: i64, rw: i64, rh: i64) -> Option<usize> {
        if rw * rh > SMALL {
            return self.order[self.first..]
                .iter()
                .copied()
                .find(|&item| self.overlaps(item, rx, ry, rw, rh));
        }
        for cy in ry..ry + rh {
            for cx in rx..rx + rw {
                if let Some(&hit) = self.cells.get(&cell_key(cx, cy)) {
                    return Some(hit);
                }
            }
        }
        self.large
            .iter()
            .copied()
            .find(|&item| self.overlaps(item, rx, ry, rw, rh))
    }

    /// How far a block must slide along `(sx, sy)` to be clear; kept, since a later block from
    /// the same place cannot stop sooner.
    fn slide(&mut self, rx: i64, ry: i64, rw: i64, rh: i64, sx: i64, sy: i64) -> i64 {
        let corner = cell_key(rx, ry);
        let key = slide_key(rw, rh, sx, sy);
        let mut k = self
            .reach
            .get(&corner)
            .and_then(|m| m.get(&key))
            .copied()
            .unwrap_or(0);
        while let Some(hit) = self.collide(rx + k * sx, ry + k * sy, rw, rh) {
            k = if sx > 0 {
                self.x[hit] + self.w[hit] - rx
            } else if sx < 0 {
                rx + rw - self.x[hit]
            } else if sy > 0 {
                self.y[hit] + self.h[hit] - ry
            } else {
                ry + rh - self.y[hit]
            };
        }
        self.reach.entry(corner).or_default().insert(key, k);
        k
    }

    fn follow(&mut self, from: usize, k: usize) {
        let forward = self.item_a[k] == from;
        let to = if forward {
            self.item_b[k]
        } else {
            self.item_a[k]
        };
        if self.placed[to] {
            return;
        }
        let sp = if forward {
            self.side_a[k]
        } else {
            self.side_b[k]
        };
        let sq = if forward {
            self.side_b[k]
        } else {
            self.side_a[k]
        };
        self.anchor(
            if forward {
                self.link_a[k]
            } else {
                self.link_b[k]
            },
            from,
        );
        let (pax, pay) = (self.ax, self.ay);
        self.anchor(
            if forward {
                self.link_b[k]
            } else {
                self.link_a[k]
            },
            to,
        );
        let mut dx = DX[sp];
        let mut dy = DY[sp];
        let mut shift_x = 0;
        let mut shift_y = 0;
        let facing = DX[sp] + DX[sq] == 0 && DY[sp] + DY[sq] == 0;
        if sp == sq {
            // Like sides: the edge loops around, so the nodes stack across the direction it leaves.
            dx = if DX[sp] == 0 { 1 } else { 0 };
            dy = 1 - dx;
        } else if !facing {
            // A bend: one step along the side the edge leaves, one back from the side it enters.
            shift_x = -DX[sq];
            shift_y = -DY[sq];
        }
        let (mut bx, mut by);
        if dx != 0 {
            bx = if dx > 0 {
                self.x[from] + self.w[from]
            } else {
                self.x[from] - self.w[to]
            };
            by = self.y[from] + pay + shift_y - self.ay;
        } else {
            by = if dy > 0 {
                self.y[from] + self.h[from]
            } else {
                self.y[from] - self.h[to]
            };
            bx = self.x[from] + pax + shift_x - self.ax;
        }
        if facing {
            (bx, by) = self.line_up(to, sp, sq, dx, bx, by);
        } else {
            let far = self.slide(bx, by, self.w[to], self.h[to], dx, dy);
            bx += dx * far;
            by += dy * far;
        }
        self.put(to, bx, by);
    }

    /// Where a node reached through facing sides goes: in line with the middle of the placed
    /// nodes that reach it through the same pair of sides, then sideways to the nearer free place.
    fn line_up(
        &mut self,
        to: usize,
        sp: usize,
        sq: usize,
        dx: i64,
        x0: i64,
        y0: i64,
    ) -> (i64, i64) {
        let (mut bx, mut by) = (x0, y0);
        if self.edge_links[to].len() > 1 {
            let mut wanted = Vec::new();
            for idx in 0..self.edge_links[to].len() {
                let j = self.edge_links[to][idx];
                if let Some(at) = self.wanted_at(j, to, sp, sq, dx) {
                    wanted.push(at);
                }
            }
            if wanted.len() > 1 {
                wanted.sort_unstable();
                let mid = wanted[(wanted.len() - 1) >> 1];
                if dx != 0 {
                    by = mid;
                } else {
                    bx = mid;
                }
            }
        }
        let px = if dx == 0 { 1 } else { 0 };
        let py = 1 - px;
        let (w, h) = (self.w[to], self.h[to]);
        let forth = self.slide(bx, by, w, h, px, py);
        let back = if forth == 0 {
            0
        } else {
            self.slide(bx, by, w, h, -px, -py)
        };
        let near = if forth <= back { forth } else { -back };
        (bx + px * near, by + py * near)
    }

    /// Where link `j` wants `to` across the flow, when its other end is placed on the same sides.
    fn wanted_at(&mut self, j: usize, to: usize, sp: usize, sq: usize, dx: i64) -> Option<i64> {
        let to_is_b = self.item_b[j] == to;
        let other = if to_is_b {
            self.item_a[j]
        } else {
            self.item_b[j]
        };
        if !self.placed[other]
            || (if to_is_b {
                self.side_a[j]
            } else {
                self.side_b[j]
            }) != sp
            || (if to_is_b {
                self.side_b[j]
            } else {
                self.side_a[j]
            }) != sq
        {
            return None;
        }
        self.anchor(
            if to_is_b {
                self.link_a[j]
            } else {
                self.link_b[j]
            },
            other,
        );
        let at = if dx != 0 {
            self.y[other] + self.ay
        } else {
            self.x[other] + self.ax
        };
        self.anchor(
            if to_is_b {
                self.link_b[j]
            } else {
                self.link_a[j]
            },
            to,
        );
        Some(at - if dx != 0 { self.ay } else { self.ax })
    }

    /// Places one connected part from `start`: hints as soon as a node is placed, then edges.
    fn grow(&mut self, start: usize) {
        self.cells.clear();
        self.large.clear();
        self.reach.clear();
        self.put(start, 0, 0);
        let mut hint_at = self.first;
        let mut edge_at = self.first;
        let mut link_at = 0;
        loop {
            if hint_at < self.order.len() {
                let from = self.order[hint_at];
                hint_at += 1;
                for idx in 0..self.hint_links[from].len() {
                    let k = self.hint_links[from][idx];
                    self.follow(from, k);
                }
                continue;
            }
            if edge_at >= self.order.len() {
                break;
            }
            let from = self.order[edge_at];
            if link_at >= self.edge_links[from].len() {
                edge_at += 1;
                link_at = 0;
                continue;
            }
            let k = self.edge_links[from][link_at];
            link_at += 1;
            self.follow(from, k);
        }
    }

    fn layout(&mut self, c: usize) {
        if self.kids[c].is_empty() {
            return;
        }
        self.order.clear();
        let mut starts = Vec::new();
        for idx in 0..self.kids[c].len() {
            let start = self.kids[c][idx];
            if self.placed[start] {
                continue;
            }
            self.first = self.order.len();
            starts.push(self.first);
            self.grow(start);
        }
        starts.push(self.order.len());
        let (width, height) = self.pack(&starts);
        if c < self.g {
            self.w[self.n + c] = width;
            self.h[self.n + c] = height;
        }
    }

    /// Unconnected parts go side by side, wrapping into rows that keep the whole roughly square.
    fn pack(&mut self, starts: &[usize]) -> (i64, i64) {
        let count = starts.len() - 1;
        let mut min_x = vec![0; count];
        let mut min_y = vec![0; count];
        let mut part_w = vec![0; count];
        let mut part_h = vec![0; count];
        let mut area: f64 = 0.0;
        let mut widest = 0;
        for p in 0..count {
            let (mut x0, mut y0, mut x1, mut y1) = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
            for &item in &self.order[starts[p]..starts[p + 1]] {
                x0 = x0.min(self.x[item]);
                y0 = y0.min(self.y[item]);
                x1 = x1.max(self.x[item] + self.w[item]);
                y1 = y1.max(self.y[item] + self.h[item]);
            }
            min_x[p] = x0;
            min_y[p] = y0;
            part_w[p] = x1 - x0;
            part_h[p] = y1 - y0;
            area += ((x1 - x0) * (y1 - y0)) as f64;
            widest = widest.max(x1 - x0);
        }
        let limit = widest.max((area * 2.0).sqrt().ceil() as i64);
        let (mut cx, mut cy, mut shelf, mut width) = (0, 0, 0, 0);
        for p in 0..count {
            if cx > 0 && cx + part_w[p] > limit {
                cy += shelf;
                cx = 0;
                shelf = 0;
            }
            for i in starts[p]..starts[p + 1] {
                let it = self.order[i];
                self.x[it] = self.x[it] + cx - min_x[p];
                self.y[it] = self.y[it] + cy - min_y[p];
            }
            cx += part_w[p];
            shelf = shelf.max(part_h[p]);
            width = width.max(cx);
        }
        (width, cy + shelf)
    }

    fn result(&self) -> GridResult {
        let (n, g, root) = (self.n, self.g, self.root);
        let mut group_col = vec![0; g];
        let mut group_row = vec![0; g];
        let mut group_empty = vec![false; g];
        for k in 0..g {
            let p = self.parent[n + k];
            group_col[k] = self.x[n + k] + if p == root { 0 } else { group_col[p] };
            group_row[k] = self.y[n + k] + if p == root { 0 } else { group_row[p] };
            group_empty[k] = self.kids[k].is_empty();
        }
        let mut col = vec![0; n];
        let mut row = vec![0; n];
        for i in 0..n {
            let p = self.parent[i];
            col[i] = self.x[i] + if p == root { 0 } else { group_col[p] };
            row[i] = self.y[i] + if p == root { 0 } else { group_row[p] };
        }
        GridResult {
            col,
            row,
            group_col,
            group_row,
            group_cols: self.w[n..].to_vec(),
            group_rows: self.h[n..].to_vec(),
            group_empty,
        }
    }
}

/// Places the nodes and groups on the grid (Pele's `placeOnGrid`).
pub fn place_on_grid(input: &GridInput) -> GridResult {
    let mut placer = Placer::new(input);
    for hint in input.hints {
        let (sa, sb) = if hint.row {
            (RIGHT, LEFT)
        } else {
            (BOTTOM, TOP)
        };
        placer.add_link(hint.a, hint.b, sa, sb, Lists::Hint);
    }
    // An edge between two like sides says least about where its ends go, so those come last.
    for like_sides in [false, true] {
        for edge in input.edges {
            if (edge.sa == edge.sb) != like_sides {
                continue;
            }
            placer.add_link(edge.a, edge.b, edge.sa, edge.sb, Lists::Edge);
        }
    }
    for c in (0..placer.g).rev() {
        placer.layout(c);
    }
    placer.layout(placer.root);
    placer.result()
}
