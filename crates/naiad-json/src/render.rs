// Ported from @mermaid-js/diagram-json 13.0.0-beta.5, `src/render/render.ts` and
// `src/theme/depth.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Draws a laid-out JSON diagram (spec #1519, D793). One `g.json-box` per box, holding its
//! outline, its header and one `g.json-row` per row, with the key and the value as
//! `text.json-key` and `text.json-value json-<type>`. The box and each row carry the path of
//! their value as `data-id` and its AST id as `data-ast`. Every colour is a `json*` theme
//! variable (D795); a box's border and header fill go by its depth. The edges are drawn first,
//! under the boxes: `path.json-edge` in `g.json-edges`, a plain line with no arrowhead. A row
//! whose value has a box of its own ends in its port, `circle.json-port`; a folded row
//! (#1527, D796) ends in the collapsed marker instead, three `circle.json-collapsed-dot`.

use std::collections::HashMap;

use naiad_core::layout::{LayoutModel, LayoutModelEdge, LayoutModelNode, Side};
use naiad_core::preprocess::js_trim;
use naiad_core::shared::route::{Curve, route_path};
use naiad_core::svg::{Attrs, PathBuilder, Root, SvgWriter, Value, open_root, translate};
use naiad_core::text::LabelBox;
use naiad_core::theme::Theme;

use crate::boxes::CellKind;
use crate::layout::{BoxView, JSON_METRICS as M, JsonLayout, alias_edge_id, edge_id};
use crate::model::JsonModel;

/// How many depths have a header fill and a border of their own (D795).
pub const DEPTH_SLOTS: usize = 12;

/// The theme variable that colours each kind of value.
fn value_color(kind: CellKind) -> &'static str {
    match kind {
        CellKind::String => "jsonStringColor",
        CellKind::Number => "jsonNumberColor",
        CellKind::Boolean => "jsonBooleanColor",
        CellKind::Null => "jsonNullColor",
        CellKind::Summary | CellKind::Empty | CellKind::Alias => "jsonSummaryColor",
    }
}

/// The colour of each depth in use from the family `name` (`jsonBorder<n>`), which reads
/// `palette` (D795): a depth past the palette's last colour starts again at its first.
struct ByDepth {
    slots: usize,
    colors: HashMap<usize, String>,
}

impl ByDepth {
    fn new(theme: &Theme, name: &str, palette: &str, depths: &[usize]) -> Self {
        let len = theme.palette(palette).len();
        let slots = (if len == 0 { 1 } else { len }).min(DEPTH_SLOTS);
        let mut colors = HashMap::new();
        for &depth in depths {
            let slot = depth % slots;
            colors
                .entry(slot)
                .or_insert_with(|| theme.color(&format!("{name}{slot}")));
        }
        ByDepth { slots, colors }
    }

    fn get(&self, depth: usize) -> String {
        self.colors
            .get(&(depth % self.slots))
            .cloned()
            .unwrap_or_default()
    }
}

/// Every theme value the body uses, looked up before the root is written, so the root `style`
/// declares exactly the aliases used.
struct Paints {
    font: String,
    font_size: String,
    fill: String,
    border: ByDepth,
    border_width: String,
    inset: f64,
    radius: f64,
    shadow: Option<String>,
    header_fill: ByDepth,
    header_text: String,
    edge: Option<String>,
    collapsed: Option<String>,
    separator: String,
    swatch_border: Option<String>,
    key: String,
    values: HashMap<CellKind, String>,
}

fn push_once(list: &mut Vec<usize>, v: usize) {
    if !list.contains(&v) {
        list.push(v);
    }
}

