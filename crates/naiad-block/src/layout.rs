// Ported from mermaid 12.3.0, `src/diagrams/block/layout.ts`, `src/diagrams/block/renderHelpers.ts`
// and the geometry of `src/diagrams/block/blockRenderer.ts`, with the edge code they call:
// `src/rendering-util/rendering-elements/edges.js` (`insertEdge`, `fixCorners`),
// `src/utils/lineWithOffset.ts` and d3-shape's `line`, `curveBasis` and `curveLinear`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// d3: Copyright 2010-2026 Mike Bostock. ISC License (see THIRD_PARTY_NOTICES).

//! Layout: v12 measures every block of the tree by drawing it, sizes and places the blocks in
//! their columns, draws them again at their places and joins the edges' ends to their outlines.
//!
//! v12 keeps sizes on its block objects, and the DB and the tree can hold different objects
//! for an id, so sizes here are per object of [`BlockModel::objects`] too.

use std::collections::BTreeMap;

use naiad_core::jsnum::{max, min, round, to_string as js};
use naiad_core::text::Measurer;
use naiad_core::{Diagnostic, Range};

use crate::config::BlockConfig;
pub use crate::curve::Seg;
use crate::curve::{self, Curve, segments};
use crate::label::{self, LabelBox};
use crate::model::BlockModel;
use crate::parser::UNDEFINED;
use crate::shapes::{self, BBox, NodeIn, Shape, union};

/// The most block visits sizing may make (v12's sizing visits a block twice per level of
/// nesting above it).
pub const LAYOUT_LIMIT: usize = 4_000_000;

/// A block's size and centre (v12's `block.size`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Size {
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
    /// Centre.
    pub x: f64,
    /// Centre.
    pub y: f64,
}

/// A block drawn at its place.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeDraw {
    /// The tree object drawn.
    pub object: usize,
    /// The shape.
    pub shape: Shape,
    /// The node's `class`.
    pub class: String,
    /// The centre (the group's `translate`).
    pub x: f64,
    /// The centre.
    pub y: f64,
}

/// An edge label at its place.
#[derive(Debug, Clone, PartialEq)]
pub struct EdgeLabel {
    /// The label.
    pub label: LabelBox,
    /// Its centre.
    pub x: f64,
    /// Its centre.
    pub y: f64,
}

/// A drawn edge.
#[derive(Debug, Clone, PartialEq)]
pub struct EdgeDraw {
    /// Index into [`BlockModel::edges`].
    pub edge: usize,
    /// The points the line runs through, its ends on the outlines (before the marker offsets).
    pub points: Vec<(f64, f64)>,
    /// The path's commands (the marker offsets applied); none when v12's path has numbers
    /// that are not finite.
    pub segs: Vec<Seg>,
    /// The path's `d`, as d3 writes it.
    pub d: String,
    /// The label.
    pub label: Option<EdgeLabel>,
}

/// A laid-out block diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockLayout {
    /// The blocks, in drawing order (spaces are not drawn).
    pub nodes: Vec<NodeDraw>,
    /// The edges, in order.
    pub edges: Vec<EdgeDraw>,
    /// The box of everything drawn: x, y, width, height.
    pub bounds: [f64; 4],
    /// The `viewBox`.
    pub view_box: [f64; 4],
    /// v12's `width` attribute (without `useMaxWidth`; the `max-width` with it).
    pub svg_width: f64,
    /// v12's `height` attribute (without `useMaxWidth`).
    pub svg_height: f64,
}

fn truthy(v: f64) -> bool {
    v != 0.0 && !v.is_nan()
}

fn error(message: impl Into<String>) -> Diagnostic {
    Diagnostic::error("BLOCK_LAYOUT", message, Range::default())
}

fn limit() -> Diagnostic {
    Diagnostic::error(
        "BLOCK_LIMIT",
        format!("Laying out this block diagram takes more than {LAYOUT_LIMIT} steps."),
        Range::default(),
    )
}

/// v12's shape for a block type.
fn shape_of(ty: &str, radius: f64) -> &'static str {
    match ty {
        "round" => {
            if radius != 0.0 {
                "roundedRect"
            } else {
                "squareRect"
            }
        }
        "composite" => "composite",
        "diamond" => "question",
        "hexagon" => "hexagon",
        "block_arrow" => "block_arrow",
        "odd" | "rect_left_inv_arrow" => "rect_left_inv_arrow",
        "lean_right" => "lean_right",
        "lean_left" => "lean_left",
        "trapezoid" => "trapezoid",
        "inv_trapezoid" => "inv_trapezoid",
        "circle" => "circle",
        "stadium" => "stadium",
        "subroutine" => "subroutine",
        "cylinder" => "cylinder",
        "doublecircle" => "doublecircle",
        _ => "squareRect",
    }
}

