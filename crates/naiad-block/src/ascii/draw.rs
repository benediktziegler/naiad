// Ported from @mermaid-js/diagram-block 13.0.0-beta.5, `src/ascii/draw.ts` and the label
// constants of `src/ascii/metrics.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Draws the block text grid: composite frames outermost first with their label on the top
//! border, leaf boxes in their shape's text form, block arrows as boxes with an arrowhead on
//! each pointing side, then the edges as stepped lines ([`super::route`]) with tees where they
//! leave a box and their arrowheads, circles or crosses next to it, and last the edge labels,
//! on their own line where it runs straight and has room, else on free cells beside it.

use std::collections::{HashMap, HashSet};

use naiad_core::ascii::{
    BoxForm, BoxOptions, Canvas, CellRect, Charset, DOWN, DX, DY, Dir, Glyphs, LEFT, Marks, RIGHT,
    UP, arm_of, cell_width, draw_box, draw_text, glyph_for, junction, opposite, side_of,
};

use super::grid::{
    InlineScan, LABEL_CAP, Spacing, TextBox, TextGrid, block_text_grid, cut, js_space, text_label,
};
use super::route::{Board, End, Route, USE_H, USE_V, route};
use naiad_core::theme::Theme;

use crate::layout::TooLarge;
use crate::model::{BlockEdge, BlockModel};

/// How far from its line an edge label is looked for when the line has no room for it.
const LABEL_REACH: i64 = 10;
/// Blank cells around the drawing that lines may go round it in.
const AROUND: i64 = 2;
/// More blank cells per lane.
const PER_EDGE: i64 = 2;
/// Lanes up to this many edges, past that the edges' square root.
const EDGES: i64 = 10;
/// The most cells the router's board may have (a naiad-only limit, core's text canvas limit).
pub const MAX_BOARD_CELLS: i64 = naiad_core::ascii::MAX_CELLS as i64;

/// The text form of a block type, `None` for a plain box drawn for a shape without one.
fn form(kind: &str, g: &Glyphs) -> Option<BoxOptions> {
    let plain = BoxOptions::default();
    Some(match kind {
        "na" | "square" => plain,
        "round" | "circle" | "stadium" => BoxOptions {
            form: BoxForm::Rounded,
            ..plain
        },
        "diamond" => {
            let m = if g.name == Charset::Unicode {
                "◇"
            } else {
                "*"
            };
            BoxOptions {
                marks: Marks {
                    top: Some(m),
                    right: Some(m),
                    bottom: Some(m),
                    left: Some(m),
                },
                ..plain
            }
        }
        "hexagon" => BoxOptions {
            marks: Marks {
                left: Some("<"),
                right: Some(">"),
                ..Marks::default()
            },
            ..plain
        },
        "subroutine" => BoxOptions {
            form: BoxForm::DoubleSide,
            ..plain
        },
        "cylinder" => BoxOptions {
            form: BoxForm::Caps,
            ..plain
        },
        _ => return None,
    })
}

/// Whether `kind` has a text form of its own; the others are plain boxes (`ASCII_SHAPE`).
pub fn has_text_form(kind: &str) -> bool {
    kind == "block_arrow"
        || kind == "composite"
        || form(kind, &naiad_core::ascii::UNICODE).is_some()
}

fn side_dir(side: &str) -> Dir {
    match side {
        "up" => UP,
        "right" => RIGHT,
        "down" => DOWN,
        _ => LEFT,
    }
}

/// The sides a self-loop is tried on, in order: two sides next to each other, then one.
const LOOP_SIDES: [(Dir, Dir); 10] = [
    (UP, RIGHT),
    (RIGHT, DOWN),
    (DOWN, LEFT),
    (LEFT, UP),
    (UP, DOWN),
    (RIGHT, LEFT),
    (UP, UP),
    (DOWN, DOWN),
    (LEFT, LEFT),
    (RIGHT, RIGHT),
];

fn form_of(b: &TextBox<'_>, g: &Glyphs) -> BoxOptions {
    if b.kind == "block_arrow" {
        let mut marks = Marks::default();
        for side in &b.directions {
            let d = side_dir(side);
            let head = side_of(&g.head, d);
            match d {
                UP => marks.top = Some(head),
                RIGHT => marks.right = Some(head),
                DOWN => marks.bottom = Some(head),
                _ => marks.left = Some(head),
            }
        }
        return BoxOptions {
            marks,
            ..BoxOptions::default()
        };
    }
    form(b.kind, g).unwrap_or_default()
}

