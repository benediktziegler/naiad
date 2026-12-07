// Ported from @mermaid-js/diagram-json 13.0.0-beta.5, `src/ascii.ts`, `src/ascii/metrics.ts`,
// `src/ascii/route.ts`, `src/ascii/draw.ts` and `src/ascii/warnings.ts`, and from
// @mermaid-js/shared 13.0.0-beta.2, `src/ascii/diagram.ts` (`drawLineCells`, `drawRule`, `tee`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The JSON diagram's text output (#1532): the model laid out again in cells, each box a frame
//! with its header and a rule under it, then one line per row, keys and values in two aligned
//! columns. In LR and RL each edge is routed here from its row's port: out of the frame's side
//! at the row's line, along to a column of the gap between the two ranks, up or down that
//! column to the child's header line, and into the child. TB and BT keep the layered engine's
//! routes, which leave from the frame's middle. There are no colours, so `classDef`, `class`
//! and `style` have no effect (D842).

use std::collections::HashMap;

use naiad_core::ascii::{
    AsciiOptions, BoxOptions, Canvas, Cell, CellMeasurer, CellRect, DX, DY, Glyphs, LEFT,
    MAX_CELLS, RIGHT, arm_of, cell_dir, cell_rect, draw_box, draw_tee, draw_text, finish,
    glyph_for, into, opposite, route_cells, snap_route,
};
use naiad_core::layout::units::UnitProfile;
use naiad_core::layout::{Axis, GraphEngine, LayoutError, LayoutModel, RoutePoint, Side};
use naiad_core::theme::Theme;
use naiad_core::{Diagnostic, Range};

use crate::config::Options;
use crate::layout::{
    BoxView, Fold, JSON_METRICS, JsonLayout, Metrics, RowView, edge_id, layout_json,
};
use crate::model::JsonModel;

/// What a folded row draws before its summary (#1527): the folded subgraph's `+`, and a blank.
const FOLD_MARKER: &str = "+ ";

/// The cell table for `units` (the cell profile of `ascii.padding`).
fn cell_metrics(units: &UnitProfile) -> Metrics {
    let b = &units.builder;
    Metrics {
        pad_x: b.node_pad.0,
        row_pad_y: 0.0,
        header_pad_y: 0.0,
        column_gap: 2.0,
        // Text output has no colours, so a hex colour value gets no swatch (D842).
        swatch: 0.0,
        swatch_gap: 0.0,
        header_weight: 400,
        // A folded row's marker is `+ ` before its summary, as a folded subgraph's `+`.
        fold: Fold {
            before: FOLD_MARKER.len() as f64,
            after: 0.0,
        },
        spacing: b.spacing,
        diagram_padding: b.diagram_padding,
        frame: 1.0,
        header_rule: 1.0,
        grid: Some(units.grid.unwrap_or(1.0)),
        engine: Some(units.engine),
        px_per_unit: units.px_per_unit.0,
        ..JSON_METRICS
    }
}

/// The line of a row its key and its port are on, from the row's top: the middle one.
fn middle(row: &RowView) -> i64 {
    ((row.height - 1.0) / 2.0).floor() as i64
}

/// Whether routes in this direction leave from their rows.
fn from_rows(direction: &str) -> bool {
    direction == "LR" || direction == "RL"
}

/// A route in cells and the sides its ends meet.
struct CellRoute {
    points: Vec<Cell>,
    source: Side,
    target: Side,
}

/// Where each box is drawn and every edge's route in cells, in drawing order.
struct Drawing {
    rects: HashMap<String, CellRect>,
    routes: Vec<(String, CellRoute)>,
}

/// One row with children in a rank, with the lines its column spans.
struct Port {
    box_id: String,
    y: i64,
    children: Vec<(String, String, i64)>,
    lo: i64,
    hi: i64,
    column: i64,
}

fn within(y: i64, p: &Port) -> bool {
    y >= p.lo && y <= p.hi
}

