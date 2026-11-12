// Ported from @mermaid-js/diagram-block 13.0.0-alpha.1, `src/ascii/route.ts` and the router
// constants of `src/ascii/metrics.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Stepped edges on the block text grid: an A* over cells with a turn penalty, from a cell
//! beside one box to a cell beside the other, in model order, each finished route marked before
//! the next. Leaf boxes, frame corners and frame titles are walls; a frame side is crossed
//! straight through, at right angles; another line is crossed at right angles where both run
//! straight. The search is bounded to a window around the two boxes, grown a few times; when no
//! route is found the edge is drawn as a plain knee and reported (`ASCII_ROUTE`).

use std::collections::{HashMap, HashSet};

use naiad_core::ascii::{CellRect, DOWN, DX, DY, Dir, LEFT, RIGHT, UP, opposite};

/// A bend's cost on top of one a cell.
const TURN: f64 = 3.0;
/// Crossing a frame's cost on top of one a cell.
const FRAME: f64 = 2.0;
/// Crossing another line's cost on top of one a cell.
const CROSS: f64 = 2.0;
/// A port's cost per cell off the middle of its side.
const OFF_MIDDLE: f64 = 0.01;
/// Margins the search window grows by around an edge's two boxes; the last is everything.
const WINDOWS: [f64; 3] = [4.0, 12.0, f64::INFINITY];
/// The most states one search expands before it gives up.
const MAX_SEARCH: usize = 200_000;

/// A free cell.
pub const FREE: u8 = 0;
/// A wall: a leaf box, a frame corner or a frame title.
pub const WALL: u8 = 1;
/// A frame's top or bottom side: crossed only up or down.
pub const FRAME_H: u8 = 2;
/// A frame's left or right side: crossed only left or right.
pub const FRAME_V: u8 = 3;

/// No line on the cell.
pub const USE_NONE: u8 = 0;
/// A line straight across.
pub const USE_H: u8 = 1;
/// A line straight down.
pub const USE_V: u8 = 2;
/// A turn, an end, a crossing or a crossed frame: no other line may use it.
pub const USE_TAKEN: u8 = 3;

/// What a read outside the board gives (a typed array's `undefined`): equal to no kind.
const OUTSIDE: u8 = u8::MAX;

#[derive(Default)]
struct Scratch {
    g: Vec<f64>,
    from: Vec<i64>,
    origin: Vec<i64>,
    stamp: Vec<u32>,
    generation: u32,
}

/// The router's board: cell kinds, line uses and which line owns each cell.
pub struct Board {
    /// Columns.
    pub width: i64,
    /// Rows.
    pub height: i64,
    kind: Vec<u8>,
    uses: Vec<u8>,
    /// The edge index + 1 that uses a cell, -1 where two lines cross, 0 for none.
    owner: Vec<i32>,
    scratch: Scratch,
}

impl Board {
    /// An empty board.
    pub fn new(width: i64, height: i64) -> Self {
        let n = (width.max(0) * height.max(0)) as usize;
        Self {
            width,
            height,
            kind: vec![FREE; n],
            uses: vec![USE_NONE; n],
            owner: vec![0; n],
            scratch: Scratch::default(),
        }
    }

    /// The index of a cell.
    pub fn at(&self, x: i64, y: i64) -> i64 {
        y * self.width + x
    }

    /// Whether a cell is on the board.
    pub fn inside(&self, x: i64, y: i64) -> bool {
        x >= 0 && y >= 0 && x < self.width && y < self.height
    }

    fn slot(&self, i: i64) -> Option<usize> {
        usize::try_from(i).ok().filter(|&i| i < self.kind.len())
    }

    fn kind(&self, i: i64) -> u8 {
        self.slot(i).map_or(OUTSIDE, |i| self.kind[i])
    }

    fn uses(&self, i: i64) -> u8 {
        self.slot(i).map_or(OUTSIDE, |i| self.uses[i])
    }

