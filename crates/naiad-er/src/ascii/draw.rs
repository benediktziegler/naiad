// Ported from @mermaid-js/diagram-er 13.0.0-alpha.2, `src/ascii/draw.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Draws an ER diagram laid out in cells onto the text grid: subgraph frames outermost first
//! with the title on the top border, relationship lines (solid when identifying, dotted
//! otherwise), their labels, entity tables, tees where lines leave a box, the crow's-foot marks
//! at each end and the front-matter title on the first line.

use naiad_core::theme::Theme;
use std::collections::HashMap;

use naiad_core::ascii::{
    BoxOptions, Canvas, Cell, CellRect, DOWN, DX, DY, Dir, Glyphs, LEFT, RIGHT, UP, arm_of,
    cell_dir, cell_rect, draw_box, draw_tee, draw_text, finish, glyph_for, into, opposite,
    route_cells, side_of,
};
use naiad_core::layout::{LayoutModel, LayoutModelEdge, LayoutModelGroup, LayoutModelNode, Side};
use naiad_core::text::LabelBox;

use crate::layout::{EdgeView, EntityView, Prepared};

fn text_of(label: &LabelBox, line: usize) -> String {
    label
        .lines
        .get(line)
        .map(|runs| runs.iter().map(|r| r.text.as_str()).collect())
        .unwrap_or_default()
}

/// Writes a label's lines centred in a `width`-cell-wide block from (x, y).
fn write_centred(canvas: &mut Canvas, label: &LabelBox, x: i64, y: i64, width: i64) {
    for i in 0..label.lines.len() {
        let w = label.widths.get(i).copied().unwrap_or(0.0);
        let at = x as f64 + ((width as f64 - w) / 2.0).floor();
        draw_text(canvas, at as i64, y + i as i64, &text_of(label, i));
    }
}

/// A relationship end, for tees and marks.
struct End<'a> {
    at: &'a str,
    cell: Cell,
    into: Dir,
    cardinality: &'a str,
    /// The cell before the end, where the outer mark goes; none on a line of two cells.
    before: Option<Cell>,
}

fn draw_line<'a>(
    canvas: &mut Canvas,
    glyphs: &Glyphs,
    e: &'a EdgeView<'_>,
    route: &[Cell],
    ports: (Side, Side),
    ends: &mut Vec<End<'a>>,
) {
    let cells = route_cells(route);
    if cells.is_empty() {
        return;
    }
    let dotted = (!e.relationship.identifying).then_some(glyphs.dotted);
    let last = cells.len() - 1;
    let (src_into, tgt_into) = (into(ports.0), into(ports.1));
    for (i, &c) in cells.iter().enumerate() {
        let mut arms = 0u8;
        if i > 0 {
            arms |= arm_of(cell_dir(c, cells[i - 1]), 1);
        }
        if i < last {
            arms |= arm_of(cell_dir(c, cells[i + 1]), 1);
        }
        if i == 0 {
            arms |= arm_of(src_into, 1);
        }
        if i == last {
            arms |= arm_of(tgt_into, 1);
        }
        let mut glyph = glyph_for(arms, glyphs);
        if let Some(d) = dotted {
            if arms == (arm_of(LEFT, 1) | arm_of(RIGHT, 1)) {
                glyph = Some(d.h);
            }
            if arms == (arm_of(UP, 1) | arm_of(DOWN, 1)) {
                glyph = Some(d.v);
            }
        }
        if let Some(g) = glyph {
            canvas.draw(c.x, c.y, g);
        }
    }
    // The cell before the end, also where the line turns there: the outer mark says zero or
    // one, which a drawing must not lose. Not the other end's cell on a two-cell line.
    let has_before = cells.len() >= 3;
    let r = e.relationship;
    ends.push(End {
        at: &e.source,
        cell: cells[0],
        into: src_into,
        cardinality: &r.from.cardinality,
        before: has_before.then(|| cells[1]),
    });
    ends.push(End {
        at: &e.target,
        cell: cells[last],
        into: tgt_into,
        cardinality: &r.to.cardinality,
        before: has_before.then(|| cells[last - 1]),
    });
}

