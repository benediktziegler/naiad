// Ported from @mermaid-js/diagram-sequence 13.0.0-alpha.1, `src/ascii/draw.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// Two forms follow mermaid-ascii's sequence renderer (Alexander Grooff, pkg/sequence/charset.go
// at 5a9df15), as upstream says: an activation drawn as the lifeline made heavy, and the async
// heads `(` and `)`. No code is taken from it.

//! Draws a sequence layout computed in cells onto the text grid: participant boxes with their
//! lifelines, activation bars as heavy lifelines, fragment frames with the keyword tab on the
//! top border and dashed section dividers, message lines with their heads, self loops, notes
//! as boxes, and every label last so lines never cut through text.

use std::collections::HashMap;

use naiad_core::ascii::{
    BoxOptions, Canvas, CellRect, Charset, DOWN, Dir, Glyphs, LEFT, RIGHT, UP, arm_of, cell_width,
    draw_box, draw_text, glyph_for, side_of,
};
use naiad_core::text::LabelBox;

use super::symbol_form;
use crate::layout::{
    MessageLayout, ParticipantLayout, Placed, Rect, SelfLoop, SequenceLayout,
    arrow_heads as arrow_heads_of,
};

/// The cell a head is drawn as: a half head is a harpoon, barb up or down.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Head {
    Arrow,
    Open,
    Cross,
    Top,
    Bottom,
}

fn head_of(h: Option<&str>) -> Option<Head> {
    Some(match h? {
        "arrow" => Head::Arrow,
        "open" => Head::Open,
        "cross" => Head::Cross,
        "solidTop" | "stickTop" => Head::Top,
        "solidBottom" | "stickBottom" => Head::Bottom,
        _ => return None,
    })
}

/// Heads the glyph sets have no entry for: the async head (as mermaid-ascii draws it) and the
/// half heads as harpoons; ASCII has only `<` and `>`.
fn head_glyph(glyphs: &Glyphs, head: Head, d: Dir) -> &'static str {
    let left = d == LEFT;
    match head {
        Head::Arrow => side_of(&glyphs.head, d),
        Head::Cross => glyphs.cross,
        Head::Open => {
            if left {
                "("
            } else {
                ")"
            }
        }
        Head::Top | Head::Bottom if glyphs.name == Charset::Unicode => {
            match (head == Head::Top, left) {
                (true, true) => "↼",
                (true, false) => "⇀",
                (false, true) => "↽",
                (false, false) => "⇁",
            }
        }
        Head::Top | Head::Bottom => side_of(&glyphs.head, d),
    }
}

#[derive(Clone, Copy)]
struct At {
    x: i64,
    y: i64,
}

fn dir_of(a: At, b: At) -> Dir {
    if b.x != a.x {
        if b.x > a.x { RIGHT } else { LEFT }
    } else if b.y > a.y {
        DOWN
    } else {
        UP
    }
}

/// Draws a run of cells as one line: each cell gets arms to its neighbours, the ends also the
/// arm that carries the line on, so a straight run is `─` to the end and a turn is a corner.
fn draw_run(canvas: &mut Canvas, glyphs: &Glyphs, cells: &[At], dotted: bool) {
    let Some(last) = cells.len().checked_sub(1) else {
        return;
    };
    let h = arm_of(LEFT, 1) | arm_of(RIGHT, 1);
    let v = arm_of(UP, 1) | arm_of(DOWN, 1);
    for (i, &c) in cells.iter().enumerate() {
        let mut arms = 0;
        if i > 0 {
            arms |= arm_of(dir_of(c, cells[i - 1]), 1);
        }
        if i < last {
            arms |= arm_of(dir_of(c, cells[i + 1]), 1);
        }
        if i == 0 && last > 0 {
            arms |= arm_of(dir_of(cells[1], c), 1);
        }
        if i == last && last > 0 {
            arms |= arm_of(dir_of(cells[last - 1], c), 1);
        }
        if last == 0 {
            arms = h;
        }
        let mut glyph = glyph_for(arms, glyphs);
        if dotted && arms == h {
            glyph = Some(glyphs.dotted.h);
        }
        if dotted && arms == v {
            glyph = Some(glyphs.dotted.v);
        }
        if let Some(g) = glyph
            && !g.is_empty()
        {
            canvas.draw(c.x, c.y, g);
        }
    }
}

