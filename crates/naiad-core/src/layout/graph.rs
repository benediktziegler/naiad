// Ported from @mermaid-js/core 13.0.0-alpha.2, `src/layout/layered/index.ts`,
// `end-markers.ts` and `grid-obstacles.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `layered` layout engine for graph diagrams: checks the graph, builds the compound graph,
//! lays it out, and turns the result into a [`LayoutModel`], with self-loops, end labels and (in
//! grid mode) every edge end on a cell of its own.

use std::collections::{HashMap, HashSet};

use super::compound::{CEdge, CNode, cnode, compound_layout, inherit_crossed_directions};
use super::layered::{LayeredOptions, edge_on, floor_to};
use super::types::{
    Axis, Dir, EdgeRouting, EndMarker, LayoutEdge, LayoutGraph, LayoutGroup, LayoutModel,
    LayoutModelEdge, LayoutModelGroup, LayoutModelNode, LayoutSpacing, Point, RoutePoint, Side,
    Size, title_align, title_low,
};
use super::units::{EngineMetrics, PX_ENGINE};
use crate::jsnum::{cmp, hypot, round as js_round, sort_by};

/// The px profile's turn breakpoint: an across drawing turns only when the budget is under it.
pub const TURN_BREAKPOINT: f64 = PX_ENGINE.turn_breakpoint;
// Tight layouts (`available_width`): node and rank spacing and group padding are scaled by these.
const TIGHT_NODE: f64 = 0.5;
const TIGHT_RANK: f64 = 0.75;
const TIGHT_PAD: f64 = 0.6;

/// A graph the engine cannot lay out.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{}{message}", if code.is_none() { "layout: " } else { "" })]
pub struct LayoutError {
    /// What went wrong.
    pub message: String,
    /// The diagnostic code when the author's source or options are at fault (upstream's
    /// `SEMANTIC` errors, such as `GRID_ROUTE_NOT_FOUND`).
    pub code: Option<&'static str>,
}

impl LayoutError {
    /// A malformed graph.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            code: None,
        }
    }

    /// An error in what the author asked for.
    pub fn semantic(code: &'static str, message: String) -> Self {
        Self {
            message,
            code: Some(code),
        }
    }

    /// The error as a diagnostic: its own code, or `LAYOUT_FAILED`.
    pub fn into_diagnostic(self) -> crate::Diagnostic {
        crate::Diagnostic::error(
            self.code.unwrap_or("LAYOUT_FAILED"),
            self.message,
            crate::Range::default(),
        )
    }

    /// The render's error, `diagnostics` being what the render has found so far: what the
    /// author can mend is a parse error, any other failure an internal one.
    pub fn into_error(self, mut diagnostics: Vec<crate::Diagnostic>) -> crate::Error {
        if self.code.is_none() {
            return crate::Error::Internal {
                message: self.to_string(),
            };
        }
        diagnostics.push(self.into_diagnostic());
        crate::Error::Parse { diagnostics }
    }
}

/// v12's spacing defaults: node, rank and edge spacing, and diagram padding.
pub const V12_SPACING: (f64, f64, f64, f64) = (50.0, 50.0, 20.0, 8.0);

/// Lays out a graph (upstream's `layered` engine).
pub fn layout(graph: &LayoutGraph) -> Result<LayoutModel, LayoutError> {
    check(graph)?;
    let mm = graph.metrics.unwrap_or(PX_ENGINE);
    let available = graph.available_width;
    let across = tighten(graph, graph.direction);
    let fits = |w: f64| available.is_none_or(|a| a.is_nan() || a <= 0.0 || w <= a);
    if fits(across.width) {
        return Ok(across);
    }
    let available = available.unwrap_or(0.0);
    if !graph.direction.runs_across() || available >= mm.turn_breakpoint {
        return Ok(across);
    }
    let turned = match graph.turned_spacing {
        Some(spacing) => LayoutGraph {
            spacing,
            ..graph.clone()
        },
        None => graph.clone(),
    };
    let down = tighten(&turned, Dir::TB);
    Ok(if down.width < across.width {
        down
    } else {
        across
    })
}

// Lays out with room to spare, and tightly instead when that does not fit and tight is narrower.
fn tighten(graph: &LayoutGraph, dir: Dir) -> LayoutModel {
    let loose = grown(graph, dir, false);
    match graph.available_width {
        Some(a) if a > 0.0 && loose.width > a => {
            let tight = grown(graph, dir, true);
            if tight.width < loose.width {
                tight
            } else {
                loose
            }
        }
        _ => loose,
    }
}

/// Fails unless `value` is a finite number of at least 0, naming it with `what` (formatted
/// only on failure).
pub(super) fn finite(value: f64, what: std::fmt::Arguments<'_>) -> Result<(), LayoutError> {
    if !value.is_finite() || value < 0.0 {
        return Err(LayoutError::new(format!(
            "{what} must be a finite number >= 0, got {}",
            crate::jsnum::to_string(value)
        )));
    }
    Ok(())
}

fn check(graph: &LayoutGraph) -> Result<(), LayoutError> {
    let mut ids = HashSet::new();
    let mut add = |id: &str, what: &str| {
        if !ids.insert(id.to_owned()) {
            return Err(LayoutError::new(format!("duplicate {what} id '{id}'")));
        }
        Ok(())
    };
    for n in &graph.nodes {
        add(&n.id, "node")?;
        finite(n.width, format_args!("width of node '{}'", n.id))?;
        finite(n.height, format_args!("height of node '{}'", n.id))?;
        if let Some(span) = n.span {
            finite(span, format_args!("span of node '{}'", n.id))?;
        }
        if let Some(anchor) = n.anchor_y {
            finite(anchor, format_args!("anchorY of node '{}'", n.id))?;
            if anchor > n.height {
                return Err(LayoutError::new(format!(
                    "anchorY of node '{}' lies below its box",
                    n.id
                )));
            }
        }
    }
    for g in &graph.groups {
        add(&g.id, "group")?;
        let p = g.padding;
        for v in [p.top, p.right, p.bottom, p.left] {
            finite(v, format_args!("padding of group '{}'", g.id))?;
        }
        if let Some(t) = g.title {
            finite(t.width, format_args!("title width of group '{}'", g.id))?;
            finite(t.height, format_args!("title height of group '{}'", g.id))?;
        }
    }
    let mut edges = HashSet::new();
    for e in &graph.edges {
        if !edges.insert(e.id.as_str()) {
            return Err(LayoutError::new(format!("duplicate edge id '{}'", e.id)));
        }
        if !ids.contains(&e.source) {
            return Err(LayoutError::new(format!(
                "edge '{}' has unknown source '{}'",
                e.id, e.source
            )));
        }
        if !ids.contains(&e.target) {
            return Err(LayoutError::new(format!(
                "edge '{}' has unknown target '{}'",
                e.id, e.target
            )));
        }
        finite(e.min_len, format_args!("minLen of edge '{}'", e.id))?;
        if let Some(l) = e.label {
            finite(l.width, format_args!("label width of edge '{}'", e.id))?;
            finite(l.height, format_args!("label height of edge '{}'", e.id))?;
        }
    }
    let LayoutSpacing { node, rank, edge } = graph.spacing;
    finite(node, format_args!("spacing.node"))?;
    finite(rank, format_args!("spacing.rank"))?;
    finite(edge, format_args!("spacing.edge"))?;
    if let Some(p) = graph.diagram_padding {
        finite(p, format_args!("diagramPadding"))?;
    }
    if let Some(h) = graph.head_room {
        finite(h, format_args!("headRoom"))?;
    }
    // Only character cells: box sizes are whole cells, so a coarser quantum cannot hold them.
    if let Some(g) = graph.grid
        && g != 1.0
    {
        return Err(LayoutError::new(format!(
            "grid must be 1 (character cells), got {}",
            crate::jsnum::to_string(g)
        )));
    }
    Ok(())
}

