// Ported from @mermaid-js/diagram-agentflow 13.0.0-alpha.1, `src/render/render.ts`,
// `src/render/paint.ts` and `src/render/slots.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes a laid-out agentflow's `<svg>` document, keeping v12's classes: flows as
//! `g.cluster.flow-cluster`, edges as `path.flowchart-link` with inline arrowheads, vertices
//! as `g.node.default.af-kind-<kind>`, a collapsed flow as a `g.node` card, and the
//! front-matter title as `text.agentflowTitleText`.

mod shapes;

use std::collections::HashMap;

use naiad_core::Diagnostic;
use naiad_core::layout::units::PX_PROFILE;
use naiad_core::layout::{LayoutModel, LayoutModelEdge, LayoutModelGroup, LayoutModelNode};
use naiad_core::svg::{Attrs, SvgWriter, Value, check_link_target, check_url, translate};
use naiad_core::text::{Font, LabelBox, Measurer, layout_label};
use naiad_core::theme::Theme;

use crate::config::AgentflowConfig;
use crate::layout::shapes::metrics;
use crate::layout::{AgentflowLayout, EdgeView, GroupView, Prepared, View};
use crate::model::AgentflowModel;
use naiad_core::shared::arrowheads::{End, Heads, arrowheads, marker, marker_trim};
use naiad_core::shared::route::{Curve, route_path};
use shapes::{draw_card_trim, draw_shape, uses_plain};

/// v12's frame stroke width.
const FRAME_WIDTH: f64 = 0.75;
/// v12's `.agentflowTitleText`: 18 px.
const TITLE_SIZE: f64 = 18.0;
const DOTTED: &str = "2";