fn paints(theme: &Theme, boxes: &[BoxView]) -> Paints {
    let mut values = HashMap::new();
    let mut depths = Vec::new();
    let mut headed = Vec::new();
    let mut joined = false;
    let mut indexed = false;
    let mut folded = false;
    for view in boxes {
        let b = &view.json;
        push_once(&mut depths, b.depth);
        if b.header.is_some() {
            push_once(&mut headed, b.depth);
        }
        folded |= b.stub;
        for row in &b.rows {
            values
                .entry(row.kind)
                .or_insert_with(|| theme.color(value_color(row.kind)));
            joined |= row.children.is_some() || row.aliases.is_some();
            folded |= row.folded;
            indexed |= row.index;
        }
    }
    // An index is drawn in the summary colour, as `{n keys}` and `[n items]` are (D795).
    if indexed && !values.contains_key(&CellKind::Summary) {
        values.insert(CellKind::Summary, theme.color("jsonSummaryColor"));
    }
    let font = theme.font();
    let font_size = theme.length("fontSize");
    let fill = theme.color("jsonBoxBkg");
    let border = ByDepth::new(theme, "jsonBorder", "borderColorArray", &depths);
    let border_width = theme.length("strokeWidth");
    let inset = theme.number("strokeWidth") / 2.0;
    let radius = theme.number("radius");
    let shadow = (theme.value("dropShadow") != "none").then(|| theme.filter("dropShadow"));
    let header_fill = ByDepth::new(theme, "jsonHeaderBkg", "bkgColorArray", &headed);
    let header_text = theme.color("jsonHeaderTextColor");
    let edge = joined.then(|| theme.color("jsonEdgeColor"));
    let collapsed = folded.then(|| theme.color("jsonCollapsedColor"));
    let separator = theme.color("jsonRowSeparator");
    let swatch_border = boxes
        .iter()
        .any(|b| b.rows.iter().any(|r| r.swatch.is_some()))
        .then(|| theme.color("jsonSwatchBorder"));
    let key = theme.color("jsonKeyColor");
    Paints {
        font,
        font_size,
        fill,
        border,
        border_width,
        inset,
        radius,
        shadow,
        header_fill,
        header_text,
        edge,
        collapsed,
        separator,
        swatch_border,
        key,
        values,
    }
}

fn s(v: impl Into<String>) -> Option<Value> {
    Some(Value::Str(v.into()))
}

fn n(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

/// The layout's nodes and edges by id (the first of an id, as `LayoutModel::node` finds it),
/// so a large document is not searched once per box.
struct Placed<'a> {
    nodes: HashMap<&'a str, &'a LayoutModelNode>,
    edges: HashMap<&'a str, &'a LayoutModelEdge>,
}

impl<'a> Placed<'a> {
    fn new(layout: &'a LayoutModel) -> Self {
        let mut nodes = HashMap::new();
        for n in &layout.nodes {
            nodes.entry(n.id.as_str()).or_insert(n);
        }
        let mut edges = HashMap::new();
        for e in &layout.edges {
            edges.entry(e.id.as_str()).or_insert(e);
        }
        Placed { nodes, edges }
    }

    fn node(&self, id: &str) -> Option<&'a LayoutModelNode> {
        self.nodes.get(id).copied()
    }

    fn edge(&self, id: &str) -> Option<&'a LayoutModelEdge> {
        self.edges.get(id).copied()
    }
}

/// Writes the whole `<svg>` document for a laid-out JSON diagram.
pub fn render_json(
    model: &JsonModel,
    laid: &JsonLayout,
    theme: &Theme,
    use_max_width: bool,
    id: &str,
) -> String {
    let boxes = &laid.json.boxes;
    let layout = &laid.model;
    let placed = Placed::new(layout);
    let paint = paints(theme, boxes);
    let mut w = SvgWriter::with_line_hops(theme.line_hops());
    let up = |v: f64| naiad_core::jsnum::max(1.0, v.ceil());
    open_root(
        &mut w,
        &Root {
            class: "mermaid-json",
            roledescription: "json",
            view_box: [0.0, 0.0, up(layout.width), up(layout.height)],
            use_max_width,
            id,
            title: js_trim(&model.acc_title),
            desc: js_trim(&model.acc_descr),
            theme,
            font_family: &paint.font,
            font_size: Some(&paint.font_size),
        },
    );
    if let Some(stroke) = &paint.edge {
        draw_edges(&mut w, &placed, boxes, stroke);
    }
    if !boxes.is_empty() {
        w.open("g", &[("class", s("json-boxes"))]);
        for view in boxes {
            draw_box(&mut w, &placed, view, &paint);
        }
        w.close();
    }
    w.close();
    w.finish()
}

/// The dash of a YAML alias edge (D870).
const ALIAS_DASH: &str = "6 4";

/// The edges, in the order of the boxes they reach: straight legs with square corners. Then the
/// YAML alias edges, dashed, in the order of their rows.
fn draw_edges(w: &mut SvgWriter, layout: &Placed<'_>, boxes: &[BoxView], stroke: &str) {
    w.open("g", &[("class", s("json-edges"))]);
    for view in boxes {
        draw_edge(w, layout, &edge_id(&view.id), "json-edge", stroke, None);
    }
    for view in boxes {
        for rv in &view.rows {
            for target in rv.row.aliases.iter().flatten() {
                let id = alias_edge_id(&rv.row.ast, target);
                draw_edge(
                    w,
                    layout,
                    &id,
                    "json-edge json-alias",
                    stroke,
                    Some(ALIAS_DASH),
                );
            }
        }
    }
    w.close();
}

