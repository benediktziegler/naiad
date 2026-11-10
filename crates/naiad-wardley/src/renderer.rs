// Draws what mermaid 12.3.0's `src/diagrams/wardley/wardleyRenderer.ts` draws, with the
// colours `src/diagrams/wardley/styles.ts` and the themes' `wardley` block
// (`src/themes/theme-*.js`) give it, in Mermaid 13's SVG style (`@mermaid-js/core`
// 13.0.0-alpha.2 root, theme aliases and typed writer).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a wardley map. Mermaid 13 has no wardley map yet, so this
//! output is naiad's own: the geometry is Mermaid 12's, the look is Mermaid 13's. Colours are
//! the ones v12's style sheet ends up with (it overrides some of the renderer's attributes:
//! every circle of a node takes the component fill, every node label the label colour).
//!
//! Where v12 writes `NaN` (a link between two nodes at the same place), naiad draws nothing.

use std::collections::{HashMap, HashSet};

use naiad_core::jsmath;
use naiad_core::jsnum::to_string as js;
use naiad_core::svg::{Root, SvgWriter, Value, open_root};
use naiad_core::text::{Font, Measurer, Style};
use naiad_core::theme::Theme;
use naiad_core::v12::display_entities;

use crate::config::{MAX_SIZE, WardleyConfig};
use crate::model::{Flow, Node, Placed, Strategy, WardleyModel};

/// The stages when the source names none.
pub const DEFAULT_STAGES: [&str; 4] = ["Genesis", "Custom Built", "Product", "Commodity"];

fn s(v: impl Into<String>) -> Option<Value> {
    Some(Value::Str(v.into()))
}