    fn set_kind(&mut self, i: i64, k: u8) {
        if let Some(i) = self.slot(i) {
            self.kind[i] = k;
        }
    }

    /// Whether nothing is on cell `i`: no box, frame or line.
    pub fn empty(&self, i: i64) -> bool {
        self.kind(i) == FREE && self.uses(i) == USE_NONE
    }

    /// Whether cell `i` is edge `edge`'s alone, run straight as `use` says.
    pub fn run_of(&self, i: i64, edge: usize, kind: u8) -> bool {
        self.slot(i)
            .is_some_and(|s| i64::from(self.owner[s]) == edge as i64 + 1 && self.uses[s] == kind)
    }

    /// Marks a leaf box, border included, as a wall.
    pub fn wall(&mut self, r: CellRect) {
        for y in r.y..r.y + r.height {
            for x in r.x..r.x + r.width {
                self.set_kind(self.at(x, y), WALL);
            }
        }
    }

    /// Marks a frame: its sides crossable, corners and `title` cells (x, width) walls.
    pub fn frame(&mut self, r: CellRect, title: Option<(i64, i64)>) {
        let right = r.x + r.width - 1;
        let bottom = r.y + r.height - 1;
        for x in r.x..=right {
            self.set_kind(self.at(x, r.y), FRAME_H);
            self.set_kind(self.at(x, bottom), FRAME_H);
        }
        for y in r.y..=bottom {
            self.set_kind(self.at(r.x, y), FRAME_V);
            self.set_kind(self.at(right, y), FRAME_V);
        }
        for (x, y) in [(r.x, r.y), (right, r.y), (r.x, bottom), (right, bottom)] {
            self.set_kind(self.at(x, y), WALL);
        }
        if let Some((tx, tw)) = title {
            for x in tx..tx + tw {
                self.set_kind(self.at(x, r.y), WALL);
            }
        }
    }

    fn point(&self, i: i64) -> (i64, i64) {
        let x = i.rem_euclid(self.width.max(1));
        (x, (i - x) / self.width.max(1))
    }
}

impl Scratch {
    /// Fresh bookkeeping for `cells` cells: the generation stamped entries are current in.
    fn fresh(&mut self, cells: usize) -> u32 {
        let n = cells * 4;
        if self.stamp.len() < n {
            *self = Scratch {
                g: vec![0.0; n],
                from: vec![0; n],
                origin: vec![0; n],
                stamp: vec![0; n],
                generation: 0,
            };
        }
        self.generation = self.generation.wrapping_add(1);
        if self.generation == 0 {
            // Stamps from 2^32 searches ago would read as current.
            self.stamp.fill(0);
            self.generation = 1;
        }
        self.generation
    }
}

/// An edge end for the router.
pub struct End<'a> {
    /// The box.
    pub rect: CellRect,
    /// Whether the end sits inside the box (a frame round the edge's other block).
    pub inside: bool,
    /// Cells no line may leave the box at.
    pub marks: &'a HashSet<i64>,
    /// The sides tried, all four when `None`.
    pub sides: Option<Dir>,
}

/// An insertion-ordered map of port cells to the direction into their box.
#[derive(Default)]
struct Ports {
    order: Vec<(i64, Dir)>,
    index: HashMap<i64, usize>,
}

impl Ports {
    fn set(&mut self, i: i64, d: Dir) {
        if let Some(&k) = self.index.get(&i) {
            self.order[k].1 = d;
        } else {
            self.index.insert(i, self.order.len());
            self.order.push((i, d));
        }
    }

    fn get(&self, i: i64) -> Option<Dir> {
        self.index.get(&i).map(|&k| self.order[k].1)
    }

    fn has(&self, i: i64) -> bool {
        self.index.contains_key(&i)
    }

    fn is_empty(&self) -> bool {
        self.order.is_empty()
    }
}

