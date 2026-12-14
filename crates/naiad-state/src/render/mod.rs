// Ported from @mermaid-js/diagram-state 13.0.0-beta.6, `src/render/render.ts` and
// `src/render/shapes.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a laid-out state diagram: composites and regions, the
//! transitions, their labels, then the states and notes.

use std::collections::HashMap;

use naiad_core::Diagnostic;
use naiad_core::layout::{LayoutModelEdge, LayoutModelGroup, LayoutModelNode};
use naiad_core::preprocess::js_trim;
use naiad_core::svg::{
    Attrs, SecurityLevel, SvgWriter, Value, check_link_target, check_url, translate,
};
use naiad_core::theme::Theme;

use crate::config::StateConfig;
use crate::layout::{
    DESC_GAP, EdgeView, GroupView, NodeView, Prepared, STATE_PAD, Shape, StateLayout,
};
use crate::model::{Link, StateModel};
use naiad_core::shared::arrowheads::{
    End, Heads as Head, arrowheads as arrowhead, marker, marker_trim,
};
use naiad_core::shared::graph::{TagPaint, edge_label};
use naiad_core::shared::route::{Curve, route_path};
use naiad_core::shared::shapes::kit::draw_poly;

// v12 `.note-edge { stroke-dasharray: 5 }` and `rect.divider { stroke-dasharray: 10,10 }`.
const NOTE_DASH: &str = "5";
const DIVIDER_DASH: &str = "10 10";
// v12's state corner radius.
const STATE_RADIUS: f64 = 5.0;
// v12 `stateEnd`: the ring and the dot are drawn 2 wide; the dot's diameter is 5/14 of the
// ring's.
const END_STROKE: f64 = 2.0;
const END_DOT: f64 = 5.0 / 14.0;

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

#[derive(Clone)]
struct Slot {
    id: String,
    stroke: String,
    fill: Option<String>,
}

struct CompositePaint {
    title: String,
    body: String,
    alt: String,
    text: String,
    radius: f64,
}

struct NotePaint {
    fill: String,
    stroke: String,
    text: String,
}

struct Paint {
    head: Head,
    /// The rounding of a choice's tips (`stateChoiceRadius`).
    choice_radius: f64,
    font: String,
    font_size: String,
    stroke_width: String,
    fill: String,
    border: String,
    plain_border: String,
    text: String,
    transition: String,
    line: String,
    line_outline: String,
    arrow: String,
    shadow: Option<String>,
    composite: Option<CompositePaint>,
    note: Option<NotePaint>,
    edge_label: Option<(String, String)>,
    slots: HashMap<String, Slot>,
}

/// Whether a state has a class or a style, other than one whose every declaration the style
/// check dropped (a misspelt colour, #1195). `declares` holds the classes that have
/// declarations.
fn is_styled(st: &crate::model::State, declares: &[&str], p: &Prepared<'_>) -> bool {
    if st.classes.is_empty() && st.styles.is_empty() {
        return false;
    }
    let given = !st.styles.is_empty() || st.classes.iter().any(|c| declares.contains(&c.as_str()));
    let kept = p
        .nodes
        .iter()
        .find(|v| v.id == st.id)
        .map(|v| &v.style)
        .or_else(|| p.groups.iter().find(|g| g.id == st.id).map(|g| &g.style));
    let Some(kept) = kept.filter(|_| given) else {
        return true;
    };
    !kept.shape.is_empty() || !kept.text.is_empty()
}

