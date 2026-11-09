// Ported from mermaid 12.3.0, `src/diagrams/sankey/sankeyRenderer.ts` (its geometry), and from
// what it calls: d3-sankey 0.12.3 (`sankey.js`, `align.js`, `sankeyLinkHorizontal.js`),
// d3-array 2.12.1 (`min`, `max`, `sum`), d3-shape 1.3.7 (`linkHorizontal`), d3-scale's
// `scaleOrdinal` and d3-scale-chromatic's `schemeTableau10`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// d3-sankey: Copyright 2015 Mike Bostock; d3-array 2 and d3-shape 1: Copyright 2010-2020 Mike
// Bostock. BSD 3-Clause License. d3-scale and d3-scale-chromatic: Copyright 2010-2026 Mike
// Bostock. ISC License. See THIRD_PARTY_NOTICES.

//! The layout: d3-sankey's columns and relaxation, then v12's labels, link paths and the
//! viewBox. v12 sizes the viewBox with the SVG's `getBBox`; the fixtures' generator measures
//! it with a polyfill (text by the table measurer, white space collapsed, placed by its
//! anchor and baseline; rects; path points; groups through their `translate`s), which this
//! layout reproduces.

use std::cmp::Ordering;

use naiad_core::jsnum::{self, to_string as js};
use naiad_core::text::{Font, Measurer, Style};
use naiad_core::{Diagnostic, Range};

use crate::config::{Alignment, LabelStyle, SankeyConfig};
use crate::model::SankeyModel;

/// d3-scale-chromatic's `schemeTableau10`.
pub const TABLEAU10: [&str; 10] = [
    "#4e79a7", "#f28e2c", "#e15759", "#76b7b2", "#59a14f", "#edc949", "#af7aa1", "#ff9da7",
    "#9c755f", "#bab0ab",
];

/// The labels' font size (the `node-labels` group's `font-size`).
pub const LABEL_SIZE: f64 = 14.0;

/// The most work naiad does (nodes visited while assigning depths and heights, links visited
/// while relaxing, and links sorted, weighted by the sorts' `log2`); Mermaid 12 has no limit.
pub const WORK_LIMIT: usize = 10_000_000;

/// A node as drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeDraw {
    /// The node's index in the model.
    pub node: usize,
    /// Left.
    pub x0: f64,
    /// Top.
    pub y0: f64,
    /// Right.
    pub x1: f64,
    /// Bottom.
    pub y1: f64,
    /// d3-sankey's column.
    pub layer: usize,
    /// The sum of its links' values (the larger side).
    pub value: f64,
    /// Its fill.
    pub color: String,
    /// The label's anchor point.
    pub label_x: f64,
    /// The label's vertical middle.
    pub label_y: f64,
    /// `start` or `end`.
    pub label_anchor: &'static str,
    /// The label: the id, and with `showValues` a line break and the value.
    pub label: String,
}

/// A link as drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct LinkDraw {
    /// The link's index in the model.
    pub link: usize,
    /// The source's right edge.
    pub x0: f64,
    /// The target's left edge.
    pub x1: f64,
    /// The middle of the link at its source.
    pub y0: f64,
    /// The middle of the link at its target.
    pub y1: f64,
    /// Its width (`stroke-width`, at least 1).
    pub width: f64,
    /// The source's colour.
    pub source_color: String,
    /// The target's colour.
    pub target_color: String,
}

impl LinkDraw {
    /// `sankeyLinkHorizontal`'s path.
    pub fn path(&self) -> String {
        let m = (self.x0 + self.x1) / 2.0;
        format!(
            "M{},{}C{},{},{},{},{},{}",
            js(self.x0),
            js(self.y0),
            js(m),
            js(self.y0),
            js(m),
            js(self.y1),
            js(self.x1),
            js(self.y1)
        )
    }
}

/// A laid out sankey diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct SankeyLayout {
    /// The nodes, in model order.
    pub nodes: Vec<NodeDraw>,
    /// The links, in model order.
    pub links: Vec<LinkDraw>,
    /// The `dy` of labels, in em.
    pub label_dy: &'static str,
    /// `x y width height` of the viewBox.
    pub view_box: [f64; 4],
}

