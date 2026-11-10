// Ported from mermaid 12.3.0, `src/rendering-util/rendering-elements/shapes.ts` (the shape
// registry), `nodes.ts` (`insertNode`), `shapes/util.ts` (`labelHelper`, `getNodeClasses`,
// `createPathFromPoints`, `generateCirclePoints`, `generateFullSineWavePoints`),
// `shapes/handDrawnShapeStyles.ts` (`compileStyles`, `styles2String`),
// `shapes/insertPolygonShape.ts` and `shapes/roundedRectPath.ts`, with the shapes in
// `shapes/*.ts` (as `naiad-swimlane` ports them).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Node shapes: what v12 draws for a node, as a tree whose box (`getBBox`, as the fixture
//! generator measures it) is the node's size in the layout. Outlines v12 draws with roughjs
//! are drawn at roughness 0, which every look but `handDrawn` uses; `handDrawn` is drawn the
//! same way (naiad has no sketchy strokes).

mod curves;
pub mod intersect;
mod polys;
mod rects;
pub mod rough;

use naiad_core::text::Measurer;
use naiad_marked::Marked;

pub use intersect::Intersect;

use crate::label;
use crate::model::{LabelType, NodeData};
use crate::scene::{El, Kind, Text};

/// What labels are measured with, and the look.
pub struct Ctx<'a> {
    /// The font family the measurer reads.
    pub family: &'a str,
    /// The measurer.
    pub measurer: &'a dyn Measurer,
    /// marked, for markdown labels.
    pub marked: &'a mut Marked,
    /// The look (`neo`, `classic` or `handDrawn`).
    pub look: &'a str,
    /// `flowchart.wrappingWidth`.
    pub wrapping_width: f64,
}

/// A node as a shape reads and changes it (v12's `node` object).
#[derive(Debug, Clone)]
pub struct N<'a> {
    /// The node's data (classes, styles, ids).
    pub d: &'a NodeData,
    /// `node.label`.
    pub label: String,
    /// `node.labelType`.
    pub label_type: LabelType,
    /// `node.width` (`None` for undefined).
    pub width: Option<f64>,
    /// `node.height`.
    pub height: Option<f64>,
    /// `node.padding`.
    pub padding: Option<f64>,
    /// `node.wrappingWidth`.
    pub wrapping_width: Option<f64>,
    /// `node.labelStyle`.
    pub label_style: String,
    /// The direction the node's lane (or the diagram) flows in.
    pub dir: Option<String>,
    /// `node.intersect`: where edges meet the outline.
    pub intersect: Option<Intersect>,
}

impl<'a> N<'a> {
    /// A vertex of the parse data, before the layout sized it.
    pub fn of(d: &'a NodeData) -> Self {
        Self {
            d,
            label: d.label.clone(),
            label_type: d.label_type,
            width: None,
            height: None,
            padding: Some(d.padding),
            wrapping_width: d.wrapping_width,
            label_style: d.label_style.clone(),
            dir: None,
            intersect: None,
        }
    }

    /// `node.width` when truthy (`node?.width ? … : …`).
    pub fn w(&self) -> Option<f64> {
        self.width.filter(|v| *v != 0.0 && !v.is_nan())
    }

    /// `node.height` when truthy.
    pub fn h(&self) -> Option<f64> {
        self.height.filter(|v| *v != 0.0 && !v.is_nan())
    }

    /// `node.width ?? 0`.
    pub fn w0(&self) -> f64 {
        self.width.unwrap_or(0.0)
    }

    /// `node.height ?? 0`.
    pub fn h0(&self) -> f64 {
        self.height.unwrap_or(0.0)
    }

    /// `node.padding ?? 0`.
    pub fn pad(&self) -> f64 {
        self.padding.unwrap_or(0.0)
    }

    /// `node.width || node.height`.
    pub fn sized(&self) -> bool {
        self.w().is_some() || self.h().is_some()
    }
}

/// `node.label ? a : b`: whether the label is not empty.
fn truthy(s: &str) -> bool {
    !s.is_empty()
}

/// JavaScript's `||` on a number: `fallback` for 0 and `NaN`.
pub fn or(v: f64, fallback: f64) -> f64 {
    if v == 0.0 || v.is_nan() { fallback } else { v }
}

/// `Math.max` over numbers (NaN wins, as in JavaScript).
pub fn max(vs: &[f64]) -> f64 {
    vs.iter()
        .fold(f64::NEG_INFINITY, |a, &b| naiad_core::jsnum::max(a, b))
}