/// Whether `a`'s column must lie further out than `b`'s.
fn outside(a: &Port, b: &Port) -> bool {
    within(b.y, a) || a.children.iter().any(|c| within(c.2, b))
}

/// The ports of one gap from inner to outer: indexes into `ports`. Upstream takes, again and
/// again, the first port (by row) that no other port left must lie inside of, or the first
/// port when there is none; counting each port's blockers keeps that at O(n²) rather than
/// O(n³), with the same order.
fn ordered(ports: &[Port]) -> Vec<usize> {
    let mut rest: Vec<usize> = (0..ports.len()).collect();
    naiad_core::jsnum::sort_by(&mut rest, |&a, &b| {
        naiad_core::jsnum::cmp((ports[a].y - ports[b].y) as f64)
    });
    // blockers[p]: the other ports left that `p` must lie outside of.
    let mut blockers: Vec<usize> = (0..ports.len())
        .map(|p| {
            (0..ports.len())
                .filter(|&q| q != p && outside(&ports[p], &ports[q]))
                .count()
        })
        .collect();
    let mut left = vec![true; ports.len()];
    let mut out = Vec::with_capacity(ports.len());
    for _ in 0..ports.len() {
        let next = rest
            .iter()
            .copied()
            .find(|&p| left[p] && blockers[p] == 0)
            .or_else(|| rest.iter().copied().find(|&p| left[p]));
        let Some(r) = next else { break };
        left[r] = false;
        out.push(r);
        for p in 0..ports.len() {
            if left[p] && outside(&ports[p], &ports[r]) {
                blockers[p] -= 1;
            }
        }
    }
    out
}

/// The rects as the routing reads them: mirrored for RL, so that it reads LR.
struct View<'a> {
    rects: &'a HashMap<String, CellRect>,
    rl: bool,
}

impl View<'_> {
    fn at(&self, id: &str) -> CellRect {
        let r = self.rects[id];
        if self.rl {
            CellRect {
                x: -(r.x + r.width - 1),
                ..r
            }
        } else {
            r
        }
    }

    fn flip(&self, c: Cell) -> Cell {
        if self.rl { Cell { x: -c.x, y: c.y } } else { c }
    }

    fn sides(&self) -> (Side, Side) {
        if self.rl {
            (Side::Left, Side::Right)
        } else {
            (Side::Right, Side::Left)
        }
    }
}

fn ports_of(rank: &[&BoxView], v: &View<'_>) -> Vec<Port> {
    let mut ports = Vec::new();
    for b in rank {
        let top = v.at(&b.id).y;
        for r in &b.rows {
            let ids = r.row.children.as_deref().unwrap_or(&[]);
            if ids.is_empty() {
                continue;
            }
            let children: Vec<(String, String, i64)> = ids
                .iter()
                .map(|id| (edge_id(id), id.clone(), v.at(id).y + 1))
                .collect();
            let y = top + r.y as i64 + middle(r);
            let ys = std::iter::once(y).chain(children.iter().map(|c| c.2));
            let lo = ys.clone().min().unwrap_or(y);
            let hi = ys.max().unwrap_or(y);
            ports.push(Port {
                box_id: b.id.clone(),
                y,
                children,
                lo,
                hi,
                column: 0,
            });
        }
    }
    ports
}