struct N {
    value: f64,
    depth: usize,
    height: usize,
    layer: usize,
    x0: f64,
    x1: f64,
    y0: f64,
    y1: f64,
    source_links: Vec<usize>,
    target_links: Vec<usize>,
}

struct L {
    source: usize,
    target: usize,
    value: f64,
    width: f64,
    y0: f64,
    y1: f64,
}

/// d3-array's `sum`: falsy values (0, NaN) are skipped.
fn sum(values: impl Iterator<Item = f64>) -> f64 {
    // From `0`, not `-0` as `Iterator::sum` starts: an empty sum divides into `Infinity`.
    values
        .filter(|v| *v != 0.0 && !v.is_nan())
        .fold(0.0, |a, v| a + v)
}

/// A stable merge sort that, unlike the standard library's, tolerates a comparator that is
/// not a total order (NaN), as JavaScript's `sort` does. `less(a, b)` is `compare(a, b) < 0`.
fn stable_sort(v: &mut [usize], less: &impl Fn(usize, usize) -> bool) {
    if v.len() < 2 {
        return;
    }
    let mid = v.len() / 2;
    stable_sort(&mut v[..mid], less);
    stable_sort(&mut v[mid..], less);
    let mut out = Vec::with_capacity(v.len());
    let (mut i, mut j) = (0, mid);
    while i < mid && j < v.len() {
        if less(v[j], v[i]) {
            out.push(v[j]);
            j += 1;
        } else {
            out.push(v[i]);
            i += 1;
        }
    }
    out.extend_from_slice(&v[i..mid]);
    out.extend_from_slice(&v[j..]);
    v.copy_from_slice(&out);
}

/// The work of sorting `n` items.
fn sort_cost(n: usize) -> usize {
    n * (usize::BITS - n.leading_zeros()) as usize
}

/// `a - b || c - d` as a JavaScript comparator's sign test.
fn before(d: f64, tie: f64) -> bool {
    if d == 0.0 || d.is_nan() {
        tie < 0.0
    } else {
        d < 0.0
    }
}

struct Sankey {
    nodes: Vec<N>,
    links: Vec<L>,
    x0: f64,
    x1: f64,
    y0: f64,
    y1: f64,
    dx: f64,
    dy: f64,
    py: f64,
    align: Alignment,
    /// The work done so far (see [`WORK_LIMIT`]).
    work: std::cell::Cell<usize>,
}

fn error(code: &str, message: &str) -> Diagnostic {
    Diagnostic::error(code, message.to_owned(), Range::default())
}

impl Sankey {
    fn compute_node_values(&mut self) {
        for i in 0..self.nodes.len() {
            let n = &self.nodes[i];
            let out = sum(n.source_links.iter().map(|&l| self.links[l].value));
            let inn = sum(n.target_links.iter().map(|&l| self.links[l].value));
            self.nodes[i].value = jsnum::max(out, inn);
        }
    }

    /// `computeNodeDepths` (forward) or `computeNodeHeights`: breadth-first levels over sets
    /// kept in insertion order.
    fn levels(&mut self, forward: bool, work: &mut usize) -> Result<(), Diagnostic> {
        let n = self.nodes.len();
        let mut current: Vec<usize> = (0..n).collect();
        let mut mark = vec![usize::MAX; n];
        let mut x = 0;
        while !current.is_empty() {
            let mut next = Vec::new();
            for &i in &current {
                if forward {
                    self.nodes[i].depth = x;
                } else {
                    self.nodes[i].height = x;
                }
                let links = if forward {
                    &self.nodes[i].source_links
                } else {
                    &self.nodes[i].target_links
                };
                *work += 1 + links.len();
                for &l in links {
                    let other = if forward {
                        self.links[l].target
                    } else {
                        self.links[l].source
                    };
                    if mark[other] != x {
                        mark[other] = x;
                        next.push(other);
                    }
                }
            }
            if *work > WORK_LIMIT {
                return Err(too_large());
            }
            x += 1;
            if x > n {
                return Err(error(
                    "SANKEY_CYCLE",
                    "The links form a cycle, which a sankey diagram cannot draw.",
                ));
            }
            current = next;
        }
        Ok(())
    }

