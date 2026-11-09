// Draws what mermaid 12.3.0's `src/diagrams/radar/renderer.ts` draws, with the colours, widths
// and font sizes of `src/diagrams/radar/styles.ts` and the themes' `radar` variables, in
// Mermaid 13's SVG style (`@mermaid-js/core` 13.0.0-alpha.1 root, theme aliases and typed
// writer).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a laid-out radar chart. Mermaid 13 has no radar chart yet,
//! so this output is naiad's own: the geometry is Mermaid 12's, the look is Mermaid 13's.

use naiad_core::jsnum::to_string as js;
use naiad_core::svg::{Root, SvgWriter, Value, num, open_root};
use naiad_core::theme::Theme;

use crate::config::RadarConfig;
use crate::layout::{RadarLayout, Ring, Shape, round_path};
use crate::model::RadarModel;

/// The axis labels' and the legend's font size (`axisLabelFontSize`, `legendFontSize`).
pub const LABEL_FONT_SIZE: f64 = 12.0;
/// The legend boxes' size.
pub const LEGEND_BOX: f64 = 12.0;

fn s(v: impl Into<String>) -> Option<Value> {
    Some(Value::Str(v.into()))
}

fn n(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

fn points(p: &[(f64, f64)]) -> Option<Value> {
    Some(Value::Points(p.iter().flat_map(|&(x, y)| [x, y]).collect()))
}

/// Writes the radar chart as an SVG document.
pub fn render_radar(
    model: &RadarModel,
    layout: &RadarLayout,
    config: &RadarConfig,
    theme: &Theme,
    id: &str,
) -> String {
    let var = |name: &str, fallback: &str| format!("var(--mermaid-{name},{fallback})");
    let text = theme.color("primaryTextColor");
    let axis_color = var("radarAxisColor", &theme.color("lineColor"));
    let graticule = var("radarGraticuleColor", "#DEDEDE");
    let palette = theme.palette("cScale");
    // v12 styles twelve curves (THEME_COLOR_LIMIT); naiad cycles through them.
    let colour = |i: usize| {
        palette
            .get(i % palette.len().max(1))
            .cloned()
            .unwrap_or_else(|| "currentColor".to_owned())
    };
    let font = theme.font();
    // Every theme variable is referenced before the root writes their declarations.
    let title_size = theme.length("fontSize");
    let mut w = SvgWriter::new();
    open_root(
        &mut w,
        &Root {
            class: "mermaid-radar",
            roledescription: "radar",
            view_box: [0.0, 0.0, layout.width, layout.height],
            use_max_width: config.use_max_width,
            id,
            title: naiad_core::preprocess::js_trim(&model.acc_title),
            desc: naiad_core::preprocess::js_trim(&model.acc_descr),
            theme,
            font_family: &font,
            font_size: None,
        },
    );
    w.open(
        "g",
        &[(
            "transform",
            s(format!(
                "translate({}, {})",
                js(layout.center.0),
                js(layout.center.1)
            )),
        )],
    );
    let ring_style = [
        ("class", s("radarGraticule")),
        ("fill", s(&graticule)),
        ("fill-opacity", n(0.3)),
        ("stroke", s(&graticule)),
        ("stroke-width", n(1.0)),
    ];
    for ring in &layout.rings {
        match ring {
            Ring::Circle(r) => {
                let mut a = vec![("r", n(*r))];
                a.extend(ring_style.iter().cloned());
                w.leaf("circle", &a);
            }
            Ring::Polygon(p) => {
                let mut a = vec![("points", points(p))];
                a.extend(ring_style.iter().cloned());
                w.leaf("polygon", &a);
            }
        }
    }
    for a in &layout.axes {
        w.leaf(
            "line",
            &[
                ("x1", n(0.0)),
                ("y1", n(0.0)),
                ("x2", n(a.end.0)),
                ("y2", n(a.end.1)),
                ("class", s("radarAxisLine")),
                ("stroke", s(&axis_color)),
                ("stroke-width", n(2.0)),
            ],
        );
        w.open(
            "text",
            &[
                ("x", n(a.label_at.0)),
                ("y", n(a.label_at.1)),
                ("text-anchor", s(a.anchor)),
                ("dominant-baseline", s(a.baseline)),
                ("class", s("radarAxisLabel")),
                ("fill", s(&text)),
                ("font-size", n(LABEL_FONT_SIZE)),
            ],
        );
        w.text(&a.label);
        w.close();
    }
    for c in &layout.curves {
        let colour = colour(c.index);
        let class = format!("radarCurve-{}", c.index);
        let style = [
            ("class", s(class)),
            ("fill", s(&colour)),
            ("fill-opacity", n(0.5)),
            ("stroke", s(&colour)),
            ("stroke-width", n(2.0)),
        ];
        match &c.shape {
            Shape::Path(p) => {
                let mut a = vec![("d", s(round_path(p, config.curve_tension, &num)))];
                a.extend(style);
                w.leaf("path", &a);
            }
            Shape::Polygon(p) => {
                let mut a = vec![("points", points(p))];
                a.extend(style);
                w.leaf("polygon", &a);
            }
        }
    }
    for item in &layout.legend {
        let colour = colour(item.index);
        w.open(
            "g",
            &[(
                "transform",
                s(format!("translate({}, {})", js(item.at.0), js(item.at.1))),
            )],
        );
        w.leaf(
            "rect",
            &[
                ("width", n(LEGEND_BOX)),
                ("height", n(LEGEND_BOX)),
                ("class", s(format!("radarLegendBox-{}", item.index))),
                ("fill", s(&colour)),
                ("fill-opacity", n(0.5)),
                ("stroke", s(&colour)),
            ],
        );
        w.open(
            "text",
            &[
                ("x", n(16.0)),
                ("y", n(0.0)),
                ("class", s("radarLegendText")),
                ("text-anchor", s("start")),
                ("dominant-baseline", s("hanging")),
                ("fill", s(&text)),
                ("font-size", n(LABEL_FONT_SIZE)),
            ],
        );
        w.text(&item.label);
        w.close();
        w.close();
    }
    w.open(
        "text",
        &[
            ("class", s("radarTitle")),
            ("x", n(layout.title_at.0)),
            ("y", n(layout.title_at.1)),
            ("dominant-baseline", s("hanging")),
            ("text-anchor", s("middle")),
            ("fill", s(&text)),
            ("font-size", s(&title_size)),
        ],
    );
    w.text(&model.title);
    w.close();
    w.close();
    w.close();
    w.finish()
}
