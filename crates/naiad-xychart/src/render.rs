// Ported from @mermaid-js/diagram-xychart 13.0.0-beta.5, `src/render/render.ts` and
// `src/render/paint.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Draws a laid-out XY chart as v12 did: the background, the title, the plots, the legend and
//! the two axes inside `g.main`.

use naiad_core::preprocess::js_trim;
use naiad_core::svg::{
    Attr, PathBuilder, Root, SvgWriter, Value, open_root, rotate, transforms, translate,
};
use naiad_core::text::{LabelBox, Style};
use naiad_core::theme::Theme;

use crate::layout::{Anchor, AxisLayout, LegendRow, PlotLayout, Segment, XyChartLayout, XyText};
use crate::model::XyChartModel;

/// What a paint nothing drawn uses is, so that its alias is not declared.
const CURRENT_COLOR: &str = "currentColor";

fn num(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

fn st(v: &str) -> Option<Value> {
    Some(Value::Str(v.to_owned()))
}

fn owned(v: Option<&str>) -> Option<Value> {
    v.and_then(st)
}

/// An axis's colours.
struct AxisPaint {
    title: String,
    label: String,
    tick: String,
    line: String,
}

/// Whether data label `t` sits on the canvas outside its bar (D749, D857).
fn is_data_label_outside(t: &XyText, plot_outside: bool) -> bool {
    t.outside.unwrap_or(plot_outside)
}

/// Every paint the chart uses.
struct Paints {
    palette: Vec<String>,
    /// A bar's outline colour and width, where the theme gives bars one (D909).
    bar_stroke: Option<(String, f64)>,
    background: String,
    title: String,
    data_label: String,
    data_label_outside: String,
    legend_text: String,
    x_axis: AxisPaint,
    y_axis: AxisPaint,
}

impl Paints {
    /// A bar's stroke colour and width: its fill and no width, or the theme's outline (v12's
    /// `BarPlot` strokes a bar in its fill at width 0).
    fn bar_outline<'a>(&'a self, fill: &'a str) -> (&'a str, f64) {
        match &self.bar_stroke {
            Some((color, width)) => (color, *width),
            None => (fill, 0.0),
        }
    }

    fn plot(&self, index: usize) -> &str {
        if self.palette.is_empty() {
            CURRENT_COLOR
        } else {
            &self.palette[index % self.palette.len()]
        }
    }
}

/// The axis's colours, each read only when the axis draws that part.
fn axis_paints(theme: &Theme, a: &AxisLayout, names: [&str; 4]) -> AxisPaint {
    let paint = |drawn: bool, name: &str| {
        if drawn {
            theme.color(name)
        } else {
            CURRENT_COLOR.to_owned()
        }
    };
    AxisPaint {
        title: paint(a.title.is_some(), names[0]),
        label: paint(a.ticks.iter().any(|t| t.label.is_some()), names[1]),
        tick: paint(a.ticks.iter().any(|t| t.line.is_some()), names[2]),
        line: paint(a.line.is_some(), names[3]),
    }
}

/// Every paint the chart uses, read before the root is written so that it declares their
/// aliases: only the ones something drawn uses.
fn paints(theme: &Theme, layout: &XyChartLayout) -> Paints {
    let palette = theme.palette("xyChartPlotColorPalette");
    // Read only where a bar is drawn and the theme gives bars an outline (`xyChartBarStrokeWidth`).
    let has_bars = layout
        .plots
        .iter()
        .any(|p| matches!(p, PlotLayout::Bar { .. }));
    let bar_width = if has_bars {
        theme.number("xyChartBarStrokeWidth")
    } else {
        0.0
    };
    let bar_stroke = (bar_width > 0.0).then(|| (theme.color("xyChartBarStrokeColor"), bar_width));
    let labelled = |outside: bool| {
        layout.plots.iter().any(|p| match p {
            PlotLayout::Bar {
                data_labels,
                data_labels_outside,
                ..
            } => data_labels
                .iter()
                .any(|t| is_data_label_outside(t, *data_labels_outside) == outside),
            PlotLayout::Line { .. } => false,
        })
    };
    let when = |drawn: bool, name: &str| {
        if drawn {
            theme.color(name)
        } else {
            CURRENT_COLOR.to_owned()
        }
    };
    let background = theme.color("xyChartBackgroundColor");
    let title = when(layout.title.is_some(), "xyChartTitleColor");
    let data_label = when(labelled(false), "xyChartDataLabelColor");
    let data_label_outside = when(labelled(true), "xyChartDataLabelOutsideColor");
    let legend_text = when(!layout.legend.is_empty(), "xyChartLegendTextColor");
    let x_axis = axis_paints(
        theme,
        &layout.x_axis,
        [
            "xyChartXAxisTitleColor",
            "xyChartXAxisLabelColor",
            "xyChartXAxisTickColor",
            "xyChartXAxisLineColor",
        ],
    );
    let y_axis = axis_paints(
        theme,
        &layout.y_axis,
        [
            "xyChartYAxisTitleColor",
            "xyChartYAxisLabelColor",
            "xyChartYAxisTickColor",
            "xyChartYAxisLineColor",
        ],
    );
    Paints {
        palette,
        bar_stroke,
        background,
        title,
        data_label,
        data_label_outside,
        legend_text,
        x_axis,
        y_axis,
    }
}