/// The cells an end may be on, with the direction from each into its box; with `open`, as on
/// an empty board.
fn ports(board: &Board, end: &End<'_>, open: bool) -> Ports {
    let mut out = Ports::default();
    let r = end.rect;
    let right = r.x + r.width - 1;
    let bottom = r.y + r.height - 1;
    let all = [UP, RIGHT, DOWN, LEFT];
    let one = end.sides.map(|s| [s]);
    let sides: &[Dir] = match &one {
        Some(s) => s,
        None => &all,
    };
    let mut add = |bx: i64, by: i64, side: Dir| {
        if end.marks.contains(&board.at(bx, by)) {
            return;
        }
        let step = if end.inside { opposite(side) } else { side };
        let x = bx + DX[step];
        let y = by + DY[step];
        if !board.inside(x, y) {
            return;
        }
        let i = board.at(x, y);
        if !open && !board.empty(i) {
            return;
        }
        out.set(i, opposite(step));
    };
    for &side in sides {
        if side == UP || side == DOWN {
            for x in r.x + 1..right {
                add(x, if side == UP { r.y } else { bottom }, side);
            }
        } else {
            for y in r.y + 1..bottom {
                add(if side == LEFT { r.x } else { right }, y, side);
            }
        }
    }
    out
}

/// How far a port is from the middle of its side, as a cost under one cell.
fn off_middle(r: CellRect, x: i64, y: i64) -> f64 {
    let mid_x = r.x as f64 + (r.width - 1) as f64 / 2.0;
    let mid_y = r.y as f64 + (r.height - 1) as f64 / 2.0;
    let across = x > r.x && x < r.x + r.width - 1;
    OFF_MIDDLE
        * if across {
            (x as f64 - mid_x).abs()
        } else {
            (y as f64 - mid_y).abs()
        }
}

/// A binary min-heap of (cost, state), with upstream's tie order.
#[derive(Default)]
struct Heap {
    f: Vec<f64>,
    s: Vec<i64>,
}

impl Heap {
    fn push(&mut self, f: f64, s: i64) {
        let mut i = self.f.len();
        self.f.push(f);
        self.s.push(s);
        while i > 0 {
            let p = (i - 1) >> 1;
            if self.f[p] <= f {
                break;
            }
            self.f[i] = self.f[p];
            self.s[i] = self.s[p];
            i = p;
        }
        self.f[i] = f;
        self.s[i] = s;
    }

    fn pop(&mut self) -> Option<i64> {
        let top = *self.s.first()?;
        let f = self.f.pop()?;
        let s = self.s.pop()?;
        let n = self.f.len();
        if n > 0 {
            let mut i = 0;
            loop {
                let mut c = 2 * i + 1;
                if c >= n {
                    break;
                }
                if c + 1 < n && self.f[c + 1] < self.f[c] {
                    c += 1;
                }
                if self.f[c] >= f {
                    break;
                }
                self.f[i] = self.f[c];
                self.s[i] = self.s[c];
                i = c;
            }
            self.f[i] = f;
            self.s[i] = s;
        }
        Some(top)
    }
}

#[derive(Clone, Copy)]
struct Window {
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
}

fn window_of(board: &Board, a: CellRect, b: CellRect, margin: f64) -> Window {
    let m = if margin.is_finite() {
        margin as i64
    } else {
        board.width.max(board.height)
    };
    Window {
        x0: 0.max(a.x.min(b.x) - m),
        y0: 0.max(a.y.min(b.y) - m),
        x1: (board.width - 1).min((a.x + a.width).max(b.x + b.width) + m),
        y1: (board.height - 1).min((a.y + a.height).max(b.y + b.height) + m),
    }
}

struct Query<'a> {
    starts: &'a Ports,
    goals: &'a Ports,
    start_rect: CellRect,
    goal_rect: CellRect,
    win: Window,
    strict: bool,
}