    fn align(&self, i: usize, columns: usize) -> f64 {
        let n = &self.nodes[i];
        match self.align {
            Alignment::Left => n.depth as f64,
            Alignment::Right => columns as f64 - 1.0 - n.height as f64,
            Alignment::Justify => {
                if n.source_links.is_empty() {
                    columns as f64 - 1.0
                } else {
                    n.depth as f64
                }
            }
            Alignment::Center => {
                if !n.target_links.is_empty() {
                    n.depth as f64
                } else if !n.source_links.is_empty() {
                    let min = n
                        .source_links
                        .iter()
                        .map(|&l| self.nodes[self.links[l].target].depth)
                        .min()
                        .unwrap_or(0);
                    min as f64 - 1.0
                } else {
                    0.0
                }
            }
        }
    }

    fn compute_node_layers(&mut self) -> Result<Vec<Vec<usize>>, Diagnostic> {
        let columns = self.nodes.iter().map(|n| n.depth).max().unwrap_or(0) + 1;
        let kx = (self.x1 - self.x0 - self.dx) / (columns as f64 - 1.0);
        let mut out: Vec<Vec<usize>> = vec![Vec::new(); columns];
        for i in 0..self.nodes.len() {
            let a = self.align(i, columns).floor();
            let layer = jsnum::max(0.0, jsnum::min(columns as f64 - 1.0, a)) as usize;
            let n = &mut self.nodes[i];
            n.layer = layer;
            n.x0 = self.x0 + layer as f64 * kx;
            n.x1 = n.x0 + self.dx;
            out[layer].push(i);
        }
        // v12 fails on an empty column (`new Array` leaves a hole that d3 then reads).
        if out.iter().any(Vec::is_empty) {
            return Err(error(
                "SANKEY_LAYOUT",
                "A column of the sankey diagram is empty, which Mermaid 12 cannot draw.",
            ));
        }
        Ok(out)
    }

    fn sort_by_source(&self, links: &mut [usize]) {
        // Over the budget the layout fails anyway: stop working.
        if self.spend(sort_cost(links.len())) {
            return;
        }
        stable_sort(links, &|a, b| {
            let (la, lb) = (&self.links[a], &self.links[b]);
            before(
                self.nodes[la.source].y0 - self.nodes[lb.source].y0,
                a as f64 - b as f64,
            )
        });
    }

    fn sort_by_target(&self, links: &mut [usize]) {
        // Over the budget the layout fails anyway: stop working.
        if self.spend(sort_cost(links.len())) {
            return;
        }
        stable_sort(links, &|a, b| {
            let (la, lb) = (&self.links[a], &self.links[b]);
            before(
                self.nodes[la.target].y0 - self.nodes[lb.target].y0,
                a as f64 - b as f64,
            )
        });
    }

    /// `reorderLinks` for one node.
    fn reorder_links(&mut self, i: usize) {
        let mut s = std::mem::take(&mut self.nodes[i].source_links);
        self.sort_by_target(&mut s);
        self.nodes[i].source_links = s;
        let mut t = std::mem::take(&mut self.nodes[i].target_links);
        self.sort_by_source(&mut t);
        self.nodes[i].target_links = t;
    }

    /// `reorderNodeLinks`: the links of the node's neighbours.
    fn reorder_node_links(&mut self, i: usize) {
        for k in 0..self.nodes[i].target_links.len() {
            let src = self.links[self.nodes[i].target_links[k]].source;
            let mut s = std::mem::take(&mut self.nodes[src].source_links);
            self.sort_by_target(&mut s);
            self.nodes[src].source_links = s;
        }
        for k in 0..self.nodes[i].source_links.len() {
            let tgt = self.links[self.nodes[i].source_links[k]].target;
            let mut t = std::mem::take(&mut self.nodes[tgt].target_links);
            self.sort_by_source(&mut t);
            self.nodes[tgt].target_links = t;
        }
    }