/// The marks an end draws, nearest the entity first: a bar or crow's foot next to the box,
/// then a bar or ring (`||`, `|o`, `}|`, `}o` read from the entity outwards).
fn marks(glyphs: &Glyphs, cardinality: &str, into: Dir) -> (&'static str, Option<&'static str>) {
    let c = &glyphs.cardinality;
    let across = if into == LEFT || into == RIGHT {
        c.bar.0
    } else {
        c.bar.1
    };
    let many = side_of(&c.many, into);
    match cardinality {
        "onlyOne" => (across, Some(across)),
        "zeroOrOne" => (across, Some(c.ring)),
        "oneOrMore" => (many, Some(across)),
        "zeroOrMore" => (many, Some(c.ring)),
        _ => (c.parent, None),
    }
}

/// An entity: the outer box, the name band, and with attributes a rule under the name, the
/// column dividers and one row per attribute, cell text `pad` cells in from its divider.
fn draw_entity(canvas: &mut Canvas, glyphs: &Glyphs, view: &EntityView<'_>, r: CellRect, pad: i64) {
    draw_box(canvas, glyphs, r, &BoxOptions::default());
    let right = r.x + r.width - 1;
    let bottom = r.y + r.height - 1;
    let inner = r.width - 2;
    if view.columns.is_empty() {
        // A grown box keeps its name centred.
        let lines = view.label.lines.len() as i64;
        let top = r.y + (r.height - lines).div_euclid(2);
        write_centred(canvas, &view.label, r.x + 1, top, inner);
        return;
    }
    write_centred(
        canvas,
        &view.label,
        r.x + 1,
        r.y + view.header.at as i64,
        inner,
    );
    let rule = r.y + (view.header.at + view.header.size) as i64;
    // Stubs merged into what is drawn: the sides become tees, the dividers cross the rules.
    for x in r.x..=right {
        let arms = (if x > r.x { arm_of(LEFT, 1) } else { 0 })
            | (if x < right { arm_of(RIGHT, 1) } else { 0 });
        if let Some(g) = glyph_for(arms, glyphs) {
            canvas.draw(x, rule, g);
        }
    }
    for (c, col) in view.columns.iter().enumerate() {
        if c == 0 || col.size == 0.0 {
            continue;
        }
        let x = r.x + col.at as i64 - 1;
        for y in rule..=bottom {
            let arms = (if y > rule { arm_of(UP, 1) } else { 0 })
                | (if y < bottom { arm_of(DOWN, 1) } else { 0 });
            if let Some(g) = glyph_for(arms, glyphs) {
                canvas.draw(x, y, g);
            }
        }
    }
    for row in &view.rows {
        for (c, cell) in row.cells.iter().enumerate() {
            let col = view.columns[c];
            if col.size == 0.0 {
                continue;
            }
            for i in 0..cell.lines.len() {
                draw_text(
                    canvas,
                    r.x + col.at as i64 + pad,
                    r.y + row.band.at as i64 + i as i64,
                    &text_of(cell, i),
                );
            }
        }
    }
}

