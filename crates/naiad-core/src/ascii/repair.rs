// Ported from @mermaid-js/core 13.0.0-alpha.2, `src/ascii/repair.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Snaps the edge routes of a grid layout to cells and re-routes the stretches that collide,
//! with an A* search in growing windows.

use std::collections::HashMap;

use crate::hash::{FastMap, FastSet};

use super::glyphs::{DOWN, DX, DY, Dir, LEFT, RIGHT, UP, into, opposite};
use super::snap::{Cell, snap_route};
use crate::jsnum;
use crate::layout::{LayoutGraph, LayoutModel};

const VERTICAL: u8 = (1 << UP) | (1 << DOWN);
const HORIZONTAL: u8 = (1 << LEFT) | (1 << RIGHT);
/// Reserves an edge end: anything else in that cell collides.
const END: u8 = 0xf;
const DEFAULT_WINDOWS: [i64; 3] = [4, 16, 64];
const DEFAULT_MAX_SEARCH: usize = 400_000;
/// naiad's cap on the search states one drawing expands in all, so a large drawing with many
/// colliding edges cannot search for long (upstream has none). Past it, the stretches left
/// keep their snapped route and warn `ASCII_ROUTE`. A 300-node, 600-edge flowchart expands
/// about 7 million.
const MAX_TOTAL_EXPANDED: usize = 20_000_000;
/// Search states expanded per step of the render's `maxLayoutWork` (see
/// [`crate::limits::Limits::max_layout_work`]): the default 1,500,000 steps allow 3,000,000
/// expansions, about a second of searching. Within [`MAX_TOTAL_EXPANDED`] either way.
const EXPANDED_PER_STEP: f64 = 2.0;
/// The most cells a drawing may have: beyond this the field is not built.
pub const MAX_CELLS: f64 = 16_000_000.0;

const fn straight(arms: u8) -> bool {
    arms == VERTICAL || arms == HORIZONTAL
}

/// What a route runs into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitKind {
    /// A node box, or off the page.
    Box,
    /// An edge label or a group title.
    Label,
    /// A group frame.
    Frame,
    /// A cell another edge runs along the same way.
    Shared,
    /// A cell where another edge turns.
    Corner,
}

impl HitKind {
    /// Upstream's name for it.
    pub fn as_str(self) -> &'static str {
        match self {
            HitKind::Box => "box",
            HitKind::Label => "label",
            HitKind::Frame => "frame",
            HitKind::Shared => "shared",
            HitKind::Corner => "corner",
        }
    }
}

type Hit = (HitKind, String);

/// A collision left in a route.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Collision {
    /// The edge.
    pub edge: String,
    /// What it runs into.
    pub kind: HitKind,
    /// Where.
    pub cell: Cell,
    /// What it runs into: a node, group, edge or label owner id.
    pub with: String,
}

/// The repaired routes, in cell indices, corners only.
#[derive(Debug, Clone, Default)]
pub struct Repaired {
    /// Each edge's route.
    pub routes: HashMap<String, Vec<Cell>>,
    /// The edges that were re-routed.
    pub repaired: Vec<String>,
    /// What could not be repaired.
    pub unresolved: Vec<Collision>,
    /// Search states expanded.
    pub expanded: usize,
}

#[derive(Debug, Clone, Copy)]
struct CellBox {
    left: i64,
    top: i64,
    right: i64,
    bottom: i64,
}

fn rect(x: f64, y: f64, width: f64, height: f64, grid: f64) -> CellBox {
    let r = |v: f64| jsnum::round(v) as i64;
    CellBox {
        left: r((x - width / 2.0) / grid + 0.5),
        top: r((y - height / 2.0) / grid + 0.5),
        right: r((x + width / 2.0) / grid - 0.5),
        bottom: r((y + height / 2.0) / grid - 0.5),
    }
}

struct Frame {
    group: String,
    across: u8,
}

struct Owner {
    edge: usize,
    arms: u8,
}

/// What is where: walls, frames, labels and the cells edges already use.
struct Field<'a> {
    width: i64,
    height: i64,
    /// Node index + 1 per cell, 0 where there is no box.
    boxes: Vec<u32>,
    node_ids: Vec<&'a str>,
    /// Every label and title over a cell: overlaps keep all their owners.
    labels: FastMap<usize, Vec<String>>,
    frames: FastMap<usize, Vec<Frame>>,
    owners: FastMap<usize, Vec<Owner>>,
    parent: FastMap<&'a str, &'a str>,
    edge_ids: FastMap<usize, String>,
}

