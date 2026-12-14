// Ported from @mermaid-js/diagram-eventmodeling 13.0.0-beta.4, `src/render/render.ts` and
// `src/render/paint.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document of a laid-out event model: the lanes, the boxes, then the
//! relations with their arrowheads.

use naiad_core::svg::{Attr, PathBuilder, Root, SvgWriter, Value, open_root};
use naiad_core::text::LabelBox;
use naiad_core::theme::Theme;

use naiad_core::shared::route::{Curve, route_path};

use crate::layout::{
    BoxLayout, EventModelLayout, LaneLayout, PlacedLabel, Point, RelationLayout, Route, head_at,
    metrics::HEAD_LENGTH,
};
use crate::model::EventModel;

fn num(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

fn st(v: &str) -> Option<Value> {
    Some(Value::Str(v.to_owned()))
}

/// Every paint the diagram uses, read before the root is written so that it declares them.
struct Paints {
    /// Fill and stroke by kind: ui, pcr, rmo, cmd, evt.
    kinds: [(&'static str, String, String); 5],
    lane_fill: String,
    lane_stroke: String,
    /// The lane label's ink: the text's own, unless the theme sets another.
    lane_text: String,
    /// The boxes' stroke width, when it is not the default 1.
    box_stroke: Option<f64>,
    relation: String,
    relation_stroke: f64,
    arrowhead: String,
    text: String,
}

impl Paints {
    fn of(theme: &Theme) -> Self {
        // In the order upstream reads them: the root declares the variables in that order.
        let pair = |k: &'static str, f: &str, s: &str| (k, theme.color(f), theme.color(s));
        let kinds = [
            pair("ui", "emUiFill", "emUiStroke"),
            pair("pcr", "emProcessorFill", "emProcessorStroke"),
            pair("rmo", "emReadModelFill", "emReadModelStroke"),
            pair("cmd", "emCommandFill", "emCommandStroke"),
            pair("evt", "emEventFill", "emEventStroke"),
        ];
        let lane_fill = theme.color("emSwimlaneBackgroundOdd");
        let lane_stroke = theme.color("emSwimlaneBackgroundStroke");
        let relation = theme.color("emRelationStroke");
        let arrowhead = theme.color("emArrowhead");
        let text = theme.color("emTextColor");
        // The text's ink where the lane label resolves to the same ink, so a theme with no lane
        // label ink of its own declares and reads one variable, as before the label had its own.
        let lane_text = if theme.value("emSwimlaneLabelColor") == theme.value("emTextColor") {
            text.clone()
        } else {
            theme.color("emSwimlaneLabelColor")
        };
        let box_stroke = theme.number("emBoxStrokeWidth");
        Self {
            kinds,
            lane_fill,
            lane_stroke,
            lane_text,
            box_stroke: (box_stroke != 1.0).then_some(box_stroke),
            relation,
            relation_stroke: theme.number("emRelationStrokeWidth"),
            arrowhead,
            text,
        }
    }

    fn kind(&self, kind: &str) -> (&str, &str) {
        let k = self
            .kinds
            .iter()
            .find(|(n, _, _)| *n == kind)
            .unwrap_or(&self.kinds[4]);
        (&k.1, &k.2)
    }
}

/// Writes the whole `<svg>` document for a laid-out event model; `use_max_width` is the
/// checked `eventmodeling.useMaxWidth`.
pub fn render_event_model(
    model: &EventModel,
    layout: &EventModelLayout,
    theme: &Theme,
    use_max_width: bool,
    curve: Option<Curve>,
    id: &str,
) -> String {
    let paint = Paints::of(theme);
    let mut w = SvgWriter::with_line_hops(theme.line_hops());
    let b = layout.bounds;
    let width = b.width.ceil().max(1.0);
    let height = b.height.ceil().max(1.0);
    let title = naiad_core::preprocess::js_trim(&model.acc_title);
    let desc = naiad_core::preprocess::js_trim(&model.acc_descr);
    // Read before the root is written, so that it declares the weights' aliases.
    let lane_font = lane_label_attrs(layout, theme);
    let name_weight = weight_attr(layout.name_weight, theme, "emNameFontWeight");
    let font = theme.font();
    open_root(
        &mut w,
        &Root {
            class: "mermaid-eventmodeling",
            roledescription: "eventmodeling",
            view_box: [b.x, b.y, width, height],
            use_max_width,
            id,
            title,
            desc,
            theme,
            font_family: &font,
            font_size: None,
        },
    );
    let size = layout.font.size;
    for lane in &layout.lanes {
        draw_lane(&mut w, lane, layout.lane_radius, &paint, &lane_font);
    }
    for b in &layout.boxes {
        draw_box(&mut w, b, layout.radius, &paint, name_weight.clone(), size);
    }
    for r in &layout.relations {
        draw_relation(&mut w, r, &paint, curve);
    }
    w.close();
    w.finish()
}

/// A placed label, centred on its box, as core's label layout set it.
fn label(w: &mut SvgWriter, p: &PlacedLabel, attrs: &[Attr]) {
    w.label(
        &p.text,
        p.rect.x + p.rect.width / 2.0,
        p.rect.y + p.rect.height / 2.0,
        attrs,
    );
}

/// The weight as the `font-weight` attribute, where it is not the normal weight the text was
/// measured at (nothing otherwise).
fn weight_attr(weight: Option<u16>, theme: &Theme, name: &str) -> Option<Value> {
    weight.map(|_| Value::Str(theme.font_named(name)))
}

/// The lane label's text attributes (upstream's `laneLabelFont`): its size, and its weight and
/// letter spacing where the theme sets them.
fn lane_label_attrs(layout: &EventModelLayout, theme: &Theme) -> Vec<Attr> {
    vec![
        ("font-size", num(layout.lane_size)),
        (
            "font-weight",
            weight_attr(layout.lane_weight, theme, "emSwimlaneLabelFontWeight"),
        ),
        (
            "letter-spacing",
            (layout.lane_spacing != 0.0)
                .then_some(layout.lane_spacing)
                .and_then(num),
        ),
    ]
}

/// A lane: the rect from x 0, then the label from (30, y + 30) in the lane label's ink and font.
fn draw_lane(w: &mut SvgWriter, lane: &LaneLayout, radius: f64, paint: &Paints, font: &[Attr]) {
    let id = lane.id.as_str();
    w.open("g", &[("class", st("em-swimlane")), ("data-id", st(id))]);
    let r = lane.rect;
    w.outline(
        "group",
        "rect",
        &[
            ("data-id", st(id)),
            ("x", num(r.x)),
            ("y", num(r.y)),
            ("rx", num(radius)),
            ("width", num(r.width)),
            ("height", num(r.height)),
            ("fill", st(&paint.lane_fill)),
            ("stroke", st(&paint.lane_stroke)),
        ],
    );
    // v12's start-anchored label: its left edge at `label_at.x`.
    let text = &lane.label.text;
    let left = LabelBox {
        left: true,
        ..text.clone()
    };
    let mut attrs = vec![("data-id", st(id)), ("fill", st(&paint.lane_text))];
    attrs.extend_from_slice(font);
    w.label(
        &left,
        lane.label_at.x + text.width / 2.0,
        lane.label.rect.y + text.height / 2.0,
        &attrs,
    );
    w.close();
}

/// A box: the rect in its kind's colours, the name in its weight, then the data.
fn draw_box(
    w: &mut SvgWriter,
    b: &BoxLayout,
    radius: f64,
    paint: &Paints,
    name_weight: Option<Value>,
    size: f64,
) {
    let id = b.ast.as_str();
    let (fill, stroke) = paint.kind(b.kind);
    w.open(
        "g",
        &[
            ("class", st("em-box")),
            ("data-id", st(id)),
            ("data-ast", st(id)),
        ],
    );
    let r = b.rect;
    w.outline(
        "node",
        "rect",
        &[
            ("data-id", st(id)),
            ("x", num(r.x)),
            ("y", num(r.y)),
            ("rx", num(radius)),
            ("width", num(r.width)),
            ("height", num(r.height)),
            ("fill", st(fill)),
            ("stroke", st(stroke)),
            ("stroke-width", paint.box_stroke.and_then(num)),
        ],
    );
    let ink = [
        ("data-id", st(id)),
        ("fill", st(&paint.text)),
        ("font-size", num(size)),
    ];
    let mut name = ink.to_vec();
    name.push(("font-weight", name_weight));
    label(w, &b.name, &name);
    if let Some(d) = &b.data {
        label(w, d, &ink);
    }
    w.close();
}

/// The layout's points as route points: `axis` is the direction of the leg that ends there.
fn route_of(r: &RelationLayout) -> Vec<naiad_core::layout::RoutePoint> {
    r.points
        .iter()
        .enumerate()
        .map(|(i, p)| naiad_core::layout::RoutePoint {
            x: p.x,
            y: p.y,
            // `along` runs across; `down` and `up` run down or up, and so do the legs of
            // `under` but its middle one.
            axis: if r.route == Route::Along || (r.route == Route::Under && i == 2) {
                naiad_core::layout::Axis::H
            } else {
                naiad_core::layout::Axis::V
            },
        })
        .collect()
}

/// A relation: the line, and v12's marker as an inline polygon. With a curve set (D760) the
/// line is drawn by the shared route path and the head follows the end of that path; a self
/// relation, and every relation with no curve set, is drawn from the layout's points and head.
fn draw_relation(w: &mut SvgWriter, r: &RelationLayout, paint: &Paints, curve: Option<Curve>) {
    // A self relation is drawn from its own points whatever the curve (D760).
    let routed = curve
        .filter(|_| r.route != Route::SelfLoop)
        .map(|kind| route_path(&route_of(r), kind, 0.0, HEAD_LENGTH));
    let mut d = PathBuilder::new();
    for (i, p) in r.points.iter().enumerate() {
        d = if i == 0 {
            d.move_to(p.x, p.y)
        } else {
            d.line_to(p.x, p.y)
        };
    }
    let path = match &routed {
        Some(p) => p.d.clone(),
        None => d.done(),
    };
    let head = match &routed {
        Some(p) => head_at(Point { x: p.ex, y: p.ey }, p.edx, p.edy),
        None => r.head,
    };
    w.outline(
        "edge",
        "path",
        &[
            ("class", st("em-relation")),
            ("data-id", st(&r.id)),
            ("data-ast", r.ast_id.as_deref().and_then(st)),
            ("d", st(&path)),
            ("fill", st("none")),
            ("stroke", st(&paint.relation)),
            ("stroke-width", num(paint.relation_stroke)),
        ],
    );
    let points: Vec<f64> = head.iter().flat_map(|p| [p.x, p.y]).collect();
    w.leaf(
        "polygon",
        &[
            ("data-id", st(&r.id)),
            ("points", Some(Value::Points(points))),
            ("fill", st(&paint.arrowhead)),
        ],
    );
}