struct Ctx<'a> {
    model: &'a BlockModel,
    config: &'a BlockConfig,
    measurer: &'a dyn Measurer,
    family: &'a str,
    radius: f64,
    sizes: Vec<Option<Size>>,
    /// Each object's label HTML (`node_html`), built once.
    htmls: Vec<String>,
    work: usize,
}

impl Ctx<'_> {
    /// `getNodeFromBlock` and the shape it draws.
    fn draw(&self, object: usize, positioned: bool) -> Shape {
        let b = &self.model.objects[object];
        let bounds = self.sizes[object].unwrap_or(Size {
            width: 0.0,
            height: 0.0,
            x: 0.0,
            y: 0.0,
        });
        let composite = b.ty == "composite";
        let html = &self.htmls[object];
        let node = NodeIn {
            shape: shape_of(&b.ty, 5.0),
            padding: if composite { 0.0 } else { self.config.padding },
            width: truthy(bounds.width).then_some(bounds.width),
            height: truthy(bounds.height).then_some(bounds.height),
            wrapping: if truthy(bounds.width) {
                bounds.width
            } else {
                f64::INFINITY
            },
            positioned,
            width_in_columns: b.width_in_columns.unwrap_or(1.0),
            directions: b.directions.as_deref().unwrap_or(&[]),
            radius: self.radius,
        };
        shapes::draw(&node, &|w| {
            let mut l = label::layout(html, w, self.family, self.measurer);
            // labelHelper's `withMinWidth(bbox, 0)`.
            if l.width.is_nan() || l.width < 0.0 {
                l.width = 0.0;
            }
            l
        })
    }

    fn size(&self, o: usize) -> Size {
        self.sizes[o].unwrap_or(Size {
            width: 0.0,
            height: 0.0,
            x: 0.0,
            y: 0.0,
        })
    }

    /// `calculateBlockSizes`: each tree block measured, the size kept on the DB's object.
    fn measure(&mut self, blocks: &[usize]) -> Result<(), Diagnostic> {
        for &b in blocks {
            self.tick()?;
            let shape = self.draw(b, false);
            let bbox = shape.group_box().unwrap_or([0.0; 4]);
            let id = &self.model.objects[b].id;
            let Some(obj) = self.model.get(id) else {
                return Err(error(format!("Block {id} is not in the diagram.")));
            };
            self.sizes[obj] = Some(Size {
                width: bbox[2] - bbox[0],
                height: bbox[3] - bbox[1],
                x: 0.0,
                y: 0.0,
            });
            self.measure(&self.model.objects[b].children)?;
        }
        Ok(())
    }

    fn tick(&mut self) -> Result<(), Diagnostic> {
        self.work += 1;
        if self.work > LAYOUT_LIMIT {
            return Err(limit());
        }
        Ok(())
    }

    fn wic(&self, o: usize) -> f64 {
        self.model.objects[o].width_in_columns.unwrap_or(1.0)
    }

    /// `setBlockSizes`.
    fn set_block_sizes(
        &mut self,
        block: usize,
        sibling_width: f64,
        sibling_height: f64,
    ) -> Result<(), Diagnostic> {
        self.tick()?;
        let padding = self.config.padding;
        if !self.sizes[block].is_some_and(|s| truthy(s.width)) {
            self.sizes[block] = Some(Size {
                width: sibling_width,
                height: sibling_height,
                x: 0.0,
                y: 0.0,
            });
        }
        let model = self.model;
        let children = &model.objects[block].children;
        if children.is_empty() {
            return Ok(());
        }
        for &c in children {
            self.set_block_sizes(c, 0.0, 0.0)?;
        }
        // getMaxChildSize
        let mut max_width = 0.0;
        let mut max_height = 0.0;
        for &c in children {
            let s = self.size(c);
            if self.model.objects[c].ty == "space" {
                continue;
            }
            let normalized = s.width / self.wic(c);
            if normalized > max_width {
                max_width = normalized;
            }
            if s.height > max_height {
                max_height = s.height;
            }
        }
        for &c in children {
            let w = self.wic(c);
            if let Some(s) = self.sizes[c].as_mut() {
                s.width = max_width * w + padding * (w - 1.0);
                s.height = max_height;
                s.x = 0.0;
                s.y = 0.0;
            }
        }
        for &c in children {
            self.set_block_sizes(c, max_width, max_height)?;
        }
        let columns = self.model.objects[block].columns.unwrap_or(-1.0);
        let mut num_items = 0.0;
        for &c in children {
            num_items += self.wic(c);
        }
        let mut x_size = children.len() as f64;
        if columns > 0.0 && columns < num_items {
            x_size = columns;
        }
        let y_size = (num_items / x_size).ceil();
        let mut width = x_size * (max_width + padding) + padding;
        let mut height = y_size * (max_height + padding) + padding;
        if width < sibling_width {
            width = sibling_width;
            height = sibling_height;
            let child_width = (sibling_width - x_size * padding - padding) / x_size;
            let child_height = (sibling_height - y_size * padding - padding) / y_size;
            for &c in children {
                if let Some(s) = self.sizes[c].as_mut() {
                    s.width = child_width;
                    s.height = child_height;
                    s.x = 0.0;
                    s.y = 0.0;
                }
            }
        }
        let own = self.sizes[block].map_or(0.0, |s| s.width);
        let own = if truthy(own) { own } else { 0.0 };
        if width < own {
            width = own;
            let n = if columns > 0.0 {
                min(children.len() as f64, columns)
            } else {
                children.len() as f64
            };
            if n > 0.0 {
                let child_width = (width - n * padding - padding) / n;
                for &c in children {
                    if let Some(s) = self.sizes[c].as_mut() {
                        s.width = child_width;
                    }
                }
            }
        }
        self.sizes[block] = Some(Size {
            width,
            height,
            x: 0.0,
            y: 0.0,
        });
        Ok(())
    }

    /// `layoutBlocks`.
    fn layout_blocks(&mut self, block: usize) -> Result<(), Diagnostic> {
        self.tick()?;
        let padding = self.config.padding;
        let columns = self.model.objects[block].columns.unwrap_or(-1.0);
        let model = self.model;
        let children = &model.objects[block].children;
        if children.is_empty() {
            return Ok(());
        }
        // Each row's height, by row (rows are integers from 0).
        let mut row_heights: BTreeMap<u64, f64> = BTreeMap::new();
        let mut col_pos = 0.0;
        for &c in children {
            let Some(s) = self.sizes[c] else { continue };
            let (_, py) = position(columns, col_pos)?;
            let current = row_heights.get(&py.to_bits()).copied().unwrap_or(0.0);
            if s.height > current {
                row_heights.insert(py.to_bits(), s.height);
            }
            let mut filled = self.wic(c);
            if columns > 0.0 {
                filled = min(filled, columns - col_pos % columns);
            }
            col_pos += filled;
        }
        let mut row_offsets: BTreeMap<u64, f64> = BTreeMap::new();
        let mut offset = 0.0;
        for (&row, &h) in &row_heights {
            row_offsets.insert(row, offset);
            offset += h + padding;
        }
        let start_x = |s: Option<Size>| match s {
            Some(s) if truthy(s.x) => {
                let half = -s.width / 2.0;
                s.x + if truthy(half) { half } else { 0.0 }
            }
            _ => -padding,
        };
        let mut column_pos = 0.0;
        let mut starting = start_x(self.sizes[block]);
        let mut row_pos = 0.0;
        for &c in children {
            let Some(s) = self.sizes[c] else { continue };
            let (_, py) = position(columns, column_pos)?;
            if py != row_pos {
                row_pos = py;
                starting = start_x(self.sizes[block]);
            }
            if let Some(parent) = self.sizes[block] {
                let half = s.width / 2.0;
                let x = starting + padding + half;
                starting = x + half;
                let row_offset = row_offsets.get(&py.to_bits()).copied().unwrap_or(0.0);
                let row_height = row_heights.get(&py.to_bits()).copied().unwrap_or(s.height);
                let y = parent.y - parent.height / 2.0 + row_offset + row_height / 2.0 + padding;
                if let Some(cs) = self.sizes[c].as_mut() {
                    cs.x = x;
                    cs.y = y;
                }
            }
            self.layout_blocks(c)?;
            let mut filled = self.wic(c);
            if columns > 0.0 {
                filled = min(filled, columns - column_pos % columns);
            }
            column_pos += filled;
        }
        Ok(())
    }

    /// `insertBlocks`: the tree blocks drawn at their places, and how edges meet them.
    fn place(
        &mut self,
        blocks: &[usize],
        nodes: &mut Vec<NodeDraw>,
        hits: &mut Vec<Option<(Shape, f64, f64)>>,
    ) -> Result<(), Diagnostic> {
        for &b in blocks {
            self.tick()?;
            let o = &self.model.objects[b];
            let Some(obj) = self.model.get(&o.id) else {
                return Err(error(format!("Block {} is not in the diagram.", o.id)));
            };
            if self.model.objects[obj].ty != "space" {
                let shape = self.draw(b, true);
                let at = self.size(b);
                hits[b] = Some((shape.clone(), at.x, at.y));
                let classes = o.classes.as_deref().unwrap_or(&[]);
                let class = if classes.is_empty() {
                    "default".to_owned()
                } else {
                    classes.join(" ")
                };
                nodes.push(NodeDraw {
                    object: b,
                    shape,
                    class: format!("node {class} flowchart-label"),
                    x: at.x,
                    y: at.y,
                });
            }
            let model = self.model;
            let children = &model.objects[b].children;
            self.place(children, nodes, hits)?;
        }
        Ok(())
    }
}

