// Ported from @mermaid-js/diagram-wardley 13.0.0-beta.5, `src/layout/layout.ts`,
// `src/layout/metrics.ts` and `src/layout/geometry.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The Wardley map's layout: v12's canvas (the config's or the map's `size`) inset by the
//! padding, coordinates projected onto it, pipelines moving their parents, links shortened to
//! their ends, labels measured, and the bounds grown over everything drawn.

use std::collections::{HashMap, HashSet};
use std::f64::consts::{PI, SQRT_2};

use naiad_core::jsnum::{max as js_max, min as js_min};
use naiad_core::text::{
    Font, LabelBox, LabelOptions, LabelSource, Markup, Measurer, layout_label_with,
};
use naiad_core::theme::Theme;
use naiad_core::{Diagnostic, Range};

use crate::config::{LayoutConfig, WardleyConfig};
use crate::model::{Accelerator, Drawn, Flow, Node, NodeClass, WardleyModel};
use crate::normalise::WARDLEY_LINK_DROPPED;

/// Custom stage boundaries outside [0, 1], clamped.
pub const WARDLEY_STAGE_CLAMPED: &str = "WARDLEY_STAGE_CLAMPED";

/// v12's default stages, drawn when the map has no `evolution`.
pub const DEFAULT_STAGES: [&str; 4] = ["Genesis", "Custom Built", "Product", "Commodity"];

/// v12 `wardleyRenderer.ts`'s fixed lengths, factors and dash patterns.
pub mod metrics {
    /// The CSS weight of normal text.
    pub const NORMAL: u16 = 400;
    /// Of bold text.
    pub const BOLD: u16 = 700;
    /// The title's font, `axisFontSize · 1.05`, at `padding / 2`.
    pub const TITLE_SCALE: f64 = 1.05;
    /// The axes' stroke.
    pub const AXIS_STROKE: f64 = 1.0;
    /// The x label `padding / 4` above the bottom edge.
    pub const X_LABEL_FACTOR: f64 = 1.0 / 4.0;
    /// The y label `padding / 3` from the left edge, rotated −90°.
    pub const Y_LABEL_FACTOR: f64 = 1.0 / 3.0;
    /// The y label's turn.
    pub const Y_LABEL_ROTATE: f64 = -90.0;
    /// Stage labels are `axisFontSize − 2`.
    pub const STAGE_FONT_DELTA: f64 = 2.0;
    /// At `H − padding / 1.5`.
    pub const STAGE_LABEL_DIVISOR: f64 = 1.5;
    /// The dividers' stroke.
    pub const STAGE_STROKE: f64 = 1.0;
    /// Their dashes.
    pub const STAGE_DASH: &str = "5 5";
    /// Their opacity.
    pub const STAGE_OPACITY: f64 = 0.8;
    /// Grid quarters.
    pub const GRID_DIVISIONS: usize = 4;
    /// The grid's stroke.
    pub const GRID_STROKE: f64 = 1.0;
    /// Its dashes.
    pub const GRID_DASH: &str = "2 6";
    /// A pipeline box's padding either side of its children.
    pub const PIPELINE_PAD: f64 = 15.0;
    /// Its height, in node radii.
    pub const PIPELINE_HEIGHT_FACTOR: f64 = 4.0;
    /// Its corner radius.
    pub const PIPELINE_RADIUS: f64 = 4.0;
    /// Its stroke.
    pub const PIPELINE_STROKE: f64 = 1.5;
    /// The parent's square, in node radii.
    pub const SQUARE_FACTOR: f64 = 1.6;
    /// The parent's centre `lift · square` above the box top.
    pub const LIFT: f64 = 1.0 / 6.0;
    /// The joins' stroke.
    pub const JOIN_STROKE: f64 = 1.0;
    /// Their dashes.
    pub const JOIN_DASH: &str = "4 4";
    /// A link's stroke.
    pub const LINK_STROKE: f64 = 1.0;
    /// A dashed link's dashes.
    pub const LINK_DASH: &str = "6 6";
    /// A link label's distance from the line.
    pub const LINK_LABEL_OFFSET: f64 = 8.0;
    /// Past ±90° a link label is turned over.
    pub const FLIP_ANGLE: f64 = 90.0;
    /// A trend's stroke.
    pub const TREND_STROKE: f64 = 1.0;
    /// Its dashes.
    pub const TREND_DASH: &str = "4 4";
    /// A trend is shortened by `nodeRadius + gap`.
    pub const TREND_GAP: f64 = 2.0;
    /// A link's arrowhead size.
    pub const HEAD_LINK: f64 = 5.0;
    /// A trend's.
    pub const HEAD_TREND: f64 = 6.0;
    /// The tip `tip · size` past the end.
    pub const HEAD_TIP: f64 = 0.1;
    /// The base `base · size` before it.
    pub const HEAD_BASE: f64 = 0.9;
    /// A node's stroke.
    pub const NODE_STROKE: f64 = 1.0;
    /// A strategy overlay, in node radii.
    pub const OVERLAY_FACTOR: f64 = 2.0;
    /// A market dot, in node radii.
    pub const DOT_FACTOR: f64 = 0.7;
    /// The dots' distance from the centre, in node radii.
    pub const SPREAD_FACTOR: f64 = 1.2;
    /// The lower dots' angle below the horizontal.
    pub const SPREAD_ANGLE: f64 = std::f64::consts::PI / 6.0;
    /// The dots' stroke.
    pub const DOT_STROKE: f64 = 2.0;
    /// The inertia bar's width.
    pub const INERTIA_WIDTH: f64 = 6.0;
    /// Its gap past the glyph.
    pub const INERTIA_GAP: f64 = 15.0;
    /// More with a strategy.
    pub const INERTIA_STRATEGY_GAP: f64 = 10.0;
    /// A label's shift with a strategy.
    pub const STRATEGY_SHIFT: f64 = 10.0;
    /// An anchor's label lift.
    pub const ANCHOR_LIFT: f64 = 3.0;
    /// An annotation marker's radius.
    pub const ANNOTATION_RADIUS: f64 = 10.0;
    /// Its stroke.
    pub const ANNOTATION_STROKE: f64 = 1.5;
    /// Its number's font size.
    pub const ANNOTATION_NUMBER_SIZE: f64 = 10.0;
    /// The box's line font size.
    pub const ANNOTATION_FONT_SIZE: f64 = 11.0;
    /// The box's line height.
    pub const ANNOTATION_LINE_HEIGHT: f64 = 16.0;
    /// The box's padding.
    pub const ANNOTATION_PADDING: f64 = 10.0;
    /// The box's extra width.
    pub const ANNOTATION_EXTRA_WIDTH: f64 = 105.0;
    /// The box's corner radius.
    pub const ANNOTATION_BOX_RADIUS: f64 = 4.0;
    /// The box's stroke.
    pub const ANNOTATION_BOX_STROKE: f64 = 1.5;
    /// A note's font size.
    pub const NOTE_FONT_SIZE: f64 = 11.0;
    /// An accelerator arrow's width.
    pub const ACCEL_WIDTH: f64 = 60.0;
    /// Its height.
    pub const ACCEL_HEIGHT: f64 = 30.0;
    /// Its head's length.
    pub const ACCEL_HEAD: f64 = 20.0;
    /// How far the head flares past the shaft.
    pub const ACCEL_FLARE: f64 = 8.0;
    /// Its stroke.
    pub const ACCEL_STROKE: f64 = 1.0;
    /// Its label's gap below the shaft.
    pub const ACCEL_LABEL_GAP: f64 = 15.0;
    /// Its label's font size.
    pub const ACCEL_FONT_SIZE: f64 = 10.0;
}