/// Per-composite palette colour (v12 `colorSlotFor`): on only when the theme carries a
/// `borderColorArray` and `stateCompositePalette` is not `false`. Each composite takes the next slot in declaration order; a styled one
/// spends its slot but is not painted; its regions share its slot.
fn palette_slots(theme: &Theme, model: &StateModel, p: &Prepared<'_>) -> HashMap<String, Slot> {
    let mut slots = HashMap::new();
    // Composites take the box colours where the theme turns the palette off (D909).
    if theme.value("stateCompositePalette") == "false" {
        return slots;
    }
    let palette = naiad_core::shared::document::palette_slots(theme, false);
    let declares: Vec<&str> = model
        .classes
        .iter()
        .filter(|c| !c.styles.is_empty())
        .map(|c| c.id.as_str())
        .collect();
    let mut next = 0;
    for st in &model.states {
        if st.kind != "composite" {
            continue;
        }
        let Some(t) = palette.slot(next) else {
            return slots;
        };
        next += 1;
        if is_styled(st, &declares, p) {
            continue;
        }
        let tint = Slot {
            id: t.id,
            stroke: t.stroke,
            fill: t.fill,
        };
        if let Some((_, regions)) = p.regions.iter().find(|(c, _)| *c == st.id) {
            for r in regions {
                slots.insert(r.clone(), tint.clone());
            }
        }
        slots.insert(st.id.clone(), tint);
    }
    slots
}

/// Every theme variable the body uses, looked up before the root is written.
fn paints(theme: &Theme, model: &StateModel, p: &Prepared<'_>) -> Paint {
    let head = arrowhead(theme);
    let font = theme.font();
    let font_size = theme.length("fontSize");
    let stroke_width = theme.length("strokeWidth");
    let fill = theme.color("stateBkg");
    let border = theme.outline("nodeBorder");
    let plain_border = theme.color("nodeBorder");
    let text = theme.color("stateLabelColor");
    let transition = theme.color("transitionColor");
    let line = theme.color("lineColor");
    let line_outline = theme.outline("lineColor");
    let arrow = theme.color("arrowheadColor");
    let shadow = (theme.value("dropShadow") != "none").then(|| theme.filter("dropShadow"));
    let composite = (!p.groups.is_empty()).then(|| CompositePaint {
        title: theme.color("compositeTitleBackground"),
        body: theme.color("compositeBackground"),
        alt: theme.color("altBackground"),
        text: theme.color("compositeTitleColor"),
        radius: theme.number("radius"),
    });
    let note = p
        .nodes
        .iter()
        .any(|v| v.shape == Shape::Note)
        .then(|| NotePaint {
            fill: theme.color("noteBkgColor"),
            stroke: theme.outline("noteBorderColor"),
            text: theme.color("noteTextColor"),
        });
    let edge_label = p.edges.iter().any(|e| e.label.width > 0.0).then(|| {
        (
            theme.color("stateEdgeLabelBackground"),
            theme.color("transitionLabelColor"),
        )
    });
    Paint {
        head,
        choice_radius: theme.number("stateChoiceRadius"),
        font,
        font_size,
        stroke_width,
        fill,
        border,
        plain_border,
        text,
        transition,
        line,
        line_outline,
        arrow,
        shadow,
        composite,
        note,
        edge_label,
        slots: palette_slots(theme, model, p),
    }
}

/// How a render runs.
pub struct RenderContext<'a> {
    /// The theme the styles come from.
    pub theme: &'a Theme,
    /// The `state` config section.
    pub config: &'a StateConfig,
    /// The SVG element's id, which scopes the styles.
    pub id: &'a str,
    /// How links are checked.
    pub security_level: SecurityLevel,
    /// Extra URL schemes allowed in links.
    pub link_schemes: Option<&'a [String]>,
    /// Measures the title.
    pub measurer: &'a dyn naiad_core::text::Measurer,
}

struct Scene<'a, 'b> {
    w: SvgWriter,
    laid: &'b StateLayout<'a>,
    ctx: &'b RenderContext<'b>,
    paint: Paint,
    warnings: &'b mut Vec<Diagnostic>,
    /// The engine's boxes and routes by id, as upstream's maps find them.
    nodes: HashMap<&'b str, &'b LayoutModelNode>,
    groups: HashMap<&'b str, &'b LayoutModelGroup>,
    edges: HashMap<&'b str, &'b LayoutModelEdge>,
}

