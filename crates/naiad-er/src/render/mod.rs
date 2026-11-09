// Ported from @mermaid-js/diagram-er 13.0.0-alpha.1, `src/render/render.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a laid-out ER diagram: subgraphs, the relationship lines
//! and their ends, their labels, then the entity tables.

pub(crate) mod edges;

use std::collections::HashMap;

use naiad_core::layout::{LayoutModelEdge, LayoutModelGroup, LayoutModelNode};
use naiad_core::preprocess::js_trim;
use naiad_core::svg::{Attrs, PathBuilder, SvgWriter, Value, translate};
use naiad_core::theme::Theme;

use crate::config::ErConfig;
use crate::layout::{EdgeView, EntityView, ErLayout, GroupView, Prepared};
use crate::model::ErModel;
use edges::{BoxEnd, EndPaint, LineEnd, draw_end, fit_ends, line_end, route_path};

// The dash of a non-identifying line (v12 `.edge-pattern-dashed`, every theme).
const DASH: &str = "8,8";
// Room left and right of an edge label inside its background.
const LABEL_PAD: f64 = 4.0;
const CELL_CLASSES: [&str; 4] = [
    "attribute-type",
    "attribute-name",
    "attribute-keys",
    "attribute-comment",
];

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

struct Slot {
    id: String,
    stroke: String,
    fill: Option<String>,
}

/// Per-entity palette colour (v12 ER `genColor`): on only when the theme carries a
/// `borderColorArray`; the slot is the entity's declaration order modulo the palette length.
fn slot_of(theme: &Theme, order: usize) -> Option<Slot> {
    let border = theme.palette("borderColorArray");
    if border.is_empty() {
        return None;
    }
    let bkg = theme.palette("bkgColorArray");
    let slot = order % border.len();
    Some(Slot {
        id: format!("color-{slot}"),
        stroke: border[slot].to_owned(),
        fill: (!bkg.is_empty()).then(|| bkg[order % bkg.len()].to_owned()),
    })
}

struct TablePaint {
    fill: String,
    stroke: String,
    stroke_width: String,
    text: String,
    row_odd: Option<String>,
    row_even: Option<String>,
    shadow: Option<String>,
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
    table: TablePaint,
    line: Option<(String, String)>,
    ends: Option<EndPaint>,
    cluster: Option<ClusterPaint>,
    edge_label: Option<(String, String)>,
}

/// Every theme variable the body uses, looked up before the root is written, in upstream's
/// order (the root `style` declares them in that order).
fn paints(theme: &Theme, er: &Prepared<'_>) -> Paint {
    let rows = er.entities.iter().any(|e| !e.rows.is_empty());
    let table = TablePaint {
        fill: theme.color("mainBkg"),
        stroke: theme.outline("nodeBorder"),
        stroke_width: theme.length("strokeWidth"),
        text: theme.color("nodeTextColor"),
        row_odd: rows.then(|| theme.color("rowOdd")),
        row_even: er
            .entities
            .iter()
            .any(|e| e.rows.len() > 1)
            .then(|| theme.color("rowEven")),
        shadow: (theme.value("dropShadow") != "none").then(|| theme.filter("dropShadow")),
    };
    let line =
        (!er.edges.is_empty()).then(|| (theme.color("lineColor"), theme.length("strokeWidth")));
    let zero = er.edges.iter().any(|e| {
        e.relationship.from.cardinality.starts_with("zero")
            || e.relationship.to.cardinality.starts_with("zero")
    });
    let ends = line.as_ref().map(|(stroke, width)| EndPaint {
        line: Attrs::new()
            .with("stroke", s(stroke.clone()))
            .with("stroke-width", s(width.clone())),
        circle_fill: zero.then(|| theme.color("erMarkerFill")),
        many_circle: if zero {
            theme.number("erZeroOrMoreCircleOffset")
        } else {
            0.0
        },
    });
    let cluster = (!er.groups.is_empty()).then(|| ClusterPaint {
        fill: theme.color("clusterBkg"),
        stroke: theme.outline("clusterBorder"),
        stroke_width: theme.length("clusterStrokeWidth"),
        text: theme.color("titleColor"),
    });
    let edge_label = er.edges.iter().any(|e| e.label.width > 0.0).then(|| {
        (
            theme.color("erEdgeLabelBackground"),
            theme.color("textColor"),
        )
    });
    Paint {
        font: theme.font(),
        font_size: theme.length("fontSize"),
        table,
        line,
        ends,
        cluster,
        edge_label,
    }
}

/// How a render runs.
pub struct RenderContext<'a> {
    /// The theme the styles come from.
    pub theme: &'a Theme,
    /// The `er` config section.
    pub config: &'a ErConfig,
    /// The SVG element's id, which scopes the styles.
    pub id: &'a str,
}