struct EdgeInfo<'a> {
    id: &'a str,
    index: usize,
    source: &'a str,
    target: &'a str,
    src_arm: Dir,
    tgt_arm: Dir,
    is_loop: bool,
    ends: FastSet<usize>,
}

impl<'a> Field<'a> {
    fn new(graph: &'a LayoutGraph, model: &'a LayoutModel, grid: f64) -> Self {
        let width = (jsnum::round(model.width / grid) as i64).max(0);
        let height = (jsnum::round(model.height / grid) as i64).max(0);
        let mut f = Field {
            width,
            height,
            boxes: vec![0; (width * height) as usize],
            node_ids: model.nodes.iter().map(|n| n.id.as_str()).collect(),
            labels: FastMap::default(),
            frames: FastMap::default(),
            owners: FastMap::default(),
            parent: FastMap::default(),
            edge_ids: FastMap::default(),
        };
        for n in &graph.nodes {
            if let Some(p) = &n.parent {
                f.parent.insert(&n.id, p);
            }
        }
        for g in &graph.groups {
            if let Some(p) = &g.parent {
                f.parent.insert(&g.id, p);
            }
        }
        for (k, b) in model.nodes.iter().enumerate() {
            let r = rect(b.x, b.y, b.width, b.height, grid);
            for i in f.cells_of(r) {
                f.boxes[i] = k as u32 + 1;
            }
        }
        for g in &graph.groups {
            f.add_group(model, &g.id, g.title.map(|t| (t.width, t.height)), grid);
        }
        for e in &graph.edges {
            if let (Some(label), Some(placed)) = (e.label, model.edge(&e.id))
                && let Some(at) = placed.label
            {
                let r = rect(at.x, at.y, label.width, label.height, grid);
                for i in f.cells_of(r) {
                    f.add_label(i, &e.id);
                }
            }
        }
        f
    }

    fn in_page(&self, x: i64, y: i64) -> bool {
        x >= 0 && y >= 0 && x < self.width && y < self.height
    }

    /// The cell index; `x` and `y` may lie off the page (as upstream's arithmetic does).
    fn index(&self, x: i64, y: i64) -> i64 {
        y * self.width + x
    }

    /// Whether `id` (a node or group) lies inside group `group`.
    fn inside(&self, id: &str, group: &str) -> bool {
        let mut p = self.parent.get(id).copied();
        let mut steps = 0;
        while let Some(at) = p {
            if at == group {
                return true;
            }
            steps += 1;
            if steps > self.parent.len() {
                return false;
            }
            p = self.parent.get(at).copied();
        }
        false
    }

    /// Marks the cells of an edge (an end reserves its cell whole).
    fn occupy(&mut self, edge: &EdgeInfo, cell: usize, arms: u8) {
        self.edge_ids.insert(edge.index, edge.id.to_owned());
        self.owners.entry(cell).or_default().push(Owner {
            edge: edge.index,
            arms,
        });
    }

    /// What `edge` runs into when it uses cell (x, y) with `arms`, if anything.
    /// The hit borrows its id from the field; the A* search only asks whether there is one.
    fn check(&self, edge: &EdgeInfo, x: i64, y: i64, arms: u8) -> Option<(HitKind, &str)> {
        if !self.in_page(x, y) {
            return Some((HitKind::Box, ""));
        }
        let i = self.index(x, y) as usize;
        let b = self.boxes[i];
        if b != 0 {
            return Some((HitKind::Box, self.node_ids[b as usize - 1]));
        }
        if let Some(label) = self
            .labels
            .get(&i)
            .and_then(|l| l.iter().find(|owner| *owner != edge.id))
        {
            return Some((HitKind::Label, label.as_str()));
        }
        for f in self.frames.get(&i).map_or(&[][..], Vec::as_slice) {
            // An edge between a group and its own member ends on that group's border.
            if (f.group == edge.source || f.group == edge.target) && edge.ends.contains(&i) {
                continue;
            }
            let crosses = self.inside(edge.source, &f.group) != self.inside(edge.target, &f.group);
            if !crosses || f.across == 0 || arms != f.across {
                return Some((HitKind::Frame, f.group.as_str()));
            }
        }
        let mut used = 0u8;
        let mut other: Option<usize> = None;
        for o in self.owners.get(&i).map_or(&[][..], Vec::as_slice) {
            if o.edge == edge.index {
                continue;
            }
            used |= o.arms;
            if other.is_none() {
                other = Some(o.edge);
            }
        }
        if used == 0 {
            return None;
        }
        let id = other
            .and_then(|o| self.edge_ids.get(&o))
            .map_or("", String::as_str);
        if used & arms != 0 {
            return Some((HitKind::Shared, id));
        }
        if straight(used) && straight(arms) {
            None
        } else {
            Some((HitKind::Corner, id))
        }
    }