fn draw_edge(
    w: &mut SvgWriter,
    layout: &Placed<'_>,
    id: &str,
    class: &str,
    stroke: &str,
    dash: Option<&str>,
) {
    let Some(route) = layout.edge(id) else {
        return;
    };
    if route.points.len() < 2 {
        return;
    }
    w.outline(
        "edge",
        "path",
        &[
            ("class", s(class)),
            ("d", s(route_path(&route.points, Curve::Step, 0.0, 0.0).d)),
            ("fill", s("none")),
            ("stroke", s(stroke)),
            ("stroke-width", n(M.edge)),
            ("stroke-dasharray", dash.and_then(s)),
            ("stroke-linejoin", s("round")),
        ],
    );
}

fn draw_box(w: &mut SvgWriter, layout: &Placed<'_>, view: &BoxView, paint: &Paints) {
    let Some(placed) = layout.node(&view.id) else {
        return;
    };
    let b = &view.json;
    let shape = view.style.as_ref().map(|s| &s.shape);
    // A class's stroke is the border, the header rule and the port rings (D795).
    let border = shape
        .and_then(|s| s.str("stroke"))
        .map_or_else(|| paint.border.get(b.depth), str::to_owned);
    w.open(
        "g",
        &[
            ("class", s("json-box")),
            ("data-id", s(&b.path)),
            ("data-ast", s(&b.ast)),
            // The box is drawn from its top-left corner.
            (
                "transform",
                s(translate(
                    placed.x - view.width / 2.0,
                    placed.y - view.height / 2.0,
                )),
            ),
        ],
    );
    let mut outline = Attrs(vec![
        ("class", s("json-box-outline")),
        ("x", n(0.0)),
        ("y", n(0.0)),
        ("width", n(view.width)),
        ("height", n(view.height)),
        ("rx", n(paint.radius)),
        ("ry", n(paint.radius)),
        ("fill", s(&paint.fill)),
        ("stroke", s(&border)),
        ("stroke-width", s(&paint.border_width)),
        ("filter", paint.shadow.clone().map(Value::Str)),
    ]);
    if let Some(shape) = shape {
        outline.extend(shape);
    }
    w.outline("node", "rect", &outline.0);
    if view.header.is_some() {
        draw_header(w, view, &border, paint);
    }
    if b.stub {
        draw_collapsed(
            w,
            view.width,
            view.header_height / 2.0,
            paint.collapsed.as_deref(),
        );
    }
    for (i, row) in view.rows.iter().enumerate() {
        w.open(
            "g",
            &[
                ("class", s("json-row")),
                ("data-id", s(&row.row.path)),
                ("data-ast", s(&row.row.ast)),
            ],
        );
        draw_row(w, view, i, paint);
        draw_port(w, layout, view, i, &border, paint);
        w.close();
    }
    w.close();
}

/// The end of row `i`: its port, or its collapsed marker when it is folded (#1527).
fn draw_port(
    w: &mut SvgWriter,
    layout: &Placed<'_>,
    view: &BoxView,
    i: usize,
    border: &str,
    paint: &Paints,
) {
    let row = &view.rows[i];
    let cy = row.y + row.height / 2.0;
    if row.row.folded {
        return draw_collapsed(w, view.width, cy, paint.collapsed.as_deref());
    }
    // One dot, however many edges leave the row.
    let child = row
        .row
        .children
        .iter()
        .flatten()
        .find(|id| layout.node(id).is_some());
    let eid = match child {
        Some(child) => edge_id(child),
        None => match row
            .row
            .aliases
            .iter()
            .flatten()
            .find(|id| layout.node(id).is_some())
        {
            Some(target) => alias_edge_id(&row.row.ast, target),
            None => return,
        },
    };
    let left = layout.edge(&eid).is_some_and(|e| e.ports.0 == Side::Left);
    w.outline(
        "mark",
        "circle",
        &[
            ("class", s("json-port")),
            // On the side the edge leaves by: the right one, unless the layout took the left.
            ("cx", n(if left { 0.0 } else { view.width })),
            ("cy", n(cy)),
            ("r", n(M.port_radius)),
            ("fill", s(&paint.fill)),
            ("stroke", s(border)),
            ("stroke-width", n(M.port_ring)),
        ],
    );
}