/// The cells of `r`'s side marks (where no line may leave the box).
fn mark_cells(r: CellRect, o: &BoxOptions) -> Vec<(i64, i64)> {
    let mid_x = r.x + (r.width - 1).div_euclid(2);
    let mid_y = r.y + (r.height - 1).div_euclid(2);
    let m = o.marks;
    let mut out = Vec::new();
    if m.top.is_some() {
        out.push((mid_x, r.y));
    }
    if m.bottom.is_some() {
        out.push((mid_x, r.y + r.height - 1));
    }
    if m.left.is_some() {
        out.push((r.x, mid_y));
    }
    if m.right.is_some() {
        out.push((r.x + r.width - 1, mid_y));
    }
    out
}

struct Scene<'a, 'g> {
    glyphs: &'static Glyphs,
    canvas: Canvas,
    board: Board,
    grid: &'g TextGrid<'a>,
    rects: Vec<CellRect>,
    marks: Vec<HashSet<i64>>,
}

fn ancestors(boxes: &[TextBox<'_>], i: usize) -> HashSet<usize> {
    let mut out = HashSet::new();
    let mut p = boxes[i].parent;
    while let Some(k) = p {
        out.insert(k);
        p = boxes[k].parent;
    }
    out
}

fn marker_of(kind: &str, into: Dir, g: &Glyphs) -> Option<&'static str> {
    match kind {
        "arrow_point" => Some(side_of(&g.head, into)),
        "arrow_circle" => Some(g.circle),
        "arrow_cross" => Some(g.cross),
        _ => None,
    }
}

/// A frame, its title on the top border with a blank either side.
fn draw_frame(sc: &mut Scene<'_, '_>, i: usize) {
    let r = sc.rects[i];
    draw_box(&mut sc.canvas, sc.glyphs, r, &BoxOptions::default());
    let label = sc.grid.boxes[i].lines.first().map_or("", String::as_str);
    let w = cell_width(label) as i64;
    let title = (w > 0).then(|| r.x + (r.width - w).div_euclid(2));
    sc.board.frame(r, title.map(|x| (x - 1, w + 2)));
    let Some(x) = title else {
        return;
    };
    // No line meets a frame at its title.
    for j in x - 1..=x + w {
        let at = sc.board.at(j, r.y);
        sc.marks[i].insert(at);
    }
    sc.canvas.set(x - 1, r.y, " ", 1);
    draw_text(&mut sc.canvas, x, r.y, label);
    sc.canvas.set(x + w, r.y, " ", 1);
}

/// A leaf box in its shape's text form, its label centred.
fn draw_leaf(sc: &mut Scene<'_, '_>, i: usize) {
    let r = sc.rects[i];
    let b = &sc.grid.boxes[i];
    let form = form_of(b, sc.glyphs);
    draw_box(&mut sc.canvas, sc.glyphs, r, &form);
    sc.board.wall(r);
    // A line may leave a diamond or a hexagon at a side mark, never a block arrow at its
    // arrowhead.
    if b.kind == "block_arrow" {
        for (x, y) in mark_cells(r, &form) {
            let at = sc.board.at(x, y);
            sc.marks[i].insert(at);
        }
    }
    let inner = r.width - 2;
    let top = r.y + 1 + (r.height - 2 - b.lines.len() as i64).div_euclid(2);
    for (k, line) in b.lines.iter().enumerate() {
        let x = r.x + 1 + (inner - cell_width(line) as i64).div_euclid(2);
        draw_text(&mut sc.canvas, x, top + k as i64, line);
    }
}

struct Routed<'m> {
    edge: &'m BlockEdge,
    index: usize,
    route: Route,
}

