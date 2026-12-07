// Ported from @mermaid-js/diagram-usecase 13.0.0-alpha.1, `src/ascii/draw.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Draws a use case diagram laid out in cells: boundary frames with the title on the top
//! border, relationship and note lines, their labels, then the nodes (actors as a three-line
//! figure, use cases as boxes whose label rows read `( label )`, notes, JSON tables), the end
//! markers and tees, and the front-matter title on the first lines.

use naiad_core::theme::Theme;
use std::collections::HashMap;

use naiad_core::ascii::{
    BoxForm, BoxOptions, Canvas, Cell, CellRect, Charset, DOWN, DX, DY, Dir, Glyphs, LEFT, RIGHT,
    UP, arm_of, cell_dir, cell_rect, draw_box, draw_tee, draw_text, finish, glyph_for, into,
    route_cells, side_of,
};
use naiad_core::layout::{LayoutModel, LayoutModelEdge, LayoutModelNode};
use naiad_core::text::LabelBox;

use crate::layout::{EdgeKind, EdgeView, Marker, NodeKind, NodeView, Prepared};

/// A canvas shifted by (dx, dy): the layout may put a self-loop or its label left of or
/// above cell 0.
struct Pen {
    canvas: Canvas,
    dx: i64,
    dy: i64,
}

impl Pen {
    fn get(&self, x: i64, y: i64) -> &str {
        self.canvas.get(x + self.dx, y + self.dy)
    }

    fn set(&mut self, x: i64, y: i64, g: &str) {
        self.canvas.set(x + self.dx, y + self.dy, g, 1);
    }

    fn draw(&mut self, x: i64, y: i64, g: &str) {
        self.canvas.draw(x + self.dx, y + self.dy, g);
    }

    fn text(&mut self, x: i64, y: i64, text: &str) {
        draw_text(&mut self.canvas, x + self.dx, y + self.dy, text);
    }

    fn rect(&self, r: CellRect) -> CellRect {
        CellRect {
            x: r.x + self.dx,
            y: r.y + self.dy,
            ..r
        }
    }

    fn boxed(&mut self, glyphs: &Glyphs, r: CellRect, form: BoxForm) {
        let r = self.rect(r);
        draw_box(
            &mut self.canvas,
            glyphs,
            r,
            &BoxOptions {
                form,
                ..BoxOptions::default()
            },
        );
    }

    fn tee(&mut self, glyphs: &Glyphs, x: i64, y: i64, out: Dir) {
        draw_tee(&mut self.canvas, glyphs, x + self.dx, y + self.dy, out, 1);
    }
}

fn rect_of(n: &LayoutModelNode) -> CellRect {
    cell_rect(n.x, n.y, n.width, n.height)
}

/// The actor's figure, the same in both charsets.
const FIGURE: [&str; 3] = [" O ", "/|\\", "/ \\"];

fn floor_half(v: f64) -> i64 {
    (v / 2.0).floor() as i64
}

/// Writes a label's lines centred in a `width`-cell-wide block from (x, y); a Markdown list
/// keeps its lines left aligned, with `-` for its bullets in the `ascii` charset.
fn write_label(pen: &mut Pen, label: &LabelBox, x: i64, y: i64, width: i64, glyphs: &Glyphs) {
    for (i, runs) in label.lines.iter().enumerate() {
        let mut text: String = runs.iter().map(|r| r.text.as_str()).collect();
        if glyphs.name == Charset::Ascii && label.left {
            let lead = text.len()
                - text
                    .trim_start_matches(naiad_core::preprocess::is_space)
                    .len();
            let rest = &text[lead..];
            if let Some(c) = rest.chars().next().filter(|c| *c == '•' || *c == '◦') {
                text = format!("{}-{}", &text[..lead], &rest[c.len_utf8()..]);
            }
        }
        let indent = label.indents.get(i).copied().unwrap_or(0.0) as i64;
        let at = if label.left {
            x + floor_half(width as f64 - label.width) + indent
        } else {
            x + floor_half(width as f64 - label.widths.get(i).copied().unwrap_or(0.0))
        };
        pen.text(at, y + i as i64, &text);
    }
}

/// One end of a line, for its marker or tee.
#[derive(Clone)]
struct End {
    node: String,
    cell: Cell,
    into: Dir,
    marker: Marker,
    dotted: bool,
    before: Option<Cell>,
}

