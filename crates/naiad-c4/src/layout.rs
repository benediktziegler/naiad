// Ported from mermaid 12.3.0, `src/diagrams/c4/c4Renderer.ts` (`Bounds`, `drawInsideBoundary`,
// `drawC4ShapeArray`, `drawRels`, `draw`), `src/diagrams/c4/svgDraw.ts` (`drawBoundary`,
// `drawRels`, `_drawTextCandidateFunc`), `src/diagrams/c4/c4ShapeAdapter.ts`,
// `src/rendering-util/rendering-elements/shapes/` (`c4LabelHelper.ts`, `person.ts`,
// `roundedRect.ts`, `drawRect.ts`, `cylinder.ts`, `tiltedCylinder.ts`, `subroutine.ts`,
// `util.ts`) and `src/rendering-util/rendering-elements/intersect/`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Lays out a C4 diagram as Mermaid 12 does: boundaries in rows, elements in rows inside
//! them, each element measured by drawing its shape, relations as straight lines (the first)
//! or quadratic curves between the shapes' outlines.

use std::collections::HashMap;

use naiad_core::preprocess::js_trim;
use naiad_core::text::Measurer;
use naiad_core::v12::{decode_entities, sanitize_text};
use naiad_core::{Diagnostic, Range};

use crate::config::{C4Config, is_bold};
use crate::model::{Bag, C4Model, Prop, Val, parse_int};
use crate::text::{Line, TextFont, Texts, split_breaks};

/// The screen width v12 lays boundaries out in (`screen.availWidth`); naiad fixes it.
pub const SCREEN_WIDTH: f64 = 1200.0;
/// The deepest boundary nesting naiad lays out (Mermaid 12 recurses until the stack ends).
pub const DEPTH_LIMIT: usize = 200;
/// The corner radius of rounded shapes (the theme's `radius`).
pub const RADIUS: f64 = 12.0;
/// The gap between a label's sections.
const SECTION_GAP: f64 = 3.0;
const MIN_WRAP_WIDTH: f64 = 32.0;

/// How an element is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeShape {
    /// A head over a rounded body.
    Person,
    /// A rounded rectangle.
    Rounded,
    /// A database cylinder.
    Cylinder,
    /// A horizontal cylinder (a queue).
    HCyl,
    /// A framed rectangle (a component).
    FrRect,
}

/// An element's outline, relative to its centre.
#[derive(Debug, Clone, PartialEq)]
pub enum Outline {
    /// The body rectangle and the head circle of a person.
    Person {
        /// Body left.
        x: f64,
        /// Body top.
        y: f64,
        /// Body width.
        width: f64,
        /// Body height.
        height: f64,
        /// Body corner radius.
        r: f64,
        /// Head centre y.
        cy: f64,
        /// Head radius.
        head: f64,
    },
    /// A rounded rectangle.
    Rect {
        /// Left.
        x: f64,
        /// Top.
        y: f64,
        /// Width.
        width: f64,
        /// Height.
        height: f64,
    },
    /// A vertical cylinder: its width, body height and the ends' radii.
    Cylinder {
        /// Width.
        w: f64,
        /// Body height.
        h: f64,
        /// Horizontal radius of the ends.
        rx: f64,
        /// Vertical radius of the ends.
        ry: f64,
    },
    /// A horizontal cylinder.
    HCyl {
        /// Body width.
        w: f64,
        /// Height.
        h: f64,
        /// Horizontal radius of the ends.
        rx: f64,
        /// Vertical radius of the ends.
        ry: f64,
    },
    /// A framed rectangle: the inner width and the height.
    Frame {
        /// Inner width.
        w: f64,
        /// Height.
        h: f64,
    },
}

impl Outline {
    /// The translation of a path or polygon outline.
    pub fn at(&self) -> (f64, f64) {
        match *self {
            Outline::Cylinder { w, h, ry, .. } => (-w / 2.0, -(h / 2.0 + ry)),
            Outline::HCyl { w, h, .. } | Outline::Frame { w, h } => (-w / 2.0, h / 2.0),
            _ => (0.0, 0.0),
        }
    }

    /// The path data of a cylinder, numbers written with `f`.
    pub fn path(&self, f: &dyn Fn(f64) -> String) -> Option<String> {
        match *self {
            Outline::Cylinder { w, h, rx, ry } => Some(format!(
                "M0,{ry} a{rx},{ry} 0,0,0 {w},0 a{rx},{ry} 0,0,0 {mw},0 l0,{h} a{rx},{ry} 0,0,0 {w},0 l0,{mh}",
                ry = f(ry),
                rx = f(rx),
                w = f(w),
                mw = f(-w),
                h = f(h),
                mh = f(-h),
            )),
            Outline::HCyl { w, h, rx, ry } => Some(format!(
                "M0,0\n    a{rx},{ry} 0,0,1 0,{mh}\n    l{w},0\n    a{rx},{ry} 0,0,1 0,{h}\n    M{w},{mh}\n    a{rx},{ry} 0,0,0 0,{h}\n    l{mw},0",
                rx = f(rx),
                ry = f(ry),
                h = f(h),
                mh = f(-h),
                w = f(w),
                mw = f(-w),
            )),
            _ => None,
        }
    }

    /// The points of a framed rectangle.
    pub fn points(&self) -> Option<Vec<(f64, f64)>> {
        match *self {
            Outline::Frame { w, h } => Some(frame_points(w, h)),
            _ => None,
        }
    }
}

fn frame_points(w: f64, h: f64) -> Vec<(f64, f64)> {
    vec![
        (0.0, 0.0),
        (w, 0.0),
        (w, -h),
        (0.0, -h),
        (0.0, 0.0),
        (-8.0, 0.0),
        (w + 8.0, 0.0),
        (w + 8.0, -h),
        (-8.0, -h),
        (-8.0, 0.0),
    ]
}

/// One section of an element's label (name, stereotype or description).
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    /// `c4-name`, `c4-type` or `c4-descr`.
    pub class: &'static str,
    /// The section's translation inside the label.
    pub at: (f64, f64),
    /// The lines, as words.
    pub lines: Vec<Line>,
    /// The font size.
    pub size: f64,
    /// Bold.
    pub bold: bool,
}