/// A label's text when core drew it as one plain run, so it is written as v12's one `<text>`;
/// `""` for an empty label. `None` otherwise.
fn plain_text(label: &LabelBox) -> Option<&str> {
    match label.lines.as_slice() {
        [] => Some(""),
        [line] => match line.as_slice() {
            [] => Some(""),
            [run] if run.style == Style::NONE => Some(&run.text),
            _ => None,
        },
        _ => None,
    }
}

/// `t` at its anchor, as v12 placed a `TextElem`: `translate(x, y) rotate(r)`, its anchor and
/// its baseline. A label of several lines or styled runs goes through core's label writer with
/// its box where the layout measured it, in the same rotated frame.
fn draw_text(w: &mut SvgWriter, t: &XyText, attrs: &[Attr]) {
    let transform = transforms(&[&translate(t.x, t.y), &rotate(t.rotation, None)]);
    let text = match &t.label {
        Some(label) => plain_text(label),
        None => Some(t.text.as_str()),
    };
    if let Some(text) = text {
        let mut all: Vec<Attr> = vec![("x", num(0.0)), ("y", num(0.0))];
        all.extend_from_slice(attrs);
        all.extend([
            ("font-size", num(t.font_size)),
            ("dominant-baseline", st(t.baseline.dominant())),
            ("text-anchor", st(t.anchor.as_str())),
            ("transform", Some(Value::Str(transform))),
        ]);
        w.open("text", &all);
        w.text(text);
        w.close();
    } else if let Some(label) = &t.label {
        let b = t.bbox;
        let cx = b.x - t.x + b.width / 2.0;
        let cy = b.y - t.y + b.height / 2.0;
        let mut all: Vec<Attr> = attrs.to_vec();
        all.extend([
            ("font-size", num(t.font_size)),
            ("transform", Some(Value::Str(transform))),
        ]);
        if t.anchor == Anchor::Start {
            let mut left = label.clone();
            left.left = true;
            w.label(&left, cx, cy, &all);
        } else {
            w.label(label, cx, cy, &all);
        }
    }
}

/// `M x1,y1 L x2,y2`.
fn segment_path(s: &Segment) -> String {
    PathBuilder::new()
        .move_to(s.x1, s.y1)
        .line_to(s.x2, s.y2)
        .done()
}

fn draw_plots(w: &mut SvgWriter, layout: &XyChartLayout, paint: &Paints) {
    if layout.plots.is_empty() {
        return;
    }
    w.open("g", &[("class", st("plot"))]);
    for plot in &layout.plots {
        match plot {
            PlotLayout::Bar {
                index,
                ast,
                bars,
                data_labels,
                data_labels_outside,
            } => {
                let fill = paint.plot(*index);
                w.open(
                    "g",
                    &[
                        ("class", Some(Value::Str(format!("bar-plot-{index}")))),
                        ("data-ast", st(ast)),
                    ],
                );
                let (stroke, width) = paint.bar_outline(fill);
                for b in bars {
                    let r = b.rect;
                    w.leaf(
                        "rect",
                        &[
                            ("x", num(r.x)),
                            ("y", num(r.y)),
                            ("width", num(r.width)),
                            ("height", num(r.height)),
                            ("fill", st(fill)),
                            ("stroke", st(stroke)),
                            ("stroke-width", num(width)),
                            ("data-id", st(ast)),
                        ],
                    );
                }
                for t in data_labels {
                    let ink = if is_data_label_outside(t, *data_labels_outside) {
                        &paint.data_label_outside
                    } else {
                        &paint.data_label
                    };
                    draw_text(w, t, &[("fill", st(ink)), ("data-id", st(ast))]);
                }
                w.close();
            }
            PlotLayout::Line {
                index,
                ast,
                path,
                stroke_width,
                point_labels,
                ..
            } => {
                let stroke = paint.plot(*index);
                w.open(
                    "g",
                    &[
                        ("class", Some(Value::Str(format!("line-plot-{index}")))),
                        ("data-ast", st(ast)),
                    ],
                );
                if !path.is_empty() {
                    w.leaf(
                        "path",
                        &[
                            ("d", st(path)),
                            ("fill", st("none")),
                            ("stroke", st(stroke)),
                            ("stroke-width", num(*stroke_width)),
                            ("data-id", st(ast)),
                        ],
                    );
                }
                if !point_labels.is_empty() {
                    w.open("g", &[("class", st("labels"))]);
                    for t in point_labels {
                        draw_text(w, t, &[("fill", st(stroke)), ("data-id", st(ast))]);
                    }
                    w.close();
                }
                w.close();
            }
        }
    }
    w.close();
}

