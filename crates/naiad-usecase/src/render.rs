// Draws what mermaid 12.3.0's `src/diagrams/usecase/usecaseRenderer.ts` draws (through the
// unified renderer, the shapes in `src/rendering-util/rendering-elements/shapes/usecase*.ts`
// and the markers of `src/rendering-util/rendering-elements/edgeMarker.ts` and `markers.js`),
// painted as `src/diagrams/usecase/styles.ts` paints it, in Mermaid 13's SVG style
// (`@mermaid-js/core` 13.0.0-alpha.2 root, theme aliases and typed writer).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a laid-out use case diagram. Mermaid 13 has no use case
//! diagram yet, so this output is naiad's own: the geometry is Mermaid 12's, the look is
//! Mermaid 13's, with the colours of Mermaid 12's style sheet written as attributes.

use naiad_core::svg::{
    Attrs, CheckedStyle, Root, SvgWriter, Value, check_style, num, open_root, translate,
};
use naiad_core::theme::Theme;
use naiad_core::{Diagnostic, Range};

use crate::config::UsecaseConfig;
use crate::layout::UsecaseLayout;
use crate::model::UsecaseModel;
use crate::scene::{El, Kind, numbers};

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
        "Use case diagrams are experimental: Mermaid 13 has none yet, so naiad draws \
         Mermaid 12's diagram in its own style, which may change.",
        Range::default(),
    )
}

/// The colours of v12's style sheet (`roleColors` and `getStyles`). The use case diagram's
/// own theme variables are `var(--mermaid-usecase…)` over the core variable v12 falls back
/// to, so a page can restyle the diagram.
struct Paint {
    actor_bkg: String,
    actor_border: String,
    actor_text: String,
    bkg: String,
    border: String,
    boundary_bkg: String,
    boundary_border: String,
    include_line: String,
    extend_line: String,
    text: String,
    title: String,
    note_bkg: String,
    note_border: String,
    note_text: String,
    main_bkg: String,
    node_border: String,
    line: String,
    edge_label_bkg: String,
    stroke_width: String,
    /// `borderColorArray` and `bkgColorArray`, for the palette slots.
    borders: Vec<String>,
    bkgs: Vec<String>,
    /// `colorScheme: rotate`: use cases and actors take their slot's colours too.
    rotate: bool,
}

impl Paint {
    fn new(theme: &Theme, config: &UsecaseConfig, layout: &UsecaseLayout) -> Self {
        let var = |name: &str, fallback: String| format!("var(--mermaid-{name},{fallback})");
        let has = |pred: &dyn Fn(&El) -> bool| any(&layout.root, pred);
        let actors = has(&|e| e.has_class("usecase-actor"));
        let elements = has(&|e| e.has_class("usecase-element"));
        let boundaries = has(&|e| e.has_class("cluster"));
        let notes = has(&|e| e.has_class("usecase-note"));
        let edges = has(&|e| e.get("data-et") == Some("edge"));
        let labels =
            has(&|e| e.has_class("edgeLabel") && any(e, &|c| matches!(c.kind, Kind::Text(_))));
        let lazy = |on: bool, f: &dyn Fn() -> String| if on { f() } else { String::new() };
        let primary_text = theme.color("primaryTextColor");
        let main_bkg = theme.color("mainBkg");
        let node_border = theme.color("nodeBorder");
        let line = theme.color("lineColor");
        let palette = boundaries || config.color_scheme == "rotate";
        Self {
            actor_bkg: lazy(actors, &|| var("usecaseActorBkg", theme.color("actorBkg"))),
            actor_border: lazy(actors, &|| {
                var("usecaseActorBorder", theme.color("actorBorder"))
            }),
            actor_text: lazy(actors, &|| theme.color("actorTextColor")),
            bkg: var("usecaseBkg", main_bkg.clone()),
            border: var("usecaseBorder", node_border.clone()),
            boundary_bkg: lazy(boundaries, &|| {
                var("usecaseBoundaryBkg", theme.color("clusterBkg"))
            }),
            boundary_border: lazy(boundaries, &|| {
                var("usecaseBoundaryBorder", theme.color("clusterBorder"))
            }),
            include_line: var("usecaseIncludeLine", line.clone()),
            extend_line: var("usecaseExtendLine", line.clone()),
            text: primary_text,
            title: lazy(boundaries, &|| theme.color("titleColor")),
            note_bkg: lazy(notes, &|| theme.color("noteBkgColor")),
            note_border: lazy(notes, &|| theme.color("noteBorderColor")),
            note_text: lazy(notes, &|| theme.color("noteTextColor")),
            main_bkg,
            node_border,
            line: if edges || elements {
                line
            } else {
                String::new()
            },
            edge_label_bkg: lazy(labels, &|| theme.color("edgeLabelBackground")),
            stroke_width: theme.length("strokeWidth"),
            borders: if palette {
                theme.palette("borderColorArray")
            } else {
                Vec::new()
            },
            bkgs: if palette {
                theme.palette("bkgColorArray")
            } else {
                Vec::new()
            },
            rotate: config.color_scheme == "rotate",
        }
    }

