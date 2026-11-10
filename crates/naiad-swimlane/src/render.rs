// Draws what mermaid 12.3.0's `src/diagrams/flowchart/flowRenderer-v3-unified.ts` draws for a
// `swimlane-beta` diagram (through the swimlane layout, the flowchart shapes and the markers of
// `src/rendering-util/rendering-elements/markers.js`), painted as
// `src/diagrams/swimlanes/styles.ts` and `src/diagrams/flowchart/styles.ts` paint it, in
// Mermaid 13's SVG style (`@mermaid-js/core` 13.0.0-alpha.2 root, theme aliases and typed
// writer).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a painted swimlane diagram. Mermaid 13 has no swimlane
//! diagram yet, so this output is naiad's own: the geometry is Mermaid 12's, the look is
//! Mermaid 13's, with the colours of Mermaid 12's style sheet written as attributes.

use naiad_core::svg::{
    Attrs, CheckedStyle, Root, SecurityLevel, SvgWriter, Value, check_image_url, check_link_target,
    check_style, check_url, num, open_root, translate,
};
use naiad_core::theme::Theme;
use naiad_core::theme::color::contrast_ratio;
use naiad_core::{Diagnostic, Range};

use crate::edges::MarkerRef;
use crate::model::SwimlaneModel;
use crate::paint::Painted;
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
        "Swimlane diagrams are experimental: Mermaid 13 has none yet, so naiad draws \
         Mermaid 12's diagram in its own style, which may change.",
        Range::default(),
    )
}

/// The colours of v12's style sheet.
struct Paint {
    main_bkg: String,
    node_border: String,
    node_text: String,
    text: String,
    title: String,
    line: String,
    cluster_bkg: String,
    cluster_border: String,
    edge_label_bkg: String,
    stroke_width: String,
    /// `borderColorArray` and `bkgColorArray`, for the lanes' colour slots (colour themes
    /// only, as `stampColorSlot` stamps them).
    borders: Vec<String>,
    bkgs: Vec<String>,
    /// What a step badge's number is drawn in: the first of the background, the text colour,
    /// white and black that reads on the line colour.
    badge_text: String,
}

