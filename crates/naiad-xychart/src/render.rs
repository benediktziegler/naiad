// Draws what mermaid 12.3.0's `src/diagrams/xychart/xychartRenderer.ts` draws, with the
// `xyChart` theme variables of the `redux-color` theme, in Mermaid 13's SVG style
// (`@mermaid-js/core` 13.0.0-alpha.2 root, theme aliases and typed writer).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a laid-out XY chart. Mermaid 13 has no XY chart yet, so
//! this output is naiad's own: the geometry is Mermaid 12's, the look is Mermaid 13's.

use naiad_core::jsnum::to_string as js;
use naiad_core::svg::{Root, SvgWriter, Value, open_root};
use naiad_core::theme::Theme;

use crate::config::XyChartConfig;
use crate::layout::{HPos, Node, Paint, VPos, XyChartLayout};
use crate::model::XyChartModel;

/// The `redux-color` theme's `xyChart.plotColorPalette`.
pub const PALETTE: [&str; 10] = [
    "#FFF4DD", "#FFD8B1", "#FFA07A", "#ECEFF1", "#D6DBDF", "#C3E0A8", "#FFB6A4", "#FFD74D",
    "#738FA7", "#FFFFF0",
];

fn s(v: impl Into<String>) -> Option<Value> {
    Some(Value::Str(v.into()))
}

/// A number as JavaScript writes it (`NaN`, `Infinity` included).
fn n(v: f64) -> Option<Value> {
    s(js(v))
}

/// A number that may be v12's `undefined`, as an attribute: left out.
fn opt(v: Option<f64>) -> Option<Value> {
    v.map(js).map(Value::Str)
}

/// The colours, each `var(--mermaid-<name>,<fallback>)` so a page can restyle the chart.
struct Colors {
    background: String,
    title: String,
    legend: String,
    x: [String; 4],
    y: [String; 4],
    plots: Vec<String>,
    data_label: String,
    font: String,
}

impl Colors {
    fn new(theme: &Theme) -> Self {
        let var = |name: &str, fallback: &str| format!("var(--mermaid-{name},{fallback})");
        let text = theme.color("textColor");
        let axis = |side: &str| {
            ["Title", "Label", "Tick", "Line"]
                .map(|part| var(&format!("xyChart{side}Axis{part}Color"), &text))
        };
        Self {
            background: var("xyChartBackgroundColor", &theme.color("background")),
            title: var("xyChartTitleColor", &text),
            legend: var("xyChartLegendTextColor", &text),
            x: axis("X"),
            y: axis("Y"),
            plots: PALETTE
                .iter()
                .enumerate()
                .map(|(i, c)| var(&format!("xyChartPlotColor{i}"), c))
                .collect(),
            data_label: var("xyChartDataLabelColor", &text),
            font: theme.font(),
        }
    }

    fn paint(&self, p: Paint) -> &str {
        match p {
            Paint::Title => &self.title,
            Paint::LegendText => &self.legend,
            Paint::XTitle => &self.x[0],
            Paint::XLabel => &self.x[1],
            Paint::XTick => &self.x[2],
            Paint::XLine => &self.x[3],
            Paint::YTitle => &self.y[0],
            Paint::YLabel => &self.y[1],
            Paint::YTick => &self.y[2],
            Paint::YLine => &self.y[3],
            Paint::Plot(i) => &self.plots[i % self.plots.len()],
        }
    }
}

/// Writes the chart as an SVG document.
pub fn render_xychart(
    model: &XyChartModel,
    layout: &XyChartLayout,
    config: &XyChartConfig,
    theme: &Theme,
    id: &str,
) -> String {
    let c = Colors::new(theme);
    let mut w = SvgWriter::new();
    open_root(
        &mut w,
        &Root {
            class: "mermaid-xychart",
            roledescription: "xychart",
            view_box: [0.0, 0.0, layout.width, layout.height],
            use_max_width: config.use_max_width,
            id,
            title: naiad_core::preprocess::js_trim(&model.acc_title),
            desc: naiad_core::preprocess::js_trim(&model.acc_descr),
            theme,
            font_family: &c.font,
            font_size: None,
        },
    );
    w.open("g", &[("class", s("main"))]);
    w.leaf(
        "rect",
        &[
            ("width", n(layout.width)),
            ("height", n(layout.height)),
            ("class", s("background")),
            ("fill", s(&c.background)),
        ],
    );
    for node in &layout.nodes {
        draw(node, &c, &mut w);
    }
    w.close();
    w.close();
    w.finish()
}

fn draw(node: &Node, c: &Colors, w: &mut SvgWriter) {
    match node {
        Node::Group { class, children } => {
            w.open("g", &[("class", s(class))]);
            for child in children {
                draw(child, c, w);
            }
            w.close();
        }
        Node::Rect(r) => {
            let fill = c.paint(r.fill);
            w.leaf(
                "rect",
                &[
                    ("x", opt(r.x)),
                    ("y", opt(r.y)),
                    ("width", n(r.width)),
                    ("height", n(r.height)),
                    ("fill", s(fill)),
                    ("stroke", s(fill)),
                    ("stroke-width", n(0.0)),
                ],
            );
        }
        Node::Path(p) => {
            w.leaf(
                "path",
                &[
                    ("d", s(&p.d)),
                    ("fill", s("none")),
                    ("stroke", s(c.paint(p.stroke))),
                    ("stroke-width", n(p.stroke_width)),
                ],
            );
        }
        Node::Text(t) => {
            let coord = |v: Option<f64>| v.map_or_else(|| "undefined".to_owned(), js);
            w.open(
                "text",
                &[
                    ("x", n(0.0)),
                    ("y", n(0.0)),
                    ("fill", s(c.paint(t.fill))),
                    ("font-size", n(t.font_size)),
                    (
                        "dominant-baseline",
                        s(match t.vertical {
                            VPos::Top => "text-before-edge",
                            VPos::Middle => "middle",
                        }),
                    ),
                    (
                        "text-anchor",
                        s(match t.horizontal {
                            HPos::Left => "start",
                            HPos::Center => "middle",
                            HPos::Right => "end",
                        }),
                    ),
                    (
                        "transform",
                        s(format!(
                            "translate({}, {}) rotate({})",
                            coord(t.x),
                            coord(t.y),
                            // `rotation || 0`
                            js(if t.rotation.is_nan() { 0.0 } else { t.rotation })
                        )),
                    ),
                ],
            );
            w.text(&t.text);
            w.close();
        }
        Node::DataLabel(l) => {
            w.open(
                "text",
                &[
                    ("x", n(l.x)),
                    ("y", n(l.y)),
                    ("text-anchor", s(l.anchor)),
                    ("dominant-baseline", s(l.baseline)),
                    ("fill", s(&c.data_label)),
                    ("font-size", s(format!("{}px", js(l.font_size)))),
                ],
            );
            w.text(&l.text);
            w.close();
        }
    }
}