fn cls(names: &[String]) -> String {
    let mut out = String::new();
    for n in names {
        let c: String = n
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

fn s(v: impl Into<String>) -> Value {
    Value::Str(v.into())
}

fn n(v: f64) -> Value {
    Value::Num(v)
}

/// How a render runs.
pub struct RenderContext<'a> {
    /// The theme the styles come from.
    pub theme: &'a Theme,
    /// The config.
    pub config: &'a AgentflowConfig,
    /// The SVG element's id, which scopes the styles.
    pub id: &'a str,
    /// What measures the title.
    pub measurer: &'a dyn Measurer,
}

struct NodePaint {
    font: String,
    font_size: String,
    fill: String,
    stroke: String,
    plain_stroke: Option<String>,
    text: String,
    stroke_width: String,
    line: String,
    arrow: String,
    shadow: Option<String>,
}

struct Palette {
    border: Vec<String>,
    bkg: Vec<String>,
}

struct Paint {
    heads: Heads,
    node: NodePaint,
    frame: Option<(String, String)>,
    card: Option<(String, String)>,
    palette: Option<Palette>,
    edge_label: Option<(String, String)>,
    title: Option<String>,
}

/// The paints of one render, in the order their aliases are declared.
fn paints(theme: &Theme, prepared: &Prepared<'_>, titled: bool) -> Paint {
    let heads = arrowheads(theme);
    let node = NodePaint {
        font: theme.font(),
        font_size: theme.length("fontSize"),
        fill: theme.color("mainBkg"),
        stroke: theme.outline("nodeBorder"),
        plain_stroke: (theme.gradient() && prepared.nodes.iter().any(|v| uses_plain(&v.shape)))
            .then(|| theme.color("nodeBorder")),
        text: theme.color("nodeTextColor"),
        stroke_width: theme.length("strokeWidth"),
        line: theme.color("lineColor"),
        arrow: theme.color("arrowheadColor"),
        shadow: (theme.value("dropShadow") != "none").then(|| theme.filter("dropShadow")),
    };
    let frame = (!prepared.groups.is_empty())
        .then(|| (theme.outline("nodeBorder"), theme.color("titleColor")));
    let card = prepared
        .nodes
        .iter()
        .any(|v| v.shape == "collapsedGroup")
        .then(|| {
            (
                theme.color("flowContainerStroke"),
                theme.color("nodeBorder"),
            )
        });
    let border = theme.palette("borderColorArray");
    let palette = (!border.is_empty()).then(|| Palette {
        border,
        bkg: theme.palette("bkgColorArray"),
    });
    let edge_label = prepared.edges.iter().any(|e| e.label.width > 0.0).then(|| {
        (
            theme.color("agentflowEdgeLabelBackground"),
            theme.color("agentflowEdgeLabelColor"),
        )
    });
    let title = titled.then(|| theme.color("textColor"));
    Paint {
        heads,
        node,
        frame,
        card,
        palette,
        edge_label,
        title,
    }
}

/// A palette slot's tint.
struct Slot {
    id: String,
    stroke: String,
    fill: Option<String>,
}

/// Slots the kinds hold; flows cycle the ones after them.
const KIND_COUNT: usize = 7;

/// Fixed slot per kind (v12 `KIND_SLOT`).
fn kind_slot(kind: &str) -> usize {
    match kind {
        "tool" => 0,
        "decision" => 2,
        "input" => 3,
        "refdoc" => 4,
        "connector" => 5,
        "action" => 6,
        _ => 1,
    }
}

/// The tint of palette slot `slot`: the border `border[slot mod length]`, the fill
/// `bkg[slot mod its length]`.
fn tint(p: &Palette, slot: usize) -> Slot {
    let i = slot % p.border.len();
    Slot {
        id: format!("color-{i}"),
        stroke: p.border[i].clone(),
        fill: (!p.bkg.is_empty()).then(|| p.bkg[slot % p.bkg.len()].clone()),
    }
}

/// The `n`th flow's tint: `7 + n mod (length − 7)`, wrapped to the border palette's length.
fn flow_tint(p: &Palette, order: usize) -> Slot {
    let len = p.border.len();
    let cycle = len.saturating_sub(KIND_COUNT).max(1);
    tint(p, (KIND_COUNT + order % cycle) % len)
}

/// Each flow's number in declaration order: a pre-order walk of the containment forest, roots
/// and children in the model's order. Hidden flows are numbered too.
fn flow_order(model: &AgentflowModel) -> HashMap<String, usize> {
    let mut children: HashMap<&str, Vec<&str>> = HashMap::new();
    for f in &model.flows {
        if let Some(p) = &f.parent {
            children.entry(p).or_default().push(&f.id);
        }
    }
    let mut order: HashMap<String, usize> = HashMap::new();
    for f in &model.flows {
        if f.parent.is_some() {
            continue;
        }
        let mut stack = vec![f.id.as_str()];
        while let Some(id) = stack.pop() {
            if order.contains_key(id) {
                continue;
            }
            let next = order.len();
            order.insert(id.to_owned(), next);
            if let Some(kids) = children.get(id) {
                stack.extend(kids.iter().rev());
            }
        }
    }
    for f in &model.flows {
        if !order.contains_key(&f.id) {
            let next = order.len();
            order.insert(f.id.clone(), next);
        }
    }
    order
}

/// The front-matter title: its label and centre.
struct Title {
    label: LabelBox,
    x: f64,
    y: f64,
}

struct Scene<'a, 'b> {
    w: SvgWriter,
    layout: &'b LayoutModel,
    prepared: &'b Prepared<'a>,
    ctx: &'b RenderContext<'b>,
    paint: Paint,
    order: HashMap<String, usize>,
    nodes: HashMap<&'b str, &'b LayoutModelNode>,
    edges: HashMap<&'b str, &'b LayoutModelEdge>,
    groups: HashMap<&'b str, &'b LayoutModelGroup>,
    warnings: &'b mut Vec<Diagnostic>,
}

impl Scene<'_, '_> {
    /// A flow's tint, or a collapsed card's, under a palette.
    fn flow_slot(&self, id: &str) -> Option<Slot> {
        let p = self.paint.palette.as_ref()?;
        let n = *self.order.get(id)?;
        Some(flow_tint(p, n))
    }
}

/// Writes the whole `<svg>` document for a laid-out agentflow.
pub fn render_agentflow(
    model: &AgentflowModel,
    laid: &AgentflowLayout<'_>,
    ctx: &RenderContext<'_>,
    warnings: &mut Vec<Diagnostic>,
) -> String {
    let prepared = &laid.flow;
    let title = title_of(model, laid, ctx);
    let paint = paints(ctx.theme, prepared, title.is_some());
    let mut sc = Scene {
        w: SvgWriter::with_line_hops(ctx.theme.line_hops()),
        layout: &laid.model,
        prepared,
        ctx,
        paint,
        order: flow_order(model),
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
            .map(|b| (b.id.as_str(), b))
            .collect(),
        groups: laid
            .model
            .groups
            .iter()
            .map(|b| (b.id.as_str(), b))
            .collect(),
        warnings,
    };
    open_root(&mut sc, model, title.as_ref());
    if sc.paint.frame.is_some() {
        draw_frames(&mut sc);
    }
    let edge_paths = Attrs::new()
        .with("class", s("edgePaths"))
        .with("fill", s("none"))
        .with("stroke", s(sc.paint.node.line.clone()))
        .with("stroke-width", s(sc.paint.node.stroke_width.clone()))
        .with("stroke-linecap", s("round"));
    sc.w.open("g", &edge_paths);
    for e in &prepared.edges {
        draw_edge(&mut sc, e);
    }
    sc.w.close();
    sc.w.open("g", &[("class", Some(s("edgeLabels")))]);
    if sc.paint.edge_label.is_some() {
        for e in &prepared.edges {
            draw_edge_label(&mut sc, e);
        }
    }
    sc.w.close();
    let mut tips: HashMap<&str, &str> = HashMap::new();
    for (id, tip) in &model.tooltips {
        tips.insert(id, tip);
    }
    sc.w.open(
        "g",
        &[
            ("class", Some(s("nodes"))),
            ("fill", Some(s(sc.paint.node.text.clone()))),
        ],
    );
    for view in &prepared.nodes {
        draw_node(&mut sc, view, tips.get(view.id.as_str()).copied());
    }
    sc.w.close();
    if let (Some(title), Some(ink)) = (&title, sc.paint.title.clone()) {
        let attrs = Attrs::new()
            .with("class", s("agentflowTitleText"))
            .with("fill", s(ink))
            .with("font-size", n(TITLE_SIZE));
        sc.w.label(&title.label, title.x, title.y, &attrs);
    }
    sc.w.close();
    sc.w.finish()
}

/// The title: `agentflow.titleTopMargin` from its baseline up to the top of the layout's
/// box, centred on it; none for an empty one.
fn title_of(
    model: &AgentflowModel,
    laid: &AgentflowLayout<'_>,
    ctx: &RenderContext<'_>,
) -> Option<Title> {
    let text = naiad_core::preprocess::js_trim(model.title.as_deref()?);
    if text.is_empty() {
        return None;
    }
    let font = Font {
        family: ctx.theme.value("fontFamily"),
        size: TITLE_SIZE,
        weight: 400,
    };
    let label = layout_label(text, &font, f64::INFINITY, ctx.measurer);
    let top = -laid.flow.title_top_margin - label.baseline;
    Some(Title {
        x: laid.model.width / 2.0,
        y: top + label.height / 2.0,
        label,
    })
}

/// The drawn box: the layout's, grown to hold the title and the padding around it.
fn view_box(sc: &Scene<'_, '_>, title: Option<&Title>) -> [f64; 4] {
    let width = sc.layout.width.ceil().max(1.0);
    let height = sc.layout.height.ceil().max(1.0);
    let Some(title) = title else {
        return [0.0, 0.0, width, height];
    };
    let pad = sc.prepared.graph.diagram_padding.unwrap_or(0.0);
    let half = title.label.width / 2.0;
    let x0 = 0f64.min(title.x - half - pad).floor();
    let y0 = 0f64.min(title.y - title.label.height / 2.0 - pad).floor();
    let x1 = width.max(title.x + half + pad).ceil();
    [x0, y0, x1 - x0, height - y0]
}

fn open_root(sc: &mut Scene<'_, '_>, model: &AgentflowModel, title: Option<&Title>) {
    let font = sc.paint.node.font.clone();
    let font_size = sc.paint.node.font_size.clone();
    let view_box = view_box(sc, title);
    naiad_core::svg::open_root(
        &mut sc.w,
        &naiad_core::svg::Root {
            class: "mermaid-agentflow",
            roledescription: "agentflow",
            view_box,
            use_max_width: sc.ctx.config.use_max_width(),
            id: sc.ctx.id,
            title: naiad_core::preprocess::js_trim(&model.acc_title),
            desc: naiad_core::preprocess::js_trim(&model.acc_descr),
            theme: sc.ctx.theme,
            font_family: &font,
            font_size: Some(&font_size),
        },
    );
}

/// Each expanded flow, outermost first: v12's frame (rx 10, 0.75 px, unfilled), its stroke
/// `nodeBorder` or its palette slot; the title `subGraphTitleMargin.top` below the frame's top.
fn draw_frames(sc: &mut Scene<'_, '_>) {
    let (stroke, text) = sc.paint.frame.clone().unwrap_or_default();
    let title_pad = PX_PROFILE.builder.title_pad;
    sc.w.open("g", &[("class", Some(s("clusters")))]);
    for g in &sc.prepared.groups {
        let Some(&b) = sc.groups.get(g.id.as_str()) else {
            continue;
        };
        let slot = sc.flow_slot(&g.id);
        let top = b.y - b.height / 2.0;
        let head = Attrs::new()
            .with(
                "class",
                s(format!("cluster flow-cluster{}", cls(&g.classes))),
            )
            .with("data-id", s(g.id.clone()))
            .with("data-ast", s(g.ast.clone()))
            .with("data-color-id", slot.as_ref().map(|x| s(x.id.clone())));
        sc.w.open("g", &head);
        // The author's `style` / `classDef` still wins over the palette.
        let rect = Attrs::new()
            .with("x", n(b.x - b.width / 2.0))
            .with("y", n(top))
            .with("width", n(b.width))
            .with("height", n(b.height))
            .with("rx", n(metrics::FLOW_RADIUS))
            .with(
                "fill",
                s(slot
                    .as_ref()
                    .and_then(|x| x.fill.clone())
                    .unwrap_or_else(|| "none".into())),
            )
            .with(
                "stroke",
                s(slot
                    .as_ref()
                    .map_or_else(|| stroke.clone(), |x| x.stroke.clone())),
            )
            .with("stroke-width", n(FRAME_WIDTH))
            .with("filter", sc.paint.node.shadow.clone().map(Value::Str))
            .spread(&g.style.shape);
        sc.w.outline("group", "rect", &rect);
        let y = top + sc.prepared.title_margin.0 + title_pad / 2.0;
        draw_frame_title(sc, g, &text, b.title.x, y);
        sc.w.close();
    }
    sc.w.close();
}

fn draw_frame_title(sc: &mut Scene<'_, '_>, g: &GroupView<'_>, text: &str, x: f64, top: f64) {
    let ink = g.style.shape.str("fill").and_then(|f| sc.ctx.theme.ink(f));
    let label = Attrs::new()
        .with("class", s("cluster-label"))
        .with(
            "fill",
            s(ink.map_or_else(|| text.to_owned(), str::to_owned)),
        )
        .spread(&g.style.text);
    sc.w.label(&g.label, x, top + g.label.height / 2.0, &label);
}

fn animated(e: &crate::model::Edge) -> bool {
    e.animate == Some(true) || e.animation.is_some()
}

fn edge_class(e: &crate::model::Edge) -> String {
    let pattern = if e.stroke == "dotted" {
        "dotted"
    } else {
        "solid"
    };
    let animation = if animated(e) {
        format!(
            " edge-animation-{}",
            e.animation.as_deref().unwrap_or("fast")
        )
    } else {
        String::new()
    };
    format!(
        "flowchart-link edge-thickness-normal edge-pattern-{pattern}{animation}{}",
        cls(&e.classes)
    )
}

/// One edge: its `path` and its arrowhead after it.
fn draw_edge(sc: &mut Scene<'_, '_>, e: &EdgeView<'_>) {
    let Some(route) = sc.edges.get(e.id.as_str()) else {
        return;
    };
    if route.points.len() < 2 {
        return;
    }
    let edge = e.edge;
    let curve = if e.source == e.target {
        Curve::Rounded
    } else {
        e.curve
    };
    let heads = sc.paint.heads;
    let path = route_path(
        &route.points,
        curve,
        marker_trim(e.start, &heads),
        marker_trim(e.end, &heads),
    );
    let dotted = edge.stroke == "dotted";
    let animated = animated(edge);
    if animated {
        // The `<animate>` needs an element to move that holds the line and its heads.
        sc.w.open("g", &[]);
        naiad_core::shared::document::animate_edge(
            &mut sc.w,
            edge.animate == Some(true),
            edge.animation.as_deref(),
        );
    }
    let mut attrs = Attrs::new()
        .with("class", s(edge_class(edge)))
        .with("data-id", s(edge.id.clone()))
        .with("data-ast", s(edge.ast.clone()))
        .with("d", s(path.d.clone()))
        .with("stroke-dasharray", dotted.then(|| s(DOTTED)))
        // v12 drew dotted edges with butt caps; animated edges keep round ones.
        .with("stroke-linecap", (dotted && !animated).then(|| s("butt")))
        .spread(&e.style.shape);
    if animated {
        // The moving dashes replace the edge's own pattern and any `linkStyle` one, as in v12.
        // The offset is inherited from the group, so the line sets none.
        attrs.set(
            "stroke-dasharray",
            s(naiad_core::shared::document::ANIMATED_DASH),
        );
        attrs.set("stroke-dashoffset", None);
    }
    let attrs = attrs.with("fill", s("none"));
    sc.w.outline("edge", "path", &attrs);
    // The head fades with its line: opacity, and stroke-opacity as the head's fill-opacity.
    let head_paint = Attrs::new()
        .with(
            "fill",
            s(e.style
                .shape
                .str("stroke")
                .map_or_else(|| sc.paint.node.arrow.clone(), str::to_owned)),
        )
        .with("opacity", e.style.shape.get("opacity").cloned())
        .with("fill-opacity", e.style.shape.get("stroke-opacity").cloned());
    marker(
        &mut sc.w,
        e.start,
        &End {
            x: path.sx,
            y: path.sy,
            dx: path.sdx,
            dy: path.sdy,
        },
        &head_paint,
        &heads,
        true,
    );
    marker(
        &mut sc.w,
        e.end,
        &End {
            x: path.ex,
            y: path.ey,
            dx: path.edx,
            dy: path.edy,
        },
        &head_paint,
        &heads,
        true,
    );
    if animated {
        sc.w.close();
    }
}

fn draw_edge_label(sc: &mut Scene<'_, '_>, e: &EdgeView<'_>) {
    let Some(at) = sc.edges.get(e.id.as_str()).and_then(|r| r.label) else {
        return;
    };
    if e.label.width == 0.0 {
        return;
    }
    let (fill, text) = sc.paint.edge_label.clone().unwrap_or_default();
    let stroke = e
        .style
        .shape
        .get("stroke")
        .cloned()
        .unwrap_or_else(|| s(sc.paint.node.line.clone()));
    let label = Attrs::new().with("fill", s(text)).spread(&e.style.text);
    naiad_core::shared::graph::edge_label(
        &mut sc.w,
        &e.label,
        (at.x, at.y),
        &e.edge.id,
        &naiad_core::shared::graph::TagPaint {
            fill: Some(s(fill)),
            stroke: Some(stroke),
            text: &label,
            patch: naiad_core::layout::units::PX_BUILDER.label_patch,
        },
    );
}

/// A vertex (`g.node.default.af-kind-<kind>`) or a collapsed flow's card (`g.node`).
fn draw_node(sc: &mut Scene<'_, '_>, view: &View<'_>, tip: Option<&str>) {
    let Some(&b) = sc.nodes.get(view.id.as_str()) else {
        return;
    };
    let v = view.vertex;
    let is_card = view.shape == "collapsedGroup";
    let slot = if is_card {
        sc.flow_slot(&view.id)
    } else {
        match (&sc.paint.palette, v) {
            (Some(p), Some(v)) => Some(tint(p, kind_slot(&v.kind))),
            _ => None,
        }
    };
    let class = if is_card {
        "node".to_owned()
    } else {
        format!(
            "node default af-kind-{}",
            v.map_or("task", |v| v.kind.as_str())
        )
    };
    let head = Attrs::new()
        .with("class", s(format!("{class}{}", cls(&view.classes))))
        .with("data-id", s(view.id.clone()))
        .with("data-ast", s(view.ast.clone()))
        .with(
            "data-color-id",
            if is_card {
                slot.as_ref().map(|x| s(x.id.clone()))
            } else {
                None
            },
        )
        .with("transform", s(translate(b.x, b.y)));
    sc.w.open("g", &head);
    if let Some(tip) = tip {
        sc.w.open("title", &[]);
        sc.w.text(tip);
        sc.w.close();
    }
    let href = v.and_then(|v| v.link.as_deref()).and_then(|l| {
        check_url(
            l,
            sc.ctx.theme.security_level(),
            sc.ctx.theme.link_schemes(),
            sc.warnings,
        )
    });
    if let Some(href) = &href {
        let target = check_link_target(v.and_then(|v| v.link_target.as_deref()), sc.warnings);
        sc.w.open(
            "a",
            &[
                ("href", Some(s(href.clone()))),
                ("target", target.map(Value::Str)),
            ],
        );
    }
    let outline = Attrs::new()
        .with(
            "fill",
            s(slot
                .as_ref()
                .and_then(|x| x.fill.clone())
                .unwrap_or_else(|| sc.paint.node.fill.clone())),
        )
        .with(
            "stroke",
            s(slot
                .as_ref()
                .map_or_else(|| sc.paint.node.stroke.clone(), |x| x.stroke.clone())),
        )
        .with("stroke-width", s(sc.paint.node.stroke_width.clone()))
        .with("filter", sc.paint.node.shadow.clone().map(Value::Str))
        .spread(&view.style.shape);
    // Inner lines follow the outline; the refdoc's rule is plain under the gradient.
    let mut line = Attrs::new()
        .with("stroke", outline.get("stroke").cloned())
        .with("stroke-width", outline.get("stroke-width").cloned());
    if let Some(plain) = &sc.paint.node.plain_stroke
        && line.str("stroke") == Some(sc.paint.node.stroke.as_str())
        && uses_plain(&view.shape)
    {
        line.set("stroke", s(plain.clone()));
    }
    draw_shape(
        &mut sc.w,
        &view.shape,
        view.w,
        view.h,
        &outline,
        &line,
        &sc.prepared.pads,
    );
    // A card's separator (`flowContainerStroke`) and dots (`nodeBorder`, with the shadow).
    if is_card && let Some((separator, dots)) = sc.paint.card.clone() {
        let sep = Attrs::new().with("stroke", s(separator));
        let dots = Attrs::new()
            .with("fill", s(dots))
            .with("filter", sc.paint.node.shadow.clone().map(Value::Str));
        draw_card_trim(&mut sc.w, view.w, view.h, &sep, &dots);
    }
    let ink = view
        .style
        .shape
        .str("fill")
        .and_then(|f| sc.ctx.theme.ink(f))
        .map(s);
    let label = Attrs::new().with("fill", ink).spread(&view.style.text);
    sc.w.label(&view.label, 0.0, view.dy, &label);
    if href.is_some() {
        sc.w.close();
    }
    sc.w.close();
}