/// Writes the whole `<svg>` document for a laid-out state diagram.
pub fn render_state(
    model: &StateModel,
    laid: &StateLayout<'_>,
    ctx: &RenderContext<'_>,
    warnings: &mut Vec<Diagnostic>,
) -> String {
    let p = &laid.state;
    let paint = paints(ctx.theme, model, p);
    let mut sc = Scene {
        w: SvgWriter::with_line_hops(ctx.theme.line_hops()),
        laid,
        ctx,
        paint,
        warnings,
        nodes: laid
            .model
            .nodes
            .iter()
            .map(|b| (b.id.as_str(), b))
            .collect(),
        groups: laid
            .model
            .groups
            .iter()
            .map(|b| (b.id.as_str(), b))
            .collect(),
        edges: laid
            .model
            .edges
            .iter()
            .map(|r| (r.id.as_str(), r))
            .collect(),
    };
    // v12's `statediagramTitleText`: 18 px in `textColor`, `titleTopMargin` above the drawing
    // (D652).
    let title = naiad_core::shared::document::place_title(
        model.title.as_deref(),
        laid.model.width,
        ctx.config.title_top_margin.unwrap_or(25.0),
        ctx.theme,
        18.0,
        ctx.measurer,
    );
    // The title's markdown warning (#1406).
    sc.warnings.extend(ctx.theme.inline().take());
    let ink = title.as_ref().map(|_| ctx.theme.color("textColor"));
    let view_box = naiad_core::shared::document::titled_view_box(
        laid.model.width,
        laid.model.height,
        title.as_ref(),
        8.0,
    );
    open_root(&mut sc, model, view_box);
    sc.w.open("g", &[("class", Some(s("clusters")))]);
    for g in &p.groups {
        if g.region {
            draw_region(&mut sc, g);
        } else {
            draw_composite(&mut sc, g);
        }
    }
    sc.w.close();
    let edge_paths = Attrs::new()
        .with("class", s("edgePaths"))
        .with("fill", s("none"))
        .with("stroke", s(sc.paint.transition.clone()))
        .with("stroke-width", s(sc.paint.stroke_width.clone()))
        .with("stroke-linecap", s("round"));
    sc.w.open("g", &edge_paths);
    for e in &p.edges {
        draw_edge(&mut sc, e);
    }
    sc.w.close();
    sc.w.open("g", &[("class", Some(s("edgeLabels")))]);
    if sc.paint.edge_label.is_some() {
        for e in &p.edges {
            draw_edge_label(&mut sc, e);
        }
    }
    sc.w.close();
    let mut links: HashMap<&str, &Link> = HashMap::new();
    for l in &model.links {
        links.insert(l.id.as_str(), l);
    }
    sc.w.open(
        "g",
        &[
            ("class", Some(s("nodes"))),
            ("fill", Some(s(sc.paint.text.clone()))),
        ],
    );
    for view in &p.nodes {
        let link = view.state.and_then(|st| links.get(st.id.as_str()).copied());
        draw_node(&mut sc, view, link);
    }
    sc.w.close();
    if let (Some(title), Some(ink)) = (title, ink) {
        let attrs = Attrs::new()
            .with("class", s("statediagramTitleText"))
            .with("fill", s(ink))
            .with("font-size", n(18.0));
        sc.w.label(&title.label, title.x, title.y, &attrs);
    }
    sc.w.close();
    sc.w.finish()
}

fn open_root(sc: &mut Scene<'_, '_>, model: &StateModel, view_box: [f64; 4]) {
    let font = sc.paint.font.clone();
    let font_size = sc.paint.font_size.clone();
    naiad_core::svg::open_root(
        &mut sc.w,
        &naiad_core::svg::Root {
            class: "mermaid-state statediagram",
            roledescription: "stateDiagram",
            view_box,
            use_max_width: sc.ctx.config.use_max_width,
            id: sc.ctx.id,
            title: js_trim(&model.acc_title),
            desc: js_trim(&model.acc_descr),
            theme: sc.ctx.theme,
            font_family: &font,
            font_size: Some(&font_size),
        },
    );
}