/// The cost of one step in direction `d` from a cell reached going `dir`, onto (`nx`, `ny`);
/// `None` where the rules forbid it.
fn step_cost(board: &Board, q: &Query<'_>, d: Dir, dir: Dir, nx: i64, ny: i64) -> Option<f64> {
    let n = board.at(nx, ny);
    let kind = board.kind(n);
    let vertical = d == UP || d == DOWN;
    if kind == WALL || (kind == FRAME_H && !vertical) || (kind == FRAME_V && vertical) {
        return None;
    }
    let used = board.uses(n);
    if used == USE_TAKEN {
        return None;
    }
    // Another line is crossed at right angles, on a free cell, and never at an end.
    if used != USE_NONE && (kind != FREE || (used == USE_H) != vertical) {
        return None;
    }
    let goal = q.goals.has(n);
    if used != USE_NONE && goal {
        return None;
    }
    let mut step = 1.0;
    if d != dir {
        step += TURN;
    }
    if kind != FREE {
        step += FRAME;
    }
    if used != USE_NONE {
        step += CROSS;
    }
    if goal {
        step += off_middle(q.goal_rect, nx, ny);
    }
    Some(step)
}

enum Found {
    Cells(Vec<i64>),
    Clipped,
    Exhausted,
}

/// One search state's bookkeeping.
#[derive(Clone, Copy)]
struct Entry {
    g: f64,
    from: i64,
    origin: i64,
}

/// The search bookkeeping: the board's reused arrays for a window of up to [`DENSE_CELLS`]
/// cells, a map past that (a naiad-only economy: a search expands at most [`MAX_SEARCH`]
/// states, and the arrays would cost 80 bytes a cell of the window).
enum Store<'a> {
    Dense(&'a mut Scratch, u32),
    Sparse(HashMap<usize, Entry>),
}

/// The largest window searched with arrays.
const DENSE_CELLS: usize = 500_000;

impl Store<'_> {
    fn get(&self, state: usize) -> Option<Entry> {
        match self {
            Store::Dense(s, generation) => (s.stamp[state] == *generation).then(|| Entry {
                g: s.g[state],
                from: s.from[state],
                origin: s.origin[state],
            }),
            Store::Sparse(m) => m.get(&state).copied(),
        }
    }

    fn set(&mut self, state: usize, e: Entry) {
        match self {
            Store::Dense(s, generation) => {
                s.stamp[state] = *generation;
                s.g[state] = e.g;
                s.from[state] = e.from;
                s.origin[state] = e.origin;
            }
            Store::Sparse(m) => {
                m.insert(state, e);
            }
        }
    }
}

fn search(board: &mut Board, q: &Query<'_>) -> Found {
    let win = q.win;
    let ww = win.x1 - win.x0 + 1;
    let wh = win.y1 - win.y0 + 1;
    if ww <= 0 || wh <= 0 {
        return Found::Exhausted;
    }
    let cells = (ww * wh) as usize;
    let mut scratch = std::mem::take(&mut board.scratch);
    let found = {
        let mut store = if cells <= DENSE_CELLS {
            let generation = scratch.fresh(cells);
            Store::Dense(&mut scratch, generation)
        } else {
            Store::Sparse(HashMap::new())
        };
        search_in(board, q, &mut store)
    };
    board.scratch = scratch;
    found
}