/// Whether the text v12 keeps on a block's node is all Latin-1.
fn latin1(model: &BlockModel, o: usize) -> bool {
    let b = &model.objects[o];
    let class_styles = b
        .classes
        .iter()
        .flatten()
        .filter_map(|c| model.class(c))
        .flat_map(|c| c.styles.iter());
    std::iter::once(&b.id)
        .chain(b.label.iter())
        .chain(b.classes.iter().flatten())
        .chain(b.styles.iter().flatten())
        .chain(b.directions.iter().flatten())
        .chain(class_styles)
        .all(|t| t.chars().all(|c| u32::from(c) <= 0xff))
}

/// `calculateBlockPosition`.
fn position(columns: f64, position: f64) -> Result<(f64, f64), Diagnostic> {
    let integer = |v: f64| v.is_finite() && v.trunc() == v;
    if columns == 0.0 || !integer(columns) {
        return Err(error("Columns must be an integer !== 0."));
    }
    if position < 0.0 || !integer(position) {
        return Err(error(format!(
            "Position must be a non-negative integer.{}",
            js(position)
        )));
    }
    if columns < 0.0 {
        return Ok((position, 0.0));
    }
    if columns == 1.0 {
        return Ok((0.0, position));
    }
    Ok((position % columns, (position / columns).floor()))
}