/// The routes of one gap: each port's column, from `far + 2` out, and its routes to children
/// that will sit `shift` further out than they do now.
fn gap_routes(
    ports: &mut [Port],
    far: i64,
    shift: i64,
    v: &View<'_>,
    out: &mut Vec<(String, CellRoute)>,
    index: &mut HashMap<String, usize>,
) {
    for (i, p) in ordered(ports).into_iter().enumerate() {
        ports[p].column = far + 2 + i as i64;
    }
    let (source, target) = v.sides();
    for p in ports.iter() {
        let r = v.at(&p.box_id);
        let src = (r.x + r.width, p.y);
        for (edge, id, cy) in &p.children {
            let tgt = (v.at(id).x + shift - 1, *cy);
            let pt = |x: i64, y: i64, axis: Axis| RoutePoint {
                x: x as f64,
                y: y as f64,
                axis,
            };
            let points = snap_route(
                &[
                    pt(src.0, src.1, Axis::H),
                    pt(p.column, src.1, Axis::H),
                    pt(p.column, tgt.1, Axis::V),
                    pt(tgt.0, tgt.1, Axis::H),
                ],
                1.0,
            );
            let route = CellRoute {
                points: points.into_iter().map(|c| v.flip(c)).collect(),
                source,
                target,
            };
            // A map keyed by edge: a later route replaces an earlier one in its place.
            match index.get(edge) {
                Some(&i) => out[i].1 = route,
                None => {
                    index.insert(edge.clone(), out.len());
                    out.push((edge.clone(), route));
                }
            }
        }
    }
}

fn move_by(rects: &mut HashMap<String, CellRect>, id: &str, dx: i64) {
    if let Some(r) = rects.get_mut(id) {
        r.x += dx;
    }
}

/// The routes from the rows, gap by gap, moving each rank out by what the gaps before it
/// lacked. RL is routed as LR, mirrored.
fn row_routes(
    boxes: &[BoxView],
    rects: &mut HashMap<String, CellRect>,
    rl: bool,
) -> Vec<(String, CellRoute)> {
    // A box's depth is its rank, as every edge joins a box to one a level deeper.
    let mut ranks: Vec<Vec<&BoxView>> = Vec::new();
    for view in boxes {
        if rects.contains_key(&view.id) {
            let d = view.json.depth;
            if ranks.len() <= d {
                ranks.resize_with(d + 1, Vec::new);
            }
            ranks[d].push(view);
        }
    }
    let mut out = Vec::new();
    let mut index = HashMap::new();
    let mut shift = 0i64;
    for k in 0..ranks.len() {
        let rank = &ranks[k];
        for b in rank {
            move_by(rects, &b.id, if rl { -shift } else { shift });
        }
        let v = View { rects: &*rects, rl };
        let mut ports = ports_of(rank, &v);
        if ports.is_empty() {
            continue;
        }
        let far = rank
            .iter()
            .map(|b| {
                let r = v.at(&b.id);
                r.x + r.width - 1
            })
            .max()
            .unwrap_or(i64::MIN);
        let next = ranks.get(k + 1).map_or(&[][..], |r| &r[..]);
        let near = next.iter().map(|b| v.at(&b.id).x).min();
        let room = (ports.len() as i64) + 3;
        shift += match near {
            Some(near) => (room - (near + shift - far)).max(0),
            None => 0,
        };
        gap_routes(&mut ports, far, shift, &v, &mut out, &mut index);
    }
    out
}

/// Where each box is drawn and every edge's route in cells.
fn cell_drawing(boxes: &[BoxView], layout: &LayoutModel, direction: &str) -> Drawing {
    let mut nodes = HashMap::new();
    for n in &layout.nodes {
        nodes.entry(n.id.as_str()).or_insert(n);
    }
    let mut rects = HashMap::new();
    for view in boxes {
        if let Some(node) = nodes.get(view.id.as_str()) {
            let mut r = cell_rect(node.x, node.y, node.width, node.height);
            // A box drawn at the top of its node, as tall as its rows: the grid may have grown
            // the node.
            r.height = r.height.min(view.height as i64);
            rects.insert(view.id.clone(), r);
        }
    }
    if from_rows(direction) {
        let mut routes = row_routes(boxes, &mut rects, direction == "RL");
        // The drawing moved right when RL pushed a rank past the canvas's left side.
        let left = rects.values().map(|r| r.x).min().unwrap_or(0).min(0);
        if left != 0 {
            for r in rects.values_mut() {
                r.x -= left;
            }
            for (_, route) in &mut routes {
                for p in &mut route.points {
                    p.x -= left;
                }
            }
        }
        return Drawing { rects, routes };
    }
    let routes = layout
        .edges
        .iter()
        .map(|e| {
            (
                e.id.clone(),
                CellRoute {
                    points: snap_route(&e.points, 1.0),
                    source: e.ports.0,
                    target: e.ports.1,
                },
            )
        })
        .collect();
    Drawing { rects, routes }
}