fn text_element(w: &mut SvgWriter, tag: &'static str, text: &str, id: Option<String>) {
    w.open(tag, &[("id", id.map(Value::Str))]);
    w.text(text);
    w.close();
}

/// A composite as v12 `roundedWithTitle` drew it: an outer rounded rect whose top shows as the
/// title band, and an inner rect for the body below the title.
fn draw_composite(sc: &mut Scene<'_, '_>, g: &GroupView<'_>) {
    let Some(b) = sc.groups.get(g.id.as_str()).copied().cloned() else {
        return;
    };
    let Some(c) = sc.paint.composite.as_ref() else {
        return;
    };
    let slot = sc.paint.slots.get(&g.id).cloned();
    let alt = g.depth % 2 == 1;
    let left = b.x - b.width / 2.0;
    let top = b.y - b.height / 2.0;
    let bottom = top + b.height;
    let title_pad = naiad_core::layout::units::PX_BUILDER.title_pad;
    // The body starts `titlePad / 4` below the title, `groupPad` above the content (D732).
    let band = bottom.min(b.title.y + g.label.height / 2.0 + title_pad / 4.0);
    let classes = g.state.map(|st| cls(&st.classes)).unwrap_or_default();
    let head = Attrs::new()
        .with(
            "class",
            s(format!(
                "statediagram-state statediagram-cluster{}{classes}",
                if alt { " statediagram-cluster-alt" } else { "" }
            )),
        )
        .with("data-id", s(g.id.clone()))
        .with("data-ast", s(g.ast.clone()))
        .with("data-color-id", slot.as_ref().map(|x| s(x.id.clone())));
    let stroke = slot
        .as_ref()
        .map_or_else(|| sc.paint.border.clone(), |x| x.stroke.clone());
    let outer = Attrs::new()
        .with("class", s("outer"))
        .with("x", n(left))
        .with("y", n(top))
        .with("width", n(b.width))
        .with("height", n(b.height))
        .with("rx", n(c.radius))
        .with(
            "fill",
            s(slot
                .as_ref()
                .and_then(|x| x.fill.clone())
                .unwrap_or_else(|| c.title.clone())),
        )
        .with("stroke", s(stroke.clone()))
        .with("stroke-width", s(sc.paint.stroke_width.clone()))
        .with("filter", sc.paint.shadow.clone().map(Value::Str))
        .spread(&g.style.shape);
    let inner = Attrs::new()
        .with("class", s("inner"))
        .with("x", n(left))
        .with("y", n(band))
        .with("width", n(b.width))
        .with("height", n(bottom - band))
        .with("fill", s(if alt { c.alt.clone() } else { c.body.clone() }))
        .with("stroke", s(stroke))
        .with("stroke-width", s(sc.paint.stroke_width.clone()))
        .spread(&g.style.shape);
    let fill = g
        .style
        .shape
        .str("fill")
        .filter(|f| !f.is_empty())
        .and_then(|f| sc.ctx.theme.ink(f))
        .map_or_else(|| c.text.clone(), str::to_owned);
    let label = Attrs::new()
        .with("class", s("cluster-label"))
        .with("fill", s(fill))
        .spread(&g.style.text);
    let divider = slot
        .as_ref()
        .map_or_else(|| sc.paint.plain_border.clone(), |x| x.stroke.clone());
    sc.w.open("g", &head);
    sc.w.outline("part", "rect", &outer);
    sc.w.outline("part", "rect", &inner);
    sc.w.label(&g.label, b.title.x, b.title.y, &label);
    for d in &sc.laid.dividers {
        if d.composite != g.id {
            continue;
        }
        let attrs = Attrs::new()
            .with("class", s("divider"))
            .with("x1", n(d.x1))
            .with("y1", n(d.y1))
            .with("x2", n(d.x2))
            .with("y2", n(d.y2))
            .with("stroke", s(divider.clone()))
            .with("stroke-width", s(sc.paint.stroke_width.clone()))
            .with("stroke-dasharray", s(DIVIDER_DASH));
        sc.w.outline("divider", "line", &attrs);
    }
    sc.w.close();
}

