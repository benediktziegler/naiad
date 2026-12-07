// Ported from @mermaid-js/diagram-usecase 13.0.0-beta.5, `src/render/render.ts`,
// `src/render/scene.ts`, `src/render/paint.ts`, `src/render/metrics.ts`,
// `src/render/boundaries.ts`, `src/render/edges.ts`, `src/render/nodes.ts`,
// `src/render/assets.ts` and `src/render/accessible-names.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a laid-out use case diagram: the root, the front-matter
//! title, then the boundaries, the relationship lines, their labels and the nodes.

pub(crate) mod glyphs;
pub(crate) mod markers;

use std::collections::HashMap;

use naiad_core::layout::{LayoutModelEdge, LayoutModelGroup, LayoutModelNode};
use naiad_core::preprocess::{is_space, js_trim};
use naiad_core::svg::{Attrs, CheckedStyle, PathBuilder, SvgWriter, Value, check_style, translate};
use naiad_core::text::{Font, LabelBox};
use naiad_core::theme::Theme;
use naiad_core::{Diagnostic, Range};

use crate::config::NORMAL;
use crate::layout::{
    ActorView, BoundaryView, EdgeKind, EdgeView, JsonView, NodeKind, NodeView, NoteView, Prepared,
    UseCaseView, UsecaseLayout, px,
};
use crate::model::{LabelType, UsecaseModel};
use glyphs::{AWESOME_SILHOUETTE, HOLLOW_BODY, HOLLOW_HEAD, STICK_FIGURE, glyph_path};
use markers::{End, HeadPaint, marker, marker_trim};
use naiad_core::shared::route::{Curve, route_path};

/// An icon actor's icon was not drawn: naiad has no icons extension.
pub const ICON_NOT_RENDERED: &str = "ICON_NOT_RENDERED";

const SHAPE_STROKE: f64 = 2.0;
const BOUNDARY_STROKE: f64 = 1.0;
const NOTE_STROKE: f64 = 1.3;
const JSON_STROKE: f64 = 1.0;
const DASH: &str = "3";
const ICON_FRAME: f64 = 52.0;
const ICON_CENTRE_Y: f64 = -2.0;
const ICON_RADIUS: f64 = 4.0;
const BUSINESS_INSET: f64 = 2.0;
const BUSINESS_STROKE: f64 = 1.0;

fn s(v: impl Into<String>) -> Value {
    Value::Str(v.into())
}

fn n(v: f64) -> Value {
    Value::Num(v)
}

/// Author class names as CSS classes, each with a leading space; unsafe characters dropped.
fn cls(names: &[String]) -> String {
    let mut out = String::new();
    for name in names {
        let c: String = name
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        if !c.is_empty() {
            out.push(' ');
            out.push_str(&c);
        }
    }
    out
}

/// Any font: only the words of the laid-out lines are read, never their widths.
const SPEAKING_FONT_SIZE: f64 = 16.0;

/// Reads labels as the layout does and lays them out unwrapped, so a name has the lines the
/// label was written with. A Markdown line's words are joined by one space, as v12's
/// `markdownToLines` gave them.
pub struct Speaker<'a> {
    measurer: &'a dyn naiad_core::text::Measurer,
    markdown_always_on: bool,
}