struct Scene<'a, 'b> {
    w: SvgWriter,
    laid: &'b ErLayout<'a>,
    ctx: &'b RenderContext<'b>,
    paint: Paint,
    /// The engine's boxes and routes by id, as upstream's maps find them.
    nodes: HashMap<&'b str, &'b LayoutModelNode>,
    groups: HashMap<&'b str, &'b LayoutModelGroup>,
    edges: HashMap<&'b str, &'b LayoutModelEdge>,
    /// Each edge's fitted start and end.
    ends: HashMap<&'b str, (Option<LineEnd>, Option<LineEnd>)>,
}

/// The ends of every route, each drawn as wide as its neighbours on that side leave room for.
fn edge_ends<'b>(
    er: &'b Prepared<'_>,
    edges: &HashMap<&'b str, &'b LayoutModelEdge>,
) -> HashMap<&'b str, (Option<LineEnd>, Option<LineEnd>)> {
    let mut boxes: Vec<BoxEnd<'b>> = Vec::new();
    // Each end's edge, and whether it is the edge's start.
    let mut owners: Vec<(&'b str, bool)> = Vec::new();
    for e in &er.edges {
        let Some(route) = edges.get(e.id.as_str()) else {
            continue;
        };
        if route.points.len() < 2 {
            continue;
        }
        for (start, boxed) in [(true, &e.source), (false, &e.target)] {
            if let Some(end) = line_end(&route.points, start) {
                boxes.push(BoxEnd { boxed, end });
                owners.push((&e.id, start));
            }
        }
    }
    let mut out: HashMap<&'b str, (Option<LineEnd>, Option<LineEnd>)> = HashMap::new();
    for ((id, start), f) in owners.into_iter().zip(fit_ends(&boxes)) {
        let pair = out.entry(id).or_default();
        if start {
            pair.0 = Some(f);
        } else {
            pair.1 = Some(f);
        }
    }
    out
}

/// Writes the whole `<svg>` document for a laid-out ER diagram.
pub fn render_er(model: &ErModel, laid: &ErLayout<'_>, ctx: &RenderContext<'_>) -> String {
    let er = &laid.er;
    let paint = paints(ctx.theme, er);
    let edges: HashMap<&str, &LayoutModelEdge> = laid
        .model
        .edges
        .iter()
        .map(|r| (r.id.as_str(), r))
        .collect();
    let ends = edge_ends(er, &edges);
    let mut sc = Scene {
        w: SvgWriter::new(),
        laid,
        ctx,
        paint,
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
        edges,
        ends,
    };
    open_root(&mut sc, model);
    if sc.paint.cluster.is_some() {
        sc.w.open("g", &[("class", Some(s("clusters")))]);
        for g in &er.groups {
            draw_cluster(&mut sc, g);
        }
        sc.w.close();
    }
    sc.w.open(
        "g",
        &[("class", Some(s("edgePaths"))), ("fill", Some(s("none")))],
    );
    for e in &er.edges {
        draw_edge(&mut sc, e);
    }
    sc.w.close();
    sc.w.open("g", &[("class", Some(s("edgeLabels")))]);
    if sc.paint.edge_label.is_some() {
        for e in &er.edges {
            draw_edge_label(&mut sc, e);
        }
    }
    sc.w.close();
    let text = sc.paint.table.text.clone();
    sc.w.open("g", &[("class", Some(s("nodes"))), ("fill", Some(s(text)))]);
    for view in &er.entities {
        draw_entity(&mut sc, view);
    }
    sc.w.close();
    sc.w.close();
    sc.w.finish()
}

fn open_root(sc: &mut Scene<'_, '_>, model: &ErModel) {
    let root_style = sc.ctx.theme.root_style_text();
    naiad_core::svg::open_root(
        &mut sc.w,
        &naiad_core::svg::Root {
            class: "mermaid-er erDiagram",
            roledescription: "er",
            view_box: [
                0.0,
                0.0,
                sc.laid.model.width.ceil().max(1.0),
                sc.laid.model.height.ceil().max(1.0),
            ],
            use_max_width: sc.ctx.config.use_max_width,
            id: sc.ctx.id,
            title: js_trim(&model.acc_title),
            desc: js_trim(&model.acc_descr),
            root_style: &root_style,
            font_family: &sc.paint.font,
            font_size: Some(&sc.paint.font_size),
        },
    );
}

