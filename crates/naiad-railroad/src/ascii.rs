// Ported from @mermaid-js/diagram-railroad 13.0.0-alpha.1, `src/ascii.ts`, `src/ascii/draw.ts`
// and `src/ascii/warnings.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Draws a railroad layout laid out in cells on the text grid: each primitive in the cells it
//! passes through, a point being a cell's centre. Track is drawn as arms, so where tracks meet
//! the arms join and a lone corner of track is a rounded one. Boxes are drawn first: the
//! track's arm on a border makes the tee where it enters and leaves.

use std::collections::HashMap;

use naiad_core::ascii::{
    BoxForm, BoxOptions, Canvas, CellRect, Charset, DOWN, Dir, Glyphs, LEFT, MAX_CELLS, RIGHT,
    Stroke, UP, arm_of, cell_width, draw_box, draw_text, glyph_for,
};
use naiad_core::preprocess::js_trim;
use naiad_core::{Diagnostic, Range};

use crate::config::{COLOUR_KEYS, DEFAULTS, LENGTH_KEYS, RailroadConfig, config_length};
use crate::layout::{Placed, Point, RailroadLayout, RuleLayout, Segment, Track, cell_text};
use crate::model::RailroadModel;

/// A light arm.
const LIGHT: u8 = 1;

/// The drawing is too large to draw as text (a naiad-only limit).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooLarge;

/// The arms of the track by cell, in the order first drawn, and the cells a corner turns in.
#[derive(Default)]
struct Arms {
    cells: Vec<(i64, i64, u8)>,
    at: HashMap<(i64, i64), usize>,
    turns: std::collections::HashSet<(i64, i64)>,
}

impl Arms {
    fn add(&mut self, x: i64, y: i64, d: Dir) {
        let arm = arm_of(d, LIGHT);
        match self.at.get(&(x, y)) {
            Some(&i) => self.cells[i].2 |= arm,
            None => {
                self.at.insert((x, y), self.cells.len());
                self.cells.push((x, y, arm));
            }
        }
    }

    fn paint(&self, canvas: &mut Canvas, glyphs: &Glyphs) {
        let r = glyphs.rounded;
        let corners = [
            (arm_of(RIGHT, LIGHT) | arm_of(DOWN, LIGHT), r.tl),
            (arm_of(LEFT, LIGHT) | arm_of(DOWN, LIGHT), r.tr),
            (arm_of(UP, LIGHT) | arm_of(RIGHT, LIGHT), r.bl),
            (arm_of(UP, LIGHT) | arm_of(LEFT, LIGHT), r.br),
        ];
        for &(x, y, arms) in &self.cells {
            let corner = if self.turns.contains(&(x, y)) {
                corners.iter().find(|(a, _)| *a == arms).map(|(_, g)| *g)
            } else {
                None
            };
            if let Some(g) = corner.or_else(|| glyph_for(arms, glyphs)) {
                canvas.draw(x, y, g);
            }
        }
    }
}

fn towards(ax: i64, ay: i64, bx: i64, by: i64) -> Dir {
    if ay == by {
        if bx > ax { RIGHT } else { LEFT }
    } else if by > ay {
        DOWN
    } else {
        UP
    }
}

fn line(arms: &mut Arms, (ax, ay): (i64, i64), (bx, by): (i64, i64)) {
    if ax == bx && ay == by {
        return;
    }
    let d = towards(ax, ay, bx, by);
    let back = towards(bx, by, ax, ay);
    let steps = (bx - ax).abs() + (by - ay).abs();
    let (dx, dy) = ((bx - ax).signum(), (by - ay).signum());
    for i in 0..=steps {
        let (x, y) = (ax + i * dx, ay + i * dy);
        if i < steps {
            arms.add(x, y, d);
        }
        if i > 0 {
            arms.add(x, y, back);
        }
    }
}

fn cell(p: Point, dy: f64) -> (i64, i64) {
    (p.x.floor() as i64, (p.y - dy).floor() as i64)
}

fn arc(arms: &mut Arms, p: Point, q: Point, sweep: bool, dy: f64) {
    let cross = |c: Point| (p.x - c.x) * (q.y - c.y) - (p.y - c.y) * (q.x - c.x);
    let first = Point { x: p.x, y: q.y };
    let corner = if (cross(first) > 0.0) == sweep {
        Point { x: q.x, y: p.y }
    } else {
        first
    };
    let c = cell(corner, dy);
    line(arms, cell(p, dy), c);
    line(arms, c, cell(q, dy));
    arms.turns.insert(c);
}

fn path(arms: &mut Arms, p: &Track, ox: f64, oy: f64, dy: f64) {
    let mut from = Point {
        x: p.start.x + ox,
        y: p.start.y + oy,
    };
    for s in &p.segments {
        let e = s.end();
        let to = Point {
            x: e.x + ox,
            y: e.y + oy,
        };
        match *s {
            Segment::Arc { sweep, .. } => arc(arms, from, to, sweep, dy),
            Segment::Line(_) => line(arms, cell(from, dy), cell(to, dy)),
        }
        from = to;
    }
}

fn frame(canvas: &mut Canvas, stroke: &Stroke, x0: i64, y0: i64, x1: i64, y1: i64) {
    for x in x0 + 1..x1 {
        canvas.draw(x, y0, stroke.h);
        canvas.draw(x, y1, stroke.h);
    }
    for y in y0 + 1..y1 {
        canvas.draw(x0, y, stroke.v);
        canvas.draw(x1, y, stroke.v);
    }
    canvas.draw(x0, y0, stroke.tl);
    canvas.draw(x1, y0, stroke.tr);
    canvas.draw(x0, y1, stroke.bl);
    canvas.draw(x1, y1, stroke.br);
}