/// `findBounds`.
fn find_bounds(ctx: &Ctx<'_>, block: usize, b: &mut [f64; 4], depth: usize) {
    if let Some(s) = ctx.sizes[block]
        && ctx.model.objects[block].id != "root"
    {
        if s.x - s.width / 2.0 < b[0] {
            b[0] = s.x - s.width / 2.0;
        }
        if s.y - s.height / 2.0 < b[1] {
            b[1] = s.y - s.height / 2.0;
        }
        if s.x + s.width / 2.0 > b[2] {
            b[2] = s.x + s.width / 2.0;
        }
        if s.y + s.height / 2.0 > b[3] {
            b[3] = s.y + s.height / 2.0;
        }
    }
    if depth > crate::parser::DEPTH_LIMIT + 2 {
        return;
    }
    for &c in &ctx.model.objects[block].children {
        find_bounds(ctx, c, b, depth + 1);
    }
}

/// `markerOffsets`: only `arrow_point` among the block's arrow types.
fn marker_offset(kind: &str) -> Option<f64> {
    (kind == "arrow_point").then_some(4.0)
}

/// `extractCornerPoints` and `fixCorners`.
fn fix_corners(points: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut corners = Vec::new();
    for i in 1..points.len().saturating_sub(1) {
        let (prev, curr, next) = (points[i - 1], points[i], points[i + 1]);
        if (prev.0 == curr.0
            && curr.1 == next.1
            && (curr.0 - next.0).abs() > 5.0
            && (curr.1 - prev.1).abs() > 5.0)
            || (prev.1 == curr.1
                && curr.0 == next.0
                && (curr.0 - prev.0).abs() > 5.0
                && (curr.1 - next.1).abs() > 5.0)
        {
            corners.push(i);
        }
    }
    let adjacent = |a: (f64, f64), b: (f64, f64), distance: f64| {
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        let length = (dx * dx + dy * dy).sqrt();
        let ratio = distance / length;
        (b.0 - ratio * dx, b.1 - ratio * dy)
    };
    let mut out = Vec::new();
    for i in 0..points.len() {
        if !corners.contains(&i) {
            out.push(points[i]);
            continue;
        }
        let (prev, next, corner) = (points[i - 1], points[i + 1], points[i]);
        let new_prev = adjacent(prev, corner, 5.0);
        let new_next = adjacent(next, corner, 5.0);
        let x_diff = new_next.0 - new_prev.0;
        let y_diff = new_next.1 - new_prev.1;
        out.push(new_prev);
        let a = 2.0f64.sqrt() * 2.0;
        let mut new_corner = corner;
        if (next.0 - prev.0).abs() > 10.0 && (next.1 - prev.1).abs() >= 10.0 {
            let r = 5.0;
            new_corner = if corner.0 == new_prev.0 {
                (
                    if x_diff < 0.0 {
                        new_prev.0 - r + a
                    } else {
                        new_prev.0 + r - a
                    },
                    if y_diff < 0.0 {
                        new_prev.1 - a
                    } else {
                        new_prev.1 + a
                    },
                )
            } else {
                (
                    if x_diff < 0.0 {
                        new_prev.0 - a
                    } else {
                        new_prev.0 + a
                    },
                    if y_diff < 0.0 {
                        new_prev.1 - r + a
                    } else {
                        new_prev.1 + r - a
                    },
                )
            };
        }
        out.push(new_corner);
        out.push(new_next);
    }
    out
}