fn grid_of(graph: &LayoutGraph) -> f64 {
    match graph.grid {
        Some(g) if g > 0.0 => g,
        _ => 0.0,
    }
}

// The room `k` edge ends take along one side on the grid: a cell each, `port_pitch` apart, and
// clear of both corners.
fn side_room(k: usize, pitch: f64, grid: f64) -> f64 {
    (k as f64 - 1.0) * pitch + 3.0 * grid
}

#[derive(Default, Clone, Copy)]
struct SideCount {
    top: usize,
    right: usize,
    bottom: usize,
    left: usize,
}

impl SideCount {
    fn add(&mut self, side: Side, n: usize) {
        match side {
            Side::Top => self.top += n,
            Side::Right => self.right += n,
            Side::Bottom => self.bottom += n,
            Side::Left => self.left += n,
        }
    }
}

// In grid mode every edge end gets a cell of its own on its side. A side with more ends than it
// has room for grows, and the layout runs again with the grown boxes.
fn grown(graph: &LayoutGraph, dir: Dir, tight: bool) -> LayoutModel {
    let grid = grid_of(graph);
    let mut model = run(graph, dir, tight, None);
    if grid == 0.0 {
        return end_labels(graph, super::ports::clear_titles(graph, model), grid);
    }
    let mm = graph.metrics.unwrap_or(PX_ENGINE);
    let pitch = grid.max(edge_on(mm.port_pitch, grid));
    let mut current = graph.clone();
    for _pass in 0..3 {
        let crowded = place_titles(&current, &mut model, grid);
        let mut count: HashMap<String, SideCount> = HashMap::new();
        for (k, e) in current.edges.iter().enumerate() {
            let placed = &model.edges[k];
            count
                .entry(e.source.clone())
                .or_default()
                .add(placed.ports.0, 1);
            count
                .entry(e.target.clone())
                .or_default()
                .add(placed.ports.1, 1);
        }
        // Edges that cross a group's border take a cell of that side too.
        for g in &model.groups {
            let c = crossings(g, &model, grid);
            let entry = count.entry(g.id.clone()).or_default();
            for side in [Side::Top, Side::Right, Side::Bottom, Side::Left] {
                let n = match side {
                    Side::Top => c.top,
                    Side::Right => c.right,
                    Side::Bottom => c.bottom,
                    Side::Left => c.left,
                };
                entry.add(side, n);
            }
        }
        // The size each side of `id` needs for its ends, at least `width` × `height`.
        let need = |id: &str, width: f64, height: f64| match count.get(id) {
            None => (width, height),
            Some(c) => {
                let across = c.top.max(c.bottom);
                let along = c.left.max(c.right);
                (
                    if across > 0 {
                        width.max(side_room(across, pitch, grid))
                    } else {
                        width
                    },
                    if along > 0 {
                        height.max(side_room(along, pitch, grid))
                    } else {
                        height
                    },
                )
            }
        };
        let mut grew = false;
        let mut nodes = current.nodes.clone();
        for n in nodes.iter_mut() {
            let (width, height) = need(&n.id, n.width, n.height);
            if width != n.width || height != n.height {
                n.width = width;
                n.height = height;
                grew = true;
            }
        }
        // A group grows by padding: sideways evenly, downwards at the bottom so the title stays on
        // the top border.
        let mut groups = current.groups.clone();
        for (j, g) in groups.iter_mut().enumerate() {
            let placed = &model.groups[j];
            let (width, height) = need(&g.id, placed.width, placed.height);
            let dx = ((width - placed.width) / 2.0)
                .ceil()
                .max(crowded.get(&g.id).copied().unwrap_or(0.0));
            let dy = height - placed.height;
            if dx == 0.0 && dy == 0.0 {
                continue;
            }
            g.padding.right += dx;
            g.padding.bottom += dy;
            g.padding.left += dx;
            grew = true;
        }
        if !grew {
            break;
        }
        current = LayoutGraph {
            nodes,
            groups,
            ..current
        };
        model = run(&current, dir, tight, None);
    }
    place_titles(&current, &mut model, grid);
    end_labels(&current, model, grid)
}

#[derive(Debug, Clone)]
struct TopEnd {
    edge: usize,
    target: bool,
    x: f64,
    jog: bool,
}

