// Ported from @mermaid-js/core 13.0.0-beta.5, `src/layout/compass/compass.ts` and
// `src/layout/compass/index.ts`, whose pixel pass follows Pele
// (https://github.com/obsidianmd/pele, `src/diagrams/architecture/layout.ts`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// Pele: Copyright (c) 2026 kepano. MIT License (see THIRD_PARTY_NOTICES).

//! The `compass` layout engine: grid placement from edge sides (`a:R -- L:b` puts `b` in the
//! cell right of `a`), `align` hints first, then edges, then like-side edges; each group laid
//! out alone and held as a rigid block. Cells are then sized from the measured boxes and edge
//! labels, and routes are orthogonal between the sides each edge names. An edge without sides
//! takes them from the direction (`LR` gives right to left). `spacing`, `routing`,
//! `availableWidth` and `grid` are not used.

pub mod grid;
pub mod metrics;
pub mod route;

use std::collections::{HashMap, HashSet};

use self::grid::{BOTTOM, DX, DY, GridEdge, GridHint, GridInput, GridResult, LEFT, RIGHT, TOP};
use self::metrics::METRICS as M;
use self::route::{
    Port, Rect, Space, alongside, clear_spot, cleared, fold_jog, hits, is_clear, route, simplify,
    to_route,
};
use super::graph::finite;
use super::types::{title_align, title_low};
use super::{
    AlignAxis, Dir, LayoutEdge, LayoutError, LayoutGraph, LayoutModel, LayoutModelEdge,
    LayoutModelGroup, LayoutModelNode, Point, RoutePoint, Side, Size,
};
use crate::jsnum;

/// `r` half a pixel bigger each way, so a run with no width or height can meet another.
fn wider(r: &Rect) -> Rect {
    Rect {
        x0: r.x0 - 0.5,
        y0: r.y0 - 0.5,
        x1: r.x1 + 0.5,
        y1: r.y1 + 0.5,
    }
}

/// How many spots an end label tries before it takes the last.
const END_LABEL_TRIES: usize = 64;

/// The side index of a side.
fn side_index(side: Side) -> usize {
    match side {
        Side::Left => LEFT,
        Side::Right => RIGHT,
        Side::Top => TOP,
        Side::Bottom => BOTTOM,
    }
}

/// The side of a side index.
fn side_of(i: usize) -> Side {
    [Side::Left, Side::Right, Side::Top, Side::Bottom][i]
}

/// The sides an edge takes from the direction when it names none: `LR` gives R→L.
fn derived(dir: Dir) -> (usize, usize) {
    match dir {
        Dir::LR => (RIGHT, LEFT),
        Dir::RL => (LEFT, RIGHT),
        Dir::TB => (BOTTOM, TOP),
        Dir::BT => (TOP, BOTTOM),
    }
}

fn sized(s: Option<Size>, what: std::fmt::Arguments<'_>) -> Result<(), LayoutError> {
    if let Some(s) = s {
        finite(s.width, format_args!("{what} width"))?;
        finite(s.height, format_args!("{what} height"))?;
    }
    Ok(())
}

fn check_edges(edges: &[LayoutEdge], ids: &HashSet<&str>) -> Result<(), LayoutError> {
    let mut seen = HashSet::new();
    for e in edges {
        if !seen.insert(e.id.as_str()) {
            return Err(LayoutError::new(format!("duplicate edge id '{}'", e.id)));
        }
        if !ids.contains(e.source.as_str()) {
            return Err(LayoutError::new(format!(
                "edge '{}' has unknown source '{}'",
                e.id, e.source
            )));
        }
        if !ids.contains(e.target.as_str()) {
            return Err(LayoutError::new(format!(
                "edge '{}' has unknown target '{}'",
                e.id, e.target
            )));
        }
        finite(e.min_len, format_args!("minLen of edge '{}'", e.id))?;
        sized(e.label, format_args!("label of edge '{}'", e.id))?;
        sized(
            e.start_label,
            format_args!("start label of edge '{}'", e.id),
        )?;
        sized(e.end_label, format_args!("end label of edge '{}'", e.id))?;
        for (end, m) in [("start", e.start_marker), ("end", e.end_marker)] {
            if let Some(m) = m {
                finite(
                    m.length,
                    format_args!("{end} marker length of edge '{}'", e.id),
                )?;
                finite(
                    m.width,
                    format_args!("{end} marker width of edge '{}'", e.id),
                )?;
            }
        }
    }
    Ok(())
}

// The same checks as `layered`'s, plus compass's own fields.
fn check(graph: &LayoutGraph) -> Result<(), LayoutError> {
    let mut ids: HashSet<&str> = HashSet::new();
    let add = |id: &str, what: &str, ids: &mut HashSet<&str>| -> Result<(), LayoutError> {
        if ids.contains(id) {
            return Err(LayoutError::new(format!("duplicate {what} id '{id}'")));
        }
        Ok(())
    };
    for n in &graph.nodes {
        add(&n.id, "node", &mut ids)?;
        ids.insert(&n.id);
        finite(n.width, format_args!("width of node '{}'", n.id))?;
        finite(n.height, format_args!("height of node '{}'", n.id))?;
        if let Some(span) = n.span {
            finite(span, format_args!("span of node '{}'", n.id))?;
        }
        if let Some(a) = n.anchor_y {
            finite(a, format_args!("anchorY of node '{}'", n.id))?;
        }
    }
    for g in &graph.groups {
        add(&g.id, "group", &mut ids)?;
        ids.insert(&g.id);
        let p = g.padding;
        for v in [p.top, p.right, p.bottom, p.left] {
            finite(v, format_args!("padding of group '{}'", g.id))?;
        }
        sized(g.title, format_args!("title of group '{}'", g.id))?;
    }
    check_edges(&graph.edges, &ids)?;
    finite(graph.spacing.node, format_args!("spacing.node"))?;
    finite(graph.spacing.rank, format_args!("spacing.rank"))?;
    finite(graph.spacing.edge, format_args!("spacing.edge"))?;
    finite(
        graph.diagram_padding.unwrap_or(0.0),
        format_args!("diagramPadding"),
    )?;
    if let Some(h) = graph.head_room {
        finite(h, format_args!("headRoom"))?;
    }
    Ok(())
}