use metrics as m;

/// A point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    /// x.
    pub x: f64,
    /// y.
    pub y: f64,
}

const fn pt(x: f64, y: f64) -> Point {
    Point { x, y }
}

/// A straight line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Segment {
    /// Its start.
    pub from: Point,
    /// Its end.
    pub to: Point,
}

/// A rectangle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    /// Left.
    pub x: f64,
    /// Top.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

/// A text's `text-anchor`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    /// `start`.
    Start,
    /// `middle`.
    Middle,
}

impl Anchor {
    /// Its attribute value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Middle => "middle",
        }
    }
}

/// A text's `dominant-baseline`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Baseline {
    /// None written.
    Auto,
    /// `middle`.
    Middle,
    /// `central`.
    Central,
}

/// A placed text, laid out as a label.
#[derive(Debug, Clone, PartialEq)]
pub struct Text {
    /// Its box's left.
    pub x: f64,
    /// Its box's top.
    pub y: f64,
    /// Its width.
    pub width: f64,
    /// Its height.
    pub height: f64,
    /// The text as drawn: its runs' text, its lines joined by `\n`.
    pub text: String,
    /// Its font.
    pub font: Font,
    /// The anchor point.
    pub at: Point,
    /// The anchor.
    pub anchor: Anchor,
    /// The baseline.
    pub baseline: Baseline,
    /// Its turn about the anchor, in degrees.
    pub rotate: f64,
    /// Its laid-out lines.
    pub label: LabelBox,
    /// How it was read.
    pub markup: Markup,
}

/// The axes.
#[derive(Debug, Clone, PartialEq)]
pub struct Axes {
    /// The x axis.
    pub x: Segment,
    /// The y axis.
    pub y: Segment,
    /// "Evolution".
    pub x_label: Text,
    /// "Visibility".
    pub y_label: Text,
}

/// A stage.
#[derive(Debug, Clone, PartialEq)]
pub struct StageLayout {
    /// Its label.
    pub label: Text,
    /// The divider before it (none before the first).
    pub divider: Option<Segment>,
}

/// A pipeline box.
#[derive(Debug, Clone, PartialEq)]
pub struct PipelineLayout {
    /// The AST id.
    pub ast: String,
    /// The box.
    pub rect: Rect,
    /// The dashed joins between its children.
    pub joins: Vec<Segment>,
}

/// A drawn link.
#[derive(Debug, Clone, PartialEq)]
pub struct LinkLayout {
    /// The AST id.
    pub ast: String,
    /// The line.
    pub line: Segment,
    /// Dashed.
    pub dashed: bool,
    /// The arrowhead at the source.
    pub start_head: Option<[Point; 3]>,
    /// At the target.
    pub end_head: Option<[Point; 3]>,
    /// The label.
    pub label: Option<Text>,
}

/// A drawn trend.
#[derive(Debug, Clone, PartialEq)]
pub struct TrendLayout {
    /// The AST id.
    pub ast: String,
    /// The line.
    pub line: Segment,
    /// The head.
    pub head: [Point; 3],
}

/// What a node draws as its mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    /// A circle.
    Circle,
    /// A pipeline parent's square.
    Square,
    /// Nothing (an anchor, a market).
    None,
}

/// A drawn node.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeLayout {
    /// The AST id.
    pub ast: String,
    /// What it is.
    pub class: NodeClass,
    /// Its centre.
    pub point: Point,
    /// Its mark.
    pub glyph: Glyph,
    /// The mark's radius (half the square's side).
    pub radius: f64,
    /// The strategy overlay and its radius.
    pub overlay: Option<(String, f64)>,
    /// The market dots and their radius.
    pub market: Option<([Point; 3], f64)>,
    /// The inertia bar and its width.
    pub inertia: Option<(Segment, f64)>,
    /// Its label.
    pub label: Text,
}

