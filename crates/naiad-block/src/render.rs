// Ported from @mermaid-js/diagram-block 13.0.0, `src/render/render.ts`,
// `src/render/paint.ts`, `src/render/edges.ts`, `src/render/arrowheads.ts`,
// `src/render/metrics.ts` and `src/shapes/draw.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a laid-out block diagram, with v12's structure and class
//! names: `g.block` holding every block in pre-order (each a `g.node` translated to its
//! centre: its shape, then its label), then each edge's path with its arrowheads, then each
//! edge label.

use std::collections::HashMap;

use naiad_core::Diagnostic;
use naiad_core::jsnum::hypot;
use naiad_core::shared::shapes::kit::rounded_poly_path;
use naiad_core::svg::{
    Attrs, CheckedStyle, PathBuilder, Root, SvgWriter, Value, check_style, open_root, translate,
};
use naiad_core::theme::Theme;

use crate::layout::{BlockLayout, Placed, PlacedEdge, PlacedLabel};
use crate::model::{Block, BlockEdge, BlockModel};
use crate::shapes::{FRAME_INSET, Outline, Point, Shape};

const THICK_EDGE: f64 = 3.5;
const DOTTED_EDGE: &str = "2";

fn s(v: impl Into<String>) -> Option<Value> {
    Some(Value::Str(v.into()))
}

fn n(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

/// The arrowhead variables, as numbers.
struct Heads {
    gap: f64,
    length: f64,
    width: f64,
    circle_size: f64,
    circle_gap: f64,
    cross_size: f64,
    cross_gap: f64,
    cross_stroke_width: f64,
}

struct NodePaint {
    fill: String,
    stroke: String,
    stroke_width: String,
    text: String,
    shadow: Option<String>,
    ring_gap: f64,
}

struct EdgePaint {
    line: String,
    width: String,
    arrow: String,
    heads: Heads,
    /// The label's paint, read only when an edge has a label.
    label_fill: Option<String>,
    label_text: Option<String>,
}

/// What a laid-out diagram draws, so a render reads only the theme variables it refers to: a
/// variable nothing drawn uses is not declared in the root's style.
#[derive(Clone, Copy)]
struct Usage {
    has_edges: bool,
    has_edge_label: bool,
}

impl Usage {
    fn of(layout: &BlockLayout) -> Self {
        Self {
            has_edges: !layout.edges.is_empty(),
            has_edge_label: layout.edges.iter().any(|e| e.label.is_some()),
        }
    }
}

struct Slot {
    id: String,
    stroke: String,
    fill: Option<String>,
}

/// The composites' paint without a palette: the cluster colours, faded.
struct CompositePaint {
    fill: String,
    fill_opacity: f64,
    stroke: String,
    stroke_opacity: Option<f64>,
}

/// A composite's `clusterBkg` opacity and `clusterBorder` opacity (v12 `fade(…, 0.5)` and
/// `fade(…, 0.2)`).
const COMPOSITE_FILL_OPACITY: f64 = 0.5;
const COMPOSITE_STROKE_OPACITY: f64 = 0.2;

/// Whether `model` has a composite, without recursion (composites nest thousands deep).
fn has_composite(model: &BlockModel) -> bool {
    let mut stack: Vec<&Block> = model.blocks.iter().collect();
    while let Some(b) = stack.pop() {
        if b.is_composite() {
            return true;
        }
        stack.extend(b.children.iter());
    }
    false
}

/// The composites' paint where the theme has no composite palette and turns
/// `blockCompositeClusterPaint` on (the classic family); off, a composite keeps the leaves'
/// paint.
fn composite_paint(theme: &Theme, model: &BlockModel) -> Option<CompositePaint> {
    if theme.value("blockCompositeClusterPaint") != "true" {
        return None;
    }
    if !theme.palette("borderColorArray").is_empty() || !has_composite(model) {
        return None;
    }
    Some(CompositePaint {
        fill: theme.color("clusterBkg"),
        fill_opacity: COMPOSITE_FILL_OPACITY,
        stroke: theme.outline("clusterBorder"),
        stroke_opacity: (!theme.gradient()).then_some(COMPOSITE_STROKE_OPACITY),
    })
}

struct Paint<'a> {
    composite: Option<CompositePaint>,
    font: String,
    font_size: String,
    node: NodePaint,
    edge: Option<EdgePaint>,
    border: Vec<String>,
    bkg: Vec<String>,
    class_defs: HashMap<&'a str, &'a [String]>,
    checked: HashMap<String, CheckedStyle>,
}

