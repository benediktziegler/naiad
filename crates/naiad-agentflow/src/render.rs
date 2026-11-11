// Draws what mermaid 12.3.0's `src/diagrams/agentflow/renderer.ts` draws for an
// `agentflow-beta` diagram (through the unified renderer, the dagre layout, the flowchart shapes
// and the markers of `src/rendering-util/rendering-elements/markers.js`), painted as
// `src/diagrams/agentflow/styles.ts` paints it (`colorSlots.ts` for the colour slots), in
// Mermaid 13's SVG style (`@mermaid-js/core` 13.0.0-alpha.2 root, theme aliases and typed
// writer). Taken from `naiad-swimlane`'s writer.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a laid-out agentflow diagram. Mermaid 13 has no agentflow
//! diagram yet, so this output is naiad's own: the geometry is Mermaid 12's, the look is
//! Mermaid 13's, with the colours of Mermaid 12's style sheet written as attributes.

use naiad_core::svg::{
    Attrs, CheckedStyle, Root, SecurityLevel, SvgWriter, Value, check_image_url, check_link_target,
    check_style, check_url, num, open_root, translate,
};
use naiad_core::theme::Theme;
use naiad_core::{Diagnostic, Range};

use crate::edges::MarkerRef;
use crate::layout::AgentflowLayout;
use crate::model::AgentflowModel;
use crate::scene::{El, Kind};

fn s(v: impl Into<String>) -> Value {
    Value::Str(v.into())
}

fn n(v: f64) -> Value {
    Value::Num(v)
}

/// The `EXPERIMENTAL_DIAGRAM` warning every render starts with.
pub(crate) fn experimental() -> Diagnostic {
    Diagnostic::warning(
        "EXPERIMENTAL_DIAGRAM",
        "Agentflow diagrams are experimental: Mermaid 13 has none yet, so naiad draws \
         Mermaid 12's diagram in its own style, which may change.",
        Range::default(),
    )
}

/// `KIND_SLOT`: the colour slot of each node kind (`af-kind-<kind>`).
const KIND_SLOT: [(&str, usize); 7] = [
    ("tool", 0),
    ("task", 1),
    ("decision", 2),
    ("input", 3),
    ("refdoc", 4),
    ("connector", 5),
    ("action", 6),
];

/// The colours of v12's style sheet.
struct Paint {
    main_bkg: String,
    node_border: String,
    node_text: String,
    text: String,
    title: String,
    line: String,
    cluster_border: String,
    edge_label_bkg: String,
    stroke_width: String,
    /// What a collapsed flow's separator is drawn in (`flowContainerStroke ||
    /// secondaryBorderColor`).
    flow_stroke: String,
    /// `borderColorArray` and `bkgColorArray`, for the colour slots (colour themes only, as
    /// `genColor` writes them).
    borders: Vec<String>,
    bkgs: Vec<String>,
}

impl Paint {
    fn new(theme: &Theme) -> Self {
        let color_theme = matches!(theme.name(), "redux-color" | "redux-dark-color");
        Self {
            main_bkg: theme.color("mainBkg"),
            node_border: theme.color("nodeBorder"),
            node_text: theme.color("nodeTextColor"),
            text: theme.color("textColor"),
            title: theme.color("titleColor"),
            line: theme.color("lineColor"),
            cluster_border: theme.color("clusterBorder"),
            edge_label_bkg: theme.color("edgeLabelBackground"),
            stroke_width: theme.length("strokeWidth"),
            flow_stroke: theme.color("secondaryBorderColor"),
            borders: if color_theme {
                theme.palette("borderColorArray")
            } else {
                Vec::new()
            },
            bkgs: if color_theme {
                theme.palette("bkgColorArray")
            } else {
                Vec::new()
            },
        }
    }

    /// A colour slot's border and background.
    fn slot(&self, i: Option<usize>) -> Option<(String, Option<String>)> {
        let i = i?;
        if self.borders.is_empty() {
            return None;
        }
        let border = self.borders[i % self.borders.len()].clone();
        let bkg = (!self.bkgs.is_empty()).then(|| self.bkgs[i % self.bkgs.len()].clone());
        Some((border, bkg))
    }
}