/// A drawn annotation marker.
#[derive(Debug, Clone, PartialEq)]
pub struct AnnotationLayout {
    /// The AST id.
    pub ast: String,
    /// Its centre.
    pub point: Point,
    /// Its radius.
    pub radius: f64,
    /// Its number.
    pub label: Text,
}

/// The annotations box.
#[derive(Debug, Clone, PartialEq)]
pub struct AnnotationsBox {
    /// The AST id.
    pub ast: String,
    /// The box.
    pub rect: Rect,
    /// A line per annotation with text.
    pub lines: Vec<Text>,
}

/// A drawn note.
#[derive(Debug, Clone, PartialEq)]
pub struct NoteLayout {
    /// The AST id.
    pub ast: String,
    /// Its text.
    pub label: Text,
}

/// A drawn (de)accelerator.
#[derive(Debug, Clone, PartialEq)]
pub struct ArrowLayout {
    /// The AST id.
    pub ast: String,
    /// The arrow's outline.
    pub outline: [Point; 7],
    /// Its label.
    pub label: Text,
}

/// A laid-out Wardley map.
#[derive(Debug, Clone, PartialEq)]
pub struct WardleyLayout {
    /// The title.
    pub title: Option<Text>,
    /// The axes.
    pub axes: Axes,
    /// The stages.
    pub stages: Vec<StageLayout>,
    /// The grid lines.
    pub grid: Vec<Segment>,
    /// The pipelines.
    pub pipelines: Vec<PipelineLayout>,
    /// The links drawn.
    pub links: Vec<LinkLayout>,
    /// The trends.
    pub trends: Vec<TrendLayout>,
    /// The nodes, in model order.
    pub nodes: Vec<NodeLayout>,
    /// The annotation markers.
    pub annotations: Vec<AnnotationLayout>,
    /// The annotations box.
    pub annotations_box: Option<AnnotationsBox>,
    /// The notes.
    pub notes: Vec<NoteLayout>,
    /// The accelerators.
    pub accelerators: Vec<ArrowLayout>,
    /// The deaccelerators.
    pub deaccelerators: Vec<ArrowLayout>,
    /// What is drawn: v12's canvas grown over everything.
    pub bounds: Rect,
}

/// The fonts.
struct Fonts {
    title: Font,
    axis: Font,
    stage: Font,
    node: Font,
    anchor: Font,
    link: Font,
    annotation_number: Font,
    annotation: Font,
    note: Font,
    accelerator: Font,
}

/// Texts laid out by core's label layout in their font without wrapping, and boxed on `at`: the
/// first line where v12's `text-anchor` and `dominant-baseline` put v12's one line, any further
/// lines below it. A label is read by the label rule (`read_label`, #1368), which also gives the
/// render its one `MARKDOWN_NOT_READ`; a fixed text (an axis name, a default stage, an
/// annotation number) is plain.
struct Type<'a> {
    measurer: &'a dyn Measurer,
    theme: &'a Theme,
    fonts: Fonts,
}