/// `getLineFunctionsWithOffset`: the coordinates d3's line reads from each point.
fn offset_points(data: &[(f64, f64)], start: &str, end: &str) -> Vec<(f64, f64)> {
    let n = data.len();
    let start_h = marker_offset(start);
    let end_h = marker_offset(end);
    let delta = |a: Option<&(f64, f64)>, b: Option<&(f64, f64)>| match (a, b) {
        (Some(a), Some(b)) => {
            let dx = b.0 - a.0;
            let dy = b.1 - a.1;
            ((dy / dx).atan(), dx, dy)
        }
        _ => (0.0, 0.0, 0.0),
    };
    // A comparison with JavaScript's `undefined` is false.
    let lt = |a: f64, b: Option<f64>| b.is_some_and(|b| a < b);
    let first = data[0];
    let last = data[n - 1];
    let right = first.0.partial_cmp(&last.0) != Some(std::cmp::Ordering::Less);
    let up = first.1.partial_cmp(&last.1) != Some(std::cmp::Ordering::Less);
    data.iter()
        .enumerate()
        .map(|(i, &d)| {
            let (mut ox, mut oy) = (0.0, 0.0);
            if i == 0 && start_h.is_some() {
                let (angle, dx, dy) = delta(data.first(), data.get(1));
                let h = start_h.unwrap_or(0.0);
                ox = h * angle.cos() * if dx >= 0.0 { 1.0 } else { -1.0 };
                oy = h * angle.sin().abs() * if dy >= 0.0 { 1.0 } else { -1.0 };
            } else if i == n - 1 && end_h.is_some() {
                let (angle, dx, dy) =
                    delta(data.get(n - 1), n.checked_sub(2).and_then(|j| data.get(j)));
                let h = end_h.unwrap_or(0.0);
                ox = h * angle.cos() * if dx >= 0.0 { 1.0 } else { -1.0 };
                oy = h * angle.sin().abs() * if dy >= 0.0 { 1.0 } else { -1.0 };
            }
            // x
            let to_end = (d.0 - last.0).abs();
            let y_end = (d.1 - last.1).abs();
            let to_start = (d.0 - first.0).abs();
            let y_start = (d.1 - first.1).abs();
            if lt(to_end, end_h) && to_end > 0.0 && lt(y_end, end_h) {
                let adj = end_h.unwrap_or(0.0) + 1.0 - to_end;
                ox -= if right { -adj } else { adj };
            }
            if lt(to_start, start_h) && to_start > 0.0 && lt(y_start, start_h) {
                let adj = start_h.unwrap_or(0.0) + 1.0 - to_start;
                ox += if right { -adj } else { adj };
            }
            // y
            let to_end = (d.1 - last.1).abs();
            let x_end = (d.0 - last.0).abs();
            let to_start = (d.1 - first.1).abs();
            let x_start = (d.0 - first.0).abs();
            if lt(to_end, end_h) && to_end > 0.0 && lt(x_end, end_h) {
                let adj = end_h.unwrap_or(0.0) + 1.0 - to_end;
                oy -= if up { -adj } else { adj };
            }
            if lt(to_start, start_h) && to_start > 0.0 && lt(x_start, start_h) {
                let adj = start_h.unwrap_or(0.0) + 1.0 - to_start;
                oy += if up { -adj } else { adj };
            }
            (d.0 + ox, d.1 + oy)
        })
        .collect()
}