// On the grid a group's title sits on its top border row, and no edge may end or cross there
// under it. Each title moves along the border to the nearest run of cells no route touches; failing
// that, the group's own edges that end above its top border step aside. Returns the groups whose
// titles still found none, each with the cells it should grow by on both sides.
fn place_titles(graph: &LayoutGraph, model: &mut LayoutModel, grid: f64) -> HashMap<String, f64> {
    let mut crowded = HashMap::new();
    for (j, g) in graph.groups.iter().enumerate() {
        let width = g.title.map_or(0.0, |t| t.width);
        if width <= 0.0 {
            continue;
        }
        let placed = model.groups[j].clone();
        let left = placed.x - placed.width / 2.0 + grid / 2.0;
        let right = left + placed.width - grid;
        let row = placed.y - placed.height / 2.0 + grid / 2.0;
        // Cells of the border row routes run through.
        let mut crossed: Vec<f64> = Vec::new();
        let mut crossed_set: HashSet<u64> = HashSet::new();
        let mut cross = |x: f64, crossed: &mut Vec<f64>| {
            if crossed_set.insert((x + 0.0).to_bits()) {
                crossed.push(x);
            }
        };
        for e in &model.edges {
            let p = &e.points;
            for i in 0..p.len() {
                let a = p[i.saturating_sub(1)];
                let b = p[i];
                if a.y.min(b.y) > row || a.y.max(b.y) < row {
                    continue;
                }
                let mut x = a.x.min(b.x);
                while x <= a.x.max(b.x) {
                    cross(x, &mut crossed);
                    x += grid;
                }
            }
        }
        let has = |cells: &[f64], x: f64| cells.contains(&x);
        // The group's own edges off its top side end on the row above.
        let ends = top_ends(graph, model, &g.id, row - grid);
        let mut used = crossed.clone();
        used.extend(ends.iter().map(|e| e.x));
        let middle = js_round(placed.title.x - width / 2.0 + grid / 2.0);
        let clear = |lo: f64, cells: &[f64]| {
            let mut x = lo - grid;
            while x <= lo + width {
                if has(cells, x) {
                    return false;
                }
                x += grid;
            }
            true
        };
        let mut runs = Vec::new();
        let mut lo = left + grid;
        while lo + width - grid <= right - grid {
            runs.push(lo);
            lo += grid;
        }
        sort_by(&mut runs, |&a, &b| {
            cmp((a - middle).abs() - (b - middle).abs()).then(cmp(a - b))
        });
        let mut best = runs.iter().copied().find(|&lo| clear(lo, &used));
        if best.is_none() {
            // Ends under the title move to the nearest cell of the row above outside its band.
            for &lo in &runs {
                if !clear(lo, &crossed) {
                    continue;
                }
                let in_band = |x: f64| x >= lo - grid && x <= lo + width;
                let Some(moves) =
                    step_aside(&ends, &crossed, &in_band, left + grid, right - grid, grid)
                else {
                    continue;
                };
                for (end, x) in moves {
                    move_end(model, &end, x);
                }
                best = Some(lo);
                break;
            }
        }
        let Some(best) = best else {
            if !clear(middle, &used) {
                let inner: Vec<f64> = crossed
                    .iter()
                    .copied()
                    .filter(|&x| x > left && x < right)
                    .collect();
                if inner.is_empty() {
                    // Only the group's own ends: room for the title, its blank cells and each end.
                    let room = right - left - grid;
                    let need = width + 2.0 * grid + ends.len() as f64 * grid;
                    crowded.insert(g.id.clone(), grid.max(((need - room) / 2.0).ceil()));
                } else {
                    let first = inner.iter().copied().fold(f64::INFINITY, f64::min);
                    let last = inner.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                    // Free cells between the corner's gap and the first crossing, on either side.
                    let room = (first - (left + grid)).max(right - grid - last).max(0.0) - grid;
                    crowded.insert(g.id.clone(), grid.max((width - room).ceil()));
                }
            }
            continue;
        };
        model.groups[j].title.x = best + width / 2.0 - grid / 2.0;
    }
    crowded
}

// The ends of a group's own edges that sit on `row`, above its top border.
fn top_ends(graph: &LayoutGraph, model: &LayoutModel, id: &str, row: f64) -> Vec<TopEnd> {
    let mut out = Vec::new();
    for (k, e) in graph.edges.iter().enumerate() {
        let placed = &model.edges[k];
        let p = &placed.points;
        let jog = |a: &RoutePoint, b: Option<&RoutePoint>| {
            b.is_some_and(|b| a.x == b.x && (b.y - a.y).abs() >= 2.0)
        };
        let Some(first) = p.first() else { continue };
        let last = p.last().expect("nonempty");
        if e.source == id && placed.ports.0 == Side::Top && first.y == row {
            out.push(TopEnd {
                edge: k,
                target: false,
                x: first.x,
                jog: jog(first, p.get(1)),
            });
        }
        if e.target == id && placed.ports.1 == Side::Top && last.y == row {
            out.push(TopEnd {
                edge: k,
                target: true,
                x: last.x,
                jog: jog(last, p.len().checked_sub(2).map(|i| &p[i])),
            });
        }
    }
    out
}

// New cells for the ends under a title band: the nearest free cell of the row each, off the
// corners and the band; only ends whose last stretch runs straight for two cells or more can jog.
fn step_aside(
    ends: &[TopEnd],
    crossed: &[f64],
    in_band: &dyn Fn(f64) -> bool,
    min: f64,
    max: f64,
    grid: f64,
) -> Option<Vec<(TopEnd, f64)>> {
    let mut taken: Vec<f64> = crossed.to_vec();
    taken.extend(ends.iter().filter(|e| !in_band(e.x)).map(|e| e.x));
    let mut moves = Vec::new();
    for end in ends {
        if !in_band(end.x) {
            continue;
        }
        if !end.jog {
            return None;
        }
        let mut to = None;
        let mut d = grid;
        while to.is_none() && (end.x - d >= min || end.x + d <= max) {
            for x in [end.x - d, end.x + d] {
                if to.is_none() && x >= min && x <= max && !in_band(x) && !taken.contains(&x) {
                    to = Some(x);
                }
            }
            d += grid;
        }
        let to = to?;
        taken.push(to);
        moves.push((end.clone(), to));
    }
    Some(moves)
}