fn search_in(board: &Board, q: &Query<'_>, store: &mut Store<'_>) -> Found {
    let width = board.width;
    let win = q.win;
    // States are numbered within the window: (x − x0) + (y − y0) · ww, times 4, plus the
    // direction.
    let ww = win.x1 - win.x0 + 1;
    let local = |x: i64, y: i64| x - win.x0 + (y - win.y0) * ww;
    let cell_of = |l: i64| {
        let lx = l % ww;
        (win.y0 + (l - lx) / ww) * width + win.x0 + lx
    };
    let in_win = |x: i64, y: i64| x >= win.x0 && y >= win.y0 && x <= win.x1 && y <= win.y1;
    let r = q.goal_rect;
    let h = |x: i64, y: i64| {
        (0.max(r.x - 1 - x).max(x - r.x - r.width) + 0.max(r.y - 1 - y).max(y - r.y - r.height))
            as f64
    };
    let mut heap = Heap::default();
    for &(i, into) in &q.starts.order {
        let (x, y) = board.point(i);
        if !in_win(x, y) {
            continue;
        }
        let state = local(x, y) * 4 + opposite(into) as i64;
        let bias = off_middle(q.start_rect, x, y);
        store.set(
            state as usize,
            Entry {
                g: bias,
                from: -1,
                origin: i,
            },
        );
        heap.push(bias + h(x, y), state);
    }
    let mut clipped = false;
    let mut expanded = 0usize;
    while let Some(state) = heap.pop() {
        let Some(here) = store.get(state as usize) else {
            continue;
        };
        let cost = here.g;
        let i = cell_of(state >> 2);
        let dir = (state & 3) as Dir;
        let start = here.origin;
        // An end is entered at right angles to its box (when strict).
        if i != start
            && let Some(into) = q.goals.get(i)
            && (!q.strict || into == dir)
        {
            let mut cells = Vec::new();
            let mut s = state;
            while s >= 0 {
                cells.push(cell_of(s >> 2));
                s = store.get(s as usize).map_or(-1, |e| e.from);
            }
            cells.reverse();
            return Found::Cells(cells);
        }
        expanded += 1;
        if expanded > MAX_SEARCH {
            return Found::Clipped;
        }
        let (x, y) = board.point(i);
        // Out of the start at right angles to its box (when strict), and through a frame or a
        // crossing, straight on only.
        let straight = (q.strict && i == start) || !board.empty(i);
        for d in 0..4 {
            if d == opposite(dir) || (straight && d != dir) {
                continue;
            }
            let nx = x + DX[d];
            let ny = y + DY[d];
            if !in_win(nx, ny) {
                clipped |= board.inside(nx, ny);
                continue;
            }
            let Some(step) = step_cost(board, q, d, dir, nx, ny) else {
                continue;
            };
            let next = local(nx, ny) * 4 + d as i64;
            let ng = cost + step;
            if store.get(next as usize).is_some_and(|e| e.g <= ng) {
                continue;
            }
            store.set(
                next as usize,
                Entry {
                    g: ng,
                    from: state,
                    origin: start,
                },
            );
            heap.push(ng + h(nx, ny), next);
        }
    }
    if clipped {
        Found::Clipped
    } else {
        Found::Exhausted
    }
}

/// Records a route's cells on the board for the routes after it.
fn mark(board: &mut Board, cells: &[i64], edge: usize) {
    for (k, &i) in cells.iter().enumerate() {
        let Some(slot) = board.slot(i) else {
            continue;
        };
        let prev = k.checked_sub(1).map(|p| cells[p]);
        let next = cells.get(k + 1).copied();
        let mut kind = USE_TAKEN;
        if let (Some(prev), Some(next)) = (prev, next)
            && board.kind[slot] == FREE
        {
            if (prev - next).abs() == 2 {
                kind = USE_H;
            } else if (prev - next).abs() == 2 * board.width {
                kind = USE_V;
            }
        }
        let was = board.uses[slot];
        board.uses[slot] = if was == USE_NONE { kind } else { USE_TAKEN };
        board.owner[slot] = if was == USE_NONE && board.owner[slot] == 0 {
            i32::try_from(edge + 1).unwrap_or(i32::MAX)
        } else {
            -1
        };
        if board.kind[slot] != FREE {
            board.uses[slot] = USE_TAKEN;
        }
    }
}

fn centre(r: CellRect) -> (i64, i64) {
    (
        r.x + (r.width - 1).div_euclid(2),
        r.y + (r.height - 1).div_euclid(2),
    )
}