/// The collapsed marker (D795, D796): three dots in a row, ending the box's padding from its
/// right.
fn draw_collapsed(w: &mut SvgWriter, width: f64, cy: f64, fill: Option<&str>) {
    let r = M.dot / 2.0;
    let last = width - M.pad_x - r;
    w.open("g", &[("class", s("json-collapsed"))]);
    for k in (0..=2).rev() {
        w.outline(
            "mark",
            "circle",
            &[
                ("class", s("json-collapsed-dot")),
                ("cx", n(last - f64::from(k) * (M.dot + M.dot_gap))),
                ("cy", n(cy)),
                ("r", n(r)),
                ("fill", fill.map(|f| Value::Str(f.to_owned()))),
            ],
        );
    }
    w.close();
}

/// A band across the box from `top` to `bottom`, inside the outline: round at the top or the
/// bottom where it meets the outline's round corners.
fn band(left: f64, right: f64, top: f64, bottom: f64, r_top: f64, r_bottom: f64) -> String {
    let mut p = PathBuilder::new()
        .move_to(left, bottom - r_bottom)
        .line_to(left, top + r_top);
    if r_top > 0.0 {
        p = p.arc_to(r_top, r_top, 0.0, false, true, left + r_top, top);
    }
    p = p.line_to(right - r_top, top);
    if r_top > 0.0 {
        p = p.arc_to(r_top, r_top, 0.0, false, true, right, top + r_top);
    }
    p = p.line_to(right, bottom - r_bottom);
    if r_bottom > 0.0 {
        p = p
            .arc_to(
                r_bottom,
                r_bottom,
                0.0,
                false,
                true,
                right - r_bottom,
                bottom,
            )
            .line_to(left + r_bottom, bottom)
            .arc_to(
                r_bottom,
                r_bottom,
                0.0,
                false,
                true,
                left,
                bottom - r_bottom,
            );
    }
    p.close().done()
}

/// The radius of a band's corners inside the outline, at most half its height.
fn band_radius(view: &BoxView, paint: &Paints, height: f64) -> f64 {
    use naiad_core::jsnum::{max, min};
    max(
        0.0,
        min(
            min(paint.radius - paint.inset, height),
            view.width / 2.0 - paint.inset,
        ),
    )
}

/// The header: its fill, inside the outline and round where the outline is, its rule and its
/// text.
fn draw_header(w: &mut SvgWriter, view: &BoxView, border: &str, paint: &Paints) {
    let bottom = view.header_height;
    let inset = paint.inset;
    let right = view.width - inset;
    let r = band_radius(view, paint, bottom - inset);
    let stub = view.json.stub;
    w.outline(
        "part",
        "path",
        &[
            ("class", s("json-header-bkg")),
            (
                "d",
                s(band(
                    inset,
                    right,
                    inset,
                    bottom,
                    r,
                    if stub { r } else { 0.0 },
                )),
            ),
            ("fill", s(paint.header_fill.get(view.json.depth))),
        ],
    );
    if !stub {
        rule(w, "json-header-rule", inset, right, bottom, border);
    }
    let mut attrs = Attrs(vec![
        ("class", s("json-header")),
        ("fill", s(&paint.header_text)),
        // The layout measured it at the header weight.
        ("font-weight", s("bold")),
    ]);
    if let Some(st) = &view.style {
        attrs.extend(&st.text);
    }
    if let Some(h) = &view.header {
        text(w, h, view.key_x, bottom / 2.0, attrs);
    }
}

/// The band of the row `i` that a class or style names (#1525).
fn draw_band(w: &mut SvgWriter, view: &BoxView, i: usize, paint: &Paints) {
    let row = &view.rows[i];
    let Some(style) = &row.style else {
        return;
    };
    let shape = &style.shape;
    let inset = paint.inset;
    let width = shape
        .get("stroke-width")
        .map(|v| match v {
            Value::Num(x) => naiad_core::jsnum::to_string(*x),
            Value::Str(x) => x.clone(),
            _ => String::new(),
        })
        .map_or(M.rule, |t| {
            let v = naiad_core::jsnum::parse_float(&t);
            if v.is_nan() || v == 0.0 { M.rule } else { v }
        });
    let half = width / 2.0;
    let first = i == 0 && view.header.is_none();
    let last = i == view.rows.len() - 1;
    let top = row.y + if first { inset } else { M.rule / 2.0 } + half;
    let bottom = row.y + row.height - if last { inset } else { M.rule / 2.0 } - half;
    let r = naiad_core::jsnum::max(0.0, band_radius(view, paint, row.height / 2.0) - half);
    let mut attrs = Attrs(vec![
        ("class", s("json-row-bkg")),
        (
            "d",
            s(band(
                inset + half,
                view.width - inset - half,
                top,
                bottom,
                if first { r } else { 0.0 },
                if last { r } else { 0.0 },
            )),
        ),
        ("fill", s("none")),
        ("stroke", s("none")),
        ("stroke-width", n(M.rule)),
    ]);
    attrs.extend(shape);
    w.outline("part", "path", &attrs.0);
}

