// Draws what mermaid 12.3.0's `src/diagrams/gantt/ganttRenderer.js` draws, with the colours
// of `src/diagrams/gantt/styles.js` under the `redux-color` theme, in Mermaid 13's SVG style
// (`@mermaid-js/core` 13.0.0-alpha.2 root, theme aliases and typed writer).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a laid-out gantt chart. Mermaid 13 has no gantt chart yet,
//! so this output is naiad's own: the geometry is Mermaid 12's, the look is Mermaid 13's.

use naiad_core::Diagnostic;
use naiad_core::preprocess::js_trim;
use naiad_core::svg::{
    Attr, Root, SecurityLevel, SvgWriter, Value, check_link_target, check_url, open_root, translate,
};
use naiad_core::theme::Theme;

use crate::config::GanttConfig;
use crate::layout::{BarKind, GanttLayout, Placement};
use crate::model::{GanttModel, Task};

/// The title's size (v12 `.titleText { font-size: 18px }`).
const TITLE_SIZE: f64 = 18.0;
/// The axis labels' size (v12 `font-size: 10`).
const TICK_SIZE: f64 = 10.0;
/// A marker label's size (v12 `.vertText { font-size: 15px }`).
const VERT_SIZE: f64 = 15.0;
/// Bars' corner radius (v12 `rx`, `ry`).
const BAR_RADIUS: f64 = 3.0;
/// Bars' outline (v12 `.task { stroke-width: 2 }`).
const BAR_STROKE: f64 = 2.0;
/// Row bands' opacity (v12 `.section0 { opacity: 0.2 }`).
const ROW_OPACITY: f64 = 0.2;
/// Grid lines' opacity (v12 `.grid .tick { opacity: 0.8 }`).
const GRID_OPACITY: f64 = 0.8;
/// A milestone's square is drawn at this scale (v12 `.milestone { scale(0.8) }`).
const MILESTONE_SCALE: f64 = 0.8;