/// A one-armed stub merged into the line glyph at a cell: a lifeline becomes a tee.
fn stub(canvas: &mut Canvas, glyphs: &Glyphs, x: i64, y: i64, d: Dir) {
    if canvas.get(x, y) == " " {
        return;
    }
    if let Some(g) = glyph_for(arm_of(d, 1), glyphs) {
        canvas.draw(x, y, g);
    }
}

fn row(x1: i64, x2: i64, y: i64) -> Vec<At> {
    if x2 >= x1 {
        (x1..=x2).map(|x| At { x, y }).collect()
    } else {
        (x2..=x1).rev().map(|x| At { x, y }).collect()
    }
}

fn column(x: i64, y1: i64, y2: i64) -> Vec<At> {
    (y1..=y2).map(|y| At { x, y }).collect()
}

fn text_of(label: &LabelBox, i: usize) -> String {
    label
        .lines
        .get(i)
        .map(|l| l.iter().map(|r| r.text.as_str()).collect())
        .unwrap_or_default()
}

/// A placed label in canvas cells.
struct Label {
    x: i64,
    y: i64,
    width: i64,
    text: LabelBox,
}

/// Writes each line of a placed label in the label's width, aligned as `align` says.
fn write_label(canvas: &mut Canvas, p: &Label, align: &str) {
    for i in 0..p.text.lines.len() {
        let line = text_of(&p.text, i);
        let room = p.width - cell_width(&line) as i64;
        let x = match align {
            "left" => p.x,
            "right" => p.x + room,
            _ => p.x + room.div_euclid(2),
        };
        draw_text(canvas, x, p.y + i as i64, &line);
    }
}

/// Writes a label's lines centred in a row band `x … x + width − 1`, from row `y`.
fn write_centred(canvas: &mut Canvas, label: &LabelBox, x: i64, width: i64, y: i64) {
    for i in 0..label.lines.len() {
        let line = text_of(label, i);
        let at = x + (width - cell_width(&line) as i64).div_euclid(2);
        draw_text(canvas, at, y + i as i64, &line);
    }
}

/// The first column from which `length` cells of row `y` up to `to` are plain border.
fn plain_run(
    canvas: &Canvas,
    glyphs: &Glyphs,
    from: i64,
    to: i64,
    y: i64,
    length: i64,
) -> Option<i64> {
    let mut run = 0;
    for x in from..=to {
        run = if canvas.get(x, y) == glyphs.solid.h {
            run + 1
        } else {
            0
        };
        if run == length {
            return Some(x - length + 1);
        }
    }
    None
}

/// Clears a rectangle's cells to spaces (what a filled SVG shape hides).
fn clear(canvas: &mut Canvas, r: CellRect) {
    for y in r.y..r.y + r.height {
        for x in r.x..r.x + r.width {
            canvas.set(x, y, " ", 1);
        }
    }
}

/// Writes `text` on a frame's top border from column `x`, with a space either side
/// (`┌─ text ──┐`) where that leaves the corners `left` and `right` standing.
fn on_border(canvas: &mut Canvas, x: i64, y: i64, text: &str, left: i64, right: i64) {
    if x - 1 > left {
        canvas.set(x - 1, y, " ", 1);
    }
    let end = draw_text(canvas, x, y, text);
    if end < right {
        canvas.set(end, y, " ", 1);
    }
}

/// A label to write once every line is drawn.
enum Deferred {
    Label(Label, &'static str),
    Border {
        x: i64,
        y: i64,
        text: String,
        left: i64,
        right: i64,
    },
    Text {
        x: i64,
        y: i64,
        text: String,
    },
    Keyword {
        x: i64,
        y: i64,
        right: i64,
        text: String,
    },
}

struct Drawing<'l> {
    layout: &'l SequenceLayout,
    glyphs: &'l Glyphs,
    message_align: &'static str,
    note_align: &'static str,
    canvas: Canvas,
    labels: Vec<Deferred>,
    columns: HashMap<&'l str, &'l ParticipantLayout>,
    // Layout coordinates may be negative (a box's margin left of the first column).
    dx: i64,
    dy: i64,
}

fn int(v: f64) -> i64 {
    v as i64
}

