// Ported from @mermaid-js/layout-grid 13.0.0, `src/lattice.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The sparse lattice routes run on: the crossings of the open lines, each joined to its four
//! neighbours, with what runs over each arc.

use std::collections::{HashMap, HashSet};

use super::lines::{Lines, Track, line_of, merged};
use super::ports::Port;
use super::scene::{Kind, Rect, Scene};
use crate::jsnum::{cmp, max, min, sort_by};
use crate::layout::Point;

/// No crossing.
pub(super) const NONE: u32 = u32::MAX;

/// The lines of one direction, in order, and the crossings along each.
#[derive(Debug, Default)]
pub(super) struct Index {
    pub at: Vec<f64>,
    pub on: Vec<Vec<u32>>,
}

/// The lattice. Directions are 0 right, 1 down, 2 left, 3 up; an arc is known by its left or
/// upper crossing, level (`_h`) or upright (`_v`).
#[derive(Debug, Default)]
pub(super) struct Lattice {
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    /// The next crossing each way from each crossing ([`NONE`] where there is none).
    pub next: Vec<[u32; 4]>,
    /// 1 + the innermost group each arc is in, or 0.
    pub box_h: Vec<u32>,
    pub box_v: Vec<u32>,
    /// 1 + the edge whose label each arc runs through, or 0.
    pub label_h: Vec<u32>,
    pub label_v: Vec<u32>,
    /// How many routes run along each arc.
    pub used_h: Vec<u16>,
    pub used_v: Vec<u16>,
    /// How many level and upright route arcs meet each crossing.
    pub level_at: Vec<u16>,
    pub upright_at: Vec<u16>,
    pub rows: Index,
    pub columns: Index,
}

/// A box as a line of one direction meets it.
#[derive(Debug, Clone, Copy)]
struct Wall {
    lo: f64,
    hi: f64,
    from: f64,
    to: f64,
    owner: u32,
}

/// A line's open spans, and the groups it runs through.
struct Line {
    at: f64,
    spans: Vec<[f64; 2]>,
    groups: Vec<Wall>,
}

/// What is left of the span from `lo` to `hi` outside `solids`, which are in order.
fn outside(lo: f64, hi: f64, solids: &[Wall], out: &mut Vec<[f64; 2]>) {
    let mut from = lo;
    for s in solids {
        if s.hi <= from || s.hi <= s.lo {
            continue;
        }
        if s.lo >= hi {
            break;
        }
        if s.lo > from {
            out.push([from, s.lo]);
        }
        from = s.hi;
    }
    if hi > from {
        out.push([from, hi]);
    }
}

/// A track's two rays: from each end of its stretch to the first of `solids`, or to `extent`.
fn rays(t: &Track, solids: &[Wall], extent: [f64; 2], out: &mut Vec<[f64; 2]>) {
    let mut up = extent[1];
    let mut down = extent[0];
    for s in solids {
        if s.hi <= s.lo {
            continue;
        }
        if s.hi > t.hi {
            up = min(up, max(t.hi, s.lo));
        }
        if s.lo < t.lo {
            down = max(down, min(t.lo, s.hi));
        }
    }
    out.push([t.hi, up]);
    out.push([down, t.lo]);
}