/// A shape's label, as `labelHelper` returns it.
pub struct Lab {
    /// The shape's group, with the label group in it.
    pub g: El,
    /// The label's box width.
    pub w: f64,
    /// The label's box height.
    pub h: f64,
}

impl Lab {
    /// The label group (`label`).
    pub fn label(&mut self) -> &mut El {
        label_of(&mut self.g)
    }

    /// `label.attr('transform', translate(x, y))`.
    pub fn place(&mut self, x: f64, y: f64) {
        self.label().at = Some((x, y));
    }

    /// `shapeSvg.insert(el, ':first-child')`.
    pub fn first(&mut self, el: El) {
        self.g.children.insert(0, el);
    }

    /// `shapeSvg.insert(el)` / `append(el)`.
    pub fn push(&mut self, el: El) {
        self.g.children.push(el);
    }
}

/// The label group of a shape's group.
fn label_of(g: &mut El) -> &mut El {
    let i = g
        .children
        .iter()
        .rposition(|c| matches!(c.kind, Kind::G) && c.has_class("label"))
        .unwrap_or(0);
    &mut g.children[i]
}

/// `compileStyles(node).stylesMap`: the node's classes' styles, its own and its label's, last
/// one winning, in first-seen order. A value is what follows the first `:` up to the next.
pub fn styles_map(n: &N<'_>) -> Vec<(String, Option<String>)> {
    let mut out: Vec<(String, Option<String>)> = Vec::new();
    let own = n.d.css_styles.iter().flatten();
    let label = n
        .label_style
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty());
    for s in
        n.d.css_compiled_styles
            .iter()
            .map(String::as_str)
            .chain(own.map(String::as_str))
            .chain(label)
    {
        let mut parts = s.split(':');
        let key = parts.next().unwrap_or("").trim().to_owned();
        let value = parts.next().map(|v| v.trim().to_owned());
        if let Some(e) = out.iter_mut().find(|e| e.0 == key) {
            e.1 = value;
        } else {
            out.push((key, value));
        }
    }
    out
}

/// `isLabelStyle`.
fn is_label_style(key: &str) -> bool {
    matches!(
        key,
        "color"
            | "font-size"
            | "font-family"
            | "font-weight"
            | "font-style"
            | "text-decoration"
            | "text-align"
            | "text-transform"
            | "line-height"
            | "letter-spacing"
            | "word-spacing"
            | "text-shadow"
            | "text-overflow"
            | "white-space"
            | "word-wrap"
            | "word-break"
            | "overflow-wrap"
            | "hyphens"
    )
}

/// `styles2String(node)`: `(labelStyles, nodeStyles)`.
pub fn styles(n: &N<'_>) -> (String, String) {
    let mut label = Vec::new();
    let mut node = Vec::new();
    for (k, v) in styles_map(n) {
        let s = format!("{k}:{} !important", v.unwrap_or_default());
        if is_label_style(&k) {
            label.push(s);
        } else {
            node.push(s);
        }
    }
    (label.join(";"), node.join(";"))
}

impl Ctx<'_> {
    /// Whether the look is `neo`.
    pub fn neo(&self) -> bool {
        self.look == "neo"
    }

    /// `getNodeClasses(node, extra)`.
    pub fn classes(&self, n: &N<'_>, extra: &str) -> String {
        format!(
            "{} {} {}",
            if self.look == "handDrawn" {
                "rough-node"
            } else {
                "node"
            },
            n.d.css_classes,
            extra
        )
    }

    /// `styles2String(node)` and `node.labelStyle = labelStyles`: the node styles.
    pub fn restyle(&self, n: &mut N<'_>) -> String {
        let (label, node) = styles(n);
        n.label_style = label;
        node
    }

    /// `labelHelper(parent, node, classes, { ignoreMinWidth })`.
    pub fn helper(&mut self, n: &N<'_>, classes: &str, ignore_min_width: bool) -> Lab {
        let markdown = n.label_type == LabelType::Markdown;
        let html = label::helper_text(&n.label, markdown, self.marked);
        // `label && !node.width && !ignoreMinWidth ? node.minWidth ?? 0 : 0`.
        let min = if truthy(&n.label) && n.w().is_none() && !ignore_min_width {
            n.d.min_width.unwrap_or(0.0)
        } else {
            0.0
        };
        // `node.width || node.wrappingWidth || flowchart.wrappingWidth`.
        let width = n
            .w()
            .or(n.wrapping_width.filter(|v| *v != 0.0 && !v.is_nan()))
            .unwrap_or(self.wrapping_width);
        let lb = label::layout(&html, 16.0, width, min, self.family, self.measurer);
        let (w, h) = (lb.width, lb.height);
        let text = El::new(Kind::Text(Box::new(Text { html, label: lb })), "");
        let mut g = El::g("label");
        g.children.push(El::new(
            Kind::Rect {
                x: 0.0,
                y: 0.0,
                w: 0.0,
                h: 0.0,
            },
            "",
        ));
        g.children.push(text);
        g.at = Some((-w / 2.0, -h / 2.0));
        if !n.label_style.is_empty() {
            g.set("style", n.label_style.clone());
        }
        let mut shape = El::g(if classes.is_empty() {
            "node default"
        } else {
            classes
        });
        shape.set("id", shape_id(n));
        shape.children.push(g);
        Lab { g: shape, w, h }
    }
}