/// A concurrency region: its frame, with no border and no fill.
fn draw_region(sc: &mut Scene<'_, '_>, g: &GroupView<'_>) {
    let Some(b) = sc.groups.get(g.id.as_str()).copied().cloned() else {
        return;
    };
    let slot = sc.paint.slots.get(&g.id);
    let head = Attrs::new()
        .with(
            "class",
            s("statediagram-state statediagram-cluster statediagram-region"),
        )
        .with("data-id", s(g.id.clone()))
        .with("data-ast", s(g.ast.clone()))
        .with("data-color-id", slot.map(|x| s(x.id.clone())));
    let rect = Attrs::new()
        .with("class", s("region"))
        .with("x", n(b.x - b.width / 2.0))
        .with("y", n(b.y - b.height / 2.0))
        .with("width", n(b.width))
        .with("height", n(b.height))
        .with("fill", s("none"))
        .with("stroke", s("none"));
    sc.w.open("g", &head);
    sc.w.outline("group", "rect", &rect);
    sc.w.close();
}

/// A transition: its path and a point arrowhead. A note's connector is dashed, with no
/// arrowhead and no `data-ast`.
fn draw_edge(sc: &mut Scene<'_, '_>, e: &EdgeView<'_>) {
    let route = sc.edges.get(e.id.as_str()).copied();
    let head = Attrs::new()
        .with(
            "class",
            s(if e.note {
                "transition note-edge edge-thickness-normal edge-pattern-dashed"
            } else {
                "transition edge-thickness-normal edge-pattern-solid"
            }),
        )
        .with("data-id", s(e.id.clone()))
        .with("data-ast", (!e.note).then(|| s(e.ast.clone())));
    sc.w.open("g", &head);
    if let Some(route) = route
        && route.points.len() > 1
    {
        let trim = if e.note {
            0.0
        } else {
            marker_trim("arrow_point", &sc.paint.head)
        };
        let curve = if e.source == e.target {
            Curve::Rounded
        } else {
            sc.laid.state.curve
        };
        let path = route_path(&route.points, curve, 0.0, trim);
        let attrs = Attrs::new()
            .with("d", s(path.d.clone()))
            .with("stroke-dasharray", e.note.then(|| s(NOTE_DASH)))
            .with("stroke-linecap", e.note.then(|| s("butt")));
        sc.w.outline("edge", "path", &attrs);
        if !e.note {
            let paint = Attrs::new().with("fill", s(sc.paint.arrow.clone()));
            let end = End {
                x: path.ex,
                y: path.ey,
                dx: path.edx,
                dy: path.edy,
            };
            let head = sc.paint.head;
            marker(&mut sc.w, "arrow_point", &end, &paint, &head, false);
        }
    }
    sc.w.close();
}

/// A transition's label as a tag, bordered in the transitions' line colour (D626, D627).
fn draw_edge_label(sc: &mut Scene<'_, '_>, e: &EdgeView<'_>) {
    let Some(at) = sc.edges.get(e.id.as_str()).and_then(|r| r.label) else {
        return;
    };
    if e.label.width == 0.0 {
        return;
    }
    let Some((fill, text)) = sc.paint.edge_label.clone() else {
        return;
    };
    let text = Attrs::new().with("fill", s(text));
    let paint = TagPaint {
        fill: Some(s(fill)),
        stroke: Some(s(sc.paint.transition.clone())),
        text: &text,
        patch: naiad_core::layout::units::PX_BUILDER.label_patch,
    };
    edge_label(&mut sc.w, &e.label, (at.x, at.y), &e.id, &paint);
}