fn draw_cluster(sc: &mut Scene<'_, '_>, g: &GroupView<'_>) {
    let Some(b) = sc.groups.get(g.id.as_str()).copied() else {
        return;
    };
    let Some(c) = sc.paint.cluster.as_ref() else {
        return;
    };
    let sg = g.subgraph;
    let head = Attrs::new()
        .with("class", s(format!("cluster{}", cls(&sg.classes))))
        .with("data-id", s(sg.name.clone()))
        .with("data-ast", s(sg.id.clone()));
    sc.w.open("g", &head);
    let rect = Attrs::new()
        .with("x", n(b.x - b.width / 2.0))
        .with("y", n(b.y - b.height / 2.0))
        .with("width", n(b.width))
        .with("height", n(b.height))
        .with("fill", s(c.fill.clone()))
        .with("stroke", s(c.stroke.clone()))
        .with("stroke-width", s(c.stroke_width.clone()))
        .with("filter", sc.paint.table.shadow.clone().map(Value::Str))
        .spread(&g.style.shape);
    sc.w.outline("group", "rect", &rect);
    let ink = g
        .style
        .shape
        .str("fill")
        .filter(|f| !f.is_empty())
        .and_then(|f| sc.ctx.theme.ink(f));
    let label = Attrs::new()
        .with("class", s("cluster-label"))
        .with("fill", s(ink.map_or_else(|| c.text.clone(), str::to_owned)))
        .spread(&g.style.text);
    sc.w.label(&g.label, b.title.x, b.title.y, &label);
    sc.w.close();
}

/// The edge's `data-id`: v12's `getEdgeId` shape over the entity names.
fn edge_data_id(e: &EdgeView<'_>) -> String {
    format!(
        "id_{}_{}_{}",
        e.relationship.from.name, e.relationship.to.name, e.index
    )
}

fn draw_edge(sc: &mut Scene<'_, '_>, e: &EdgeView<'_>) {
    let r = e.relationship;
    let head = Attrs::new()
        .with(
            "class",
            s(format!(
                "edge relationshipLine edge-thickness-normal edge-pattern-{}",
                if r.identifying { "solid" } else { "dashed" }
            )),
        )
        .with("data-id", s(edge_data_id(e)))
        .with("data-ast", s(e.id.clone()));
    sc.w.open("g", &head);
    if let Some(route) = sc.edges.get(e.id.as_str()).copied()
        && route.points.len() > 1
        && let Some((stroke, width)) = sc.paint.line.clone()
        && let Some(ends) = sc.paint.ends.as_ref()
    {
        let attrs = Attrs::new()
            .with("d", s(route_path(&route.points)))
            .with("stroke", s(stroke))
            .with("stroke-width", s(width))
            .with("stroke-dasharray", (!r.identifying).then(|| s(DASH)));
        sc.w.outline("edge", "path", &attrs);
        // v12: the start marker shows the cardinality written next to `from`.
        let (start, end) = sc.ends.get(e.id.as_str()).copied().unwrap_or_default();
        if let Some(start) = start {
            draw_end(&mut sc.w, &r.from.cardinality, &start, ends);
        }
        if let Some(end) = end {
            draw_end(&mut sc.w, &r.to.cardinality, &end, ends);
        }
    }
    sc.w.close();
}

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
    let lw = e.label.width + 2.0 * LABEL_PAD;
    sc.w.open(
        "g",
        &[
            ("class", Some(s("edgeLabel"))),
            ("data-id", Some(s(edge_data_id(e)))),
        ],
    );
    let rect = Attrs::new()
        .with("x", n(at.x - lw / 2.0))
        .with("y", n(at.y - e.label.height / 2.0))
        .with("width", n(lw))
        .with("height", n(e.label.height))
        .with("fill", s(fill));
    sc.w.leaf("rect", &rect);
    sc.w.label(&e.label, at.x, at.y, &Attrs::new().with("fill", s(text)));
    sc.w.close();
}