/// Routes every edge whose ends are drawn, in model order.
fn route_edges<'m>(
    sc: &mut Scene<'_, '_>,
    model: &'m BlockModel,
) -> (Vec<Routed<'m>>, Vec<&'m str>) {
    let index: HashMap<&str, usize> = sc
        .grid
        .boxes
        .iter()
        .enumerate()
        .map(|(i, b)| (b.id, i))
        .collect();
    let mut forced = Vec::new();
    let mut routed = Vec::new();
    for (k, e) in model.edges.iter().enumerate() {
        let (Some(&s), Some(&t)) = (index.get(e.start.as_str()), index.get(e.end.as_str())) else {
            continue;
        };
        let looped = s == t;
        let end = |i: usize, other: usize, sides: Option<Dir>| End {
            rect: sc.rects[i],
            inside: !looped && ancestors(&sc.grid.boxes, other).contains(&i),
            marks: &sc.marks[i],
            sides,
        };
        // A self-loop leaves one side and comes back into the next one round, top and right
        // first.
        let tries: Vec<(End<'_>, End<'_>)> = if looped {
            LOOP_SIDES
                .iter()
                .map(|&(a, b)| (end(s, t, Some(a)), end(t, s, Some(b))))
                .collect()
        } else {
            vec![(end(s, t, None), end(t, s, None))]
        };
        let r = route(&mut sc.board, k, &tries);
        if r.forced {
            forced.push(e.ast.as_str());
        }
        if !r.cells.is_empty() {
            routed.push(Routed {
                edge: e,
                index: k,
                route: r,
            });
        }
    }
    (routed, forced)
}

fn dir_to(a: (i64, i64), b: (i64, i64)) -> Dir {
    if b.0 != a.0 {
        return if b.0 > a.0 { RIGHT } else { LEFT };
    }
    if b.1 > a.1 { DOWN } else { UP }
}

/// One edge's line, its tees and its end markers.
fn draw_line(sc: &mut Scene<'_, '_>, routed: &Routed<'_>) {
    let (e, r) = (routed.edge, &routed.route);
    let glyphs = sc.glyphs;
    let canvas = &mut sc.canvas;
    let weight: u8 = if e.thickness == "thick" { 2 } else { 1 };
    let dotted = e.pattern == "dotted";
    let last = r.cells.len() - 1;
    let across = arm_of(LEFT, weight) | arm_of(RIGHT, weight);
    let down = arm_of(UP, weight) | arm_of(DOWN, weight);
    for (i, &c) in r.cells.iter().enumerate() {
        let mut arms = 0u8;
        if i > 0 {
            arms |= arm_of(dir_to(c, r.cells[i - 1]), weight);
        }
        if i < last {
            arms |= arm_of(dir_to(c, r.cells[i + 1]), weight);
        }
        if i == 0 {
            arms |= arm_of(r.start_into, weight);
        }
        if i == last {
            arms |= arm_of(r.end_into, weight);
        }
        let mut glyph = glyph_for(arms, glyphs);
        if dotted && arms == across {
            glyph = Some(glyphs.dotted.h);
        }
        if dotted && arms == down {
            glyph = Some(glyphs.dotted.v);
        }
        if let Some(g) = glyph {
            canvas.draw(c.0, c.1, g);
        }
    }
    // A tee where the line meets a border, unless a marker sits at that end.
    let tee = |canvas: &mut Canvas, c: (i64, i64), into: Dir| {
        let x = c.0 + DX[into];
        let y = c.1 + DY[into];
        let out = opposite(into);
        let stub = glyph_for(arm_of(out, weight), glyphs).unwrap_or("");
        let merged = junction(canvas.get(x, y), stub);
        if merged == stub {
            canvas.set(x, y, side_of(&glyphs.tee, out), 1);
        } else {
            canvas.set(x, y, &merged, 1);
        }
    };
    let first = r.cells[0];
    let end = r.cells[last];
    let start_mark = marker_of(&e.arrow_type_start, r.start_into, glyphs);
    let end_mark = marker_of(&e.arrow_type_end, r.end_into, glyphs);
    match start_mark {
        Some(m) if last > 0 => canvas.set(first.0, first.1, m, 1),
        _ => tee(canvas, first, r.start_into),
    }
    match end_mark {
        Some(m) => canvas.set(end.0, end.1, m, 1),
        None => tee(canvas, end, r.end_into),
    }
}

#[derive(Clone, Copy)]
struct Spot {
    x: i64,
    y: i64,
    d: f64,
}

