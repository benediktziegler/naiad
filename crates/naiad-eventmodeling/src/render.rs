// Ported from @mermaid-js/diagram-eventmodeling 13.0.0-alpha.1, `src/render/render.ts` and
// `src/render/paint.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document of a laid-out event model: the lanes, the boxes, then the
//! relations with their arrowheads.

use naiad_core::svg::{Attr, PathBuilder, Root, SvgWriter, Value, open_root};
use naiad_core::text::LabelBox;
use naiad_core::theme::Theme;

use crate::layout::{BoxLayout, EventModelLayout, LaneLayout, PlacedLabel, RelationLayout};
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
    relation: String,
    arrowhead: String,
    text: String,
}

impl Paints {
    fn of(theme: &Theme) -> Self {
        let pair = |k: &'static str, f: &str, s: &str| (k, theme.color(f), theme.color(s));
        Self {
            kinds: [
                pair("ui", "emUiFill", "emUiStroke"),
                pair("pcr", "emProcessorFill", "emProcessorStroke"),
                pair("rmo", "emReadModelFill", "emReadModelStroke"),
                pair("cmd", "emCommandFill", "emCommandStroke"),
                pair("evt", "emEventFill", "emEventStroke"),
            ],
            lane_fill: theme.color("emSwimlaneBackgroundOdd"),
            lane_stroke: theme.color("emSwimlaneBackgroundStroke"),
            relation: theme.color("emRelationStroke"),
            arrowhead: theme.color("emArrowhead"),
            text: theme.color("emTextColor"),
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
    id: &str,
) -> String {
    let paint = Paints::of(theme);
    let mut w = SvgWriter::with_line_hops(theme.line_hops());
    let b = layout.bounds;
    let width = b.width.ceil().max(1.0);
    let height = b.height.ceil().max(1.0);
    let title = naiad_core::preprocess::js_trim(&model.acc_title);
    let desc = naiad_core::preprocess::js_trim(&model.acc_descr);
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
        draw_lane(&mut w, lane, layout.radius, &paint, size);
    }
    for b in &layout.boxes {
        draw_box(&mut w, b, layout.radius, &paint, size);
    }
    for r in &layout.relations {
        draw_relation(&mut w, r, &paint);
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

/// A lane: the rect from x 0, then the bold label from (30, y + 30).
fn draw_lane(w: &mut SvgWriter, lane: &LaneLayout, radius: f64, paint: &Paints, size: f64) {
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
    w.label(
        &left,
        lane.label_at.x + text.width / 2.0,
        lane.label.rect.y + text.height / 2.0,
        &[
            ("data-id", st(id)),
            ("fill", st(&paint.text)),
            ("font-size", num(size)),
        ],
    );
    w.close();
}

/// A box: the rect in its kind's colours, the bold name, then the data.
fn draw_box(w: &mut SvgWriter, b: &BoxLayout, radius: f64, paint: &Paints, size: f64) {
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
        ],
    );
    let ink = [
        ("data-id", st(id)),
        ("fill", st(&paint.text)),
        ("font-size", num(size)),
    ];
    label(w, &b.name, &ink);
    if let Some(d) = &b.data {
        label(w, d, &ink);
    }
    w.close();
}

/// A relation: the line, and v12's marker as an inline polygon.
fn draw_relation(w: &mut SvgWriter, r: &RelationLayout, paint: &Paints) {
    let mut d = PathBuilder::new();
    for (i, p) in r.points.iter().enumerate() {
        d = if i == 0 {
            d.move_to(p.x, p.y)
        } else {
            d.line_to(p.x, p.y)
        };
    }
    w.outline(
        "edge",
        "path",
        &[
            ("class", st("em-relation")),
            ("data-id", st(&r.id)),
            ("data-ast", r.ast_id.as_deref().and_then(st)),
            ("d", st(&d.done())),
            ("fill", st("none")),
            ("stroke", st(&paint.relation)),
            ("stroke-width", num(1.0)),
        ],
    );
    let points: Vec<f64> = r.head.iter().flat_map(|p| [p.x, p.y]).collect();
    w.leaf(
        "polygon",
        &[
            ("data-id", st(&r.id)),
            ("points", Some(Value::Points(points))),
            ("fill", st(&paint.arrowhead)),
        ],
    );
}