/// The port nearest `p`, for a forced route.
fn nearest(board: &Board, candidates: &Ports, p: (i64, i64)) -> Option<(i64, Dir)> {
    let mut best = None;
    let mut best_d = i64::MAX;
    for &(i, d) in &candidates.order {
        let (x, y) = board.point(i);
        let dist = (x - p.0).abs() + (y - p.1).abs();
        if dist < best_d {
            best_d = dist;
            best = Some((i, d));
        }
    }
    best
}

/// A knee from `a` to `b`: across, then down.
fn knee(board: &Board, a: i64, b: i64) -> Vec<i64> {
    let (ax, ay) = board.point(a);
    let (bx, by) = board.point(b);
    let mut out = Vec::new();
    let sx = (bx - ax).signum();
    let sy = (by - ay).signum();
    let mut x = ax;
    while x != bx {
        out.push(board.at(x, ay));
        x += sx;
    }
    let mut y = ay;
    while y != by {
        out.push(board.at(bx, y));
        y += sy;
    }
    out.push(b);
    out
}

/// A routed edge: its cells, the directions from its first and last cell into their boxes,
/// and whether it was forced across whatever was there.
pub struct Route {
    /// The cells, (x, y).
    pub cells: Vec<(i64, i64)>,
    /// From the first cell into the start box.
    pub start_into: Dir,
    /// From the last cell into the end box.
    pub end_into: Dir,
    /// No free route was found.
    pub forced: bool,
}

/// Routes one edge and marks it on the board: through the first of `tries` a route is found
/// for, lines meeting their boxes at right angles; failing that, with an end that turns where
/// it meets its box; else as a knee between the first pair's ports.
pub fn route(board: &mut Board, edge: usize, tries: &[(End<'_>, End<'_>)]) -> Route {
    for strict in [true, false] {
        for (start, end) in tries {
            let starts = ports(board, start, false);
            let goals = ports(board, end, false);
            if starts.is_empty() || goals.is_empty() {
                continue;
            }
            for margin in WINDOWS {
                let win = window_of(board, start.rect, end.rect, margin);
                let q = Query {
                    starts: &starts,
                    goals: &goals,
                    start_rect: start.rect,
                    goal_rect: end.rect,
                    win,
                    strict,
                };
                match search(board, &q) {
                    // No route inside the window: a larger one helps only if the search met
                    // its edge.
                    Found::Exhausted => break,
                    Found::Clipped => continue,
                    Found::Cells(cells) => {
                        mark(board, &cells, edge);
                        let (Some(&first), Some(&last)) = (cells.first(), cells.last()) else {
                            break;
                        };
                        return Route {
                            start_into: starts.get(first).unwrap_or(DOWN),
                            end_into: goals.get(last).unwrap_or(DOWN),
                            cells: cells.iter().map(|&i| board.point(i)).collect(),
                            forced: false,
                        };
                    }
                }
            }
        }
    }
    let forced = Route {
        cells: Vec::new(),
        start_into: DOWN,
        end_into: DOWN,
        forced: true,
    };
    let Some((start, end)) = tries.first() else {
        return forced;
    };
    let starts = ports(board, start, false);
    let goals = ports(board, end, false);
    // No route: a knee between the ports nearest the other box, over whatever is there (any
    // port, taken or not, when every one is).
    let starts = if starts.is_empty() {
        ports(board, start, true)
    } else {
        starts
    };
    let goals = if goals.is_empty() {
        ports(board, end, true)
    } else {
        goals
    };
    let s = nearest(board, &starts, centre(end.rect));
    let e = nearest(board, &goals, centre(start.rect));
    let (Some(s), Some(e)) = (s, e) else {
        return forced;
    };
    let cells = knee(board, s.0, e.0);
    mark(board, &cells, edge);
    Route {
        cells: cells.iter().map(|&i| board.point(i)).collect(),
        start_into: s.1,
        end_into: e.1,
        forced: true,
    }
}