/// A laid-out element.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapeDraw {
    /// The alias, as v12 writes it into the id.
    pub alias: String,
    /// The element type (`person`, `external_system_db`, …).
    pub ty: String,
    /// The shape.
    pub shape: NodeShape,
    /// The centre.
    pub center: (f64, f64),
    /// The outline.
    pub outline: Outline,
    /// The label's translation.
    pub label_at: (f64, f64),
    /// The label's sections.
    pub sections: Vec<Section>,
    /// The label's font size.
    pub font_size: f64,
    /// The fill (`bgColor` or the type's), if any.
    pub fill: Option<String>,
    /// The stroke (`borderColor` or the type's), if any.
    pub stroke: Option<String>,
    /// The label colour (`fontColor`, white).
    pub font_color: String,
}

/// A line of text as v12's `_drawTextCandidateFunc` writes it: one `<text>` with a `<tspan>`.
#[derive(Debug, Clone, PartialEq)]
pub struct TextLine {
    /// Anchor x (the text is centred on it).
    pub x: f64,
    /// Baseline y (the text is centred on it vertically).
    pub y: f64,
    /// The `<tspan>`'s `dy`.
    pub dy: f64,
    /// The text.
    pub text: String,
    /// Font size.
    pub size: f64,
    /// Bold.
    pub bold: bool,
    /// Italic.
    pub italic: bool,
    /// Fill.
    pub fill: String,
}

/// A laid-out boundary or deployment node.
#[derive(Debug, Clone, PartialEq)]
pub struct BoundaryDraw {
    /// Left.
    pub x: f64,
    /// Top.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
    /// Dashed (boundaries; deployment nodes are solid).
    pub dashed: bool,
    /// The fill (`bgColor`, `none`).
    pub fill: String,
    /// The stroke (`borderColor`, `#444444`).
    pub stroke: String,
    /// The label, type and description lines.
    pub texts: Vec<TextLine>,
}

/// A laid-out relation.
#[derive(Debug, Clone, PartialEq)]
pub struct RelDraw {
    /// A straight line (the first relation) rather than a curve.
    pub straight: bool,
    /// Where it starts.
    pub start: (f64, f64),
    /// Where it ends.
    pub end: (f64, f64),
    /// An arrow head at the start (`BiRel`, `Rel_Back`).
    pub arrow_start: bool,
    /// An arrow head at the end (all but `Rel_Back`).
    pub arrow_end: bool,
    /// The stroke (`lineColor`, `#444444`).
    pub stroke: String,
    /// The label and technology lines.
    pub texts: Vec<TextLine>,
}

impl RelDraw {
    /// The curve's control point.
    pub fn control(&self) -> (f64, f64) {
        let (s, e) = (self.start, self.end);
        (
            s.0 + (e.0 - s.0) / 2.0 - (e.0 - s.0) / 4.0,
            s.1 + (e.1 - s.1) / 2.0,
        )
    }
}

/// A drawn item, in document order.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    /// An element.
    Shape(ShapeDraw),
    /// A boundary, drawn after what it contains.
    Boundary(BoundaryDraw),
}

/// A laid-out C4 diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct C4Layout {
    /// The `viewBox`.
    pub view_box: [f64; 4],
    /// Elements and boundaries in drawing order.
    pub items: Vec<Item>,
    /// The relations.
    pub rels: Vec<RelDraw>,
    /// The title and where v12 puts it.
    pub title: Option<(f64, f64, String)>,
}

// ---- values as JavaScript reads them --------------------------------------------------------

fn prop_string(p: &Prop) -> String {
    match p {
        Prop::Null => "null".to_owned(),
        Prop::Bool(b) => b.to_string(),
        Prop::Num(n) => naiad_core::jsnum::to_string(*n),
        Prop::Val(v) => v.js_string(),
        Prop::Text(_) => "[object Object]".to_owned(),
    }
}

fn truthy(p: Option<&Prop>) -> bool {
    match p {
        None | Some(Prop::Null) => false,
        Some(Prop::Bool(b)) => *b,
        Some(Prop::Num(n)) => *n != 0.0 && !n.is_nan(),
        Some(Prop::Val(v)) => v.truthy(),
        Some(Prop::Text(_)) => true,
    }
}

/// `bag[key] ? String(bag[key]) : fallback`.
fn or_default(bag: &Bag, key: &str, fallback: &str) -> String {
    let p = bag.get(key);
    if truthy(p) {
        prop_string(p.expect("truthy"))
    } else {
        fallback.to_owned()
    }
}

/// `x ? parseInt(String(x)) : 0`.
fn offset(bag: &Bag, key: &str) -> f64 {
    let p = bag.get(key);
    if truthy(p) {
        parse_int(&prop_string(p.expect("truthy")))
    } else {
        0.0
    }
}

/// A key for grouping by an alias or parent: text by value, `$key` objects by identity.
fn key_of(v: Option<&Val>) -> Option<String> {
    match v? {
        Val::Str(s) => Some(format!("s{s}")),
        Val::Kv { id, .. } => Some(format!("k{id}")),
    }
}

fn layout_error(message: impl Into<String>) -> Diagnostic {
    Diagnostic::error("C4_LAYOUT", message, Range::default())
}

// ---- text ----------------------------------------------------------------------------------

/// A text measured by `calcC4ShapeTextWH`.
#[derive(Debug, Clone, Default)]
struct Measured {
    text: String,
    width: f64,
    height: f64,
    y: f64,
}

struct Ctx<'a> {
    texts: Texts<'a>,
    config: &'a C4Config,
    shape_in_row: f64,
    boundary_in_row: f64,
    global_max_x: f64,
    global_max_y: f64,
    items: Vec<Item>,
    /// Where each element and boundary was drawn: centre, size and intersect.
    placed_shapes: Vec<Option<Placed>>,
    placed_boundaries: Vec<Option<Placed>>,
    shapes_by_parent: HashMap<String, Vec<usize>>,
    boundaries_by_parent: HashMap<String, Vec<usize>>,
    /// The first element and boundary with each alias.
    shape_by_alias: HashMap<String, usize>,
    boundary_by_alias: HashMap<String, usize>,
    /// Measured boundary texts (label, type, description), per boundary.
    boundary_texts: Vec<[Option<Measured>; 3]>,
    /// Elements and boundaries drawn so far, and how many may be (see [`DRAW_BUDGET`]).
    drawn: usize,
    budget: usize,
}

/// How many times over a layout may draw each element and boundary. Mermaid 12 draws a
/// boundary's contents again for every boundary with its alias, so repeated aliases (which
/// `UpdateElementStyle` can create) and alias cycles multiply the work; naiad stops with
/// `NODE_LIMIT` past this.
pub const DRAW_BUDGET: usize = 4;