/// A horizontal rule across the box at `y`.
fn rule(w: &mut SvgWriter, class: &str, x1: f64, x2: f64, y: f64, stroke: &str) {
    w.outline(
        "divider",
        "path",
        &[
            ("class", s(class)),
            (
                "d",
                s(PathBuilder::new().move_to(x1, y).line_to(x2, y).done()),
            ),
            ("fill", s("none")),
            ("stroke-width", n(M.rule)),
            ("stroke", s(stroke)),
        ],
    );
}

/// A row's rule, key and value, inside its group.
fn draw_row(w: &mut SvgWriter, view: &BoxView, i: usize, paint: &Paints) {
    let row = &view.rows[i];
    let kind = row.row.kind;
    let index = row.row.index;
    if i > 0 {
        rule(
            w,
            "json-row-separator",
            paint.inset,
            view.width - paint.inset,
            row.y,
            &paint.separator,
        );
    }
    if row.style.as_ref().is_some_and(|s| !s.shape.is_empty()) {
        draw_band(w, view, i, paint);
    }
    let y = row.y + row.height / 2.0;
    // The row's own text style is over its box's; the layout measured the text in it.
    let styled = row.style.as_ref().or(view.style.as_ref()).map(|s| &s.text);
    let value = |k: CellKind| paint.values.get(&k).cloned();
    if let Some(key) = &row.key {
        let mut attrs = Attrs(vec![
            (
                "class",
                s(if index {
                    "json-key json-index"
                } else {
                    "json-key"
                }),
            ),
            (
                "fill",
                if index {
                    value(CellKind::Summary).map(Value::Str)
                } else {
                    s(&paint.key)
                },
            ),
        ]);
        if let Some(t) = styled {
            attrs.extend(t);
        }
        text(w, key, view.key_x, y, attrs);
    }
    if let Some(color) = &row.swatch {
        w.outline(
            "mark",
            "rect",
            &[
                ("class", s("json-swatch")),
                ("x", n(view.value_x)),
                ("y", n(y - M.swatch / 2.0)),
                ("width", n(M.swatch)),
                ("height", n(M.swatch)),
                ("rx", n(M.swatch_radius)),
                ("ry", n(M.swatch_radius)),
                ("fill", s(color)),
                ("stroke", paint.swatch_border.clone().map(Value::Str)),
                ("stroke-width", n(M.rule)),
            ],
        );
    }
    let mut attrs = Attrs(vec![
        (
            "class",
            s(if row.row.alias && kind != CellKind::Alias {
                format!("json-value json-{} json-alias", kind.name())
            } else {
                format!("json-value json-{}", kind.name())
            }),
        ),
        ("fill", value(kind).map(Value::Str)),
        // `null` is in italics (D795); the layout measured it so.
        (
            "font-style",
            (kind == CellKind::Null).then(|| Value::Str("italic".into())),
        ),
    ]);
    if let Some(t) = styled {
        attrs.extend(t);
    }
    text(w, &row.value, view.value_x + row.offset, y, attrs);
}

/// Blanks an SVG reader would drop or merge: at either end, or two in a row.
fn kept_blanks(c: &str) -> bool {
    c.starts_with(' ') || c.ends_with(' ') || c.contains("  ")
}

/// One line of text, starting at `x` and centred on `y`. An empty one draws nothing. Blanks at
/// its ends and runs of blanks are data, so they are kept as written.
fn text(w: &mut SvgWriter, label: &LabelBox, x: f64, y: f64, mut attrs: Attrs) {
    let contents: Vec<&str> = label
        .lines
        .iter()
        .map(|l| l.first().map_or("", |r| r.text.as_str()))
        .collect();
    if contents.iter().all(|c| c.is_empty()) {
        return;
    }
    attrs.set(
        "xml:space",
        contents
            .iter()
            .any(|c| kept_blanks(c))
            .then(|| Value::Str("preserve".into())),
    );
    w.label(label, x + label.width / 2.0, y, &attrs.0);
}