/// What a shape belongs to, for its colours.
#[derive(Clone, Copy, PartialEq)]
enum Role {
    Plain,
    Node,
    Cluster,
    EdgeLabel,
}

#[derive(Clone)]
struct Scope {
    role: Role,
    /// A flow's (or collapsed flow's) colour slot.
    slot: Option<usize>,
    /// A node kind's colour slot.
    kind: Option<usize>,
    style: CheckedStyle,
    /// A flow's label styles (`span.attr('style', labelStyles)`).
    label: CheckedStyle,
}

/// The declarations of a `style` attribute v12 writes (`a:b !important;c:d`).
fn declarations(style: &str) -> Vec<String> {
    style
        .split(';')
        .map(str::trim)
        .filter(|d| !d.is_empty() && d.contains(':') && !d.contains("inherit"))
        .map(str::to_owned)
        .collect()
}

/// The `markers.js` markers an agentflow diagram inserts (`point`, `circle`, `cross`,
/// `hierarchy`).
struct Marker {
    view_box: &'static str,
    ref_x: f64,
    ref_y: f64,
    width: f64,
    height: f64,
    shape: Shape,
    stroke_width: f64,
}

enum Shape {
    Path(&'static str),
    Polygon(&'static str),
    Circle,
}

fn marker_spec(name: &str) -> Option<Marker> {
    let m = |view_box, ref_x, ref_y, width, height, shape, stroke_width| Marker {
        view_box,
        ref_x,
        ref_y,
        width,
        height,
        shape,
        stroke_width,
    };
    let cross = Shape::Path("M 1,1 l 9,9 M 10,1 l -9,9");
    let cross_margin = || Shape::Path("M 1,1 L 14,14 M 1,14 L 14,1");
    Some(match name {
        "pointEnd" => m(
            "0 0 10 10",
            5.0,
            5.0,
            8.0,
            8.0,
            Shape::Path("M 0 0 L 10 5 L 0 10 z"),
            1.0,
        ),
        "pointStart" => m(
            "0 0 10 10",
            4.5,
            5.0,
            8.0,
            8.0,
            Shape::Path("M 0 5 L 10 10 L 10 0 z"),
            1.0,
        ),
        "pointEnd-margin" => m(
            "0 0 11.5 14",
            11.5,
            7.0,
            10.5,
            14.0,
            Shape::Path("M 0 0 L 11.5 7 L 0 14 z"),
            0.0,
        ),
        "pointStart-margin" => m(
            "0 0 11.5 14",
            1.0,
            7.0,
            11.5,
            14.0,
            Shape::Polygon("0,7 11.5,14 11.5,0"),
            0.0,
        ),
        "circleEnd" => m("0 0 10 10", 11.0, 5.0, 11.0, 11.0, Shape::Circle, 1.0),
        "circleStart" => m("0 0 10 10", -1.0, 5.0, 11.0, 11.0, Shape::Circle, 1.0),
        "circleEnd-margin" => m("0 0 10 10", 12.25, 5.0, 14.0, 14.0, Shape::Circle, 0.0),
        "circleStart-margin" => m("0 0 10 10", -2.0, 5.0, 14.0, 14.0, Shape::Circle, 0.0),
        "crossEnd" => m("0 0 11 11", 12.0, 5.2, 11.0, 11.0, cross, 2.0),
        "crossStart" => m("0 0 11 11", -1.0, 5.2, 11.0, 11.0, cross, 2.0),
        "crossEnd-margin" => m("0 0 15 15", 17.7, 7.5, 12.0, 12.0, cross_margin(), 2.5),
        "crossStart-margin" => m("0 0 15 15", -3.5, 7.5, 12.0, 12.0, cross_margin(), 2.5),
        "hierarchyEnd" => m(
            "0 0 12 10",
            10.0,
            5.0,
            12.0,
            10.0,
            Shape::Path("M 0 0 L 6 5 L 0 10 M 4 0 L 10 5 L 4 10"),
            1.0,
        ),
        "hierarchyStart" => m(
            "0 0 12 10",
            2.0,
            5.0,
            12.0,
            10.0,
            Shape::Path("M 12 0 L 6 5 L 12 10 M 8 0 L 2 5 L 8 10"),
            1.0,
        ),
        _ => return None,
    })
}

fn write_markers(w: &mut SvgWriter, markers: &[MarkerRef], p: &Paint) {
    let known: Vec<(&MarkerRef, Marker)> = markers
        .iter()
        .filter_map(|m| marker_spec(&m.name).map(|spec| (m, spec)))
        .collect();
    if known.is_empty() {
        return;
    }
    w.open("defs", &[]);
    for (m, spec) in known {
        // `.marker { fill: lineColor; stroke: lineColor }`; a coloured copy takes the edge's
        // stroke, and its fill when the arrow type is filled.
        let (fill, stroke) = match &m.color {
            Some((c, true)) => (c.clone(), c.clone()),
            Some((c, false)) => (p.line.clone(), c.clone()),
            None => (p.line.clone(), p.line.clone()),
        };
        let fill = if m.name.starts_with("cross") || m.name.starts_with("hierarchy") {
            "none".to_owned()
        } else {
            fill
        };
        w.open(
            "marker",
            &Attrs::new()
                .with("id", s(m.id.clone()))
                .with("class", s("marker"))
                .with("viewBox", s(spec.view_box))
                .with("refX", n(spec.ref_x))
                .with("refY", n(spec.ref_y))
                .with("markerUnits", s("userSpaceOnUse"))
                .with("markerWidth", n(spec.width))
                .with("markerHeight", n(spec.height))
                .with("orient", s("auto")),
        );
        let paint = Attrs::new()
            .with("fill", s(fill))
            .with("stroke", s(stroke))
            .with("stroke-width", n(spec.stroke_width));
        match spec.shape {
            Shape::Path(d) => w.leaf("path", &Attrs::new().with("d", s(d)).spread(&paint)),
            Shape::Polygon(points) => w.leaf(
                "polygon",
                &Attrs::new().with("points", s(points)).spread(&paint),
            ),
            Shape::Circle => w.leaf(
                "circle",
                &Attrs::new()
                    .with("cx", n(5.0))
                    .with("cy", n(5.0))
                    .with("r", n(5.0))
                    .spread(&paint),
            ),
        }
        w.close();
    }
    w.close();
}

/// Splits an edge's style into the dash array the drawing wrote (`stroke-dasharray: …;
/// stroke-dashoffset: 0;`) and the author's declarations.
fn split_dashes(style: &str) -> (Option<String>, String) {
    let mut dashes = None;
    let mut rest = Vec::new();
    for d in style.split(';') {
        let t = d.trim();
        if let Some(v) = t.strip_prefix("stroke-dasharray:") {
            if dashes.is_none() {
                dashes = Some(v.trim().to_owned());
            }
        } else if t.starts_with("stroke-dashoffset:") {
        } else if !t.is_empty() {
            rest.push(t);
        }
    }
    (dashes, rest.join(";"))
}

/// A dash array a browser draws: non-negative numbers (else it draws a solid line).
fn valid_dashes(d: &str) -> bool {
    let parts: Vec<&str> = d.split([' ', ',']).filter(|p| !p.is_empty()).collect();
    !parts.is_empty()
        && parts
            .iter()
            .all(|p| p.parse::<f64>().is_ok_and(|v| v.is_finite() && v >= 0.0))
}

struct Writer<'a> {
    w: SvgWriter,
    p: Paint,
    id: &'a str,
    security: SecurityLevel,
    warnings: Vec<Diagnostic>,
}

impl Writer<'_> {
    fn check(&mut self, style: Option<&str>) -> CheckedStyle {
        let decls = declarations(style.unwrap_or(""));
        if decls.is_empty() {
            return CheckedStyle::default();
        }
        let mut found = Vec::new();
        let checked = check_style(&decls, &mut found);
        for d in found {
            if !self.warnings.contains(&d) {
                self.warnings.push(d);
            }
        }
        checked
    }