/// d3-path's number: rounded to 3 decimals.
fn p(v: f64) -> String {
    js(round(v * 1000.0) / 1000.0)
}

/// The path as d3-path writes it (numbers rounded to 3 decimals).
pub fn d3_path(segs: &[Seg]) -> String {
    let mut d = String::new();
    for s in segs {
        match *s {
            Seg::M(x, y) => d.push_str(&format!("M{},{}", p(x), p(y))),
            Seg::L(x, y) => d.push_str(&format!("L{},{}", p(x), p(y))),
            Seg::C(c) => d.push_str(&format!(
                "C{},{},{},{},{},{}",
                p(c[0]),
                p(c[1]),
                p(c[2]),
                p(c[3]),
                p(c[4]),
                p(c[5])
            )),
            Seg::Q(q) => d.push_str(&format!("Q{},{} {},{}", p(q[0]), p(q[1]), p(q[2]), p(q[3]))),
            Seg::Z => d.push('Z'),
        }
    }
    d
}

/// A path as `generateRoundedPath` writes it (numbers as JavaScript writes them).
fn js_path(segs: &[Seg]) -> String {
    let mut d = String::new();
    for s in segs {
        match *s {
            Seg::M(x, y) => d.push_str(&format!("M{},{}", js(x), js(y))),
            Seg::L(x, y) => d.push_str(&format!("L{},{}", js(x), js(y))),
            Seg::C(c) => d.push_str(&format!(
                "C{},{},{},{},{},{}",
                js(c[0]),
                js(c[1]),
                js(c[2]),
                js(c[3]),
                js(c[4]),
                js(c[5])
            )),
            Seg::Q(q) => d.push_str(&format!(
                "Q{},{} {},{}",
                js(q[0]),
                js(q[1]),
                js(q[2]),
                js(q[3])
            )),
            Seg::Z => d.push('Z'),
        }
    }
    d
}

/// The commands with their numbers rounded as d3-path writes them.
fn rounded3(segs: Vec<Seg>) -> Vec<Seg> {
    let r = |v: f64| round(v * 1000.0) / 1000.0;
    segs.into_iter()
        .map(|s| match s {
            Seg::M(x, y) => Seg::M(r(x), r(y)),
            Seg::L(x, y) => Seg::L(r(x), r(y)),
            Seg::C(c) => Seg::C(c.map(r)),
            Seg::Q(q) => Seg::Q(q.map(r)),
            Seg::Z => Seg::Z,
        })
        .collect()
}

#[cfg(test)]
fn line_path(points: &[(f64, f64)], linear: bool) -> String {
    let curve = if linear { Curve::Linear } else { Curve::Basis };
    d3_path(&segments(points, curve))
}