/// Each group's parent group index, -1 for none: a parent that is missing, the group itself, or
/// on a cycle of parents counts as none, for every group on the cycle.
fn group_parents(graph: &LayoutGraph) -> Vec<i64> {
    let mut index: HashMap<&str, usize> = HashMap::new();
    for (i, g) in graph.groups.iter().enumerate() {
        index.insert(&g.id, i);
    }
    let mut up: Vec<i64> = graph
        .groups
        .iter()
        .map(|g| {
            index
                .get(g.parent.as_deref().unwrap_or(""))
                .map_or(-1, |&i| i as i64)
        })
        .collect();
    // 0 unseen, 1 on the current walk up, 2 settled.
    let mut state = vec![0u8; up.len()];
    let mut walk = Vec::new();
    for i in 0..up.len() {
        walk.clear();
        let mut v = i as i64;
        while v >= 0 && state[v as usize] == 0 {
            state[v as usize] = 1;
            walk.push(v as usize);
            v = up[v as usize];
        }
        // The walk ran into itself: every group from `v` on is on the cycle.
        if v >= 0
            && state[v as usize] == 1
            && let Some(from) = walk.iter().position(|&w| w as i64 == v)
        {
            for &w in &walk[from..] {
                up[w] = -1;
            }
        }
        for &u in &walk {
            state[u] = 2;
        }
    }
    up
}

/// Groups with every parent before its children, otherwise in source order, with each group's
/// parent as an index into that order.
fn group_order(graph: &LayoutGraph) -> (Vec<usize>, Vec<i64>) {
    let up = group_parents(graph);
    let mut order = Vec::new();
    let mut done = vec![false; up.len()];
    let mut chain = Vec::new();
    for i in 0..up.len() {
        chain.clear();
        let mut v = i as i64;
        while v >= 0 && !done[v as usize] {
            done[v as usize] = true;
            chain.push(v as usize);
            v = up[v as usize];
        }
        for &c in chain.iter().rev() {
            order.push(c);
        }
    }
    let mut at = vec![0usize; up.len()];
    for (k, &g) in order.iter().enumerate() {
        at[g] = k;
    }
    let parent_of = order
        .iter()
        .map(|&g| {
            if up[g] < 0 {
                -1
            } else {
                at[up[g] as usize] as i64
            }
        })
        .collect();
    (order, parent_of)
}

/// Maps the grid lines in use to consecutive indexes, so empty rows and columns take no room.
fn rank(mut values: Vec<i64>) -> HashMap<i64, usize> {
    values.sort_unstable();
    values.dedup();
    values
        .into_iter()
        .enumerate()
        .map(|(i, v)| (v, i))
        .collect()
}

/// The value of a side step along one axis: `lo` for -1, `hi` for 1, `mid` for 0.
fn pick(d: i64, lo: f64, mid: f64, hi: f64) -> f64 {
    if d < 0 {
        lo
    } else if d > 0 {
        hi
    } else {
        mid
    }
}

/// Moves `end` (on a group's side) along that side to be in line with `other`, if it fits.
fn in_line(end: &mut Port, other: &Port) {
    if end.dx != 0.0 {
        end.y = jsnum::min(end.y1, jsnum::max(end.y0, other.y));
    } else {
        end.x = jsnum::min(end.x1, jsnum::max(end.x0, other.x));
    }
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Rect {
    Rect { x0, y0, x1, y1 }
}

/// An edge as placed, before its end labels.
struct Placed {
    points: Vec<RoutePoint>,
    label: Option<Point>,
    start_label: Option<Point>,
    end_label: Option<Point>,
    ports: (Side, Side),
}

struct Runs {
    best: Option<usize>,
    flat: Option<usize>,
    flat_length: f64,
}

struct Pixels<'a> {
    graph: &'a LayoutGraph,
    groups: Vec<usize>,
    group_parent: Vec<i64>,
    node_parent: Vec<i64>,
    n: usize,
    g: usize,
    e: usize,
    end_a: Vec<usize>,
    end_b: Vec<usize>,
    side_a: Vec<usize>,
    side_b: Vec<usize>,
    grid: GridResult,
    anchor: Vec<f64>,
    col_of: HashMap<i64, usize>,
    row_of: HashMap<i64, usize>,
    col_w: Vec<f64>,
    row_a: Vec<f64>,
    row_d: Vec<f64>,
    row_h: Vec<f64>,
    gap_x: Vec<f64>,
    gap_y: Vec<f64>,
    node_col: Vec<usize>,
    node_row: Vec<usize>,
    c0: Vec<usize>,
    c1: Vec<usize>,
    r0: Vec<usize>,
    r1: Vec<usize>,
    ins_l: Vec<f64>,
    ins_r: Vec<f64>,
    ins_t: Vec<f64>,
    ins_b: Vec<f64>,
    head_w: Vec<f64>,
    head_h: Vec<f64>,
    col_l: Vec<f64>,
    col_r: Vec<f64>,
    row_t: Vec<f64>,
    row_b: Vec<f64>,
    xs: Vec<f64>,
    ys: Vec<f64>,
    node_rects: Vec<Rect>,
    bounds: Rect,
    node_space: Space,
    clutter: Space,
    lines: Space,
    runs: Vec<f64>,
    // Each edge's route points so far, by edge index.
    paths: Vec<Vec<f64>>,
}

