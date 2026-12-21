// Ported from @mermaid-js/diagram-c4 13.0.0, `src/ascii.ts`, `src/ascii/draw.ts`,
// `src/ascii/route.ts`, `src/ascii/grid.ts` and `src/ascii/warnings.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Draws a C4 layout laid out on the cell profile onto the text grid: frames, relations routed
//! round the shapes, the shapes, arrowheads, header and element text, then relation labels.

use std::collections::HashMap;

use naiad_core::ascii::{
    BoxForm, BoxOptions, Canvas, CellRect, Charset, DX, DY, Dir, Glyphs, arm_of, cell_width,
    draw_box, draw_text, finish, glyph_for, graphemes, opposite, side_of,
};
use naiad_core::hash::{FastMap, FastSet};
use naiad_core::jsnum::{hypot, round};
use naiad_core::preprocess::{is_space, js_trim};
use naiad_core::{Diagnostic, Range};

use crate::layout::{C4Layout, Placed, Rect, RelationOut};
use crate::model::C4Model;
use crate::shapes::{End, Form};

/// The search steps and label cells the relations of one drawing may take together.
pub const ROUTE_BUDGET: i64 = 1_000_000;
const ROUTE_MARGIN: i64 = 3;
const LABEL_ALONG: i64 = 12;
const LABEL_BESIDE: i64 = 2;
const LABEL_LEAST: usize = 6;
const DIRS: [Dir; 4] = [0, 1, 2, 3];

/// The most cells a text drawing may cover.
pub const MAX_TEXT_CELLS: f64 = 16_000_000.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Cell {
    x: i64,
    y: i64,
}

#[derive(Debug, Clone, Copy)]
struct Fp {
    x: f64,
    y: f64,
}

fn clamp(v: i64, lo: i64, hi: i64) -> i64 {
    lo.max(v.min(hi))
}

/// The layout's px on the cell grid.
struct Grid {
    sx: f64,
    sy: f64,
}

impl Grid {
    fn col(&self, x: f64) -> i64 {
        round(x / self.sx) as i64
    }
    fn row(&self, y: f64) -> i64 {
        round(y / self.sy) as i64
    }
    fn at(&self, x: f64, y: f64) -> Fp {
        Fp {
            x: x / self.sx,
            y: y / self.sy,
        }
    }
    fn rect(&self, r: &Rect) -> CellRect {
        let x = self.col(r.x);
        let y = self.row(r.y);
        CellRect {
            x,
            y,
            width: 2.max(self.col(r.x + r.width) - x),
            height: 2.max(self.row(r.y + r.height) - y),
        }
    }
}

#[derive(Default)]
struct CellSet(FastSet<(i64, i64)>);

impl CellSet {
    fn add(&mut self, x: i64, y: i64) {
        self.0.insert((x, y));
    }
    fn has(&self, x: i64, y: i64) -> bool {
        self.0.contains(&(x, y))
    }
    fn rect(&mut self, r: CellRect) {
        for j in r.y..r.y + r.height {
            for i in r.x..r.x + r.width {
                self.add(i, j);
            }
        }
    }
    fn border(&mut self, r: CellRect) {
        let right = r.x + r.width - 1;
        let bottom = r.y + r.height - 1;
        for i in r.x..=right {
            self.add(i, r.y);
            self.add(i, bottom);
        }
        for j in r.y..=bottom {
            self.add(r.x, j);
            self.add(right, j);
        }
    }
    fn free(&self, x: i64, y: i64, w: i64, h: i64) -> bool {
        if x < 0 || y < 0 {
            return false;
        }
        for j in y..y + h {
            for i in x..x + w {
                if self.has(i, j) {
                    return false;
                }
            }
        }
        true
    }
}

struct Budget {
    left: i64,
}

impl Budget {
    fn charge(&mut self, n: i64) {
        self.left -= n;
    }
    fn done(&self) -> bool {
        self.left <= 0
    }
}

struct Pen<'a> {
    budget: Budget,
    wrap: bool,
    canvas: Canvas,
    glyphs: &'a Glyphs,
    grid: Grid,
    ellipsis: &'static str,
    label_blocks: CellSet,
    frame_cells: CellSet,
}

struct Text {
    x: i64,
    y: i64,
    text: String,
}

fn lines_of(label: Option<&Placed>) -> Vec<String> {
    label.map_or_else(Vec::new, |l| {
        l.text
            .lines
            .iter()
            .map(|runs| runs.iter().map(|r| r.text.as_str()).collect())
            .collect()
    })
}

/// `text` in at most `width` cells, cut with `ellipsis` when wider or when `force`.
fn cut(text: &str, width: i64, ellipsis: &str, force: bool) -> String {
    if width <= 0 {
        return String::new();
    }
    if !force && cell_width(text) as i64 <= width {
        return text.to_owned();
    }
    let ew = cell_width(ellipsis) as i64;
    let room = if ew <= width { width - ew } else { width };
    let mut out = String::new();
    let mut w = 0i64;
    for g in graphemes(text) {
        if w + g.width as i64 > room {
            break;
        }
        out.push_str(g.text);
        w += g.width as i64;
    }
    if ew <= width {
        format!("{}{ellipsis}", out.trim_end_matches(is_space))
    } else {
        out
    }
}