/// A line over `cells`, its ends reaching `into_source` and `into_target`.
fn draw_line_cells(canvas: &mut Canvas, glyphs: &Glyphs, cells: &[Cell], src: usize, tgt: usize) {
    let last = cells.len() - 1;
    for (i, &c) in cells.iter().enumerate() {
        let mut arms = 0u8;
        if i > 0 {
            arms |= arm_of(cell_dir(c, cells[i - 1]), 1);
        }
        if i < last {
            arms |= arm_of(cell_dir(c, cells[i + 1]), 1);
        }
        if i == 0 {
            arms |= arm_of(src, 1);
        }
        if i == last {
            arms |= arm_of(tgt, 1);
        }
        if let Some(g) = glyph_for(arms, glyphs) {
            canvas.draw(c.x, c.y, g);
        }
    }
}

/// A rule across box `r` on row `y`, its ends merged into the box's sides (`├───┤`).
fn draw_rule(canvas: &mut Canvas, glyphs: &Glyphs, r: CellRect, y: i64) {
    let right = r.x + r.width - 1;
    for x in r.x..=right {
        let arms = (if x > r.x { arm_of(LEFT, 1) } else { 0 })
            | (if x < right { arm_of(RIGHT, 1) } else { 0 });
        if let Some(g) = glyph_for(arms, glyphs) {
            canvas.draw(x, y, g);
        }
    }
}

fn text_of(label: &naiad_core::text::LabelBox, line: usize) -> String {
    label
        .lines
        .get(line)
        .map(|l| l.iter().map(|r| r.text.as_str()).collect())
        .unwrap_or_default()
}

fn draw_row(canvas: &mut Canvas, view: &BoxView, row: &RowView, r: CellRect) {
    let y = r.y + row.y as i64;
    let key_x = r.x + view.key_x as i64;
    let value_x = r.x + view.value_x as i64;
    if let Some(key) = &row.key {
        draw_text(canvas, key_x, y + middle(row), &text_of(key, 0));
    }
    if row.row.folded {
        draw_text(canvas, value_x, y + middle(row), FOLD_MARKER.trim_end());
    }
    for i in 0..row.value.lines.len() {
        draw_text(
            canvas,
            value_x + row.offset as i64,
            y + i as i64,
            &text_of(&row.value, i),
        );
    }
}

fn draw_json_box(canvas: &mut Canvas, glyphs: &Glyphs, view: &BoxView, r: CellRect) {
    draw_box(canvas, glyphs, r, &BoxOptions::default());
    if let Some(header) = &view.header {
        // A stub (D834) is its header after the folded marker, and no rule under it.
        let stub = view.json.stub;
        let key_x = r.x + view.key_x as i64;
        if stub {
            draw_text(canvas, key_x, r.y + 1, FOLD_MARKER.trim_end());
        }
        let at = key_x + if stub { FOLD_MARKER.len() as i64 } else { 0 };
        draw_text(canvas, at, r.y + 1, &text_of(header, 0));
        if !stub {
            draw_rule(canvas, glyphs, r, r.y + view.header_height as i64 - 1);
        }
    }
    for row in &view.rows {
        draw_row(canvas, view, row, r);
    }
}

