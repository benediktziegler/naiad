// Ported from @mermaid-js/diagram-class 13.0.0-beta.5, `src/render/render.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a laid-out class diagram.

pub(crate) mod markers;

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use naiad_core::Diagnostic;
use naiad_core::layout::{LayoutModel, LayoutModelEdge, LayoutModelGroup, LayoutModelNode};
use naiad_core::preprocess::js_trim;
use naiad_core::svg::{
    Attrs, CheckedStyle, PathBuilder, SecurityLevel, SvgWriter, Value, check_link_target,
    check_style_joined, check_url, join_style, translate,
};
use naiad_core::text::LabelBox;
use naiad_core::theme::Theme;

use crate::config::ClassConfig;
use crate::layout::{
    BoxView, ClassLayout, EdgeKind, EdgeView, InterfaceView, NoteView, Prepared, Row,
};
use crate::model::{ClassModel, ClassNode};
use markers::{End, Markers, marker, marker_trim};
use naiad_core::shared::document::{
    Palette, PaletteSlot, palette_slots, place_title, titled_view_box,
};
use naiad_core::shared::graph::{TagPaint, edge_label};
use naiad_core::shared::route::{Curve, route_path};

/// `.edge-pattern-dashed` (relationships written `..`).
const DASHED: &str = "3";
/// `.edge-pattern-dotted` (note edges).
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

struct BoxPaint {
    fill: String,
    stroke: String,
    text: String,
}

struct NotePaint {
    fill: String,
    stroke: String,
    text: String,
}

struct ClusterPaint {
    fill: String,
    stroke: String,
    stroke_width: String,
    text: String,
}

struct Paint {
    font: String,
    font_size: String,
    bx: BoxPaint,
    lift: f64,
    stroke_width: String,
    shadow: Option<String>,
    line: String,
    markers: Markers,
    note: Option<NotePaint>,
    cluster: Option<ClusterPaint>,
    text: Option<String>,
    /// The relation label's tag: its fill and its ink.
    edge_label: Option<(String, String)>,
    terminal_size: Option<String>,
    palette: Palette,
}

impl Paint {
    /// Per-class palette colour, on only when the theme carries a `borderColorArray`.
    fn slot_of(&self, order: usize) -> Option<PaletteSlot> {
        self.palette.slot(order)
    }
}

/// Every theme variable the body uses, looked up before the root is written, in upstream's
/// order.
fn paints(theme: &Theme, p: &Prepared<'_>) -> Paint {
    let stroke_width = theme.length("strokeWidth");
    let line = theme.color("lineColor");
    let bx = BoxPaint {
        fill: theme.color("mainBkg"),
        stroke: theme.outline("nodeBorder"),
        text: theme.color("classText"),
    };
    let shadow = (theme.value("dropShadow") != "none").then(|| theme.filter("dropShadow"));
    let note = (!p.notes.is_empty()).then(|| NotePaint {
        fill: theme.color("noteBkgColor"),
        stroke: theme.color("noteBorderColor"),
        text: theme.color("noteTextColor"),
    });
    let cluster = (!p.groups.is_empty()).then(|| ClusterPaint {
        fill: theme.color("clusterBkg"),
        stroke: theme.outline("clusterBorder"),
        stroke_width: theme.length("clusterStrokeWidth"),
        text: theme.color("titleColor"),
    });
    let labelled = p.edges.iter().any(|e| e.label.is_some());
    let terminals = p
        .edges
        .iter()
        .any(|e| e.start_label.is_some() || e.end_label.is_some());
    let text = (labelled || !p.interfaces.is_empty() || terminals).then(|| bx.text.clone());
    let terminal_size = terminals.then(|| theme.length("classTerminalFontSize"));
    // The tag: class's own fill, the shared edgeLabelBackground unless set (D628, D715), and the
    // ink chosen against it (D713, #1327).
    let edge_label = labelled.then(|| {
        (
            theme.color("classEdgeLabelBackground"),
            theme.color("classEdgeLabelColor"),
        )
    });
    let font = theme.font();
    let font_size = theme.length("fontSize");
    let markers = markers::markers(theme, line.clone(), bx.fill.clone());
    Paint {
        font,
        font_size,
        lift: if theme.gradient() { 0.01 } else { 0.0 },
        bx,
        stroke_width,
        shadow,
        line,
        markers,
        note,
        cluster,
        text,
        edge_label,
        terminal_size,
        palette: palette_slots(theme, false),
    }
}