impl Speaker<'_> {
    /// A label's text for assistive technology: the words it draws, a line at a time, without
    /// its tags, Markdown markers and character references.
    pub fn speak(&self, text: &str, kind: LabelType) -> String {
        let markdown = kind == LabelType::Markdown;
        let source = naiad_core::text::label_source(text, markdown, self.markdown_always_on);
        let font = Font {
            family: "sans-serif".to_owned(),
            size: SPEAKING_FONT_SIZE,
            weight: NORMAL,
        };
        let laid = naiad_core::text::layout_label_with(
            &source.text,
            &font,
            f64::INFINITY,
            self.measurer,
            naiad_core::text::LabelOptions {
                markup: source.markup,
                ..Default::default()
            },
        );
        laid.lines
            .iter()
            .map(|runs| {
                let line: String = runs.iter().map(|r| r.text.as_str()).collect();
                if markdown {
                    let mut collapsed = String::new();
                    let mut blank = false;
                    for c in line.chars() {
                        if is_space(c) {
                            if !blank {
                                collapsed.push(' ');
                            }
                            blank = true;
                        } else {
                            collapsed.push(c);
                            blank = false;
                        }
                    }
                    js_trim(&collapsed).to_owned()
                } else {
                    line
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[derive(Clone)]
struct Slot {
    id: String,
    stroke: String,
    fill: Option<String>,
}

#[derive(Clone)]
struct Role {
    fill: String,
    stroke: String,
    text: String,
}

struct EdgePaint {
    line: String,
    include: String,
    extend: String,
    width: String,
    hollow: Option<String>,
}

struct Paint {
    font: String,
    font_size: String,
    family: String,
    rotate: bool,
    border: Vec<String>,
    bkg: Vec<String>,
    actor: Option<Role>,
    usecase: Option<Role>,
    boundary: Option<Role>,
    note: Option<Role>,
    json: Option<Role>,
    edges: Option<EdgePaint>,
    edge_label: Option<(String, String)>,
    title: Option<String>,
}

impl Paint {
    fn slot_of(&self, n: usize) -> Option<Slot> {
        if self.border.is_empty() {
            return None;
        }
        let slot = n % self.border.len();
        Some(Slot {
            id: format!("color-{slot}"),
            stroke: self.border[slot].clone(),
            fill: (!self.bkg.is_empty()).then(|| self.bkg[slot % self.bkg.len()].clone()),
        })
    }
}

/// Reads the variables the model needs, and only those, in upstream's order.
fn paints(model: &UsecaseModel, p: &Prepared<'_>, theme: &Theme) -> Paint {
    let c = |name: &str| theme.color(name);
    let text = if !model.actors.is_empty() || !model.use_cases.is_empty() {
        c("primaryTextColor")
    } else {
        Default::default()
    };
    let labelled = p.edges.iter().any(|e| {
        matches!(e.kind, EdgeKind::Relation(_)) && e.label.as_ref().is_some_and(|l| l.width > 0.0)
    });
    let generalization = model
        .relationships
        .iter()
        .any(|r| r.kind == "generalization");
    let font = theme.font();
    let font_size = theme.length("fontSize");
    let family = theme.value("fontFamily");
    let border = theme.palette("borderColorArray");
    let bkg = theme.palette("bkgColorArray");
    let role = |fill: &str, stroke: &str, text: String| Role {
        fill: c(fill),
        stroke: c(stroke),
        text,
    };
    let actor = (!model.actors.is_empty())
        .then(|| role("usecaseActorBkg", "usecaseActorBorder", text.clone()));
    let usecase =
        (!model.use_cases.is_empty()).then(|| role("usecaseBkg", "usecaseBorder", text.clone()));
    let boundary = (!model.boundaries.is_empty()).then(|| {
        let fill = c("usecaseBoundaryBkg");
        let stroke = c("usecaseBoundaryBorder");
        Role {
            fill,
            stroke,
            text: c("titleColor"),
        }
    });
    let note = (!model.notes.is_empty()).then(|| {
        let fill = c("noteBkgColor");
        let stroke = c("noteBorderColor");
        Role {
            fill,
            stroke,
            text: c("noteTextColor"),
        }
    });
    let json = (!model.json_tables.is_empty()).then(|| {
        let fill = c("mainBkg");
        let stroke = c("nodeBorder");
        Role {
            fill,
            stroke,
            text: c("primaryTextColor"),
        }
    });
    let edges = (!p.edges.is_empty()).then(|| {
        let line = c("lineColor");
        let include = if model.relationships.iter().any(|r| r.kind == "include") {
            c("usecaseIncludeLine")
        } else {
            c("lineColor")
        };
        let extend = if model.relationships.iter().any(|r| r.kind == "extend") {
            c("usecaseExtendLine")
        } else {
            c("lineColor")
        };
        let width = theme.length("strokeWidth");
        let hollow = generalization.then(|| c("mainBkg"));
        EdgePaint {
            line,
            include,
            extend,
            width,
            hollow,
        }
    });
    let edge_label = labelled.then(|| {
        let fill = c("usecaseEdgeLabelBackground");
        (fill, c("usecaseEdgeLabelColor"))
    });
    let title = p.title.as_ref().map(|_| c("textColor"));
    Paint {
        font,
        font_size,
        family,
        rotate: p.config.rotate,
        border,
        bkg,
        actor,
        usecase,
        boundary,
        note,
        json,
        edges,
        edge_label,
        title,
    }
}

/// How a render runs.
pub struct RenderContext<'a> {
    /// The theme the paints come from.
    pub theme: &'a Theme,
    /// The SVG element's id.
    pub id: &'a str,
    /// What measures the accessible names' labels.
    pub measurer: &'a dyn naiad_core::text::Measurer,
}

struct Scene<'a, 'b> {
    w: SvgWriter,
    p: &'b Prepared<'a>,
    paint: Paint,
    nodes: HashMap<&'b str, &'b LayoutModelNode>,
    edges: HashMap<&'b str, &'b LayoutModelEdge>,
    groups: HashMap<&'b str, &'b LayoutModelGroup>,
    fonts: HashMap<String, Attrs>,
    spoken: HashMap<&'b str, String>,
    speak: Speaker<'b>,
}

impl Scene<'_, '_> {
    /// The font attributes of a part drawn in `font`: its size always, its family and weight
    /// where they differ from the root's, checked as a style is.
    fn font_of(&mut self, font: &Font) -> Attrs {
        let key = format!(
            "{}|{}|{}",
            font.family,
            naiad_core::jsnum::to_string(font.size),
            font.weight
        );
        if let Some(a) = self.fonts.get(&key) {
            return a.clone();
        }
        let mut decls = vec![format!(
            "font-size:{}px",
            naiad_core::jsnum::to_string(font.size)
        )];
        if font.family != self.paint.family {
            decls.push(format!("font-family:{}", font.family));
        }
        if font.weight != NORMAL {
            decls.push(format!("font-weight:{}", font.weight));
        }
        let mut quiet = Vec::new();
        let text = check_style(&decls, &mut quiet).text;
        let out = Attrs::new()
            .with("font-size", n(font.size))
            .with("font-family", text.get("font-family").cloned())
            .with("font-weight", text.get("font-weight").cloned());
        self.fonts.insert(key, out.clone());
        out
    }

    fn text_attrs(
        &mut self,
        font: &Font,
        style: &CheckedStyle,
        class: &str,
        id: &str,
        ink: &str,
    ) -> Attrs {
        let f = self.font_of(font);
        Attrs::new()
            .with("class", s(class))
            .with("data-id", s(id))
            .with("fill", s(ink))
            .spread(&f)
            .spread(&style.text)
    }

    fn spoken_of(&self, id: &str) -> String {
        self.spoken
            .get(id)
            .cloned()
            .unwrap_or_else(|| id.to_owned())
    }
}

/// Writes the whole `<svg>` document for a laid-out use case diagram, and the warnings the
/// drawing raises.
pub fn render_usecase(
    model: &UsecaseModel,
    laid: &UsecaseLayout<'_>,
    ctx: &RenderContext<'_>,
    warnings: &mut Vec<Diagnostic>,
) -> String {
    let p = &laid.prepared;
    let paint = paints(model, p, ctx.theme);
    let speak = Speaker {
        measurer: ctx.measurer,
        markdown_always_on: ctx.theme.markdown_always_on(),
    };
    let mut spoken_map = HashMap::new();
    for v in &p.nodes {
        match &v.kind {
            NodeKind::Actor(a) => {
                spoken_map.insert(
                    a.actor.id.as_str(),
                    speak.speak(&a.actor.label, a.actor.label_type),
                );
            }
            NodeKind::UseCase(u) => {
                spoken_map.insert(
                    u.use_case.id.as_str(),
                    speak.speak(&u.use_case.label, u.use_case.label_type),
                );
            }
            NodeKind::Json(j) => {
                spoken_map.insert(j.table.id.as_str(), j.table.id.clone());
            }
            NodeKind::Note(_) => {}
        }
    }
    let mut sc = Scene {
        w: SvgWriter::with_line_hops(ctx.theme.line_hops()),
        p,
        paint,
        nodes: laid
            .model
            .nodes
            .iter()
            .map(|b| (b.id.as_str(), b))
            .collect(),
        edges: laid
            .model
            .edges
            .iter()
            .map(|e| (e.id.as_str(), e))
            .collect(),
        groups: laid
            .model
            .groups
            .iter()
            .map(|g| (g.id.as_str(), g))
            .collect(),
        fonts: HashMap::new(),
        spoken: spoken_map,
        speak,
    };
    let padding = p.config.diagram_padding;
    let title_width = p.title.as_ref().map_or(0.0, |t| t.width + 2.0 * padding);
    let band = p.title.as_ref().map_or(0.0, |t| t.height + padding);
    let width = laid.model.width.max(title_width).ceil().max(1.0);
    let height = (laid.model.height + band).ceil().max(1.0);
    naiad_core::svg::open_root(
        &mut sc.w,
        &naiad_core::svg::Root {
            class: "mermaid-usecase",
            roledescription: "usecase",
            view_box: [0.0, 0.0, width, height],
            use_max_width: p.config.use_max_width,
            id: ctx.id,
            title: js_trim(&model.acc_title),
            desc: js_trim(&model.acc_descr),
            theme: ctx.theme,
            font_family: &sc.paint.font.clone(),
            font_size: Some(&sc.paint.font_size.clone()),
        },
    );
    if let Some(t) = &p.title {
        let attrs = Attrs::new()
            .with("class", s("usecaseDiagramTitleText"))
            .with("data-id", s("title"))
            .with("fill", sc.paint.title.clone().map(Value::Str));
        sc.w.label(t, width / 2.0, padding + t.height / 2.0, &attrs);
    }
    let dx = ((title_width - laid.model.width) / 2.0).max(0.0);
    let moved = band > 0.0 || dx > 0.0;
    if moved {
        sc.w.open("g", &[("transform", Some(s(translate(dx, band))))]);
    }
    draw_boundaries(&mut sc);
    draw_edges(&mut sc);
    draw_edge_labels(&mut sc);
    if draw_nodes(&mut sc) {
        // Through the inline spans: it is the render's icon warning.
        ctx.theme.inline().warn(Diagnostic::warning(
            ICON_NOT_RENDERED,
            "Icons are not rendered without an icons extension: usecase icon actors draw their frame alone.",
            Range::default(),
        ));
    }
    warnings.extend(ctx.theme.inline().take());
    if moved {
        sc.w.close();
    }
    sc.w.close();
    sc.w.finish()
}

fn draw_boundaries(sc: &mut Scene<'_, '_>) {
    if sc.p.boundaries.is_empty() {
        return;
    }
    sc.w.open("g", &[("class", Some(s("clusters")))]);
    for (order, view) in sc.p.boundaries.iter().enumerate() {
        draw_boundary(sc, view, order);
    }
    sc.w.close();
}

fn draw_boundary(sc: &mut Scene<'_, '_>, view: &BoundaryView<'_>, order: usize) {
    let Some(placed) = sc.groups.get(view.id.as_str()).copied() else {
        return;
    };
    let b = view.boundary;
    let Some(role) = sc.paint.boundary.clone() else {
        return;
    };
    let slot = sc.paint.slot_of(order);
    let head = Attrs::new()
        .with(
            "class",
            s(format!(
                "cluster usecase-system-boundary usecase-system-boundary-{k} default system-boundary system-boundary-{k}{}",
                cls(&b.classes),
                k = b.kind
            )),
        )
        .with("data-id", s(&b.id))
        .with("data-ast", s(&b.ast_id))
        .with("data-color-id", slot.as_ref().map(|x| s(&x.id)))
        .with("role", s("img"))
        .with(
            "aria-label",
            s(format!(
                "{} system boundary {}",
                b.kind,
                sc.speak.speak(&b.label, b.label_type)
            )),
        );
    sc.w.open("g", &head);
    let shape = Attrs::new()
        .with(
            "fill",
            s(slot
                .as_ref()
                .and_then(|x| x.fill.clone())
                .unwrap_or_else(|| role.fill.clone())),
        )
        .with(
            "stroke",
            s(slot
                .as_ref()
                .map_or_else(|| role.stroke.clone(), |x| x.stroke.clone())),
        )
        .with("stroke-width", n(BOUNDARY_STROKE))
        .spread(&view.style.shape);
    let x = placed.x - placed.width / 2.0;
    let y = placed.y - placed.height / 2.0;
    let top = view.tab.map_or(0.0, |t| t.height);
    let body = Attrs::new()
        .with("class", s("boundary-body label-container"))
        .with("data-id", s(&b.id))
        .with("x", n(x))
        .with("y", n(y + top))
        .with("width", n(placed.width))
        .with("height", n(placed.height - top))
        .spread(&shape);
    sc.w.outline("group", "rect", &body);
    if let Some(tab) = view.tab {
        let attrs = Attrs::new()
            .with(
                "class",
                s("boundary-tab system-boundary-package-tab label-container"),
            )
            .with("data-id", s(&b.id))
            .with("x", n(x))
            .with("y", n(y))
            .with("width", n(placed.width.min(tab.width)))
            .with("height", n(tab.height))
            .spread(&shape);
        sc.w.outline("group", "rect", &attrs);
    }
    let at = match view.tab {
        Some(tab) => (x + placed.width.min(tab.width) / 2.0, y + tab.height / 2.0),
        None => (placed.title.x, placed.title.y),
    };
    sc.w.open(
        "g",
        &[("class", Some(s("cluster-label system-boundary-title")))],
    );
    let f = sc.font_of(&view.font);
    let attrs = Attrs::new()
        .with("data-id", s(&b.id))
        .with("fill", s(&role.text))
        .spread(&f)
        .spread(&view.style.text);
    sc.w.label(&view.label, at.0, at.1, &attrs);
    sc.w.close();
    sc.w.close();
}

fn draw_edges(sc: &mut Scene<'_, '_>) {
    let Some(edges) = &sc.paint.edges else {
        return;
    };
    let head = Attrs::new()
        .with("class", s("edgePaths"))
        .with("fill", s("none"))
        .with("stroke", s(&edges.line))
        .with("stroke-width", s(&edges.width));
    sc.w.open("g", &head);
    for e in &sc.p.edges {
        draw_edge(sc, e);
    }
    sc.w.close();
}

fn draw_edge(sc: &mut Scene<'_, '_>, e: &EdgeView<'_>) {
    let (class, data_id, ast) = match e.kind {
        EdgeKind::Note(note) => (
            "relationship relationship-note".to_owned(),
            crate::layout::note_edge_id(&note.id),
            None,
        ),
        EdgeKind::Relation(r) => {
            let animation = if r.animate || r.animation.is_some() {
                format!(
                    " edge-animation-{}",
                    r.animation.as_deref().unwrap_or("fast")
                )
            } else {
                String::new()
            };
            (
                format!(
                    "relationship relationship-{}{}{animation}",
                    r.kind,
                    cls(&r.classes)
                ),
                r.id.clone(),
                Some(r.ast_id.clone()),
            )
        }
    };
    sc.w.open(
        "g",
        &[
            ("class", Some(s(class))),
            ("data-id", Some(s(data_id))),
            ("data-ast", ast.map(s)),
        ],
    );
    if let Some(route) = sc.edges.get(e.id.as_str()).copied()
        && route.points.len() > 1
        && let Some(edges) = &sc.paint.edges
    {
        let (start, end) = e.markers;
        // A self-loop keeps its rounded path whatever the curve.
        let curve = if e.source == e.target {
            Curve::Rounded
        } else {
            sc.p.curve
        };
        let path = route_path(&route.points, curve, marker_trim(start), marker_trim(end));
        let mut attrs = Attrs::new()
            .with("d", s(path.d.clone()))
            .with("stroke-dasharray", e.dotted.then(|| s(DASH)));
        match e.kind {
            EdgeKind::Note(_) => {
                attrs.set("aria-hidden", s("true"));
            }
            EdgeKind::Relation(r) => {
                let stroke = match r.kind.as_str() {
                    "include" => Some(edges.include.clone()),
                    "extend" => Some(edges.extend.clone()),
                    _ => None,
                };
                let source = sc.spoken_of(&r.source);
                let target = sc.spoken_of(&r.target);
                let relation = match (&r.label, &e.label) {
                    (Some(l), Some(_)) if r.kind == "association" && !l.is_empty() => format!(
                        "association {}",
                        sc.speak.speak(l, r.label_type.unwrap_or(LabelType::Text))
                    ),
                    _ => r.kind.clone(),
                };
                attrs.set("stroke", stroke.map(s));
                attrs.set(
                    "stroke-linecap",
                    (r.animate || r.animation.is_some()).then(|| s("round")),
                );
                attrs.set("role", s("img"));
                attrs.set(
                    "aria-label",
                    s(format!("{relation} from {source} to {target}")),
                );
            }
        }
        let animated = match e.kind {
            EdgeKind::Relation(r) => naiad_core::shared::document::animate_edge(
                &mut sc.w,
                r.animate,
                r.animation.as_deref(),
            ),
            EdgeKind::Note(_) => false,
        };
        let mut attrs = attrs.spread(&e.style.shape);
        if animated {
            // The moving dashes replace the line's own pattern and an author's, as in v12.
            attrs.set(
                "stroke-dasharray",
                s(naiad_core::shared::document::ANIMATED_DASH),
            );
            attrs.set("stroke-dashoffset", None);
        }
        let attrs = attrs.with("fill", s("none"));
        sc.w.outline("edge", "path", &attrs);
        let head = HeadPaint {
            line: Some(ink_of(e, edges)),
            hollow: edges.hollow.clone(),
            opacity: e.style.shape.get("opacity").cloned(),
        };
        marker(
            &mut sc.w,
            start,
            &End {
                x: path.sx,
                y: path.sy,
                dx: path.sdx,
                dy: path.sdy,
            },
            &head,
        );
        marker(
            &mut sc.w,
            end,
            &End {
                x: path.ex,
                y: path.ey,
                dx: path.edx,
                dy: path.edy,
            },
            &head,
        );
    }
    sc.w.close();
}

/// An edge's ink, shared by its line's heads and its label's border: an author's stroke, else
/// include's or extend's line colour, else the edge line.
fn ink_of(e: &EdgeView<'_>, edges: &EdgePaint) -> Value {
    let kind = match e.kind {
        EdgeKind::Relation(r) => r.kind.as_str(),
        EdgeKind::Note(_) => "",
    };
    e.style.shape.get("stroke").cloned().unwrap_or_else(|| {
        s(match kind {
            "include" => &edges.include,
            "extend" => &edges.extend,
            _ => &edges.line,
        })
    })
}

fn draw_edge_labels(sc: &mut Scene<'_, '_>) {
    if sc.paint.edge_label.is_none() {
        return;
    }
    sc.w.open("g", &[("class", Some(s("edgeLabels")))]);
    for e in &sc.p.edges {
        if let EdgeKind::Relation(r) = e.kind {
            draw_edge_label(sc, e, &r.id);
        }
    }
    sc.w.close();
}

/// A relationship's label as the shared tag: bordered in the line's own colour (an author's
/// stroke, else include's or extend's, else the edge line) and as large as the room the layout
/// gave it.
fn draw_edge_label(sc: &mut Scene<'_, '_>, e: &EdgeView<'_>, id: &str) {
    let Some(at) = sc.edges.get(e.id.as_str()).and_then(|r| r.label) else {
        return;
    };
    let Some(label) = e.label.as_ref().filter(|l| l.width != 0.0) else {
        return;
    };
    let Some((fill, text)) = sc.paint.edge_label.clone() else {
        return;
    };
    let Some(edges) = &sc.paint.edges else {
        return;
    };
    let stroke = ink_of(e, edges);
    let f = e.font.as_ref().map(|f| sc.font_of(f)).unwrap_or_default();
    let attrs = Attrs::new()
        .with("class", s("relationship-label"))
        .with("data-id", s(id))
        .with("fill", s(text))
        .spread(&f)
        .spread(&e.style.text);
    naiad_core::shared::graph::edge_label(
        &mut sc.w,
        label,
        (at.x, at.y),
        id,
        &naiad_core::shared::graph::TagPaint {
            fill: Some(s(fill)),
            stroke: Some(stroke),
            text: &attrs,
            patch: naiad_core::layout::units::PX_BUILDER.label_patch,
        },
    );
}

/// Draws the nodes; true when an icon actor's icon was not drawn.
fn draw_nodes(sc: &mut Scene<'_, '_>) -> bool {
    if sc.p.nodes.is_empty() {
        return false;
    }
    sc.w.open("g", &[("class", Some(s("nodes")))]);
    let mut counted = 0;
    let mut missed = 0;
    for view in &sc.p.nodes {
        match &view.kind {
            NodeKind::Actor(a) => {
                let slot = sc.paint.slot_of(counted);
                counted += 1;
                if draw_actor(sc, view, a, slot) {
                    missed += 1;
                }
            }
            NodeKind::UseCase(u) => {
                let slot = sc.paint.slot_of(counted);
                counted += 1;
                draw_use_case(sc, view, u, slot);
            }
            NodeKind::Note(note) => draw_note(sc, view, note),
            NodeKind::Json(j) => draw_json(sc, view, j),
        }
    }
    sc.w.close();
    missed > 0
}

/// The outline's fill and stroke: the slot's under `rotate`, else the role's; style wins.
fn shape_of(sc: &Scene<'_, '_>, role: &Role, slot: Option<&Slot>, style: &Attrs) -> Attrs {
    let tint = slot.filter(|_| sc.paint.rotate);
    Attrs::new()
        .with(
            "fill",
            s(tint
                .and_then(|t| t.fill.clone())
                .unwrap_or_else(|| role.fill.clone())),
        )
        .with(
            "stroke",
            s(tint.map_or_else(|| role.stroke.clone(), |t| t.stroke.clone())),
        )
        .with("stroke-width", n(SHAPE_STROKE))
        .spread(style)
}

/// Opens the group a node is drawn in, centred on its box.
fn open_node<'b>(
    sc: &mut Scene<'_, 'b>,
    layout_id: &str,
    classes: String,
    id: &str,
    ast: &str,
    name: String,
    slot: Option<&Slot>,
) -> Option<&'b LayoutModelNode> {
    let placed = sc.nodes.get(layout_id).copied()?;
    let attrs = Attrs::new()
        .with("class", s(classes))
        .with("data-id", s(id))
        .with("data-ast", s(ast))
        .with("data-color-id", slot.map(|x| s(&x.id)))
        .with("role", s("img"))
        .with("aria-label", s(name))
        .with("transform", s(translate(placed.x, placed.y)));
    sc.w.open("g", &attrs);
    Some(placed)
}

fn label_at(sc: &mut Scene<'_, '_>, label: &LabelBox, top: f64, attrs: &Attrs) {
    sc.w.label(label, 0.0, top + label.height / 2.0, attrs);
}

/// An actor: the glyph, the stereotype and the name under it. True when its icon was missed.
fn draw_actor(
    sc: &mut Scene<'_, '_>,
    view: &NodeView<'_>,
    v: &ActorView<'_>,
    slot: Option<Slot>,
) -> bool {
    let a = v.actor;
    let classes = format!(
        "node default usecase-actor usecase-actor-{}{}{}",
        a.kind,
        if a.business { " usecase-business" } else { "" },
        cls(&a.classes)
    );
    let variant = if a.kind == "normal" {
        String::new()
    } else {
        format!("{} ", a.kind)
    };
    let name = format!(
        "{}{variant}actor {}{}",
        if a.business { "business " } else { "" },
        sc.speak.speak(&a.label, a.label_type),
        a.stereotype
            .as_ref()
            .map(|st| format!(", stereotype {st}"))
            .unwrap_or_default()
    );
    let Some(placed) = open_node(sc, &view.id, classes, &a.id, &a.ast_id, name, slot.as_ref())
    else {
        return false;
    };
    let Some(role) = sc.paint.actor.clone() else {
        sc.w.close();
        return false;
    };
    let shape = shape_of(sc, &role, slot.as_ref(), &view.style.shape);
    let top = -placed.height / 2.0;
    sc.w.open(
        "g",
        &[
            (
                "class",
                Some(s(format!(
                    "usecase-actor-glyph {}",
                    glyphs::glyph_class(&a.kind)
                ))),
            ),
            ("data-id", Some(s(&a.id))),
            (
                "transform",
                Some(s(translate(
                    0.0,
                    top + v.glyph_top + px::GLYPH_HEIGHT / 2.0,
                ))),
            ),
        ],
    );
    let missed = draw_glyph(sc, &a.kind, &shape);
    if a.business {
        let [x1, y1, x2, y2] = glyphs::business_mark(&a.kind);
        let attrs = Attrs::new()
            .with(
                "class",
                s("usecase-business-marker usecase-actor-business-marker"),
            )
            .with(
                "d",
                s(PathBuilder::new().move_to(x1, y1).line_to(x2, y2).done()),
            )
            .with("fill", s("none"))
            .with("stroke", shape.get("stroke").cloned())
            .with("stroke-width", shape.get("stroke-width").cloned());
        sc.w.leaf("path", &attrs);
    }
    sc.w.close();
    if let Some(st) = &v.stereotype {
        let attrs = sc.text_attrs(
            &view.font,
            &view.style,
            "usecase-stereotype",
            &a.id,
            &role.text,
        );
        label_at(sc, st, top + v.stereotype_top, &attrs);
    }
    let attrs = sc.text_attrs(
        &view.font,
        &view.style,
        "actor-label usecase-actor-label",
        &a.id,
        &role.text,
    );
    label_at(sc, &v.label, top + v.label_top, &attrs);
    sc.w.close();
    missed
}

/// The glyph of an actor kind about (0, 0). True when an icon actor's icon was missed.
fn draw_glyph(sc: &mut Scene<'_, '_>, kind: &str, shape: &Attrs) -> bool {
    match kind {
        "hollow" => {
            let head = Attrs::new()
                .with("class", s("usecase-actor-hollow-head"))
                .with("cx", n(0.0))
                .with("cy", n(HOLLOW_HEAD.0))
                .with("r", n(HOLLOW_HEAD.1))
                .spread(shape)
                .with("fill", s("none"));
            sc.w.outline("node", "circle", &head);
            let body = Attrs::new()
                .with("class", s("usecase-actor-hollow-body"))
                .with("d", s(glyph_path(HOLLOW_BODY)))
                .spread(shape)
                .with("fill", s("none"));
            sc.w.outline("node", "path", &body);
            false
        }
        "awesome" => {
            let attrs = Attrs::new()
                .with("class", s("usecase-actor-awesome-silhouette"))
                .with("d", s(glyph_path(AWESOME_SILHOUETTE)))
                .spread(shape);
            sc.w.outline("node", "path", &attrs);
            false
        }
        "icon" => {
            let half = ICON_FRAME / 2.0;
            let attrs = Attrs::new()
                .with("class", s("usecase-actor-icon-frame"))
                .with("x", n(-half))
                .with("y", n(ICON_CENTRE_Y - half))
                .with("width", n(ICON_FRAME))
                .with("height", n(ICON_FRAME))
                .with("rx", n(ICON_RADIUS))
                .with("ry", n(ICON_RADIUS))
                .spread(shape);
            sc.w.outline("node", "rect", &attrs);
            // No icons extension: the frame alone.
            true
        }
        _ => {
            let attrs = Attrs::new()
                .with("class", s("usecase-actor-stick"))
                .with("d", s(glyph_path(STICK_FIGURE)))
                .spread(shape);
            sc.w.outline("node", "path", &attrs);
            false
        }
    }
}

/// A use case: the oval or box, a business oval's mark, the stereotype over the label.
fn draw_use_case(
    sc: &mut Scene<'_, '_>,
    view: &NodeView<'_>,
    v: &UseCaseView<'_>,
    slot: Option<Slot>,
) {
    let u = v.use_case;
    let classes = format!(
        "node default usecase-element usecase-{}{}{}",
        u.shape,
        if u.business { " usecase-business" } else { "" },
        cls(&u.classes)
    );
    let name = format!(
        "{}use case {}{}",
        if u.business { "business " } else { "" },
        sc.speak.speak(&u.label, u.label_type),
        u.stereotype
            .as_ref()
            .map(|st| format!(", stereotype {st}"))
            .unwrap_or_default()
    );
    let Some(placed) = open_node(sc, &view.id, classes, &u.id, &u.ast_id, name, slot.as_ref())
    else {
        return;
    };
    let Some(role) = sc.paint.usecase.clone() else {
        sc.w.close();
        return;
    };
    let shape = shape_of(sc, &role, slot.as_ref(), &view.style.shape);
    let business = v.oval && u.business;
    let rx = placed.width / 2.0;
    let ry = placed.height / 2.0;
    if v.oval {
        let attrs = Attrs::new()
            .with(
                "class",
                s(if business {
                    "basic label-container usecase-business-ellipse"
                } else {
                    "basic label-container"
                }),
            )
            .with("cx", n(0.0))
            .with("cy", n(0.0))
            .with("rx", n(rx))
            .with("ry", n(ry))
            .spread(&shape);
        sc.w.outline("node", "ellipse", &attrs);
    } else {
        let attrs = Attrs::new()
            .with("class", s("basic label-container"))
            .with("x", n(-rx))
            .with("y", n(-ry))
            .with("width", n(placed.width))
            .with("height", n(placed.height))
            .spread(&shape);
        sc.w.outline("node", "rect", &attrs);
    }
    if business {
        let sx = v.block.width / 2.0 + BUSINESS_INSET;
        let ex = rx - BUSINESS_INSET;
        let on_oval = |x: f64| ry * (1.0 - (x / rx).powi(2)).max(0.0).sqrt();
        let attrs = Attrs::new()
            .with("class", s("usecase-business-marker"))
            .with(
                "d",
                s(PathBuilder::new()
                    .move_to(sx, on_oval(sx))
                    .line_to(ex, -on_oval(ex))
                    .done()),
            )
            .with("fill", s("none"))
            .with("stroke", shape.get("stroke").cloned())
            .with(
                "stroke-width",
                Some(
                    view.style
                        .shape
                        .get("stroke-width")
                        .cloned()
                        .unwrap_or(n(BUSINESS_STROKE)),
                ),
            )
            .with("opacity", shape.get("opacity").cloned());
        sc.w.leaf("path", &attrs);
    }
    let top = -v.block.height / 2.0;
    if let Some(st) = &v.stereotype {
        let attrs = sc.text_attrs(
            &view.font,
            &view.style,
            "usecase-stereotype",
            &u.id,
            &role.text,
        );
        label_at(sc, st, top, &attrs);
    }
    let label_top = top
        + v.stereotype
            .as_ref()
            .map_or(0.0, |st| st.height + v.stereotype_gap);
    let attrs = sc.text_attrs(&view.font, &view.style, "usecase-label", &u.id, &role.text);
    label_at(sc, &v.label, label_top, &attrs);
    sc.w.close();
}

fn draw_note(sc: &mut Scene<'_, '_>, view: &NodeView<'_>, v: &NoteView<'_>) {
    let note = v.note;
    let target = sc.spoken_of(&note.target);
    let name = format!(
        "Note for {target}: {}",
        sc.speak.speak(&note.label, note.label_type)
    );
    let Some(placed) = open_node(
        sc,
        &view.id,
        "node default usecase-note".to_owned(),
        &note.id,
        &note.ast_id,
        name,
        None,
    ) else {
        return;
    };
    let Some(paint) = sc.paint.note.clone() else {
        sc.w.close();
        return;
    };
    let attrs = Attrs::new()
        .with("class", s("basic label-container outer-path"))
        .with("x", n(-placed.width / 2.0))
        .with("y", n(-placed.height / 2.0))
        .with("width", n(placed.width))
        .with("height", n(placed.height))
        .with("fill", s(&paint.fill))
        .with("stroke", s(&paint.stroke))
        .with("stroke-width", n(NOTE_STROKE))
        .spread(&view.style.shape);
    sc.w.outline("node", "rect", &attrs);
    let attrs = sc.text_attrs(&view.font, &view.style, "noteLabel", &note.id, &paint.text);
    sc.w.label(&v.label, 0.0, 0.0, &attrs);
    sc.w.close();
}

fn cell(sc: &mut Scene<'_, '_>, class: &str, rect: (f64, f64, f64, f64), shape: &Attrs) {
    let attrs = Attrs::new()
        .with("class", s(class))
        .with("x", n(rect.0))
        .with("y", n(rect.1))
        .with("width", n(rect.2))
        .with("height", n(rect.3))
        .spread(shape);
    sc.w.outline("part", "rect", &attrs);
}

/// A JSON table: the border, the title cell, then a key and a value cell per row.
fn draw_json(sc: &mut Scene<'_, '_>, view: &NodeView<'_>, v: &JsonView<'_>) {
    let t = v.table;
    let rows = t
        .rows
        .iter()
        .map(|r| format!("{}: {}", r.accessible_key, r.value))
        .collect::<Vec<_>>()
        .join("; ");
    let name = if rows.is_empty() {
        t.id.clone()
    } else {
        format!("{}: {rows}", t.id)
    };
    let Some(placed) = open_node(
        sc,
        &view.id,
        format!("node default usecase-json-table{}", cls(&t.classes)),
        &t.id,
        &t.ast_id,
        name,
        None,
    ) else {
        return;
    };
    let Some(paint) = sc.paint.json.clone() else {
        sc.w.close();
        return;
    };
    let shape = Attrs::new()
        .with("fill", s(&paint.fill))
        .with("stroke", s(&paint.stroke))
        .with("stroke-width", n(JSON_STROKE))
        .spread(&view.style.shape);
    let left = -placed.width / 2.0;
    let top = -placed.height / 2.0;
    let border = Attrs::new()
        .with("class", s("label-container usecase-json-border"))
        .with("x", n(left))
        .with("y", n(top))
        .with("width", n(placed.width))
        .with("height", n(placed.height))
        .spread(&shape);
    sc.w.outline("node", "rect", &border);
    let inner = placed.width - 2.0 * v.border;
    let x0 = left + v.border;
    sc.w.open("g", &[("class", Some(s("usecase-json-table-grid")))]);
    cell(
        sc,
        "usecase-json-cell usecase-json-title-cell",
        (x0, top + v.border, inner, v.title_height),
        &shape,
    );
    let ink = |sc: &mut Scene<'_, '_>, class: &str| {
        sc.text_attrs(&view.font, &view.style, class, &t.id, &paint.text)
    };
    let a = ink(sc, "usecase-json-title");
    sc.w.label(&v.title, 0.0, top + v.border + v.title_height / 2.0, &a);
    for row in &v.rows {
        let y = top + row.top;
        let cy = y + row.height / 2.0;
        sc.w.open("g", &[("class", Some(s("usecase-json-row")))]);
        cell(
            sc,
            "usecase-json-cell usecase-json-key-cell",
            (x0, y, v.key_width, row.height),
            &shape,
        );
        cell(
            sc,
            "usecase-json-cell usecase-json-value-cell",
            (x0 + v.key_width, y, v.value_width, row.height),
            &shape,
        );
        let a = ink(sc, "usecase-json-key");
        sc.w.label(&row.key, x0 + v.key_width / 2.0, cy, &a);
        let a = ink(sc, "usecase-json-value");
        sc.w.label(&row.value, x0 + v.key_width + v.value_width / 2.0, cy, &a);
        sc.w.close();
    }
    sc.w.close();
    sc.w.close();
}
