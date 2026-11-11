// Draws what mermaid 12.3.0's `src/diagrams/eventmodeling/renderer.ts` draws, with the colours
// of the `em*` theme variables (`src/themes/theme-*.js`), in Mermaid 13's SVG style
// (`@mermaid-js/core` 13.0.0-alpha.2 root, theme aliases and typed writer).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for an event model. Mermaid 13 has no event models yet, so this
//! output is naiad's own: the geometry is Mermaid 12's, the look is Mermaid 13's. Where v12
//! puts each box's label in a `<foreignObject>` as HTML, naiad writes SVG text: the name in
//! bold, centred, and the data below it, left-aligned in a monospace font.

use naiad_core::svg::{Root, SvgWriter, Value, open_root};
use naiad_core::text::Style;
use naiad_core::theme::Theme;
use naiad_core::v12::decode_entities;
use naiad_core::v12::html::{Run, lines};

use crate::config::EventModelingConfig;
use crate::layout::{BOX_PADDING, EventModelLayout, SWIMLANE_PADDING};
use crate::model::EventModel;
use crate::text::FONT_SIZE;

fn s(v: impl Into<String>) -> Option<Value> {
    Some(Value::Str(v.into()))
}

fn n(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

/// The font size of the data lines.
const DATA_FONT_SIZE: f64 = 12.0;

/// The colours of v12's `em*` theme variables, as CSS variables with v12's values as the
/// fallback (its dark theme's for a dark theme), and naiad's theme for text and lines.
struct Paint {
    /// Fill and stroke by entity group: UI, processor, read model, command, event.
    kinds: [(String, String); 5],
    lane_fill: String,
    lane_stroke: String,
    relation: String,
    arrowhead: String,
    text: String,
}

impl Paint {
    fn new(theme: &Theme) -> Self {
        let var = |name: &str, fallback: &str| format!("var(--mermaid-{name},{fallback})");
        let dark = theme.dark();
        let pick =
            |light: &'static str, dark_value: &'static str| if dark { dark_value } else { light };
        let pair = |kind: &str,
                    fill: (&'static str, &'static str),
                    stroke: (&'static str, &'static str)| {
            (
                var(&format!("em{kind}Fill"), pick(fill.0, fill.1)),
                var(&format!("em{kind}Stroke"), pick(stroke.0, stroke.1)),
            )
        };
        let line = theme.color("lineColor");
        Self {
            kinds: [
                pair("Ui", ("white", "#2d2d2d"), ("#dbdada", "#555")),
                pair("Processor", ("#edb3f6", "#78517b"), ("#b88cbf", "#8a6d8c")),
                pair("ReadModel", ("#d3f1a2", "#547c3e"), ("#a3b732", "#6d8c5c")),
                pair("Command", ("#bcd6fe", "#3e547c"), ("#679ac3", "#5c6d8c")),
                pair("Event", ("#ffb778", "#7c5f3e"), ("#c19a0f", "#8c755c")),
            ],
            lane_fill: var(
                "emSwimlaneBackgroundOdd",
                pick("rgb(250,250,250)", "#404040"),
            ),
            lane_stroke: var(
                "emSwimlaneBackgroundStroke",
                pick("rgb(240,240,240)", "#525252"),
            ),
            relation: var("emRelationStroke", &line),
            arrowhead: var("emArrowhead", &line),
            text: theme.color("textColor"),
        }
    }

    /// `calculateEntityVisualProps`.
    fn kind(&self, entity_type: &str) -> &(String, String) {
        match entity_type {
            "ui" => &self.kinds[0],
            "pcr" | "processor" => &self.kinds[1],
            "rmo" | "readmodel" => &self.kinds[2],
            "cmd" | "command" => &self.kinds[3],
            _ => &self.kinds[4],
        }
    }
}

/// A label's lines as the browser shows them.
fn label_lines(html: &str) -> Vec<Vec<Run>> {
    lines(&decode_entities(html))
}

fn runs(w: &mut SvgWriter, line: &[Run], bold: bool) {
    for r in line {
        let b = bold || r.style.0 & Style::BOLD.0 != 0;
        let i = r.style.0 & Style::ITALIC.0 != 0;
        if r.style == Style::NONE || (bold && !i && r.style == Style::BOLD) {
            w.text(&r.text);
            continue;
        }
        w.open(
            "tspan",
            &[
                ("font-weight", b.then(|| Value::Str("bold".into()))),
                ("font-style", i.then(|| Value::Str("italic".into()))),
            ],
        );
        w.text(&r.text);
        w.close();
    }
}

/// Writes the event model as an SVG document.
pub fn render_event_model(
    model: &EventModel,
    layout: &EventModelLayout,
    config: &EventModelingConfig,
    theme: &Theme,
    id: &str,
) -> String {
    // Every theme variable is referenced before the root writes their declarations.
    let p = Paint::new(theme);
    let font = theme.font();
    let mut w = SvgWriter::new();
    open_root(
        &mut w,
        &Root {
            class: "mermaid-eventmodeling",
            roledescription: "eventmodeling",
            view_box: layout.view_box,
            use_max_width: config.use_max_width,
            id,
            title: &model.acc_title,
            desc: &model.acc_descr,
            theme,
            font_family: &font,
            font_size: None,
        },
    );
    let marker = format!("em-arrowhead-{id}");
    w.open("defs", &[]);
    w.open(
        "marker",
        &[
            ("id", s(&marker)),
            ("markerWidth", n(10.0)),
            ("markerHeight", n(7.0)),
            ("refX", n(10.0)),
            ("refY", n(3.5)),
            ("orient", s("auto")),
        ],
    );
    w.leaf(
        "polygon",
        &[("points", s("0 0, 10 3.5, 0 7")), ("fill", s(&p.arrowhead))],
    );
    w.close();
    w.close();
    for lane in &layout.swimlanes {
        w.open("g", &[("class", s("em-swimlane"))]);
        w.leaf(
            "rect",
            &[
                ("x", n(0.0)),
                ("y", n(lane.y)),
                ("rx", n(3.0)),
                ("width", n(layout.max_r + SWIMLANE_PADDING)),
                ("height", n(lane.height)),
                ("fill", s(&p.lane_fill)),
                ("stroke", s(&p.lane_stroke)),
            ],
        );
        w.open(
            "text",
            &[
                ("font-weight", s("bold")),
                ("x", n(30.0)),
                ("y", n(lane.y + 30.0)),
                ("font-size", n(FONT_SIZE)),
                ("fill", s(&p.text)),
                ("xml:space", s("preserve")),
            ],
        );
        w.text(&lane.label);
        w.close();
        w.close();
    }
    for b in &layout.boxes {
        let frame = &model.frames[b.frame];
        let (fill, stroke) = p.kind(&frame.entity_type);
        let y = layout.box_y(b);
        w.open("g", &[("class", s("em-box"))]);
        w.leaf(
            "rect",
            &[
                ("x", n(b.x)),
                ("y", n(y)),
                ("rx", n(3.0)),
                ("width", n(b.width)),
                ("height", n(b.height)),
                ("stroke", s(stroke)),
                ("fill", s(fill)),
            ],
        );
        let name = label_lines(&b.name);
        let data = b.data.as_deref().map(label_lines).unwrap_or_default();
        let gap = usize::from(!data.is_empty());
        let count = name.len() + gap + data.len();
        let top = y + (b.height - count as f64 * FONT_SIZE) / 2.0 + FONT_SIZE / 2.0;
        for (k, line) in name.iter().enumerate() {
            w.open(
                "text",
                &[
                    ("class", s("em-box-name")),
                    ("x", n(b.x + b.width / 2.0)),
                    ("y", n(top + k as f64 * FONT_SIZE)),
                    ("text-anchor", s("middle")),
                    ("dominant-baseline", s("middle")),
                    ("font-size", n(FONT_SIZE)),
                    ("font-weight", s("bold")),
                    ("fill", s(&p.text)),
                    ("xml:space", s("preserve")),
                ],
            );
            runs(&mut w, line, true);
            w.close();
        }
        for (k, line) in data.iter().enumerate() {
            if line.is_empty() {
                continue;
            }
            w.open(
                "text",
                &[
                    ("class", s("em-box-data")),
                    ("x", n(b.x + BOX_PADDING)),
                    ("y", n(top + (name.len() + gap + k) as f64 * FONT_SIZE)),
                    ("dominant-baseline", s("middle")),
                    ("font-family", s("monospace")),
                    ("font-size", n(DATA_FONT_SIZE)),
                    ("fill", s(&p.text)),
                    ("xml:space", s("preserve")),
                ],
            );
            runs(&mut w, line, false);
            w.close();
        }
        w.close();
    }
    for r in &layout.relations {
        w.leaf(
            "path",
            &[
                ("class", s("em-relation")),
                ("fill", s("none")),
                ("stroke", s(&p.relation)),
                ("stroke-width", n(1.0)),
                ("marker-end", s(format!("url(#{marker})"))),
                (
                    "d",
                    s(format!(
                        "M{} {} L{} {}",
                        naiad_core::jsnum::to_string(r.from.0),
                        naiad_core::jsnum::to_string(r.from.1),
                        naiad_core::jsnum::to_string(r.to.0),
                        naiad_core::jsnum::to_string(r.to.1)
                    )),
                ),
            ],
        );
    }
    w.close();
    w.finish()
}