    fn initialize_node_breadths(&mut self, columns: &[Vec<usize>]) {
        // d3's `min` skips NaN; with nothing left it is `undefined`, which makes NaN.
        let ky = columns
            .iter()
            .map(|c| {
                (self.y1 - self.y0 - (c.len() as f64 - 1.0) * self.py)
                    / sum(c.iter().map(|&i| self.nodes[i].value))
            })
            .filter(|v| !v.is_nan())
            .fold(None, |acc: Option<f64>, v| {
                Some(acc.map_or(v, |a| if a > v { v } else { a }))
            })
            .unwrap_or(f64::NAN);
        for column in columns {
            let mut y = self.y0;
            for &i in column {
                let n = &mut self.nodes[i];
                n.y0 = y;
                n.y1 = y + n.value * ky;
                y = n.y1 + self.py;
                for k in 0..self.nodes[i].source_links.len() {
                    let l = self.nodes[i].source_links[k];
                    self.links[l].width = self.links[l].value * ky;
                }
            }
            let y = (self.y1 - y + self.py) / (column.len() as f64 + 1.0);
            for (k, &i) in column.iter().enumerate() {
                let n = &mut self.nodes[i];
                n.y0 += y * (k as f64 + 1.0);
                n.y1 += y * (k as f64 + 1.0);
            }
            for &i in column {
                self.reorder_links(i);
            }
        }
    }

    /// Counts `n` steps of work; true once the work is over [`WORK_LIMIT`].
    fn spend(&self, n: usize) -> bool {
        let work = self.work.get().saturating_add(n);
        self.work.set(work);
        work > WORK_LIMIT
    }

    fn target_top(&self, source: usize, target: usize) -> f64 {
        let s = &self.nodes[source];
        // Over the budget the layout fails anyway: stop working.
        if self.spend(s.source_links.len() + self.nodes[target].target_links.len()) {
            return 0.0;
        }
        let mut y = s.y0 - (s.source_links.len() as f64 - 1.0) * self.py / 2.0;
        for &l in &s.source_links {
            if self.links[l].target == target {
                break;
            }
            y += self.links[l].width + self.py;
        }
        for &l in &self.nodes[target].target_links {
            if self.links[l].source == source {
                break;
            }
            y -= self.links[l].width;
        }
        y
    }

    fn source_top(&self, source: usize, target: usize) -> f64 {
        let t = &self.nodes[target];
        if self.spend(t.target_links.len() + self.nodes[source].source_links.len()) {
            return 0.0;
        }
        let mut y = t.y0 - (t.target_links.len() as f64 - 1.0) * self.py / 2.0;
        for &l in &t.target_links {
            if self.links[l].source == source {
                break;
            }
            y += self.links[l].width + self.py;
        }
        for &l in &self.nodes[source].source_links {
            if self.links[l].target == target {
                break;
            }
            y -= self.links[l].width;
        }
        y
    }

    fn relax_left_to_right(&mut self, columns: &mut [Vec<usize>], alpha: f64, beta: f64) {
        for column in columns.iter_mut().skip(1) {
            for &target in column.iter() {
                let (mut y, mut w) = (0.0, 0.0);
                for &l in &self.nodes[target].target_links {
                    let link = &self.links[l];
                    let v = link.value
                        * (self.nodes[target].layer as f64 - self.nodes[link.source].layer as f64);
                    y += self.target_top(link.source, target) * v;
                    w += v;
                }
                if w.partial_cmp(&0.0) != Some(Ordering::Greater) {
                    continue;
                }
                let dy = (y / w - self.nodes[target].y0) * alpha;
                self.nodes[target].y0 += dy;
                self.nodes[target].y1 += dy;
                self.reorder_node_links(target);
            }
            self.sort_column(column);
            self.resolve_collisions(column, beta);
        }
    }

    fn relax_right_to_left(&mut self, columns: &mut [Vec<usize>], alpha: f64, beta: f64) {
        let n = columns.len().saturating_sub(1);
        for column in columns[..n].iter_mut().rev() {
            for &source in column.iter() {
                let (mut y, mut w) = (0.0, 0.0);
                for &l in &self.nodes[source].source_links {
                    let link = &self.links[l];
                    let v = link.value
                        * (self.nodes[link.target].layer as f64 - self.nodes[source].layer as f64);
                    y += self.source_top(source, link.target) * v;
                    w += v;
                }
                if w.partial_cmp(&0.0) != Some(Ordering::Greater) {
                    continue;
                }
                let dy = (y / w - self.nodes[source].y0) * alpha;
                self.nodes[source].y0 += dy;
                self.nodes[source].y1 += dy;
                self.reorder_node_links(source);
            }
            self.sort_column(column);
            self.resolve_collisions(column, beta);
        }
    }