/// v12 `ChartLegend`: the bar swatches, then the line strokes, then the names.
fn draw_legend(w: &mut SvgWriter, rows: &[LegendRow], paint: &Paints) {
    w.open("g", &[("class", st("legend"))]);
    w.open("g", &[("class", st("markers"))]);
    for row in rows {
        let Some(s) = row.swatch else { continue };
        let fill = paint.plot(row.index);
        let (stroke, width) = paint.bar_outline(fill);
        w.leaf(
            "rect",
            &[
                ("x", num(s.x)),
                ("y", num(s.y)),
                ("width", num(s.width)),
                ("height", num(s.height)),
                ("fill", st(fill)),
                ("stroke", st(stroke)),
                ("stroke-width", num(width)),
                ("data-id", st(&row.ast)),
            ],
        );
    }
    for row in rows {
        let Some((s, width)) = &row.stroke else {
            continue;
        };
        w.leaf(
            "path",
            &[
                ("d", Some(Value::Str(segment_path(s)))),
                ("fill", st("none")),
                ("stroke", st(paint.plot(row.index))),
                ("stroke-width", num(*width)),
                ("data-id", st(&row.ast)),
            ],
        );
    }
    w.close();
    w.open("g", &[("class", st("label"))]);
    for row in rows {
        draw_text(
            w,
            &row.label,
            &[("fill", st(&paint.legend_text)), ("data-id", st(&row.ast))],
        );
    }
    w.close();
    w.close();
}

/// v12 `BaseAxis`: `g.<position>-axis` with the axis line, the tick labels, the ticks and the
/// title, each group only when it draws something.
fn draw_axis(w: &mut SvgWriter, axis: &AxisLayout, paint: &AxisPaint) {
    let labels: Vec<&XyText> = axis.ticks.iter().filter_map(|t| t.label.as_ref()).collect();
    let ticks: Vec<&Segment> = axis.ticks.iter().filter_map(|t| t.line.as_ref()).collect();
    if axis.line.is_none() && labels.is_empty() && ticks.is_empty() && axis.title.is_none() {
        return;
    }
    w.open(
        "g",
        &[
            (
                "class",
                Some(Value::Str(format!("{}-axis", axis.position.as_str()))),
            ),
            ("data-ast", owned(axis.ast.as_deref())),
        ],
    );
    if let Some(line) = &axis.line {
        let class = if axis.position == crate::layout::Position::Left {
            "axisl-line"
        } else {
            "axis-line"
        };
        w.open("g", &[("class", st(class))]);
        w.leaf(
            "path",
            &[
                ("d", Some(Value::Str(segment_path(line)))),
                ("fill", st("none")),
                ("stroke", st(&paint.line)),
                ("stroke-width", num(axis.line_width)),
            ],
        );
        w.close();
    }
    if !labels.is_empty() {
        w.open("g", &[("class", st("label"))]);
        for t in labels {
            draw_text(w, t, &[("fill", st(&paint.label))]);
        }
        w.close();
    }
    if !ticks.is_empty() {
        w.open("g", &[("class", st("ticks"))]);
        for s in ticks {
            w.leaf(
                "path",
                &[
                    ("d", Some(Value::Str(segment_path(s)))),
                    ("fill", st("none")),
                    ("stroke", st(&paint.tick)),
                    ("stroke-width", num(axis.tick_width)),
                ],
            );
        }
        w.close();
    }
    if let Some(t) = &axis.title {
        w.open("g", &[("class", st("title"))]);
        draw_text(w, t, &[("fill", st(&paint.title))]);
        w.close();
    }
    w.close();
}

/// Writes the whole `<svg>` document for a laid-out XY chart.
pub fn render_xy_chart(
    model: &XyChartModel,
    layout: &XyChartLayout,
    theme: &Theme,
    id: &str,
) -> String {
    let paint = paints(theme, layout);
    // Read before the root style is written, so it declares its alias.
    let font_family = theme.font();
    let b = layout.bounds;
    let width = b.width.ceil().max(1.0);
    let height = b.height.ceil().max(1.0);
    let mut w = SvgWriter::new();
    open_root(
        &mut w,
        &Root {
            class: "mermaid-xychart",
            roledescription: "xychart",
            view_box: [b.x, b.y, width, height],
            use_max_width: layout.use_max_width,
            id,
            title: js_trim(&model.acc_title),
            desc: js_trim(&model.acc_descr),
            theme,
            font_family: &font_family,
            font_size: None,
        },
    );
    w.open("g", &[("class", st("main"))]);
    w.leaf(
        "rect",
        &[
            ("width", num(layout.width)),
            ("height", num(layout.height)),
            ("class", st("background")),
            ("fill", st(&paint.background)),
        ],
    );
    if let Some(t) = &layout.title {
        w.open(
            "g",
            &[
                ("class", st("chart-title")),
                ("data-ast", owned(model.title_ast.as_deref())),
            ],
        );
        draw_text(&mut w, t, &[("fill", st(&paint.title))]);
        w.close();
    }
    draw_plots(&mut w, layout, &paint);
    if !layout.legend.is_empty() {
        draw_legend(&mut w, &layout.legend, &paint);
    }
    draw_axis(&mut w, &layout.x_axis, &paint.x_axis);
    draw_axis(&mut w, &layout.y_axis, &paint.y_axis);
    w.close();
    w.close();
    w.finish()
}