fn draw_line(
    pen: &mut Pen,
    glyphs: &Glyphs,
    e: &EdgeView<'_>,
    route: &[Cell],
    placed: &LayoutModelEdge,
    ends: &mut Vec<End>,
) {
    let cells = route_cells(route);
    if cells.is_empty() {
        return;
    }
    let last = cells.len() - 1;
    let source_into = into(placed.ports.0);
    let target_into = into(placed.ports.1);
    let h = arm_of(LEFT, 1) | arm_of(RIGHT, 1);
    let v = arm_of(UP, 1) | arm_of(DOWN, 1);
    for (i, c) in cells.iter().enumerate() {
        let mut arms = 0u8;
        if i > 0 {
            arms |= arm_of(cell_dir(*c, cells[i - 1]), 1);
        }
        if i < last {
            arms |= arm_of(cell_dir(*c, cells[i + 1]), 1);
        }
        if i == 0 {
            arms |= arm_of(source_into, 1);
        }
        if i == last {
            arms |= arm_of(target_into, 1);
        }
        let mut glyph = glyph_for(arms, glyphs);
        if e.dotted && arms == h {
            glyph = Some(glyphs.dotted.h);
        }
        if e.dotted && arms == v {
            glyph = Some(glyphs.dotted.v);
        }
        if let Some(g) = glyph {
            pen.draw(c.x, c.y, g);
        }
    }
    let end = |i: usize, step: isize, d: Dir, node: &str, marker: Marker| {
        let far = i as isize + 2 * step;
        let before =
            (far >= 0 && (far as usize) < cells.len()).then(|| cells[(i as isize + step) as usize]);
        End {
            node: node.to_owned(),
            cell: cells[i],
            into: d,
            marker,
            dotted: e.dotted,
            before,
        }
    };
    ends.push(end(0, 1, source_into, &e.source, e.markers.0));
    ends.push(end(last, -1, target_into, &e.target, e.markers.1));
}

fn triangle(d: Dir) -> &'static str {
    match d {
        UP => "△",
        DOWN => "▽",
        LEFT => "◁",
        _ => "▷",
    }
}

fn marker_glyph(glyphs: &Glyphs, end: &End) -> Option<&'static str> {
    match end.marker {
        Marker::Point => Some(side_of(&glyphs.head, end.into)),
        Marker::Circle => Some(glyphs.circle),
        Marker::Cross => Some(glyphs.cross),
        Marker::Extension => Some(if glyphs.name == Charset::Unicode {
            triangle(end.into)
        } else {
            side_of(&glyphs.head, end.into)
        }),
        Marker::None => None,
    }
}

/// An end's marker; in the `ascii` charset a generalization is `|>`, its bar in the cell
/// before the head where the line runs straight into it.
fn draw_marker(pen: &mut Pen, glyphs: &Glyphs, end: &End) {
    let Some(head) = marker_glyph(glyphs, end) else {
        return;
    };
    pen.set(end.cell.x, end.cell.y, head);
    let Some(b) = end.before else {
        return;
    };
    if end.marker != Marker::Extension || glyphs.name == Charset::Unicode {
        return;
    }
    let d = end.into;
    if b.x + DX[d] != end.cell.x || b.y + DY[d] != end.cell.y {
        return;
    }
    let bar = if end.into == LEFT || end.into == RIGHT {
        glyphs.solid.v
    } else {
        glyphs.solid.h
    };
    pen.set(b.x, b.y, bar);
}

/// The border glyph where a line leaves a box; a use case's `(` or `)` stays.
fn tee(pen: &mut Pen, glyphs: &Glyphs, end: &End) {
    let d = end.into;
    let x = end.cell.x + DX[d];
    let y = end.cell.y + DY[d];
    if "()[]".contains(pen.get(x, y)) {
        return;
    }
    pen.tee(glyphs, x, y, naiad_core::ascii::opposite(end.into));
}

/// An end beside an actor, across: the line runs on through the blank cells of its row up
/// to the figure or the label it meets.
fn run_on_to_actor(pen: &mut Pen, glyphs: &Glyphs, end: &End, r: CellRect) -> End {
    if end.into != LEFT && end.into != RIGHT {
        return end.clone();
    }
    let y = end.cell.y;
    let blank = (r.x..r.x + r.width).all(|x| pen.get(x, y) == " ");
    if blank {
        return end.clone();
    }
    let dx = DX[end.into];
    let glyph = if end.dotted {
        glyphs.dotted.h
    } else {
        glyphs.solid.h
    };
    let mut cell = end.cell;
    let mut before = end.before;
    while pen.get(cell.x + dx, y) == " " {
        before = Some(cell);
        cell = Cell { x: cell.x + dx, y };
        pen.set(cell.x, y, glyph);
    }
    End {
        cell,
        before,
        ..end.clone()
    }
}