impl Drawing<'_> {
    fn rect(&self, r: &Rect) -> CellRect {
        CellRect {
            x: int(r.x) + self.dx,
            y: int(r.y) + self.dy,
            width: int(r.width),
            height: int(r.height),
        }
    }

    fn at(&self, p: &Placed) -> Label {
        Label {
            x: int(p.x) + self.dx,
            y: int(p.y) + self.dy,
            width: int(p.width),
            text: p.text.clone(),
        }
    }

    fn draw(mut self) -> String {
        self.boxes();
        self.lifelines();
        self.fragments();
        self.activations();
        for m in &self.layout.messages {
            self.message(m);
        }
        self.notes();
        self.participants();
        if let Some(title) = &self.layout.title {
            let label = self.at(title);
            self.labels.push(Deferred::Label(label, "center"));
        }
        let glyphs = self.glyphs;
        for label in std::mem::take(&mut self.labels) {
            let canvas = &mut self.canvas;
            match label {
                Deferred::Label(l, align) => write_label(canvas, &l, align),
                Deferred::Border {
                    x,
                    y,
                    text,
                    left,
                    right,
                } => on_border(canvas, x, y, &text, left, right),
                Deferred::Text { x, y, text } => {
                    draw_text(canvas, x, y, &text);
                }
                Deferred::Keyword { x, y, right, text } => {
                    // The keyword goes on the first stretch of plain border it fits, so the
                    // lifeline crossings (`┼`) stay; on none, right after the corner.
                    let at = plain_run(
                        canvas,
                        glyphs,
                        x + 1,
                        right - 1,
                        y,
                        cell_width(&text) as i64 + 2,
                    );
                    on_border(canvas, at.unwrap_or(x + 1) + 1, y, &text, x, right);
                }
            }
        }
        self.canvas.to_string()
    }

    fn boxes(&mut self) {
        for b in &self.layout.boxes {
            let r = self.rect(&b.rect);
            draw_box(&mut self.canvas, self.glyphs, r, &BoxOptions::default());
            if let Some(label) = &b.label {
                let label = self.at(label);
                let right = r.x + r.width - 1;
                // Centred in the box as drawn, which may be narrower than the label's own room.
                let first = text_of(&label.text, 0);
                let x = (r.x + 1).max(r.x + (r.width - cell_width(&first) as i64).div_euclid(2));
                self.labels.push(Deferred::Border {
                    x,
                    y: r.y,
                    text: first,
                    left: r.x,
                    right,
                });
                for i in 1..label.text.lines.len() {
                    self.labels.push(Deferred::Text {
                        x: label.x,
                        y: label.y + i as i64,
                        text: text_of(&label.text, i),
                    });
                }
            }
        }
    }

    fn lifelines(&mut self) {
        for p in &self.layout.participants {
            let x = int(p.lifeline.x) + self.dx;
            for y in int(p.lifeline.y1) + self.dy..int(p.lifeline.y2) + self.dy {
                self.canvas.draw(x, y, self.glyphs.dotted.v);
            }
        }
    }

    // A bar is the lifeline drawn heavy from its first row to its last: a bar on a bar is one
    // column to the right, as v12 offsets it.
    fn activations(&mut self) {
        let heavy = glyph_for(arm_of(UP, 2) | arm_of(DOWN, 2), self.glyphs).unwrap_or("|");
        for a in &self.layout.activations {
            let x = int(a.rect.x + a.rect.width) - 1 + self.dx;
            // Only the lifeline turns heavy: a frame border the bar starts or ends on stays.
            for y in int(a.rect.y) + self.dy..=int(a.rect.y + a.rect.height) + self.dy {
                let here = self.canvas.get(x, y);
                if here == " " || here == self.glyphs.dotted.v || here == heavy {
                    self.canvas.set(x, y, heavy, 1);
                }
            }
        }
    }

    fn fragments(&mut self) {
        let glyphs = self.glyphs;
        for f in &self.layout.fragments {
            // A frame's edges are lines between cells: its border takes the cells on them, so
            // the last row and column it holds (a message line, a lifeline) stay inside.
            let mut r = self.rect(&f.rect);
            r.width += 1;
            r.height += 1;
            draw_box(&mut self.canvas, glyphs, r, &BoxOptions::default());
            let right = r.x + r.width - 1;
            for s in &f.sections {
                let y = int(s.y) + self.dy;
                if r.width > 2 {
                    draw_run(&mut self.canvas, glyphs, &row(r.x + 1, right - 1, y), true);
                }
                stub(&mut self.canvas, glyphs, r.x, y, RIGHT);
                stub(&mut self.canvas, glyphs, right, y, LEFT);
                if let Some(label) = &s.label {
                    let label = self.at(label);
                    self.labels.push(Deferred::Label(label, "center"));
                }
            }
            self.labels.push(Deferred::Keyword {
                x: r.x,
                y: r.y,
                right,
                text: text_of(&f.tab.text, 0),
            });
            if let Some(title) = &f.title {
                let title = self.at(title);
                self.labels.push(Deferred::Label(title, "center"));
            }
        }
    }

    fn message(&mut self, m: &MessageLayout) {
        match m.self_loop {
            Some(sl) => self.self_loop(m, sl),
            None => self.line(m),
        }
        // The layout put the sequence number in front of the label (`1. Hello`).
        if let Some(label) = &m.label {
            let label = self.at(label);
            self.labels.push(Deferred::Label(label, self.message_align));
        }
    }

    /// A self message: out along its row, down, and back to the lifeline.
    fn self_loop(&mut self, m: &MessageLayout, sl: SelfLoop) {
        let glyphs = self.glyphs;
        let y = int(m.y) + self.dy;
        let start_x = int(m.start_x) + self.dx;
        let (start, end) = arrow_heads_of(m.arrow);
        let (start, end) = (head_of(start), head_of(end));
        let right = int(sl.right) + self.dx;
        let bottom = int(sl.bottom) + self.dy;
        let lifeline = self
            .columns
            .get(m.from.as_str())
            .map_or(int(m.start_x) - 1, |p| int(p.lifeline.x))
            + self.dx;
        // A central circle sits on the lifeline; the loop leaves from the cell next to it.
        let first = if m.central.is_some() {
            lifeline + 1
        } else {
            start_x
        };
        let mut cells = row(first, right, y);
        for j in y + 1..=bottom {
            cells.push(At { x: right, y: j });
        }
        cells.extend(row(right - 1, first, bottom));
        draw_run(&mut self.canvas, glyphs, &cells, m.arrow.contains("dotted"));
        // `A()->>A` leaves from a circle, `A->>()A` comes back to one (mermaid-ascii: both rows).
        let from_circle = matches!(m.central, Some("from" | "both"));
        let to_circle = matches!(m.central, Some("to" | "both"));
        if from_circle {
            self.canvas.set(lifeline, y, glyphs.circle, 1);
        } else {
            stub(&mut self.canvas, glyphs, first - 1, y, RIGHT);
        }
        if to_circle {
            self.canvas.set(lifeline, bottom, glyphs.circle, 1);
        }
        if let Some(end) = end {
            self.canvas
                .set(first, bottom, head_glyph(glyphs, end, LEFT), 1);
        }
        if let Some(start) = start {
            self.canvas
                .set(first, y, head_glyph(glyphs, start, LEFT), 1);
        }
    }

    /// A message between two lifelines, with its heads and central circles.
    fn line(&mut self, m: &MessageLayout) {
        let glyphs = self.glyphs;
        let y = int(m.y) + self.dy;
        let start_x = int(m.start_x) + self.dx;
        let stop_x = int(m.stop_x) + self.dx;
        let dotted = m.arrow.contains("dotted");
        let (start, end) = arrow_heads_of(m.arrow);
        let (start, end) = (head_of(start), head_of(end));
        let d = if stop_x >= start_x { RIGHT } else { LEFT };
        let step = if d == RIGHT { 1 } else { -1 };
        let from = self.columns.get(m.from.as_str()).copied();
        let to = self.columns.get(m.to.as_str()).copied();
        let from_circle = matches!(m.central, Some("from" | "both"));
        let to_circle = matches!(m.central, Some("to" | "both"));
        // A circle sits on the lifeline, so the line runs from the cell next to it.
        let first = match from {
            Some(f) if from_circle => int(f.lifeline.x) + self.dx + step,
            _ => start_x,
        };
        draw_run(&mut self.canvas, glyphs, &row(first, stop_x, y), dotted);
        if !from_circle {
            stub(&mut self.canvas, glyphs, first - step, y, d);
        }
        if let Some(end) = end {
            self.canvas.set(stop_x, y, head_glyph(glyphs, end, d), 1);
        }
        if let Some(start) = start {
            let back = if d == RIGHT { LEFT } else { RIGHT };
            self.canvas
                .set(first, y, head_glyph(glyphs, start, back), 1);
        }
        if from_circle && let Some(f) = from {
            self.canvas
                .set(int(f.lifeline.x) + self.dx, y, glyphs.circle, 1);
        }
        if to_circle && let Some(t) = to {
            self.canvas
                .set(int(t.lifeline.x) + self.dx, y, glyphs.circle, 1);
        }
    }

    fn notes(&mut self) {
        let glyphs = self.glyphs;
        for n in &self.layout.notes {
            let r = self.rect(&n.rect);
            clear(&mut self.canvas, r);
            draw_box(&mut self.canvas, glyphs, r, &BoxOptions::default());
            // A box side the note spans is drawn through it (the layout keeps the text clear).
            for b in &self.layout.boxes {
                let bx = self.rect(&b.rect);
                for x in [bx.x, bx.x + bx.width - 1] {
                    if x > r.x && x < r.x + r.width - 1 {
                        draw_run(
                            &mut self.canvas,
                            glyphs,
                            &column(x, r.y, r.y + r.height - 1),
                            false,
                        );
                    }
                }
            }
            let label = self.at(&n.label);
            self.labels.push(Deferred::Label(label, self.note_align));
        }
    }

    fn participants(&mut self) {
        let glyphs = self.glyphs;
        for p in &self.layout.participants {
            let options = symbol_form(&p.kind).unwrap_or_default();
            let x = int(p.x) + self.dx;
            let lifeline = int(p.lifeline.x) + self.dx;
            let draw = |canvas: &mut Canvas, top: i64, joint: Dir| {
                let r = CellRect {
                    x,
                    y: top,
                    width: int(p.width),
                    height: int(p.height),
                };
                clear(canvas, r);
                draw_box(canvas, glyphs, r, &options);
                let border = if joint == DOWN {
                    top + r.height - 1
                } else {
                    top
                };
                let outside = if joint == DOWN {
                    border + 1
                } else {
                    border - 1
                };
                if canvas.get(lifeline, outside) != " "
                    && let Some(g) = glyph_for(arm_of(joint, 1), glyphs)
                {
                    canvas.draw(lifeline, border, g);
                }
                let rows = p.label.lines.len() as i64;
                write_centred(
                    canvas,
                    &p.label,
                    x,
                    r.width,
                    top + int(p.label_y) - rows.div_euclid(2),
                );
            };
            draw(&mut self.canvas, int(p.top) + self.dy, DOWN);
            if let Some(bottom) = p.bottom {
                draw(&mut self.canvas, int(bottom) + self.dy, UP);
            }
        }
    }
}