/// The error for a layout past its [`DRAW_BUDGET`].
fn over_budget() -> Diagnostic {
    Diagnostic::error(
        "NODE_LIMIT",
        format!(
            "C4 boundaries repeat or contain each other: naiad draws each element and boundary \
             at most {DRAW_BUDGET} times."
        ),
        Range::default(),
    )
}

impl Ctx<'_> {
    /// `calcC4ShapeTextWH` for a text that has no width yet.
    fn measure(&self, text: &str, wrap: bool, f: TextFont, limit: f64) -> Measured {
        if wrap {
            let text = self.texts.wrap_label(text, limit, f);
            let height = self.texts.dims(&text, f).1;
            Measured {
                text,
                width: limit,
                height,
                y: 0.0,
            }
        } else {
            let mut width: f64 = 0.0;
            let mut height = 0.0;
            for line in split_breaks(text) {
                let (w, h) = self.texts.dims(line, f);
                width = width.max(w);
                height += h;
            }
            Measured {
                text: text.to_owned(),
                width,
                height,
                y: 0.0,
            }
        }
    }

    fn boundary_label_font(&self) -> TextFont {
        TextFont {
            size: self.config.boundary_font.size + 2.0,
            bold: true,
        }
    }

    fn boundary_font(&self, delta: f64) -> TextFont {
        TextFont {
            size: self.config.boundary_font.size + delta,
            bold: self.config.boundary_font.bold(),
        }
    }

    fn message_font(&self) -> TextFont {
        TextFont {
            size: self.config.message_font.size,
            bold: self.config.message_font.bold(),
        }
    }
}

/// The geometry of a placed element or boundary: what `getIntersectPoints` reads.
#[derive(Debug, Clone)]
struct Placed {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    /// The node's centre and size as its shape measured them.
    node: Node,
    hit: Hit,
}