fn n(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

/// The colours, as CSS variables named after v12's `wardley` theme variables
/// (`wardley.componentFill` is `--mermaid-wardley-componentFill`) with what v12's themes
/// derive them from as the fallback.
struct Colours {
    background: String,
    axis: String,
    axis_text: String,
    grid: String,
    component_fill: String,
    component_stroke: String,
    component_label: String,
    link: String,
    evolution: String,
    annotation_stroke: String,
    annotation_text: String,
    annotation_fill: String,
}

impl Colours {
    fn new(theme: &Theme) -> Self {
        let var = |name: &str, fallback: &str| format!("var(--mermaid-wardley-{name},{fallback})");
        let line = theme.color("lineColor");
        let text = theme.color("primaryTextColor");
        // The dark theme fills with `mainBkg` and draws evolution in a lighter red.
        let (fill, evolution) = if theme.dark() {
            (theme.color("mainBkg"), "#ff6b6b")
        } else {
            (theme.color("background"), "#dc3545")
        };
        Self {
            background: var("backgroundColor", &theme.color("background")),
            axis: var("axisColor", &line),
            axis_text: var("axisTextColor", &text),
            grid: var("gridColor", "lightgrey"),
            component_fill: var("componentFill", &fill),
            component_stroke: var("componentStroke", &line),
            component_label: var("componentLabelColor", &text),
            link: var("linkStroke", &line),
            evolution: var("evolutionStroke", evolution),
            annotation_stroke: var("annotationStroke", &line),
            annotation_text: var("annotationTextColor", &text),
            annotation_fill: var("annotationFill", &fill),
        }
    }
}

/// The sizes the render uses: the config's, with the source's `size`.
struct Frame {
    height: f64,
    padding: f64,
    chart_width: f64,
    chart_height: f64,
}

impl Frame {
    fn x(&self, v: f64) -> f64 {
        self.padding + (v / 100.0) * self.chart_width
    }

    fn y(&self, v: f64) -> f64 {
        self.height - self.padding - (v / 100.0) * self.chart_height
    }
}

/// The width and height a map is drawn at: the source's `size` (clamped to
/// [`MAX_SIZE`]), else the config's.
pub fn map_size(model: &WardleyModel, config: &WardleyConfig) -> (f64, f64) {
    match model.size {
        Some((w, h)) => (w.clamp(0.0, MAX_SIZE), h.clamp(0.0, MAX_SIZE)),
        None => (config.width, config.height),
    }
}

fn text(w: &mut SvgWriter, attrs: &[(&'static str, Option<Value>)], content: &str) {
    w.open("text", attrs);
    w.text(&display_entities(content));
    w.close();
}

fn line(
    w: &mut SvgWriter,
    class: Option<&str>,
    xy: [f64; 4],
    rest: &[(&'static str, Option<Value>)],
) {
    let mut a = vec![
        ("class", class.map(|c| Value::Str(c.to_owned()))),
        ("x1", n(xy[0])),
        ("y1", n(xy[1])),
        ("x2", n(xy[2])),
        ("y2", n(xy[3])),
    ];
    a.extend(rest.iter().cloned());
    w.leaf("line", &a);
}

fn marker(w: &mut SvgWriter, id: String, ref_x: f64, size: f64, orient: &str, d: &str, fill: &str) {
    w.open(
        "marker",
        &[
            ("id", s(id)),
            ("viewBox", s("0 0 10 10")),
            ("refX", n(ref_x)),
            ("refY", n(5.0)),
            ("markerWidth", n(size)),
            ("markerHeight", n(size)),
            ("orient", s(orient)),
        ],
    );
    w.leaf(
        "path",
        &[("d", s(d)), ("fill", s(fill)), ("stroke", s("none"))],
    );
    w.close();
}

/// A big arrow (an accelerator, or a deaccelerator pointing left) and its label.
fn big_arrow(w: &mut SvgWriter, p: &Placed, f: &Frame, left: bool, c: &Colours) {
    let (x, y) = (f.x(p.x), f.y(p.y));
    let (width, half, head) = (60.0, 15.0, 20.0);
    let pts: [(f64, f64); 7] = if left {
        [
            (x + width, y - half),
            (x + head, y - half),
            (x + head, y - half - 8.0),
            (x, y),
            (x + head, y + half + 8.0),
            (x + head, y + half),
            (x + width, y + half),
        ]
    } else {
        [
            (x, y - half),
            (x + width - head, y - half),
            (x + width - head, y - half - 8.0),
            (x + width, y),
            (x + width - head, y + half + 8.0),
            (x + width - head, y + half),
            (x, y + half),
        ]
    };
    let mut d = String::new();
    for (i, (px, py)) in pts.iter().enumerate() {
        d.push_str(if i == 0 { "M " } else { " L " });
        d.push_str(&format!("{} {}", js(*px), js(*py)));
    }
    d.push_str(" Z");
    w.leaf(
        "path",
        &[
            ("d", s(d)),
            ("fill", s("white")),
            ("stroke", s(&c.component_stroke)),
            ("stroke-width", n(1.0)),
        ],
    );
    text(
        w,
        &[
            ("x", n(x + width / 2.0)),
            ("y", n(y + half + 15.0)),
            ("text-anchor", s("middle")),
            ("font-size", n(10.0)),
            ("fill", s(&c.axis_text)),
            ("font-weight", s("bold")),
        ],
        &p.text,
    );
}

/// Writes the wardley map as an SVG document. Text is measured (for the annotations box) in
/// the theme's font.
pub fn render_wardley(
    model: &WardleyModel,
    config: &WardleyConfig,
    theme: &Theme,
    measurer: &dyn Measurer,
    id: &str,
) -> String {
    // Every theme variable is referenced before the root writes their declarations.
    let c = Colours::new(theme);
    let font = theme.font();
    let family = theme.value("fontFamily");
    let (width, height) = map_size(model, config);
    let padding = config.padding;
    let f = Frame {
        height,
        padding,
        chart_width: width - padding * 2.0,
        chart_height: height - padding * 2.0,
    };
    let r = config.node_radius;
    let square = r * 1.6;
    let axis_font = config.axis_font_size;
    let label_font = config.label_font_size;

    let mut w = SvgWriter::new();
    open_root(
        &mut w,
        &Root {
            class: "mermaid-wardley",
            roledescription: "wardley",
            view_box: [0.0, 0.0, width, height],
            use_max_width: config.use_max_width,
            id,
            title: naiad_core::preprocess::js_trim(&model.acc_title),
            desc: naiad_core::preprocess::js_trim(&model.acc_descr),
            theme,
            font_family: &font,
            font_size: None,
        },
    );
    w.open("g", &[("class", s("wardley-map"))]);
    w.leaf(
        "rect",
        &[
            ("class", s("wardley-background")),
            ("width", n(width)),
            ("height", n(height)),
            ("fill", s(&c.background)),
        ],
    );
    if !model.title.is_empty() {
        text(
            &mut w,
            &[
                ("class", s("wardley-title")),
                ("x", n(width / 2.0)),
                ("y", n(padding / 2.0)),
                ("fill", s(&c.axis_text)),
                ("font-size", n(axis_font * 1.05)),
                ("font-weight", s("bold")),
                ("text-anchor", s("middle")),
                ("dominant-baseline", s("middle")),
            ],
            &model.title,
        );
    }

    // The axes.
    w.open("g", &[("class", s("wardley-axes"))]);
    let axis = [("stroke", s(&c.axis)), ("stroke-width", n(1.0))];
    line(
        &mut w,
        None,
        [padding, height - padding, width - padding, height - padding],
        &axis,
    );
    line(
        &mut w,
        None,
        [padding, padding, padding, height - padding],
        &axis,
    );
    text(
        &mut w,
        &[
            ("class", s("wardley-axis-label wardley-axis-label-x")),
            ("x", n(padding + f.chart_width / 2.0)),
            ("y", n(height - padding / 4.0)),
            ("fill", s(&c.axis_text)),
            ("font-size", n(axis_font)),
            ("font-weight", s("bold")),
            ("text-anchor", s("middle")),
        ],
        "Evolution",
    );
    let (yx, yy) = (padding / 3.0, padding + f.chart_height / 2.0);
    text(
        &mut w,
        &[
            ("class", s("wardley-axis-label wardley-axis-label-y")),
            ("x", n(yx)),
            ("y", n(yy)),
            ("fill", s(&c.axis_text)),
            ("font-size", n(axis_font)),
            ("font-weight", s("bold")),
            ("text-anchor", s("middle")),
            ("transform", s(format!("rotate(-90 {} {})", js(yx), js(yy)))),
        ],
        "Visibility",
    );
    w.close();

    // The stages.
    let stages: Vec<&str> = match &model.stages {
        Some(st) if !st.is_empty() => st.iter().map(String::as_str).collect(),
        _ => DEFAULT_STAGES.to_vec(),
    };
    let spans: Vec<(f64, f64)> = match &model.stage_boundaries {
        Some(b) if b.len() == stages.len() => {
            let mut prev = 0.0;
            b.iter()
                .map(|&e| {
                    let span = (prev, e);
                    prev = e;
                    span
                })
                .collect()
        }
        _ => {
            let step = 1.0 / stages.len() as f64;
            (0..stages.len())
                .map(|i| (i as f64 * step, (i + 1) as f64 * step))
                .collect()
        }
    };
    w.open("g", &[("class", s("wardley-stages"))]);
    for (i, (stage, (start, end))) in stages.iter().zip(&spans).enumerate() {
        let sx = padding + start * f.chart_width;
        let ex = padding + end * f.chart_width;
        if i > 0 {
            line(
                &mut w,
                None,
                [sx, padding, sx, height - padding],
                &[
                    ("stroke", s(&c.axis)),
                    ("stroke-width", n(1.0)),
                    ("stroke-dasharray", s("5 5")),
                    ("opacity", n(0.8)),
                ],
            );
        }
        text(
            &mut w,
            &[
                ("class", s("wardley-stage-label")),
                ("x", n((sx + ex) / 2.0)),
                ("y", n(height - padding / 1.5)),
                ("fill", s(&c.axis_text)),
                ("font-size", n(axis_font - 2.0)),
                ("text-anchor", s("middle")),
            ],
            stage,
        );
    }
    w.close();

    if config.show_grid {
        w.open("g", &[("class", s("wardley-grid"))]);
        let grid = [("stroke", s(&c.grid)), ("stroke-dasharray", s("2 6"))];
        for i in 1..4 {
            let ratio = f64::from(i) / 4.0;
            let x = padding + f.chart_width * ratio;
            line(&mut w, None, [x, padding, x, height - padding], &grid);
            let y = height - padding - f.chart_height * ratio;
            line(&mut w, None, [padding, y, width - padding, y], &grid);
        }
        w.close();
    }

    let index: HashMap<&str, usize> = model
        .nodes
        .iter()
        .enumerate()
        .map(|(i, nd)| (nd.id.as_str(), i))
        .collect();
    let mut pos: Vec<(f64, f64)> = model
        .nodes
        .iter()
        .map(|nd| (f.x(nd.x), f.y(nd.y)))
        .collect();

    // The pipelines: the boxes, the links between their components, and their parents moved
    // onto the boxes.
    if !model.pipelines.is_empty() {
        let mut boxes = Vec::new();
        let mut links = Vec::new();
        for p in &model.pipelines {
            if p.component_ids.is_empty() {
                continue;
            }
            let mut sorted: Vec<usize> = p
                .component_ids
                .iter()
                .filter_map(|cid| index.get(cid.as_str()).copied())
                .collect();
            sorted.sort_by(|&a, &b| model.nodes[a].x.total_cmp(&model.nodes[b].x));
            for pair in sorted.windows(2) {
                let (a, b) = (pos[pair[0]], pos[pair[1]]);
                links.push([a.0, a.1, b.0, b.1]);
            }
            let (mut min_x, mut max_x, mut y) = (f64::INFINITY, f64::NEG_INFINITY, 0.0);
            for cid in &p.component_ids {
                if let Some(&i) = index.get(cid.as_str()) {
                    min_x = min_x.min(pos[i].0);
                    max_x = max_x.max(pos[i].0);
                    y = pos[i].1;
                }
            }
            if min_x != f64::INFINITY && max_x != f64::NEG_INFINITY {
                let box_height = r * 4.0;
                let top = y - box_height / 2.0;
                if let Some(&i) = index.get(p.node_id.as_str()) {
                    pos[i] = ((min_x + max_x) / 2.0, top - square / 6.0);
                }
                boxes.push([min_x - 15.0, top, max_x - min_x + 30.0, box_height]);
            }
        }
        w.open("g", &[("class", s("wardley-pipelines"))]);
        for b in boxes {
            w.leaf(
                "rect",
                &[
                    ("class", s("wardley-pipeline-box")),
                    ("x", n(b[0])),
                    ("y", n(b[1])),
                    ("width", n(b[2])),
                    ("height", n(b[3])),
                    ("fill", s("none")),
                    ("stroke", s(&c.component_stroke)),
                    ("stroke-width", n(1.5)),
                    ("rx", n(4.0)),
                    ("ry", n(4.0)),
                ],
            );
        }
        w.close();
        w.open("g", &[("class", s("wardley-pipeline-links"))]);
        for l in links {
            line(
                &mut w,
                Some("wardley-pipeline-evolution-link"),
                l,
                &[
                    ("stroke", s(&c.link)),
                    ("stroke-width", n(1.0)),
                    ("stroke-dasharray", s("4 4")),
                ],
            );
        }
        w.close();
    }

    // The links, then their labels.
    let in_pipeline: HashMap<&str, HashSet<&str>> = model
        .pipelines
        .iter()
        .map(|p| {
            (
                p.node_id.as_str(),
                p.component_ids.iter().map(String::as_str).collect(),
            )
        })
        .collect();
    let edge_radius = |nd: &Node| {
        if nd.is_pipeline_parent {
            square / 2f64.sqrt()
        } else {
            r
        }
    };
    let drawn: Vec<(usize, usize, &crate::model::Link)> = model
        .links
        .iter()
        .filter_map(|l| {
            let a = *index.get(l.source.as_str())?;
            let b = *index.get(l.target.as_str())?;
            if in_pipeline
                .get(l.target.as_str())
                .is_some_and(|set| set.contains(l.source.as_str()))
            {
                return None;
            }
            // v12 writes `NaN` for two nodes at the same place.
            let (dx, dy) = (pos[b].0 - pos[a].0, pos[b].1 - pos[a].1);
            (dx * dx + dy * dy).sqrt().is_normal().then_some((a, b, l))
        })
        .collect();
    w.open("g", &[("class", s("wardley-links"))]);
    let start = format!("url(#link-arrow-start-{id})");
    let end = format!("url(#link-arrow-end-{id})");
    for &(a, b, l) in &drawn {
        let ((sx, sy), (tx, ty)) = (pos[a], pos[b]);
        let (dx, dy) = (tx - sx, ty - sy);
        let dist = (dx * dx + dy * dy).sqrt();
        let (ra, rb) = (edge_radius(&model.nodes[a]), edge_radius(&model.nodes[b]));
        let class = if l.dashed {
            "wardley-link wardley-link--dashed"
        } else {
            "wardley-link"
        };
        line(
            &mut w,
            Some(class),
            [
                sx + (dx / dist) * ra,
                sy + (dy / dist) * ra,
                tx + (-dx / dist) * rb,
                ty + (-dy / dist) * rb,
            ],
            &[
                ("stroke", s(&c.link)),
                ("stroke-width", n(1.0)),
                // v12's style sheet makes dashed links `4 4`, over the renderer's `6 6`.
                (
                    "stroke-dasharray",
                    l.dashed.then(|| Value::Str("4 4".into())),
                ),
                (
                    "marker-end",
                    matches!(l.flow, Some(Flow::Forward | Flow::Bidirectional))
                        .then(|| Value::Str(end.clone())),
                ),
                (
                    "marker-start",
                    matches!(l.flow, Some(Flow::Backward | Flow::Bidirectional))
                        .then(|| Value::Str(start.clone())),
                ),
            ],
        );
    }
    for &(a, b, l) in &drawn {
        let Some(label) = l.label.as_deref().filter(|t| !t.is_empty()) else {
            continue;
        };
        let ((sx, sy), (tx, ty)) = (pos[a], pos[b]);
        let (dx, dy) = (tx - sx, ty - sy);
        let dist = (dx * dx + dy * dy).sqrt();
        let lx = (sx + tx) / 2.0 + (dy / dist) * 8.0;
        let ly = (sy + ty) / 2.0 + (-dx / dist) * 8.0;
        let mut angle = (jsmath::atan2(dy, dx) * 180.0) / std::f64::consts::PI;
        if !(-90.0..=90.0).contains(&angle) {
            angle += 180.0;
        }
        text(
            &mut w,
            &[
                ("class", s("wardley-link-label")),
                ("x", n(lx)),
                ("y", n(ly)),
                ("fill", s(&c.axis_text)),
                ("font-size", n(label_font)),
                ("text-anchor", s("middle")),
                ("dominant-baseline", s("middle")),
                (
                    "transform",
                    s(format!("rotate({} {} {})", js(angle), js(lx), js(ly))),
                ),
            ],
            label,
        );
    }
    w.close();

    // The trends.
    w.open("g", &[("class", s("wardley-trends"))]);
    let arrow = format!("url(#arrow-{id})");
    for t in &model.trends {
        let Some(&i) = index.get(t.node_id.as_str()) else {
            continue;
        };
        let (ox, oy) = pos[i];
        let (tx, ty) = (f.x(t.target_x), f.y(t.target_y));
        let (dx, dy) = (tx - ox, ty - oy);
        let dist = (dx * dx + dy * dy).sqrt();
        let short = r + 2.0;
        let (ex, ey) = if dist > short {
            (tx - (dx / dist) * short, ty - (dy / dist) * short)
        } else {
            (tx, ty)
        };
        line(
            &mut w,
            Some("wardley-trend"),
            [ox, oy, ex, ey],
            &[
                ("stroke", s(&c.evolution)),
                ("stroke-width", n(1.0)),
                ("stroke-dasharray", s("4 4")),
                ("marker-end", s(&arrow)),
            ],
        );
    }
    w.close();

    // The nodes.
    w.open("g", &[("class", s("wardley-nodes"))]);
    let tri = r * 1.2;
    let (cos30, sin30) = (
        jsmath::cos(std::f64::consts::PI / 6.0),
        jsmath::sin(std::f64::consts::PI / 6.0),
    );
    for (i, nd) in model.nodes.iter().enumerate() {
        let (x, y) = pos[i];
        let class = match &nd.class_name {
            Some(cn) if !cn.is_empty() => format!("wardley-node wardley-node--{cn}"),
            _ => "wardley-node".to_owned(),
        };
        w.open("g", &[("class", s(class))]);
        let circle =
            |w: &mut SvgWriter, class: Option<&str>, cx: f64, cy: f64, radius: f64, sw: f64| {
                w.leaf(
                    "circle",
                    &[
                        ("class", class.map(|c| Value::Str(c.to_owned()))),
                        ("cx", n(cx)),
                        ("cy", n(cy)),
                        ("r", n(radius)),
                        ("fill", s(&c.component_fill)),
                        ("stroke", s(&c.component_stroke)),
                        ("stroke-width", n(sw)),
                    ],
                );
            };
        let strategy = nd.source_strategy;
        if let Some(st) = strategy {
            let class = match st {
                Strategy::Outsource => "wardley-outsource-overlay",
                Strategy::Buy => "wardley-buy-overlay",
                Strategy::Build => "wardley-build-overlay",
                Strategy::Market => "wardley-market-overlay",
            };
            circle(&mut w, Some(class), x, y, r * 2.0, 1.0);
        }
        let anchor = nd.class_name.as_deref() == Some("anchor");
        if !nd.is_pipeline_parent && strategy != Some(Strategy::Market) && !anchor {
            circle(&mut w, None, x, y, r, 1.0);
        }
        if strategy == Some(Strategy::Market) {
            let top = (x, y - tri);
            let left = (x - tri * cos30, y + tri * sin30);
            let right = (x + tri * cos30, y + tri * sin30);
            for (p, q) in [(top, left), (left, right), (right, top)] {
                line(
                    &mut w,
                    Some("wardley-market-line"),
                    [p.0, p.1, q.0, q.1],
                    &[("stroke", s(&c.component_stroke)), ("stroke-width", n(1.0))],
                );
            }
            for p in [top, left, right] {
                circle(&mut w, Some("wardley-market-dot"), p.0, p.1, r * 0.7, 2.0);
            }
        }
        if nd.is_pipeline_parent {
            w.leaf(
                "rect",
                &[
                    ("x", n(x - square / 2.0)),
                    ("y", n(y - square / 2.0)),
                    ("width", n(square)),
                    ("height", n(square)),
                    ("fill", s(&c.component_fill)),
                    ("stroke", s(&c.component_stroke)),
                    ("stroke-width", n(1.0)),
                ],
            );
        }
        if nd.inertia {
            let mut offset = if nd.is_pipeline_parent {
                square / 2.0 + 15.0
            } else {
                r + 15.0
            };
            if strategy.is_some() {
                offset += r + 10.0;
            }
            let half = if nd.is_pipeline_parent {
                square
            } else {
                r * 2.0
            } / 2.0;
            line(
                &mut w,
                Some("wardley-inertia"),
                [x + offset, y - half, x + offset, y + half],
                &[("stroke", s(&c.component_stroke)), ("stroke-width", n(6.0))],
            );
        }
        let clamp = |v: f64| v.clamp(-MAX_SIZE, MAX_SIZE);
        let (ox, oy) = (nd.label_offset_x.map(clamp), nd.label_offset_y.map(clamp));
        let (lx, ly) = if anchor {
            (x + ox.unwrap_or(0.0), oy.map_or(y - 3.0, |o| y + o))
        } else {
            let extra = if strategy.is_some() { 10.0 } else { 0.0 };
            (
                x + ox.unwrap_or(config.node_label_offset + extra),
                y + oy.unwrap_or(-config.node_label_offset - extra),
            )
        };
        text(
            &mut w,
            &[
                ("x", n(lx)),
                ("y", n(ly)),
                ("class", s("wardley-node-label")),
                ("fill", s(&c.component_label)),
                ("font-size", n(label_font)),
                ("font-weight", s(if anchor { "bold" } else { "normal" })),
                ("text-anchor", s(if anchor { "middle" } else { "start" })),
                (
                    "dominant-baseline",
                    s(if anchor { "middle" } else { "auto" }),
                ),
            ],
            &nd.label,
        );
        w.close();
    }
    w.close();

    // The annotations and their box.
    if !model.annotations.is_empty() {
        w.open("g", &[("class", s("wardley-annotations"))]);
        for a in &model.annotations {
            let pts: Vec<(f64, f64)> = a
                .coordinates
                .iter()
                .map(|&(x, y)| (f.x(x), f.y(y)))
                .collect();
            for pair in pts.windows(2) {
                line(
                    &mut w,
                    Some("wardley-annotation-line"),
                    [pair[0].0, pair[0].1, pair[1].0, pair[1].1],
                    &[
                        ("stroke", s(&c.annotation_stroke)),
                        ("stroke-width", n(1.5)),
                        ("stroke-dasharray", s("4 4")),
                    ],
                );
            }
            for (x, y) in pts {
                w.open("g", &[("class", s("wardley-annotation"))]);
                w.leaf(
                    "circle",
                    &[
                        ("cx", n(x)),
                        ("cy", n(y)),
                        ("r", n(10.0)),
                        ("fill", s(&c.annotation_fill)),
                        ("stroke", s(&c.annotation_stroke)),
                        ("stroke-width", n(1.5)),
                    ],
                );
                text(
                    &mut w,
                    &[
                        ("x", n(x)),
                        ("y", n(y)),
                        ("text-anchor", s("middle")),
                        ("dominant-baseline", s("central")),
                        ("font-size", n(10.0)),
                        ("fill", s(&c.annotation_text)),
                        ("font-weight", s("bold")),
                    ],
                    &js(a.number),
                );
                w.close();
            }
        }
        if let Some((bx, by)) = model.annotations_box {
            let mut listed: Vec<_> = model
                .annotations
                .iter()
                .filter(|a| !a.text.is_empty())
                .collect();
            listed.sort_by(|a, b| a.number.total_cmp(&b.number));
            let lines: Vec<String> = listed
                .iter()
                .map(|a| format!("{}. {}", js(a.number), a.text))
                .collect();
            w.open("g", &[("class", s("wardley-annotations-box"))]);
            if !lines.is_empty() {
                let (pad, step, size) = (10.0, 16.0, 11.0);
                let font = Font {
                    family: family.clone(),
                    size,
                    weight: 400,
                };
                // `getComputedTextLength`, and `getBBox().height`: the font size.
                let widest = lines
                    .iter()
                    .map(|l| measurer.width(l, &font, Style::NONE))
                    .fold(0.0, f64::max);
                let box_w = widest + pad * 2.0 + 105.0;
                let box_h = lines.len() as f64 * step + pad * 2.0 + size / 2.0;
                let bx = f.x(bx).min(width - padding - box_w).max(padding);
                let by = f.y(by).min(height - padding - box_h).max(padding);
                w.leaf(
                    "rect",
                    &[
                        ("x", n(bx)),
                        ("y", n(by)),
                        ("width", n(box_w)),
                        ("height", n(box_h)),
                        ("fill", s(&c.annotation_fill)),
                        ("stroke", s(&c.annotation_stroke)),
                        ("stroke-width", n(1.5)),
                        ("rx", n(4.0)),
                        ("ry", n(4.0)),
                    ],
                );
                for (k, l) in lines.iter().enumerate() {
                    text(
                        &mut w,
                        &[
                            ("x", n(bx + pad)),
                            ("y", n(by + pad + (k + 1) as f64 * step)),
                            ("font-size", n(size)),
                            ("fill", s(&c.annotation_text)),
                            ("text-anchor", s("start")),
                            ("dominant-baseline", s("middle")),
                        ],
                        l,
                    );
                }
            }
            w.close();
        }
        w.close();
    }

    if !model.notes.is_empty() {
        w.open("g", &[("class", s("wardley-notes"))]);
        for note in &model.notes {
            text(
                &mut w,
                &[
                    ("x", n(f.x(note.x))),
                    ("y", n(f.y(note.y))),
                    ("text-anchor", s("start")),
                    ("font-size", n(11.0)),
                    ("fill", s(&c.axis_text)),
                    ("font-weight", s("bold")),
                ],
                &note.text,
            );
        }
        w.close();
    }
    for (list, class, left) in [
        (&model.accelerators, "wardley-accelerators", false),
        (&model.deaccelerators, "wardley-deaccelerators", true),
    ] {
        if !list.is_empty() {
            w.open("g", &[("class", s(class))]);
            for p in list {
                big_arrow(&mut w, p, &f, left, &c);
            }
            w.close();
        }
    }
    w.close();

    w.open("defs", &[]);
    let head = "M 0 0 L 10 5 L 0 10 z";
    marker(
        &mut w,
        format!("arrow-{id}"),
        9.0,
        6.0,
        "auto-start-reverse",
        head,
        &c.evolution,
    );
    marker(
        &mut w,
        format!("link-arrow-end-{id}"),
        9.0,
        5.0,
        "auto",
        head,
        &c.link,
    );
    marker(
        &mut w,
        format!("link-arrow-start-{id}"),
        1.0,
        5.0,
        "auto",
        "M 10 0 L 0 5 L 10 10 z",
        &c.link,
    );
    w.close();
    w.close();
    w.finish()
}