    fn transform(el: &El) -> Option<Value> {
        let (x, y) = el.at?;
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        Some(s(match el.get("rotate") {
            Some(r) => {
                let (a, b) = r.split_once(',').unwrap_or(("0", "0"));
                let a: f64 = a.parse().unwrap_or(0.0);
                let b: f64 = b.parse().unwrap_or(0.0);
                format!(
                    "{} rotate(-90) translate({}, {})",
                    translate(x, y),
                    num(a),
                    num(b)
                )
            }
            None => translate(x, y),
        }))
    }

    fn element(&mut self, el: &El, scope: &Scope) {
        if el.at.is_some_and(|(x, y)| !x.is_finite() || !y.is_finite()) {
            // v12 writes `translate(NaN, NaN)`, which draws nothing.
            return;
        }
        let mut scope = scope.clone();
        if matches!(el.kind, Kind::G) {
            if el.has_class("node") {
                scope.role = Role::Node;
                scope.kind = KIND_SLOT
                    .iter()
                    .find(|(k, _)| el.has_class(&format!("af-kind-{k}")))
                    .map(|k| k.1);
            } else if el.has_class("cluster") {
                scope.role = Role::Cluster;
            } else if el.has_class("edgeLabel") {
                scope.role = Role::EdgeLabel;
            }
            if let Some(i) = el
                .get("data-color-id")
                .and_then(|c| c.strip_prefix("color-"))
                .and_then(|c| c.parse().ok())
            {
                scope.slot = Some(i);
            }
            if el.get("style").is_some() {
                let mut own = self.check(el.get("style"));
                let mut style = scope.style.clone();
                style.shape = style.shape.spread(&std::mem::take(&mut own.shape));
                style.text = style.text.spread(&std::mem::take(&mut own.text));
                scope.style = style;
            }
            if el.get("span-style").is_some() {
                scope.label = self.check(el.get("span-style"));
            }
            let link = el.get("href").and_then(|h| {
                let mut warnings = Vec::new();
                let url = check_url(h, self.security, None, &mut warnings);
                self.warnings.append(&mut warnings);
                url
            });
            let class: Vec<&str> = el.class.split_ascii_whitespace().collect();
            let id = el
                .get("id")
                .filter(|i| i.starts_with(&format!("{}-", self.id)));
            let data_id = el.get("data-id").filter(|_| el.has_class("cluster"));
            if el.get("href").is_some() {
                let target = check_link_target(el.get("target"), &mut self.warnings);
                self.w.open(
                    "a",
                    &Attrs::new()
                        .with("href", link.map(s))
                        .with("target", target.map(s))
                        .with("transform", Self::transform(el)),
                );
            } else {
                self.w.open(
                    "g",
                    &Attrs::new()
                        .with("class", (!class.is_empty()).then(|| s(class.join(" "))))
                        .with("id", id.map(s))
                        .with("data-id", data_id.map(s))
                        .with("transform", Self::transform(el)),
                );
            }
            if let Some(t) = el.get("title") {
                self.w.open("title", &[]);
                self.w.text(t);
                self.w.close();
            }
            for c in &el.children {
                self.element(c, &scope);
            }
            self.w.close();
            return;
        }
        if el.at.is_some() {
            self.w.open("g", &[("transform", Self::transform(el))]);
            let mut inner = el.clone();
            inner.at = None;
            self.element(&inner, &scope);
            self.w.close();
            return;
        }
        match &el.kind {
            Kind::Text(t) => {
                let colour = match scope.role {
                    Role::Cluster => self.p.title.clone(),
                    Role::Node | Role::EdgeLabel => self.p.node_text.clone(),
                    _ => self.p.text.clone(),
                };
                let size = t.label.line_height / 1.5;
                if scope.role == Role::EdgeLabel && t.label.width > 0.0 && t.label.height > 0.0 {
                    self.w.leaf(
                        "rect",
                        &Attrs::new()
                            .with("class", s("background"))
                            .with("width", n(t.label.width))
                            .with("height", n(t.label.height))
                            .with("fill", s(self.p.edge_label_bkg.clone())),
                    );
                }
                let attrs = Attrs::new()
                    .with("fill", s(colour))
                    .with("font-size", s(format!("{}px", num(size))))
                    .spread(&scope.style.text)
                    .spread(&scope.label.text);
                self.w
                    .label(&t.label, t.label.width / 2.0, t.label.height / 2.0, &attrs);
            }
            Kind::Path(d) if el.get("data-et") == Some("edge") => self.edge(el, d),
            Kind::Unmeasured { tag: "text", text } => self.text(el, text),
            Kind::Unmeasured { tag: "image", .. } => self.image(el),
            Kind::Icon | Kind::Unmeasured { .. } => {}
            _ => self.shape(el, &scope),
        }
    }