/// The open lines of one direction, in order.
fn open_lines(scene: &Scene<'_>, lines: &Lines, upright: bool, extent: [f64; 2]) -> Vec<Line> {
    let at = if upright { &lines.xs } else { &lines.ys };
    let mut tracks: Vec<Vec<Track>> = vec![Vec::new(); at.len()];
    for t in lines.tracks.iter().filter(|t| t.upright == upright) {
        if let Some(k) = line_of(at, t.at) {
            tracks[k].push(*t);
        }
    }
    // The walls each line meets: solid ones by where they start along it, groups by depth.
    let mut walls: Vec<(Wall, bool)> = scene
        .boxes
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let r = b.rect;
            let (lo, hi, from, to) = if upright {
                (r.y0, r.y1, r.x0, r.x1)
            } else {
                (r.x0, r.x1, r.y0, r.y1)
            };
            let wall = Wall {
                lo,
                hi,
                from,
                to,
                owner: i as u32 + 1,
            };
            (wall, b.kind == Kind::Group)
        })
        .collect();
    sort_by(&mut walls, |a, b| match (a.1, b.1) {
        (false, false) => cmp(a.0.lo - b.0.lo),
        (a, b) => a.cmp(&b),
    });
    let mut solids: Vec<Vec<Wall>> = vec![Vec::new(); at.len()];
    let mut groups: Vec<Vec<Wall>> = vec![Vec::new(); at.len()];
    for (w, group) in walls {
        let on = if group { &mut groups } else { &mut solids };
        let first = at.partition_point(|&v| v < w.from);
        for k in (first..at.len()).take_while(|&k| at[k] <= w.to) {
            on[k].push(w);
        }
    }
    tracks
        .iter()
        .zip(solids)
        .zip(groups)
        .zip(at)
        .map(|(((list, blocked), groups), &at)| {
            let mut spans = Vec::new();
            for t in list {
                if t.solid {
                    let (lo, hi) = (max(t.lo, extent[0]), min(t.hi, extent[1]));
                    outside(lo, hi, &blocked, &mut spans);
                }
                if t.rays {
                    rays(t, &blocked, extent, &mut spans);
                }
            }
            let mut spans = merged(spans);
            spans.retain(|[lo, hi]| hi > lo);
            Line { at, spans, groups }
        })
        .collect()
}

/// The span of `spans` that holds `v`.
fn span_at(spans: &[[f64; 2]], v: f64) -> Option<[f64; 2]> {
    let i = spans.partition_point(|s| s[1] < v);
    spans.get(i).copied().filter(|s| v >= s[0])
}

/// The crossings while the lattice is built.
#[derive(Default)]
struct Crossings {
    x: Vec<f64>,
    y: Vec<f64>,
    ids: HashMap<(u64, u64), u32>,
    rows: Vec<Vec<u32>>,
    columns: Vec<Vec<u32>>,
}

impl Crossings {
    /// The crossing at `(x, y)`, made if it is not there.
    fn at(&mut self, x: f64, y: f64) -> u32 {
        // `+ 0.0` makes one key of the two zeros.
        *self
            .ids
            .entry(((x + 0.0).to_bits(), (y + 0.0).to_bits()))
            .or_insert_with(|| {
                self.x.push(x);
                self.y.push(y);
                (self.x.len() - 1) as u32
            })
    }

    /// The crossings line `k` has by itself: the ends of its spans, and where it runs over a
    /// group's border.
    fn own(&mut self, k: usize, line: &Line, upright: bool) {
        let mut found = Vec::new();
        for &[lo, hi] in &line.spans {
            found.extend([lo, hi]);
            for g in &line.groups {
                found.extend([g.lo, g.hi].into_iter().filter(|&v| v > lo && v < hi));
            }
        }
        for v in found {
            if upright {
                let id = self.at(line.at, v);
                self.columns[k].push(id);
            } else {
                let id = self.at(v, line.at);
                self.rows[k].push(id);
            }
        }
    }

    /// The crossings of every column with every row, as long as there are no more than `most`.
    fn meet(&mut self, rows: &[Line], columns: &[Line], most: usize) {
        for (i, column) in columns.iter().enumerate() {
            if self.x.len() > most {
                return;
            }
            for &[lo, hi] in &column.spans {
                let first = rows.partition_point(|r| r.at < lo);
                for (j, row) in rows.iter().enumerate().skip(first) {
                    if row.at > hi {
                        break;
                    }
                    if span_at(&row.spans, column.at).is_none() {
                        continue;
                    }
                    let id = self.at(column.at, row.at);
                    self.rows[j].push(id);
                    self.columns[i].push(id);
                }
            }
        }
    }
}