impl Paint<'_> {
    /// The composite palette slot of the composite declared `order`-th.
    fn slot_of(&self, order: Option<usize>) -> Option<Slot> {
        let order = order?;
        if self.border.is_empty() {
            return None;
        }
        let slot = order % self.border.len();
        Some(Slot {
            id: format!("color-{slot}"),
            stroke: self.border[slot].clone(),
            fill: (!self.bkg.is_empty()).then(|| self.bkg[slot % self.bkg.len()].clone()),
        })
    }

    /// A block's style: its classes' declarations, then its own `style`.
    fn style_of(&mut self, block: &Block, warnings: &mut Vec<Diagnostic>) -> CheckedStyle {
        let mut decls: Vec<String> = Vec::new();
        for name in &block.classes {
            if let Some(styles) = self.class_defs.get(name.as_str()) {
                decls.extend(
                    styles
                        .iter()
                        .map(|s| naiad_core::preprocess::js_trim(s).to_owned()),
                );
            }
        }
        decls.extend(
            block
                .styles
                .iter()
                .map(|s| naiad_core::preprocess::js_trim(s).to_owned()),
        );
        let key = decls.join(";");
        if let Some(c) = self.checked.get(&key) {
            return c.clone();
        }
        let c = check_style(&decls, warnings);
        self.checked.insert(key, c.clone());
        c
    }
}

fn paints<'a>(theme: &Theme, model: &'a BlockModel, usage: Usage) -> Paint<'a> {
    let font = theme.font();
    let font_size = theme.length("fontSize");
    let node = NodePaint {
        fill: theme.color("mainBkg"),
        stroke: theme.outline("nodeBorder"),
        stroke_width: theme.length("strokeWidth"),
        text: theme.color("nodeTextColor"),
        shadow: (theme.value("dropShadow") != "none").then(|| theme.filter("dropShadow")),
        ring_gap: theme.number("doubleCircleGap"),
    };
    let edge = usage.has_edges.then(|| EdgePaint {
        line: theme.color("lineColor"),
        width: node.stroke_width.clone(),
        arrow: theme.color("arrowheadColor"),
        heads: Heads {
            gap: theme.number("arrowheadGap"),
            length: theme.number("arrowheadLength"),
            width: theme.number("arrowheadWidth"),
            circle_size: theme.number("circleArrowheadSize"),
            circle_gap: theme.number("circleArrowheadGap"),
            cross_size: theme.number("crossArrowheadSize"),
            cross_gap: theme.number("crossArrowheadGap"),
            cross_stroke_width: theme.number("crossArrowheadStrokeWidth"),
        },
        label_fill: usage
            .has_edge_label
            .then(|| theme.color("blockEdgeLabelBackground")),
        label_text: usage
            .has_edge_label
            .then(|| theme.color("blockEdgeLabelColor")),
    });
    let border = theme.palette("borderColorArray");
    let bkg = theme.palette("bkgColorArray");
    let mut class_defs: HashMap<&str, &[String]> = HashMap::new();
    for c in &model.class_defs {
        class_defs.entry(&c.id).or_insert(&c.styles);
    }
    let composite = composite_paint(theme, model);
    Paint {
        composite,
        font,
        font_size,
        node,
        edge,
        border,
        bkg,
        class_defs,
        checked: HashMap::new(),
    }
}

/// How a render runs.
pub struct RenderContext<'a> {
    /// The theme the styles come from.
    pub theme: &'a Theme,
    /// `block.useMaxWidth`.
    pub use_max_width: bool,
    /// The SVG element's id.
    pub id: &'a str,
}