    /// `column.sort(ascendingBreadth)`.
    fn sort_column(&self, column: &mut [usize]) {
        stable_sort(column, &|a, b| self.nodes[a].y0 - self.nodes[b].y0 < 0.0);
    }

    fn resolve_collisions(&mut self, column: &[usize], alpha: f64) {
        let i = column.len() >> 1;
        let subject = column[i];
        let (top, bottom) = (
            self.nodes[subject].y0 - self.py,
            self.nodes[subject].y1 + self.py,
        );
        self.bottom_to_top(column, top, i as isize - 1, alpha);
        self.top_to_bottom(column, bottom, i + 1, alpha);
        self.bottom_to_top(column, self.y1, column.len() as isize - 1, alpha);
        self.top_to_bottom(column, self.y0, 0, alpha);
    }

    fn top_to_bottom(&mut self, column: &[usize], mut y: f64, from: usize, alpha: f64) {
        for &i in &column[from.min(column.len())..] {
            let n = &mut self.nodes[i];
            let dy = (y - n.y0) * alpha;
            if dy > 1e-6 {
                n.y0 += dy;
                n.y1 += dy;
            }
            y = n.y1 + self.py;
        }
    }

    fn bottom_to_top(&mut self, column: &[usize], mut y: f64, from: isize, alpha: f64) {
        let mut k = from;
        while k >= 0 {
            let n = &mut self.nodes[column[k as usize]];
            let dy = (n.y1 - y) * alpha;
            if dy > 1e-6 {
                n.y0 -= dy;
                n.y1 -= dy;
            }
            y = n.y0 - self.py;
            k -= 1;
        }
    }

    fn compute_link_breadths(&mut self) {
        for i in 0..self.nodes.len() {
            let (mut y0, mut y1) = (self.nodes[i].y0, self.nodes[i].y0);
            for k in 0..self.nodes[i].source_links.len() {
                let l = &mut self.links[self.nodes[i].source_links[k]];
                l.y0 = y0 + l.width / 2.0;
                y0 += l.width;
            }
            for k in 0..self.nodes[i].target_links.len() {
                let l = &mut self.links[self.nodes[i].target_links[k]];
                l.y1 = y1 + l.width / 2.0;
                y1 += l.width;
            }
        }
    }
}

fn too_large() -> Diagnostic {
    error("NODE_LIMIT", "The sankey diagram is too large to lay out.")
}

/// Bounds: `[left, top, right, bottom]`, grown with JavaScript's `Math.min` and `Math.max`.
struct Bounds(Option<[f64; 4]>);

impl Bounds {
    fn add(&mut self, b: [f64; 4]) {
        self.0 = Some(match self.0 {
            None => b,
            Some(a) => [
                jsnum::min(a[0], b[0]),
                jsnum::min(a[1], b[1]),
                jsnum::max(a[2], b[2]),
                jsnum::max(a[3], b[3]),
            ],
        });
    }
}