    fn add_label(&mut self, cell: usize, owner: &str) {
        let list = self.labels.entry(cell).or_default();
        if !list.iter().any(|o| o == owner) {
            list.push(owner.to_owned());
        }
    }

    fn cells_of(&self, r: CellBox) -> Vec<usize> {
        let mut out = Vec::new();
        for y in r.top.max(0)..=r.bottom.min(self.height - 1) {
            for x in r.left.max(0)..=r.right.min(self.width - 1) {
                out.push(self.index(x, y) as usize);
            }
        }
        out
    }

    fn add_group(&mut self, model: &LayoutModel, id: &str, title: Option<(f64, f64)>, grid: f64) {
        let Some(g) = model.group(id) else {
            return;
        };
        let r = rect(g.x, g.y, g.width, g.height, grid);
        let frame = |f: &mut Self, x: i64, y: i64, across: u8| {
            if !f.in_page(x, y) {
                return;
            }
            let i = f.index(x, y) as usize;
            f.frames.entry(i).or_default().push(Frame {
                group: id.to_owned(),
                across,
            });
        };
        for x in r.left..=r.right {
            let corner = x == r.left || x == r.right;
            frame(self, x, r.top, if corner { 0 } else { VERTICAL });
            if r.bottom != r.top {
                frame(self, x, r.bottom, if corner { 0 } else { VERTICAL });
            }
        }
        for y in r.top + 1..r.bottom {
            frame(self, r.left, y, HORIZONTAL);
            if r.right != r.left {
                frame(self, r.right, y, HORIZONTAL);
            }
        }
        // The title is text: a wall, on the frame or inside the padding.
        if let Some((w, h)) = title
            && w > 0.0
        {
            let t = rect(g.title.x, g.title.y, w, h.max(grid), grid);
            for i in self.cells_of(t) {
                self.add_label(i, id);
            }
        }
    }
}

#[derive(Debug, Clone, Default)]
struct Path {
    cells: Vec<i64>,
    xs: Vec<i64>,
    ys: Vec<i64>,
}

impl Path {
    fn add(&mut self, field: &Field, x: i64, y: i64) {
        self.cells.push(field.index(x, y));
        self.xs.push(x);
        self.ys.push(y);
    }
}

fn expand(field: &Field, bends: &[Cell]) -> Path {
    let mut path = Path::default();
    for (k, p) in bends.iter().enumerate() {
        if k == 0 {
            path.add(field, p.x, p.y);
            continue;
        }
        let q = bends[k - 1];
        let dx = (p.x - q.x).signum();
        let dy = (p.y - q.y).signum();
        if dx == 0 && dy == 0 {
            continue;
        }
        // Snapped routes are orthogonal; a diagonal is walked along x first.
        let (mut x, mut y) = (q.x, q.y);
        while (x, y) != (p.x, p.y) {
            if x != p.x {
                x += dx;
            } else {
                y += dy;
            }
            path.add(field, x, y);
        }
    }
    path
}

fn step(xs: &[i64], ys: &[i64], i: usize) -> Dir {
    let dx = xs[i + 1] - xs[i];
    let dy = ys[i + 1] - ys[i];
    if dx > 0 {
        RIGHT
    } else if dx < 0 {
        LEFT
    } else if dy > 0 {
        DOWN
    } else {
        UP
    }
}

/// The arms of cell `i` of a path.
fn arms_at(path: &Path, i: usize, edge: &EdgeInfo) -> u8 {
    let last = path.cells.len() - 1;
    let enter = if i == 0 {
        edge.src_arm
    } else {
        opposite(step(&path.xs, &path.ys, i - 1))
    };
    let leave = if i == last {
        edge.tgt_arm
    } else {
        step(&path.xs, &path.ys, i)
    };
    (1 << enter) | (1 << leave)
}