/// How a render runs.
pub struct RenderContext<'a> {
    /// The theme the styles come from.
    pub theme: &'a Theme,
    /// The `class` config section.
    pub config: &'a ClassConfig,
    /// The SVG element's id, which scopes the styles.
    pub id: &'a str,
    /// How links are checked.
    pub security_level: SecurityLevel,
    /// Extra URL schemes allowed in links.
    pub link_schemes: Option<&'a [String]>,
    /// Measures the front-matter title.
    pub measurer: &'a dyn naiad_core::text::Measurer,
}

/// A laid-out graph with its nodes, edges and groups indexed by id (the first of an id wins,
/// as a search of the lists finds it).
struct Laid<'b> {
    nodes: HashMap<&'b str, &'b LayoutModelNode>,
    edges: HashMap<&'b str, &'b LayoutModelEdge>,
    groups: HashMap<&'b str, &'b LayoutModelGroup>,
}

impl<'b> Laid<'b> {
    fn new(model: &'b LayoutModel) -> Self {
        let mut nodes = HashMap::new();
        for n in &model.nodes {
            nodes.entry(n.id.as_str()).or_insert(n);
        }
        let mut edges = HashMap::new();
        for e in &model.edges {
            edges.entry(e.id.as_str()).or_insert(e);
        }
        let mut groups = HashMap::new();
        for g in &model.groups {
            groups.entry(g.id.as_str()).or_insert(g);
        }
        Self {
            nodes,
            edges,
            groups,
        }
    }

    fn node(&self, id: &str) -> Option<&'b LayoutModelNode> {
        self.nodes.get(id).copied()
    }

    fn edge(&self, id: &str) -> Option<&'b LayoutModelEdge> {
        self.edges.get(id).copied()
    }

    fn group(&self, id: &str) -> Option<&'b LayoutModelGroup> {
        self.groups.get(id).copied()
    }
}

struct Scene<'a, 'b> {
    w: SvgWriter,
    layout: Laid<'b>,
    p: &'b Prepared<'a>,
    ctx: &'b RenderContext<'b>,
    paint: Paint,
    warnings: &'b mut Vec<Diagnostic>,
}

/// Writes the whole `<svg>` document for a laid-out class diagram.
pub fn render_class(
    model: &ClassModel,
    laid: &ClassLayout<'_>,
    ctx: &RenderContext<'_>,
    warnings: &mut Vec<Diagnostic>,
) -> String {
    let p = &laid.class;
    let paint = paints(ctx.theme, p);
    let mut sc = Scene {
        w: SvgWriter::with_line_hops(ctx.theme.line_hops()),
        layout: Laid::new(&laid.model),
        p,
        ctx,
        paint,
        warnings,
    };
    // v12's `classDiagramTitleText`: the root's size in `textColor`, `titleTopMargin` above the
    // drawing (D652).
    let title = place_title(
        model.title.as_deref(),
        laid.model.width,
        ctx.config.title_top_margin.unwrap_or(25.0),
        ctx.theme,
        ctx.theme.number("fontSize"),
        ctx.measurer,
    );
    // The title's markdown warning (#1406).
    sc.warnings.extend(ctx.theme.inline().take());
    let ink = title.as_ref().map(|_| ctx.theme.color("textColor"));
    let view_box = class_view_box(
        &sc,
        titled_view_box(laid.model.width, laid.model.height, title.as_ref(), 8.0),
    );
    open_root(&mut sc, model, view_box);
    if sc.paint.cluster.is_some() {
        draw_namespaces(&mut sc);
    }
    let ids = edge_ids(p);
    draw_edges(&mut sc, &ids);
    sc.w.open("g", &[("class", Some(s("edgeLabels")))]);
    for (e, id) in p.edges.iter().zip(&ids) {
        draw_edge_labels(&mut sc, e, id);
    }
    sc.w.close();
    sc.w.open(
        "g",
        &[
            ("class", Some(s("nodes"))),
            ("fill", Some(s(sc.paint.bx.text.clone()))),
        ],
    );
    let mut styles = StyleCache::new(model);
    for (order, view) in p.boxes.iter().enumerate() {
        let style = styles.of(view.node, sc.warnings);
        draw_class(&mut sc, view, order, &style);
    }
    for view in &p.notes {
        draw_note(&mut sc, view);
    }
    for view in &p.interfaces {
        draw_interface(&mut sc, view);
    }
    sc.w.close();
    if let (Some(title), Some(ink)) = (&title, ink) {
        sc.w.label(
            &title.label,
            title.x,
            title.y,
            &[
                ("class", Some(s("classDiagramTitleText"))),
                ("fill", Some(s(ink))),
            ],
        );
    }
    sc.w.close();
    sc.w.finish()
}