impl Paint {
    fn new(theme: &Theme) -> Self {
        let color_theme = matches!(theme.name(), "redux-color" | "redux-dark-color");
        let line = theme.rgba("lineColor");
        let candidates = [theme.rgba("background"), theme.rgba("primaryTextColor")];
        let badge_text = line
            .and_then(|l| {
                let options = candidates
                    .iter()
                    .flatten()
                    .copied()
                    .chain([[255.0, 255.0, 255.0, 1.0], [0.0, 0.0, 0.0, 1.0]])
                    .collect::<Vec<_>>();
                let best = options
                    .iter()
                    .find(|c| contrast_ratio(l, **c) >= 4.5)
                    .or_else(|| {
                        options.iter().max_by(|a, b| {
                            contrast_ratio(l, **a)
                                .partial_cmp(&contrast_ratio(l, **b))
                                .unwrap_or(std::cmp::Ordering::Equal)
                        })
                    })?;
                Some(naiad_core::theme::color::format_color(*best))
            })
            .unwrap_or_else(|| theme.color("background"));
        Self {
            main_bkg: theme.color("mainBkg"),
            node_border: theme.color("nodeBorder"),
            node_text: theme.color("nodeTextColor"),
            text: theme.color("textColor"),
            title: theme.color("titleColor"),
            line: theme.color("lineColor"),
            cluster_bkg: theme.color("clusterBkg"),
            cluster_border: theme.color("clusterBorder"),
            edge_label_bkg: theme.color("edgeLabelBackground"),
            stroke_width: theme.length("strokeWidth"),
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
            badge_text,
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
    Badge,
}

#[derive(Clone)]
struct Scope {
    role: Role,
    slot: Option<usize>,
    style: CheckedStyle,
    /// A lane's label styles (`span.attr('style', labelStyles)`).
    label: CheckedStyle,
    step_color: Option<String>,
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

/// The `markers.js` markers a swimlane diagram inserts (`point`, `circle`, `cross`).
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
        let fill = if m.name.starts_with("cross") {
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
        if let Some(p) = el.get("parked") {
            return Some(s(p));
        }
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
            } else if el.has_class("cluster") {
                scope.role = Role::Cluster;
            } else if el.has_class("edgeLabel") {
                scope.role = Role::EdgeLabel;
            } else if el.has_class("edge-step-badge") {
                scope.role = Role::Badge;
                scope.step_color = el.get("step-color").map(str::to_owned);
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
                        .with("data-step", el.get("data-step").map(s))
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
        if el.at.is_some() || el.get("parked").is_some() {
            match &el.kind {
                Kind::Path(d) if el.has_class("edge-step-highlight") => {
                    self.highlight(el, d);
                    return;
                }
                Kind::Circle { .. } if el.has_class("edge-step-dot") => {
                    self.dot(el);
                    return;
                }
                _ => {}
            }
            self.w.open("g", &[("transform", Self::transform(el))]);
            let mut inner = el.clone();
            inner.at = None;
            inner.attrs.retain(|a| a.0 != "parked");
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
            Kind::Unmeasured { tag: "text", text } => self.text(el, text, &scope),
            Kind::Unmeasured { tag: "image", .. } => self.image(el),
            Kind::Icon | Kind::Unmeasured { .. } => {}
            _ => self.shape(el, &scope),
        }
    }

    fn text(&mut self, el: &El, text: &str, scope: &Scope) {
        let mut style = self.check(el.get("style"));
        let attrs = if el.has_class("flowchartTitleText") {
            Attrs::new()
                .with("class", s("flowchartTitleText"))
                .with("x", el.get("x").map(s))
                .with("y", el.get("y").map(s))
                .with("text-anchor", s("middle"))
                .with("font-size", s("18px"))
                .with("fill", s(self.p.text.clone()))
        } else if scope.role == Role::Badge {
            Attrs::new()
                .with("text-anchor", s("middle"))
                .with("dominant-baseline", s("central"))
                .with("font-size", n(11.0))
                .with("fill", s(self.p.badge_text.clone()))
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
                if el.has_class("text") {
                    ("none".to_owned(), p.node_border.clone(), "0".to_owned())
                } else {
                    (
                        p.main_bkg.clone(),
                        p.node_border.clone(),
                        p.stroke_width.clone(),
                    )
                }
            }
            Role::Cluster => {
                let slot = p.slot(scope.slot);
                let fill = slot
                    .as_ref()
                    .and_then(|x| x.1.clone())
                    .unwrap_or_else(|| p.cluster_bkg.clone());
                let stroke = slot.map_or_else(|| p.cluster_border.clone(), |x| x.0);
                (fill, stroke, "1px".to_owned())
            }
            Role::Badge => {
                let fill = scope.step_color.clone().unwrap_or_else(|| p.line.clone());
                (fill, "none".to_owned(), "0".to_owned())
            }
            // An edge label's 0.1 px box draws nothing worth seeing.
            Role::EdgeLabel | Role::Plain => return,
        };
        let mut own = self.check(el.get("style"));
        let paint = Attrs::new()
            .with("fill", s(fill))
            .with("stroke", s(stroke))
            .with("stroke-width", s(width))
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

    fn step_color(&self, el: &El) -> String {
        el.get("step-color")
            .map_or_else(|| self.p.line.clone(), str::to_owned)
    }

    /// `animateTransform` that shows a parked mark while its step plays.
    fn show_while_playing(&mut self, el: &El) {
        let motion = el.get("motion-id").unwrap_or("");
        self.w.leaf(
            "animateTransform",
            &Attrs::new()
                .with("attributeName", s("transform"))
                .with("type", s("scale"))
                .with("values", s("1;1"))
                .with("dur", el.get("motion-dur").map(s))
                .with("begin", s(format!("{motion}.begin")))
                .with("fill", s("remove")),
        );
    }

    fn highlight(&mut self, el: &El, d: &str) {
        if !finite_path(d) {
            return;
        }
        self.w.open(
            "path",
            &Attrs::new()
                .with("class", s("edge-step-highlight"))
                .with("aria-hidden", s("true"))
                .with("d", s(d))
                .with("fill", s("none"))
                .with("stroke", s(self.step_color(el)))
                .with("stroke-width", n(4.0))
                .with("stroke-linecap", s("round"))
                .with("stroke-opacity", n(0.6))
                .with("pointer-events", s("none"))
                .with("transform", el.get("parked").map(s))
                .with("data-step", el.get("data-step").map(s)),
        );
        self.show_while_playing(el);
        self.w.close();
    }

    fn dot(&mut self, el: &El) {
        let path = el.get("motion-path").unwrap_or("");
        if !finite_path(path) {
            return;
        }
        self.w.open(
            "circle",
            &Attrs::new()
                .with("class", s("edge-step-dot"))
                .with("r", n(crate::steps::DOT_RADIUS))
                .with("aria-hidden", s("true"))
                .with("transform", el.get("parked").map(s))
                .with("data-step", el.get("data-step").map(s))
                .with("fill", s(self.step_color(el)))
                .with("stroke", s("none")),
        );
        self.w.leaf(
            "animateMotion",
            &Attrs::new()
                .with("id", el.get("motion-id").map(s))
                .with("path", s(path))
                .with("dur", el.get("motion-dur").map(s))
                .with("begin", el.get("motion-begin").map(s))
                .with("fill", s("remove")),
        );
        self.show_while_playing(el);
        self.w.close();
    }
}

/// Whether a path has only finite numbers (JavaScript writes `NaN` and `Infinity` into it).
fn finite_path(d: &str) -> bool {
    !d.contains("NaN") && !d.contains("Infinity")
}

fn any(el: &El, pred: &dyn Fn(&El) -> bool) -> bool {
    pred(el) || el.children.iter().any(|c| any(c, pred))
}

/// Writes a painted swimlane diagram as an SVG document. Unsupported styles, links and
/// images are dropped with a warning in `warnings`.
#[allow(clippy::too_many_arguments)]
pub fn render_swimlane(
    model: &SwimlaneModel,
    painted: &Painted,
    use_max_width: bool,
    security: SecurityLevel,
    theme: &Theme,
    id: &str,
    warnings: &mut Vec<Diagnostic>,
) -> String {
    let p = Paint::new(theme);
    let font = theme.font();
    let (x, y, vw, vh) = painted.view_box;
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
            class: "mermaid-swimlane",
            roledescription: "swimlane",
            view_box: [x, y, vw, vh],
            use_max_width,
            id,
            title: naiad_core::preprocess::js_trim(&model.acc_title),
            desc: naiad_core::preprocess::js_trim(&model.acc_descr),
            theme,
            font_family: &font,
            font_size: None,
        },
    );
    if any(&painted.root, &|e| e.has_class("edge-step-dot")) {
        w.w.style_sheet(&format!(
            "@media (prefers-reduced-motion: reduce) {{ #{id} .edge-step-dot, #{id} .edge-step-highlight {{ display: none; }} }}"
        ));
    }
    write_markers(&mut w.w, &painted.markers, &w.p);
    let scope = Scope {
        role: Role::Plain,
        slot: None,
        style: CheckedStyle::default(),
        label: CheckedStyle::default(),
        step_color: None,
    };
    w.element(&painted.root, &scope);
    if let Some(t) = &painted.title {
        w.element(t, &scope);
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
        for ty in ["point", "circle", "cross"] {
            for end in ["Start", "End"] {
                for margin in ["", "-margin"] {
                    assert!(marker_spec(&format!("{ty}{end}{margin}")).is_some());
                }
            }
        }
    }
}