    fn text(&mut self, el: &El, text: &str) {
        let mut style = self.check(el.get("style"));
        let attrs = if el.has_class("agentflowTitleText") {
            Attrs::new()
                .with("class", s("agentflowTitleText"))
                .with("x", el.get("x").map(s))
                .with("y", el.get("y").map(s))
                .with("text-anchor", s("middle"))
                .with("font-size", s("18px"))
                .with("fill", s(self.p.text.clone()))
        } else {
            Attrs::new()
                .with("class", (!el.class.is_empty()).then(|| s(el.class.clone())))
                .with("x", el.get("x").map(s))
                .with("y", el.get("y").map(s))
                .with("fill", s(self.p.node_border.clone()))
        };
        self.w
            .open("text", &attrs.spread(&std::mem::take(&mut style.text)));
        self.w.text(text);
        self.w.close();
    }

    fn image(&mut self, el: &El) {
        let Some(href) = el.get("href") else { return };
        let mut warnings = Vec::new();
        let url = check_image_url(href, self.security, &mut warnings);
        self.warnings.append(&mut warnings);
        let Some(url) = url else { return };
        self.w.leaf(
            "image",
            &Attrs::new()
                .with("href", s(url))
                .with("width", el.get("width").map(s))
                .with("height", el.get("height").map(s))
                .with("preserveAspectRatio", el.get("preserveAspectRatio").map(s)),
        );
    }