/// Lays out a parsed block diagram.
///
/// # Errors
///
/// `BLOCK_LAYOUT` where v12's renderer throws (a `columns` of 0 or not an integer, a block
/// that spans part of a column), `BLOCK_LIMIT` when the layout would take too long, and
/// `BLOCK_LAYOUT` when the geometry is not finite.
pub fn layout_block(
    model: &BlockModel,
    config: &BlockConfig,
    measurer: &dyn Measurer,
    family: &str,
    radius: f64,
) -> Result<BlockLayout, Diagnostic> {
    let mut ctx = Ctx {
        model,
        config,
        measurer,
        family,
        radius,
        sizes: vec![None; model.objects.len()],
        htmls: model
            .objects
            .iter()
            .map(|b| label::node_html(b.label.as_deref().unwrap_or("")))
            .collect(),
        work: 0,
    };
    let tree = model.objects[BlockModel::ROOT].children.clone();
    ctx.measure(&tree)?;
    let mut layout_bounds = [0.0; 4];
    if let Some(root) = model.get("root") {
        ctx.set_block_sizes(root, 0.0, 0.0)?;
        ctx.layout_blocks(root)?;
        find_bounds(&ctx, root, &mut layout_bounds, 0);
    }
    let mut nodes = Vec::new();
    let mut hits = vec![None; model.objects.len()];
    ctx.place(&tree, &mut nodes, &mut hits)?;
    // Edges.
    let mut edges = Vec::new();
    for (i, e) in model.edges.iter().enumerate() {
        if e.start == UNDEFINED || e.end == UNDEFINED {
            continue;
        }
        let (Some(s), Some(t)) = (model.get(&e.start), model.get(&e.end)) else {
            continue;
        };
        let (Some(start), Some(end)) = (ctx.sizes[s], ctx.sizes[t]) else {
            continue;
        };
        let mid = (
            start.x + (end.x - start.x) / 2.0,
            start.y + (end.y - start.y) / 2.0,
        );
        let original = [(start.x, start.y), mid, (end.x, end.y)];
        let points: Vec<(f64, f64)> = match (&hits[s], &hits[t]) {
            (Some(_), Some(_))
                if model.objects[s].ty == "diamond" || model.objects[t].ty == "diamond" =>
            {
                // v12's diamond calls `this.calcIntersect`, which the edge's node lacks.
                return Err(error("this.calcIntersect is not a function"));
            }
            (Some((ts, tx, ty)), Some((hs, hx, hy))) => {
                let (tail, tail_node) = ts.intersect(*tx, *ty, mid);
                let (head, head_node) = hs.intersect(*hx, *hy, mid);
                // Where a polygon returns its node, v12 base64-encodes the node's JSON with
                // the points (`btoa`), which fails on text beyond Latin-1.
                if (tail_node && !latin1(model, s)) || (head_node && !latin1(model, t)) {
                    return Err(error("Invalid character"));
                }
                vec![tail, mid, head]
            }
            _ => original.to_vec(),
        };
        let data: Vec<(f64, f64)> = points.into_iter().filter(|p| !p.1.is_nan()).collect();
        let curve = config.curve();
        let (data, segs, d) = if curve == Curve::Rounded {
            let segs = curve::rounded(
                &curve::marker_offsets(
                    &data,
                    marker_offset(&e.arrow_type_start),
                    marker_offset(&e.arrow_type_end),
                ),
                5.0,
            );
            let d = js_path(&segs);
            (data, segs, d)
        } else {
            let data = fix_corners(&data);
            let segs = if data.is_empty() {
                Vec::new()
            } else {
                rounded3(segments(
                    &offset_points(&data, &e.arrow_type_start, &e.arrow_type_end),
                    curve,
                ))
            };
            let d = d3_path(&segs);
            (data, segs, d)
        };
        // v12 writes a path with `NaN` in it (an edge between blocks that touch, say), which
        // browsers do not draw; naiad leaves it out.
        let label = (!e.label.is_empty()).then(|| EdgeLabel {
            label: label::layout(&label::edge_html(&e.label), 200.0, family, measurer),
            x: mid.0,
            y: mid.1,
        });
        edges.push(EdgeDraw {
            edge: i,
            points: data,
            segs,
            d,
            label,
        });
    }
    // The rendered box (`g.block`'s `getBBox`).
    let mut b: Option<BBox> = None;
    for n in &nodes {
        b = union(b, n.shape.group_box().map(|g| shapes::shift(g, n.x, n.y)));
    }
    for e in &edges {
        b = union(b, path_box(&e.segs));
        if let Some(l) = &e.label {
            let lb = shapes::rect_box(
                -l.label.width / 2.0,
                -l.label.height / 2.0,
                l.label.width,
                l.label.height,
            );
            b = union(b, lb.map(|lb| shapes::shift(lb, l.x, l.y)));
        }
    }
    for e in &mut edges {
        let finite = e.segs.iter().all(|s| match *s {
            Seg::M(x, y) | Seg::L(x, y) => x.is_finite() && y.is_finite(),
            Seg::C(c) => c.iter().all(|v| v.is_finite()),
            Seg::Q(q) => q.iter().all(|v| v.is_finite()),
            Seg::Z => true,
        });
        if !finite {
            e.segs.clear();
        }
    }
    let rb = b.unwrap_or([0.0; 4]);
    let mut bounds = [rb[0], rb[1], rb[2] - rb[0], rb[3] - rb[1]];
    if !bounds[2].is_finite() || !bounds[3].is_finite() {
        bounds = [
            layout_bounds[0],
            layout_bounds[1],
            layout_bounds[2] - layout_bounds[0],
            layout_bounds[3] - layout_bounds[1],
        ];
    }
    let magic = max(1.0, round(0.125 * (bounds[2] / bounds[3])));
    let svg_height = bounds[3] + magic + 10.0;
    let svg_width = bounds[2] + 10.0;
    let view_box = [
        bounds[0] - 5.0,
        bounds[1] - 5.0,
        bounds[2] + 10.0,
        bounds[3] + 10.0,
    ];
    let finite = view_box.iter().all(|v| v.is_finite())
        && nodes
            .iter()
            .all(|n| n.x.is_finite() && n.y.is_finite() && shape_finite(&n.shape))
        && edges.iter().all(|e| {
            e.points.iter().all(|p| p.0.is_finite() && p.1.is_finite())
                && e.label
                    .as_ref()
                    .is_none_or(|l| l.x.is_finite() && l.y.is_finite())
        });
    if !finite {
        return Err(error(
            "The block diagram's layout is not finite (a size or position is too large).",
        ));
    }
    Ok(BlockLayout {
        nodes,
        edges,
        bounds,
        view_box,
        svg_width,
        svg_height,
    })
}