/// What a text is: a fixed one, read as plain text, or an author's label.
enum Source<'a> {
    Fixed(&'a str),
    Label(&'a Drawn),
}

impl Type<'_> {
    fn place(
        &self,
        text: Source<'_>,
        font: &Font,
        at: Point,
        anchor: Anchor,
        baseline: Baseline,
        rotate: f64,
    ) -> Text {
        let source = match text {
            Source::Fixed(text) => LabelSource {
                text: text.to_owned(),
                markup: Markup::Plain,
            },
            Source::Label(d) => self.theme.read_label(&d.text, d.markdown),
        };
        let label = layout_label_with(
            &source.text,
            font,
            f64::INFINITY,
            self.measurer,
            LabelOptions {
                inline: Some(self.theme.inline()),
                markup: source.markup,
                ..LabelOptions::default()
            },
        );
        let width = label.width;
        let shift = match anchor {
            Anchor::Start => 0.0,
            Anchor::Middle => 0.5,
        };
        let text = label
            .lines
            .iter()
            .map(|line| line.iter().map(|run| run.text.as_str()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n");
        Text {
            x: at.x - shift * width,
            y: if baseline == Baseline::Auto {
                at.y - label.baseline
            } else {
                at.y - label.line_height / 2.0
            },
            width,
            // An empty text keeps one line's height, as v12's empty `<text>` had.
            height: label.height.max(label.line_height),
            text,
            font: font.clone(),
            at,
            anchor,
            baseline,
            rotate,
            markup: source.markup,
            label,
        }
    }
}

/// `text` moved by `(dx, dy)`.
fn shifted(mut t: Text, dx: f64, dy: f64) -> Text {
    t.x += dx;
    t.y += dy;
    t.at = pt(t.at.x + dx, t.at.y + dy);
    t
}

/// The canvas and its projection.
struct Frame {
    config: LayoutConfig,
    chart_width: f64,
    chart_height: f64,
}

impl Frame {
    fn x(&self, v: f64) -> f64 {
        self.config.padding + (v / 100.0) * self.chart_width
    }

    fn y(&self, v: f64) -> f64 {
        self.config.height - self.config.padding - (v / 100.0) * self.chart_height
    }
}

/// Lays out a Wardley map in px, warning about the options it replaces.
pub fn layout_wardley(
    model: &WardleyModel,
    config: &WardleyConfig,
    theme: &Theme,
    measurer: &dyn Measurer,
    warn: &mut Vec<Diagnostic>,
) -> WardleyLayout {
    let font_family = theme.value("fontFamily");
    let config = config.layout(model.size.as_ref(), warn);
    let LayoutConfig {
        width,
        height,
        padding,
        ..
    } = config;
    let frame = Frame {
        config,
        chart_width: width - padding * 2.0,
        chart_height: height - padding * 2.0,
    };
    let font = |size: f64, weight: u16| Font {
        family: font_family.to_owned(),
        size: size.max(0.0),
        weight,
    };
    let ty = Type {
        measurer,
        theme,
        fonts: Fonts {
            title: font(config.axis_font_size * m::TITLE_SCALE, m::BOLD),
            axis: font(config.axis_font_size, m::BOLD),
            stage: font(config.axis_font_size - m::STAGE_FONT_DELTA, m::NORMAL),
            node: font(config.label_font_size, m::NORMAL),
            anchor: font(config.label_font_size, m::BOLD),
            link: font(config.label_font_size, m::NORMAL),
            annotation_number: font(m::ANNOTATION_NUMBER_SIZE, m::BOLD),
            annotation: font(m::ANNOTATION_FONT_SIZE, m::NORMAL),
            note: font(m::NOTE_FONT_SIZE, m::BOLD),
            accelerator: font(m::ACCEL_FONT_SIZE, m::BOLD),
        },
    };
    let fonts = &ty.fonts;
    let title = model.drawn_title.as_ref().map(|t| {
        ty.place(
            Source::Label(t),
            &fonts.title,
            pt(width / 2.0, padding / 2.0),
            Anchor::Middle,
            Baseline::Middle,
            0.0,
        )
    });
    let axes = Axes {
        x: Segment {
            from: pt(padding, height - padding),
            to: pt(width - padding, height - padding),
        },
        y: Segment {
            from: pt(padding, padding),
            to: pt(padding, height - padding),
        },
        x_label: ty.place(
            Source::Fixed("Evolution"),
            &fonts.axis,
            pt(
                padding + frame.chart_width / 2.0,
                height - padding * m::X_LABEL_FACTOR,
            ),
            Anchor::Middle,
            Baseline::Auto,
            0.0,
        ),
        y_label: ty.place(
            Source::Fixed("Visibility"),
            &fonts.axis,
            pt(
                padding * m::Y_LABEL_FACTOR,
                padding + frame.chart_height / 2.0,
            ),
            Anchor::Middle,
            Baseline::Auto,
            m::Y_LABEL_ROTATE,
        ),
    };
    let stages = stages_of(model, &frame, &ty, warn);
    let grid = if config.show_grid {
        grid_of(&frame)
    } else {
        Vec::new()
    };
    let square = config.node_radius * m::SQUARE_FACTOR;
    let mut positions: Vec<Point> = model
        .nodes
        .iter()
        .map(|n| pt(frame.x(n.x), frame.y(n.y)))
        .collect();
    let index: HashMap<&str, usize> = model
        .nodes
        .iter()
        .enumerate()
        .map(|(k, n)| (n.id.as_str(), k))
        .collect();
    let pipelines = pipelines_of(model, &index, &mut positions, &config, square);
    let links = links_of(model, &index, &positions, &config, square, &ty, warn);
    let trends = trends_of(model, &index, &positions, &frame);
    let nodes = model
        .nodes
        .iter()
        .zip(&positions)
        .map(|(n, &p)| node_of(n, p, &config, square, &ty))
        .collect();
    let annotations = model
        .annotations
        .iter()
        .map(|a| {
            let point = pt(frame.x(a.x), frame.y(a.y));
            AnnotationLayout {
                ast: a.ast_id.clone(),
                point,
                radius: m::ANNOTATION_RADIUS,
                label: ty.place(
                    Source::Fixed(&naiad_core::jsnum::to_string(a.number)),
                    &fonts.annotation_number,
                    point,
                    Anchor::Middle,
                    Baseline::Central,
                    0.0,
                ),
            }
        })
        .collect();
    let annotations_box = annotations_box_of(model, &frame, &ty);
    let notes = model
        .notes
        .iter()
        .map(|n| NoteLayout {
            ast: n.ast_id.clone(),
            label: ty.place(
                Source::Label(&n.drawn),
                &fonts.note,
                pt(frame.x(n.x), frame.y(n.y)),
                Anchor::Start,
                Baseline::Auto,
                0.0,
            ),
        })
        .collect();
    let arrows = |list: &[Accelerator], left: bool| -> Vec<ArrowLayout> {
        list.iter()
            .map(|a| accelerator_of(a, left, &frame, &ty))
            .collect()
    };
    let mut layout = WardleyLayout {
        title,
        axes,
        stages,
        grid,
        pipelines,
        links,
        trends,
        nodes,
        annotations,
        annotations_box,
        notes,
        accelerators: arrows(&model.accelerators, false),
        deaccelerators: arrows(&model.deaccelerators, true),
        bounds: Rect {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        },
    };
    layout.bounds = bounds_of(&layout, width, height);
    layout
}

/// The stages: the author's or v12's four; custom widths only when every stage has a
/// boundary, each clamped to [0, 1] (one warning), in the author's order; else equal widths.
fn stages_of(
    model: &WardleyModel,
    frame: &Frame,
    ty: &Type<'_>,
    warn: &mut Vec<Diagnostic>,
) -> Vec<StageLayout> {
    let evolution = model.evolution.as_ref();
    let names: Vec<&str> = match evolution {
        Some(e) if !e.stages.is_empty() => e.stages.iter().map(String::as_str).collect(),
        _ => DEFAULT_STAGES.to_vec(),
    };
    let mut spans = Vec::new();
    match evolution {
        Some(e) if e.boundaries.len() == names.len() => {
            let clamped: Vec<f64> = e.boundaries.iter().map(|b| b.clamp(0.0, 1.0)).collect();
            if clamped.iter().zip(&e.boundaries).any(|(c, b)| c != b) {
                let list = |v: &[f64]| {
                    v.iter()
                        .map(|&b| naiad_core::jsnum::to_string(b))
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                warn.push(Diagnostic::warning(
                    WARDLEY_STAGE_CLAMPED,
                    format!(
                        "evolution boundaries {} are not all between 0 and 1; drawing {}",
                        list(&e.boundaries),
                        list(&clamped)
                    ),
                    Range::default(),
                ));
            }
            let mut previous = 0.0;
            for b in clamped {
                spans.push((previous, b));
                previous = b;
            }
        }
        _ => {
            let share = 1.0 / names.len() as f64;
            for i in 0..names.len() {
                spans.push((i as f64 * share, (i + 1) as f64 * share));
            }
        }
    }
    let LayoutConfig {
        padding, height, ..
    } = frame.config;
    let label_y = height - padding / m::STAGE_LABEL_DIVISOR;
    names
        .iter()
        .zip(spans)
        .enumerate()
        .map(|(i, (name, (from, to)))| {
            let start = padding + from * frame.chart_width;
            let end = padding + to * frame.chart_width;
            StageLayout {
                label: ty.place(
                    match evolution.and_then(|e| e.drawn.get(i)) {
                        Some(d) => Source::Label(d),
                        None => Source::Fixed(name),
                    },
                    &ty.fonts.stage,
                    pt((start + end) / 2.0, label_y),
                    Anchor::Middle,
                    Baseline::Auto,
                    0.0,
                ),
                divider: (i > 0).then_some(Segment {
                    from: pt(start, padding),
                    to: pt(start, height - padding),
                }),
            }
        })
        .collect()
}

/// Grid quarters: for each mark, its vertical then its horizontal line.
fn grid_of(frame: &Frame) -> Vec<Segment> {
    let LayoutConfig {
        padding,
        width,
        height,
        ..
    } = frame.config;
    let mut lines = Vec::new();
    for i in 1..m::GRID_DIVISIONS {
        let ratio = i as f64 / m::GRID_DIVISIONS as f64;
        let x = padding + frame.chart_width * ratio;
        let y = height - padding - frame.chart_height * ratio;
        lines.push(Segment {
            from: pt(x, padding),
            to: pt(x, height - padding),
        });
        lines.push(Segment {
            from: pt(padding, y),
            to: pt(width - padding, y),
        });
    }
    lines
}

/// Pipelines, in model order: dashed joins between the children by evolution, the box `pad`
/// past the outer children about the last child's line, and the parent moved to the box's
/// centre x, `lift · square` above its top. A later pipeline sees the moves of the earlier
/// ones.
fn pipelines_of(
    model: &WardleyModel,
    index: &HashMap<&str, usize>,
    positions: &mut [Point],
    config: &LayoutConfig,
    square: f64,
) -> Vec<PipelineLayout> {
    let mut out = Vec::new();
    for pipeline in &model.pipelines {
        let children: Vec<(Point, &Node)> = pipeline
            .component_ids
            .iter()
            .filter_map(|id| index.get(id.as_str()))
            .map(|&k| (positions[k], &model.nodes[k]))
            .collect();
        let Some(last) = children.last() else {
            continue;
        };
        let mut sorted = children.clone();
        // A stable sort by evolution, as `Array.prototype.sort`.
        sorted.sort_by(|a, b| js_compare(a.1.x - b.1.x));
        let joins = sorted
            .windows(2)
            .map(|w| Segment {
                from: w[0].0,
                to: w[1].0,
            })
            .collect();
        let min_x = children.iter().map(|c| c.0.x).fold(f64::INFINITY, js_min);
        let max_x = children
            .iter()
            .map(|c| c.0.x)
            .fold(f64::NEG_INFINITY, js_max);
        let box_height = config.node_radius * m::PIPELINE_HEIGHT_FACTOR;
        let top = last.0.y - box_height / 2.0;
        if let Some(&k) = index.get(pipeline.node_id.as_str()) {
            positions[k] = pt((min_x + max_x) / 2.0, top - square * m::LIFT);
        }
        out.push(PipelineLayout {
            ast: pipeline.ast_id.clone(),
            rect: Rect {
                x: min_x - m::PIPELINE_PAD,
                y: top,
                width: max_x - min_x + m::PIPELINE_PAD * 2.0,
                height: box_height,
            },
            joins,
        });
    }
    out
}

/// A comparator's result as `Array.prototype.sort` reads it (NaN is 0).
fn js_compare(d: f64) -> std::cmp::Ordering {
    if d < 0.0 {
        std::cmp::Ordering::Less
    } else if d > 0.0 {
        std::cmp::Ordering::Greater
    } else {
        std::cmp::Ordering::Equal
    }
}

/// v12's marker (`M 0 0 L 10 5 L 0 10 z`, `refX` 9 of 10) at `at`, pointing along the unit
/// vector `dir`, `size` long and wide: the two base corners and the tip.
fn head(at: Point, dir: Point, size: f64) -> [Point; 3] {
    let tip = pt(
        at.x + dir.x * m::HEAD_TIP * size,
        at.y + dir.y * m::HEAD_TIP * size,
    );
    let base = pt(
        at.x - dir.x * m::HEAD_BASE * size,
        at.y - dir.y * m::HEAD_BASE * size,
    );
    let half = size / 2.0;
    let normal = pt(-dir.y * half, dir.x * half);
    [
        pt(base.x + normal.x, base.y + normal.y),
        tip,
        pt(base.x - normal.x, base.y - normal.y),
    ]
}

/// Links: only between drawn nodes, never a child to its own parent, a self-link or between
/// coincident nodes; shortened by each end's radius; heads by flow; the label `labelOffset`
/// off the midpoint of the centres, rotated with the line, flipped past ±90°.
fn links_of(
    model: &WardleyModel,
    index: &HashMap<&str, usize>,
    positions: &[Point],
    config: &LayoutConfig,
    square: f64,
    ty: &Type<'_>,
    warn: &mut Vec<Diagnostic>,
) -> Vec<LinkLayout> {
    let end_radius = |n: &Node| {
        if n.is_pipeline_parent {
            square / SQRT_2
        } else {
            config.node_radius
        }
    };
    let mut coincident = 0usize;
    let mut out = Vec::new();
    // Each parent's children, from its first pipeline (upstream's `children` map).
    let mut children: HashMap<&str, HashSet<&str>> = HashMap::new();
    for p in &model.pipelines {
        children
            .entry(p.node_id.as_str())
            .or_insert_with(|| p.component_ids.iter().map(String::as_str).collect());
    }
    for link in &model.links {
        let (Some(&s), Some(&t)) = (
            index.get(link.source.as_str()),
            index.get(link.target.as_str()),
        ) else {
            continue;
        };
        if link.source == link.target {
            continue;
        }
        if children
            .get(link.target.as_str())
            .is_some_and(|c| c.contains(link.source.as_str()))
        {
            continue;
        }
        let (source, target) = (positions[s], positions[t]);
        let dx = target.x - source.x;
        let dy = target.y - source.y;
        let length = dx.hypot(dy);
        if length == 0.0 {
            coincident += 1;
            continue;
        }
        let u = pt(dx / length, dy / length);
        let from_r = end_radius(&model.nodes[s]);
        let to_r = end_radius(&model.nodes[t]);
        let from = pt(source.x + u.x * from_r, source.y + u.y * from_r);
        let to = pt(target.x - u.x * to_r, target.y - u.y * to_r);
        let forward = matches!(link.flow, Some(Flow::Forward | Flow::Bidirectional));
        let backward = matches!(link.flow, Some(Flow::Backward | Flow::Bidirectional));
        let label = link.drawn.as_ref().filter(|l| !l.text.is_empty()).map(|l| {
            let off = m::LINK_LABEL_OFFSET;
            let at = pt(
                (source.x + target.x) / 2.0 + u.y * off,
                (source.y + target.y) / 2.0 - u.x * off,
            );
            let mut rotate = (dy.atan2(dx) * 180.0) / PI;
            if !(-m::FLIP_ANGLE..=m::FLIP_ANGLE).contains(&rotate) {
                rotate += 180.0;
            }
            ty.place(
                Source::Label(l),
                &ty.fonts.link,
                at,
                Anchor::Middle,
                Baseline::Middle,
                rotate,
            )
        });
        out.push(LinkLayout {
            ast: link.ast_id.clone(),
            line: Segment { from, to },
            dashed: link.dashed,
            start_head: backward.then(|| head(from, pt(-u.x, -u.y), m::HEAD_LINK)),
            end_head: forward.then(|| head(to, u, m::HEAD_LINK)),
            label,
        });
    }
    // One warning per kind: the parser's names the links it could tell from the model.
    if coincident > 0 && !model.warnings.iter().any(|w| w == WARDLEY_LINK_DROPPED) {
        let what = if coincident == 1 {
            "A link is".to_owned()
        } else {
            format!("{coincident} links are")
        };
        warn.push(Diagnostic::warning(
            WARDLEY_LINK_DROPPED,
            format!("{what} not drawn: its ends are at the same place."),
            Range::default(),
        ));
    }
    out
}

/// Trends: from the node's point (a parent's moved one) to its target, shortened by
/// `nodeRadius + gap` when longer. A trend to its own point points right.
fn trends_of(
    model: &WardleyModel,
    index: &HashMap<&str, usize>,
    positions: &[Point],
    frame: &Frame,
) -> Vec<TrendLayout> {
    let shorten = frame.config.node_radius + m::TREND_GAP;
    let mut out = Vec::new();
    for trend in &model.trends {
        let Some(&k) = index.get(trend.node_id.as_str()) else {
            continue;
        };
        let from = positions[k];
        let target = pt(frame.x(trend.target_x), frame.y(trend.target_y));
        let dx = target.x - from.x;
        let dy = target.y - from.y;
        let length = dx.hypot(dy);
        let u = if length > 0.0 {
            pt(dx / length, dy / length)
        } else {
            pt(1.0, 0.0)
        };
        let to = if length > shorten {
            pt(target.x - u.x * shorten, target.y - u.y * shorten)
        } else {
            target
        };
        out.push(TrendLayout {
            ast: trend.ast_id.clone(),
            line: Segment { from, to },
            head: head(to, u, m::HEAD_TREND),
        });
    }
    out
}

/// A node: glyph, strategy overlay, market dots, inertia bar and label.
fn node_of(
    node: &Node,
    point: Point,
    config: &LayoutConfig,
    square: f64,
    ty: &Type<'_>,
) -> NodeLayout {
    let radius = config.node_radius;
    let parent = node.is_pipeline_parent;
    let strategy = node.source_strategy.as_deref();
    let glyph = if parent {
        Glyph::Square
    } else if strategy == Some("market") || node.class == NodeClass::Anchor {
        Glyph::None
    } else {
        Glyph::Circle
    };
    let glyph_radius = match glyph {
        Glyph::Square => square / 2.0,
        Glyph::Circle => radius,
        Glyph::None => 0.0,
    };
    let market = (strategy == Some("market")).then(|| {
        let spread = radius * m::SPREAD_FACTOR;
        let dx = spread * m::SPREAD_ANGLE.cos();
        let dy = spread * m::SPREAD_ANGLE.sin();
        (
            [
                pt(point.x, point.y - spread),
                pt(point.x - dx, point.y + dy),
                pt(point.x + dx, point.y + dy),
            ],
            radius * m::DOT_FACTOR,
        )
    });
    let inertia = node.inertia.then(|| {
        let half = if parent { square / 2.0 } else { radius };
        let mut offset = half + m::INERTIA_GAP;
        if strategy.is_some() {
            offset += radius + m::INERTIA_STRATEGY_GAP;
        }
        let x = point.x + offset;
        (
            Segment {
                from: pt(x, point.y - half),
                to: pt(x, point.y + half),
            },
            m::INERTIA_WIDTH,
        )
    });
    NodeLayout {
        ast: node.ast_id.clone(),
        class: node.class,
        point,
        glyph,
        radius: glyph_radius,
        overlay: strategy.map(|s| (s.to_owned(), radius * m::OVERLAY_FACTOR)),
        market,
        inertia,
        label: label_of(node, point, config, ty),
    }
}

/// A node's label: an anchor's centred and bold, `anchorLift` up; any other node's
/// `nodeLabelOffset` up and right (`strategyShift` further with a strategy), unless it sets
/// its own.
fn label_of(node: &Node, point: Point, config: &LayoutConfig, ty: &Type<'_>) -> Text {
    let (ox, oy) = (node.label_offset_x, node.label_offset_y);
    if node.class == NodeClass::Anchor {
        let at = pt(
            point.x + ox.unwrap_or(0.0),
            point.y + oy.unwrap_or(-m::ANCHOR_LIFT),
        );
        return ty.place(
            Source::Label(&node.drawn),
            &ty.fonts.anchor,
            at,
            Anchor::Middle,
            Baseline::Middle,
            0.0,
        );
    }
    let shift = if node.source_strategy.is_some() {
        m::STRATEGY_SHIFT
    } else {
        0.0
    };
    let at = pt(
        point.x + ox.unwrap_or(config.node_label_offset + shift),
        point.y + oy.unwrap_or(-(config.node_label_offset + shift)),
    );
    ty.place(
        Source::Label(&node.drawn),
        &ty.fonts.node,
        at,
        Anchor::Start,
        Baseline::Auto,
        0.0,
    )
}

/// The annotations box, only with `annotations` and an annotation with text: a line per such
/// annotation by number, the box sized from the widest and tallest, clamped to the chart.
fn annotations_box_of(
    model: &WardleyModel,
    frame: &Frame,
    ty: &Type<'_>,
) -> Option<AnnotationsBox> {
    let at = model.annotations_box.as_ref()?;
    if model.annotations.is_empty() {
        return None;
    }
    let mut texts: Vec<_> = model
        .annotations
        .iter()
        .filter(|a| !a.text.is_empty())
        .collect();
    if texts.is_empty() {
        return None;
    }
    texts.sort_by(|a, b| js_compare(a.number - b.number));
    // Measured once at the origin, moved into the box once it is placed.
    let measured: Vec<Text> = texts
        .iter()
        .map(|a| {
            let drawn = Drawn {
                text: format!(
                    "{}. {}",
                    naiad_core::jsnum::to_string(a.number),
                    a.drawn.text
                ),
                markdown: a.drawn.markdown,
            };
            ty.place(
                Source::Label(&drawn),
                &ty.fonts.annotation,
                pt(0.0, 0.0),
                Anchor::Start,
                Baseline::Middle,
                0.0,
            )
        })
        .collect();
    let width = measured
        .iter()
        .map(|t| t.width)
        .fold(f64::NEG_INFINITY, js_max)
        + m::ANNOTATION_PADDING * 2.0
        + m::ANNOTATION_EXTRA_WIDTH;
    // v12's slot per annotation, and below a text of several lines the room its further lines
    // take.
    let extra: Vec<f64> = measured
        .iter()
        .map(|t| t.height - t.label.line_height)
        .collect();
    let tallest = measured
        .iter()
        .map(|t| t.label.line_height)
        .fold(f64::NEG_INFINITY, js_max);
    let below: f64 = extra.iter().fold(0.0, |sum, e| sum + e);
    let height = texts.len() as f64 * m::ANNOTATION_LINE_HEIGHT
        + below
        + m::ANNOTATION_PADDING * 2.0
        + tallest / 2.0;
    let c = &frame.config;
    let x = js_max(
        c.padding,
        js_min(frame.x(at.x), c.width - c.padding - width),
    );
    let y = js_max(
        c.padding,
        js_min(frame.y(at.y), c.height - c.padding - height),
    );
    let mut before = 0.0;
    let lines = measured
        .into_iter()
        .zip(extra)
        .enumerate()
        .map(|(i, (t, e))| {
            let line = shifted(
                t,
                x + m::ANNOTATION_PADDING,
                y + m::ANNOTATION_PADDING + (i + 1) as f64 * m::ANNOTATION_LINE_HEIGHT + before,
            );
            before += e;
            line
        })
        .collect();
    Some(AnnotationsBox {
        ast: at.ast_id.clone(),
        rect: Rect {
            x,
            y,
            width,
            height,
        },
        lines,
    })
}

/// An accelerator pointing right, or a deaccelerator pointing left.
fn accelerator_of(a: &Accelerator, left: bool, frame: &Frame, ty: &Type<'_>) -> ArrowLayout {
    let x = frame.x(a.x);
    let y = frame.y(a.y);
    let top = y - m::ACCEL_HEIGHT / 2.0;
    let bottom = y + m::ACCEL_HEIGHT / 2.0;
    let shaft_end = if left {
        x + m::ACCEL_HEAD
    } else {
        x + m::ACCEL_WIDTH - m::ACCEL_HEAD
    };
    let tail = if left { x + m::ACCEL_WIDTH } else { x };
    let tip = if left { x } else { x + m::ACCEL_WIDTH };
    ArrowLayout {
        ast: a.ast_id.clone(),
        outline: [
            pt(tail, top),
            pt(shaft_end, top),
            pt(shaft_end, top - m::ACCEL_FLARE),
            pt(tip, y),
            pt(shaft_end, bottom + m::ACCEL_FLARE),
            pt(shaft_end, bottom),
            pt(tail, bottom),
        ],
        label: ty.place(
            Source::Label(&a.drawn),
            &ty.fonts.accelerator,
            pt(x + m::ACCEL_WIDTH / 2.0, bottom + m::ACCEL_LABEL_GAP),
            Anchor::Middle,
            Baseline::Auto,
            0.0,
        ),
    }
}

// ---- bounds -----------------------------------------------------------------------------------

/// `point` turned `degrees` clockwise about `centre`.
fn rotated(p: Point, centre: Point, degrees: f64) -> Point {
    if degrees == 0.0 {
        return p;
    }
    let a = degrees * (PI / 180.0);
    let (sin, cos) = (a.sin(), a.cos());
    let dx = p.x - centre.x;
    let dy = p.y - centre.y;
    pt(
        centre.x + dx * cos - dy * sin,
        centre.y + dx * sin + dy * cos,
    )
}

/// The union of what is drawn.
struct Bounds {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Bounds {
    fn point(&mut self, p: Point) {
        self.x0 = js_min(self.x0, p.x);
        self.y0 = js_min(self.y0, p.y);
        self.x1 = js_max(self.x1, p.x);
        self.y1 = js_max(self.y1, p.y);
    }

    fn add(&mut self, r: Rect) {
        self.point(pt(r.x, r.y));
        self.point(pt(r.x + r.width, r.y + r.height));
    }

    fn disc(&mut self, c: Point, r: f64) {
        self.add(Rect {
            x: c.x - r,
            y: c.y - r,
            width: 2.0 * r,
            height: 2.0 * r,
        });
    }

    fn line(&mut self, s: &Segment, width: f64) {
        self.disc(s.from, width / 2.0);
        self.disc(s.to, width / 2.0);
    }

    fn framed(&mut self, r: Rect, stroke: f64) {
        let half = stroke / 2.0;
        self.add(Rect {
            x: r.x - half,
            y: r.y - half,
            width: r.width + stroke,
            height: r.height + stroke,
        });
    }

    fn text(&mut self, t: &Text) {
        for p in [
            pt(t.x, t.y),
            pt(t.x + t.width, t.y),
            pt(t.x + t.width, t.y + t.height),
            pt(t.x, t.y + t.height),
        ] {
            self.point(rotated(p, t.at, t.rotate));
        }
    }
}

/// v12's canvas grown over everything drawn, stroke half-widths included.
fn bounds_of(l: &WardleyLayout, width: f64, height: f64) -> Rect {
    let mut b = Bounds {
        x0: f64::INFINITY,
        y0: f64::INFINITY,
        x1: f64::NEG_INFINITY,
        y1: f64::NEG_INFINITY,
    };
    b.add(Rect {
        x: 0.0,
        y: 0.0,
        width,
        height,
    });
    if let Some(t) = &l.title {
        b.text(t);
    }
    b.line(&l.axes.x, m::AXIS_STROKE);
    b.line(&l.axes.y, m::AXIS_STROKE);
    b.text(&l.axes.x_label);
    b.text(&l.axes.y_label);
    for s in &l.stages {
        b.text(&s.label);
        if let Some(d) = &s.divider {
            b.line(d, m::STAGE_STROKE);
        }
    }
    for g in &l.grid {
        b.line(g, m::GRID_STROKE);
    }
    for p in &l.pipelines {
        b.framed(p.rect, m::PIPELINE_STROKE);
        for j in &p.joins {
            b.line(j, m::JOIN_STROKE);
        }
    }
    for link in &l.links {
        b.line(&link.line, m::LINK_STROKE);
        for h in [&link.start_head, &link.end_head].into_iter().flatten() {
            for &p in h {
                b.point(p);
            }
        }
        if let Some(t) = &link.label {
            b.text(t);
        }
    }
    for t in &l.trends {
        b.line(&t.line, m::TREND_STROKE);
        for &p in &t.head {
            b.point(p);
        }
    }
    let stroke = m::NODE_STROKE / 2.0;
    for n in &l.nodes {
        if n.glyph != Glyph::None {
            b.disc(n.point, n.radius + stroke);
        }
        if let Some((_, r)) = &n.overlay {
            b.disc(n.point, r + stroke);
        }
        if let Some((dots, r)) = &n.market {
            for &d in dots {
                b.disc(d, r + m::DOT_STROKE / 2.0);
            }
        }
        if let Some((line, width)) = &n.inertia {
            b.line(line, *width);
        }
        b.text(&n.label);
    }
    for a in &l.annotations {
        b.disc(a.point, a.radius + m::ANNOTATION_STROKE / 2.0);
        b.text(&a.label);
    }
    if let Some(a) = &l.annotations_box {
        b.framed(a.rect, m::ANNOTATION_BOX_STROKE);
        for t in &a.lines {
            b.text(t);
        }
    }
    for n in &l.notes {
        b.text(&n.label);
    }
    for a in l.accelerators.iter().chain(&l.deaccelerators) {
        for &p in &a.outline {
            b.disc(p, m::ACCEL_STROKE / 2.0);
        }
        b.text(&a.label);
    }
    Rect {
        x: b.x0,
        y: b.y0,
        width: b.x1 - b.x0,
        height: b.y1 - b.y0,
    }
}