    fn shape(&mut self, el: &El, scope: &Scope) {
        if el.get("opacity") == Some("0") {
            return;
        }
        let p = &self.p;
        let (fill, stroke, width) = match scope.role {
            Role::Node => {
                let shape = matches!(
                    el.kind,
                    Kind::Rect { .. } | Kind::Path(_) | Kind::Polygon(_)
                );
                // `[data-look].node.af-kind-<kind>` and a collapsed flow's
                // `[data-look][data-color-id].node` (rects, paths and polygons).
                let slot = if shape {
                    p.slot(scope.kind).or_else(|| {
                        matches!(el.kind, Kind::Rect { .. } | Kind::Path(_))
                            .then(|| p.slot(scope.slot))
                            .flatten()
                    })
                } else {
                    None
                };
                if el.has_class("text") {
                    ("none".to_owned(), p.node_border.clone(), "0".to_owned())
                } else if el.has_class("collapsed-indicator") {
                    (p.node_border.clone(), "none".to_owned(), "0".to_owned())
                } else if el.has_class("collapsed-separator") {
                    let stroke = if el.get("container") == Some("flow") {
                        p.flow_stroke.clone()
                    } else {
                        p.cluster_border.clone()
                    };
                    ("none".to_owned(), stroke, "0.75px".to_owned())
                } else {
                    let fill = slot
                        .as_ref()
                        .and_then(|x| x.1.clone())
                        .unwrap_or_else(|| p.main_bkg.clone());
                    let stroke = slot.map_or_else(|| p.node_border.clone(), |x| x.0);
                    (fill, stroke, p.stroke_width.clone())
                }
            }
            Role::Cluster => {
                // `.flow-cluster rect`, and the slot's colours on a colour theme.
                let slot = p.slot(scope.slot);
                let fill = slot
                    .as_ref()
                    .and_then(|x| x.1.clone())
                    .unwrap_or_else(|| "none".to_owned());
                let stroke = slot.map_or_else(|| p.cluster_border.clone(), |x| x.0);
                (fill, stroke, "0.75px".to_owned())
            }
            // An edge label's 0.1 px box draws nothing worth seeing.
            Role::EdgeLabel | Role::Plain => return,
        };
        let opacity = el.has_class("collapsed-indicator").then(|| s("0.5"));
        let dashes = el.get("stroke-dasharray").map(s);
        let mut own = self.check(el.get("style"));
        let paint = Attrs::new()
            .with("fill", s(fill))
            .with("stroke", s(stroke))
            .with("stroke-width", s(width))
            .with("stroke-dasharray", dashes)
            .with("opacity", opacity)
            .spread(&scope.style.shape)
            .spread(&std::mem::take(&mut own.shape));
        let class: Vec<&str> = el.class.split_ascii_whitespace().collect();
        let class = (!class.is_empty()).then(|| s(class.join(" ")));
        let finite = |vs: &[f64]| vs.iter().all(|v| v.is_finite());
        match &el.kind {
            Kind::Rect { x, y, w, h } => {
                if (*w == 0.0 && *h == 0.0) || !finite(&[*x, *y, *w, *h]) {
                    return;
                }
                self.w.leaf(
                    "rect",
                    &Attrs::new()
                        .with("class", class)
                        .with("x", n(*x))
                        .with("y", n(*y))
                        .with("width", n(w.max(0.0)))
                        .with("height", n(h.max(0.0)))
                        .with("rx", el.get("rx").map(s))
                        .with("ry", el.get("ry").map(s))
                        .spread(&paint),
                );
            }
            Kind::Ellipse { cx, cy, rx, ry } if finite(&[*cx, *cy, *rx, *ry]) => self.w.leaf(
                "ellipse",
                &Attrs::new()
                    .with("class", class)
                    .with("cx", n(*cx))
                    .with("cy", n(*cy))
                    .with("rx", n(rx.abs()))
                    .with("ry", n(ry.abs()))
                    .spread(&paint),
            ),
            Kind::Circle { cx, cy, r } if finite(&[*cx, *cy, *r]) => self.w.leaf(
                "circle",
                &Attrs::new()
                    .with("class", class)
                    .with("cx", n(*cx))
                    .with("cy", n(*cy))
                    .with("r", n(r.abs()))
                    .spread(&paint),
            ),
            Kind::Path(d) => {
                if d.is_empty() || !finite_path(d) {
                    return;
                }
                self.w.leaf(
                    "path",
                    &Attrs::new()
                        .with("class", class)
                        .with("d", s(d.clone()))
                        .spread(&paint),
                );
            }
            Kind::Polygon(points) => {
                if points.is_empty() || points.iter().any(|(x, y)| !x.is_finite() || !y.is_finite())
                {
                    return;
                }
                let pts: Vec<String> = points
                    .iter()
                    .map(|(x, y)| format!("{},{}", num(*x), num(*y)))
                    .collect();
                self.w.leaf(
                    "polygon",
                    &Attrs::new()
                        .with("class", class)
                        .with("points", s(pts.join(" ")))
                        .spread(&paint),
                );
            }
            Kind::Line { x1, y1, x2, y2 } if finite(&[*x1, *y1, *x2, *y2]) => self.w.leaf(
                "line",
                &Attrs::new()
                    .with("class", class)
                    .with("x1", n(*x1))
                    .with("y1", n(*y1))
                    .with("x2", n(*x2))
                    .with("y2", n(*y2))
                    .spread(&paint),
            ),
            _ => {}
        }
    }