/// 1 + the index of the innermost group of `line` around the point `v` on it, or 0.
fn owner_at(line: &Line, v: f64) -> u32 {
    line.groups
        .iter()
        .rfind(|g| g.lo <= v && v <= g.hi)
        .map_or(0, |g| g.owner)
}

/// Joins the crossings of each line of one direction into arcs, and returns the index of the
/// lines: `forward` is the direction of a line's next crossing (0 for rows, 1 for columns).
fn link(l: &mut Lattice, lines: &[Line], lists: Vec<Vec<u32>>, forward: usize) -> Index {
    let mut index = Index {
        at: lines.iter().map(|line| line.at).collect(),
        on: Vec::with_capacity(lines.len()),
    };
    let mut seen = HashSet::new();
    for (line, mut ids) in lines.iter().zip(lists) {
        let along = if forward == 0 { &l.x } else { &l.y };
        seen.clear();
        ids.retain(|&v| seen.insert(v));
        sort_by(
            &mut ids,
            |&a, &b| cmp(along[a as usize] - along[b as usize]),
        );
        for w in ids.windows(2) {
            let (a, b) = (w[0] as usize, w[1] as usize);
            // An arc joins two crossings of one span.
            if span_at(&line.spans, along[a]).is_none_or(|s| s[1] < along[b]) {
                continue;
            }
            l.next[a][forward] = w[1];
            l.next[b][forward + 2] = w[0];
            let owner = owner_at(line, (along[a] + along[b]) / 2.0);
            if forward == 0 {
                l.box_h[a] = owner;
            } else {
                l.box_v[a] = owner;
            }
        }
        index.on.push(ids);
    }
    index
}

/// The stretch of each axis that holds every box and every line.
fn extents(scene: &Scene<'_>, lines: &Lines) -> ([f64; 2], [f64; 2]) {
    let ends = |v: &[f64]| {
        [
            v.first().copied().unwrap_or(0.0),
            v.last().copied().unwrap_or(0.0),
        ]
    };
    let (mut x, mut y) = (ends(&lines.xs), ends(&lines.ys));
    for b in &scene.boxes {
        x = [min(x[0], b.rect.x0), max(x[1], b.rect.x1)];
        y = [min(y[0], b.rect.y0), max(y[1], b.rect.y1)];
    }
    (x, y)
}

/// The lattice of `scene` on `lines`, or `None` when it would have more than `most` crossings.
pub(super) fn build_lattice(scene: &Scene<'_>, lines: &Lines, most: usize) -> Option<Lattice> {
    let (ex, ey) = extents(scene, lines);
    let columns = open_lines(scene, lines, true, ey);
    let rows = open_lines(scene, lines, false, ex);
    let mut c = Crossings {
        rows: vec![Vec::new(); rows.len()],
        columns: vec![Vec::new(); columns.len()],
        ..Crossings::default()
    };
    for (k, line) in rows.iter().enumerate() {
        c.own(k, line, false);
    }
    for (k, line) in columns.iter().enumerate() {
        c.own(k, line, true);
    }
    c.meet(&rows, &columns, most);
    let count = c.x.len();
    if count > most {
        return None;
    }
    let mut l = Lattice {
        x: c.x,
        y: c.y,
        next: vec![[NONE; 4]; count],
        box_h: vec![0; count],
        box_v: vec![0; count],
        label_h: vec![0; count],
        label_v: vec![0; count],
        used_h: vec![0; count],
        used_v: vec![0; count],
        level_at: vec![0; count],
        upright_at: vec![0; count],
        rows: Index::default(),
        columns: Index::default(),
    };
    l.rows = link(&mut l, &rows, c.rows, 0);
    l.columns = link(&mut l, &columns, c.columns, 1);
    Some(l)
}

impl Lattice {
    /// How many crossings there are.
    pub fn count(&self) -> usize {
        self.x.len()
    }