// Moves one end along its row to `x`, with a jog in the cell before it.
fn move_end(model: &mut LayoutModel, end: &TopEnd, x: f64) {
    let placed = &mut model.edges[end.edge];
    let mut p = placed.points.clone();
    if end.target {
        p.reverse();
    }
    let a = p[0];
    let b = p[1];
    let y = a.y + sign(b.y - a.y);
    let mut points = vec![
        RoutePoint { x, ..a },
        RoutePoint {
            x,
            y,
            axis: Axis::V,
        },
        RoutePoint {
            x: a.x,
            y,
            axis: Axis::H,
        },
    ];
    points.extend_from_slice(&p[1..]);
    if end.target {
        points.reverse();
    }
    placed.points = points;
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

// How many route segments cross each side of a group's border (grid mode, in cells).
fn crossings(g: &LayoutModelGroup, model: &LayoutModel, grid: f64) -> SideCount {
    let left = g.x - g.width / 2.0 + grid / 2.0;
    let top = g.y - g.height / 2.0 + grid / 2.0;
    let right = left + g.width - grid;
    let bottom = top + g.height - grid;
    let mut out = SideCount::default();
    let across = |v: f64, lo: f64, hi: f64| (lo < v && v < hi) || (hi < v && v < lo);
    for e in &model.edges {
        let p = &e.points;
        for i in 1..p.len() {
            let (a, b) = (p[i - 1], p[i]);
            if a.x == b.x && a.x > left && a.x < right {
                if across(top, a.y, b.y) {
                    out.top += 1;
                }
                if across(bottom, a.y, b.y) {
                    out.bottom += 1;
                }
            } else if a.y == b.y && a.y > top && a.y < bottom {
                if across(left, a.x, b.x) {
                    out.left += 1;
                }
                if across(right, a.x, b.x) {
                    out.right += 1;
                }
            }
        }
    }
    out
}

// Whether `inner` sits somewhere inside the group `outer`.
fn nested_in(cnodes: &[CNode], inner: usize, outer: usize) -> bool {
    let mut seen = HashSet::new();
    let mut p = cnodes[inner].parent;
    while p >= 0 && !seen.contains(&p) {
        if p as usize == outer {
            return true;
        }
        seen.insert(p);
        p = cnodes[p as usize].parent;
    }
    false
}

// On the grid, a group with an edge to one of its own members gets a row more at the top.
fn room_for_members(cnodes: &mut [CNode], ends: &[(usize, usize)], grid: f64) {
    let mut done = HashSet::new();
    for &(a, b) in ends {
        for (g, m) in [(a, b), (b, a)] {
            if !cnodes[g].is_group || done.contains(&g) || !nested_in(cnodes, m, g) {
                continue;
            }
            cnodes[g].pad_top += grid;
            done.insert(g);
        }
    }
}

// A self-loop sits beside its node, across the flow; the room laid out for the node grows to
// hold it. `round` keeps the box's own size and puts the room round it (`loop_w/h`), on both
// sides: groups always (a composite state's loop among them), so the loop stays inside their
// parent, and every node on the grid, so ports and edges from its group see the box itself. Any
// other node grows on the side `self_loop` draws the loop on, the far one when `far` (D692), and
// the middle of its room moves that way (`bias_x/y`).
fn reserve_loop(
    c: &mut CNode,
    below: bool,
    label: f64,
    round: bool,
    far: bool,
    mm: &EngineMetrics,
) {
    let room = mm.loop_
        + if label > 0.0 {
            label + mm.loop_gap
        } else {
            0.0
        };
    let shift = (if far { -room } else { room }) / 2.0;
    if below && round {
        c.loop_h += 2.0 * room;
    } else if round {
        c.loop_w += 2.0 * room;
    } else if below {
        c.h += room;
        c.bias_y += shift;
    } else {
        c.w += room;
        c.bias_x += shift;
    }
}

// A length scaled for a tight layout; on the grid it stays a whole multiple of it.
fn scale_on(v: f64, scale: f64, grid: f64) -> f64 {
    if grid != 0.0 && scale != 1.0 {
        grid.max(edge_on(v * scale, grid))
    } else {
        v * scale
    }
}

// A group's title (`title_position`): `bottom-…` puts it and its room below the content,
// `…-left` and `…-right` at that side. Sets the group's padding above and below (already
// scaled) with the title's height and the frame's `cell`, and returns the padding the title
// sits in.
fn title_band(g: &LayoutGroup, c: &mut CNode, pad_top: f64, pad_bottom: f64, cell: f64) -> f64 {
    let title_h = g.title.map_or(0.0, |t| t.height);
    c.title_low = title_low(g);
    c.title_side = title_align(g);
    c.pad_top = pad_top + (if c.title_low { 0.0 } else { title_h }) + cell;
    c.pad_bottom = pad_bottom + (if c.title_low { title_h } else { 0.0 }) + cell;
    if c.title_low { pad_bottom } else { pad_top }
}

// `again`: the sides of the facing ports (D794) when a layout put one on the wrong side, and how
// many more times the graph may be laid out again for that (D841, 4 at first). Off the grid, edge
// ports widen the nodes they are held past, and the drawing grows for routes past its margin.
fn run(
    graph: &LayoutGraph,
    root_dir: Dir,
    tight: bool,
    again: Option<(Vec<(usize, Side)>, u32)>,
) -> LayoutModel {
    let mm = graph.metrics.unwrap_or(PX_ENGINE);
    let grid = grid_of(graph);
    let scaled = |v: f64, scale: f64| scale_on(v, scale, grid);
    let pad_scale = if tight { TIGHT_PAD } else { 1.0 };
    let node_count = graph.nodes.len();
    let mut index: HashMap<&str, usize> = HashMap::new();
    let mut cnodes = Vec::new();
    for (i, n) in graph.nodes.iter().enumerate() {
        index.insert(&n.id, i);
        let mut c = cnode(n.width, n.height, -1);
        c.seq = i as f64;
        cnodes.push(c);
    }
    // Pele places the title in the top padding: half of `padding.top` above it, half below. A
    // title at the bottom sits in the bottom padding the same way.
    let mut bands = Vec::new();
    for (j, g) in graph.groups.iter().enumerate() {
        index.insert(&g.id, node_count + j);
        let mut c = cnode(0.0, 0.0, -1);
        c.is_group = true;
        c.dir = g.direction;
        // On the grid the frame takes a cell of its own, and the padding is blank cells inside it.
        c.pad_x = scaled(g.padding.left.max(g.padding.right), pad_scale) + grid;
        let pad_bottom = scaled(g.padding.bottom, pad_scale);
        bands.push(title_band(
            g,
            &mut c,
            scaled(g.padding.top, pad_scale),
            pad_bottom,
            grid,
        ));
        c.min_w = g.title.map_or(0.0, |t| t.width) + 2.0 * c.pad_x;
        c.seq = (node_count + j) as f64;
        c.span = f64::INFINITY;
        cnodes.push(c);
    }
    let parent_of = |id: &Option<String>| -> i32 {
        match id.as_deref().and_then(|id| index.get(id)) {
            Some(&p) if p >= node_count => p as i32,
            _ => -1,
        }
    };
    for (i, n) in graph.nodes.iter().enumerate() {
        cnodes[i].parent = parent_of(&n.parent);
    }
    for (j, g) in graph.groups.iter().enumerate() {
        cnodes[node_count + j].parent = parent_of(&g.parent);
    }
    let ends: Vec<(usize, usize)> = graph
        .edges
        .iter()
        .map(|e| (index[e.source.as_str()], index[e.target.as_str()]))
        .collect();
    if grid != 0.0 {
        room_for_members(&mut cnodes, &ends, grid);
    }
    inherit_crossed_directions(&mut cnodes, &ends);
    // The direction of the nearest group around each node that names one.
    let dirs: Vec<Dir> = (0..cnodes.len())
        .map(|i| {
            let mut dir = None;
            let mut seen = HashSet::new();
            let mut p = cnodes[i].parent;
            while p >= 0 && dir.is_none() && !seen.contains(&p) {
                seen.insert(p);
                dir = cnodes[p as usize].dir;
                p = cnodes[p as usize].parent;
            }
            dir.unwrap_or(root_dir)
        })
        .collect();
    let sideways = |_: &[CNode], i: usize| dirs[i].runs_across();
    // A node grows for the ports held past it.
    let plans = if grid != 0.0 {
        None
    } else {
        let mut widen = |i: usize, room: f64| {
            let (c, n) = (&mut cnodes[i], &graph.nodes[i]);
            if dirs[i].runs_across() {
                c.h = crate::jsnum::max(c.h, n.height + 2.0 * room);
            } else {
                c.w = crate::jsnum::max(c.w, n.width + 2.0 * room);
            }
        };
        super::ports::plan_ports(
            graph,
            &ends,
            &dirs,
            &mm,
            &mut widen,
            again.as_ref().map(|(sides, _)| &sides[..]),
        )
    };
    for (i, n) in graph.nodes.iter().enumerate() {
        let across = if sideways(&cnodes, i) {
            n.height
        } else {
            n.width
        };
        cnodes[i].span = n.span.unwrap_or_else(|| 0f64.max(across - 2.0 * mm.corner));
    }
    // A self-loop sits beside its node, across the flow; the box laid out grows to hold it.
    let mut loop_side = vec![0u8; cnodes.len()];
    let mut loop_count = vec![0usize; cnodes.len()];
    let mut loops_seen = vec![0usize; cnodes.len()];
    // How far out the loops already placed on each side of a node reach (#768).
    let mut loop_used = vec![0.0f64; 2 * cnodes.len()];
    let mut cedges: Vec<CEdge> = Vec::with_capacity(graph.edges.len());
    for (k, e) in graph.edges.iter().enumerate() {
        let (src, dst) = ends[k];
        let label_w = e.label.map_or(0.0, |l| l.width);
        let label_h = e.label.map_or(0.0, |l| l.height);
        // An end label next to a middle label keeps `end_label_along` from it too (D607).
        let gap = if e.label.is_some() {
            mm.end_label_along
        } else {
            0.0
        };
        if src == dst {
            loop_count[src] += 1;
            let below = sideways(&cnodes, src);
            // `self_loop` puts every other loop on the far side (D618).
            let far = loop_count[src] & 1 == 0;
            reserve_loop(
                &mut cnodes[src],
                below,
                if below { label_h } else { label_w },
                src >= node_count || grid > 0.0,
                far,
                &mm,
            );
            loop_side[src] = if below { 2 } else { 1 };
        }
        let plan = plans.as_ref().map(|plans| plans[k]);
        cedges.push(CEdge {
            src,
            dst,
            minlen: 1f64.max(js_round(e.min_len)),
            label_w,
            label_h,
            start: e.start_label.map(|l| (l, before(graph, e, false) + gap)),
            end: e.end_label.map(|l| (l, before(graph, e, true) + gap)),
            heads: e
                .heads
                .map_or(1, |h| u8::from(h.target) | (2 * u8::from(h.source))),
            src_dx: plan.and_then(|p| p[0]).map(|p| p.dx),
            dst_dx: plan.and_then(|p| p[1]).map(|p| p.dx),
            route: Vec::new(),
            label_x: 0.0,
            label_y: 0.0,
        });
    }
    let routing = graph.routing.unwrap_or_default();
    let opt = LayeredOptions {
        node_sep: scaled(graph.spacing.node, if tight { TIGHT_NODE } else { 1.0 }),
        edge_sep: graph.spacing.edge,
        rank_sep: scaled(graph.spacing.rank, if tight { TIGHT_RANK } else { 1.0 }),
        port_sep: mm.port_sep,
        // On the grid every edge runs at right angles on tracks, whatever routing asks.
        tracks: routing == EdgeRouting::Stepped || grid > 0.0,
        straight: routing == EdgeRouting::Straight && grid == 0.0,
        apart: false,
        head_room: Some(graph.head_room.unwrap_or(0.0)),
        groups: None,
        order_only: false,
        metrics: Some(mm),
        grid: (grid != 0.0).then_some(grid),
    };
    let total = compound_layout(&mut cnodes, &mut cedges, root_dir, &opt);
    let margin = if grid != 0.0 {
        graph.diagram_padding.unwrap_or(0.0).ceil()
    } else {
        graph.diagram_padding.unwrap_or(0.0)
    };
    // On the grid, a coordinate is a cell index.
    let pad = margin - grid / 2.0;
    let nodes: Vec<LayoutModelNode> = graph
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| LayoutModelNode {
            id: n.id.clone(),
            x: cnodes[i].x + pad,
            y: cnodes[i].y + pad,
            width: n.width,
            height: n.height,
        })
        .collect();
    // The groups as laid out. The title sits midway down the padding of its side (`bands`), in
    // the middle or `pad_x` in from the side it is at.
    let groups: Vec<LayoutModelGroup> = graph
        .groups
        .iter()
        .enumerate()
        .map(|(j, g)| {
            let c = &cnodes[node_count + j];
            let x = c.x + pad;
            let y = c.y + pad;
            let (width, height) = g.title.map_or((0.0, 0.0), |t| (t.width, t.height));
            let title = Point {
                x: x + c.title_side * (c.w / 2.0 - c.pad_x - width / 2.0),
                y: y + (if c.title_low { 1.0 } else { -1.0 })
                    * (c.h / 2.0 - bands[j] / 2.0 - height / 2.0),
            };
            LayoutModelGroup {
                id: g.id.clone(),
                x,
                y,
                width: c.w,
                height: c.h,
                title,
            }
        })
        .collect();
    let bx = |i: usize| {
        let c = &cnodes[i];
        let (width, height) = if i < node_count {
            (graph.nodes[i].width, graph.nodes[i].height)
        } else {
            (c.w, c.h)
        };
        Rect {
            x: c.x + pad,
            y: c.y + pad,
            width,
            height,
        }
    };
    let mut edges = Vec::with_capacity(graph.edges.len());
    for (k, e) in graph.edges.iter().enumerate() {
        let ce = &cedges[k];
        let (src, dst) = ends[k];
        if src == dst {
            let nth = loops_seen[src];
            loops_seen[src] += 1;
            let below = loop_side[src] == 2;
            let mut model = if grid != 0.0 {
                grid_loop(bx(src), below, e.label, &mm, grid, nth, loop_count[src])
            } else {
                self_loop(
                    bx(src),
                    below,
                    e.label,
                    &mm,
                    nth,
                    &mut loop_used[2 * src..2 * src + 2],
                )
            };
            model.id = e.id.clone();
            edges.push(model);
            continue;
        }
        let mut points = Vec::new();
        let mut p = 0;
        while p + 2 < ce.route.len() {
            points.push(RoutePoint {
                x: ce.route[p] + pad,
                y: ce.route[p + 1] + pad,
                axis: if ce.route[p + 2] == 1.0 {
                    Axis::H
                } else {
                    Axis::V
                },
            });
            p += 3;
        }
        // On the grid an edge between a group and its own member runs down from the group's top
        // border into the member's top.
        let own = grid > 0.0 && (nested_in(&cnodes, src, dst) || nested_in(&cnodes, dst, src));
        let source = if own {
            Side::Top
        } else {
            side_of(bx(src), points.first(), flow_end(root_dir))
        };
        let target = if own {
            Side::Top
        } else {
            side_of(bx(dst), points.last(), flow_start(root_dir))
        };
        let label = (ce.label_w > 0.0 || ce.label_h > 0.0).then_some(Point {
            x: ce.label_x + pad,
            y: ce.label_y + pad,
        });
        let mut model = LayoutModelEdge {
            curve: None,
            radius: None,
            id: e.id.clone(),
            points: if grid != 0.0 {
                onto_cells(points, source, target, grid)
            } else {
                points
            },
            label,
            start_label: None,
            end_label: None,
            ports: (source, target),
        };
        if let Some(plan) = plans.as_ref().map(|plans| &plans[k])
            && (plan[0].is_some() || plan[1].is_some())
        {
            let rect = |r: Rect| super::ports::Rect {
                x: r.x,
                y: r.y,
                width: r.width,
                height: r.height,
            };
            super::ports::port_ends(&mut model, plan, [rect(bx(src)), rect(bx(dst))], &mm);
        }
        edges.push(model);
    }
    let mut laid = LayoutModel {
        warnings: Vec::new(),
        width: total.0 + 2.0 * margin,
        height: total.1 + 2.0 * margin,
        nodes,
        edges,
        groups,
        direction: root_dir,
    };
    if let Some(plans) = &plans {
        let tries = again.as_ref().map_or(4, |(_, tries)| *tries);
        let boxes = |i: usize| {
            let r = bx(i);
            super::ports::Rect {
                x: r.x,
                y: r.y,
                width: r.width,
                height: r.height,
            }
        };
        if tries > 0
            && let Some(sides) = super::ports::misfits(graph, plans, &ends, &dirs, &boxes)
        {
            return run(graph, root_dir, tight, Some((sides, tries - 1)));
        }
        let drawn = super::ports::route_points(&laid);
        super::ports::grow(&mut laid, &drawn, margin);
    }
    // Named sides are not read here: `honour_sides` draws them on the model, called by the
    // diagram that names them, and places the end labels again (D718).
    laid
}