/// Lays out `model` as v12 does. `family` is the font the labels are measured in.
///
/// # Errors
///
/// `SANKEY_CYCLE` when the links form a cycle, `SANKEY_LAYOUT` for a column without nodes,
/// and `SANKEY_VALUE` when the values make positions that are not finite (Mermaid 12 draws
/// `NaN`), all of which Mermaid 12 cannot draw either; `NODE_LIMIT` when the layout would take
/// too long.
pub fn layout_sankey(
    model: &SankeyModel,
    config: &SankeyConfig,
    measurer: &dyn Measurer,
    family: &str,
) -> Result<SankeyLayout, Diagnostic> {
    let pad = config.node_padding + if config.show_values { 15.0 } else { 0.0 };
    let mut s = Sankey {
        nodes: model
            .nodes
            .iter()
            .map(|_| N {
                value: 0.0,
                depth: 0,
                height: 0,
                layer: 0,
                x0: 0.0,
                x1: 0.0,
                y0: 0.0,
                y1: 0.0,
                source_links: Vec::new(),
                target_links: Vec::new(),
            })
            .collect(),
        links: model
            .links
            .iter()
            .map(|l| L {
                source: l.source,
                target: l.target,
                value: l.value,
                width: 0.0,
                y0: 0.0,
                y1: 0.0,
            })
            .collect(),
        x0: 0.0,
        x1: config.width,
        y0: 0.0,
        y1: config.height,
        dx: config.node_width,
        dy: pad,
        py: pad,
        align: config.node_alignment,
        work: std::cell::Cell::new(0),
    };
    for (i, l) in model.links.iter().enumerate() {
        s.nodes[l.source].source_links.push(i);
        s.nodes[l.target].target_links.push(i);
    }
    s.compute_node_values();
    let mut work = 0;
    s.levels(true, &mut work)?;
    s.levels(false, &mut work)?;
    s.work.set(work);
    let mut columns = s.compute_node_layers()?;
    let longest = columns.iter().map(Vec::len).max().unwrap_or(0);
    s.py = jsnum::min(s.dy, (s.y1 - s.y0) / (longest as f64 - 1.0));
    s.initialize_node_breadths(&columns);
    const ITERATIONS: usize = 6;
    for i in 0..ITERATIONS {
        let alpha = 0.99f64.powf(i as f64);
        let beta = jsnum::max(1.0 - alpha, (i as f64 + 1.0) / ITERATIONS as f64);
        s.relax_right_to_left(&mut columns, alpha, beta);
        if s.spend(0) {
            return Err(too_large());
        }
        s.relax_left_to_right(&mut columns, alpha, beta);
        if s.spend(0) {
            // The work stopped at the limit, so the positions are not v12's.
            return Err(too_large());
        }
    }
    s.compute_link_breadths();

    // `findCentralNodeLayer`.
    let mut max_value = 0.0;
    let mut central = 0;
    for n in &s.nodes {
        if n.value > max_value {
            max_value = n.value;
            central = n.layer;
        }
    }
    // d3's `scaleOrdinal(schemeTableau10)`, asked once per node (ids are unique) for the
    // nodes `nodeColors` does not colour: a colour each, in turn.
    let mut scheme = TABLEAU10.iter().cycle();
    let colors: Vec<String> = model
        .nodes
        .iter()
        .map(|id| match config.node_color(id) {
            Some(c) => c,
            None => (*scheme.next().expect("cycles")).to_owned(),
        })
        .collect();
    let width = config.width;
    let mut nodes = Vec::with_capacity(s.nodes.len());
    for (i, n) in s.nodes.iter().enumerate() {
        let (label_x, label_anchor) = match config.label_style {
            LabelStyle::Outlined if n.layer < central => (n.x0 - 6.0, "end"),
            LabelStyle::Outlined => (n.x1 + 6.0, "start"),
            LabelStyle::Legacy if n.x0 < width / 2.0 => (n.x1 + 6.0, "start"),
            LabelStyle::Legacy => (n.x0 - 6.0, "end"),
        };
        let id = &model.nodes[i];
        let label = if config.show_values {
            format!(
                "{id}\n{}{}{}",
                config.prefix,
                js(jsnum::round(n.value * 100.0) / 100.0),
                config.suffix
            )
        } else {
            id.clone()
        };
        nodes.push(NodeDraw {
            node: i,
            x0: n.x0,
            y0: n.y0,
            x1: n.x1,
            y1: n.y1,
            layer: n.layer,
            value: n.value,
            color: colors[i].clone(),
            label_x,
            label_y: (n.y1 + n.y0) / 2.0,
            label_anchor,
            label,
        });
    }
    let links: Vec<LinkDraw> = s
        .links
        .iter()
        .enumerate()
        .map(|(i, l)| LinkDraw {
            link: i,
            x0: s.nodes[l.source].x1,
            x1: s.nodes[l.target].x0,
            y0: l.y0,
            y1: l.y1,
            width: jsnum::max(1.0, l.width),
            source_color: colors[l.source].clone(),
            target_color: colors[l.target].clone(),
        })
        .collect();

    // The viewBox: the bounds of the nodes, the labels and the links.
    let label_dy = if config.show_values { "0" } else { "0.35" };
    let dy = if config.show_values { 0.0 } else { 0.35 };
    let font = Font {
        family: family.to_owned(),
        size: LABEL_SIZE,
        weight: 400,
    };
    let metrics = measurer.metrics(&font);
    let mut b = Bounds(None);
    for n in &nodes {
        b.add([n.x0, n.y0, n.x0 + (n.x1 - n.x0), n.y0 + (n.y1 - n.y0)]);
    }
    let copies = if config.label_style == LabelStyle::Outlined {
        2
    } else {
        1
    };
    for _ in 0..copies {
        for n in &nodes {
            let text = collapse(&n.label);
            if text.is_empty() {
                continue;
            }
            let w = measurer.width(&text, &font, Style::NONE);
            let left = match n.label_anchor {
                "end" => n.label_x - w,
                _ => n.label_x,
            };
            let base = n.label_y + dy * LABEL_SIZE;
            b.add([
                left,
                base - metrics.ascent,
                left + w,
                base + metrics.descent,
            ]);
        }
    }
    for l in &links {
        let m = (l.x0 + l.x1) / 2.0;
        let xs = [l.x0, m, m, l.x1];
        let ys = [l.y0, l.y0, l.y1, l.y1];
        let min = |v: &[f64]| v.iter().fold(f64::INFINITY, |a, &b| jsnum::min(a, b));
        let max = |v: &[f64]| v.iter().fold(f64::NEG_INFINITY, |a, &b| jsnum::max(a, b));
        b.add([min(&xs), min(&ys), max(&xs), max(&ys)]);
    }
    let [left, top, right, bottom] = b.0.unwrap_or([0.0; 4]);
    let view_box = [left, top, right - left, bottom - top];
    if view_box.iter().any(|v| !v.is_finite()) {
        return Err(error(
            "SANKEY_VALUE",
            "The values give positions that are not finite numbers (Mermaid 12 draws NaN).",
        ));
    }
    Ok(SankeyLayout {
        nodes,
        links,
        label_dy,
        view_box,
    })
}

