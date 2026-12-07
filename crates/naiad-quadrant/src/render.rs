// Ported from @mermaid-js/diagram-quadrant 13.0.0-beta.5, `src/render/render.ts` and
// `src/render/paint.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a laid-out quadrant chart.

use naiad_core::preprocess::js_trim;
use naiad_core::svg::{Attrs, SvgWriter, Value, check_color, rotate, transforms, translate};
use naiad_core::text::{Font, LabelBox, LabelOptions, Measurer, Style, layout_label_with};
use naiad_core::theme::Theme;

use crate::config::QuadrantChartConfig;
use crate::layout::{Anchor, QuadrantLayout};
use crate::model::QuadrantModel;

/// v12 draws text in the root font at its configured size, never bold.
const FONT_WEIGHT: u16 = 400;

/// What a render reads besides the model and layout.
pub struct RenderContext<'a> {
    /// The theme the colours come from.
    pub theme: &'a Theme,
    /// The `quadrantChart` config section.
    pub config: &'a QuadrantChartConfig,
    /// The measurer for labels.
    pub measurer: &'a dyn Measurer,
    /// The render id, the prefix of the title and desc ids.
    pub id: &'a str,
}

/// The paints of one render: only the variables something is drawn with are read, so the
/// root declares no alias it does not use.
struct Paint {
    quadrants: Vec<(String, Option<String>)>,
    external_border: String,
    internal_border: String,
    points: Vec<(String, Option<String>)>,
    point_text: Option<String>,
    x_axis_text: Option<String>,
    y_axis_text: Option<String>,
    title: Option<String>,
}

fn paints(theme: &Theme, layout: &QuadrantLayout) -> Paint {
    let quadrants = layout
        .quadrants
        .iter()
        .map(|q| {
            let n = q.quadrant;
            let fill = theme.color(&format!("quadrant{n}Fill"));
            let text = (!q.text.label.text.is_empty())
                .then(|| theme.color(&format!("quadrant{n}TextFill")));
            (fill, text)
        })
        .collect();
    let external_border = theme.color("quadrantExternalBorderStrokeFill");
    let internal_border = theme.color("quadrantInternalBorderStrokeFill");
    // An unset point fill is the theme's, read once and only when a point needs it. An unset
    // stroke is none.
    let mut themed: Option<String> = None;
    let points = layout
        .points
        .iter()
        .map(|p| {
            let stroke = p.stroke.as_deref().and_then(check_color);
            let fill = match p.fill.as_deref().and_then(check_color) {
                Some(f) => f,
                None => themed
                    .get_or_insert_with(|| theme.color("quadrantPointFill"))
                    .clone(),
            };
            (fill, stroke)
        })
        .collect();
    let has = |x: bool| layout.axis_labels.iter().any(|l| l.x_axis == x);
    Paint {
        quadrants,
        external_border,
        internal_border,
        points,
        point_text: layout
            .points
            .iter()
            .any(|p| !p.text.label.text.is_empty())
            .then(|| theme.color("quadrantPointTextFill")),
        x_axis_text: has(true).then(|| theme.color("quadrantXAxisTextFill")),
        y_axis_text: has(false).then(|| theme.color("quadrantYAxisTextFill")),
        title: layout
            .title
            .is_some()
            .then(|| theme.color("quadrantTitleFill")),
    }
}

/// Every anchor that draws a label, in a fixed order, with its index for the caches.
struct Labels {
    /// Quadrant labels, point labels, axis labels, the title.
    boxes: Vec<LabelBox>,
    /// How far each label is drawn back from its anchor.
    lifts: Vec<f64>,
}

const fn slot_quadrant(i: usize) -> usize {
    i
}

impl Labels {
    fn point(layout: &QuadrantLayout, i: usize) -> usize {
        layout.quadrants.len() + i
    }

    fn axis(layout: &QuadrantLayout, i: usize) -> usize {
        layout.quadrants.len() + layout.points.len() + i
    }

    fn title(layout: &QuadrantLayout) -> usize {
        layout.quadrants.len() + layout.points.len() + layout.axis_labels.len()
    }
}