fn fit(lines: Vec<String>, rows: i64, width: i64, ellipsis: &str) -> Vec<String> {
    if lines.len() as i64 <= rows {
        return lines;
    }
    let mut kept: Vec<String> = lines.into_iter().take(rows.max(0) as usize).collect();
    if let Some(last) = kept.last_mut() {
        *last = cut(last, width, ellipsis, true);
    }
    kept
}

fn draw_frame(pen: &mut Pen<'_>, r: CellRect, dashed: bool) {
    let s = if dashed {
        pen.glyphs.dotted
    } else {
        pen.glyphs.solid
    };
    let right = r.x + r.width - 1;
    let bottom = r.y + r.height - 1;
    let c = &mut pen.canvas;
    for i in r.x + 1..right {
        c.draw(i, r.y, s.h);
        c.draw(i, bottom, s.h);
    }
    for j in r.y + 1..bottom {
        c.draw(r.x, j, s.v);
        c.draw(right, j, s.v);
    }
    c.draw(r.x, r.y, s.tl);
    c.draw(right, r.y, s.tr);
    c.draw(r.x, bottom, s.bl);
    c.draw(right, bottom, s.br);
}

fn centred(pen: &Pen<'_>, r: CellRect, lines: Vec<String>, top: i64) -> Vec<Text> {
    lines
        .into_iter()
        .enumerate()
        .map(|(k, line)| {
            let text = cut(&line, r.width - 4, pen.ellipsis, false);
            Text {
                x: r.x + (r.width - cell_width(&text) as i64).div_euclid(2),
                y: top + k as i64,
                text,
            }
        })
        .collect()
}