#[derive(Debug, Clone, Copy)]
struct Rect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[derive(Debug, Clone, Copy)]
struct Bounds {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

// The axis a side faces along (true: x), and which way is out of the box.
fn outward(side: Side) -> (bool, f64) {
    match side {
        Side::Top => (false, -1.0),
        Side::Bottom => (false, 1.0),
        Side::Left => (true, -1.0),
        Side::Right => (true, 1.0),
    }
}

// The box a marker at the end `points[0]` is drawn in: out along the first leg (its own direction
// on straight routes, else straight out of the end's side), `marker.width` across.
fn marker_rect(points: &[RoutePoint], side: Side, marker: EndMarker, straight: bool) -> Bounds {
    let a = points[0];
    let b = points.get(1).copied().unwrap_or(a);
    let len = hypot(b.x - a.x, b.y - a.y);
    let (x_axis, sign) = outward(side);
    let (sx, sy) = if x_axis { (sign, 0.0) } else { (0.0, sign) };
    let along = straight && len > 0.0;
    let dx = if along { (b.x - a.x) / len } else { sx };
    let dy = if along { (b.y - a.y) / len } else { sy };
    let h = marker.width / 2.0;
    let r = marker.length;
    let xs = [
        a.x - dy * h,
        a.x + dy * h,
        a.x + dx * r - dy * h,
        a.x + dx * r + dy * h,
    ];
    let ys = [
        a.y + dx * h,
        a.y - dx * h,
        a.y + dy * r + dx * h,
        a.y + dy * r - dx * h,
    ];
    Bounds {
        x0: xs.iter().copied().fold(f64::INFINITY, f64::min),
        y0: ys.iter().copied().fold(f64::INFINITY, f64::min),
        x1: xs.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        y1: ys.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    }
}

struct Obstacles {
    ends: Vec<Bounds>,
    rows: Vec<Bounds>,
    columns: Vec<Bounds>,
}

fn grid_obstacles(model: &LayoutModel, grid: f64) -> Obstacles {
    let mut out = Obstacles {
        ends: Vec::new(),
        rows: Vec::new(),
        columns: Vec::new(),
    };
    if grid == 0.0 {
        return out;
    }
    let h = grid / 2.0;
    for e in &model.edges {
        for p in [e.points.first(), e.points.last()].into_iter().flatten() {
            out.ends.push(Bounds {
                x0: p.x - h,
                y0: p.y - h,
                x1: p.x + h,
                y1: p.y + h,
            });
        }
    }
    for g in &model.groups {
        let x0 = g.x - g.width / 2.0;
        let y0 = g.y - g.height / 2.0;
        let x1 = x0 + g.width;
        let y1 = y0 + g.height;
        out.rows.push(Bounds {
            x0,
            y0,
            x1,
            y1: y0 + grid,
        });
        out.rows.push(Bounds {
            x0,
            y0: y1 - grid,
            x1,
            y1,
        });
        out.columns.push(Bounds {
            x0,
            y0,
            x1: x0 + grid,
            y1,
        });
        out.columns.push(Bounds {
            x0: x1 - grid,
            y0,
            x1,
            y1,
        });
    }
    out
}

// Edge-end labels, placed once the routes are final: each sits beside the segment that leaves its
// end's side, out from the side and off the line, clear of what is already placed.
// The room along an edge before an end label (D102): `end_label_along` past the end's own
// marker, and at the target past `head_room` where that is longer (D607).
fn before(graph: &LayoutGraph, e: &LayoutEdge, head: bool) -> f64 {
    let marker = (if head { e.end_marker } else { e.start_marker }).map_or(0.0, |m| m.length);
    graph.metrics.unwrap_or(PX_ENGINE).end_label_along
        + crate::jsnum::max(
            marker,
            if head {
                graph.head_room.unwrap_or(0.0)
            } else {
                0.0
            },
        )
}

pub(crate) fn end_labels(graph: &LayoutGraph, mut model: LayoutModel, grid: f64) -> LayoutModel {
    if !graph
        .edges
        .iter()
        .any(|e| e.start_label.is_some() || e.end_label.is_some())
    {
        return model;
    }
    let mm = graph.metrics.unwrap_or(PX_ENGINE);
    let mut walls: Vec<Bounds> = model
        .nodes
        .iter()
        .map(|b| {
            rect_of(
                b.x,
                b.y,
                Size {
                    width: b.width,
                    height: b.height,
                },
            )
        })
        .collect();
    for (j, g) in graph.groups.iter().enumerate() {
        if let Some(title) = g.title {
            let placed = &model.groups[j];
            walls.push(rect_of(placed.title.x, placed.title.y, title));
        }
    }
    let mut taken = Vec::new();
    let straight = graph.routing == Some(EdgeRouting::Straight);
    for (k, e) in graph.edges.iter().enumerate() {
        let placed = &model.edges[k];
        if let (Some(label), Some(at)) = (e.label, placed.label) {
            taken.push(rect_of(at.x, at.y, label));
        }
        if placed.points.len() < 2 {
            continue;
        }
        if let Some(marker) = e.start_marker {
            taken.push(marker_rect(
                &placed.points,
                placed.ports.0,
                marker,
                straight,
            ));
        }
        if let Some(marker) = e.end_marker {
            let back: Vec<RoutePoint> = placed.points.iter().rev().copied().collect();
            taken.push(marker_rect(&back, placed.ports.1, marker, straight));
        }
    }
    let obstacles = grid_obstacles(&model, grid);
    taken.extend(obstacles.ends.iter().copied());
    let across = mm.end_label_across;
    for (k, e) in graph.edges.iter().enumerate() {
        if e.start_label.is_none() && e.end_label.is_none() {
            continue;
        }
        if model.edges[k].points.is_empty() {
            continue;
        }
        let points = model.edges[k].points.clone();
        let ports = model.edges[k].ports;
        if let Some(size) = e.start_label {
            let at = end_label_at(
                &points,
                ports.0,
                size,
                before(graph, e, false),
                across,
                grid,
                &walls,
                &taken,
                &obstacles,
            );
            model.edges[k].start_label = Some(at);
            taken.push(rect_of(at.x, at.y, size));
        }
        if let Some(size) = e.end_label {
            let back: Vec<RoutePoint> = points.iter().rev().copied().collect();
            let at = end_label_at(
                &back,
                ports.1,
                size,
                before(graph, e, true),
                across,
                grid,
                &walls,
                &taken,
                &obstacles,
            );
            model.edges[k].end_label = Some(at);
            taken.push(rect_of(at.x, at.y, size));
        }
    }
    model
}

fn rect_of(x: f64, y: f64, s: Size) -> Bounds {
    Bounds {
        x0: x - s.width / 2.0,
        y0: y - s.height / 2.0,
        x1: x + s.width / 2.0,
        y1: y + s.height / 2.0,
    }
}

// Overlap by more than float noise; boxes that share an edge are clear.
fn hits(a: &Bounds, b: &Bounds) -> bool {
    let e = 1e-6;
    a.x0 < b.x1 - e && b.x0 < a.x1 - e && a.y0 < b.y1 - e && b.y0 < a.y1 - e
}

// The centre of a label of `size` at the end `points[0]`, whose route leaves through `side`, clear
// of `walls` (nodes, titles), of the labels `taken` and of the group borders it moves across.
#[allow(clippy::too_many_arguments)]
fn end_label_at(
    points: &[RoutePoint],
    side: Side,
    size: Size,
    along: f64,
    across: f64,
    grid: f64,
    walls: &[Bounds],
    taken_before: &[Bounds],
    obstacles: &Obstacles,
) -> Point {
    let p = points[0];
    let (x_axis, sign) = outward(side);
    let mut taken = taken_before.to_vec();
    taken.extend(
        if x_axis {
            &obstacles.columns
        } else {
            &obstacles.rows
        }
        .iter()
        .copied(),
    );
    let cross_of = |q: &RoutePoint| if x_axis { q.y } else { q.x };
    let mut lean = 0.0;
    for q in points {
        let d = cross_of(q) - cross_of(&p);
        if d.abs() > 1e-6 {
            lean = self::sign(d);
            break;
        }
    }
    let deep = if x_axis { size.width } else { size.height };
    let wide = if x_axis { size.height } else { size.width };
    let along_of = if x_axis { p.x } else { p.y };
    let at = |away: f64, push: f64| {
        let out = along_of + sign * (along + push + deep / 2.0 - grid / 2.0);
        let off = cross_of(&p) + away * (grid / 2.0 + across + wide / 2.0);
        if x_axis {
            Point { x: out, y: off }
        } else {
            Point { x: off, y: out }
        }
    };
    // How far out along the segment the label must move on side `away` to clear the labels in its
    // way, or None where that runs into a wall.
    let push_for = |away: f64| -> Option<f64> {
        let mut push = 0.0;
        for _ in 0..=taken.len() {
            let c = at(away, push);
            let r = rect_of(c.x, c.y, size);
            if walls.iter().any(|w| hits(&r, w)) {
                return None;
            }
            let Some(hit) = taken.iter().find(|t| hits(&r, t)) else {
                return Some(push);
            };
            let (r_lo, r_hi, h_lo, h_hi) = if x_axis {
                (r.x0, r.x1, hit.x0, hit.x1)
            } else {
                (r.y0, r.y1, hit.y0, hit.y1)
            };
            let by = if sign > 0.0 { h_hi - r_lo } else { r_hi - h_lo };
            push += if grid != 0.0 {
                (by / grid - 1e-9).ceil() * grid
            } else {
                by
            };
        }
        None
    };
    let first = if lean > 0.0 { -1.0 } else { 1.0 };
    let a = push_for(first);
    let b = push_for(-first);
    match (a, b) {
        (Some(a), b) if b.is_none_or(|b| a <= b) => at(first, a),
        (_, Some(b)) => at(-first, b),
        _ => at(first, 0.0),
    }
}

fn flow_start(dir: Dir) -> Side {
    match dir {
        Dir::TB => Side::Top,
        Dir::BT => Side::Bottom,
        Dir::LR => Side::Left,
        Dir::RL => Side::Right,
    }
}

fn flow_end(dir: Dir) -> Side {
    flow_start(dir).opposite()
}

// The side of a box that a route end lies on, or the nearest one.
fn side_of(b: Rect, p: Option<&RoutePoint>, fallback: Side) -> Side {
    let Some(p) = p else {
        return fallback;
    };
    let dx = p.x - b.x;
    let dy = p.y - b.y;
    let rx = if b.width > 0.0 {
        dx.abs() / (b.width / 2.0)
    } else {
        dx.abs()
    };
    let ry = if b.height > 0.0 {
        dy.abs() / (b.height / 2.0)
    } else {
        dy.abs()
    };
    if rx < 1e-6 && ry < 1e-6 {
        return fallback;
    }
    if ry >= rx {
        return if dy < 0.0 { Side::Top } else { Side::Bottom };
    }
    if dx < 0.0 { Side::Left } else { Side::Right }
}

// A route on the grid, in cells: each end moves half a cell out of its box, onto the cell just
// outside its side, and points that repeat or sit midway along a straight run are dropped.
fn onto_cells(points: Vec<RoutePoint>, from: Side, to: Side, grid: f64) -> Vec<RoutePoint> {
    if points.is_empty() {
        return points;
    }
    let out = |p: RoutePoint, side: Side| {
        let h = grid / 2.0;
        match side {
            Side::Top => RoutePoint { y: p.y - h, ..p },
            Side::Bottom => RoutePoint { y: p.y + h, ..p },
            Side::Left => RoutePoint { x: p.x - h, ..p },
            Side::Right => RoutePoint { x: p.x + h, ..p },
        }
    };
    let mut pts = points;
    pts[0] = out(pts[0], from);
    let last = pts.len() - 1;
    pts[last] = out(pts[last], to);
    let mut kept: Vec<RoutePoint> = Vec::new();
    for p in pts {
        if let Some(last) = kept.last() {
            if last.x == p.x && last.y == p.y {
                continue;
            }
            if kept.len() >= 2 {
                let before = kept[kept.len() - 2];
                if (before.x == last.x && last.x == p.x) || (before.y == last.y && last.y == p.y) {
                    kept.pop();
                }
            }
        }
        kept.push(p);
    }
    if kept.len() == 1 {
        kept.push(kept[0]);
    }
    kept
}

fn loop_model(points: Vec<RoutePoint>, label: Option<Point>, side: Side) -> LayoutModelEdge {
    LayoutModelEdge {
        curve: None,
        radius: None,
        id: String::new(),
        points,
        label,
        start_label: None,
        end_label: None,
        ports: (side, side),
    }
}

// A self-loop on the grid, in cells: out of one side and back into it two cells further along.
fn grid_loop(
    b: Rect,
    below: bool,
    label: Option<Size>,
    mm: &EngineMetrics,
    grid: f64,
    nth: usize,
    count: usize,
) -> LayoutModelEdge {
    let pitch = grid.max(edge_on(mm.port_pitch, grid));
    let left = b.x - b.width / 2.0 + grid / 2.0;
    let top = b.y - b.height / 2.0 + grid / 2.0;
    let right = left + b.width - grid;
    let bottom = top + b.height - grid;
    // The `nth` of `count` pairs of cells, all `pitch` apart, around the middle of a side.
    let pair = |lo: f64, hi: f64| {
        let first = (lo + grid).max(floor_to(
            (lo + hi - (2.0 * count as f64 - 1.0) * pitch) / 2.0,
            grid,
        ));
        let a = (hi - grid).min(first + 2.0 * nth as f64 * pitch);
        (a, (hi - grid).min(a + pitch))
    };
    let reach = grid.max(edge_on(mm.loop_, grid)) - grid;
    let gap = edge_on(mm.loop_gap, grid);
    if below {
        let (x0, x1) = pair(left, right);
        let y = bottom + grid;
        let out = y + reach;
        let label = label.map(|l| {
            let lx = left + floor_to((b.width - l.width) / 2.0, grid);
            Point {
                x: lx + l.width / 2.0 - grid / 2.0,
                y: out + grid + gap + l.height / 2.0 - grid / 2.0,
            }
        });
        return loop_model(
            vec![
                RoutePoint {
                    x: x0,
                    y,
                    axis: Axis::V,
                },
                RoutePoint {
                    x: x0,
                    y: out,
                    axis: Axis::V,
                },
                RoutePoint {
                    x: x1,
                    y: out,
                    axis: Axis::H,
                },
                RoutePoint {
                    x: x1,
                    y,
                    axis: Axis::V,
                },
            ],
            label,
            Side::Bottom,
        );
    }
    let (y0, y1) = pair(top, bottom);
    let x = right + grid;
    let out = x + reach;
    let label = label.map(|l| {
        let t = floor_to((y0 + y1 + grid - l.height) / 2.0, grid);
        Point {
            x: out + grid + gap + l.width / 2.0 - grid / 2.0,
            y: t + l.height / 2.0 - grid / 2.0,
        }
    });
    loop_model(
        vec![
            RoutePoint {
                x,
                y: y0,
                axis: Axis::H,
            },
            RoutePoint {
                x: out,
                y: y0,
                axis: Axis::H,
            },
            RoutePoint {
                x: out,
                y: y1,
                axis: Axis::V,
            },
            RoutePoint {
                x,
                y: y1,
                axis: Axis::H,
            },
        ],
        label,
        Side::Right,
    )
}

// A loop out of one side of a node and back, beside it across the flow.
// A loop out of one side of a node and back, beside it across the flow. The node's loops take
// its two sides in turn (#768, D618): the `nth` takes the far side when `nth` is odd, and starts
// past the loops already on that side, which `used` holds for the near and far side and this
// one adds to. Its ends spread towards the corners, so it never runs along an inner one.
fn self_loop(
    b: Rect,
    below: bool,
    label: Option<Size>,
    mm: &EngineMetrics,
    nth: usize,
    used: &mut [f64],
) -> LayoutModelEdge {
    let i = nth & 1;
    let s = 1.0 - 2.0 * i as f64;
    let off = used[i];
    let size = label.map_or(0.0, |l| if below { l.height } else { l.width });
    used[i] = off + mm.loop_ + if size != 0.0 { size + mm.loop_gap } else { 0.0 };
    let f = 0.5 - 0.25 / ((nth >> 1) + 1) as f64;
    if below {
        let y = b.y + (s * b.height) / 2.0;
        let out = y + s * (off + mm.loop_);
        let x0 = b.x - b.width * f;
        let x1 = b.x + b.width * f;
        return loop_model(
            vec![
                RoutePoint {
                    x: x0,
                    y,
                    axis: Axis::V,
                },
                RoutePoint {
                    x: x0,
                    y: out,
                    axis: Axis::V,
                },
                RoutePoint {
                    x: x1,
                    y: out,
                    axis: Axis::H,
                },
                RoutePoint {
                    x: x1,
                    y,
                    axis: Axis::V,
                },
            ],
            label.map(|l| Point {
                x: b.x,
                y: out + s * mm.loop_gap + (s * l.height) / 2.0,
            }),
            if s > 0.0 { Side::Bottom } else { Side::Top },
        );
    }
    let x = b.x + (s * b.width) / 2.0;
    let out = x + s * (off + mm.loop_);
    let y0 = b.y - b.height * f;
    let y1 = b.y + b.height * f;
    loop_model(
        vec![
            RoutePoint {
                x,
                y: y0,
                axis: Axis::H,
            },
            RoutePoint {
                x: out,
                y: y0,
                axis: Axis::H,
            },
            RoutePoint {
                x: out,
                y: y1,
                axis: Axis::V,
            },
            RoutePoint {
                x,
                y: y1,
                axis: Axis::H,
            },
        ],
        label.map(|l| Point {
            x: out + s * mm.loop_gap + (s * l.width) / 2.0,
            y: b.y,
        }),
        if s > 0.0 { Side::Right } else { Side::Left },
    )
}