fn node_class(view: &NodeView<'_>) -> String {
    match view.shape {
        Shape::Note => "node statediagram-note".into(),
        // v12 `stateStart` and `stateEnd` wrote `node default` and no state classes.
        Shape::Start | Shape::End => "node default".into(),
        _ => format!(
            "node statediagram-state{}",
            view.state.map(|st| cls(&st.classes)).unwrap_or_default()
        ),
    }
}

struct ShapePaint {
    shape: Attrs,
    solid: Attrs,
    ring: Option<Value>,
    line: Attrs,
    choice_radius: f64,
}

fn draw_node(sc: &mut Scene<'_, '_>, view: &NodeView<'_>, link: Option<&Link>) {
    let Some(b) = sc.nodes.get(view.id.as_str()).copied().cloned() else {
        return;
    };
    let head = Attrs::new()
        .with("class", s(node_class(view)))
        .with("data-id", s(view.id.clone()))
        .with("data-ast", s(view.ast.clone()))
        .with("transform", s(translate(b.x, b.y)));
    sc.w.open("g", &head);
    if let Some(l) = link
        && !l.tooltip.is_empty()
    {
        text_element(&mut sc.w, "title", &l.tooltip, None);
    }
    let href = link.and_then(|l| {
        check_url(
            &l.url,
            sc.ctx.security_level,
            sc.ctx.link_schemes,
            sc.warnings,
        )
    });
    if let Some(href) = &href {
        // v12 opened every state link in a new window.
        let target = check_link_target(Some("_blank"), sc.warnings);
        sc.w.open(
            "a",
            &[
                ("href", Some(s(href.clone()))),
                ("target", target.map(Value::Str)),
            ],
        );
    }
    let note = if view.shape == Shape::Note {
        sc.paint.note.as_ref()
    } else {
        None
    };
    let shape = Attrs::new()
        .with(
            "fill",
            s(note.map_or_else(|| sc.paint.fill.clone(), |x| x.fill.clone())),
        )
        .with(
            "stroke",
            s(note.map_or_else(|| sc.paint.border.clone(), |x| x.stroke.clone())),
        )
        .with("stroke-width", s(sc.paint.stroke_width.clone()))
        .with(
            "filter",
            if matches!(view.shape, Shape::Fork | Shape::Join) {
                None
            } else {
                sc.paint.shadow.clone().map(Value::Str)
            },
        )
        .spread(&view.style.shape);
    let solid = Attrs::new()
        .with("fill", s(sc.paint.line.clone()))
        .with("stroke", s(sc.paint.line_outline.clone()))
        .spread(&view.style.shape);
    let ring = if solid.str("fill") == Some(sc.paint.line.as_str()) {
        Some(s(sc.paint.line_outline.clone()))
    } else {
        solid.get("fill").cloned()
    };
    let stroke = if shape.str("stroke") == Some(sc.paint.border.as_str()) {
        Some(s(sc.paint.plain_border.clone()))
    } else {
        shape.get("stroke").cloned()
    };
    let line = Attrs::new()
        .with("stroke", stroke)
        .with("stroke-width", shape.get("stroke-width").cloned());
    let sp = ShapePaint {
        shape,
        solid,
        ring,
        line,
        choice_radius: sc.paint.choice_radius,
    };
    draw_shape(&mut sc.w, view, &sp);
    let fill = view.style.shape.str("fill").filter(|f| !f.is_empty());
    let text_fill = match fill {
        Some(f) => sc.ctx.theme.ink(f).map(s),
        None => note.map(|x| s(x.text.clone())),
    };
    let text = Attrs::new()
        .with("fill", text_fill)
        .spread(&view.style.text);
    if view.shape == Shape::Described {
        draw_described(&mut sc.w, view, &sp, &text);
    } else {
        sc.w.label(&view.label, 0.0, 0.0, &text);
    }
    if href.is_some() {
        sc.w.close();
    }
    sc.w.close();
}