fn anchors(layout: &QuadrantLayout) -> Vec<&Anchor> {
    let mut v: Vec<&Anchor> = layout.quadrants.iter().map(|q| &q.text).collect();
    v.extend(layout.points.iter().map(|p| &p.text));
    v.extend(layout.axis_labels.iter().map(|l| &l.text));
    if let Some((_, t)) = &layout.title {
        v.push(t);
    }
    v
}

fn measure_all(
    layout: &QuadrantLayout,
    family: &str,
    measurer: &dyn Measurer,
    theme: &Theme,
) -> Labels {
    let inline = theme.inline();
    // A markdown string the parser unwrapped is marked; the title keeps its quotes (#1368).
    let source = |at: &Anchor| theme.read_label(&at.label.text, at.label.markdown);
    // Upstream measures the labels above or left of the square, then the title, first (for
    // their lifts): their inline spans warn in that order.
    let font_of = |at: &Anchor| Font {
        family: family.to_owned(),
        size: at.font_size,
        weight: FONT_WEIGHT,
    };
    for l in layout.axis_labels.iter().filter(|l| l.before) {
        inline.extract(&source(&l.text).text, &font_of(&l.text), measurer);
    }
    if let Some((_, t)) = &layout.title {
        inline.extract(&source(t).text, &font_of(t), measurer);
    }
    let boxes: Vec<LabelBox> = anchors(layout)
        .iter()
        .map(|at| {
            let font = Font {
                family: family.to_owned(),
                size: at.font_size,
                weight: FONT_WEIGHT,
            };
            // Wrap to the anchor's limit (D809), or only where the label breaks when unset.
            let source = source(at);
            layout_label_with(
                &source.text,
                &font,
                at.wrap_width.unwrap_or(f64::INFINITY),
                measurer,
                LabelOptions {
                    inline: Some(inline),
                    markup: source.markup,
                    style: Style::NONE,
                    keep_words: false,
                    ..Default::default()
                },
            )
        })
        .collect();
    // A label above or left of the square grows away from it: its extra lines go up, and the
    // title also moves up by a top x axis's extra lines.
    let extra = |b: &LabelBox| {
        if b.lines.len() > 1 {
            b.height - b.line_height
        } else {
            0.0
        }
    };
    let mut lifts = vec![0.0; boxes.len()];
    let mut top = 0.0f64;
    for (i, l) in layout.axis_labels.iter().enumerate() {
        if !l.before {
            continue;
        }
        let k = Labels::axis(layout, i);
        let e = extra(&boxes[k]);
        lifts[k] = e;
        if l.x_axis {
            top = top.max(e);
        }
    }
    if layout.title.is_some() {
        let k = Labels::title(layout);
        lifts[k] = extra(&boxes[k]) + top;
    }
    Labels { boxes, lifts }
}

struct Bounds {
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
}

/// The box v12's fixed `0 0 chartWidth chartHeight` placement draws in, grown over anything
/// drawn past it.
fn bounds(layout: &QuadrantLayout, paint: &Paint, labels: &Labels) -> Bounds {
    let mut b = Bounds {
        min_x: 0.0,
        min_y: 0.0,
        max_x: layout.width,
        max_y: layout.height,
    };
    let mut put = |x: f64, y: f64| {
        b.min_x = b.min_x.min(x);
        b.min_y = b.min_y.min(y);
        b.max_x = b.max_x.max(x);
        b.max_y = b.max_y.max(y);
    };
    for (i, p) in layout.points.iter().enumerate() {
        // A drawn stroke is centred on the circle, so half of it lies outside.
        let r = p.radius
            + if paint.points[i].1.is_some() {
                p.stroke_width / 2.0
            } else {
                0.0
            };
        put(p.cx - r, p.cy - r);
        put(p.cx + r, p.cy + r);
    }
    for (k, at) in anchors(layout).iter().enumerate() {
        if at.label.text.is_empty() {
            continue;
        }
        let label = &labels.boxes[k];
        if label.lines.is_empty() {
            continue;
        }
        let x0 = if at.start { 0.0 } else { -label.width / 2.0 };
        let y0 = (if at.hanging { 0.0 } else { -label.height / 2.0 }) - labels.lifts[k];
        let rad = at.rotation * std::f64::consts::PI / 180.0;
        // Snapped, so a quarter turn is exact.
        let cos = (rad.cos() * 1e9).round() / 1e9;
        let sin = (rad.sin() * 1e9).round() / 1e9;
        for (x, y) in [
            (x0, y0),
            (x0 + label.width, y0),
            (x0, y0 + label.height),
            (x0 + label.width, y0 + label.height),
        ] {
            put(at.x + x * cos - y * sin, at.y + x * sin + y * cos);
        }
    }
    Bounds {
        min_x: b.min_x.floor(),
        min_y: b.min_y.floor(),
        max_x: b.max_x.ceil(),
        max_y: b.max_y.ceil(),
    }
}