/// The corners of a path.
fn corners(path: &Path) -> Vec<Cell> {
    let n = path.cells.len();
    let mut out = Vec::new();
    for i in 0..n {
        if i > 0 && i < n - 1 && step(&path.xs, &path.ys, i - 1) == step(&path.xs, &path.ys, i) {
            continue;
        }
        out.push(Cell {
            x: path.xs[i],
            y: path.ys[i],
        });
    }
    out
}

/// A binary min-heap of states, ties broken by insertion order.
#[derive(Default)]
struct Heap {
    keys: Vec<f64>,
    order: Vec<u64>,
    items: Vec<usize>,
    count: u64,
}

impl Heap {
    fn len(&self) -> usize {
        self.items.len()
    }

    fn push(&mut self, key: f64, item: usize) {
        self.keys.push(key);
        self.order.push(self.count);
        self.count += 1;
        self.items.push(item);
        let mut i = self.items.len() - 1;
        while i > 0 {
            let p = (i - 1) >> 1;
            if !self.less(i, p) {
                break;
            }
            self.swap(i, p);
            i = p;
        }
    }

    fn pop(&mut self) -> usize {
        let top = self.items[0];
        let last = self.items.len() - 1;
        self.swap(0, last);
        self.keys.pop();
        self.order.pop();
        self.items.pop();
        let mut i = 0;
        loop {
            let l = 2 * i + 1;
            let r = l + 1;
            let mut m = i;
            if l < self.items.len() && self.less(l, m) {
                m = l;
            }
            if r < self.items.len() && self.less(r, m) {
                m = r;
            }
            if m == i {
                break;
            }
            self.swap(i, m);
            i = m;
        }
        top
    }

    fn less(&self, a: usize, b: usize) -> bool {
        let (ka, kb) = (self.keys[a], self.keys[b]);
        ka < kb || (ka == kb && self.order[a] < self.order[b])
    }

    fn swap(&mut self, a: usize, b: usize) {
        self.keys.swap(a, b);
        self.order.swap(a, b);
        self.items.swap(a, b);
    }
}

#[derive(Clone, Copy)]
struct Window {
    left: i64,
    top: i64,
    right: i64,
    bottom: i64,
}

struct Ctx<'f, 'a> {
    field: &'f Field<'a>,
    edge: &'f EdgeInfo<'a>,
    turn_penalty: f64,
    max_search: usize,
    /// The most states expanded in all, from [`MAX_TOTAL_EXPANDED`] and the work limit.
    max_total: usize,
}