/// `node.domId || node.id`.
fn shape_id(n: &N<'_>) -> String {
    n.d.dom_id
        .clone()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| n.d.id.clone())
}

/// `generateFullSineWavePoints`.
pub fn sine_points(
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    amplitude: f64,
    cycles: f64,
) -> Vec<(f64, f64)> {
    let steps = 50;
    let (dx, dy) = (x2 - x1, y2 - y1);
    let freq = (2.0 * std::f64::consts::PI) / (dx / cycles);
    let mid = y1 + dy / 2.0;
    (0..=steps)
        .map(|i| {
            let x = x1 + (f64::from(i) / f64::from(steps)) * dx;
            (x, mid + amplitude * (freq * (x - x1)).sin())
        })
        .collect()
}

/// `insertPolygonShape(parent, w, h, points)`: the polygon, placed at `(-w/2, h/2)`.
pub fn polygon(w: f64, h: f64, points: Vec<(f64, f64)>) -> El {
    let mut p = El::new(Kind::Polygon(points), "label-container");
    p.at = Some((-w / 2.0, h / 2.0));
    p
}

/// A path element.
pub fn path(d: String, class: &str) -> El {
    El::new(Kind::Path(d), class)
}

/// A group holding one path.
pub fn rough_g(d: String, class: &str) -> El {
    let mut g = El::g(class);
    g.children.push(path(d, ""));
    g
}

/// A rectangle element.
pub fn rect(x: f64, y: f64, w: f64, h: f64, class: &str) -> El {
    El::new(Kind::Rect { x, y, w, h }, class)
}

/// A circle element.
pub fn circle(cx: f64, cy: f64, r: f64, class: &str) -> El {
    El::new(Kind::Circle { cx, cy, r }, class)
}

/// The v12 handler a shape name stands for, for the shapes an agentflow diagram's data can
/// hold (`normaliseNodeShapes` leaves only the allowed ones, and the self-loop helpers are
/// `labelRect`s), or `None` for a name v12 has no shape for (`connector`: `No such shape`).
pub fn handler(name: &str) -> Option<&'static str> {
    Some(match name {
        "labelRect" => "labelRect",
        "collapsedGroup" => "collapsedGroup",
        "rect" | "squareRect" => "squareRect",
        "roundedRect" => "roundedRect",
        "subprocess" | "subproc" | "framed-rectangle" | "subroutine" => "subroutine",
        "diamond" => "question",
        "hex" | "hexagon" => "hexagon",
        "lean-right" => "lean_right",
        "lin-doc" | "lined-document" => "linedWaveEdgedRect",
        _ => return None,
    })
}

/// `insertNode`'s shape: the node's group, which the layout reads the size of.
///
/// # Errors
///
/// The shape's name when v12 has no such shape, or throws drawing it.
pub fn draw(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> Result<El, String> {
    let shape = n.d.shape.as_str();
    let fail = || n.d.shape.clone();
    let h = handler(shape).ok_or_else(fail)?;
    let drawn = rects::draw(ctx, h, n)
        .or_else(|| polys::draw(ctx, h, n))
        .or_else(|| curves::draw(ctx, h, n));
    if n.intersect.is_none() {
        n.intersect = default_intersect(h);
    }
    match drawn {
        Some(Some(el)) => Ok(el),
        _ => Err(n.d.shape.clone()),
    }
}

/// The `node.intersect` of the shapes whose outline does not need their drawing's numbers.
fn default_intersect(h: &str) -> Option<Intersect> {
    Some(match h {
        "squareRect" | "roundedRect" | "labelRect" | "collapsedGroup" => Intersect::Rect,
        "question" => Intersect::Diamond,
        _ => return None,
    })
}