/// Draws a node's shape (not its labels) centred on (0, 0).
fn draw_shape(w: &mut SvgWriter, view: &NodeView<'_>, paint: &ShapePaint) {
    let (width, height) = (view.w, view.h);
    let x = -width / 2.0;
    let y = -height / 2.0;
    match view.shape {
        Shape::Start => {
            let attrs = Attrs::new()
                .with("class", s("state-start"))
                .with("cx", n(0.0))
                .with("cy", n(0.0))
                .with("r", n(width / 2.0))
                .spread(&paint.solid)
                .with("filter", paint.shape.get("filter").cloned());
            w.outline("mark", "circle", &attrs);
        }
        Shape::End => {
            let ring = Attrs::new()
                .with("class", s("state-end"))
                .with("cx", n(0.0))
                .with("cy", n(0.0))
                .with("r", n(width / 2.0))
                .spread(&paint.shape)
                .with("stroke", paint.ring.clone())
                .with("stroke-width", n(END_STROKE));
            w.outline("mark", "circle", &ring);
            let dot = Attrs::new()
                .with("class", s("end-state-inner"))
                .with("cx", n(0.0))
                .with("cy", n(0.0))
                .with("r", n(width * END_DOT / 2.0))
                .with("fill", paint.line.get("stroke").cloned())
                .with("stroke", paint.shape.get("stroke").cloned())
                .with("stroke-width", n(END_STROKE));
            w.outline("mark", "circle", &dot);
        }
        Shape::Choice => {
            let h = width / 2.0;
            draw_poly(
                w,
                "mark",
                vec![0.0, -h, h, 0.0, 0.0, h, -h, 0.0],
                paint.choice_radius,
                &paint.shape,
            );
        }
        Shape::Fork | Shape::Join => {
            let attrs = Attrs::new()
                .with("class", s("fork-join"))
                .with("x", n(x))
                .with("y", n(y))
                .with("width", n(width))
                .with("height", n(height))
                .spread(&paint.solid);
            w.outline("mark", "rect", &attrs);
        }
        Shape::Note => {
            let attrs = Attrs::new()
                .with("x", n(x))
                .with("y", n(y))
                .with("width", n(width))
                .with("height", n(height))
                .spread(&paint.shape);
            w.outline("node", "rect", &attrs);
        }
        Shape::State | Shape::Described => {
            let attrs = Attrs::new()
                .with("x", n(x))
                .with("y", n(y))
                .with("width", n(width))
                .with("height", n(height))
                .with("rx", n(STATE_RADIUS))
                .spread(&paint.shape);
            w.outline("node", "rect", &attrs);
        }
    }
}

/// A described state's labels: its title at the top, a divider, and the description lines.
fn draw_described(w: &mut SvgWriter, view: &NodeView<'_>, paint: &ShapePaint, text: &Attrs) {
    let top = -view.h / 2.0 + STATE_PAD.1;
    let rule = top + view.label.height + DESC_GAP / 2.0;
    let title = Attrs::new().with("class", s("state-title")).spread(text);
    w.label(&view.label, 0.0, top + view.label.height / 2.0, &title);
    let line = Attrs::new()
        .with("class", s("divider"))
        .with("x1", n(-view.w / 2.0))
        .with("y1", n(rule))
        .with("x2", n(view.w / 2.0))
        .with("y2", n(rule))
        .spread(&paint.line);
    w.outline("divider", "line", &line);
    if let Some(rows) = &view.rows {
        let attrs = Attrs::new()
            .with("class", s("state-description"))
            .spread(text);
        w.label(rows, 0.0, rule + DESC_GAP / 2.0 + rows.height / 2.0, &attrs);
    }
}