fn shape_finite(s: &Shape) -> bool {
    let b = s.group_box().unwrap_or([0.0; 4]);
    b.iter().all(|v| v.is_finite())
        && s.label.width.is_finite()
        && s.label.height.is_finite()
        && s.label_at.0.is_finite()
        && s.label_at.1.is_finite()
}

/// The box of a path (its numbers as written), curve extremes included; coordinates that are
/// not numbers do not count.
fn path_box(segs: &[Seg]) -> Option<BBox> {
    let mut b = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    let (mut x, mut y) = (0.0, 0.0);
    for s in segs {
        match *s {
            Seg::M(px, py) | Seg::L(px, py) => {
                (x, y) = (px, py);
                shapes::extend(&mut b, x, y);
            }
            Seg::Q(q) => {
                if let Some(v) = quad_extreme(x, q[0], q[2]) {
                    shapes::extend(&mut b, v, y);
                }
                if let Some(v) = quad_extreme(y, q[1], q[3]) {
                    shapes::extend(&mut b, x, v);
                }
                (x, y) = (q[2], q[3]);
                shapes::extend(&mut b, x, y);
            }
            Seg::C(c) => {
                for v in cubic_extremes(x, c[0], c[2], c[4]) {
                    shapes::extend(&mut b, v, y);
                }
                for v in cubic_extremes(y, c[1], c[3], c[5]) {
                    shapes::extend(&mut b, x, v);
                }
                (x, y) = (c[4], c[5]);
                shapes::extend(&mut b, x, y);
            }
            Seg::Z => {}
        }
    }
    (b[0] <= b[2]).then_some(b)
}

/// The extreme of one coordinate of a quadratic Bézier inside it (`tools/geometry/block.mjs`).
fn quad_extreme(p0: f64, p1: f64, p2: f64) -> Option<f64> {
    let den = p0 - 2.0 * p1 + p2;
    if den.abs() < 1e-12 {
        return None;
    }
    let t = (p0 - p1) / den;
    (t > 0.0 && t < 1.0).then(|| {
        let u = 1.0 - t;
        u * u * p0 + 2.0 * u * t * p1 + t * t * p2
    })
}

/// The extremes of one coordinate of a cubic Bézier inside it (`tools/geometry/block.mjs`).
fn cubic_extremes(p0: f64, p1: f64, p2: f64, p3: f64) -> Vec<f64> {
    let a = -p0 + 3.0 * p1 - 3.0 * p2 + p3;
    let b = 2.0 * (p0 - 2.0 * p1 + p2);
    let c = p1 - p0;
    let at = |t: f64| {
        let u = 1.0 - t;
        u * u * u * p0 + 3.0 * u * u * t * p1 + 3.0 * u * t * t * p2 + t * t * t * p3
    };
    let mut roots = Vec::new();
    if a.abs() < 1e-12 {
        if b.abs() > 1e-12 {
            roots.push(-c / b);
        }
    } else {
        let d = b * b - 4.0 * a * c;
        if d >= 0.0 {
            let s = d.sqrt();
            roots.push((-b + s) / (2.0 * a));
            roots.push((-b - s) / (2.0 * a));
        }
    }
    roots
        .into_iter()
        .filter(|&t| t > 0.0 && t < 1.0)
        .map(at)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basis_writes_v12_commands() {
        let d = line_path(&[(0.0, 0.0), (10.0, 10.0), (20.0, 0.0)], false);
        let letters: String = d.chars().filter(char::is_ascii_alphabetic).collect();
        assert_eq!(letters, "MLCCL");
        assert_eq!(line_path(&[(1.0, 2.0)], false), "M1,2Z");
        assert_eq!(line_path(&[(0.0, 0.0), (1.0, 1.0)], true), "M0,0L1,1");
    }

    #[test]
    fn positions_in_columns() {
        assert_eq!(position(3.0, 4.0).unwrap(), (1.0, 1.0));
        assert_eq!(position(-1.0, 4.0).unwrap(), (4.0, 0.0));
        assert!(position(0.0, 1.0).is_err());
        assert!(position(2.0, 0.5).is_err());
    }
}