fn open_root(sc: &mut Scene<'_, '_>, model: &ClassModel, view_box: [f64; 4]) {
    let font = sc.paint.font.clone();
    let font_size = sc.paint.font_size.clone();
    naiad_core::svg::open_root(
        &mut sc.w,
        &naiad_core::svg::Root {
            class: "mermaid-class",
            roledescription: "classDiagram",
            view_box,
            use_max_width: sc.ctx.config.use_max_width,
            id: sc.ctx.id,
            title: naiad_core::preprocess::js_trim(&model.acc_title),
            desc: naiad_core::preprocess::js_trim(&model.acc_descr),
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

/// The viewBox of the drawing and its front-matter title, grown to hold any multiplicity label
/// that extends past it (#1317). Diagrams whose multiplicities already sit inside the base box
/// keep that box untouched.
fn class_view_box(sc: &Scene<'_, '_>, base: [f64; 4]) -> [f64; 4] {
    let [x, y, w, h] = base;
    let (left, top, right, bottom) = (x, y, x + w, y + h);
    let mut full = (left, top, right, bottom);
    for e in &sc.p.edges {
        let Some(at) = sc.layout.edge(&e.layout_id) else {
            continue;
        };
        for (label, pos) in [
            (&e.start_label, at.start_label),
            (&e.end_label, at.end_label),
        ] {
            let (Some(label), Some(pos)) = (label, pos) else {
                continue;
            };
            full.0 = full.0.min(pos.x - label.width / 2.0);
            full.1 = full.1.min(pos.y - label.height / 2.0);
            full.2 = full.2.max(pos.x + label.width / 2.0);
            full.3 = full.3.max(pos.y + label.height / 2.0);
        }
    }
    if full == (left, top, right, bottom) {
        return base;
    }
    let pad = sc.p.graph.diagram_padding.unwrap_or(8.0);
    let l = if full.0 < left {
        (full.0 - pad).floor()
    } else {
        left
    };
    let t = if full.1 < top {
        (full.1 - pad).floor()
    } else {
        top
    };
    let r = if full.2 > right {
        (full.2 + pad).ceil()
    } else {
        right
    };
    let b = if full.3 > bottom {
        (full.3 + pad).ceil()
    } else {
        bottom
    };
    [l, t, r - l, b - t]
}

/// The checked style of a class, in v12's order: the `classDef`s of its CSS classes, then its
/// inline `style`. A declaration already inline is not repeated from the class rules.
struct StyleCache<'m> {
    defs: HashMap<&'m str, Vec<String>>,
    seen: HashMap<String, Rc<CheckedStyle>>,
}

impl<'m> StyleCache<'m> {
    fn new(model: &'m ClassModel) -> Self {
        let mut defs = HashMap::new();
        for sc in &model.style_classes {
            // Each list's comma pieces are joined first (D706), so a repeat is a whole
            // declaration.
            let pieces: Vec<String> = sc
                .styles
                .iter()
                .flat_map(|s| s.split(',').map(str::to_owned))
                .collect();
            defs.insert(sc.id.as_str(), join_style(&pieces));
        }
        Self {
            defs,
            seen: HashMap::new(),
        }
    }

    fn of(&mut self, node: &ClassNode, warnings: &mut Vec<Diagnostic>) -> Rc<CheckedStyle> {
        let own = join_style(&node.styles);
        let inline: HashSet<&str> = own.iter().map(|d| js_trim(d)).collect();
        let mut decls: Vec<String> = Vec::new();
        let mut taken: HashSet<String> = HashSet::new();
        for c in &node.classes {
            for d in self.defs.get(c.as_str()).into_iter().flatten() {
                let k = js_trim(d);
                if inline.contains(k) || taken.contains(k) {
                    continue;
                }
                taken.insert(k.to_owned());
                decls.push(d.clone());
            }
        }
        decls.extend(own.iter().cloned());
        let key = decls.join(";");
        if let Some(st) = self.seen.get(&key) {
            return st.clone();
        }
        let st = Rc::new(check_style_joined(&decls, warnings));
        self.seen.insert(key, st.clone());
        st
    }
}

fn draw_namespaces(sc: &mut Scene<'_, '_>) {
    let cluster = sc.paint.cluster.as_ref().expect("checked");
    sc.w.open("g", &[("class", Some(s("clusters")))]);
    for g in &sc.p.groups {
        let Some(b) = sc.layout.group(&g.layout_id) else {
            continue;
        };
        let head = Attrs::new()
            .with("class", s("cluster namespace"))
            .with("data-id", s(g.id.clone()))
            .with("data-ast", g.ast.clone().map(Value::Str));
        sc.w.open("g", &head);
        let rect = Attrs::new()
            .with("x", n(b.x - b.width / 2.0))
            .with("y", n(b.y - b.height / 2.0))
            .with("width", n(b.width))
            .with("height", n(b.height))
            .with("fill", s(cluster.fill.clone()))
            .with("stroke", s(cluster.stroke.clone()))
            .with("stroke-width", s(cluster.stroke_width.clone()))
            .with("filter", sc.paint.shadow.clone().map(Value::Str));
        sc.w.outline("group", "rect", &rect);
        sc.w.label(
            &g.label,
            b.title.x,
            b.title.y,
            &[
                ("class", Some(s("cluster-label"))),
                ("fill", Some(s(cluster.text.clone()))),
            ],
        );
        sc.w.close();
    }
    sc.w.close();
}

/// v12's edge ids: `id_<from>_<to>_<n>` for the n-th relationship, `edgeNote<k>` for notes.
fn edge_ids(p: &Prepared<'_>) -> Vec<String> {
    p.edges
        .iter()
        .map(|e| match (e.relation, e.note) {
            (Some((index, r)), _) => format!("id_{}_{}_{index}", r.start.id, r.end.id),
            (None, Some(note)) => format!(
                "edgeNote{}",
                note.id.strip_prefix("note").unwrap_or(&note.id)
            ),
            (None, None) => String::new(),
        })
        .collect()
}

fn draw_edges(sc: &mut Scene<'_, '_>, ids: &[String]) {
    let head = Attrs::new()
        .with("class", s("edgePaths"))
        .with("fill", s("none"))
        .with("stroke", s(sc.paint.line.clone()))
        .with("stroke-width", s(sc.paint.stroke_width.clone()))
        .with("stroke-linecap", s("round"));
    sc.w.open("g", &head);
    for (e, id) in sc.p.edges.iter().zip(ids) {
        let route = sc.layout.edge(&e.layout_id);
        let pattern = if e.kind == EdgeKind::Note {
            "dotted"
        } else if e.dashed {
            "dashed"
        } else {
            "solid"
        };
        let attrs = Attrs::new()
            .with(
                "class",
                s(format!(
                    "edge relation edge-thickness-normal edge-pattern-{pattern}{}",
                    if e.kind == EdgeKind::Lollipop {
                        " lollipop"
                    } else {
                        ""
                    }
                )),
            )
            .with("data-id", s(id.clone()))
            .with(
                "data-ast",
                match (e.kind, e.relation) {
                    (EdgeKind::Note, _) | (_, None) => None,
                    (_, Some((_, r))) => Some(s(r.ast.clone())),
                },
            );
        sc.w.open("g", &attrs);
        if let Some(route) = route
            && route.points.len() > 1
        {
            let curve = if e.source == e.target {
                Curve::Rounded
            } else {
                sc.p.curve
            };
            let m = &sc.paint.markers;
            let path = route_path(
                &route.points,
                curve,
                marker_trim(e.start_marker, m),
                marker_trim(e.end_marker, m),
            );
            let dash = match pattern {
                "dashed" => Some(s(DASHED)),
                "dotted" => Some(s(DOTTED)),
                _ => None,
            };
            let line = Attrs::new()
                .with("d", s(path.d.clone()))
                .with("stroke-dasharray", dash)
                .with("stroke-linecap", (pattern != "solid").then(|| s("butt")));
            sc.w.outline("edge", "path", &line);
            marker(
                &mut sc.w,
                e.start_marker,
                &End {
                    x: path.sx,
                    y: path.sy,
                    dx: path.sdx,
                    dy: path.sdy,
                },
                m,
            );
            marker(
                &mut sc.w,
                e.end_marker,
                &End {
                    x: path.ex,
                    y: path.ey,
                    dx: path.edx,
                    dy: path.edy,
                },
                m,
            );
        }
        sc.w.close();
    }
    sc.w.close();
}

fn draw_edge_labels(sc: &mut Scene<'_, '_>, e: &EdgeView<'_>, id: &str) {
    let Some(at) = sc.layout.edge(&e.layout_id) else {
        return;
    };
    // The middle label is a tag bordered in the line colour (D626, D627); the ends stay plain.
    if let (Some(label), Some(pos), Some((bg, ink))) = (&e.label, at.label, &sc.paint.edge_label) {
        let text = Attrs::new().with("fill", s(ink.clone()));
        let paint = TagPaint {
            fill: Some(s(bg.clone())),
            stroke: Some(s(sc.paint.line.clone())),
            text: &text,
            patch: naiad_core::layout::units::PX_BUILDER.label_patch,
        };
        edge_label(&mut sc.w, label, (pos.x, pos.y), id, &paint);
    }
    let ends = [
        (&e.start_label, at.start_label),
        (&e.end_label, at.end_label),
    ];
    if !ends.iter().any(|(l, p)| l.is_some() && p.is_some()) {
        return;
    }
    let head = Attrs::new()
        .with("class", s("edgeTerminals"))
        .with("data-id", s(id))
        .with("fill", sc.paint.text.clone().map(Value::Str))
        .with("font-size", sc.paint.terminal_size.clone().map(Value::Str));
    sc.w.open("g", &head);
    for (label, p) in ends {
        if let (Some(label), Some(p)) = (label, p) {
            sc.w.label(label, p.x, p.y, &[]);
        }
    }
    sc.w.close();
}

/// A row's label, drawn from the box's top-left corner.
fn draw_row(w: &mut SvgWriter, row: &Row, attrs: &Attrs) {
    let label = &row.label;
    let cy = row.y + label.height / 2.0;
    if row.centred {
        w.label(label, row.x, cy, attrs);
        return;
    }
    if label.lines.is_empty() {
        w.leaf("text", attrs);
        return;
    }
    // Left-aligned: centred on its own width, so the writer's left mode starts it at `x`.
    let left = LabelBox {
        left: true,
        ..label.clone()
    };
    w.label(&left, row.x + label.width / 2.0, cy, attrs);
}

fn draw_class(sc: &mut Scene<'_, '_>, view: &BoxView<'_>, order: usize, style: &CheckedStyle) {
    let Some(b) = sc.layout.node(&view.layout_id) else {
        return;
    };
    let node = view.node;
    let slot = sc.paint.slot_of(order);
    let head = Attrs::new()
        .with("class", s(format!("node{}", cls(&node.classes))))
        .with("data-id", s(node.id.clone()))
        .with("data-ast", s(node.ast.clone()))
        .with("data-color-id", slot.as_ref().map(|x| s(x.id.clone())))
        .with(
            "transform",
            s(translate(b.x - b.width / 2.0, b.y - b.height / 2.0)),
        )
        .with(
            "cursor",
            node.classes
                .iter()
                .any(|c| c == "clickable")
                .then(|| s("pointer")),
        );
    sc.w.open("g", &head);
    if let Some(tip) = node.tooltip.as_deref().filter(|t| !t.is_empty()) {
        text_element(&mut sc.w, "title", tip, None);
    }
    let href = node
        .link
        .as_deref()
        .and_then(|l| check_url(l, sc.ctx.security_level, sc.ctx.link_schemes, sc.warnings));
    if let Some(href) = &href {
        let target = check_link_target(node.link_target.as_deref(), sc.warnings);
        sc.w.open(
            "a",
            &[
                ("href", Some(s(href.clone()))),
                ("target", target.map(Value::Str)),
            ],
        );
    }
    let shape = Attrs::new()
        .with(
            "fill",
            s(slot
                .as_ref()
                .and_then(|x| x.fill.clone())
                .unwrap_or_else(|| sc.paint.bx.fill.clone())),
        )
        .with(
            "stroke",
            s(slot
                .as_ref()
                .map_or_else(|| sc.paint.bx.stroke.clone(), |x| x.stroke.clone())),
        )
        .with("stroke-width", s(sc.paint.stroke_width.clone()))
        .spread(&style.shape);
    let rect = Attrs::new()
        .with("class", s("outer-path"))
        .with("x", n(0.0))
        .with("y", n(0.0))
        .with("width", n(view.width))
        .with("height", n(view.height))
        .with("filter", sc.paint.shadow.clone().map(Value::Str))
        .spread(&shape);
    sc.w.outline("node", "rect", &rect);
    let lift = if shape.str("stroke") == Some(sc.paint.bx.stroke.as_str()) {
        sc.paint.lift
    } else {
        0.0
    };
    for &y in &view.dividers {
        let d = PathBuilder::new()
            .move_to(0.0, y)
            .line_to(view.width, y + lift)
            .done();
        let attrs = Attrs::new()
            .with("class", s("divider"))
            .with("d", s(d))
            .with("fill", s("none"))
            .with("stroke", shape.get("stroke").cloned())
            .with("stroke-width", shape.get("stroke-width").cloned())
            .with("stroke-dasharray", shape.get("stroke-dasharray").cloned())
            .with("opacity", shape.get("opacity").cloned())
            .with("stroke-opacity", shape.get("stroke-opacity").cloned());
        sc.w.outline("divider", "path", &attrs);
    }
    let ink = style
        .shape
        .str("fill")
        .filter(|f| !f.is_empty())
        .and_then(|f| sc.ctx.theme.ink(f));
    let text = Attrs::new().with("fill", ink.map(s)).spread(&style.text);
    if let Some(a) = &view.annotation {
        draw_row(
            &mut sc.w,
            a,
            &Attrs::new().with("class", s("annotation")).spread(&text),
        );
    }
    draw_row(
        &mut sc.w,
        &view.name,
        &Attrs::new().with("class", s("title")).spread(&text),
    );
    for c in &view.compartments {
        for row in &c.rows {
            let data_id = row
                .ast
                .as_deref()
                .map(|ast| format!("{}{}", node.id, &ast[ast.rfind('#').unwrap_or(0)..]));
            let attrs = Attrs::new()
                .with(
                    "class",
                    s(if c.methods {
                        "member method"
                    } else {
                        "member attribute"
                    }),
                )
                .with("data-id", data_id.map(Value::Str))
                .with("data-ast", row.ast.clone().map(Value::Str))
                .spread(&text);
            draw_row(&mut sc.w, row, &attrs);
        }
    }
    if href.is_some() {
        sc.w.close();
    }
    sc.w.close();
}

fn draw_note(sc: &mut Scene<'_, '_>, view: &NoteView<'_>) {
    let Some(b) = sc.layout.node(&view.layout_id) else {
        return;
    };
    let note = sc.paint.note.as_ref().expect("notes are painted");
    let head = Attrs::new()
        .with("class", s("node note"))
        .with("data-id", s(view.note.id.clone()))
        .with("data-ast", s(view.note.ast.clone()))
        .with(
            "transform",
            s(translate(b.x - b.width / 2.0, b.y - b.height / 2.0)),
        );
    sc.w.open("g", &head);
    let rect = Attrs::new()
        .with("class", s("outer-path"))
        .with("x", n(0.0))
        .with("y", n(0.0))
        .with("width", n(view.width))
        .with("height", n(view.height))
        .with("fill", s(note.fill.clone()))
        .with("stroke", s(note.stroke.clone()))
        .with("stroke-width", s(sc.paint.stroke_width.clone()))
        .with("filter", sc.paint.shadow.clone().map(Value::Str));
    sc.w.outline("node", "rect", &rect);
    let attrs = [("fill", Some(s(note.text.clone())))];
    if view.label.lines.len() > 1 {
        let left = LabelBox {
            left: true,
            ..view.label.clone()
        };
        sc.w.label(&left, view.width / 2.0, view.height / 2.0, &attrs);
    } else {
        sc.w.label(&view.label, view.width / 2.0, view.height / 2.0, &attrs);
    }
    sc.w.close();
}

fn draw_interface(sc: &mut Scene<'_, '_>, view: &InterfaceView<'_>) {
    let Some(b) = sc.layout.node(&view.layout_id) else {
        return;
    };
    let head = Attrs::new()
        .with("class", s("node interface"))
        .with("data-id", s(view.iface.id.clone()))
        .with("data-ast", s(view.iface.ast.clone()))
        .with("transform", s(translate(b.x, b.y)));
    sc.w.open("g", &head);
    sc.w.label(
        &view.label,
        0.0,
        0.0,
        &[("fill", sc.paint.text.clone().map(Value::Str))],
    );
    sc.w.close();
}