/// Edge labels, after every line: on the line where it runs straight with room, else on free
/// cells beside it, never on a frame, a box, another line or another label.
struct Labels {
    labelled: Vec<bool>,
}

impl Labels {
    fn slot(sc: &Scene<'_, '_>, x: i64, y: i64) -> usize {
        sc.board.at(x, y) as usize
    }

    /// A cell nothing is drawn on or reserved for.
    fn free(&self, sc: &Scene<'_, '_>, x: i64, y: i64) -> bool {
        if !sc.board.inside(x, y) {
            return x >= 0 && y >= 0 && sc.canvas.get(x, y) == " ";
        }
        let i = sc.board.at(x, y);
        sc.board.empty(i) && !self.labelled[i as usize] && sc.canvas.get(x, y) == " "
    }

    /// A cell of edge `k`'s own straight run, not under a label.
    fn own(&self, sc: &Scene<'_, '_>, x: i64, y: i64, k: usize, kind: u8) -> bool {
        if !sc.board.inside(x, y) {
            return false;
        }
        let i = sc.board.at(x, y);
        sc.board.run_of(i, k, kind) && !self.labelled[i as usize]
    }

    /// Whether `width` cells from `x` on row `y`, and a blank either side, are free but `skip`.
    fn fits(&self, sc: &Scene<'_, '_>, x: i64, y: i64, width: i64, skip: Option<i64>) -> bool {
        (x - 1..=x + width).all(|j| Some(j) == skip || self.free(sc, j, y))
    }

    fn place(&mut self, sc: &mut Scene<'_, '_>, routed: &Routed<'_>, text: &str) {
        let width = cell_width(text) as i64;
        if width == 0 {
            return;
        }
        let (k, cells) = (routed.index, &routed.route.cells);
        let n_cells = cells.len();
        let mid = (n_cells - 1) as f64 / 2.0;
        let mut best: Option<Spot> = None;
        let offer = |best: &mut Option<Spot>, s: Spot| {
            if best.is_none_or(|b| s.d < b.d) {
                *best = Some(s);
            }
        };
        // On a straight run across: the text and a blank either side over the line.
        let mut i = 1;
        while i + 1 < n_cells {
            let c = cells[i];
            let mut j = i;
            while j + 1 < n_cells && cells[j].1 == c.1 && self.own(sc, cells[j].0, c.1, k, USE_H) {
                j += 1;
            }
            let n = (j - i) as i64;
            if n >= width + 2 {
                let left = c.0.min(cells[j - 1].0);
                offer(
                    &mut best,
                    Spot {
                        x: left + 1 + (n - width - 2).div_euclid(2),
                        y: c.1,
                        d: ((i + j - 1) as f64 / 2.0 - mid).abs(),
                    },
                );
            }
            i = j.max(i + 1);
        }
        // Across a straight run down: the text over the line, on free cells either side.
        for (i, &c) in cells
            .iter()
            .enumerate()
            .take(n_cells.saturating_sub(1))
            .skip(1)
        {
            if !self.own(sc, c.0, c.1, k, USE_V) {
                continue;
            }
            let x = c.0 - (width - 1).div_euclid(2);
            if self.fits(sc, x, c.1, width, Some(c.0)) {
                offer(
                    &mut best,
                    Spot {
                        x,
                        y: c.1,
                        d: (i as f64 - mid).abs() + 0.5,
                    },
                );
            }
        }
        let m = cells[mid.floor() as usize];
        // Beside the line: the nearest free run of cells to its middle.
        if best.is_none() {
            for y in m.1 - LABEL_REACH..=m.1 + LABEL_REACH {
                for x in m.0 - LABEL_REACH - width..=m.0 + LABEL_REACH {
                    if self.fits(sc, x, y, width, None) {
                        offer(
                            &mut best,
                            Spot {
                                x,
                                y,
                                d: 1000.0
                                    + (y - m.1).abs() as f64
                                    + (x as f64 + width as f64 / 2.0 - m.0 as f64).abs(),
                            },
                        );
                    }
                }
            }
        }
        // Nothing near: past the drawing's right edge, on the line's middle row.
        let at = best.unwrap_or(Spot {
            x: (sc.canvas.columns() as i64).max(sc.board.width) + 1,
            y: m.1,
            d: 0.0,
        });
        for j in at.x - 1..=at.x + width {
            sc.canvas.set(j, at.y, " ", 1);
            if sc.board.inside(j, at.y) {
                let s = Self::slot(sc, j, at.y);
                self.labelled[s] = true;
            }
        }
        draw_text(&mut sc.canvas, at.x, at.y, text);
    }
}