fn draw_entity(sc: &mut Scene<'_, '_>, view: &EntityView<'_>) {
    let Some(b) = sc.nodes.get(view.id.as_str()).copied() else {
        return;
    };
    let slot = slot_of(sc.ctx.theme, view.order);
    let t = &sc.paint.table;
    let shape = &view.style.shape;
    let head = Attrs::new()
        .with("class", s(format!("node{}", cls(&view.classes))))
        .with("data-id", s(view.entity.name.clone()))
        .with("data-ast", s(view.id.clone()))
        .with("data-color-id", slot.as_ref().map(|x| s(x.id.clone())))
        .with("transform", s(translate(b.x, b.y)));
    sc.w.open("g", &head);
    let left = -view.width / 2.0;
    let top = -view.height / 2.0;
    // The author's `style` / `classDef` still wins over the palette (spread after).
    let outline = Attrs::new()
        .with(
            "fill",
            s(slot
                .as_ref()
                .and_then(|x| x.fill.clone())
                .unwrap_or_else(|| t.fill.clone())),
        )
        .with(
            "stroke",
            s(slot
                .as_ref()
                .map_or_else(|| t.stroke.clone(), |x| x.stroke.clone())),
        )
        .with("stroke-width", s(t.stroke_width.clone()))
        .spread(shape);
    let rect = Attrs::new()
        .with("class", s("outer-path"))
        .with("x", n(left))
        .with("y", n(top))
        .with("width", n(view.width))
        .with("height", n(view.height))
        .with("filter", t.shadow.clone().map(Value::Str))
        .spread(&outline);
    sc.w.outline("node", "rect", &rect);
    let ink = shape
        .str("fill")
        .filter(|f| !f.is_empty())
        .and_then(|f| sc.ctx.theme.ink(f));
    let text = Attrs::new()
        .with("fill", ink.map(s))
        .spread(&view.style.text);
    let name = Attrs::new().with("class", s("name")).spread(&text);
    if view.rows.is_empty() {
        sc.w.label(&view.label, 0.0, 0.0, &name);
        sc.w.close();
        return;
    }
    draw_rows(sc, view, slot.as_ref(), left, top, &text);
    draw_dividers(&mut sc.w, view, &outline, left, top);
    let h = view.header;
    sc.w.label(&view.label, 0.0, top + h.at + h.size / 2.0, &name);
    sc.w.close();
}

fn draw_rows(
    sc: &mut Scene<'_, '_>,
    view: &EntityView<'_>,
    slot: Option<&Slot>,
    left: f64,
    top: f64,
    text: &Attrs,
) {
    let t = &sc.paint.table;
    let pad_x = sc.laid.er.pad.0;
    // An author's fill fills every row, in every theme.
    let author_fill = view.style.shape.str("fill");
    for (i, row) in view.rows.iter().enumerate() {
        // v12 counts the name row as row 0, so the first attribute row is odd.
        let even = (i + 1) % 2 == 0;
        let head = Attrs::new()
            .with(
                "class",
                s(if even {
                    "row-rect-even"
                } else {
                    "row-rect-odd"
                }),
            )
            .with("data-id", s(row.attribute.name.clone()))
            .with("data-ast", s(row.attribute.id.clone()));
        sc.w.open("g", &head);
        let fill = author_fill
            .map(str::to_owned)
            .or_else(|| slot.and_then(|x| x.fill.clone()))
            .or_else(|| {
                if even {
                    t.row_even.clone()
                } else {
                    t.row_odd.clone()
                }
            });
        let rect = Attrs::new()
            .with("x", n(left))
            .with("y", n(top + row.band.at))
            .with("width", n(view.width))
            .with("height", n(row.band.size))
            .with("fill", fill.map(Value::Str))
            .with("stroke", s("none"));
        sc.w.outline("part", "rect", &rect);
        let cy = top + row.band.at + row.band.size / 2.0;
        for (c, cell) in row.cells.iter().enumerate() {
            let col = view.columns[c];
            if col.size == 0.0 || cell.width == 0.0 {
                continue;
            }
            // Cells are left-aligned in their column (v12 erBox).
            let cx = left + col.at + pad_x + cell.width / 2.0;
            let attrs = Attrs::new().with("class", s(CELL_CLASSES[c])).spread(text);
            sc.w.label(cell, cx, cy, &attrs);
        }
        sc.w.close();
    }
}

/// The outline, the rule under the name, the rules between rows and between columns in use.
fn draw_dividers(w: &mut SvgWriter, view: &EntityView<'_>, outline: &Attrs, left: f64, top: f64) {
    let right = left + view.width;
    let bottom = top + view.height;
    let under = top + view.header.at + view.header.size;
    let mut b = PathBuilder::new()
        .move_to(left, top)
        .line_to(right, top)
        .line_to(right, bottom)
        .line_to(left, bottom)
        .close()
        .move_to(left, under)
        .line_to(right, under);
    for row in view.rows.iter().skip(1) {
        let y = top + row.band.at;
        b = b.move_to(left, y).line_to(right, y);
    }
    for col in view.columns.iter().skip(1) {
        if col.size == 0.0 {
            continue;
        }
        b = b
            .move_to(left + col.at, under)
            .line_to(left + col.at, bottom);
    }
    let get = |k: &str| outline.get(k).cloned();
    let attrs = Attrs::new()
        .with("class", s("divider"))
        .with("d", s(b.done()))
        .with("fill", s("none"))
        .with("stroke", get("stroke"))
        .with("stroke-width", get("stroke-width"))
        .with("stroke-dasharray", get("stroke-dasharray"))
        .with("stroke-opacity", get("stroke-opacity"))
        .with("opacity", get("opacity"));
    w.outline("divider", "path", &attrs);
}