/// Writes the block diagram as an SVG document; dropped style declarations warn into
/// `warnings`.
pub fn render_block(
    model: &BlockModel,
    layout: &BlockLayout,
    ctx: &RenderContext<'_>,
    warnings: &mut Vec<Diagnostic>,
) -> String {
    let usage = Usage::of(layout);
    let mut paint = paints(ctx.theme, model, usage);
    let by_id = model_blocks(model);
    let mut w = SvgWriter::with_line_hops(ctx.theme.line_hops());
    let b = layout.bounds;
    let width = b.width.ceil().max(1.0);
    let height = b.height.ceil().max(1.0);
    open_root(
        &mut w,
        &Root {
            class: "mermaid-block",
            roledescription: "block",
            view_box: [b.x, b.y, width, height],
            use_max_width: ctx.use_max_width,
            id: ctx.id,
            title: "",
            desc: "",
            theme: ctx.theme,
            font_family: &paint.font,
            font_size: Some(&paint.font_size),
        },
    );
    w.open("g", &[("class", s("block"))]);
    for p in &layout.blocks {
        if let Some(block) = by_id.get(p.id.as_str()) {
            draw_node(&mut w, ctx.theme, &mut paint, p, block, warnings);
        }
    }
    if let Some(edge) = &paint.edge {
        for e in &layout.edges {
            draw_edge(&mut w, edge, e, &model.edges[e.edge]);
        }
        if usage.has_edge_label {
            for e in &layout.edges {
                if let Some(label) = &e.label {
                    draw_edge_label(&mut w, edge, &model.edges[e.edge], label);
                }
            }
        }
    }
    w.close();
    w.close();
    w.finish()
}

/// Every model block by id.
fn model_blocks(model: &BlockModel) -> HashMap<&str, &Block> {
    let mut out = HashMap::new();
    let mut stack: Vec<&Block> = model.blocks.iter().collect();
    while let Some(b) = stack.pop() {
        out.entry(b.id.as_str()).or_insert(b);
        stack.extend(b.children.iter());
    }
    out
}

/// v12's class names on a block's group: its classes, else `default`, then `flowchart-label`.
fn node_class(block: &Block) -> String {
    let mut out = String::from("node");
    let mut any = false;
    for entry in &block.classes {
        for name in entry.split(|c: char| naiad_core::parser_kit::is_space(c as u32)) {
            let c: String = name
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                .collect();
            if !c.is_empty() {
                out.push(' ');
                out.push_str(&c);
                any = true;
            }
        }
    }
    if !any {
        out.push_str(" default");
    }
    out.push_str(" flowchart-label");
    out
}

fn draw_node(
    w: &mut SvgWriter,
    theme: &Theme,
    paint: &mut Paint<'_>,
    b: &Placed,
    block: &Block,
    warnings: &mut Vec<Diagnostic>,
) {
    let Some(outline) = &b.outline else { return };
    if b.shape == Shape::Space {
        return;
    }
    let style = paint.style_of(block, warnings);
    let slot = if block.is_composite() {
        paint.slot_of(b.color_index)
    } else {
        None
    };
    w.open(
        "g",
        &[
            ("class", s(node_class(block))),
            ("data-id", s(&b.id)),
            ("data-ast", s(&b.ast)),
            ("data-color-id", slot.as_ref().and_then(|sl| s(&sl.id))),
            ("transform", s(translate(b.centre.x, b.centre.y))),
        ],
    );
    // A composite's palette slot, else (without one) the cluster paint, else the leaves'. The
    // author's `style` and `classDef` win over all of them; an author's fill or stroke is opaque.
    let frame = if block.is_composite() && slot.is_none() {
        paint.composite.as_ref()
    } else {
        None
    };
    let fill = slot
        .as_ref()
        .and_then(|sl| sl.fill.clone())
        .or_else(|| frame.map(|f| f.fill.clone()))
        .unwrap_or_else(|| paint.node.fill.clone());
    let stroke = slot
        .as_ref()
        .map(|sl| sl.stroke.clone())
        .or_else(|| frame.map(|f| f.stroke.clone()))
        .unwrap_or_else(|| paint.node.stroke.clone());
    let fill_opacity = frame
        .filter(|_| style.shape.get("fill").is_none())
        .map(|f| f.fill_opacity);
    let stroke_opacity = frame
        .filter(|_| style.shape.get("stroke").is_none())
        .and_then(|f| f.stroke_opacity);
    let mut outline_attrs = Attrs::new()
        .with("fill", Value::Str(fill))
        .with("fill-opacity", fill_opacity.map(Value::Num))
        .with("stroke", Value::Str(stroke))
        .with("stroke-opacity", stroke_opacity.map(Value::Num))
        .with("stroke-width", Value::Str(paint.node.stroke_width.clone()))
        .with("filter", paint.node.shadow.clone().map(Value::Str));
    outline_attrs.extend(&style.shape);
    let line = Attrs::new()
        .with("stroke", outline_attrs.get("stroke").cloned())
        .with("stroke-width", outline_attrs.get("stroke-width").cloned());
    draw_shape(
        w,
        b.shape,
        outline,
        &outline_attrs,
        &line,
        paint.node.ring_gap,
    );
    if let Some(label) = &b.label {
        let fill = style.shape.str("fill");
        let ink = fill.filter(|f| !f.is_empty()).and_then(|f| theme.ink(f));
        let mut attrs = Attrs::new().with(
            "fill",
            Value::Str(ink.map_or_else(|| paint.node.text.clone(), str::to_owned)),
        );
        attrs.extend(&style.text);
        draw_label(w, label, b, &attrs);
    }
    w.close();
}