    /// A palette slot's border and background, if the theme has a palette.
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

/// Whether `pred` holds for `el` or anything in it.
fn any(el: &El, pred: &dyn Fn(&El) -> bool) -> bool {
    pred(el) || el.children.iter().any(|c| any(c, pred))
}

/// What a node or cluster is, for its colours.
#[derive(Clone, Copy, PartialEq)]
enum Role {
    Plain,
    Actor,
    Element,
    Note,
    Json,
    Boundary,
    EdgeLabel,
}

/// What the groups around an element set.
#[derive(Clone)]
struct Scope {
    role: Role,
    slot: Option<usize>,
    glyph: bool,
    /// Style declarations of an enclosing group (an actor's glyph, a label).
    style: CheckedStyle,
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

/// Writes v12's markers as `<marker>`s.
struct Marker {
    view_box: Option<&'static str>,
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

/// The marker `name` (`pointEnd-margin`, …) of `markers.js`.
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
    let point_end = Shape::Path("M 0 0 L 10 5 L 0 10 z");
    Some(match name {
        "pointEnd" => m(Some("0 0 10 10"), 5.0, 5.0, 8.0, 8.0, point_end, 1.0),
        "pointStart" => m(
            Some("0 0 10 10"),
            4.5,
            5.0,
            8.0,
            8.0,
            Shape::Path("M 0 5 L 10 10 L 10 0 z"),
            1.0,
        ),
        "pointEnd-margin" => m(
            Some("0 0 11.5 14"),
            11.5,
            7.0,
            10.5,
            14.0,
            Shape::Path("M 0 0 L 11.5 7 L 0 14 z"),
            0.0,
        ),
        "pointStart-margin" => m(
            Some("0 0 11.5 14"),
            1.0,
            7.0,
            11.5,
            14.0,
            Shape::Polygon("0,7 11.5,14 11.5,0"),
            0.0,
        ),
        "circleEnd" => m(Some("0 0 10 10"), 11.0, 5.0, 11.0, 11.0, Shape::Circle, 1.0),
        "circleStart" => m(Some("0 0 10 10"), -1.0, 5.0, 11.0, 11.0, Shape::Circle, 1.0),
        "circleEnd-margin" => m(
            Some("0 0 10 10"),
            12.25,
            5.0,
            14.0,
            14.0,
            Shape::Circle,
            0.0,
        ),
        "circleStart-margin" => m(Some("0 0 10 10"), -2.0, 5.0, 14.0, 14.0, Shape::Circle, 0.0),
        "crossEnd" => m(
            Some("0 0 11 11"),
            12.0,
            5.2,
            11.0,
            11.0,
            Shape::Path("M 1,1 l 9,9 M 10,1 l -9,9"),
            2.0,
        ),
        "crossStart" => m(
            Some("0 0 11 11"),
            -1.0,
            5.2,
            11.0,
            11.0,
            Shape::Path("M 1,1 l 9,9 M 10,1 l -9,9"),
            2.0,
        ),
        "crossEnd-margin" => m(
            Some("0 0 15 15"),
            17.7,
            7.5,
            12.0,
            12.0,
            Shape::Path("M 1,1 L 14,14 M 1,14 L 14,1"),
            2.5,
        ),
        "crossStart-margin" => m(
            Some("0 0 15 15"),
            -3.5,
            7.5,
            12.0,
            12.0,
            Shape::Path("M 1,1 L 14,14 M 1,14 L 14,1"),
            2.5,
        ),
        "extensionStart" => m(
            None,
            18.0,
            7.0,
            20.0,
            28.0,
            Shape::Path("M 1,7 L18,13 V 1 Z"),
            1.0,
        ),
        "extensionEnd" => m(
            None,
            1.0,
            7.0,
            20.0,
            28.0,
            Shape::Path("M 1,1 V 13 L18,7 Z"),
            1.0,
        ),
        "extensionStart-margin" => m(
            Some("0 0 20 14"),
            18.0,
            7.0,
            20.0,
            28.0,
            Shape::Polygon("10,7 18,13 18,1"),
            2.0,
        ),
        "extensionEnd-margin" => m(
            Some("0 0 20 14"),
            9.0,
            7.0,
            20.0,
            28.0,
            Shape::Polygon("10,1 10,13 18,7"),
            2.0,
        ),
        _ => return None,
    })
}

/// A marker an edge refers to: its id, its name in `markers.js` and the edge's own stroke.
struct UsedMarker {
    id: String,
    name: String,
    color: Option<String>,
}

/// An edge path's `style` checked, and its own stroke colour (v12 colours its markers with it).
fn edge_style(el: &El, warnings: &mut Vec<Diagnostic>) -> CheckedStyle {
    let decls = declarations(el.get("style").unwrap_or(""));
    if decls.is_empty() {
        CheckedStyle::default()
    } else {
        check_style(&decls, warnings)
    }
}

fn stroke_of(style: &CheckedStyle) -> Option<String> {
    style
        .shape
        .0
        .iter()
        .find(|a| a.0 == "stroke")
        .and_then(|a| match &a.1 {
            Some(Value::Str(v)) => Some(v.clone()),
            _ => None,
        })
}

/// The markers the edges in `el` use, in order of first use.
fn used_markers(el: &El, prefix: &str, out: &mut Vec<UsedMarker>) {
    if el.get("data-et") == Some("edge") {
        let color = stroke_of(&edge_style(el, &mut Vec::new()));
        for attr in ["marker-start", "marker-end"] {
            let Some(url) = el.get(attr) else { continue };
            let Some(id) = url.strip_prefix("url(#").and_then(|u| u.strip_suffix(')')) else {
                continue;
            };
            let Some(rest) = id.strip_prefix(prefix) else {
                continue;
            };
            let name = rest.split('_').next().unwrap_or("").to_owned();
            if marker_spec(&name).is_none() || out.iter().any(|m| m.id == id) {
                continue;
            }
            let color = (rest.len() > name.len()).then(|| color.clone()).flatten();
            out.push(UsedMarker {
                id: id.to_owned(),
                name,
                color,
            });
        }
    }
    for c in &el.children {
        used_markers(c, prefix, out);
    }
}

fn write_markers(w: &mut SvgWriter, markers: &[UsedMarker], p: &Paint) {
    if markers.is_empty() {
        return;
    }
    w.open("defs", &[]);
    for m in markers {
        let Some(spec) = marker_spec(&m.name) else {
            continue;
        };
        let color = m.color.clone().unwrap_or_else(|| p.line.clone());
        let fill = if m.name.starts_with("extension") {
            p.main_bkg.clone()
        } else {
            color.clone()
        };
        w.open(
            "marker",
            &Attrs::new()
                .with("id", s(m.id.clone()))
                .with("class", s("marker"))
                .with("viewBox", spec.view_box.map(s))
                .with("refX", n(spec.ref_x))
                .with("refY", n(spec.ref_y))
                .with("markerUnits", s("userSpaceOnUse"))
                .with("markerWidth", n(spec.width))
                .with("markerHeight", n(spec.height))
                .with("orient", s("auto")),
        );
        let paint = Attrs::new()
            .with("fill", s(fill))
            .with("stroke", s(color))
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

/// Writes the diagram's tree as SVG.
struct Writer<'a> {
    w: SvgWriter,
    p: Paint,
    config: &'a UsecaseConfig,
    warnings: Vec<Diagnostic>,
}

impl Writer<'_> {
    /// Checks a `style` attribute, warning about each dropped property once.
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

    fn element(&mut self, el: &El, scope: &Scope) {
        let mut scope = scope.clone();
        if matches!(el.kind, Kind::G) {
            if el.has_class("node") {
                scope.role = if el.has_class("usecase-actor") {
                    Role::Actor
                } else if el.has_class("usecase-element") {
                    Role::Element
                } else if el.has_class("usecase-note") {
                    Role::Note
                } else if el.has_class("usecase-json-table") {
                    Role::Json
                } else {
                    Role::Plain
                };
            } else if el.has_class("cluster") {
                scope.role = Role::Boundary;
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
            if el.has_class("usecase-actor-glyph") {
                scope.glyph = true;
            }
            if el.get("style").is_some() {
                let mut own = self.check(el.get("style"));
                let mut style = scope.style.clone();
                style.shape = style.shape.spread(&std::mem::take(&mut own.shape));
                style.text = style.text.spread(&std::mem::take(&mut own.text));
                scope.style = style;
            }
            let data_id = if el.has_class("node") || el.has_class("cluster") {
                el.get("data-usecase-id")
            } else {
                el.get("data-id")
            };
            let class: Vec<&str> = el.class.split_ascii_whitespace().collect();
            self.w.open(
                "g",
                &Attrs::new()
                    .with("class", (!class.is_empty()).then(|| s(class.join(" "))))
                    .with("data-id", data_id.map(s))
                    .with("transform", el.at.map(|(x, y)| s(translate(x, y)))),
            );
            for c in &el.children {
                self.element(c, &scope);
            }
            self.w.close();
            return;
        }
        if let Some((x, y)) = el.at {
            // Only groups are translated in the drawing; keep the rule if that changes.
            self.w.open("g", &[("transform", Some(s(translate(x, y))))]);
            let mut inner = el.clone();
            inner.at = None;
            self.element(&inner, &scope);
            self.w.close();
            return;
        }
        match &el.kind {
            Kind::Text(t) => {
                let colour = match scope.role {
                    Role::Actor => self.p.actor_text.clone(),
                    Role::Note => self.p.note_text.clone(),
                    Role::Boundary => self.p.title.clone(),
                    _ => self.p.text.clone(),
                };
                let size = t.label.line_height / 1.5;
                let weight = match scope.role {
                    Role::Actor => self.config.actor_font_weight.as_str(),
                    Role::Element => self.config.usecase_font_weight.as_str(),
                    _ => "normal",
                };
                let weight = weight_value(weight);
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
                    .with("font-weight", weight.map(s))
                    .spread(&scope.style.text);
                self.w
                    .label(&t.label, t.label.width / 2.0, t.label.height / 2.0, &attrs);
            }
            Kind::Path(d) if el.get("data-et") == Some("edge") => self.edge(el, d),
            Kind::Icon => {}
            _ => self.shape(el, &scope),
        }
    }

    fn shape(&mut self, el: &El, scope: &Scope) {
        if el.get("opacity") == Some("0") {
            return;
        }
        let p = &self.p;
        let rotate = |s: &Scope| if p.rotate { p.slot(s.slot) } else { None };
        let none = el.get("fill") == Some("none");
        let marker = el.has_class("usecase-business-marker");
        let (fill, stroke, width) = match scope.role {
            Role::Actor if scope.glyph => {
                let slot = rotate(scope);
                let fill = slot
                    .as_ref()
                    .and_then(|x| x.1.clone())
                    .unwrap_or_else(|| p.actor_bkg.clone());
                let stroke = slot.map_or_else(|| p.actor_border.clone(), |x| x.0);
                (fill, stroke, "2px".to_owned())
            }
            Role::Element => {
                let slot = rotate(scope);
                let fill = slot
                    .as_ref()
                    .and_then(|x| x.1.clone())
                    .unwrap_or_else(|| p.bkg.clone());
                let stroke = slot.map_or_else(|| p.border.clone(), |x| x.0);
                (fill, stroke, "2px".to_owned())
            }
            Role::Note => (
                p.note_bkg.clone(),
                p.note_border.clone(),
                p.stroke_width.clone(),
            ),
            Role::Json => (
                p.main_bkg.clone(),
                p.node_border.clone(),
                p.stroke_width.clone(),
            ),
            Role::Boundary => {
                let slot = p.slot(scope.slot);
                let fill = slot
                    .as_ref()
                    .and_then(|x| x.1.clone())
                    .unwrap_or_else(|| p.boundary_bkg.clone());
                let stroke = slot.map_or_else(|| p.boundary_border.clone(), |x| x.0);
                (fill, stroke, "1px".to_owned())
            }
            // Self-loop helpers and empty label backgrounds draw nothing.
            _ => return,
        };
        let fill = if none || marker {
            "none".to_owned()
        } else {
            fill
        };
        let mut own = self.check(el.get("style"));
        let paint = Attrs::new()
            .with("fill", s(fill))
            .with("stroke", s(stroke))
            .with("stroke-width", s(width))
            .spread(&scope.style.shape)
            .spread(&std::mem::take(&mut own.shape));
        let paint = if none || marker {
            paint.with("fill", s("none"))
        } else {
            paint
        };
        let class: Vec<&str> = el.class.split_ascii_whitespace().collect();
        let class = (!class.is_empty()).then(|| s(class.join(" ")));
        match &el.kind {
            Kind::Rect { x, y, w, h } => {
                if *w == 0.0 && *h == 0.0 {
                    return;
                }
                self.w.leaf(
                    "rect",
                    &Attrs::new()
                        .with("class", class)
                        .with("x", n(*x))
                        .with("y", n(*y))
                        .with("width", n(*w))
                        .with("height", n(*h))
                        .with("rx", el.get("rx").map(s))
                        .with("ry", el.get("ry").map(s))
                        .spread(&paint),
                );
            }
            Kind::Ellipse { cx, cy, rx, ry } => self.w.leaf(
                "ellipse",
                &Attrs::new()
                    .with("class", class)
                    .with("cx", n(*cx))
                    .with("cy", n(*cy))
                    .with("rx", n(*rx))
                    .with("ry", n(*ry))
                    .spread(&paint),
            ),
            Kind::Circle { cx, cy, r } => self.w.leaf(
                "circle",
                &Attrs::new()
                    .with("class", class)
                    .with("cx", n(*cx))
                    .with("cy", n(*cy))
                    .with("r", n(*r))
                    .spread(&paint),
            ),
            Kind::Path(d) => {
                if numbers(d).iter().any(|v| !v.is_finite()) {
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
            Kind::G | Kind::Text(_) | Kind::Icon => {}
        }
    }

    fn edge(&mut self, el: &El, d: &str) {
        if d.is_empty() || numbers(d).iter().any(|v| !v.is_finite()) {
            return;
        }
        let mut style = self.check(el.get("style"));
        let stroke = if el.has_class("relationship-include") {
            self.p.include_line.clone()
        } else if el.has_class("relationship-extend") {
            self.p.extend_line.clone()
        } else {
            self.p.line.clone()
        };
        let dashed = [
            "relationship-include",
            "relationship-extend",
            "relationship-note",
        ]
        .iter()
        .any(|c| el.has_class(c))
            || el.has_class("edge-pattern-dotted")
            || el.has_class("edge-pattern-dashed");
        let class: Vec<&str> = el.class.split_ascii_whitespace().collect();
        self.w.leaf(
            "path",
            &Attrs::new()
                .with("class", s(class.join(" ")))
                .with("data-id", el.get("data-id").map(s))
                .with("d", s(d))
                .with("fill", s("none"))
                .with("stroke", s(stroke))
                .with("stroke-width", s(self.p.stroke_width.clone()))
                .with("stroke-dasharray", dashed.then(|| s("3")))
                .with("marker-start", el.get("marker-start").map(s))
                .with("marker-end", el.get("marker-end").map(s))
                .spread(&std::mem::take(&mut style.shape)),
        );
    }
}

/// A `font-weight` worth writing (`normal` is the default).
fn weight_value(weight: &str) -> Option<String> {
    let w = weight.trim();
    let ok = matches!(w, "bold" | "bolder" | "lighter")
        || (w.len() == 3 && w.ends_with("00") && w.as_bytes()[0].is_ascii_digit() && w != "000");
    (ok && w != "400").then(|| w.to_owned())
}

/// Writes the use case diagram as an SVG document. Unsupported styles are dropped with a
/// warning in `warnings`.
pub fn render_usecase(
    model: &UsecaseModel,
    layout: &UsecaseLayout,
    config: &UsecaseConfig,
    theme: &Theme,
    id: &str,
    warnings: &mut Vec<Diagnostic>,
) -> String {
    let p = Paint::new(theme, config, layout);
    let font = theme.font();
    let mut markers = Vec::new();
    used_markers(&layout.root, &format!("{id}_usecase-"), &mut markers);
    let (x, y, vw, vh) = layout.view_box;
    let mut w = Writer {
        w: SvgWriter::new(),
        p,
        config,
        warnings: Vec::new(),
    };
    open_root(
        &mut w.w,
        &Root {
            class: "mermaid-usecase",
            roledescription: "usecase",
            view_box: [x, y, vw, vh],
            use_max_width: layout.data.use_max_width,
            id,
            title: naiad_core::preprocess::js_trim(&model.acc_title),
            desc: naiad_core::preprocess::js_trim(&model.acc_descr),
            theme,
            font_family: &font,
            font_size: None,
        },
    );
    write_markers(&mut w.w, &markers, &w.p);
    let scope = Scope {
        role: Role::Plain,
        slot: None,
        glyph: false,
        style: CheckedStyle::default(),
    };
    w.element(&layout.root, &scope);
    w.w.close();
    warnings.append(&mut w.warnings);
    w.w.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_style_attributes() {
        assert_eq!(
            declarations("fill:red !important;stroke: inherit !important;;x"),
            vec!["fill:red !important".to_owned()]
        );
        assert_eq!(weight_value("bold").as_deref(), Some("bold"));
        assert_eq!(weight_value("normal"), None);
        assert_eq!(weight_value("700").as_deref(), Some("700"));
        assert_eq!(weight_value("1e3"), None);
    }

    #[test]
    fn knows_every_marker_layout_names() {
        for ty in ["point", "circle", "cross", "extension"] {
            for end in ["Start", "End"] {
                for margin in ["", "-margin"] {
                    assert!(marker_spec(&format!("{ty}{end}{margin}")).is_some());
                }
            }
        }
    }
}