    /// Whether the arc between the neighbouring crossings `a` and `b` is level.
    pub fn is_level(&self, a: u32, b: u32) -> bool {
        self.y[a as usize] == self.y[b as usize]
    }

    /// The index of the arc between the neighbouring crossings `a` and `b`: its left or upper
    /// end.
    fn arc_of(&self, a: u32, b: u32) -> usize {
        let (i, j) = (a as usize, b as usize);
        if self.x[i] < self.x[j] || self.y[i] < self.y[j] {
            i
        } else {
            j
        }
    }

    /// The label the arc between the neighbouring crossings `a` and `b` runs through.
    pub fn label_on(&self, a: u32, b: u32) -> u32 {
        let arc = self.arc_of(a, b);
        if self.is_level(a, b) {
            self.label_h[arc]
        } else {
            self.label_v[arc]
        }
    }

    /// Writes `value` as the label of the arcs that run through `r` or along its sides.
    pub fn paint_label(&mut self, r: Rect, value: u32) {
        let (x, y, next) = (&self.x, &self.y, &self.next);
        for (index, forward, across, span, along, label) in [
            (
                &self.rows,
                0,
                [r.y0, r.y1],
                [r.x0, r.x1],
                x,
                &mut self.label_h,
            ),
            (
                &self.columns,
                1,
                [r.x0, r.x1],
                [r.y0, r.y1],
                y,
                &mut self.label_v,
            ),
        ] {
            let first = index.at.partition_point(|&v| v < across[0]);
            for (at, on) in index.at.iter().zip(&index.on).skip(first) {
                if *at > across[1] {
                    break;
                }
                // The arc before the label's first crossing may run into it.
                let from = on.partition_point(|&v| along[v as usize] < span[0]);
                for &v in &on[from.saturating_sub(1)..] {
                    let v = v as usize;
                    if along[v] >= span[1] {
                        break;
                    }
                    let to = next[v][forward];
                    if to != NONE && along[to as usize] > span[0] {
                        label[v] = value;
                    }
                }
            }
        }
    }

    /// The crossing of line `k` of the rows (`level`) or columns at `v` along it.
    pub fn crossing_on(&self, level: bool, k: usize, v: f64) -> Option<u32> {
        let (index, along) = if level {
            (&self.rows, &self.x)
        } else {
            (&self.columns, &self.y)
        };
        let ids = &index.on[k];
        let i = ids.partition_point(|&id| along[id as usize] < v);
        ids.get(i).copied().filter(|&id| along[id as usize] == v)
    }

    /// The crossing at `p` (for naiad's `pinned` layout).
    pub fn crossing_at(&self, p: Point) -> Option<u32> {
        let k = self.columns.at.iter().position(|&x| x == p.x)?;
        self.crossing_on(false, k, p.y)
    }

    /// The ways through crossing `v` as ports, free of charge: those whose arc on the side
    /// `towards(direction)` is open.
    pub fn ports_at(&self, v: u32, towards: impl Fn(usize) -> usize) -> Vec<Port> {
        (0..4)
            .filter(|&dir| self.next[v as usize][towards(dir)] != NONE)
            .map(|dir| Port {
                at: v,
                dir,
                cost: 0.0,
            })
            .collect()
    }

    /// Adds the route through the crossings `path` to the use counts, or takes it off them.
    pub fn mark(&mut self, path: &[u32], add: bool) {
        let by = |n: &mut u16| *n = n.wrapping_add(if add { 1 } else { u16::MAX });
        for w in path.windows(2) {
            let arc = self.arc_of(w[0], w[1]);
            let (used, at) = if self.is_level(w[0], w[1]) {
                (&mut self.used_h, &mut self.level_at)
            } else {
                (&mut self.used_v, &mut self.upright_at)
            };
            by(&mut used[arc]);
            by(&mut at[w[0] as usize]);
            by(&mut at[w[1] as usize]);
        }
    }
}