fn header_text(pen: &Pen<'_>, b: &crate::layout::BoundaryOut) -> Vec<Text> {
    let r = pen.grid.rect(&b.r#box);
    let mut out = Vec::new();
    let joined = lines_of(b.label.as_ref()).join(" ");
    let label = js_trim(&joined);
    if !label.is_empty() && r.width >= 5 {
        let text = cut(label, r.width - 4, pen.ellipsis, false);
        let w = cell_width(&text) as i64 + 2;
        out.push(Text {
            x: r.x + 1 + (r.width - 2 - w).div_euclid(2),
            y: r.y,
            text: format!(" {text} "),
        });
    }
    let last = pen.grid.row(b.r#box.y + b.head).min(r.y + r.height - 2);
    let mut rest = lines_of(b.type_.as_ref());
    rest.extend(lines_of(b.descr.as_ref()));
    let fitted = fit(rest, last - r.y, r.width - 4, pen.ellipsis);
    out.extend(centred(pen, r, fitted, r.y + 1));
    out
}

fn element_text(pen: &Pen<'_>, e: &crate::layout::ElementOut) -> Vec<Text> {
    let r = pen.grid.rect(&e.r#box);
    let parts: Vec<&Placed> = [&e.name, &e.type_, &e.descr]
        .into_iter()
        .filter_map(Option::as_ref)
        .collect();
    let (Some(first), Some(end)) = (parts.first(), parts.last()) else {
        return Vec::new();
    };
    let all: Vec<String> = parts.iter().flat_map(|p| lines_of(Some(p))).collect();
    let lines = fit(all, r.height - 2, r.width - 4, pen.ellipsis);
    let middle = (pen.grid.row(first.y) + pen.grid.row(end.y + end.height)) as f64 / 2.0;
    let n = lines.len() as i64;
    let top = clamp(
        round(middle - n as f64 / 2.0) as i64,
        r.y + 1,
        r.y + r.height - 1 - n,
    );
    centred(pen, r, lines, top)
}

fn title_text(pen: &Pen<'_>, title: Option<&Placed>) -> Vec<Text> {
    let Some(title) = title else {
        return Vec::new();
    };
    let row = pen.grid.row(title.y);
    let centre = pen.grid.col(title.x + title.width / 2.0);
    lines_of(Some(title))
        .into_iter()
        .enumerate()
        .map(|(k, text)| Text {
            x: 0.max(centre - (cell_width(&text) as i64).div_euclid(2)),
            y: row + k as i64,
            text,
        })
        .collect()
}

fn cover(set: &mut CellSet, texts: &[Text]) {
    for t in texts {
        for i in 0..cell_width(&t.text) as i64 {
            set.add(t.x + i, t.y);
        }
    }
}

fn dir_of(a: Cell, b: Cell) -> Dir {
    DIRS.into_iter()
        .find(|&d| a.x + DX[d] == b.x && a.y + DY[d] == b.y)
        .unwrap_or(0)
}

fn sign(v: f64) -> i64 {
    if v > 0.0 {
        1
    } else if v < 0.0 {
        -1
    } else {
        0
    }
}

/// The way a line goes into its shape at `end`.
fn into(end: End, b: &Rect) -> Dir {
    let cx = b.x + b.width / 2.0;
    let cy = b.y + b.height / 2.0;
    let gap = |d: Dir| {
        if DX[d] != 0 {
            (end.x - (cx - (DX[d] as f64 * b.width) / 2.0)).abs()
        } else {
            (end.y - (cy - (DY[d] as f64 * b.height) / 2.0)).abs()
        }
    };
    let gaps: Vec<f64> = DIRS.iter().map(|&d| gap(d)).collect();
    let least = gaps.iter().copied().fold(f64::INFINITY, |a, g| {
        if a.is_nan() || g.is_nan() {
            f64::NAN
        } else {
            a.min(g)
        }
    });
    let near: Vec<Dir> = DIRS
        .into_iter()
        .filter(|&d| gaps[d] - least < 1e-6)
        .collect();
    let level = end.dx.abs() >= end.dy.abs();
    let pointed = DIRS.into_iter().find(|&d| {
        if level {
            DX[d] == sign(end.dx) && DX[d] != 0
        } else {
            DY[d] == sign(end.dy) && DY[d] != 0
        }
    });
    match pointed {
        Some(p) if near.contains(&p) => p,
        _ => near.first().copied().unwrap_or(0),
    }
}

fn outside(r: CellRect, d: Dir, p: Fp) -> Cell {
    let x = clamp(round(p.x) as i64, r.x + 1, r.x + r.width - 2);
    let y = clamp(round(p.y) as i64, r.y + 1, r.y + r.height - 2);
    let across = |from: i64, size: i64, step: i64| from + (size - 1 - step * (size + 1)) / 2;
    Cell {
        x: if DX[d] == 0 {
            x
        } else {
            across(r.x, r.width, DX[d])
        },
        y: if DY[d] == 0 {
            y
        } else {
            across(r.y, r.height, DY[d])
        },
    }
}

#[derive(Clone, Copy)]
struct EndBox {
    px: Rect,
    cells: CellRect,
}

struct Request {
    start: Cell,
    start_into: Dir,
    end: Cell,
    end_into: Dir,
    guide: Vec<Fp>,
}

fn request_of(grid: &Grid, rel: &RelationOut, from: EndBox, to: EndBox) -> Request {
    let points: Vec<Fp> = rel.points.iter().map(|p| grid.at(p.x, p.y)).collect();
    let start_into = into(rel.start, &from.px);
    let end_into = into(rel.end, &to.px);
    let start = outside(from.cells, start_into, points[0]);
    let mut end = outside(to.cells, end_into, points[points.len() - 1]);
    if rel.route == "loop" && end == start {
        let below = start.y + 1 < to.cells.y + to.cells.height - 1;
        end = Cell {
            x: end.x,
            y: if below { start.y + 1 } else { start.y - 1 },
        };
    }
    let guide = match &rel.controls {
        Some([c1, c2]) => vec![
            points[0],
            grid.at(c1.x, c1.y),
            grid.at(c2.x, c2.y),
            points[points.len() - 1],
        ],
        None => points,
    };
    Request {
        start,
        start_into,
        end,
        end_into,
        guide,
    }
}

struct Line<'a> {
    rel: &'a RelationOut,
    cells: Vec<Cell>,
    start_into: Dir,
    end_into: Dir,
}

fn draw_line(pen: &mut Pen<'_>, line: &Line<'_>) {
    let cells = &line.cells;
    for (k, &c) in cells.iter().enumerate() {
        let mut arms = 0u8;
        if k > 0 {
            arms |= arm_of(dir_of(c, cells[k - 1]), 1);
        }
        if k + 1 < cells.len() {
            arms |= arm_of(dir_of(c, cells[k + 1]), 1);
        }
        if k == 0 && !line.rel.start_arrow {
            arms |= arm_of(line.start_into, 1);
        }
        if k + 1 == cells.len() && !line.rel.end_arrow {
            arms |= arm_of(line.end_into, 1);
        }
        if let Some(g) = glyph_for(arms, pen.glyphs) {
            pen.canvas.draw(c.x, c.y, g);
        }
    }
}

fn draw_ends(pen: &mut Pen<'_>, line: &Line<'_>) {
    let ends = [
        (line.cells[0], line.start_into, line.rel.start_arrow),
        (
            line.cells[line.cells.len() - 1],
            line.end_into,
            line.rel.end_arrow,
        ),
    ];
    for (c, d, arrow) in ends {
        if arrow {
            pen.canvas.set(c.x, c.y, side_of(&pen.glyphs.head, d), 1);
            pen.label_blocks.add(c.x, c.y);
        } else if let Some(tee) = glyph_for(arm_of(opposite(d), 1), pen.glyphs) {
            pen.canvas.draw(c.x + DX[d], c.y + DY[d], tee);
        }
    }
}

fn straight_cells(cells: &[Cell]) -> CellSet {
    let mut out = CellSet::default();
    for k in 1..cells.len().saturating_sub(1) {
        let c = cells[k];
        if dir_of(cells[k - 1], c) == dir_of(c, cells[k + 1]) {
            out.add(c.x, c.y);
        }
    }
    out
}

fn blocks_at(c: Cell, w: i64, h: i64, gap: i64) -> Vec<Cell> {
    let mut out = Vec::new();
    for y in c.y - h + 1 - gap..=c.y + gap {
        for x in c.x - w + 1 - gap..=c.x + gap {
            let dx = (x - c.x).max(c.x - (x + w - 1)).max(0);
            let dy = (y - c.y).max(c.y - (y + h - 1)).max(0);
            if dx.max(dy) == gap {
                out.push(Cell { x, y });
            }
        }
    }
    let centre = Cell {
        x: c.x - w.div_euclid(2),
        y: c.y - (h - 1).div_euclid(2),
    };
    let off = |p: &Cell| (p.x - centre.x).abs() + (p.y - centre.y).abs();
    out.sort_by(|a, b| off(a).cmp(&off(b)).then(a.y.cmp(&b.y)).then(a.x.cmp(&b.x)));
    out
}

fn words(line: &str) -> impl Iterator<Item = &str> {
    line.split(is_space).filter(|w| !w.is_empty())
}

fn wrapped(lines: &[String], width: i64, ellipsis: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in lines {
        let mut row = String::new();
        for word in words(line) {
            let next = if row.is_empty() {
                word.to_owned()
            } else {
                format!("{row} {word}")
            };
            if cell_width(&next) as i64 <= width {
                row = next;
            } else {
                if !row.is_empty() {
                    out.push(row);
                }
                row = cut(word, width, ellipsis, false);
            }
        }
        out.push(row);
    }
    out
}

fn label_widths(natural: i64, least: i64) -> Vec<i64> {
    let mut out = vec![natural];
    let mut w = natural;
    while w > least {
        w = least.max((w - 1).min((w * 5).div_euclid(6)));
        out.push(w);
    }
    out
}

fn width_of(lines: &[String]) -> i64 {
    lines
        .iter()
        .map(|l| cell_width(l) as i64)
        .max()
        .unwrap_or(0)
}

struct Label {
    at: Cell,
    lines: Vec<String>,
    /// Cut narrower than its least width, to find a place (the `ASCII_DROPPED` for the room).
    truncated: bool,
}

fn place_label(pen: &mut Pen<'_>, line: &Line<'_>, others: &CellSet, text: &[String]) -> Label {
    let cells = &line.cells;
    let own = straight_cells(cells);
    let mid = (cells.len() as i64 - 1).div_euclid(2);
    let mut near = Vec::new();
    for k in 0..=LABEL_ALONG {
        let is: Vec<i64> = if k == 0 {
            vec![mid]
        } else {
            vec![mid - k, mid + k]
        };
        for i in is {
            if i >= 0 && (i as usize) < cells.len() {
                near.push(cells[i as usize]);
            }
        }
    }
    let natural = width_of(text);
    let word = text
        .iter()
        .flat_map(|t| t.split(is_space))
        .map(|w| cell_width(w) as i64)
        .max()
        .unwrap_or(0);
    let whole = if pen.wrap {
        label_widths(natural, (LABEL_LEAST as i64).max(word))
    } else {
        vec![natural]
    };
    let least = if pen.wrap { word } else { natural };
    let cut_words = if least > LABEL_LEAST as i64 {
        label_widths(least - 1, LABEL_LEAST as i64)
    } else {
        Vec::new()
    };
    let lines_at = |pen: &Pen<'_>, width: i64| -> Vec<String> {
        if width == natural {
            return text.to_vec();
        }
        if pen.wrap {
            wrapped(text, width, pen.ellipsis)
        } else {
            text.iter()
                .map(|t| cut(t, width, pen.ellipsis, false))
                .collect()
        }
    };
    let mut all = whole.clone();
    all.extend_from_slice(&cut_words);
    let phases: [(&[i64], &[u8]); 3] = [(&whole, &[0, 1]), (&cut_words, &[0, 1]), (&all, &[2])];
    for (widths, tiers) in phases {
        for &width in widths {
            if pen.budget.done() {
                break;
            }
            let lines = lines_at(pen, width);
            let w = width_of(&lines) + 2;
            let h = lines.len() as i64;
            for &tier in tiers {
                let mut fits = |p: &Cell| -> bool {
                    pen.budget.charge(w * h);
                    if !pen.label_blocks.free(p.x, p.y, w, h) {
                        return false;
                    }
                    if tier == 2 {
                        return true;
                    }
                    if !pen.frame_cells.free(p.x, p.y, w, h) {
                        return false;
                    }
                    if tier == 1 {
                        return true;
                    }
                    for j in p.y..p.y + h {
                        for i in p.x..p.x + w {
                            if others.has(i, j) && !own.has(i, j) {
                                return false;
                            }
                        }
                    }
                    true
                };
                let mut found = None;
                'gaps: for gap in 0..=LABEL_BESIDE {
                    for &c in &near {
                        if let Some(at) = blocks_at(c, w, h, gap).into_iter().find(&mut fits) {
                            found = Some(at);
                            break 'gaps;
                        }
                    }
                }
                if let Some(at) = found {
                    return Label {
                        at,
                        lines,
                        truncated: width < least,
                    };
                }
            }
        }
    }
    let m = cells[mid as usize];
    Label {
        at: Cell {
            x: 0.max(m.x - (natural + 2).div_euclid(2)),
            y: 0.max(m.y - (text.len() as i64 - 1).div_euclid(2)),
        },
        lines: text.to_vec(),
        truncated: false,
    }
}