/// The blank cells around the drawing that lines may go round it in.
fn margin(edges: usize) -> i64 {
    let edges = edges as i64;
    let sqrt = (edges as f64).sqrt().ceil() as i64;
    AROUND + PER_EDGE * edges.min(EDGES.max(sqrt))
}

/// A block drawing: its text and the edges no free route was found for.
pub struct Drawn<'a> {
    /// The text, without its empty margin.
    pub text: String,
    /// The grid it was drawn from.
    pub grid: TextGrid<'a>,
    /// The AST ids of the edges drawn across whatever was there.
    pub forced: Vec<&'a str>,
    /// The inline features found in the labels so far.
    pub inline: InlineScan,
}

/// Draws `model` on the text grid.
///
/// # Errors
///
/// [`TooLarge`] when the grid or the router's board would be too large.
pub fn draw_block<'a>(
    model: &'a BlockModel,
    glyphs: &'static Glyphs,
    spacing: Spacing,
    max_width: Option<u32>,
    theme: &Theme,
) -> Result<Drawn<'a>, TooLarge> {
    let mark = if glyphs.name == Charset::Unicode {
        "…"
    } else {
        "~"
    };
    let grid = block_text_grid(model, spacing, mark, max_width, theme)?;
    let mut inline = InlineScan::default();
    inline.scan_blocks(&model.blocks);
    let a = margin(model.edges.len());
    let (bw, bh) = (grid.width + 2 * a, grid.height + 2 * a);
    if bw.saturating_mul(bh) > MAX_BOARD_CELLS {
        return Err(TooLarge);
    }
    let shift = |r: CellRect| CellRect {
        x: r.x + a,
        y: r.y + a,
        ..r
    };
    let mut sc = Scene {
        glyphs,
        canvas: Canvas::new(),
        board: Board::new(bw, bh),
        rects: grid.boxes.iter().map(|b| shift(b.rect)).collect(),
        marks: vec![HashSet::new(); grid.boxes.len()],
        grid: &grid,
    };
    // Pre-order: each frame before what is inside it.
    for (i, b) in grid.boxes.iter().enumerate() {
        if b.frame {
            draw_frame(&mut sc, i);
        } else {
            draw_leaf(&mut sc, i);
        }
    }
    let (routed, forced) = route_edges(&mut sc, model);
    for edge in &routed {
        draw_line(&mut sc, edge);
    }
    let mut labels = Labels {
        labelled: vec![false; (bw * bh) as usize],
    };
    for edge in &routed {
        if edge.edge.label.is_empty() {
            continue;
        }
        inline.scan(&edge.edge.label);
        let line = text_label((&edge.edge.label, edge.edge.markdown), theme)
            .lines
            .join(" ");
        labels.place(&mut sc, edge, &cut(&line, LABEL_CAP, mark));
    }
    let text = trimmed(&sc.canvas);
    drop(sc);
    Ok(Drawn {
        text,
        grid,
        forced,
        inline,
    })
}

/// The canvas as text without its empty margin.
fn trimmed(canvas: &Canvas) -> String {
    let text = canvas.to_string();
    let mut lines: Vec<&str> = text.split('\n').collect();
    let start = lines.iter().take_while(|l| l.is_empty()).count();
    lines.drain(..start);
    while lines.last() == Some(&"") {
        lines.pop();
    }
    // `l.search(/\S/)`: -1 for a line of white space only, which keeps every line whole.
    let blank = lines
        .iter()
        .filter(|l| !l.is_empty())
        .map(|l| {
            l.chars()
                .position(|c| !js_space(c))
                .map_or(-1, |p| p as i64)
        })
        .min();
    match blank {
        Some(left) if left > 0 => lines
            .iter()
            .map(|l| l.chars().skip(left as usize).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => lines.join("\n"),
    }
}