fn leaf(canvas: &mut Canvas, glyphs: &Glyphs, e: &Placed, ox: f64, oy: f64, dy: f64) {
    let Some(b) = &e.leaf else { return };
    let r = b.rect;
    let (x0, y0) = cell(
        Point {
            x: ox + r.x,
            y: oy + r.y,
        },
        dy,
    );
    let (x1, y1) = cell(
        Point {
            x: ox + r.x + r.width,
            y: oy + r.y + r.height,
        },
        dy,
    );
    let rect = CellRect {
        x: x0,
        y: y0,
        width: x1 - x0 + 1,
        height: y1 - y0 + 1,
    };
    if e.kind == "special" {
        frame(canvas, &glyphs.dotted, x0, y0, x1, y1);
    } else if e.kind == "nonterminal" || glyphs.name == Charset::Unicode {
        let form = if e.kind == "terminal" {
            BoxForm::Rounded
        } else {
            BoxForm::Square
        };
        draw_box(
            canvas,
            glyphs,
            rect,
            &BoxOptions {
                form,
                ..BoxOptions::default()
            },
        );
    } else {
        let stroke = Stroke {
            tl: "/",
            tr: "\\",
            bl: "\\",
            br: "/",
            ..glyphs.solid
        };
        frame(canvas, &stroke, x0, y0, x1, y1);
    }
    let Some(t) = &e.text else { return };
    let text = cell_text(&t.text);
    let (_, row) = cell(
        Point {
            x: 0.0,
            y: oy + t.y,
        },
        dy,
    );
    let inner = rect.width - 2;
    let pad = ((inner - cell_width(&text) as i64) as f64 / 2.0)
        .floor()
        .max(0.0) as i64;
    draw_text(canvas, x0 + 1 + pad, row, &text);
}

fn rule(canvas: &mut Canvas, arms: &mut Arms, glyphs: &Glyphs, r: &RuleLayout, dy: f64) {
    let (rx, ry) = (r.origin.x, r.origin.y);
    let d = &r.definition;
    let mut stack = vec![(d, rx + d.x, ry + d.y)];
    while let Some((e, ox, oy)) = stack.pop() {
        leaf(canvas, glyphs, e, ox, oy, dy);
        for p in &e.paths {
            path(arms, p, ox, oy, dy);
        }
        for c in e.children.iter().rev() {
            stack.push((c, ox + c.x, oy + c.y));
        }
    }
    path(arms, &r.lead_in, rx, ry, dy);
    path(arms, &r.lead_out, rx, ry, dy);
}

/// The text of `layout` (in cells) with `glyphs`.
///
/// # Errors
///
/// [`TooLarge`] when the drawing would have more than [`MAX_CELLS`] cells.
pub fn draw_railroad(layout: &RailroadLayout, glyphs: &Glyphs) -> Result<String, TooLarge> {
    let cells = layout.bounds.width.max(0.0) * layout.bounds.height.max(0.0);
    if cells.is_nan() || cells > MAX_CELLS {
        return Err(TooLarge);
    }
    let mut canvas = Canvas::new();
    let mut arms = Arms::default();
    // The diagram's top padding is no row of text: the first rule starts on the first line.
    let dy = layout.rules.first().map_or(0.0, |r| r.origin.y);
    for r in &layout.rules {
        rule(&mut canvas, &mut arms, glyphs, r, dy);
    }
    arms.paint(&mut canvas, glyphs);
    for r in &layout.rules {
        let (rx, ry) = (r.origin.x, r.origin.y);
        let (nx, ny) = cell(
            Point {
                x: rx + r.label.x,
                y: ry + r.label.y,
            },
            dy,
        );
        draw_text(&mut canvas, nx, ny, &cell_text(&r.label.text));
        for m in [r.start, r.end] {
            let (mx, my) = cell(
                Point {
                    x: rx + m.cx,
                    y: ry + m.cy,
                },
                dy,
            );
            canvas.set(mx, my, glyphs.circle, 1);
        }
    }
    Ok(canvas.to_string())
}

/// The warnings for one drawing of `model` with `config` (`asciiWarnings`).
pub fn ascii_warnings(model: &RailroadModel, config: &RailroadConfig) -> Vec<Diagnostic> {
    let style: Vec<&str> = COLOUR_KEYS
        .iter()
        .map(|(k, _)| *k)
        .chain(["fontFamily", "fontSize"])
        .filter(|k| config.get(k).is_some())
        .collect();
    let defaults = [
        DEFAULTS.padding,
        DEFAULTS.vertical_separation,
        DEFAULTS.horizontal_separation,
        DEFAULTS.arc_radius,
        DEFAULTS.marker_radius,
        DEFAULTS.stroke_width,
    ];
    let lengths: Vec<&str> = LENGTH_KEYS
        .iter()
        .zip(defaults)
        .filter(|(k, d)| config.get(k).is_some_and(|v| config_length(v) != Some(*d)))
        .map(|(k, _)| *k)
        .collect();
    let mut out = Vec::new();
    for (keys, what) in [
        (style, "colours or fonts"),
        (lengths, "px lengths (text has its own)"),
    ] {
        if keys.is_empty() {
            continue;
        }
        let named: Vec<String> = keys.iter().map(|k| format!("railroad.{k}")).collect();
        out.push(Diagnostic::warning(
            "ASCII_DROPPED",
            format!("Text output has no {what}; {} dropped.", named.join(", ")),
            Range::default(),
        ));
    }
    if model.has_acc
        || !js_trim(&model.acc_title).is_empty()
        || !js_trim(&model.acc_descr).is_empty()
    {
        out.push(Diagnostic::warning(
            "ASCII_DROPPED",
            "Text output has no accTitle and accDescr; dropped.",
            Range::default(),
        ));
    }
    out
}