fn draw_label(w: &mut SvgWriter, label: &PlacedLabel, b: &Placed, attrs: &Attrs) {
    w.open("g", &[("class", s("label")), ("data-id", s(&b.id))]);
    let r = label.rect;
    w.label(
        &label.text,
        r.x + r.width / 2.0 - b.centre.x,
        r.y + r.height / 2.0 - b.centre.y,
        attrs,
    );
    w.close();
}

// ---- shapes -----------------------------------------------------------------------------

const CONTAINER: &str = "label-container";
const BLOCK_ARROW: &str = "label-container block-arrow";
const COMPOSITE: &str = "basic cluster composite label-container";

fn cylinder_parts(width: f64, height: f64, ry: f64) -> (f64, f64, f64, f64) {
    let ry = ry.min(height / 2.0);
    (width / 2.0, ry, -height / 2.0 + ry, height / 2.0 - ry)
}

/// The element an outline is written as, about the centre, and its geometry.
fn outline_element(o: &Outline) -> (&'static str, Attrs) {
    match o {
        Outline::Rect { width, height, rx } => (
            "rect",
            Attrs::new()
                .with("x", Value::Num(-width / 2.0))
                .with("y", Value::Num(-height / 2.0))
                .with("width", Value::Num(*width))
                .with("height", Value::Num(*height))
                .with("rx", (*rx > 0.0).then_some(Value::Num(*rx))),
        ),
        Outline::Polygon(points, _) => (
            "polygon",
            Attrs::new().with(
                "points",
                Value::Points(points.iter().flat_map(|p| [p.x, p.y]).collect()),
            ),
        ),
        Outline::Ellipse { rx, .. } => ("circle", Attrs::new().with("r", Value::Num(*rx))),
        Outline::Cylinder { width, height, ry } => {
            let (rx, ry, top, bottom) = cylinder_parts(*width, *height, *ry);
            let d = PathBuilder::new()
                .move_to(-rx, top)
                .arc_to(rx, ry, 0.0, false, true, rx, top)
                .line_to(rx, bottom)
                .arc_to(rx, ry, 0.0, false, true, -rx, bottom)
                .close()
                .done();
            ("path", Attrs::new().with("d", Value::Str(d)))
        }
    }
}

fn leaf_outline(w: &mut SvgWriter, o: &Outline, paint: &Attrs) {
    // A rounded polygon is drawn as its path, the corners curved (`drawPoly`).
    if let Outline::Polygon(points, r) = o
        && *r > 0.0
    {
        let flat: Vec<f64> = points.iter().flat_map(|p| [p.x, p.y]).collect();
        let attrs = Attrs::new()
            .with("d", Value::Str(rounded_poly_path(&flat, *r)))
            .with("class", Value::Str(CONTAINER.into()))
            .spread(paint);
        w.outline("node", "path", &attrs);
        return;
    }
    let (tag, geometry) = outline_element(o);
    let attrs = Attrs::new()
        .with("class", Value::Str(CONTAINER.into()))
        .spread(&geometry)
        .spread(paint);
    w.outline("node", tag, &attrs);
}

fn plain(w: &mut SvgWriter, class: &str, o: &Outline, paint: &Attrs) {
    let (tag, geometry) = outline_element(o);
    let attrs = Attrs::new()
        .with("class", Value::Str(class.into()))
        .spread(&geometry)
        .spread(paint);
    w.leaf(tag, &attrs);
}

fn divider(w: &mut SvgWriter, tag: &'static str, geometry: Attrs, line: &Attrs) {
    let attrs = geometry
        .spread(line)
        .with("fill", Value::Str("none".into()));
    w.outline("divider", tag, &attrs);
}