/// Whether a character is JavaScript's `\s`.
fn js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

/// Draws a sequence layout in cells. Returns the text: `\n` line ends, no trailing spaces, the
/// empty margin around the drawing trimmed, and `title` (the front-matter title, when the
/// diagram has no `title` statement of its own) centred on the first line.
pub fn draw_sequence(
    layout: &SequenceLayout,
    glyphs: &Glyphs,
    title: Option<&str>,
    message_align: &'static str,
    note_align: &'static str,
) -> String {
    let drawing = Drawing {
        layout,
        glyphs,
        message_align,
        note_align,
        canvas: Canvas::new(),
        labels: Vec::new(),
        columns: layout
            .participants
            .iter()
            .map(|p| (p.id.as_str(), p))
            .collect(),
        dx: -int(layout.bounds.x),
        dy: -int(layout.bounds.y),
    };
    let text = drawing.draw();
    let mut lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
    let blank = lines.iter().take_while(|l| l.is_empty()).count();
    lines.drain(..blank);
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    // The leading whitespace every drawn line shares (all of it in the BMP, so a count of
    // chars is a count of UTF-16 units).
    // `search(/\S/)` is -1 on a line of whitespace only, which keeps every line as it is.
    let margin = lines
        .iter()
        .filter(|l| !l.is_empty())
        .map(|l| {
            l.chars()
                .position(|c| !js_space(c))
                .map_or(-1, |i| i as i64)
        })
        .min();
    if let Some(margin) = margin
        && margin > 0
    {
        let margin = margin as usize;
        lines = lines
            .into_iter()
            .map(|l| l.chars().skip(margin).collect())
            .collect();
    }
    if let Some(text) = title
        .map(naiad_core::preprocess::js_trim)
        .filter(|t| !t.is_empty())
    {
        let width = lines.iter().map(|l| cell_width(l)).max().unwrap_or(0) as i64;
        let mut out = Canvas::new();
        draw_text(
            &mut out,
            0.max((width - cell_width(text) as i64).div_euclid(2)),
            0,
            text,
        );
        lines.splice(0..0, [out.to_string(), String::new()]);
    }
    lines.join("\n")
}
