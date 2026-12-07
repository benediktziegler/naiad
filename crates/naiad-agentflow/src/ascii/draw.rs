// Ported from @mermaid-js/diagram-agentflow 13.0.0-alpha.1, `src/ascii/draw.ts` (a copy of
// flowchart's).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Draws an agentflow laid out in cells onto the text grid: flows outermost first, each a frame
//! with its title on the top border, then edges and their heads, edge labels, node boxes through the
//! text-form table, tees where edges leave a box, and the front-matter title on the first line.

use naiad_core::theme::Theme;
use std::collections::HashMap;

use naiad_core::ascii::{
    BoxOptions, Canvas, Cell, CellRect, Charset, DOWN, DX, DY, Dir, Glyphs, LEFT, RIGHT, UP,
    arm_of, cell_dir, cell_rect, draw_box, draw_tee, draw_text, glyph_for, into, opposite,
    route_cells, side_of,
};
use naiad_core::layout::{LayoutModel, LayoutModelEdge, LayoutModelGroup, LayoutModelNode, Side};
use naiad_core::preprocess::is_space;
use naiad_core::text::LabelBox;

use super::shapes::text_form;
use crate::layout::{EdgeView, Prepared};

/// Replaces a list item's own leading bullet (after white space) with `-`.
fn ascii_bullet(text: &str) -> String {
    let rest = text.trim_start_matches(is_space);
    let lead = &text[..text.len() - rest.len()];
    for b in ['•', '◦'] {
        if let Some(after) = rest.strip_prefix(b) {
            return format!("{lead}-{after}");
        }
    }
    text.to_owned()
}

/// Writes a label's lines centred in a `width`-cell-wide block from (x, y).
pub fn write_label(
    canvas: &mut Canvas,
    label: &LabelBox,
    x: i64,
    y: i64,
    width: i64,
    glyphs: &Glyphs,
) {
    for (i, runs) in label.lines.iter().enumerate() {
        let mut text: String = runs.iter().map(|r| r.text.as_str()).collect();
        // Only a list item's own marker: a bullet written in the text stays as written.
        if glyphs.name == Charset::Ascii && label.left {
            text = ascii_bullet(&text);
        }
        let indent = label.indents.get(i).copied().unwrap_or(0.0);
        let line_width = label.widths.get(i).copied().unwrap_or(0.0);
        let at = if label.left {
            x as f64 + ((width as f64 - label.width) / 2.0).floor() + indent
        } else {
            x as f64 + ((width as f64 - line_width) / 2.0).floor()
        };
        draw_text(canvas, at.floor() as i64, y + i as i64, &text);
    }
}

/// An edge end, for markers and tees.
struct End<'a> {
    at: &'a str,
    cell: Cell,
    into: Dir,
    marker: &'static str,
}

fn draw_edge<'a>(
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
    // `-.-` is dotted; agentflow has no thick stroke.
    let weight: u8 = 1;
    let dotted = (e.edge.stroke == "dotted").then_some(glyphs.dotted);
    let last = cells.len() - 1;
    let (src_into, tgt_into) = (into(ports.0), into(ports.1));
    for (i, &c) in cells.iter().enumerate() {
        let mut arms = 0u8;
        if i > 0 {
            arms |= arm_of(cell_dir(c, cells[i - 1]), weight);
        }
        if i < last {
            arms |= arm_of(cell_dir(c, cells[i + 1]), weight);
        }
        if i == 0 {
            arms |= arm_of(src_into, weight);
        }
        if i == last {
            arms |= arm_of(tgt_into, weight);
        }
        let mut glyph = glyph_for(arms, glyphs);
        if let Some(d) = dotted {
            if arms == (arm_of(LEFT, weight) | arm_of(RIGHT, weight)) {
                glyph = Some(d.h);
            }
            if arms == (arm_of(UP, weight) | arm_of(DOWN, weight)) {
                glyph = Some(d.v);
            }
        }
        if let Some(g) = glyph {
            canvas.draw(c.x, c.y, g);
        }
    }
    ends.push(End {
        at: &e.source,
        cell: cells[0],
        into: src_into,
        marker: e.start,
    });
    ends.push(End {
        at: &e.target,
        cell: cells[last],
        into: tgt_into,
        marker: e.end,
    });
}