#[allow(clippy::too_many_arguments)] // as upstream's `search`
fn search(
    ctx: &Ctx,
    expanded_total: &mut usize,
    s: (i64, i64),
    in_dir: Dir,
    t: (i64, i64),
    t_out: Dir,
    window: Window,
    own: &FastSet<i64>,
) -> Option<Vec<(i64, i64)>> {
    let field = ctx.field;
    let edge = ctx.edge;
    let ww = window.right - window.left + 1;
    let wh = window.bottom - window.top + 1;
    if ww <= 0 || wh <= 0 {
        return None;
    }
    let states = (ww * wh * 4) as usize;
    let goal = states;
    // Sparse: at most `max_search` states are expanded, while the window can hold millions.
    let mut cost: FastMap<usize, f64> = FastMap::default();
    let mut from: FastMap<usize, usize> = FastMap::default();
    let cost_of =
        |cost: &FastMap<usize, f64>, at: usize| cost.get(&at).copied().unwrap_or(f64::INFINITY);
    let state =
        |x: i64, y: i64, d: Dir| (((y - window.top) * ww + (x - window.left)) * 4) as usize + d;
    let mut heap = Heap::default();
    let h = |x: i64, y: i64| ((x - t.0).abs() + (y - t.1).abs()) as f64;
    // `s` lies in the window: it is a cell of the stretch the window was grown around.
    let start = state(s.0, s.1, in_dir);
    cost.insert(start, 0.0);
    heap.push(h(s.0, s.1), start);
    let mut expanded = 0usize;
    while heap.len() > 0 {
        let cur = heap.pop();
        if cur == goal {
            break;
        }
        expanded += 1;
        if expanded > ctx.max_search || *expanded_total >= ctx.max_total {
            return None;
        }
        *expanded_total += 1;
        let d = cur % 4;
        let local = (cur - d) / 4;
        let x = (local as i64 % ww) + window.left;
        let y = (local as i64 / ww) + window.top;
        let g = cost_of(&cost, cur);
        for d2 in 0..4 {
            if d2 == opposite(d) {
                continue;
            }
            if field
                .check(edge, x, y, (1 << opposite(d)) | (1 << d2))
                .is_some()
            {
                continue;
            }
            let nx = x + DX[d2];
            let ny = y + DY[d2];
            if nx < window.left || nx > window.right || ny < window.top || ny > window.bottom {
                continue;
            }
            let g2 = g + 1.0 + if d2 == d { 0.0 } else { ctx.turn_penalty };
            if (nx, ny) == t {
                // No U-turn into `t`: the route goes on in direction `t_out` from there.
                if d2 == opposite(t_out) {
                    continue;
                }
                if field
                    .check(edge, nx, ny, (1 << opposite(d2)) | (1 << t_out))
                    .is_some()
                {
                    continue;
                }
                let total = g2 + if d2 == t_out { 0.0 } else { ctx.turn_penalty };
                if total < cost_of(&cost, goal) {
                    cost.insert(goal, total);
                    from.insert(goal, cur);
                    heap.push(total, goal);
                }
                continue;
            }
            // The edge's own route before `s` and after `t` is not crossed or doubled back over.
            if own.contains(&field.index(nx, ny)) {
                continue;
            }
            let next = state(nx, ny, d2);
            if g2 < cost_of(&cost, next) {
                cost.insert(next, g2);
                from.insert(next, cur);
                heap.push(g2 + h(nx, ny), next);
            }
        }
    }
    let &last = from.get(&goal)?;
    let mut out = vec![t];
    let mut cur = last;
    while cur != start {
        let local = (cur - cur % 4) / 4;
        out.push((
            (local as i64 % ww) + window.left,
            (local as i64 / ww) + window.top,
        ));
        cur = from[&cur];
    }
    out.reverse();
    Some(out)
}

fn edge_infos<'a>(graph: &'a LayoutGraph, model: &'a LayoutModel) -> Vec<EdgeInfo<'a>> {
    let placed: HashMap<&str, &crate::layout::LayoutModelEdge> = model
        .edges
        .iter()
        .rev()
        .map(|e| (e.id.as_str(), e))
        .collect();
    let mut out = Vec::new();
    for (index, e) in graph.edges.iter().enumerate() {
        let Some(p) = placed.get(e.id.as_str()) else {
            continue;
        };
        out.push(EdgeInfo {
            id: &e.id,
            index,
            source: &e.source,
            target: &e.target,
            src_arm: into(p.ports.0),
            tgt_arm: into(p.ports.1),
            is_loop: e.source == e.target,
            ends: FastSet::default(),
        });
    }
    out
}

fn reserve_ends(field: &mut Field, edges: &mut [EdgeInfo], paths: &HashMap<&str, Path>) {
    for e in edges.iter_mut() {
        let Some(path) = paths.get(e.id) else {
            continue;
        };
        if path.cells.is_empty() {
            continue;
        }
        let n = path.cells.len() - 1;
        let ends: &[usize] = if n > 0 { &[0, n] } else { &[0] };
        for &i in ends {
            if !field.in_page(path.xs[i], path.ys[i]) {
                continue;
            }
            let cell = path.cells[i] as usize;
            e.ends.insert(cell);
            field.occupy(e, cell, END);
        }
    }
}

fn commit(field: &mut Field, edge: &EdgeInfo, path: &Path) {
    let n = path.cells.len().saturating_sub(1);
    for i in 1..n {
        if field.in_page(path.xs[i], path.ys[i]) {
            let arms = arms_at(path, i, edge);
            field.occupy(edge, path.cells[i] as usize, arms);
        }
    }
}

fn snapped_paths<'a>(
    field: &Field,
    model: &'a LayoutModel,
    edges: &[EdgeInfo<'a>],
    grid: f64,
) -> HashMap<&'a str, Path> {
    let placed: HashMap<&str, &crate::layout::LayoutModelEdge> = model
        .edges
        .iter()
        .rev()
        .map(|e| (e.id.as_str(), e))
        .collect();
    let mut paths = HashMap::new();
    for e in edges {
        if let Some(p) = placed.get(e.id) {
            let id: &'a str = p.id.as_str();
            paths.insert(id, expand(field, &snap_route(&p.points, grid)));
        }
    }
    paths
}