impl<'a> Pixels<'a> {
    fn new(graph: &'a LayoutGraph) -> Pixels<'a> {
        let (order, parent_of) = group_order(graph);
        let n = graph.nodes.len();
        let g = order.len();
        let e = graph.edges.len();
        let mut node_index: HashMap<&str, usize> = HashMap::new();
        let mut group_index: HashMap<&str, usize> = HashMap::new();
        for (i, node) in graph.nodes.iter().enumerate() {
            node_index.insert(&node.id, i);
        }
        for (i, &k) in order.iter().enumerate() {
            group_index.insert(&graph.groups[k].id, i);
        }
        let node_parent: Vec<i64> = graph
            .nodes
            .iter()
            .map(|node| {
                group_index
                    .get(node.parent.as_deref().unwrap_or(""))
                    .map_or(-1, |&i| i as i64)
            })
            .collect();
        // `check` made every end a node or a group.
        let item = |id: &str| {
            node_index
                .get(id)
                .copied()
                .or_else(|| group_index.get(id).map(|&i| n + i))
                .unwrap_or(0)
        };
        let (da, db) = derived(graph.direction);
        let end_a: Vec<usize> = graph.edges.iter().map(|x| item(&x.source)).collect();
        let end_b: Vec<usize> = graph.edges.iter().map(|x| item(&x.target)).collect();
        let side_a: Vec<usize> = graph
            .edges
            .iter()
            .map(|x| x.sides.source.map_or(da, side_index))
            .collect();
        let side_b: Vec<usize> = graph
            .edges
            .iter()
            .map(|x| x.sides.target.map_or(db, side_index))
            .collect();
        let mut hints = Vec::new();
        for hint in &graph.align {
            for i in 1..hint.members.len() {
                let a = node_index.get(hint.members[i - 1].as_str());
                let b = node_index.get(hint.members[i].as_str());
                if let (Some(&a), Some(&b)) = (a, b) {
                    hints.push(GridHint {
                        row: hint.axis == AlignAxis::Row,
                        a,
                        b,
                    });
                }
            }
        }
        let edges: Vec<GridEdge> = (0..e)
            .map(|k| GridEdge {
                a: end_a[k],
                b: end_b[k],
                sa: side_a[k],
                sb: side_b[k],
            })
            .collect();
        let grid = grid::place_on_grid(&GridInput {
            nodes: n,
            node_parent: &node_parent,
            group_parent: &parent_of,
            edges: &edges,
            hints: &hints,
        });
        let anchor = graph
            .nodes
            .iter()
            .map(|node| jsnum::min(node.height, node.anchor_y.unwrap_or(node.height / 2.0)))
            .collect();
        Pixels {
            graph,
            groups: order,
            group_parent: parent_of,
            node_parent,
            n,
            g,
            e,
            end_a,
            end_b,
            side_a,
            side_b,
            grid,
            anchor,
            col_of: HashMap::new(),
            row_of: HashMap::new(),
            col_w: Vec::new(),
            row_a: Vec::new(),
            row_d: Vec::new(),
            row_h: Vec::new(),
            gap_x: Vec::new(),
            gap_y: Vec::new(),
            node_col: Vec::new(),
            node_row: Vec::new(),
            c0: Vec::new(),
            c1: Vec::new(),
            r0: Vec::new(),
            r1: Vec::new(),
            ins_l: Vec::new(),
            ins_r: Vec::new(),
            ins_t: Vec::new(),
            ins_b: Vec::new(),
            head_w: Vec::new(),
            head_h: Vec::new(),
            col_l: Vec::new(),
            col_r: Vec::new(),
            row_t: Vec::new(),
            row_b: Vec::new(),
            xs: Vec::new(),
            ys: Vec::new(),
            node_rects: Vec::new(),
            bounds: rect(0.0, 0.0, 0.0, 0.0),
            node_space: Space::new(1.0),
            clutter: Space::new(1.0),
            lines: Space::new(1.0),
            runs: Vec::new(),
            paths: Vec::new(),
        }
    }

    fn group(&self, g: usize) -> &super::LayoutGroup {
        &self.graph.groups[self.groups[g]]
    }

    /// Ranks the rows and columns in use and sizes each from the boxes in it.
    fn size_cells(&mut self) {
        let (n, g) = (self.n, self.g);
        let mut col_values = self.grid.col.clone();
        let mut row_values = self.grid.row.clone();
        for k in 0..g {
            if self.grid.group_empty[k] {
                col_values.push(self.grid.group_col[k]);
                row_values.push(self.grid.group_row[k]);
            }
        }
        self.col_of = rank(col_values);
        self.row_of = rank(row_values);
        let c = self.col_of.len();
        let r = self.row_of.len();
        self.col_w = vec![0.0; c];
        self.row_a = vec![0.0; r];
        self.row_d = vec![0.0; r];
        self.row_h = vec![0.0; r];
        self.gap_x = vec![M.gap; c];
        self.gap_y = vec![M.gap; r];
        self.node_col = vec![0; n];
        self.node_row = vec![0; n];
        for i in 0..n {
            let ci = self.col_of[&self.grid.col[i]];
            let ri = self.row_of[&self.grid.row[i]];
            self.node_col[i] = ci;
            self.node_row[i] = ri;
            let node = &self.graph.nodes[i];
            self.col_w[ci] = jsnum::max(self.col_w[ci], node.width);
            self.row_a[ri] = jsnum::max(self.row_a[ri], self.anchor[i]);
            self.row_d[ri] = jsnum::max(self.row_d[ri], node.height - self.anchor[i]);
        }
        for ri in 0..r {
            self.row_h[ri] = self.row_a[ri] + self.row_d[ri];
        }
        for k in 0..g {
            if !self.grid.group_empty[k] {
                continue;
            }
            let ci = self.col_of[&self.grid.group_col[k]];
            let ri = self.row_of[&self.grid.group_row[k]];
            self.col_w[ci] = jsnum::max(self.col_w[ci], M.icon_size);
            self.row_h[ri] = jsnum::max(self.row_h[ri], M.empty_height);
        }
    }

    /// The first and last columns and rows an edge end spans: its node's cell, or its group's.
    fn cells(&self, end: usize) -> (usize, usize, usize, usize) {
        if end < self.n {
            let c = self.node_col[end];
            let r = self.node_row[end];
            return (c, c, r, r);
        }
        let g = end - self.n;
        (self.c0[g], self.c1[g], self.r0[g], self.r1[g])
    }

    // An edge label needs the gap its edge crosses to be wide enough to hold it.
    fn label_gaps(&mut self) {
        let n = self.n;
        for k in 0..self.e {
            let Some(label) = self.graph.edges[k].label else {
                continue;
            };
            let a = self.end_a[k];
            let b = self.end_b[k];
            if label.width == 0.0 {
                continue;
            }
            if a >= n || b >= n {
                self.group_label_gap(a, b, label);
                continue;
            }
            if self.node_col[a] != self.node_col[b] {
                let c = self.node_col[a].min(self.node_col[b]);
                self.gap_x[c] = jsnum::max(self.gap_x[c], label.width.ceil() + M.label_gap_x);
                continue;
            }
            let c = self.node_col[a];
            self.col_w[c] = jsnum::max(
                self.col_w[c],
                2.0 * (label.width / 2.0).ceil() + M.label_pad,
            );
            if self.node_row[a] != self.node_row[b] {
                let r = self.node_row[a].min(self.node_row[b]);
                self.gap_y[r] = jsnum::max(self.gap_y[r], label.height.ceil() + M.label_gap_y);
            }
        }
    }

    /// As `label_gaps`, for an edge with an end on a group: the gap between the two ends' spans.
    fn group_label_gap(&mut self, a: usize, b: usize, label: Size) {
        let (ac0, ac1, ar0, ar1) = self.cells(a);
        let (bc0, bc1, br0, br1) = self.cells(b);
        let wide = label.width.ceil() + M.label_gap_x;
        let tall = label.height.ceil() + M.label_gap_y;
        if ac1 < bc0 {
            self.gap_x[ac1] = jsnum::max(self.gap_x[ac1], wide);
        } else if bc1 < ac0 {
            self.gap_x[bc1] = jsnum::max(self.gap_x[bc1], wide);
        } else if ar1 < br0 {
            self.gap_y[ar1] = jsnum::max(self.gap_y[ar1], tall);
        } else if br1 < ar0 {
            self.gap_y[br1] = jsnum::max(self.gap_y[br1], tall);
        }
    }

    /// Each group's first and last columns and rows.
    fn group_cells(&mut self) {
        let g = self.g;
        self.c0 = vec![0; g];
        self.c1 = vec![0; g];
        self.r0 = vec![0; g];
        self.r1 = vec![0; g];
        for k in 0..g {
            let gr = &self.grid;
            self.c0[k] = self.col_of[&gr.group_col[k]];
            self.c1[k] = self.col_of[&(gr.group_col[k] + gr.group_cols[k] - 1)];
            self.r0[k] = self.row_of[&gr.group_row[k]];
            self.r1[k] = self.row_of[&(gr.group_row[k] + gr.group_rows[k] - 1)];
        }
    }

    // Room around each group, kept on the rows and columns at its edges. Children come after
    // their parents, so walking backwards settles every group before the one that holds it.
    fn inset_groups(&mut self) {
        let g = self.g;
        self.ins_l = vec![0.0; g];
        self.ins_r = vec![0.0; g];
        self.ins_t = vec![0.0; g];
        self.ins_b = vec![0.0; g];
        self.head_w = vec![0.0; g];
        self.head_h = vec![0.0; g];
        self.col_l = vec![0.0; self.col_of.len()];
        self.col_r = vec![0.0; self.col_of.len()];
        self.row_t = vec![0.0; self.row_of.len()];
        self.row_b = vec![0.0; self.row_of.len()];
        for k in 0..g {
            self.head_w[k] = self.group(k).title.map_or(0.0, |t| t.width);
            self.head_h[k] = self.group(k).title.map_or(0.0, |t| t.height);
        }
        for k in (0..g).rev() {
            self.inset(k);
        }
    }

    fn inset(&mut self, g: usize) {
        let pad = self.group(g).padding;
        let left = pad.left + self.ins_l[g];
        let mut right = pad.right + self.ins_r[g];
        // The title's band: the padding of its side, or the title and its gap where that is more.
        let low = title_low(self.group(g));
        let head_h = self.head_h[g];
        let band = |own: f64| {
            if head_h > 0.0 {
                jsnum::max(own, head_h + M.title_gap)
            } else {
                own
            }
        };
        let top = (if low { pad.top } else { band(pad.top) }) + self.ins_t[g];
        let bottom = (if low { band(pad.bottom) } else { pad.bottom }) + self.ins_b[g];
        if self.head_w[g] > 0.0 {
            let mut inner = left + right;
            for c in self.c0[g]..=self.c1[g] {
                inner += self.col_w[c]
                    + if c < self.c1[g] {
                        self.col_r[c] + self.gap_x[c] + self.col_l[c + 1]
                    } else {
                        0.0
                    };
            }
            if self.head_w[g] + M.title_room > inner {
                right += (self.head_w[g] + M.title_room - inner).ceil();
            }
        }
        self.ins_l[g] = left;
        self.ins_r[g] = right;
        self.ins_t[g] = top;
        self.ins_b[g] = bottom;
        let (c0, c1, r0, r1) = (self.c0[g], self.c1[g], self.r0[g], self.r1[g]);
        self.col_l[c0] = jsnum::max(self.col_l[c0], left);
        self.col_r[c1] = jsnum::max(self.col_r[c1], right);
        self.row_t[r0] = jsnum::max(self.row_t[r0], top);
        self.row_b[r1] = jsnum::max(self.row_b[r1], bottom);
        let p = self.group_parent[g];
        if p < 0 {
            return;
        }
        let p = p as usize;
        if self.c0[p] == c0 {
            self.ins_l[p] = jsnum::max(self.ins_l[p], left);
        }
        if self.c1[p] == c1 {
            self.ins_r[p] = jsnum::max(self.ins_r[p], right);
        }
        if self.r0[p] == r0 {
            self.ins_t[p] = jsnum::max(self.ins_t[p], top);
        }
        if self.r1[p] == r1 {
            self.ins_b[p] = jsnum::max(self.ins_b[p], bottom);
        }
    }

    /// Each row's and column's position, then each node's box.
    fn position(&mut self) {
        let c = self.col_w.len();
        let r = self.row_h.len();
        self.xs = vec![0.0; c];
        self.ys = vec![0.0; r];
        let mut inner_w = 0.0;
        for i in 0..c {
            self.xs[i] = inner_w + self.col_l[i];
            inner_w = self.xs[i]
                + self.col_w[i]
                + self.col_r[i]
                + if i + 1 < c { self.gap_x[i] } else { 0.0 };
        }
        let mut inner_h = 0.0;
        for i in 0..r {
            self.ys[i] = inner_h + self.row_t[i];
            inner_h = self.ys[i]
                + self.row_h[i]
                + self.row_b[i]
                + if i + 1 < r { self.gap_y[i] } else { 0.0 };
        }
        self.bounds = rect(0.0, 0.0, inner_w, inner_h);
        self.node_rects = (0..self.n)
            .map(|i| {
                let node = &self.graph.nodes[i];
                let ci = self.node_col[i];
                let ri = self.node_row[i];
                let cx = self.xs[ci] + self.col_w[ci] / 2.0;
                let top = self.ys[ri] + self.row_a[ri] - self.anchor[i];
                rect(
                    cx - node.width / 2.0,
                    top,
                    cx + node.width / 2.0,
                    top + node.height,
                )
            })
            .collect();
        // Buckets about a cell across, so a label or line meets only the few boxes near it.
        let mut mean = 0.0;
        for &w in &self.col_w {
            mean += w / c as f64;
        }
        self.node_space = Space::new(M.gap + mean);
        self.clutter = Space::new(M.gap + mean);
        self.lines = Space::new(M.gap + mean);
        for (i, r) in self.node_rects.iter().enumerate() {
            self.node_space.add(*r, i as i64);
        }
    }

    fn grow(&mut self, r: Rect) {
        let b = &mut self.bounds;
        b.x0 = jsnum::min(b.x0, r.x0);
        b.y0 = jsnum::min(b.y0, r.y0);
        b.x1 = jsnum::max(b.x1, r.x1);
        b.y1 = jsnum::max(b.y1, r.y1);
    }

    fn group_rect(&self, g: usize) -> Rect {
        rect(
            self.xs[self.c0[g]] - self.ins_l[g],
            self.ys[self.r0[g]] - self.ins_t[g],
            self.xs[self.c1[g]] + self.col_w[self.c1[g]] + self.ins_r[g],
            self.ys[self.r1[g]] + self.row_h[self.r1[g]] + self.ins_b[g],
        )
    }

    // An end on a node meets its side: `left`/`right` on the anchor line, `top`/`bottom` at the
    // middle. An end on a group, or with `border` set, meets the group's border instead.
    fn port(&self, end: usize, side: usize, border: bool) -> Port {
        let dx = DX[side];
        let dy = DY[side];
        let mut g: i64 = if border && end < self.n {
            self.node_parent[end]
        } else {
            -1
        };
        if end >= self.n {
            g = (end - self.n) as i64;
        }
        let r = if g >= 0 {
            self.group_rect(g as usize)
        } else {
            self.node_rects[end]
        };
        let mid_y = if end >= self.n {
            (r.y0 + r.y1) / 2.0
        } else {
            self.node_rects[end].y0 + self.anchor[end]
        };
        let node = if end < self.n {
            self.node_rects[end]
        } else {
            r
        };
        let mid_x = (node.x0 + node.x1) / 2.0;
        Port {
            x: pick(dx, r.x0, mid_x, r.x1),
            y: pick(dy, r.y0, mid_y, r.y1),
            dx: dx as f64,
            dy: dy as f64,
            x0: r.x0,
            y0: r.y0,
            x1: r.x1,
            y1: r.y1,
        }
    }

    fn route_edge(&mut self, k: usize) -> Placed {
        let edge = &self.graph.edges[k];
        let mut s = self.port(self.end_a[k], self.side_a[k], edge.border.source);
        let mut e = self.port(self.end_b[k], self.side_b[k], edge.border.target);
        // An end on a group meets the side it faces in line with the other end where it can.
        if s.dx == -e.dx && s.dy == -e.dy {
            if self.end_a[k] >= self.n && self.end_b[k] < self.n {
                in_line(&mut s, &e);
            } else if self.end_b[k] >= self.n && self.end_a[k] < self.n {
                in_line(&mut e, &s);
            }
        }
        if s.x == e.x && s.y == e.y && s.dx == e.dx {
            // An edge from a side back to the same side: part the two ends so it shows as a loop.
            if s.dx != 0.0 {
                s.y = jsnum::max(s.y0, s.y - M.loop_part);
                e.y = jsnum::min(e.y1, e.y + M.loop_part);
            } else {
                s.x = jsnum::max(s.x0, s.x - M.loop_part);
                e.x = jsnum::min(e.x1, e.x + M.loop_part);
            }
        }
        let mut points = self.route_points(k, &s, &e);
        if points.len() < 4 {
            points.push(e.x);
            points.push(e.y);
        }
        let m = M.route_margin;
        for i in (0..points.len()).step_by(2) {
            let (x, y) = (points[i], points[i + 1]);
            self.grow(rect(x - m, y - m, x + m, y + m));
        }
        self.add_lines(k, &points);
        let label = self.place_label(k, &points, [&s, &e]);
        Placed {
            points: to_route(&points),
            label,
            start_label: None,
            end_label: None,
            ports: (side_of(self.side_a[k]), side_of(self.side_b[k])),
        }
    }

    /// Edge `k`'s route from `s` to `e`, simplified. A route with two or more bends has each run
    /// that would cross a node other than the edge's ends moved off it (#767, D720). Then a route
    /// that crosses such a node or runs along an edge routed before it is moved apart, when the
    /// moved route is clear of both (D721): one with at most one bend keeps v12's look otherwise
    /// (D507), and a straight one is only ever offset, so it stays straight.
    fn route_points(&self, k: usize, s: &Port, e: &Port) -> Vec<f64> {
        let (a, b) = (self.end_a[k] as i64, self.end_b[k] as i64);
        // What blocks a run: a node other than the edge's ends; and that, or a run of an edge
        // routed before it that runs along it, unless that edge shares exactly one end with this
        // one (a bundle from that port). Ends as drawn: a route folded off a port (D721) no
        // longer leaves it, so a later edge from that port that ran along it would merge into it
        // unseen.
        let at = |i: i64, p: &Port| {
            let q = &self.paths[i as usize];
            let n = q.len();
            (q[0] == p.x && q[1] == p.y) || (q[n - 2] == p.x && q[n - 1] == p.y)
        };
        let on_node = |r: &Rect| self.node_space.hit_by(r, |i| i == a || i == b);
        let on_edge = |r: &Rect| {
            self.lines.hit_with(&wider(r), |i, run| {
                at(i, s) != at(i, e) || !alongside(run, r)
            })
        };
        let either = |r: &Rect| on_node(r).or_else(|| on_edge(r));
        let routed = simplify(&route(s, e));
        let kept = if routed.len() >= 8 {
            cleared(&routed, &on_node, true).unwrap_or_else(|| routed.clone())
        } else {
            routed.clone()
        };
        if is_clear(&kept, &either) {
            return kept;
        }
        let Some(apart) = cleared(&kept, &either, false) else {
            return kept;
        };
        let out = self.folded(k, apart, [s, e], &either);
        if routed.len() > 4 || out.len() == 4 {
            out
        } else {
            kept
        }
    }

    /// `p` with each end of edge `k` moved along its side to take the detour's first jog where
    /// the jog lands on that side (D721), so the route leaves the side straight from there: an
    /// offset rather than a detour. `p` when that is not clear, and for ends on like sides, which
    /// a fold could join.
    fn folded(
        &self,
        k: usize,
        p: Vec<f64>,
        [s, e]: [&Port; 2],
        blocked: &dyn Fn(&Rect) -> Option<Rect>,
    ) -> Vec<f64> {
        if s.dx == e.dx && s.dy == e.dy {
            return p;
        }
        let mut q = p.clone();
        let border = self.graph.edges[k].border;
        fold_jog(&mut q, &self.face(self.end_a[k], s, border.source), false);
        fold_jog(&mut q, &self.face(self.end_b[k], e, border.target), true);
        let out = simplify(&q);
        if is_clear(&out, blocked) { out } else { p }
    }

    /// Port `p` of `end`, bounded to where an end may fold along it: a group's whole border, but
    /// on a node only the square about where its ends meet (`anchor_y` above and below the anchor
    /// line, as wide, D501). A service's box holds its label below the icon, and an end on the
    /// label or in the air beside the icon would meet nothing.
    fn face(&self, end: usize, p: &Port, border: bool) -> Port {
        if end >= self.n || border {
            return *p;
        }
        let a = self.anchor[end];
        let mid = (p.x0 + p.x1) / 2.0;
        Port {
            x0: jsnum::max(p.x0, mid - a),
            x1: jsnum::min(p.x1, mid + a),
            y1: jsnum::min(p.y1, p.y0 + 2.0 * a),
            ..*p
        }
    }

    /// Records an edge's runs (owned by it) and its markers, for end labels and later routes to
    /// keep clear of.
    fn add_lines(&mut self, k: usize, points: &[f64]) {
        if self.paths.len() <= k {
            self.paths.resize(k + 1, Vec::new());
        }
        self.paths[k] = points.to_vec();
        let mut i = 0;
        while i + 3 < points.len() {
            let (x0, x1) = sorted(points[i], points[i + 2]);
            let (y0, y1) = sorted(points[i + 1], points[i + 3]);
            self.lines.add(rect(x0, y0, x1, y1), k as i64);
            i += 2;
        }
        let edge = &self.graph.edges[k];
        let n = points.len();
        for (marker, at, to) in [(edge.start_marker, 0, 2), (edge.end_marker, n - 2, n - 4)] {
            let Some(marker) = marker else {
                continue;
            };
            let (px, py) = (points[at], points[at + 1]);
            let len = jsnum::hypot(points[to] - px, points[to + 1] - py);
            let len = if len == 0.0 || len.is_nan() { 1.0 } else { len };
            let ux = (points[to] - px) / len;
            let uy = (points[to + 1] - py) / len;
            let cx = px + (ux * marker.length) / 2.0;
            let cy = py + (uy * marker.length) / 2.0;
            let w = ux.abs() * marker.length + uy.abs() * marker.width;
            let h = uy.abs() * marker.length + ux.abs() * marker.width;
            self.clutter.add(
                rect(cx - w / 2.0, cy - h / 2.0, cx + w / 2.0, cy + h / 2.0),
                -1,
            );
        }
    }

    /// The longest run, and the longest flat one; records the upright runs for group titles.
    fn longest_runs(&mut self, points: &[f64]) -> Runs {
        let mut best = None;
        let mut best_length = -1.0;
        let mut flat = None;
        let mut flat_length = -1.0;
        let mut i = 0;
        while i + 3 < points.len() {
            let horizontal = (points[i + 1] - points[i + 3]).abs() < 0.01;
            let length = (points[i] - points[i + 2]).abs() + (points[i + 1] - points[i + 3]).abs();
            if !horizontal {
                let lo = jsnum::min(points[i + 1], points[i + 3]);
                self.runs.push(points[i]);
                self.runs.push(lo);
                self.runs.push(jsnum::max(points[i + 1], points[i + 3]));
            }
            if length > best_length {
                best = Some(i);
                best_length = length;
            }
            if horizontal && length > flat_length {
                flat = Some(i);
                flat_length = length;
            }
            i += 2;
        }
        Runs {
            best,
            flat,
            flat_length,
        }
    }

    fn place_label(&mut self, k: usize, points: &[f64], ends: [&Port; 2]) -> Option<Point> {
        let runs = self.longest_runs(points);
        let label = self.graph.edges[k].label?;
        let at = if runs.flat_length >= label.width + M.label_pad {
            runs.flat
        } else {
            runs.best
        };
        let coord = |j: usize| at.map_or(f64::NAN, |a| points[a + j]);
        let mut x = (coord(0) + coord(2)) / 2.0;
        let mut y = (coord(1) + coord(3)) / 2.0;
        let w = label.width + M.label_pad;
        let h = label.height;
        let upright = (coord(0) - coord(2)).abs() < 0.01;
        // On a short run next to a node the label would land on the node: it moves to the side.
        for p in ends {
            if !hits(
                &p.rect(),
                &rect(x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0),
            ) {
                continue;
            }
            if upright {
                x = if x >= (p.x0 + p.x1) / 2.0 {
                    p.x1 + w / 2.0 + M.label_clear
                } else {
                    p.x0 - w / 2.0 - M.label_clear
                };
            } else {
                y = if y >= (p.y0 + p.y1) / 2.0 {
                    p.y1 + h / 2.0 + M.label_clear
                } else {
                    p.y0 - h / 2.0 - M.label_clear
                };
            }
        }
        // A route can pass a third node, so a label that lands on one takes the first clear
        // spot along the route instead.
        let spot = clear_spot(points, (x, y), (w, h), upright, &self.node_space);
        let r = rect(
            spot.0 - w / 2.0,
            spot.1 - h / 2.0,
            spot.0 + w / 2.0,
            spot.1 + h / 2.0,
        );
        self.grow(r);
        self.clutter.add(r, -1);
        Some(Point {
            x: spot.0,
            y: spot.1,
        })
    }

    // End labels: beside the route's first or last run, outside the box, on the first side of
    // the line where they clear every node and label placed so far.
    fn end_label(&mut self, k: usize, placed: &Placed, at_start: bool) -> Option<Point> {
        let edge = &self.graph.edges[k];
        let size = if at_start {
            edge.start_label
        } else {
            edge.end_label
        }?;
        let pts = &placed.points;
        let (p, q) = if at_start {
            (pts[0], pts[1])
        } else {
            (pts[pts.len() - 1], pts[pts.len() - 2])
        };
        let len = jsnum::hypot(q.x - p.x, q.y - p.y);
        let len = if len == 0.0 || len.is_nan() { 1.0 } else { len };
        let ux = (q.x - p.x) / len;
        let uy = (q.y - p.y) / len;
        let marker = if at_start {
            edge.start_marker
        } else {
            edge.end_marker
        };
        let along = (ux.abs() * size.width + uy.abs() * size.height) / 2.0 + M.end_label_gap;
        let across = (uy.abs() * size.width + ux.abs() * size.height) / 2.0 + M.end_label_gap;
        let base = along + marker.map_or(0.0, |m| m.length);
        let tries = END_LABEL_TRIES.min(2 * (self.n + self.e + 1));
        let spot = |step: usize| {
            let sign = if step.is_multiple_of(2) { 1.0 } else { -1.0 };
            let off =
                across + marker.map_or(0.0, |m| m.width) / 2.0 + (step / 2) as f64 * (2.0 * across);
            let cx = p.x + ux * base - uy * off * sign;
            let cy = p.y + uy * base + ux * off * sign;
            let (w, h) = (size.width, size.height);
            rect(cx - w / 2.0, cy - h / 2.0, cx + w / 2.0, cy + h / 2.0)
        };
        let free =
            |r: &Rect| self.node_space.hit(r, -2).is_none() && self.clutter.hit(r, -2).is_none();
        let mut r = None;
        for step in 0..tries {
            let at = spot(step);
            if free(&at) && self.lines.hit(&at, k as i64).is_none() {
                r = Some(at);
                break;
            }
        }
        if r.is_none() {
            r = (0..tries).map(spot).find(|at| free(at));
        }
        let r = r.unwrap_or_else(|| spot(tries - 1));
        self.grow(r);
        self.clutter.add(r, -1);
        Some(Point {
            x: (r.x0 + r.x1) / 2.0,
            y: (r.y0 + r.y1) / 2.0,
        })
    }

    /// A group's box and its title's centre: at the left, or after the edges that come down
    /// there. A `title_position` moves it: to the bottom, and to the middle or the right.
    fn group_box(&mut self, g: usize) -> (Rect, Point) {
        let r = self.group_rect(g);
        let (x, y) = (r.x0, r.y0);
        let w = r.x1 - r.x0;
        let head_w = self.head_w[g];
        let group = self.group(g);
        let low = title_low(group);
        let side = if group.title_position.is_some() {
            title_align(group)
        } else {
            -1.0
        };
        // The band the title is in, from `lo` to `hi`.
        let depth = self.head_h[g] + M.title_gap;
        let (lo, hi) = if low {
            (r.y1 - depth, r.y1)
        } else {
            (y, y + depth)
        };
        let mut crossings = Vec::new();
        for &[rx, from, to] in self.runs.as_chunks::<3>().0 {
            if from < hi && to > lo && rx > x && rx < x + w {
                crossings.push(rx);
            }
        }
        jsnum::sort_by(&mut crossings, |a, b| jsnum::cmp(a - b));
        crossings.push(x + w - M.title_right);
        let mut start = x + M.title_left;
        for crossing in crossings {
            if crossing - M.title_clear - start >= head_w {
                break;
            }
            start = jsnum::max(start, crossing + M.title_clear);
        }
        if start + head_w > x + w - M.title_right {
            start = x + M.title_left;
        }
        if side == 0.0 {
            start = x + (w - head_w) / 2.0;
        }
        if side > 0.0 {
            start = x + w - M.title_left - head_w;
        }
        self.grow(r);
        let drop = M.title_top + self.head_h[g] / 2.0;
        (
            r,
            Point {
                x: start + head_w / 2.0,
                y: if low { r.y1 - drop } else { y + drop },
            },
        )
    }

    fn model(&mut self) -> LayoutModel {
        let mut edges: Vec<Placed> = (0..self.e).map(|k| self.route_edge(k)).collect();
        for k in 0..self.e {
            let start = self.end_label(k, &edges[k], true);
            let end = self.end_label(k, &edges[k], false);
            edges[k].start_label = start;
            edges[k].end_label = end;
        }
        let mut boxes: HashMap<usize, (Rect, Point)> = HashMap::new();
        for g in 0..self.g {
            let b = self.group_box(g);
            boxes.insert(self.groups[g], b);
        }
        let pad = self.graph.diagram_padding.unwrap_or(0.0);
        let ox = pad - self.bounds.x0;
        let oy = pad - self.bounds.y0;
        let centre = |r: &Rect| ((r.x0 + r.x1) / 2.0 + ox, (r.y0 + r.y1) / 2.0 + oy);
        let groups = self
            .graph
            .groups
            .iter()
            .enumerate()
            .map(|(i, group)| {
                let (r, title) = boxes[&i];
                let (x, y) = centre(&r);
                LayoutModelGroup {
                    id: group.id.clone(),
                    x,
                    y,
                    width: r.x1 - r.x0,
                    height: r.y1 - r.y0,
                    title: Point {
                        x: title.x + ox,
                        y: title.y + oy,
                    },
                }
            })
            .collect();
        let shift = |p: Point| Point {
            x: p.x + ox,
            y: p.y + oy,
        };
        let edges = edges
            .into_iter()
            .enumerate()
            .map(|(k, placed)| LayoutModelEdge {
                curve: None,
                radius: None,
                id: self.graph.edges[k].id.clone(),
                points: placed
                    .points
                    .into_iter()
                    .map(|mut p| {
                        p.x += ox;
                        p.y += oy;
                        p
                    })
                    .collect(),
                label: placed.label.map(shift),
                start_label: placed.start_label.map(shift),
                end_label: placed.end_label.map(shift),
                ports: placed.ports,
            })
            .collect();
        let nodes = self
            .graph
            .nodes
            .iter()
            .enumerate()
            .map(|(i, node)| {
                let (x, y) = centre(&self.node_rects[i]);
                LayoutModelNode {
                    id: node.id.clone(),
                    x,
                    y,
                    width: node.width,
                    height: node.height,
                }
            })
            .collect();
        LayoutModel {
            warnings: Vec::new(),
            width: self.bounds.x1 - self.bounds.x0 + 2.0 * pad,
            height: self.bounds.y1 - self.bounds.y0 + 2.0 * pad,
            nodes,
            edges,
            groups,
            direction: self.graph.direction,
        }
    }
}

fn sorted(p: f64, q: f64) -> (f64, f64) {
    // `[p, q].sort((p, q) => p - q)`: a NaN comparison keeps the order.
    if q < p { (q, p) } else { (p, q) }
}

/// Lays out a graph with the `compass` engine.
///
/// # Errors
///
/// [`LayoutError`] when the graph is malformed (duplicate ids, unknown edge ends, lengths that
/// are negative or not finite).
pub fn layout_compass(graph: &LayoutGraph) -> Result<LayoutModel, LayoutError> {
    check(graph)?;
    let mut pixels = Pixels::new(graph);
    pixels.size_cells();
    pixels.group_cells();
    pixels.label_gaps();
    pixels.inset_groups();
    pixels.position();
    Ok(pixels.model())
}