#[derive(Debug, Clone, Copy)]
struct Node {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[derive(Debug, Clone)]
enum Hit {
    Rect,
    Polygon(Vec<(f64, f64)>),
    Cylinder { rx: f64, ry: f64 },
    HCyl { rx: f64, ry: f64 },
}

// ---- intersections (rendering-elements/intersect) -------------------------------------------

fn intersect_rect(node: Node, point: (f64, f64)) -> (f64, f64) {
    let (x, y) = (node.x, node.y);
    let dx = point.0 - x;
    let dy = point.1 - y;
    let mut w = node.width / 2.0;
    let mut h = node.height / 2.0;
    let (sx, sy);
    if dy.abs() * w > dx.abs() * h {
        if dy < 0.0 {
            h = -h;
        }
        sx = if dy == 0.0 { 0.0 } else { h * dx / dy };
        sy = h;
    } else {
        if dx < 0.0 {
            w = -w;
        }
        sx = w;
        sy = if dx == 0.0 { 0.0 } else { w * dy / dx };
    }
    (x + sx, y + sy)
}

fn intersect_line(
    p1: (f64, f64),
    p2: (f64, f64),
    q1: (f64, f64),
    q2: (f64, f64),
) -> Option<(f64, f64)> {
    let same_sign = |a: f64, b: f64| a * b > 0.0;
    let a1 = p2.1 - p1.1;
    let b1 = p1.0 - p2.0;
    let c1 = p2.0 * p1.1 - p1.0 * p2.1;
    let r3 = a1 * q1.0 + b1 * q1.1 + c1;
    let r4 = a1 * q2.0 + b1 * q2.1 + c1;
    let epsilon = 1e-6;
    if r3 != 0.0 && r4 != 0.0 && same_sign(r3, r4) {
        return None;
    }
    let a2 = q2.1 - q1.1;
    let b2 = q1.0 - q2.0;
    let c2 = q2.0 * q1.1 - q1.0 * q2.1;
    let r1 = a2 * p1.0 + b2 * p1.1 + c2;
    let r2 = a2 * p2.0 + b2 * p2.1 + c2;
    if r1.abs() < epsilon && r2.abs() < epsilon && same_sign(r1, r2) {
        return None;
    }
    let denom = a1 * b2 - a2 * b1;
    if denom == 0.0 {
        return None;
    }
    Some(((b1 * c2 - b2 * c1) / denom, (a2 * c1 - a1 * c2) / denom))
}

fn intersect_polygon(node: Node, poly: &[(f64, f64)], point: (f64, f64)) -> (f64, f64) {
    let (x1, y1) = (node.x, node.y);
    let min_x = poly.iter().fold(f64::INFINITY, |m, p| js_min(m, p.0));
    let min_y = poly.iter().fold(f64::INFINITY, |m, p| js_min(m, p.1));
    let left = x1 - node.width / 2.0 - min_x;
    let top = y1 - node.height / 2.0 - min_y;
    let mut hits = Vec::new();
    for i in 0..poly.len() {
        let p1 = poly[i];
        let p2 = poly[if i + 1 < poly.len() { i + 1 } else { 0 }];
        if let Some(h) = intersect_line(
            (x1, y1),
            point,
            (left + p1.0, top + p1.1),
            (left + p2.0, top + p2.1),
        ) {
            hits.push(h);
        }
    }
    if hits.is_empty() {
        return (x1, y1);
    }
    let dist = |p: &(f64, f64)| ((p.0 - point.0).powi(2) + (p.1 - point.1).powi(2)).sqrt();
    // Array.prototype.sort is stable; the comparator is `<` then `===`.
    hits.sort_by(|p, q| {
        let (a, b) = (dist(p), dist(q));
        if a < b {
            std::cmp::Ordering::Less
        } else if a == b {
            std::cmp::Ordering::Equal
        } else {
            std::cmp::Ordering::Greater
        }
    });
    hits[0]
}

/// `Math.min` and `Math.max`, NaN-propagating.
fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

impl Placed {
    fn intersect(&self, point: (f64, f64)) -> (f64, f64) {
        let node = self.node;
        match &self.hit {
            Hit::Rect => intersect_rect(node, point),
            Hit::Polygon(points) => intersect_polygon(node, points, point),
            &Hit::Cylinder { rx, ry } => {
                let mut pos = intersect_rect(node, point);
                let x = pos.0 - node.x;
                if rx != 0.0
                    && (x.abs() < node.width / 2.0
                        || x.abs() == node.width / 2.0
                            && (pos.1 - node.y).abs() > node.height / 2.0 - ry)
                {
                    let mut y = ry * ry * (1.0 - x * x / (rx * rx));
                    if y > 0.0 {
                        y = y.sqrt();
                    }
                    y = ry - y;
                    if point.1 - node.y > 0.0 {
                        y = -y;
                    }
                    pos.1 += y;
                }
                pos
            }
            &Hit::HCyl { rx, ry } => {
                let mut pos = intersect_rect(node, point);
                let y = pos.1 - node.y;
                if ry != 0.0
                    && (y.abs() < node.height / 2.0
                        || y.abs() == node.height / 2.0
                            && (pos.0 - node.x).abs() > node.width / 2.0 - rx)
                {
                    let mut x = rx * rx * (1.0 - y * y / (ry * ry));
                    if x != 0.0 {
                        x = x.abs().sqrt();
                    }
                    x = rx - x;
                    if point.0 - node.x > 0.0 {
                        x = -x;
                    }
                    pos.0 += x;
                }
                pos
            }
        }
    }
}

// ---- shapes ---------------------------------------------------------------------------------

const QUEUE_SHAPES: [&str; 6] = [
    "system_queue",
    "external_system_queue",
    "container_queue",
    "external_container_queue",
    "component_queue",
    "external_component_queue",
];
const DB_SHAPES: [&str; 6] = [
    "system_db",
    "external_system_db",
    "container_db",
    "external_container_db",
    "component_db",
    "external_component_db",
];

/// `SHAPE_KEYWORDS[value.toLowerCase()]`; `Err` for the names of `Object.prototype`'s
/// lower-case properties, which v12 finds there and then has no shape for.
fn keyword_shape(value: Option<&str>) -> Result<Option<NodeShape>, Diagnostic> {
    let Some(v) = value.filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    Ok(match v.to_lowercase().as_str() {
        "person" => Some(NodeShape::Person),
        "box" | "rounded" => Some(NodeShape::Rounded),
        "cylinder" | "database" | "db" => Some(NodeShape::Cylinder),
        "queue" | "pipe" => Some(NodeShape::HCyl),
        "component" => Some(NodeShape::FrRect),
        "constructor" | "__proto__" => {
            return Err(layout_error(format!("C4 has no shape named {v:?}.")));
        }
        _ => None,
    })
}

/// `resolveNodeShape`.
fn resolve_shape(bag: &Bag, ty: &str) -> Result<NodeShape, Diagnostic> {
    let explicit = match keyword_shape(bag.string("shape"))? {
        Some(s) => Some(s),
        None => keyword_shape(bag.string("sprite"))?,
    };
    if let Some(s) = explicit {
        return Ok(s);
    }
    if let Some(tags) = bag.string("tags").filter(|t| !t.is_empty()) {
        for tag in tags.split(',') {
            if let Some(s) = keyword_shape(Some(js_trim(tag)))? {
                return Ok(s);
            }
        }
    }
    Ok(if ty == "person" || ty == "external_person" {
        NodeShape::Person
    } else if DB_SHAPES.contains(&ty) {
        NodeShape::Cylinder
    } else if QUEUE_SHAPES.contains(&ty) {
        NodeShape::HCyl
    } else {
        NodeShape::Rounded
    })
}

/// `stereotypeLabel`.
fn stereotype_label(ty: &str) -> String {
    let base = ty.strip_prefix("external_").unwrap_or(ty);
    let base = base
        .strip_suffix("_db")
        .or_else(|| base.strip_suffix("_queue"))
        .unwrap_or(base);
    match base {
        "person" => "Person".to_owned(),
        "system" => "Software System".to_owned(),
        "container" => "Container".to_owned(),
        "component" => "Component".to_owned(),
        other => other.replace('_', " "),
    }
}

/// `generateCirclePoints` (the points mirrored through the origin, as v12 returns them).
fn circle_points(cx: f64, cy: f64, r: f64, n: usize, start: f64, end: f64) -> Vec<(f64, f64)> {
    let start_rad = start * std::f64::consts::PI / 180.0;
    let end_rad = end * std::f64::consts::PI / 180.0;
    let step = (end_rad - start_rad) / (n as f64 - 1.0);
    (0..n)
        .map(|i| {
            let angle = start_rad + i as f64 * step;
            (-(cx + r * angle.cos()), -(cy + r * angle.sin()))
        })
        .collect()
}

/// A label as `c4LabelHelper` lays it out.
struct Label {
    sections: Vec<Section>,
    /// The bounding box of the sections (x, y, width, height).
    bbox: (f64, f64, f64, f64),
    /// The width and height the sections stack to.
    total: (f64, f64),
}

fn union(a: Option<[f64; 4]>, b: [f64; 4]) -> [f64; 4] {
    match a {
        Some(a) => [
            js_min(a[0], b[0]),
            js_min(a[1], b[1]),
            js_max(a[2], b[2]),
            js_max(a[3], b[3]),
        ],
        None => b,
    }
}

impl Ctx<'_> {
    /// `c4LabelHelper`.
    fn label(&self, texts: &[(&'static str, String)], width: f64, size: f64, bold: bool) -> Label {
        let mut measured = Vec::new();
        for (class, text) in texts {
            let s = match *class {
                "c4-type" => 0.75 * size,
                "c4-descr" => 0.82 * size,
                _ => size,
            };
            let b = *class == "c4-name" || bold;
            let clean = sanitize_text(&decode_entities(text));
            let lines = self.texts.label_lines(
                &clean,
                width,
                TextFont {
                    size: s,
                    bold: false,
                },
            );
            let f = TextFont { size: s, bold: b };
            let (ascent, descent) = self.texts.ascent_descent(f);
            let mut acc: Option<[f64; 4]> = None;
            for (i, line) in lines.iter().enumerate() {
                if line.is_empty() {
                    continue;
                }
                let w = self.texts.line_width(line, f);
                let base = (i as f64 * 1.1 - 0.1 + 1.1) * s;
                acc = Some(union(
                    acc,
                    [-w / 2.0, base - ascent, w / 2.0, base + descent],
                ));
            }
            let bx = acc.map_or((0.0, 0.0, 0.0, 0.0), |a| {
                (a[0], a[1], a[2] - a[0], a[3] - a[1])
            });
            measured.push((*class, lines, s, b, bx, acc.is_some()));
        }
        let total_width = measured.iter().fold(0.0, |m: f64, x| js_max(m, x.4.2));
        let mut y = 0.0;
        let mut sections = Vec::new();
        let mut bbox: Option<[f64; 4]> = None;
        for (class, lines, s, b, bx, drawn) in measured {
            let at = (total_width / 2.0 - bx.0 - bx.2 / 2.0, y - bx.1);
            if drawn {
                bbox = Some(union(
                    bbox,
                    [
                        bx.0 + at.0,
                        bx.1 + at.1,
                        bx.0 + bx.2 + at.0,
                        bx.1 + bx.3 + at.1,
                    ],
                ));
            }
            sections.push(Section {
                class,
                at,
                lines,
                size: s,
                bold: b,
            });
            y += bx.3 + SECTION_GAP;
        }
        let total_height = if sections.is_empty() {
            0.0
        } else {
            y - SECTION_GAP
        };
        let bbox = bbox.map_or((0.0, 0.0, 0.0, 0.0), |a| {
            (a[0], a[1], a[2] - a[0], a[3] - a[1])
        });
        Label {
            sections,
            bbox,
            total: (total_width, total_height),
        }
    }

    /// Draws element `i` with its shape handler: its outline, label and size.
    fn shape(&self, bag: &Bag) -> Result<(ShapeDraw, Node, Hit), Diagnostic> {
        let ty = bag.text_str("typeC4Shape");
        let shape = resolve_shape(bag, &ty)?;
        let config = self.config;
        let p = config.c4_shape_padding;
        let style = config.element(&ty);
        let size = style.map_or(16.0, |s| s.font.size);
        let bold = style.is_some_and(|s| is_bold(&s.font.weight));
        // `node.width` when the label is laid out.
        let w0 = config.width;
        let node_width = match shape {
            NodeShape::Cylinder if w0 != 0.0 => (w0 - p).max(8.0),
            NodeShape::HCyl if w0 != 0.0 => (w0 - p / 2.0).max(10.0),
            _ => w0,
        };
        let wrap_width = if node_width != 0.0 {
            (node_width - 2.0 * p).max(MIN_WRAP_WIDTH)
        } else {
            // `flowchart.wrappingWidth`, at v12's default (a known gap: naiad does not read
            // the flowchart section here).
            120.0
        };
        let width = if config.wrap {
            wrap_width
        } else {
            f64::INFINITY
        };
        let name = match bag.text("label") {
            Some(Val::Str(s)) => s.clone(),
            _ => String::new(),
        };
        let stereotype = match bag.text("techn") {
            Some(t) if t.truthy() => format!("[{}: {}]", stereotype_label(&ty), t.js_string()),
            _ => format!("[{}]", stereotype_label(&ty)),
        };
        let mut texts = Vec::new();
        if !name.is_empty() {
            texts.push(("c4-name", name));
        }
        texts.push(("c4-type", stereotype));
        match bag.text("descr") {
            Some(Val::Str(s)) if !s.is_empty() => texts.push(("c4-descr", s.clone())),
            Some(Val::Kv { .. }) => {
                return Err(layout_error("A C4 element's description must be text."));
            }
            _ => {}
        }
        let label = self.label(&texts, width, size, bold);
        let (bx, by, bw, bh) = label.bbox;
        let centered = (-label.total.0 / 2.0, -label.total.1 / 2.0);
        let (outline, label_at, node, hit) = match shape {
            NodeShape::Rounded => {
                let tw = (bw + 2.0 * p).max(w0);
                let th = bh + 2.0 * p;
                let outline = Outline::Rect {
                    x: -tw / 2.0,
                    y: -th / 2.0,
                    width: tw,
                    height: th,
                };
                (outline, centered, (tw, th), Hit::Rect)
            }
            NodeShape::FrRect => {
                let tw = (bw + 16.0 + p).max(w0);
                let th = bh + p;
                let w = tw - 16.0;
                let h = th;
                let outline = Outline::Frame { w, h };
                (
                    outline,
                    centered,
                    (w + 16.0, h),
                    Hit::Polygon(frame_points(w, h)),
                )
            }
            NodeShape::Person => {
                let w = (bw + p * 2.0).max(w0).max(100.0);
                let head = (w * 0.23).clamp(16.0, 56.0);
                let overlap = head * 0.27;
                let body_height = (bh + p * 2.0).max(0.0);
                let body_r = (w * 0.177).min(body_height * 0.45);
                let total = body_height + 2.0 * head - overlap;
                let top = -total / 2.0;
                let body_top = top + 2.0 * head - overlap;
                let outline = Outline::Person {
                    x: -w / 2.0,
                    y: body_top,
                    width: w,
                    height: body_height,
                    r: body_r,
                    cy: top + head,
                    head,
                };
                let body_center = body_top + body_height / 2.0;
                let label_at = (-(bw / 2.0) - bx, body_center - bh / 2.0 - by);
                let head_cy = top + head;
                let phi =
                    (((body_top - head_cy) / head).min(1.0)).asin() * 180.0 / std::f64::consts::PI;
                let mut points = circle_points(0.0, -head_cy, head, 24, 180.0 + phi, -phi);
                points.extend(circle_points(
                    -(-w / 2.0 + body_r),
                    -(body_top + body_r),
                    body_r,
                    12,
                    90.0,
                    0.0,
                ));
                points.extend(circle_points(
                    -(-w / 2.0 + body_r),
                    -(total / 2.0 - body_r),
                    body_r,
                    12,
                    360.0,
                    270.0,
                ));
                points.extend(circle_points(
                    -(w / 2.0 - body_r),
                    -(total / 2.0 - body_r),
                    body_r,
                    12,
                    270.0,
                    180.0,
                ));
                points.extend(circle_points(
                    -(w / 2.0 - body_r),
                    -(body_top + body_r),
                    body_r,
                    12,
                    180.0,
                    90.0,
                ));
                // The group's box: the body and the head.
                let left = js_min(-w / 2.0, -head);
                let right = js_max(w / 2.0, head);
                let size = (right - left, body_top + body_height - top);
                (outline, label_at, size, Hit::Polygon(points))
            }
            NodeShape::Cylinder => {
                let w = node_width.max(bw) + p;
                let rx = w / 2.0;
                let ry = rx / (2.5 + w / 50.0);
                let h = bh + p + ry;
                let outline = Outline::Cylinder { w, h, rx, ry };
                let label_at = (-(bw / 2.0) - bx, -(bh / 2.0) + p / 1.5 - by);
                (
                    outline,
                    label_at,
                    (w, h + 2.0 * ry),
                    Hit::Cylinder { rx, ry },
                )
            }
            NodeShape::HCyl => {
                let h = bh + p / 2.0;
                let ry = h / 2.0;
                let rx = ry / (2.5 + h / 50.0);
                let w = node_width.max(bw) + rx + p / 2.0;
                let outline = Outline::HCyl { w, h, rx, ry };
                let label_at = (-(bw / 2.0) - rx - bx, -(bh / 2.0) - by);
                (outline, label_at, (w + 2.0 * rx, h), Hit::HCyl { rx, ry })
            }
        };
        let colors = |own: &str, typed: Option<&String>| -> Option<String> {
            match bag.get(own) {
                Some(p) if *p != Prop::Null => truthy(Some(p)).then(|| prop_string(p)),
                _ => typed.filter(|c| !c.is_empty()).cloned(),
            }
        };
        let draw = ShapeDraw {
            alias: bag.val("alias").map(Val::js_string).unwrap_or_default(),
            ty: ty.clone(),
            shape,
            center: (0.0, 0.0),
            outline,
            label_at,
            sections: label.sections,
            font_size: size,
            fill: colors("bgColor", style.map(|s| &s.bg_color)),
            stroke: colors("borderColor", style.map(|s| &s.border_color)),
            font_color: match bag.get("fontColor") {
                Some(p) if *p != Prop::Null => prop_string(p),
                _ => "#FFFFFF".to_owned(),
            },
        };
        let node = Node {
            x: 0.0,
            y: 0.0,
            width: node.0,
            height: node.1,
        };
        Ok((draw, node, hit))
    }
}

// ---- bounds ---------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Default)]
struct Data {
    startx: Option<f64>,
    stopx: Option<f64>,
    starty: Option<f64>,
    stopy: Option<f64>,
}

#[derive(Debug, Clone, Default)]
struct Bounds {
    data: Data,
    width_limit: f64,
    next: Data,
    cnt: f64,
}

/// A JavaScript number that may be `undefined`, in arithmetic.
fn n(v: Option<f64>) -> f64 {
    v.unwrap_or(f64::NAN)
}

fn update(slot: &mut Option<f64>, val: f64, f: fn(f64, f64) -> f64) {
    *slot = Some(match *slot {
        None => val,
        Some(old) => f(val, old),
    });
}

impl Bounds {
    fn set_data(&mut self, startx: f64, stopx: f64, starty: f64, stopy: f64) {
        self.data.startx = Some(startx);
        self.next.startx = Some(startx);
        self.data.stopx = Some(stopx);
        self.next.stopx = Some(stopx);
        self.data.starty = Some(starty);
        self.next.starty = Some(starty);
        self.data.stopy = Some(stopy);
        self.next.stopy = Some(stopy);
    }

    /// `Bounds.insert`: places a shape of this size; returns its top left corner.
    fn insert(
        &mut self,
        width: f64,
        height: f64,
        margin: f64,
        shape_in_row: f64,
        pad: f64,
    ) -> (f64, f64) {
        self.cnt += 1.0;
        let next_stopx = n(self.next.stopx);
        let mut startx = if self.next.startx == self.next.stopx {
            next_stopx + margin
        } else {
            next_stopx + margin * 2.0
        };
        let mut stopx = startx + width;
        let mut starty = n(self.next.starty) + margin * 2.0;
        let mut stopy = starty + height;
        let limit = self.width_limit;
        if startx >= limit || stopx >= limit || self.cnt > shape_in_row {
            startx = n(self.next.startx) + margin + pad;
            starty = n(self.next.stopy) + margin * 2.0;
            stopx = startx + width;
            self.next.stopx = Some(stopx);
            self.next.starty = self.next.stopy;
            stopy = starty + height;
            self.next.stopy = Some(stopy);
            self.cnt = 1.0;
        }
        update(&mut self.data.startx, startx, js_min);
        update(&mut self.data.starty, starty, js_min);
        update(&mut self.data.stopx, stopx, js_max);
        update(&mut self.data.stopy, stopy, js_max);
        update(&mut self.next.startx, startx, js_min);
        update(&mut self.next.starty, starty, js_min);
        update(&mut self.next.stopx, stopx, js_max);
        update(&mut self.next.stopy, stopy, js_max);
        (startx, starty)
    }
}

// ---- the layout -----------------------------------------------------------------------------

impl Ctx<'_> {
    /// `drawC4ShapeArray`.
    fn draw_shapes(
        &mut self,
        model: &C4Model,
        bounds: &mut Bounds,
        shapes: &[usize],
    ) -> Result<(), Diagnostic> {
        self.drawn += shapes.len();
        if self.drawn > self.budget {
            return Err(over_budget());
        }
        let mut drawn = Vec::new();
        for &i in shapes {
            drawn.push(self.shape(&model.shapes[i])?);
        }
        let margin = self.config.c4_shape_margin;
        for ((draw, node, hit), &i) in drawn.into_iter().zip(shapes) {
            let (x, y) = bounds.insert(
                node.width,
                node.height,
                margin,
                self.shape_in_row,
                self.config.next_line_padding_x,
            );
            let center = (x + node.width / 2.0, y + node.height / 2.0);
            self.placed_shapes[i] = Some(Placed {
                x,
                y,
                width: node.width,
                height: node.height,
                node: Node {
                    x: center.0,
                    y: center.1,
                    ..node
                },
                hit,
            });
            self.items.push(Item::Shape(ShapeDraw { center, ..draw }));
        }
        bounds.data.stopx = Some(n(bounds.data.stopx) + margin);
        bounds.data.stopy = Some(n(bounds.data.stopy) + margin);
        Ok(())
    }

    fn text_of(bag: &Bag, key: &str) -> Result<Option<String>, Diagnostic> {
        match bag.text(key) {
            None => Ok(None),
            Some(Val::Str(s)) => Ok(Some(s.clone())),
            Some(Val::Kv { .. }) => {
                Err(layout_error(format!("A C4 boundary's {key} must be text.")))
            }
        }
    }

    /// `drawInsideBoundary`.
    fn draw_inside(
        &mut self,
        model: &C4Model,
        parent: &mut Bounds,
        boundaries: &[usize],
        depth: usize,
    ) -> Result<(), Diagnostic> {
        if depth > DEPTH_LIMIT {
            return Err(Diagnostic::error(
                "DEPTH_LIMIT",
                format!("C4 boundaries nest at most {DEPTH_LIMIT} deep."),
                Range::default(),
            ));
        }
        let mut cur = Bounds {
            width_limit: parent.width_limit / self.boundary_in_row.min(boundaries.len() as f64),
            ..Bounds::default()
        };
        let margin_x = self.config.diagram_margin_x;
        let margin_y = self.config.diagram_margin_y;
        for (i, &b) in boundaries.iter().enumerate() {
            self.drawn += 1;
            if self.drawn > self.budget {
                return Err(over_budget());
            }
            let bag = &model.boundaries[b];
            let mut y = 0.0;
            if bag.truthy("sprite") {
                y = 48.0;
            }
            let wrap = bag.truthy("wrap") && self.config.wrap;
            let limit = cur.width_limit;
            let label_text = Self::text_of(bag, "label")?.unwrap_or_default();
            let mut label = self.measure(&label_text, wrap, self.boundary_label_font(), limit);
            label.y = y + 8.0;
            y = label.y + label.height;
            let mut ty = None;
            if let Some(t) = Self::text_of(bag, "type")?.filter(|t| !t.is_empty()) {
                let mut m = self.measure(&format!("[{t}]"), wrap, self.boundary_font(0.0), limit);
                m.y = y + 5.0;
                y = m.y + m.height;
                ty = Some(m);
            }
            let mut descr = None;
            if let Some(t) = Self::text_of(bag, "descr")?.filter(|t| !t.is_empty()) {
                let mut m = self.measure(&t, wrap, self.boundary_font(-2.0), limit);
                m.y = y + 20.0;
                y = m.y + m.height;
                descr = Some(m);
            }
            self.boundary_texts[b] = [Some(label), ty, descr];
            if i == 0 || (i as f64) % self.boundary_in_row == 0.0 {
                let x = n(parent.data.startx) + margin_x;
                let y = n(parent.data.stopy) + margin_y + y;
                cur.set_data(x, x, y, y);
            } else {
                let x = if cur.data.stopx != cur.data.startx {
                    n(cur.data.stopx) + margin_x
                } else {
                    n(cur.data.startx)
                };
                let y = n(cur.data.starty);
                cur.set_data(x, x, y, y);
            }
            let alias = key_of(bag.val("alias"));
            let shapes = alias
                .as_ref()
                .and_then(|a| self.shapes_by_parent.get(a))
                .cloned()
                .unwrap_or_default();
            if !shapes.is_empty() {
                self.draw_shapes(model, &mut cur, &shapes)?;
            }
            let children = alias
                .as_ref()
                .and_then(|a| self.boundaries_by_parent.get(a))
                .cloned()
                .unwrap_or_default();
            if !children.is_empty() {
                self.draw_inside(model, &mut cur, &children, depth + 1)?;
            }
            if bag.val("alias") != Some(&Val::Str("global".into())) {
                self.draw_boundary(bag, b, &cur);
            }
            parent.data.stopy = Some(js_max(
                n(cur.data.stopy) + self.config.c4_shape_margin,
                n(parent.data.stopy),
            ));
            parent.data.stopx = Some(js_max(
                n(cur.data.stopx) + self.config.c4_shape_margin,
                n(parent.data.stopx),
            ));
            self.global_max_x = js_max(self.global_max_x, n(parent.data.stopx));
            self.global_max_y = js_max(self.global_max_y, n(parent.data.stopy));
        }
        Ok(())
    }

    /// The `drawBoundary` of the renderer and of `svgDraw`.
    fn draw_boundary(&mut self, bag: &Bag, b: usize, bounds: &Bounds) {
        let x = n(bounds.data.startx);
        let y = n(bounds.data.starty);
        let width = n(bounds.data.stopx) - x;
        let height = n(bounds.data.stopy) - y;
        let wrap = bag.truthy("wrap") && self.config.wrap;
        let [label, ty, descr] = self.boundary_texts[b].clone();
        let mut label = label.unwrap_or_default();
        if label.width == 0.0 || label.width.is_nan() {
            let f = self.boundary_label_font();
            let limit = self.texts.text_width(&label.text, f);
            let y = label.y;
            label = Measured {
                y,
                ..self.measure(&label.text, wrap, f, limit)
            };
        }
        self.placed_boundaries[b] = Some(Placed {
            x,
            y,
            width,
            height,
            node: Node {
                x: x + width / 2.0,
                y: y + height / 2.0,
                width,
                height,
            },
            hit: Hit::Rect,
        });
        let mut texts = Vec::new();
        let cx = x + width / 2.0;
        let mut put = |m: &Measured, size: f64, bold: bool| {
            let lines = split_breaks(&m.text);
            let count = lines.len() as f64;
            for (i, line) in lines.iter().enumerate() {
                texts.push(TextLine {
                    x: cx,
                    y: y + m.y,
                    dy: i as f64 * size - size * (count - 1.0) / 2.0,
                    text: (*line).to_owned(),
                    size,
                    bold,
                    italic: false,
                    fill: "#444444".to_owned(),
                });
            }
        };
        let bf = &self.config.boundary_font;
        put(&label, bf.size + 2.0, true);
        if let Some(t) = &ty {
            put(t, bf.size, bf.bold());
        }
        if let Some(d) = &descr {
            put(d, bf.size - 2.0, bf.bold());
        }
        self.items.push(Item::Boundary(BoundaryDraw {
            x,
            y,
            width,
            height,
            dashed: !bag.truthy("nodeType"),
            fill: or_default(bag, "bgColor", "none"),
            stroke: or_default(bag, "borderColor", "#444444"),
            texts,
        }));
    }

    /// Where relation endpoint `alias` was drawn: an element, else a boundary.
    fn placed(&self, alias: Option<&Val>) -> Result<&Placed, Diagnostic> {
        let missing = || {
            layout_error(format!(
                "A C4 relation refers to {}, which is not drawn.",
                alias.map(Val::js_string).unwrap_or_default()
            ))
        };
        let key = key_of(alias);
        let found = key
            .as_ref()
            .and_then(|k| self.shape_by_alias.get(k))
            .map(|&i| self.placed_shapes[i].as_ref())
            .or_else(|| {
                key.as_ref()
                    .and_then(|k| self.boundary_by_alias.get(k))
                    .map(|&i| self.placed_boundaries[i].as_ref())
            });
        found.flatten().ok_or_else(missing)
    }

    /// The renderer's `drawRels` and `svgDraw.drawRels`.
    fn draw_rels(&self, model: &C4Model) -> Result<Vec<RelDraw>, Diagnostic> {
        let dynamic = model.c4_type.as_deref() == Some("C4Dynamic");
        let f = self.message_font();
        let size = self.config.message_font.size;
        let mut out = Vec::new();
        for (k, rel) in model.rels.iter().enumerate() {
            let wrap = rel.truthy("wrap") && self.config.wrap;
            let label = match rel.text("label") {
                Some(Val::Str(s)) if dynamic => format!("{}: {s}", k + 1),
                Some(v) if dynamic => format!("{}: {}", k + 1, v.js_string()),
                Some(Val::Str(s)) => s.clone(),
                _ => return Err(layout_error("A C4 relation's label must be text.")),
            };
            let label = self.measure(&label, wrap, f, self.texts.text_width(&label, f));
            let techn = match rel.text("techn") {
                Some(Val::Str(s)) if !s.is_empty() => {
                    Some(self.measure(s, wrap, f, self.texts.text_width(s, f)))
                }
                _ => None,
            };
            let from = self.placed(rel.val("from"))?;
            let to = self.placed(rel.val("to"))?;
            let start = from.intersect((to.x + to.width / 2.0, to.y + to.height / 2.0));
            let end = to.intersect((from.x + from.width / 2.0, from.y + from.height / 2.0));
            let kind = rel.string("type").unwrap_or("");
            let fill = or_default(rel, "textColor", "#444444");
            let (ox, oy) = (offset(rel, "offsetX"), offset(rel, "offsetY"));
            let mx = start.0.min(end.0) + (end.0 - start.0).abs() / 2.0 + ox;
            let my = start.1.min(end.1) + (end.1 - start.1).abs() / 2.0;
            let mut texts = Vec::new();
            let mut put = |m: &Measured, x: f64, y: f64, italic: bool| {
                let lines = split_breaks(&m.text);
                let count = lines.len() as f64;
                for (i, line) in lines.iter().enumerate() {
                    texts.push(TextLine {
                        x,
                        y,
                        dy: i as f64 * size - size * (count - 1.0) / 2.0,
                        text: (*line).to_owned(),
                        size,
                        bold: f.bold,
                        italic,
                        fill: fill.clone(),
                    });
                }
            };
            put(&label, mx + label.width / 2.0, my + oy, false);
            if let Some(t) = &techn {
                let m = Measured {
                    text: format!("[{}]", t.text),
                    ..t.clone()
                };
                put(
                    &m,
                    mx + js_max(label.width, t.width) / 2.0,
                    my + size + 5.0 + oy,
                    true,
                );
            }
            out.push(RelDraw {
                straight: k == 0,
                start,
                end,
                arrow_start: kind == "birel" || kind == "rel_b",
                arrow_end: kind != "rel_b",
                stroke: or_default(rel, "lineColor", "#444444"),
                texts,
            });
        }
        Ok(out)
    }
}

/// Lays out a parsed C4 diagram.
///
/// # Errors
///
/// `C4_LAYOUT` where Mermaid 12 fails to draw: a relation to an element or boundary that is
/// not drawn, a `$key` attribute where a boundary or relation needs text, a shape named
/// `constructor` or `__proto__`; `DEPTH_LIMIT` for boundaries nested too deep; `NODE_LIMIT`
/// past [`DRAW_BUDGET`] (aliases that repeat or form a cycle, where Mermaid 12 may never
/// finish).
pub fn layout_c4(
    model: &C4Model,
    config: &C4Config,
    measurer: &dyn Measurer,
    family: &str,
) -> Result<C4Layout, Diagnostic> {
    let mut shapes_by_parent: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, s) in model.shapes.iter().enumerate() {
        if let Some(k) = key_of(s.val("parentBoundary")) {
            shapes_by_parent.entry(k).or_default().push(i);
        }
    }
    let mut boundaries_by_parent: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, b) in model.boundaries.iter().enumerate() {
        if let Some(k) = key_of(b.val("parentBoundary")) {
            boundaries_by_parent.entry(k).or_default().push(i);
        }
    }
    let by_alias = |bags: &[Bag]| {
        let mut map = HashMap::new();
        for (i, b) in bags.iter().enumerate() {
            if let Some(k) = key_of(b.val("alias")) {
                map.entry(k).or_insert(i);
            }
        }
        map
    };
    let margin_x = config.diagram_margin_x;
    let margin_y = config.diagram_margin_y;
    let mut ctx = Ctx {
        texts: Texts { measurer, family },
        config,
        shape_in_row: model.shape_in_row,
        boundary_in_row: model.boundary_in_row,
        global_max_x: margin_x,
        global_max_y: margin_y,
        items: Vec::new(),
        placed_shapes: vec![None; model.shapes.len()],
        placed_boundaries: vec![None; model.boundaries.len()],
        shapes_by_parent,
        boundaries_by_parent,
        shape_by_alias: by_alias(&model.shapes),
        boundary_by_alias: by_alias(&model.boundaries),
        boundary_texts: vec![[None, None, None]; model.boundaries.len()],
        drawn: 0,
        budget: DRAW_BUDGET * (model.shapes.len() + model.boundaries.len()) + 16,
    };
    let mut screen = Bounds {
        width_limit: SCREEN_WIDTH,
        ..Bounds::default()
    };
    screen.set_data(margin_x, margin_x, margin_y, margin_y);
    let top = ctx
        .boundaries_by_parent
        .get(&key_of(Some(&Val::Str(String::new()))).expect("text"))
        .cloned()
        .unwrap_or_default();
    ctx.draw_inside(model, &mut screen, &top, 0)?;
    let rels = ctx.draw_rels(model)?;
    let box_startx = n(screen.data.startx);
    let box_starty = n(screen.data.starty);
    let box_height = ctx.global_max_y - box_starty;
    let height = box_height + 2.0 * margin_y;
    let box_width = ctx.global_max_x - box_startx;
    let width = box_width + 2.0 * margin_x;
    let title = (!model.title.is_empty()).then(|| {
        (
            box_width / 2.0 - 4.0 * margin_x,
            box_starty + margin_y,
            model.title.clone(),
        )
    });
    let extra = if title.is_some() { 60.0 } else { 0.0 };
    Ok(C4Layout {
        view_box: [
            box_startx - margin_x,
            -(margin_y + extra),
            width,
            height + extra,
        ],
        items: ctx.items,
        rels,
        title,
    })
}