/// Snaps every edge route of a grid layout and re-routes the stretches that collide: through a
/// node box, another edge's label, a group title or frame (other than a straight crossing of a
/// group the edge enters or leaves), or into another edge's cell other than a right-angle
/// crossing. Routes come back in cell indices, corners only. `None` when the drawing has more
/// than [`MAX_CELLS`] cells. `max_work` is the render's `maxLayoutWork`: past
/// [`EXPANDED_PER_STEP`] search states per step (and never past [`MAX_TOTAL_EXPANDED`]), the
/// stretches left keep their snapped route and warn `ASCII_ROUTE`.
pub fn repair_routes(graph: &LayoutGraph, model: &LayoutModel, max_work: f64) -> Option<Repaired> {
    let max_total = crate::limits::count(max_work * EXPANDED_PER_STEP).min(MAX_TOTAL_EXPANDED);
    let grid = graph.grid.unwrap_or(1.0);
    // Also refuses NaN sizes.
    let cells = model.width / grid * (model.height / grid);
    if cells.is_nan() || cells > MAX_CELLS {
        return None;
    }
    let mut field = Field::new(graph, model, grid);
    let mut edges = edge_infos(graph, model);
    let paths = snapped_paths(&field, model, &edges, grid);
    reserve_ends(&mut field, &mut edges, &paths);
    let mut result = Repaired::default();
    for edge in &edges {
        let Some(path) = paths.get(edge.id) else {
            continue;
        };
        if path.cells.is_empty() {
            result.routes.insert(edge.id.to_owned(), Vec::new());
            continue;
        }
        let (fixed, changed) = {
            let ctx = Ctx {
                field: &field,
                edge,
                turn_penalty: 3.0,
                max_search: DEFAULT_MAX_SEARCH,
                max_total,
            };
            if edge.is_loop {
                (None, false)
            } else {
                match repair(&ctx, path, &mut result) {
                    Some(p) => (Some(p), true),
                    None => (None, false),
                }
            }
        };
        if changed {
            result.repaired.push(edge.id.to_owned());
        } else if edge.is_loop {
            let found = collisions(&field, edge, path);
            result.unresolved.extend(found);
        }
        let fixed = fixed.as_ref().unwrap_or(path);
        commit(&mut field, edge, fixed);
        result.routes.insert(edge.id.to_owned(), corners(fixed));
    }
    Some(result)
}

/// What cell `i` of a path runs into: the field, or a cell the same route already passed,
/// which draws a loop whether it crosses or runs over itself.
fn hit_at(
    field: &Field,
    edge: &EdgeInfo,
    path: &Path,
    i: usize,
    seen: &mut FastSet<i64>,
) -> Option<Hit> {
    let cell = path.cells[i];
    if !seen.insert(cell) {
        return Some((HitKind::Shared, edge.id.to_owned()));
    }
    field
        .check(edge, path.xs[i], path.ys[i], arms_at(path, i, edge))
        .map(|(kind, with)| (kind, with.to_owned()))
}

fn collisions(field: &Field, edge: &EdgeInfo, path: &Path) -> Vec<Collision> {
    let mut out = Vec::new();
    let mut seen = FastSet::default();
    for i in 0..path.cells.len() {
        if let Some((kind, with)) = hit_at(field, edge, path, i, &mut seen) {
            out.push(Collision {
                edge: edge.id.to_owned(),
                kind,
                cell: Cell {
                    x: path.xs[i],
                    y: path.ys[i],
                },
                with,
            });
        }
    }
    out
}

