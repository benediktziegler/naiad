// Ported from @mermaid-js/diagram-requirement 13.0.0-alpha.1, `src/ascii/draw.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Draws a requirement diagram laid out in cells onto the text grid: relation lines (solid for
//! `contains`, dotted for the rest) with their `<<kind>>` labels, the boxes with the kind and
//! the name above a divider and the body lines below it, a tee where a line leaves a box, the
//! `contains` mark at the source, the arrowhead at the target, and the front-matter title on
//! the first line.

use naiad_core::theme::Theme;
use std::collections::HashMap;

use naiad_core::ascii::{
    BoxOptions, Canvas, Cell, CellRect, Charset, DOWN, DX, DY, Dir, Glyphs, LEFT, RIGHT, UP,
    arm_of, cell_dir, cell_rect, cell_width, draw_box, draw_tee, draw_text, finish, glyph_for,
    graphemes, into, opposite, route_cells, side_of,
};
use naiad_core::layout::{LayoutModel, LayoutModelEdge, LayoutModelNode, Side};
use naiad_core::text::LabelBox;

use crate::layout::{BoxView, Prepared, RelationView};

/// The charset's own marks: the `contains` mark and the ellipsis a cut line ends in.
fn marks(glyphs: &Glyphs) -> (&'static str, &'static str) {
    if glyphs.name == Charset::Ascii {
        ("(+)", "~")
    } else {
        ("⊕", "…")
    }
}

fn text_of(label: &LabelBox, line: usize) -> String {
    label
        .lines
        .get(line)
        .map(|runs| runs.iter().map(|r| r.text.as_str()).collect())
        .unwrap_or_default()
}

/// `text` cut to `width` cells, ending in `mark` when it was cut.
fn cut(text: &str, width: f64, mark: &str) -> String {
    if cell_width(text) as f64 <= width {
        return text.to_owned();
    }
    let mut out = String::new();
    let mut used = 0usize;
    for g in graphemes(text) {
        if (used + g.width) as f64 > width - 1.0 {
            break;
        }
        out.push_str(g.text);
        used += g.width;
    }
    out.push_str(mark);
    out
}

/// Writes a label's lines centred in a `width`-cell-wide block from (x, y).
fn write_centred(canvas: &mut Canvas, label: &LabelBox, x: i64, y: i64, width: i64) {
    for i in 0..label.lines.len() {
        let w = label.widths.get(i).copied().unwrap_or(0.0);
        let at = x as f64 + ((width as f64 - w) / 2.0).floor();
        draw_text(canvas, at as i64, y + i as i64, &text_of(label, i));
    }
}

/// A relation end, for tees and marks.
struct End<'a> {
    relation: &'a RelationView<'a>,
    cell: Cell,
    into: Dir,
    source: bool,
}

fn draw_line<'a>(
    canvas: &mut Canvas,
    glyphs: &Glyphs,
    r: &'a RelationView<'a>,
    route: &[Cell],
    ports: (Side, Side),
    ends: &mut Vec<End<'a>>,
) {
    let cells = route_cells(route);
    if cells.is_empty() {
        return;
    }
    let dotted = (!r.contains).then_some(glyphs.dotted);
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
    ends.push(End {
        relation: r,
        cell: cells[0],
        into: src_into,
        source: true,
    });
    ends.push(End {
        relation: r,
        cell: cells[last],
        into: tgt_into,
        source: false,
    });
}

/// The `contains` mark on the end cell: one cell on it; a wider one centred across a vertical
/// line and along a horizontal one, outwards from the box.
fn contains_mark(canvas: &mut Canvas, mark: &str, end: &End<'_>) {
    let (x, y) = (end.cell.x, end.cell.y);
    let width = cell_width(mark) as i64;
    if width == 1 {
        canvas.set(x, y, mark, 1);
        return;
    }
    if end.into == UP || end.into == DOWN {
        draw_text(canvas, x - width.div_euclid(2), y, mark);
        return;
    }
    draw_text(
        canvas,
        if end.into == RIGHT { x - width + 1 } else { x },
        y,
        mark,
    );
}

/// A box: the outline, the kind and the name centred, and with a body the divider row and
/// the body lines, each line cut to its cells with `mark`.
fn draw_box_view(
    canvas: &mut Canvas,
    glyphs: &Glyphs,
    view: &BoxView<'_>,
    r: CellRect,
    mark: &str,
) {
    draw_box(canvas, glyphs, r, &BoxOptions::default());
    let right = r.x + r.width - 1;
    if let Some(divider) = view.divider {
        let y = r.y + divider as i64;
        for x in r.x..=right {
            let arms = (if x > r.x { arm_of(LEFT, 1) } else { 0 })
                | (if x < right { arm_of(RIGHT, 1) } else { 0 });
            if let Some(g) = glyph_for(arms, glyphs) {
                canvas.draw(x, y, g);
            }
        }
    }
    for line in &view.lines {
        if line.centred {
            write_centred(
                canvas,
                &line.label,
                r.x + 1,
                r.y + line.y as i64,
                r.width - 2,
            );
            continue;
        }
        for i in 0..line.label.lines.len() {
            let text = text_of(&line.label, i);
            let shown = match line.cuts.as_ref().and_then(|c| c.get(i)) {
                Some(&most) => cut(&text, most, mark),
                None => text,
            };
            draw_text(
                canvas,
                r.x + line.x as i64,
                r.y + line.y as i64 + i as i64,
                &shown,
            );
        }
    }
}

/// Draws a cell layout. `routes` are the repaired routes in cell indices (corners only).
/// Returns the text: `\n` line ends, no trailing spaces, the empty margin trimmed.
pub fn draw_requirement(
    p: &Prepared<'_>,
    layout: &LayoutModel,
    routes: &HashMap<String, Vec<Cell>>,
    glyphs: &Glyphs,
    title: Option<&str>,
    max_width: Option<u32>,
    theme: &Theme,
) -> String {
    let (contains, ellipsis) = marks(glyphs);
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
    let mut ends: Vec<End> = Vec::new();
    for r in &p.relations {
        let (Some(placed), Some(route)) = (edges.get(r.id.as_str()), routes.get(&r.id)) else {
            continue;
        };
        draw_line(&mut canvas, glyphs, r, route, placed.ports, &mut ends);
    }
    for r in &p.relations {
        let Some(at) = edges.get(r.id.as_str()).and_then(|e| e.label) else {
            continue;
        };
        if r.label.width == 0.0 {
            continue;
        }
        let b = cell_rect(at.x, at.y, r.label.width, r.label.height.max(1.0));
        // The patch around the text is the relation's own.
        for y in b.y..b.y + b.height {
            for x in b.x - 1..=b.x + b.width {
                canvas.set(x, y, " ", 1);
            }
        }
        write_centred(&mut canvas, &r.label, b.x, b.y, b.width);
    }
    for view in &p.boxes {
        if let Some(b) = nodes.get(view.id.as_str()) {
            draw_box_view(
                &mut canvas,
                glyphs,
                view,
                cell_rect(b.x, b.y, b.width, b.height),
                ellipsis,
            );
        }
    }
    for end in &ends {
        if end.source {
            let (x, y) = (end.cell.x + DX[end.into], end.cell.y + DY[end.into]);
            draw_tee(&mut canvas, glyphs, x, y, opposite(end.into), 1);
            if end.relation.contains {
                contains_mark(&mut canvas, contains, end);
            }
        } else if !end.relation.contains {
            canvas.set(end.cell.x, end.cell.y, side_of(&glyphs.head, end.into), 1);
        }
    }
    finish(&canvas, title, max_width, Some(theme))
}