/// Draws a relation's label; true when it was cut narrower than its least width.
fn relation_label(pen: &mut Pen<'_>, line: &Line<'_>, line_cells: &CellSet) -> bool {
    let mut text = lines_of(line.rel.label.as_ref());
    text.extend(lines_of(line.rel.techn.as_ref()));
    if text.is_empty() {
        return false;
    }
    let Label {
        at,
        lines,
        truncated,
    } = place_label(pen, line, line_cells, &text);
    let width = width_of(&lines) + 2;
    let height = lines.len() as i64;
    for j in 0..height {
        for i in 0..width {
            pen.canvas.set(at.x + i, at.y + j, " ", 1);
            pen.label_blocks.add(at.x + i, at.y + j);
        }
    }
    for (k, t) in lines.iter().enumerate() {
        draw_text(
            &mut pen.canvas,
            at.x + 1 + (width - 2 - cell_width(t) as i64).div_euclid(2),
            at.y + k as i64,
            t,
        );
    }
    truncated
}

struct Bounds {
    x: i64,
    y: i64,
    width: i64,
    height: i64,
}

fn route_bounds(rects: &[CellRect], cells: &[Cell]) -> Bounds {
    let (mut x0, mut y0, mut x1, mut y1) = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
    for r in rects {
        x0 = x0.min(r.x);
        y0 = y0.min(r.y);
        x1 = x1.max(r.x + r.width);
        y1 = y1.max(r.y + r.height);
    }
    for c in cells {
        x0 = x0.min(c.x);
        y0 = y0.min(c.y);
        x1 = x1.max(c.x + 1);
        y1 = y1.max(c.y + 1);
    }
    if x0 == i64::MAX {
        return Bounds {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
        };
    }
    let x = 0.max(x0 - ROUTE_MARGIN);
    let y = 0.max(y0 - ROUTE_MARGIN);
    Bounds {
        x,
        y,
        width: x1 + ROUTE_MARGIN - x,
        height: y1 + ROUTE_MARGIN - y,
    }
}