fn s(v: impl Into<String>) -> Option<Value> {
    Some(Value::Str(v.into()))
}

fn n(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

/// A label at its anchor, placed as v12 placed it: `translate(x, y) rotate(r)`. A plain label
/// is v12's one `<text>`; a label with breaks or markdown is laid out by core and drawn so its
/// box sits where v12's one line would, less its lift.
fn draw_text(w: &mut SvgWriter, at: &Anchor, label: &LabelBox, lift: f64, fill: Option<&str>) {
    if label.lines.is_empty() {
        return;
    }
    let transform = transforms(&[&translate(at.x, at.y), &rotate(at.rotation, None)]);
    let plain = (label.lines.len() == 1 && label.lines[0].len() == 1)
        .then(|| &label.lines[0][0])
        .filter(|r| r.style == Style::NONE && !r.is_box());
    if let Some(run) = plain {
        let attrs = Attrs::new()
            .with("x", n(0.0))
            .with("y", n(0.0 - lift))
            .with("fill", fill.map(|f| Value::Str(f.to_owned())))
            .with("font-size", n(at.font_size))
            .with(
                "dominant-baseline",
                s(if at.hanging { "hanging" } else { "middle" }),
            )
            .with("text-anchor", s(if at.start { "start" } else { "middle" }))
            .with("transform", s(transform));
        w.open("text", &attrs.0);
        w.text(&run.text);
        w.close();
        return;
    }
    let attrs = Attrs::new()
        .with("fill", fill.map(|f| Value::Str(f.to_owned())))
        .with("font-size", n(at.font_size))
        .with("transform", s(transform));
    let cy = (if at.hanging { label.height / 2.0 } else { 0.0 }) - lift;
    if at.start {
        let mut b = label.clone();
        b.left = true;
        w.label(&b, label.width / 2.0, cy, &attrs.0);
    } else {
        w.label(label, 0.0, cy, &attrs.0);
    }
}

/// Writes the whole `<svg>` document for a laid-out quadrant chart.
pub fn render_quadrant(
    model: &QuadrantModel,
    layout: &QuadrantLayout,
    ctx: &RenderContext<'_>,
) -> String {
    let theme = ctx.theme;
    let family = theme.value("fontFamily");
    let labels = measure_all(layout, &family, ctx.measurer, theme);
    let paint = paints(theme, layout);
    let b = bounds(layout, &paint, &labels);
    let mut w = SvgWriter::new();

    let font = theme.font();
    let font_size = theme.length("fontSize");
    naiad_core::svg::open_root(
        &mut w,
        &naiad_core::svg::Root {
            class: "mermaid-quadrant",
            roledescription: "quadrantChart",
            view_box: [
                b.min_x,
                b.min_y,
                (b.max_x - b.min_x).max(1.0),
                (b.max_y - b.min_y).max(1.0),
            ],
            use_max_width: ctx.config.use_max_width(),
            id: ctx.id,
            title: js_trim(&model.acc_title),
            desc: js_trim(&model.acc_descr),
            theme,
            font_family: &font,
            font_size: Some(&font_size),
        },
    );
    w.open("g", &[("class", s("main"))]);

    // v12 `g.quadrants`: each quadrant's rect and label.
    w.open("g", &[("class", s("quadrants"))]);
    for (i, q) in layout.quadrants.iter().enumerate() {
        let (fill, text) = &paint.quadrants[q.quadrant - 1];
        w.open(
            "g",
            &[
                ("class", s("quadrant")),
                ("data-id", s(format!("quadrant-{}", q.quadrant))),
                ("data-ast", q.ast.clone().map(Value::Str)),
            ],
        );
        w.leaf(
            "rect",
            &[
                ("x", n(q.x)),
                ("y", n(q.y)),
                ("width", n(q.width)),
                ("height", n(q.height)),
                ("fill", s(fill.clone())),
            ],
        );
        let k = slot_quadrant(i);
        draw_text(
            &mut w,
            &q.text,
            &labels.boxes[k],
            labels.lifts[k],
            text.as_deref(),
        );
        w.close();
    }
    w.close();

    // v12 `g.border`: the four outer lines, then the two inner ones.
    w.open("g", &[("class", s("border"))]);
    for l in &layout.borders {
        let stroke = if l.external {
            &paint.external_border
        } else {
            &paint.internal_border
        };
        w.leaf(
            "line",
            &[
                ("x1", n(l.x1)),
                ("y1", n(l.y1)),
                ("x2", n(l.x2)),
                ("y2", n(l.y2)),
                ("stroke", s(stroke.clone())),
                ("stroke-width", n(l.stroke_width)),
            ],
        );
    }
    w.close();

    // v12 `g.data-points`: the last-declared point first, so the first is drawn on top.
    w.open("g", &[("class", s("data-points"))]);
    for (i, p) in layout.points.iter().enumerate().rev() {
        let (fill, stroke) = &paint.points[i];
        w.open(
            "g",
            &[
                ("class", s("data-point")),
                ("data-id", s(p.name.clone())),
                ("data-ast", s(p.ast.clone())),
            ],
        );
        w.leaf(
            "circle",
            &[
                ("cx", n(p.cx)),
                ("cy", n(p.cy)),
                ("r", n(p.radius)),
                ("fill", s(fill.clone())),
                ("stroke", stroke.clone().map(Value::Str)),
                ("stroke-width", n(p.stroke_width)),
            ],
        );
        let k = Labels::point(layout, i);
        draw_text(
            &mut w,
            &p.text,
            &labels.boxes[k],
            labels.lifts[k],
            paint.point_text.as_deref(),
        );
        w.close();
    }
    w.close();

    // v12 `g.labels`: the axis labels, x start and end, then y.
    w.open("g", &[("class", s("labels"))]);
    for (i, l) in layout.axis_labels.iter().enumerate() {
        let id = format!(
            "{}-axis-{}",
            if l.x_axis { "x" } else { "y" },
            if l.end { "end" } else { "start" }
        );
        w.open(
            "g",
            &[
                ("class", s("label")),
                ("data-id", s(id)),
                ("data-ast", s(l.ast.clone())),
            ],
        );
        let fill = if l.x_axis {
            &paint.x_axis_text
        } else {
            &paint.y_axis_text
        };
        let k = Labels::axis(layout, i);
        draw_text(
            &mut w,
            &l.text,
            &labels.boxes[k],
            labels.lifts[k],
            fill.as_deref(),
        );
        w.close();
    }
    w.close();

    // v12 `g.title`, empty when the chart has no title.
    let title = layout.title.as_ref();
    w.open(
        "g",
        &[
            ("class", s("title")),
            ("data-id", title.map(|_| Value::Str("title".into()))),
            (
                "data-ast",
                title.and_then(|(ast, _)| ast.clone().map(Value::Str)),
            ),
        ],
    );
    if let Some((_, at)) = title {
        let k = Labels::title(layout);
        draw_text(
            &mut w,
            at,
            &labels.boxes[k],
            labels.lifts[k],
            paint.title.as_deref(),
        );
    }
    w.close();

    w.close();
    w.close();
    w.finish()
}