fn offset_in(r: CellRect, v: &NodeView<'_>) -> (i64, i64) {
    (
        r.x + floor_half(r.width as f64 - v.width),
        r.y + floor_half(r.height as f64 - v.height),
    )
}

fn draw_node(pen: &mut Pen, glyphs: &Glyphs, v: &NodeView<'_>, r: CellRect, pad: i64) {
    match &v.kind {
        NodeKind::Actor(a) => {
            let at = offset_in(r, v);
            let figure = r.x + naiad_core::jsnum::round((r.width as f64 - 3.0) / 2.0) as i64;
            for (i, row) in FIGURE.iter().enumerate() {
                pen.text(figure, at.1 + a.glyph_top as i64 + i as i64, row);
            }
            if let Some(st) = &a.stereotype {
                write_label(
                    pen,
                    st,
                    r.x,
                    at.1 + a.stereotype_top as i64,
                    r.width,
                    glyphs,
                );
            }
            write_label(
                pen,
                &a.label,
                r.x,
                at.1 + a.label_top as i64,
                r.width,
                glyphs,
            );
        }
        NodeKind::UseCase(u) => {
            let rect = !u.oval;
            pen.boxed(
                glyphs,
                r,
                if rect {
                    BoxForm::Square
                } else {
                    BoxForm::Rounded
                },
            );
            let top = r.y + floor_half(r.height as f64 - u.block.height);
            let right = r.x + r.width - 1;
            let rows = u.block.height.max(1.0) as i64;
            for y in top..top + rows {
                pen.set(r.x, y, if rect { "[" } else { "(" });
                pen.set(right, y, if rect { "]" } else { ")" });
            }
            let mut y = top;
            if let Some(st) = &u.stereotype {
                write_label(pen, st, r.x + 1, y, r.width - 2, glyphs);
                y += (st.height + u.stereotype_gap) as i64;
            }
            write_label(pen, &u.label, r.x + 1, y, r.width - 2, glyphs);
        }
        NodeKind::Json(j) => {
            pen.boxed(glyphs, r, BoxForm::Square);
            let right = r.x + r.width - 1;
            let bottom = r.y + r.height - 1;
            let top = r.y + floor_half(r.height as f64 - v.height);
            let border = j.border as i64;
            let title_top = top + border + floor_half(j.title_height - j.title.height);
            write_label(pen, &j.title, r.x + 1, title_top, r.width - 2, glyphs);
            if j.rows.is_empty() {
                return;
            }
            let rule = top + border + j.title_height as i64;
            for x in r.x..=right {
                let arms = (if x > r.x { arm_of(LEFT, 1) } else { 0 })
                    | (if x < right { arm_of(RIGHT, 1) } else { 0 });
                if let Some(g) = glyph_for(arms, glyphs) {
                    pen.draw(x, rule, g);
                }
            }
            let divider = r.x + border + j.key_width as i64;
            for y in rule..=bottom {
                let arms = (if y > rule { arm_of(UP, 1) } else { 0 })
                    | (if y < bottom { arm_of(DOWN, 1) } else { 0 });
                if let Some(g) = glyph_for(arms, glyphs) {
                    pen.draw(divider, y, g);
                }
            }
            for row in &j.rows {
                let y = top + row.top as i64 + floor_half(row.height - row.key.height.max(1.0));
                for (i, runs) in row.key.lines.iter().enumerate() {
                    let t: String = runs.iter().map(|r| r.text.as_str()).collect();
                    pen.text(r.x + border + pad, y + i as i64, &t);
                }
                for (i, runs) in row.value.lines.iter().enumerate() {
                    let t: String = runs.iter().map(|r| r.text.as_str()).collect();
                    pen.text(divider + 1 + pad, y + i as i64, &t);
                }
            }
        }
        NodeKind::Note(n) => {
            pen.boxed(glyphs, r, BoxForm::Square);
            let top = r.y + floor_half(r.height as f64 - n.label.height);
            write_label(pen, &n.label, r.x + 1, top, r.width - 2, glyphs);
        }
    }
}