/// Searches around one colliding stretch of `path`: to its first clean cell after, then to the
/// end, in windows growing by [`DEFAULT_WINDOWS`]. `out` is the route so far, ending at `s`.
fn detour(
    ctx: &Ctx,
    expanded: &mut usize,
    path: &Path,
    out: &Path,
    s: usize,
    t: usize,
    in_dir: Dir,
) -> Option<(Vec<(i64, i64)>, usize)> {
    let n = path.cells.len() - 1;
    let s_cell = (path.xs[s], path.ys[s]);
    let ends: &[usize] = if t == n { &[n] } else { &[t, n] };
    for &end in ends {
        let t_out = if end == n {
            ctx.edge.tgt_arm
        } else {
            step(&path.xs, &path.ys, end)
        };
        let mut b = Window {
            left: s_cell.0,
            top: s_cell.1,
            right: s_cell.0,
            bottom: s_cell.1,
        };
        for i in s..=end {
            b.left = b.left.min(path.xs[i]);
            b.top = b.top.min(path.ys[i]);
            b.right = b.right.max(path.xs[i]);
            b.bottom = b.bottom.max(path.ys[i]);
        }
        let own: FastSet<i64> = out
            .cells
            .iter()
            .chain(path.cells[end + 1..].iter())
            .copied()
            .collect();
        for margin in DEFAULT_WINDOWS {
            let window = Window {
                left: (b.left - margin).max(0),
                top: (b.top - margin).max(0),
                right: (b.right + margin).min(ctx.field.width - 1),
                bottom: (b.bottom + margin).min(ctx.field.height - 1),
            };
            if s_cell.0 < window.left
                || s_cell.0 > window.right
                || s_cell.1 < window.top
                || s_cell.1 > window.bottom
            {
                continue;
            }
            let target = (path.xs[end], path.ys[end]);
            if let Some(cells) = search(ctx, expanded, s_cell, in_dir, target, t_out, window, &own)
            {
                return Some((cells, end));
            }
        }
    }
    None
}

fn unresolved_at(result: &mut Repaired, edge: &EdgeInfo, path: &Path, i: usize, hit: &Hit) {
    result.unresolved.push(Collision {
        edge: edge.id.to_owned(),
        kind: hit.0,
        cell: Cell {
            x: path.xs[i],
            y: path.ys[i],
        },
        with: hit.1.clone(),
    });
}

/// The repaired path, or `None` when it stays as it is.
fn repair(ctx: &Ctx, path: &Path, result: &mut Repaired) -> Option<Path> {
    let field = ctx.field;
    let edge = ctx.edge;
    let n = path.cells.len() - 1;
    let mut seen = FastSet::default();
    let bad: Vec<Option<Hit>> = (0..=n)
        .map(|i| hit_at(field, edge, path, i, &mut seen))
        .collect();
    let ends: &[usize] = &[0, n];
    for &i in ends {
        if let Some(hit) = &bad[i] {
            unresolved_at(result, edge, path, i, hit);
        }
    }
    if !bad
        .iter()
        .enumerate()
        .any(|(i, b)| b.is_some() && i > 0 && i < n)
    {
        return None;
    }
    let mut out = Path::default();
    out.add(field, path.xs[0], path.ys[0]);
    let mut k = 0;
    let mut changed = false;
    loop {
        let mut b = k + 1;
        while b < n && bad[b].is_none() {
            b += 1;
        }
        if b >= n {
            for i in k + 1..=n {
                out.add(field, path.xs[i], path.ys[i]);
            }
            break;
        }
        for i in k + 1..b {
            out.add(field, path.xs[i], path.ys[i]);
        }
        let s = b - 1;
        let mut t = b + 1;
        while t < n && bad[t].is_some() {
            t += 1;
        }
        let m = out.cells.len() - 1;
        let in_dir = if m == 0 {
            opposite(edge.src_arm)
        } else {
            step(&out.xs, &out.ys, m - 1)
        };
        let mut expanded = result.expanded;
        let found = detour(ctx, &mut expanded, path, &out, s, t, in_dir);
        result.expanded = expanded;
        if let Some((cells, end)) = found {
            t = end;
            for (x, y) in cells {
                out.add(field, x, y);
            }
            changed = true;
        } else {
            for i in b..=t {
                out.add(field, path.xs[i], path.ys[i]);
            }
            for (i, hit) in bad.iter().enumerate().take(t).skip(b) {
                if let Some(hit) = hit {
                    unresolved_at(result, edge, path, i, hit);
                }
            }
        }
        k = t;
        if k >= n {
            break;
        }
    }
    if !changed {
        return None;
    }
    // A detour may still cross its own new cells; report it rather than draw a silent loop.
    for c in collisions(field, edge, &out) {
        if c.kind == HitKind::Shared && c.with == edge.id {
            result.unresolved.push(c);
        }
    }
    Some(out)
}