/// Draws a cell layout. `routes` are the repaired routes in cell indices (corners only).
/// Returns the text: `\n` line ends, no trailing spaces, the empty margin trimmed.
// Upstream passes these as one options object.
#[allow(clippy::too_many_arguments)]
pub fn draw_er(
    er: &Prepared<'_>,
    layout: &LayoutModel,
    routes: &HashMap<String, Vec<Cell>>,
    glyphs: &Glyphs,
    title: Option<&str>,
    pad: i64,
    max_width: Option<u32>,
    theme: &Theme,
) -> String {
    let groups: HashMap<&str, &LayoutModelGroup> = layout
        .groups
        .iter()
        .rev()
        .map(|g| (g.id.as_str(), g))
        .collect();
    let edges: HashMap<&str, &LayoutModelEdge> = layout
        .edges
        .iter()
        .rev()
        .map(|e| (e.id.as_str(), e))
        .collect();
    let nodes: HashMap<&str, &LayoutModelNode> = layout
        .nodes
        .iter()
        .rev()
        .map(|n| (n.id.as_str(), n))
        .collect();
    let mut canvas = Canvas::new();
    // A space either side of a title, where the border is still plain (`┌─ one ───┐`).
    let mut gaps: Vec<(i64, i64)> = Vec::new();
    for g in &er.groups {
        let Some(b) = groups.get(g.id.as_str()) else {
            continue;
        };
        draw_box(
            &mut canvas,
            glyphs,
            cell_rect(b.x, b.y, b.width, b.height),
            &BoxOptions::default(),
        );
        if g.label.width == 0.0 {
            continue;
        }
        let at = cell_rect(b.title.x, b.title.y, g.label.width, g.label.height.max(1.0));
        write_centred(&mut canvas, &g.label, at.x, at.y, at.width);
        gaps.push((at.x - 1, at.y));
        gaps.push((at.x + at.width, at.y));
    }
    let mut ends: Vec<End> = Vec::new();
    for e in &er.edges {
        let (Some(placed), Some(route)) = (edges.get(e.id.as_str()), routes.get(&e.id)) else {
            continue;
        };
        draw_line(&mut canvas, glyphs, e, route, placed.ports, &mut ends);
    }
    for (x, y) in gaps {
        if canvas.get(x, y) == glyphs.solid.h {
            canvas.set(x, y, " ", 1);
        }
    }
    for e in &er.edges {
        let Some(at) = edges.get(e.id.as_str()).and_then(|p| p.label) else {
            continue;
        };
        if e.label.width == 0.0 {
            continue;
        }
        let r = cell_rect(at.x, at.y, e.label.width, e.label.height.max(1.0));
        // The patch around the text is the edge's own (repair keeps other lines out of it).
        for y in r.y..r.y + r.height {
            for x in r.x - 1..=r.x + r.width {
                canvas.set(x, y, " ", 1);
            }
        }
        write_centred(&mut canvas, &e.label, r.x, r.y, r.width);
    }
    for view in &er.entities {
        if let Some(b) = nodes.get(view.id.as_str()) {
            draw_entity(
                &mut canvas,
                glyphs,
                view,
                cell_rect(b.x, b.y, b.width, b.height),
                pad,
            );
        }
    }
    // An end on a group's frame (a group's relationship to its own member) is reached from
    // inside the group: the line already joins the frame, and its marks face the other way.
    let on_frame = |end: &End| {
        let Some(g) = groups.get(end.at) else {
            return false;
        };
        let r = cell_rect(g.x, g.y, g.width, g.height);
        let (x, y) = (end.cell.x, end.cell.y);
        let in_x = x >= r.x && x < r.x + r.width;
        let in_y = y >= r.y && y < r.y + r.height;
        (in_x && (y == r.y || y == r.y + r.height - 1))
            || (in_y && (x == r.x || x == r.x + r.width - 1))
    };
    for end in &ends {
        let framed = on_frame(end);
        if !framed {
            let (x, y) = (end.cell.x + DX[end.into], end.cell.y + DY[end.into]);
            draw_tee(&mut canvas, glyphs, x, y, opposite(end.into), 1);
        }
        let into = if framed { opposite(end.into) } else { end.into };
        let (near, far) = marks(glyphs, end.cardinality, into);
        canvas.set(end.cell.x, end.cell.y, near, 1);
        if let (Some(far), Some(b)) = (far, end.before) {
            canvas.set(b.x, b.y, far, 1);
        }
    }
    finish(&canvas, title, max_width, Some(theme))
}