/// Whether the boxes and routes span more than [`MAX_CELLS`] cells (a naiad-only limit, as for
/// the other text outputs).
fn too_large(drawing: &Drawing) -> bool {
    let (mut x0, mut y0, mut x1, mut y1) = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
    let mut span = |x: i64, y: i64| {
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
    };
    for r in drawing.rects.values() {
        span(r.x, r.y);
        span(r.x.saturating_add(r.width), r.y.saturating_add(r.height));
    }
    for (_, route) in &drawing.routes {
        for p in &route.points {
            span(p.x, p.y);
        }
    }
    x1 >= x0 && (x1 - x0 + 1) as f64 * (y1 - y0 + 1) as f64 > MAX_CELLS
}

/// Draws the boxes and the routes; the text without its empty margin.
fn draw_json(boxes: &[BoxView], drawing: &Drawing, glyphs: &Glyphs) -> String {
    let mut canvas = Canvas::new();
    let mut ends = Vec::new();
    for (_, route) in &drawing.routes {
        let cells = route_cells(&route.points);
        if cells.is_empty() {
            continue;
        }
        let (src, tgt) = (into(route.source), into(route.target));
        draw_line_cells(&mut canvas, glyphs, &cells, src, tgt);
        ends.push((cells[0], src));
        ends.push((cells[cells.len() - 1], tgt));
    }
    for view in boxes {
        if let Some(&r) = drawing.rects.get(&view.id) {
            draw_json_box(&mut canvas, glyphs, view, r);
        }
    }
    for (cell, d) in ends {
        let x = cell.x + DX[d];
        let y = cell.y + DY[d];
        draw_tee(&mut canvas, glyphs, x, y, opposite(d), 1);
    }
    // The root's header is the front-matter title (D793): it is not printed again above.
    finish(&canvas, None, None, None)
}

/// The warnings for one drawing (D82), in upstream's order.
fn ascii_warnings(model: &JsonModel, edges: bool, aliases: bool) -> Vec<Diagnostic> {
    let style = model.has_style_statements;
    let accessibility =
        model.has_acc_statements || !model.acc_title.is_empty() || !model.acc_descr.is_empty();
    let ports = edges && !from_rows(&model.direction);
    [
        (style, "colours and styles (style, classDef, class)"),
        (accessibility, "accTitle and accDescr"),
        (
            ports,
            "row ports in TB and BT (edges leave from the middle of the box)",
        ),
        (aliases, "alias edges (YAML *alias)"),
    ]
    .into_iter()
    .filter(|(found, _)| *found)
    .map(|(_, what)| {
        Diagnostic::warning(
            "ASCII_DROPPED",
            format!("Text output has no {what}; dropped."),
            Range::default(),
        )
    })
    .collect()
}

/// Draws a JSON diagram as text: `\n` line ends, no trailing spaces, never cropped. Warns once
/// per feature kind it drops.
///
/// # Errors
///
/// When the layout engine refuses the graph.
pub fn ascii(
    model: &JsonModel,
    options: &Options,
    theme: &Theme,
    engine: GraphEngine,
    ascii: &AsciiOptions,
    warnings: &mut Vec<Diagnostic>,
) -> Result<String, LayoutError> {
    let units = naiad_core::layout::units::cell_profile(ascii.roomy);
    let metrics = cell_metrics(&units);
    let laid: JsonLayout = layout_json(
        model,
        options,
        theme,
        &CellMeasurer,
        &metrics,
        engine,
        ascii.max_width.map(f64::from),
        warnings,
    )?;
    let drawing = cell_drawing(&laid.json.boxes, &laid.model, &model.direction);
    if too_large(&drawing) {
        return Err(LayoutError(
            "the drawing is too large to draw as text".into(),
        ));
    }
    let aliases = laid
        .json
        .boxes
        .iter()
        .any(|b| b.rows.iter().any(|r| r.row.aliases.is_some()));
    warnings.extend(ascii_warnings(model, !drawing.routes.is_empty(), aliases));
    Ok(draw_json(&laid.json.boxes, &drawing, ascii.glyphs()))
}