struct Field {
    blocked: CellSet,
    ends: CellSet,
    frame_level: CellSet,
    frame_upright: CellSet,
    level: CellSet,
    upright: CellSet,
    bounds: Bounds,
}

// The router.

const ROUTE_CAP: i64 = 50_000;
const HASTE: f64 = 3.0;
const STEP: f64 = 1.0;
const TURN: f64 = 4.0;
const ALONG: f64 = 40.0;
const PARALLEL: f64 = 30.0;
const CROSS: f64 = 2.0;
const GUIDE: f64 = 0.5;
const GUIDE_CAP: f64 = 8.0;

fn is_level(d: Dir) -> bool {
    DX[d] != 0
}

fn guide_distance(x: f64, y: f64, guide: &[Fp]) -> f64 {
    if guide.len() == 1 {
        return hypot(x - guide[0].x, y - guide[0].y);
    }
    let mut best = f64::INFINITY;
    for i in 0..guide.len().saturating_sub(1) {
        let a = guide[i];
        let b = guide[i + 1];
        let vx = b.x - a.x;
        let vy = b.y - a.y;
        let len = vx * vx + vy * vy;
        let t = if len == 0.0 {
            0.0
        } else {
            naiad_core::jsnum::max(
                0.0,
                naiad_core::jsnum::min(1.0, ((x - a.x) * vx + (y - a.y) * vy) / len),
            )
        };
        best = naiad_core::jsnum::min(best, hypot(x - (a.x + t * vx), y - (a.y + t * vy)));
    }
    best
}

/// A binary min-heap of keys by cost, ties by key.
#[derive(Default)]
struct Heap {
    costs: Vec<f64>,
    keys: Vec<i64>,
}