    fn edge(&mut self, el: &El, d: &str) {
        if d.is_empty() || !finite_path(d) {
            return;
        }
        let (dashes, author) = split_dashes(el.get("style").unwrap_or(""));
        let mut style = self.check(Some(&author));
        let width = if el.has_class("edge-thickness-thick") {
            "3.5px".to_owned()
        } else if el.has_class("edge-thickness-invisible") {
            "0".to_owned()
        } else {
            self.p.stroke_width.clone()
        };
        let pattern = if el.has_class("edge-pattern-dotted") {
            Some("2")
        } else if el.has_class("edge-pattern-dashed") {
            Some("3")
        } else {
            None
        };
        let dashes = dashes
            .filter(|d| valid_dashes(d))
            .or_else(|| pattern.map(str::to_owned));
        let class: Vec<&str> = el.class.split_ascii_whitespace().collect();
        self.w.leaf(
            "path",
            &Attrs::new()
                .with("class", s(class.join(" ")))
                .with("data-id", el.get("data-id").map(s))
                .with("d", s(d))
                .with("fill", s("none"))
                .with("stroke", s(self.p.line.clone()))
                .with("stroke-width", s(width))
                .with("stroke-dasharray", dashes.map(s))
                .with("marker-start", el.get("marker-start").map(s))
                .with("marker-end", el.get("marker-end").map(s))
                .spread(&std::mem::take(&mut style.shape)),
        );
    }
}