fn draw_shape(
    w: &mut SvgWriter,
    shape: Shape,
    o: &Outline,
    paint: &Attrs,
    line: &Attrs,
    ring_gap: f64,
) {
    match shape {
        Shape::Composite => plain(w, COMPOSITE, o, paint),
        Shape::BlockArrow => plain(w, BLOCK_ARROW, o, paint),
        Shape::FrRect => {
            leaf_outline(w, o, paint);
            if let Outline::Rect { width, height, .. } = o {
                let x = width / 2.0 - FRAME_INSET;
                let y = height / 2.0;
                let d = PathBuilder::new()
                    .move_to(-x, -y)
                    .line_to(-x, y)
                    .move_to(x, -y)
                    .line_to(x, y)
                    .done();
                divider(w, "path", Attrs::new().with("d", Value::Str(d)), line);
            }
        }
        Shape::Cyl => {
            leaf_outline(w, o, paint);
            if let Outline::Cylinder { width, height, ry } = o {
                let (rx, ry, top, _) = cylinder_parts(*width, *height, *ry);
                let rim = PathBuilder::new()
                    .move_to(-rx, top)
                    .arc_to(rx, ry, 0.0, false, false, rx, top)
                    .done();
                divider(w, "path", Attrs::new().with("d", Value::Str(rim)), line);
            }
        }
        Shape::DblCirc => {
            leaf_outline(w, o, paint);
            if let Outline::Ellipse { rx, .. } = o {
                divider(
                    w,
                    "circle",
                    Attrs::new().with("r", Value::Num((rx - ring_gap).max(0.0))),
                    line,
                );
            }
        }
        _ => leaf_outline(w, o, paint),
    }
}

// ---- edges ------------------------------------------------------------------------------

fn unit(a: Point, b: Point) -> Point {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let len = hypot(dx, dy);
    if len > 0.0 {
        Point {
            x: dx / len,
            y: dy / len,
        }
    } else {
        Point { x: 0.0, y: 1.0 }
    }
}

fn along(p: Point, u: Point, k: f64) -> Point {
    Point {
        x: p.x + u.x * k,
        y: p.y + u.y * k,
    }
}

/// An end of an edge: where it meets the outline, and the direction into the block.
#[derive(Clone, Copy)]
struct End {
    x: f64,
    y: f64,
    dx: f64,
    dy: f64,
}

fn edge_path(e: &PlacedEdge, trim_start: f64, trim_end: f64) -> (String, End, End) {
    let p = &e.points;
    let s0 = p[0];
    let t = p[p.len() - 1];
    if e.is_loop && p.len() == 4 {
        let u1 = unit(s0, p[1]);
        let u2 = unit(p[2], t);
        let from = along(s0, u1, trim_start);
        let c1 = along(p[1], u1, trim_start);
        let c2 = along(p[2], u2, -trim_end);
        let to = along(t, u2, -trim_end);
        let d = PathBuilder::new()
            .move_to(from.x, from.y)
            .curve_to(c1.x, c1.y, c2.x, c2.y, to.x, to.y)
            .done();
        return (
            d,
            End {
                x: s0.x,
                y: s0.y,
                dx: -u1.x,
                dy: -u1.y,
            },
            End {
                x: t.x,
                y: t.y,
                dx: u2.x,
                dy: u2.y,
            },
        );
    }
    let u = unit(s0, t);
    let len = hypot(t.x - s0.x, t.y - s0.y);
    let k = if trim_start + trim_end > len {
        len / (trim_start + trim_end)
    } else {
        1.0
    };
    let a = along(s0, u, trim_start * k);
    let b = along(t, u, -trim_end * k);
    (
        PathBuilder::new()
            .move_to(a.x, a.y)
            .line_to(b.x, b.y)
            .done(),
        End {
            x: s0.x,
            y: s0.y,
            dx: -u.x,
            dy: -u.y,
        },
        End {
            x: t.x,
            y: t.y,
            dx: u.x,
            dy: u.y,
        },
    )
}

fn marker_trim(kind: &str, g: &Heads) -> f64 {
    match kind {
        "arrow_point" => g.gap + (g.length - 1.0).max(0.0),
        "arrow_circle" => g.circle_gap + g.circle_size / 2.0,
        "arrow_cross" => g.cross_gap + g.cross_size / 2.0,
        _ => 0.0,
    }
}