impl Heap {
    fn less(&self, i: usize, j: usize) -> bool {
        let a = self.costs[i];
        let b = self.costs[j];
        a < b || (a == b && self.keys[i] < self.keys[j])
    }
    fn swap(&mut self, i: usize, j: usize) {
        self.costs.swap(i, j);
        self.keys.swap(i, j);
    }
    fn push(&mut self, cost: f64, key: i64) {
        self.costs.push(cost);
        self.keys.push(key);
        let mut i = self.keys.len() - 1;
        while i > 0 {
            let up = (i - 1) >> 1;
            if !self.less(i, up) {
                break;
            }
            self.swap(i, up);
            i = up;
        }
    }
    fn pop(&mut self) -> i64 {
        let top = self.keys[0];
        let last = self.keys.len() - 1;
        self.swap(0, last);
        self.costs.pop();
        self.keys.pop();
        let mut i = 0;
        loop {
            let l = 2 * i + 1;
            let r = l + 1;
            let mut m = i;
            if l < last && self.less(l, m) {
                m = l;
            }
            if r < last && self.less(r, m) {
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
}

fn step_cost(field: &Field, guide: &[Fp], x: i64, y: i64, d: Dir) -> f64 {
    let level = is_level(d);
    let mut step = STEP;
    let (fl, fu) = if level {
        (&field.frame_level, &field.frame_upright)
    } else {
        (&field.frame_upright, &field.frame_level)
    };
    if fl.has(x, y) {
        step += ALONG;
    } else if fu.has(x, y) {
        step += CROSS;
    }
    let (ll, lu) = if level {
        (&field.level, &field.upright)
    } else {
        (&field.upright, &field.level)
    };
    if ll.has(x, y) {
        step += PARALLEL;
    } else if lu.has(x, y) {
        step += CROSS;
    }
    step + GUIDE * naiad_core::jsnum::min(GUIDE_CAP, guide_distance(x as f64, y as f64, guide))
}

fn search(req: &Request, guide: &[Fp], field: &Field, budget: &mut Budget) -> Option<Vec<Cell>> {
    let (start, end) = (req.start, req.end);
    let b = &field.bounds;
    if b.width <= 0 {
        return None;
    }
    let key_of = |x: i64, y: i64, d: Dir| ((y - b.y) * b.width + (x - b.x)) * 4 + d as i64;
    let cell_of = |key: i64| -> (i64, i64, Dir) {
        let d = key.rem_euclid(4);
        let i = (key - d) / 4;
        (
            b.x + i.rem_euclid(b.width),
            b.y + i.div_euclid(b.width),
            d as Dir,
        )
    };
    let in_bounds =
        |x: i64, y: i64| x >= b.x && y >= b.y && x < b.x + b.width && y < b.y + b.height;
    let remaining = |x: i64, y: i64| HASTE * ((x - end.x).abs() + (y - end.y).abs()) as f64;
    if !in_bounds(start.x, start.y) || !in_bounds(end.x, end.y) {
        return None;
    }
    let mut cost: FastMap<i64, f64> = FastMap::default();
    let mut parent: FastMap<i64, i64> = FastMap::default();
    let mut closed: FastSet<i64> = FastSet::default();
    let mut open = Heap::default();
    let first = key_of(start.x, start.y, opposite(req.start_into));
    cost.insert(first, 0.0);
    open.push(remaining(start.x, start.y), first);
    let cap = ROUTE_CAP.min(budget.left);
    let mut spent = 0i64;
    let mut goal = None;
    while !open.keys.is_empty() && spent < cap {
        let key = open.pop();
        if !closed.insert(key) {
            continue;
        }
        spent += 1;
        let (x, y, d) = cell_of(key);
        if x == end.x && y == end.y {
            goal = Some(key);
            break;
        }
        let base = cost[&key];
        for nd in DIRS {
            if nd == opposite(d) {
                continue;
            }
            let nx = x + DX[nd];
            let ny = y + DY[nd];
            if !in_bounds(nx, ny) {
                continue;
            }
            let at_end = nx == end.x && ny == end.y;
            let skip = if at_end {
                nd != req.end_into
            } else {
                field.blocked.has(nx, ny) || field.ends.has(nx, ny)
            };
            if skip {
                continue;
            }
            let step = step_cost(field, guide, nx, ny, nd) + if nd == d { 0.0 } else { TURN };
            let next = key_of(nx, ny, nd);
            let total = base + step;
            if total >= cost.get(&next).copied().unwrap_or(f64::INFINITY) {
                continue;
            }
            cost.insert(next, total);
            parent.insert(next, key);
            open.push(total + remaining(nx, ny), next);
        }
    }
    budget.left -= spent;
    let goal = goal?;
    let mut out = Vec::new();
    let mut k = Some(goal);
    while let Some(key) = k {
        let (x, y, _) = cell_of(key);
        out.push(Cell { x, y });
        k = parent.get(&key).copied();
    }
    out.reverse();
    Some(out)
}

fn cells_along(points: &[Cell]) -> Vec<Cell> {
    let mut out = vec![points[0]];
    for b in &points[1..] {
        let mut c = out[out.len() - 1];
        while c != *b {
            c = if b.x != c.x {
                Cell {
                    x: c.x + (b.x - c.x).signum(),
                    y: c.y,
                }
            } else {
                Cell {
                    x: c.x,
                    y: c.y + (b.y - c.y).signum(),
                }
            };
            out.push(c);
        }
    }
    out
}

fn stepped_corners(req: &Request) -> Vec<Cell> {
    let n = req.guide.len();
    let inner_points: &[Fp] = if n >= 2 { &req.guide[1..n - 1] } else { &[] };
    let inner = inner_points.iter().map(|p| Cell {
        x: round(p.x) as i64,
        y: round(p.y) as i64,
    });
    let mut points = vec![req.start];
    points.extend(inner);
    points.push(req.end);
    let mut corners = vec![points[0]];
    for i in 0..points.len() - 1 {
        let a = points[i];
        let b = points[i + 1];
        if a.x != b.x && a.y != b.y {
            let start_level = is_level(req.start_into);
            if points.len() == 2 && start_level == is_level(req.end_into) {
                let m = if start_level {
                    round((a.x + b.x) as f64 / 2.0) as i64
                } else {
                    round((a.y + b.y) as f64 / 2.0) as i64
                };
                if start_level {
                    corners.push(Cell { x: m, y: a.y });
                    corners.push(Cell { x: m, y: b.y });
                } else {
                    corners.push(Cell { x: a.x, y: m });
                    corners.push(Cell { x: b.x, y: m });
                }
            } else if i == 0 {
                corners.push(if start_level {
                    Cell { x: b.x, y: a.y }
                } else {
                    Cell { x: a.x, y: b.y }
                });
            } else {
                corners.push(if is_level(req.end_into) {
                    Cell { x: a.x, y: b.y }
                } else {
                    Cell { x: b.x, y: a.y }
                });
            }
        }
        corners.push(b);
    }
    corners
}

fn route_line(req: &Request, field: &Field, budget: &mut Budget) -> Vec<Cell> {
    if req.start == req.end {
        return vec![req.start];
    }
    let corners = stepped_corners(req);
    let guide: Vec<Fp> = corners
        .iter()
        .map(|c| Fp {
            x: c.x as f64,
            y: c.y as f64,
        })
        .collect();
    search(req, &guide, field, budget).unwrap_or_else(|| cells_along(&corners))
}

fn box_form(shape: Form) -> BoxOptions {
    let form = match shape {
        Form::Person | Form::PersonBox | Form::Rounded => BoxForm::Rounded,
        Form::Cyl => BoxForm::Caps,
        Form::FrRect => BoxForm::DoubleSide,
        Form::HCyl | Form::Frame | Form::Header => BoxForm::Square,
    };
    BoxOptions {
        form,
        ..BoxOptions::default()
    }
}

/// The drawing is too large for text output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooLarge;

/// Draws a layout laid out on the cell profile: `\n` line ends, no trailing spaces, the empty
/// margin round the drawing trimmed.
pub fn draw_c4(layout: &C4Layout, glyphs: &Glyphs, budget: i64) -> Result<String, TooLarge> {
    draw_c4_drawn(layout, glyphs, budget).map(|d| d.text)
}

/// A drawing: its text, and whether a relation label was cut narrower than it fits at.
pub struct Drawn {
    pub text: String,
    pub truncated: bool,
}

/// The `ASCII_DROPPED` warning for relation labels cut to find them room, once for the drawing.
pub fn truncated_labels_warning(truncated: bool) -> Option<Diagnostic> {
    truncated.then(|| {
        Diagnostic::warning(
            "ASCII_DROPPED",
            "Text output has no room for the full relation label beside its line; dropped.",
            Range::default(),
        )
    })
}

/// `draw_c4`, also reporting whether a relation label was truncated.
pub fn draw_c4_drawn(layout: &C4Layout, glyphs: &Glyphs, budget: i64) -> Result<Drawn, TooLarge> {
    let Some((sx, sy)) = layout.cell else {
        return Err(TooLarge);
    };
    let cells = layout.width / sx * (layout.height / sy);
    if cells.is_nan() || cells > MAX_TEXT_CELLS {
        return Err(TooLarge);
    }
    let grid = Grid { sx, sy };
    let mut pen = Pen {
        budget: Budget { left: budget },
        wrap: layout.labels_wrap,
        canvas: Canvas::new(),
        glyphs,
        grid,
        ellipsis: if glyphs.name == Charset::Ascii {
            "..."
        } else {
            "…"
        },
        label_blocks: CellSet::default(),
        frame_cells: CellSet::default(),
    };
    let mut field = Field {
        blocked: CellSet::default(),
        ends: CellSet::default(),
        frame_level: CellSet::default(),
        frame_upright: CellSet::default(),
        level: CellSet::default(),
        upright: CellSet::default(),
        bounds: Bounds {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
        },
    };
    let frames: Vec<CellRect> = layout
        .boundaries
        .iter()
        .map(|b| pen.grid.rect(&b.r#box))
        .collect();
    for (k, b) in layout.boundaries.iter().enumerate() {
        let r = frames[k];
        draw_frame(&mut pen, r, !b.node_kind);
        pen.frame_cells.border(r);
        let right = r.x + r.width - 1;
        let bottom = r.y + r.height - 1;
        for i in r.x + 1..right {
            field.frame_level.add(i, r.y);
            field.frame_level.add(i, bottom);
        }
        for j in r.y + 1..bottom {
            field.frame_upright.add(r.x, j);
            field.frame_upright.add(right, j);
        }
        for (x, y) in [(r.x, r.y), (right, r.y), (r.x, bottom), (right, bottom)] {
            field.blocked.add(x, y);
        }
    }
    let shapes: Vec<CellRect> = layout
        .elements
        .iter()
        .map(|e| pen.grid.rect(&e.r#box))
        .collect();
    for r in &shapes {
        field.blocked.rect(*r);
    }
    let mut headers: Vec<Text> = Vec::new();
    for b in &layout.boundaries {
        headers.extend(header_text(&pen, b));
    }
    headers.extend(title_text(&pen, layout.title.as_ref()));
    cover(&mut field.blocked, &headers);
    cover(&mut pen.label_blocks, &headers);
    let end_box = |r: &Rect| EndBox {
        px: *r,
        cells: pen.grid.rect(r),
    };
    let mut boundary_boxes: HashMap<&str, EndBox> = HashMap::new();
    for b in &layout.boundaries {
        boundary_boxes
            .entry(b.alias.as_str())
            .or_insert_with(|| end_box(&b.r#box));
    }
    let mut element_boxes: HashMap<&str, EndBox> = HashMap::new();
    for e in &layout.elements {
        element_boxes
            .entry(e.alias.as_str())
            .or_insert_with(|| end_box(&e.r#box));
    }
    let box_of = |alias: &str| {
        element_boxes
            .get(alias)
            .or_else(|| boundary_boxes.get(alias))
            .copied()
    };
    let mut requests: Vec<(&RelationOut, Request)> = Vec::new();
    for rel in &layout.relations {
        if let (Some(from), Some(to)) = (box_of(&rel.from), box_of(&rel.to))
            && !rel.points.is_empty()
        {
            requests.push((rel, request_of(&pen.grid, rel, from, to)));
        }
    }
    for (_, req) in &requests {
        field.ends.add(req.start.x, req.start.y);
        field.ends.add(req.end.x, req.end.y);
    }
    let mut rects = frames.clone();
    rects.extend_from_slice(&shapes);
    let mut ends: Vec<Cell> = Vec::new();
    for (_, req) in &requests {
        ends.push(req.start);
        ends.push(req.end);
        ends.extend(req.guide.iter().map(|p| Cell {
            x: round(p.x) as i64,
            y: round(p.y) as i64,
        }));
    }
    field.bounds = route_bounds(&rects, &ends);
    let mut line_cells = CellSet::default();
    let mut lines: Vec<Line<'_>> = Vec::new();
    for (rel, req) in &requests {
        let cells = route_line(req, &field, &mut pen.budget);
        for (k, &c) in cells.iter().enumerate() {
            let prev = k.checked_sub(1).map(|i| cells[i]);
            let next = cells.get(k + 1).copied();
            for nb in [prev, next].into_iter().flatten() {
                if nb.y == c.y {
                    field.level.add(c.x, c.y);
                } else {
                    field.upright.add(c.x, c.y);
                }
            }
            line_cells.add(c.x, c.y);
        }
        lines.push(Line {
            rel,
            cells,
            start_into: req.start_into,
            end_into: req.end_into,
        });
    }
    for line in &lines {
        draw_line(&mut pen, line);
    }
    for r in &shapes {
        for j in r.y..r.y + r.height {
            for i in r.x..r.x + r.width {
                pen.canvas.set(i, j, " ", 1);
            }
        }
        pen.label_blocks.rect(*r);
    }
    for (k, e) in layout.elements.iter().enumerate() {
        draw_box(&mut pen.canvas, glyphs, shapes[k], &box_form(e.shape));
    }
    for line in &lines {
        draw_ends(&mut pen, line);
    }
    for e in &layout.elements {
        headers.extend(element_text(&pen, e));
    }
    for t in &headers {
        draw_text(&mut pen.canvas, t.x, t.y, &t.text);
    }
    let mut truncated = false;
    for line in &lines {
        truncated |= relation_label(&mut pen, line, &line_cells);
    }
    Ok(Drawn {
        text: finish(&pen.canvas, None, None, None),
        truncated,
    })
}

const WHAT: [(&str, &str); 4] = [
    (
        "style",
        "colours ($bgColor, $fontColor, $borderColor, $textColor, $lineColor)",
    ),
    ("offset", "label offsets ($offsetX, $offsetY)"),
    ("tooltip", "relation descriptions (the SVG tooltip)"),
    ("accessibility", "accTitle and accDescr"),
];

fn given(values: &[Option<&str>]) -> bool {
    values
        .iter()
        .any(|v| v.is_some_and(|v| !js_trim(v).is_empty()))
}

/// The warnings for one drawing of `model`: only items the layout drew count.
pub fn ascii_warnings(model: &C4Model, layout: &C4Layout) -> Vec<Diagnostic> {
    let mut found = [false; 3];
    let colours = |b: &crate::model::Bag| {
        given(&[
            b.field("bgColor"),
            b.field("fontColor"),
            b.field("borderColor"),
        ])
    };
    for b in &layout.boundaries {
        found[0] |= colours(&model.boundaries[b.index]);
    }
    for e in &layout.elements {
        found[0] |= colours(&model.elements[e.index]);
    }
    for r in &layout.relations {
        let rel = &model.relations[r.index];
        found[0] |= given(&[rel.field("textColor"), rel.field("lineColor")]);
        found[1] |= rel.offset_x.unwrap_or(0.0) != 0.0 || rel.offset_y.unwrap_or(0.0) != 0.0;
        found[2] |= given(&[rel.field("descr")]);
    }
    let add = |k: usize| {
        Diagnostic::warning(
            "ASCII_DROPPED",
            format!("Text output has no {}; dropped.", WHAT[k].1),
            Range::default(),
        )
    };
    let mut out: Vec<Diagnostic> = (0..3).filter(|&k| found[k]).map(add).collect();
    if given(&[Some(&model.acc_title), Some(&model.acc_descr)]) {
        out.push(add(3));
    }
    out
}

/// c4-beta's: `style` statements whose colours or line apply to something the layout drew,
/// the legend the layout left out, and `accTitle` and `accDescr`. A relation's description is
/// its label, so no tooltip.
pub fn ascii_warnings_beta(model: &crate::C4BetaModel, layout: &C4Layout) -> Vec<Diagnostic> {
    let boundaries: Vec<&crate::BetaElement> =
        model.elements.iter().filter(|e| e.boundary).collect();
    let mut drawn: Vec<(Option<&str>, &[String])> = Vec::new();
    for e in &layout.elements {
        let el = &model.elements[e.index];
        drawn.push((Some(el.kind), &el.tags));
    }
    for b in &layout.boundaries {
        let el = boundaries[b.index];
        drawn.push((Some(el.kind), &el.tags));
    }
    for r in &layout.relations {
        drawn.push((None, &model.relations[r.index].tags));
    }
    let styled = model.styles.iter().any(|st| {
        st.entries
            .iter()
            .any(|(k, _)| matches!(k.as_str(), "fill" | "stroke" | "color" | "line"))
            && drawn
                .iter()
                .any(|(kind, tags)| *kind == Some(st.target.as_str()) || tags.contains(&st.target))
    });
    let add = |what: &str| {
        Diagnostic::warning(
            "ASCII_DROPPED",
            format!("Text output has no {what}; dropped."),
            Range::default(),
        )
    };
    let mut out = Vec::new();
    if styled {
        out.push(add(WHAT[0].1));
    }
    if layout.legend_dropped {
        out.push(add("legend (its swatches key colours)"));
    }
    if given(&[
        Some(model.acc_title.as_str()),
        Some(model.acc_descr.as_str()),
    ]) {
        out.push(add(WHAT[3].1));
    }
    out
}