/// Whether a path has only finite numbers (JavaScript writes `NaN` and `Infinity` into it).
fn finite_path(d: &str) -> bool {
    !d.contains("NaN") && !d.contains("Infinity")
}

/// Writes a laid-out agentflow diagram as an SVG document. Unsupported styles, links and
/// images are dropped with a warning in `warnings`.
pub fn render_agentflow(
    model: &AgentflowModel,
    laid: &AgentflowLayout,
    security: SecurityLevel,
    theme: &Theme,
    id: &str,
    warnings: &mut Vec<Diagnostic>,
) -> String {
    let p = Paint::new(theme);
    let font = theme.font();
    let (x, y, vw, vh) = laid.view_box;
    let mut w = Writer {
        w: SvgWriter::new(),
        p,
        id,
        security,
        warnings: Vec::new(),
    };
    open_root(
        &mut w.w,
        &Root {
            class: "mermaid-agentflow",
            roledescription: "agentflow",
            view_box: [x, y, vw, vh],
            use_max_width: laid.use_max_width,
            id,
            title: naiad_core::preprocess::js_trim(&model.acc_title),
            desc: naiad_core::preprocess::js_trim(&model.acc_descr),
            theme,
            font_family: &font,
            font_size: None,
        },
    );
    write_markers(&mut w.w, &laid.markers, &w.p);
    let scope = Scope {
        role: Role::Plain,
        slot: None,
        kind: None,
        style: CheckedStyle::default(),
        label: CheckedStyle::default(),
    };
    w.element(&laid.root, &scope);
    if let Some((tx, ty, text)) = &laid.title {
        // `insertTitle`.
        let title = El::new(
            Kind::Unmeasured {
                tag: "text",
                text: text.clone(),
            },
            "agentflowTitleText",
        )
        .attr("x", num(*tx))
        .attr("y", num(*ty));
        w.element(&title, &scope);
    }
    w.w.close();
    warnings.append(&mut w.warnings);
    w.w.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_the_drawn_dash_array() {
        let (d, rest) =
            split_dashes("stroke-dasharray: 0 0 10 4; stroke-dashoffset: 0;;stroke:red;");
        assert_eq!(d.as_deref(), Some("0 0 10 4"));
        assert_eq!(rest, "stroke:red");
        assert!(valid_dashes("0 0 10 4"));
        assert!(!valid_dashes("0 0 -4 4"));
    }

    #[test]
    fn knows_the_markers_it_inserts() {
        assert!(marker_spec("hierarchyEnd").is_some() && marker_spec("hierarchyStart").is_some());
        for ty in ["point", "circle", "cross"] {
            for end in ["Start", "End"] {
                for margin in ["", "-margin"] {
                    assert!(marker_spec(&format!("{ty}{end}{margin}")).is_some());
                }
            }
        }
    }
}