fn marker(w: &mut SvgWriter, kind: &str, end: End, fill: &str, g: &Heads) {
    let End { x, y, dx, dy } = end;
    match kind {
        "arrow_point" => {
            let tip_x = x - dx * g.gap;
            let tip_y = y - dy * g.gap;
            let base_x = tip_x - dx * g.length;
            let base_y = tip_y - dy * g.length;
            let across_x = -dy * (g.width / 2.0);
            let across_y = dx * (g.width / 2.0);
            let d = PathBuilder::new()
                .move_to(tip_x, tip_y)
                .line_to(base_x + across_x, base_y + across_y)
                .line_to(base_x - across_x, base_y - across_y)
                .close()
                .done();
            w.leaf(
                "path",
                &[
                    ("class", s("marker")),
                    ("d", s(d)),
                    ("fill", s(fill)),
                    ("stroke", s("none")),
                ],
            );
        }
        "arrow_circle" => {
            let r = g.circle_size / 2.0;
            let back = g.circle_gap + r;
            w.leaf(
                "circle",
                &[
                    ("class", s("marker")),
                    ("cx", n(x - dx * back)),
                    ("cy", n(y - dy * back)),
                    ("r", n(r)),
                    ("fill", s(fill)),
                    ("stroke", s("none")),
                ],
            );
        }
        "arrow_cross" => {
            let half = g.cross_size / 2.0;
            let cx = x - dx * (g.cross_gap + half);
            let cy = y - dy * (g.cross_gap + half);
            let ux = (dx - dy) * half;
            let uy = (dy + dx) * half;
            let vx = (dx + dy) * half;
            let vy = (dy - dx) * half;
            let d = PathBuilder::new()
                .move_to(cx - ux, cy - uy)
                .line_to(cx + ux, cy + uy)
                .move_to(cx - vx, cy - vy)
                .line_to(cx + vx, cy + vy)
                .done();
            w.leaf(
                "path",
                &[
                    ("class", s("marker")),
                    ("d", s(d)),
                    ("stroke", s(fill)),
                    ("stroke-width", n(g.cross_stroke_width)),
                ],
            );
        }
        _ => {}
    }
}

fn draw_edge(w: &mut SvgWriter, p: &EdgePaint, e: &PlacedEdge, edge: &BlockEdge) {
    let (d, start, end) = edge_path(
        e,
        marker_trim(&edge.arrow_type_start, &p.heads),
        marker_trim(&edge.arrow_type_end, &p.heads),
    );
    let dotted = edge.pattern == "dotted";
    let width = if edge.thickness == "thick" {
        Value::Num(THICK_EDGE)
    } else {
        Value::Str(p.width.clone())
    };
    // Plain in every look, and where line hops find it.
    w.plain_edge(&[
        (
            "class",
            s(format!(
                "edge-thickness-{} edge-pattern-{} flowchart-link",
                edge.thickness, edge.pattern
            )),
        ),
        ("data-id", s(&edge.id)),
        ("data-ast", s(&edge.ast)),
        ("d", s(d)),
        ("fill", s("none")),
        ("stroke", s(&p.line)),
        ("stroke-width", Some(width)),
        (
            "stroke-dasharray",
            dotted.then(|| Value::Str(DOTTED_EDGE.into())),
        ),
        ("stroke-linecap", s(if dotted { "butt" } else { "round" })),
    ]);
    marker(w, &edge.arrow_type_start, start, &p.arrow, &p.heads);
    marker(w, &edge.arrow_type_end, end, &p.arrow, &p.heads);
}

fn draw_edge_label(w: &mut SvgWriter, p: &EdgePaint, edge: &BlockEdge, label: &PlacedLabel) {
    // The shared tag, centred in the room the layout gave it; block has no edge style, so the
    // border takes the line colour every edge is drawn in.
    let r = label.rect;
    let label_text = p.label_text.clone().unwrap_or_default();
    let label_fill = p.label_fill.clone().unwrap_or_default();
    let text = naiad_core::svg::Attrs::new().with("fill", Value::Str(label_text));
    naiad_core::shared::graph::edge_label(
        w,
        &label.text,
        (r.x + r.width / 2.0, r.y + r.height / 2.0),
        &edge.id,
        &naiad_core::shared::graph::TagPaint {
            fill: Some(Value::Str(label_fill)),
            stroke: Some(Value::Str(p.line.clone())),
            text: &text,
            patch: naiad_core::layout::units::PX_BUILDER.label_patch,
        },
    );
}