/// White space runs as a browser draws them: one space.
pub fn collapse(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    for c in s.chars() {
        if matches!(c, ' ' | '\t' | '\n' | '\r') {
            if !space {
                out.push(' ');
            }
            space = true;
        } else {
            out.push(c);
            space = false;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse;
    use naiad_core::text::TableMeasurer;

    fn lay(src: &str, config: &SankeyConfig) -> Result<SankeyLayout, Diagnostic> {
        let (m, d) = parse(src, None);
        let m = m.unwrap_or_else(|| panic!("{d:?}"));
        layout_sankey(&m, config, &TableMeasurer, "arial")
    }

    #[test]
    fn sums_start_at_positive_zero() {
        // A column whose only node has no flow: `ky` must not become `-Infinity`.
        assert!(sum([0.0, f64::NAN].into_iter()).is_sign_positive());
        let src = "sankey-beta\nA,B,1\nC,B,1\nD,E,-1\nE,F,1\n";
        let c = SankeyConfig {
            node_alignment: crate::Alignment::Right,
            ..SankeyConfig::default()
        };
        assert!(lay(src, &c).is_ok());
    }

    #[test]
    fn lays_out_one_link() {
        let l = lay("sankey-beta\nA,B,1\n", &SankeyConfig::default()).unwrap();
        assert_eq!(
            (l.nodes[0].x0, l.nodes[0].y0, l.nodes[0].y1),
            (0.0, 0.0, 400.0)
        );
        assert_eq!(l.nodes[1].x0, 590.0);
        assert_eq!(l.links[0].path(), "M10,200C300,200,300,200,590,200");
        assert_eq!(l.nodes[0].label, "A\n1");
        assert_eq!(l.nodes[1].color, "#f28e2c");
    }

    #[test]
    fn cycles_fail() {
        for src in ["sankey-beta\nA,A,1\n", "sankey-beta\nA,B,1\nB,A,1\n"] {
            assert_eq!(
                lay(src, &SankeyConfig::default()).unwrap_err().code,
                "SANKEY_CYCLE"
            );
        }
        assert_eq!(
            lay("sankey-beta\nA,B,0\n", &SankeyConfig::default())
                .unwrap_err()
                .code,
            "SANKEY_VALUE"
        );
    }

    #[test]
    fn sorts_stably_with_nan() {
        let mut v = vec![0, 1, 2, 3];
        let keys = [1.0, f64::NAN, 0.0, 1.0];
        stable_sort(&mut v, &|a, b| keys[a] - keys[b] < 0.0);
        assert_eq!(v.len(), 4);
        assert_eq!(collapse("a\n \tb"), "a b");
    }
}