/// The gantt colours, as Mermaid 12 names them, and what they fall back to: a theme variable
/// (so the chart follows the theme) or a fixed colour. Each is drawn as
/// `var(--mermaid-<name>,<fallback>)`, so a page can restyle the chart.
enum Fallback {
    /// A theme variable.
    Theme(&'static str),
    /// A colour of the theme's `cScale` palette.
    Scale(usize),
    /// A fixed colour (Mermaid 12's, the same in all its themes).
    Fixed(&'static str),
}

const COLOURS: &[(&str, Fallback)] = &[
    ("taskBkgColor", Fallback::Theme("fillType0")),
    ("taskBorderColor", Fallback::Theme("primaryBorderColor")),
    ("taskTextColor", Fallback::Theme("textColor")),
    ("taskTextOutsideColor", Fallback::Theme("textColor")),
    ("taskTextClickableColor", Fallback::Fixed("#003163")),
    ("activeTaskBkgColor", Fallback::Theme("mainBkg")),
    (
        "activeTaskBorderColor",
        Fallback::Theme("primaryBorderColor"),
    ),
    ("doneTaskBkgColor", Fallback::Theme("secondaryColor")),
    (
        "doneTaskBorderColor",
        Fallback::Theme("secondaryBorderColor"),
    ),
    ("critBkgColor", Fallback::Fixed("red")),
    ("critBorderColor", Fallback::Fixed("#ff8888")),
    ("excludeBkgColor", Fallback::Theme("altBackground")),
    ("gridColor", Fallback::Theme("clusterBorder")),
    ("sectionBkgColor", Fallback::Scale(0)),
    ("altSectionBkgColor", Fallback::Theme("background")),
    ("sectionBkgColor2", Fallback::Scale(1)),
    ("vertLineColor", Fallback::Theme("primaryBorderColor")),
];

fn s(v: impl Into<String>) -> Option<Value> {
    Some(Value::Str(v.into()))
}

fn n(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

/// What [`render_gantt`] needs besides the model and layout.
pub struct RenderContext<'a> {
    /// The theme.
    pub theme: &'a Theme,
    /// The config.
    pub config: &'a GanttConfig,
    /// The render id.
    pub id: &'a str,
    /// Which link URLs are allowed.
    pub security_level: SecurityLevel,
}

/// Every colour the drawing uses, read before the root is written so that it declares the
/// theme aliases they refer to.
struct Paint {
    text: String,
    title: String,
    font: String,
    font_size: String,
    colours: Vec<(&'static str, String)>,
}

impl Paint {
    fn new(theme: &Theme) -> Self {
        let colours = COLOURS
            .iter()
            .map(|(name, fallback)| {
                let fallback = match fallback {
                    Fallback::Theme(v) => theme.color(v),
                    Fallback::Scale(i) => {
                        let scale = theme.palette("cScale");
                        if scale.is_empty() {
                            theme.color("primaryColor")
                        } else {
                            scale[i % scale.len()].clone()
                        }
                    }
                    Fallback::Fixed(c) => (*c).to_owned(),
                };
                (*name, format!("var(--mermaid-{name},{fallback})"))
            })
            .collect();
        Self {
            text: theme.color("textColor"),
            title: theme.color("titleColor"),
            font: theme.font(),
            font_size: theme.length("fontSize"),
            colours,
        }
    }

    /// The colour `name` of [`COLOURS`].
    fn var(&self, name: &str) -> String {
        self.colours
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, c)| c.clone())
            .unwrap_or_else(|| panic!("unknown gantt colour {name}"))
    }
}

/// The fill and outline of a bar, by its v12 state classes.
fn bar_paint(t: &Task, p: &Paint) -> (String, String) {
    let (fill, stroke) = if t.active {
        ("activeTaskBkgColor", "activeTaskBorderColor")
    } else if t.done {
        ("doneTaskBkgColor", "doneTaskBorderColor")
    } else if t.crit {
        ("critBkgColor", "critBorderColor")
    } else {
        ("taskBkgColor", "taskBorderColor")
    };
    let stroke = if t.crit { "critBorderColor" } else { stroke };
    (p.var(fill), p.var(stroke))
}

/// The row band's colour for section style `i` (v12: sections 0 and 2 coloured, 1 and 3 not).
fn row_fill(i: usize, p: &Paint) -> String {
    p.var(match i % 4 {
        0 => "sectionBkgColor",
        2 => "sectionBkgColor2",
        _ => "altSectionBkgColor",
    })
}

/// Writes the chart as an SVG document.
pub fn render_gantt(
    model: &GanttModel,
    layout: &GanttLayout,
    ctx: &RenderContext<'_>,
    warnings: &mut Vec<Diagnostic>,
) -> String {
    let theme = ctx.theme;
    let config = ctx.config;
    let p = Paint::new(theme);
    let mut w = SvgWriter::new();
    open_root(
        &mut w,
        &Root {
            class: "mermaid-gantt",
            roledescription: "gantt",
            view_box: [0.0, 0.0, layout.width, layout.height],
            use_max_width: config.use_max_width,
            id: ctx.id,
            title: js_trim(&model.acc_title),
            desc: js_trim(&model.acc_descr),
            theme,
            font_family: &p.font,
            font_size: Some(&p.font_size),
        },
    );

    draw_axes(layout, &p, &mut w);
    draw_rows(layout, &p, &mut w);
    draw_excludes(layout, &p, &mut w);
    draw_tasks(model, layout, ctx, &p, &mut w, warnings);
    draw_sections(layout, config, &p, &mut w);

    let title = js_trim(&model.title);
    if !title.is_empty() {
        let (x, y) = layout.title;
        w.open(
            "text",
            &[
                ("class", s("titleText")),
                ("x", n(x)),
                ("y", n(y)),
                ("text-anchor", s("middle")),
                ("fill", s(&p.title)),
                ("font-size", n(TITLE_SIZE)),
            ],
        );
        w.text(title);
        w.close();
    }
    w.close();
    w.finish()
}

/// The grid: one group per axis, a line and a label per tick.
fn draw_axes(layout: &GanttLayout, p: &Paint, w: &mut SvgWriter) {
    for axis in &layout.axes {
        w.open(
            "g",
            &[
                ("class", s(if axis.top { "grid top" } else { "grid" })),
                ("transform", s(translate(axis.at.0, axis.at.1))),
            ],
        );
        for tick in &axis.ticks {
            w.open(
                "g",
                &[
                    ("class", s("tick")),
                    ("transform", s(translate(tick.x, 0.0))),
                ],
            );
            w.leaf(
                "line",
                &[
                    ("y2", n(axis.y2)),
                    ("stroke", s(p.var("gridColor"))),
                    ("opacity", n(GRID_OPACITY)),
                ],
            );
            w.open(
                "text",
                &[
                    ("y", n(axis.text_y)),
                    ("dy", s(if axis.top { "0em" } else { "0.71em" })),
                    ("text-anchor", s("middle")),
                    ("fill", s(&p.text)),
                    ("font-size", n(TICK_SIZE)),
                ],
            );
            w.text(&tick.label);
            w.close();
            w.close();
        }
        w.close();
    }
}

fn draw_rows(layout: &GanttLayout, p: &Paint, w: &mut SvgWriter) {
    if layout.rows.is_empty() {
        return;
    }
    w.open("g", &[("class", s("rows"))]);
    for row in &layout.rows {
        let r = &row.rect;
        w.leaf(
            "rect",
            &[
                ("class", s(&row.class)),
                ("x", n(r.x)),
                ("y", n(r.y)),
                ("width", n(r.width)),
                ("height", n(r.height)),
                ("fill", s(row_fill(row.style, p))),
                ("opacity", n(ROW_OPACITY)),
            ],
        );
    }
    w.close();
}

fn draw_excludes(layout: &GanttLayout, p: &Paint, w: &mut SvgWriter) {
    if layout.excludes.is_empty() {
        return;
    }
    w.open("g", &[("class", s("excludes"))]);
    for e in &layout.excludes {
        let r = &e.rect;
        w.leaf(
            "rect",
            &[
                ("class", s("exclude-range")),
                ("data-day", s(&e.day)),
                ("x", n(r.x)),
                ("y", n(r.y)),
                ("width", n(r.width)),
                ("height", n(r.height)),
                ("fill", s(p.var("excludeBkgColor"))),
            ],
        );
    }
    w.close();
}

fn draw_tasks(
    model: &GanttModel,
    layout: &GanttLayout,
    ctx: &RenderContext<'_>,
    p: &Paint,
    w: &mut SvgWriter,
    warnings: &mut Vec<Diagnostic>,
) {
    if layout.bars.is_empty() {
        return;
    }
    let c = ctx.config;
    w.open("g", &[("class", s("tasks"))]);
    for (bar, label) in layout.bars.iter().zip(&layout.labels) {
        let t = &model.tasks[bar.task];
        w.open("g", &[("class", s(&bar.class)), ("data-id", s(&bar.id))]);
        let href = model
            .links
            .iter()
            .find(|(id, _)| *id == t.id)
            .and_then(|(_, url)| check_url(url, ctx.security_level, None, warnings));
        if let Some(href) = &href {
            let target = check_link_target(Some("_top"), warnings);
            w.open(
                "a",
                &[
                    ("href", s(href.clone())),
                    ("target", target.map(Value::Str)),
                ],
            );
        }
        let r = &bar.rect;
        match bar.kind {
            BarKind::Task => {
                let (fill, stroke) = bar_paint(t, p);
                w.leaf(
                    "rect",
                    &[
                        ("id", s(format!("{}-{}", ctx.id, bar.id))),
                        ("x", n(r.x)),
                        ("y", n(r.y)),
                        ("width", n(r.width)),
                        ("height", n(r.height)),
                        ("rx", n(BAR_RADIUS)),
                        ("ry", n(BAR_RADIUS)),
                        ("fill", s(fill)),
                        ("stroke", s(stroke)),
                        ("stroke-width", n(BAR_STROKE)),
                    ],
                );
            }
            BarKind::Milestone => {
                let (fill, stroke) = bar_paint(t, p);
                let (cx, cy) = (r.x + r.width / 2.0, r.y + r.height / 2.0);
                let half = r.height * MILESTONE_SCALE * std::f64::consts::FRAC_1_SQRT_2;
                w.leaf(
                    "polygon",
                    &[
                        ("id", s(format!("{}-{}", ctx.id, bar.id))),
                        (
                            "points",
                            Some(Value::Points(vec![
                                cx,
                                cy - half,
                                cx + half,
                                cy,
                                cx,
                                cy + half,
                                cx - half,
                                cy,
                            ])),
                        ),
                        ("fill", s(fill)),
                        ("stroke", s(stroke)),
                        ("stroke-width", n(BAR_STROKE)),
                    ],
                );
            }
            BarKind::Vert => {
                w.leaf(
                    "rect",
                    &[
                        ("id", s(format!("{}-{}", ctx.id, bar.id))),
                        ("x", n(r.x)),
                        ("y", n(r.y)),
                        ("width", n(r.width)),
                        ("height", n(r.height)),
                        ("fill", s(p.var("vertLineColor"))),
                    ],
                );
            }
        }
        let clickable = t.classes.iter().any(|c| c == "clickable");
        let (anchor, fill, size) = match (bar.kind, label.placement) {
            (BarKind::Vert, _) => ("middle", p.var("vertLineColor"), VERT_SIZE),
            (_, Placement::Inside) => ("middle", p.var("taskTextColor"), c.font_size),
            (_, Placement::Left) => ("end", p.var("taskTextOutsideColor"), c.font_size),
            (_, Placement::Right) => ("start", p.var("taskTextOutsideColor"), c.font_size),
        };
        let fill = if clickable && bar.kind != BarKind::Vert {
            p.var("taskTextClickableColor")
        } else {
            fill
        };
        let attrs: Vec<Attr> = vec![
            ("id", s(format!("{}-{}-text", ctx.id, label.id))),
            ("x", n(label.x)),
            ("y", n(label.y)),
            ("text-anchor", s(anchor)),
            ("fill", s(fill)),
            ("font-size", n(size)),
            ("font-weight", clickable.then(|| Value::Str("bold".into()))),
        ];
        w.open("text", &attrs);
        w.text(&label.text);
        w.close();
        if href.is_some() {
            w.close();
        }
        w.close();
    }
    w.close();
}

fn draw_sections(layout: &GanttLayout, c: &GanttConfig, p: &Paint, w: &mut SvgWriter) {
    if layout.sections.is_empty() {
        return;
    }
    w.open("g", &[("class", s("sections"))]);
    for sec in &layout.sections {
        w.open(
            "text",
            &[
                ("class", s(&sec.class)),
                ("x", n(sec.x)),
                ("y", n(sec.y)),
                (
                    "dy",
                    s(format!("{}em", naiad_core::jsnum::to_string(sec.dy))),
                ),
                ("dominant-baseline", s("central")),
                ("fill", s(&p.text)),
                ("font-size", n(c.section_font_size)),
            ],
        );
        for (j, row) in sec.rows.iter().enumerate() {
            w.open(
                "tspan",
                &[
                    ("x", n(sec.x)),
                    ("dy", (j > 0).then(|| Value::Str("1em".into()))),
                ],
            );
            w.text(row);
            w.close();
        }
        w.close();
    }
    w.close();
}