/// The glyph an end's marker puts in its cell, if any.
fn marker_glyph(glyphs: &Glyphs, marker: &str, into: Dir) -> Option<&'static str> {
    match marker {
        "arrow_point" => Some(side_of(&glyphs.head, into)),
        "arrow_cross" => Some(glyphs.cross),
        _ => None,
    }
}

fn group_rect(g: &LayoutModelGroup) -> CellRect {
    cell_rect(g.x, g.y, g.width, g.height)
}

/// Draws a cell layout. `routes` are the repaired edge routes in cell indices (corners only).
/// Returns the text: `\n` line ends, no trailing spaces, the empty margin trimmed.
pub fn draw_agentflow(
    flow: &Prepared<'_>,
    layout: &LayoutModel,
    routes: &HashMap<String, Vec<Cell>>,
    glyphs: &Glyphs,
    title: Option<&str>,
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
    for g in &flow.groups {
        let Some(b) = groups.get(g.id.as_str()) else {
            continue;
        };
        draw_box(&mut canvas, glyphs, group_rect(b), &BoxOptions::default());
        if g.label.width == 0.0 {
            continue;
        }
        let at = cell_rect(b.title.x, b.title.y, g.label.width, g.label.height.max(1.0));
        write_label(&mut canvas, &g.label, at.x, at.y, at.width, glyphs);
        gaps.push((at.x - 1, at.y));
        gaps.push((at.x + at.width, at.y));
    }
    let mut ends: Vec<End> = Vec::new();
    for e in &flow.edges {
        let (Some(placed), Some(route)) = (edges.get(e.id.as_str()), routes.get(&e.id)) else {
            continue;
        };
        draw_edge(&mut canvas, glyphs, e, route, placed.ports, &mut ends);
    }
    for (x, y) in gaps {
        if canvas.get(x, y) == glyphs.solid.h {
            canvas.set(x, y, " ", 1);
        }
    }
    // An edge between a flow and its own member ends on the flow's frame: the line already
    // joins the border there, so there is no tee to add, and the line reaches it from inside
    // the flow, so a marker there points the other way.
    let on_frame = |end: &End| {
        let Some(g) = groups.get(end.at) else {
            return false;
        };
        let r = group_rect(g);
        let (x, y) = (end.cell.x, end.cell.y);
        let in_x = x >= r.x && x < r.x + r.width;
        let in_y = y >= r.y && y < r.y + r.height;
        (in_x && (y == r.y || y == r.y + r.height - 1))
            || (in_y && (x == r.x || x == r.x + r.width - 1))
    };
    for end in &ends {
        let into = if on_frame(end) {
            opposite(end.into)
        } else {
            end.into
        };
        if let Some(head) = marker_glyph(glyphs, end.marker, into) {
            canvas.set(end.cell.x, end.cell.y, head, 1);
        }
    }
    for e in &flow.edges {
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
        write_label(&mut canvas, &e.label, r.x, r.y, r.width, glyphs);
    }
    for n in &flow.nodes {
        let Some(b) = nodes.get(n.id.as_str()) else {
            continue;
        };
        let r = cell_rect(b.x, b.y, b.width, b.height);
        let (form, fold) = text_form(&n.shape, glyphs);
        draw_box(&mut canvas, glyphs, r, &form);
        if let Some(fold) = fold {
            canvas.set(r.x + r.width - 1, r.y, fold, 1);
        }
        // A grown box keeps its label centred.
        let lines = n.label.lines.len() as i64;
        let top = r.y + (r.height - lines).div_euclid(2);
        write_label(&mut canvas, &n.label, r.x + 1, top, r.width - 2, glyphs);
    }
    for end in &ends {
        if marker_glyph(glyphs, end.marker, end.into).is_none() && !on_frame(end) {
            let out = opposite(end.into);
            let (x, y) = (end.cell.x + DX[end.into], end.cell.y + DY[end.into]);
            draw_tee(&mut canvas, glyphs, x, y, out, 1);
        }
    }
    naiad_core::ascii::finish(&canvas, title, max_width, Some(theme))
}