/// How far the drawing reaches left of and above cell 0.
fn overhang(
    prepared: &Prepared<'_>,
    layout: &LayoutModel,
    edges: &HashMap<&str, &LayoutModelEdge>,
    routes: &HashMap<String, Vec<Cell>>,
) -> (i64, i64) {
    let mut x = 0i64;
    let mut y = 0i64;
    let mut see = |rx: i64, ry: i64| {
        x = x.min(rx);
        y = y.min(ry);
    };
    for n in &layout.nodes {
        let r = rect_of(n);
        see(r.x, r.y);
    }
    for g in &layout.groups {
        let r = cell_rect(g.x, g.y, g.width, g.height);
        see(r.x, r.y);
    }
    for route in routes.values() {
        for p in route {
            see(p.x, p.y);
        }
    }
    for e in &prepared.edges {
        let Some(at) = edges.get(e.id.as_str()).and_then(|p| p.label) else {
            continue;
        };
        let (EdgeKind::Relation(_), Some(label)) = (e.kind, &e.label) else {
            continue;
        };
        let r = cell_rect(at.x, at.y, label.width, label.height.max(1.0));
        see(r.x - 1, r.y);
    }
    (-x, -y)
}

/// Draws a cell layout. `routes` are the repaired routes in cell indices.
// Upstream passes these as one options object.
#[allow(clippy::too_many_arguments)]
pub fn draw_usecase(
    prepared: &Prepared<'_>,
    layout: &LayoutModel,
    routes: &HashMap<String, Vec<Cell>>,
    glyphs: &Glyphs,
    title: Option<&str>,
    max_width: Option<u32>,
    pad: i64,
    theme: &Theme,
) -> String {
    let edges: HashMap<&str, &LayoutModelEdge> =
        layout.edges.iter().map(|e| (e.id.as_str(), e)).collect();
    let nodes: HashMap<&str, &LayoutModelNode> =
        layout.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let (dx, dy) = overhang(prepared, layout, &edges, routes);
    let mut pen = Pen {
        canvas: Canvas::new(),
        dx,
        dy,
    };
    let mut gaps = Vec::new();
    for g in &prepared.boundaries {
        let Some(placed) = layout.group(&g.id) else {
            continue;
        };
        pen.boxed(
            glyphs,
            cell_rect(placed.x, placed.y, placed.width, placed.height),
            BoxForm::Square,
        );
        if g.label.width == 0.0 {
            continue;
        }
        let at = cell_rect(
            placed.title.x,
            placed.title.y,
            g.label.width,
            g.label.height.max(1.0),
        );
        write_label(&mut pen, &g.label, at.x, at.y, at.width, glyphs);
        gaps.push((at.x - 1, at.y));
        gaps.push((at.x + at.width, at.y));
    }
    let mut ends = Vec::new();
    for e in &prepared.edges {
        let (Some(placed), Some(route)) = (edges.get(e.id.as_str()), routes.get(&e.id)) else {
            continue;
        };
        draw_line(&mut pen, glyphs, e, route, placed, &mut ends);
    }
    for (x, y) in gaps {
        if pen.get(x, y) == glyphs.solid.h {
            pen.set(x, y, " ");
        }
    }
    for e in &prepared.edges {
        let Some(at) = edges.get(e.id.as_str()).and_then(|p| p.label) else {
            continue;
        };
        let (EdgeKind::Relation(_), Some(label)) = (e.kind, &e.label) else {
            continue;
        };
        if label.width == 0.0 {
            continue;
        }
        let r = cell_rect(at.x, at.y, label.width, label.height.max(1.0));
        for y in r.y..r.y + r.height {
            for x in r.x - 1..=r.x + r.width {
                pen.set(x, y, " ");
            }
        }
        write_label(&mut pen, label, r.x, r.y, r.width, glyphs);
    }
    for v in &prepared.nodes {
        if let Some(placed) = nodes.get(v.id.as_str()) {
            draw_node(&mut pen, glyphs, v, rect_of(placed), pad);
        }
    }
    let views: HashMap<&str, &NodeView<'_>> =
        prepared.nodes.iter().map(|v| (v.id.as_str(), v)).collect();
    for placed in &ends {
        let node = nodes.get(placed.node.as_str());
        let actor = views
            .get(placed.node.as_str())
            .is_some_and(|v| matches!(v.kind, NodeKind::Actor(_)));
        let end = match node {
            Some(n) if actor => run_on_to_actor(&mut pen, glyphs, placed, rect_of(n)),
            _ => placed.clone(),
        };
        if end.marker != Marker::None {
            draw_marker(&mut pen, glyphs, &end);
        } else if !actor {
            tee(&mut pen, glyphs, &end);
        }
    }
    finish(&pen.canvas, title, max_width, Some(theme))
}
