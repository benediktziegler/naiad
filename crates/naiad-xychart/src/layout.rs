// Ported from @mermaid-js/diagram-xychart 13.0.0, `src/layout/layout.ts`,
// `src/layout/axis.ts`, `src/layout/legend.ts`, `src/layout/text.ts`, `src/layout/scale.ts`,
// `src/layout/walk.ts`, `src/layout/metrics.ts` and `src/layout/types.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// `scale.ts` re-implements parts of d3-array, d3-scale and d3-shape: Copyright 2010-2026 Mike
// Bostock. ISC License (see THIRD_PARTY_NOTICES).

//! The XY chart layout: everything placed in px on v12's canvas (`0 0 width height`), with
//! nothing left for the renderer to compute but SVG syntax. Text is placed as v12 placed it:
//! an anchor point, `text-anchor`, a baseline and a rotation about the anchor; its box is the
//! measured text about the anchor before the rotation.

use std::collections::HashMap;

use naiad_core::jsnum;
use naiad_core::text::{
    Font, Inline, LabelBox, LabelOptions, LabelSource, Markup, Measurer, Style, layout_label_with,
};
use naiad_core::v12::d3::ticks as d3_ticks;
use naiad_core::{Diagnostic, Range};

use crate::clear::{
    BarLabelInput, CollisionIndex, LineObstacle, PendingLabel, bars_grid, default_point_label,
    line_obstacles, place_bar_data_label, resolve_point_labels,
};
use crate::config::{AxisOptions, Options};
use crate::model::{Orientation, PlotKind, XAxis, XyChartModel};

/// An axis range is empty (min = max): its values are drawn at the axis middle.
pub const XYCHART_EMPTY_RANGE: &str = "XYCHART_EMPTY_RANGE";
/// A plot has fewer values than categories: those points are not drawn.
pub const XYCHART_MISSING_VALUE: &str = "XYCHART_MISSING_VALUE";
/// No bar has room for a data label: none are drawn.
pub const XYCHART_LABEL_TOO_SMALL: &str = "XYCHART_LABEL_TOO_SMALL";

/// v12's fixed lengths and ratios.
pub(crate) mod metrics {
    pub const BAR_PADDING: f64 = 0.05;
    pub const MAX_OUTER_PADDING: f64 = 0.2;
    pub const BAR_TO_TICK: f64 = 0.7;
    pub const LEGEND_MARKER: f64 = 0.75;
    pub const LEGEND_ITEM_SPACING: f64 = 0.5;
    pub const LEGEND_MARKER_SPACING: f64 = 0.35;
    pub const POINT_LABEL_FONT_SIZE: f64 = 12.0;
    pub const POINT_LABEL_OFFSET: f64 = 10.0;
    pub const DATA_LABEL_CHAR_WIDTH: f64 = 0.7;
    pub const DATA_LABEL_MARGIN: f64 = 10.0;
    pub const DATA_LABEL_START: f64 = 0.7;
    pub const DATA_LABEL_STEP: f64 = 1.0;
    pub const DATA_LABEL_MIN_SIZE: f64 = 8.0;
    pub const LABEL_CLEARANCE: f64 = 4.0;
    pub const LABEL_NUDGE_STEP: f64 = 4.0;
    pub const LABEL_MAX_NUDGE_STEPS: f64 = 32.0;
    pub const LABEL_GRID_MIN_CELL: f64 = 24.0;
    pub const LABEL_GRID_CELL_CAP: usize = 16;
    pub const LABEL_GRID_MAX_SPAN: i64 = 32;
    pub const POINT_LABEL_STEP: f64 = 12.0;
    pub const TICK_COUNT: f64 = 10.0;
    pub const INITIAL_AXIS_LENGTH: f64 = 10.0;
    pub const VALUE_LIMIT: f64 = 1e300;
}
use metrics::*;

/// The CSS weight XY chart text is measured and drawn at: v12 sets none, so normal.
const NORMAL_WEIGHT: u16 = 400;

/// The most steps the data-label fit takes after its halving (v12 stepped without end).
const MAX_FIT_STEPS: usize = 1_000_000;

/// A point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    /// x.
    pub x: f64,
    /// y.
    pub y: f64,
}

/// A rectangle, its top-left corner at `x`, `y`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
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

/// A straight stroke from `(x1, y1)` to `(x2, y2)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Segment {
    /// Start x.
    pub x1: f64,
    /// Start y.
    pub y1: f64,
    /// End x.
    pub x2: f64,
    /// End y.
    pub y2: f64,
}

/// `text-anchor`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    /// `start`.
    Start,
    /// `middle`.
    Middle,
    /// `end`.
    End,
}

impl Anchor {
    /// The attribute value.
    pub fn as_str(self) -> &'static str {
        match self {
            Anchor::Start => "start",
            Anchor::Middle => "middle",
            Anchor::End => "end",
        }
    }

    /// How far left of the anchor a box starts, in box widths.
    fn shift(self) -> f64 {
        match self {
            Anchor::Start => 0.0,
            Anchor::Middle => 0.5,
            Anchor::End => 1.0,
        }
    }
}

/// Where the anchor is on the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Baseline {
    /// Its top (v12 `text-before-edge`).
    Top,
    /// Its hanging baseline (v12 `hanging`, a data label inside a vertical bar).
    Hanging,
    /// Its middle.
    Middle,
    /// Its alphabetic baseline (v12 `auto`, a data label outside its bar).
    Alphabetic,
}

impl Baseline {
    /// v12's `dominant-baseline`.
    pub fn dominant(self) -> &'static str {
        match self {
            Baseline::Top => "text-before-edge",
            Baseline::Hanging => "hanging",
            Baseline::Middle => "middle",
            Baseline::Alphabetic => "auto",
        }
    }
}

/// A placed text.
#[derive(Debug, Clone, PartialEq)]
pub struct XyText {
    /// The anchor's x.
    pub x: f64,
    /// The anchor's y.
    pub y: f64,
    /// The text as written.
    pub text: String,
    /// `text-anchor`.
    pub anchor: Anchor,
    /// The baseline.
    pub baseline: Baseline,
    /// Degrees clockwise about the anchor.
    pub rotation: f64,
    /// The font size.
    pub font_size: f64,
    /// The text's box before the rotation.
    pub bbox: Rect,
    /// Core label layout's lines, for labels (absent for plain text: tick numbers, data
    /// labels).
    pub label: Option<LabelBox>,
    /// Set on a bar data label when collision avoidance moved it to the opposite side of its
    /// bar from the plot's default (`data_labels_outside`), so the renderer picks the matching
    /// ink (D749).
    pub outside: Option<bool>,
}

/// Where an axis is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    /// Below the plot.
    Bottom,
    /// Left of the plot.
    Left,
    /// Above the plot.
    Top,
}

impl Position {
    /// The name in the axis's class.
    pub fn as_str(self) -> &'static str {
        match self {
            Position::Bottom => "bottom",
            Position::Left => "left",
            Position::Top => "top",
        }
    }
}

/// One tick of an axis.
#[derive(Debug, Clone, PartialEq)]
pub struct Tick {
    /// Its coordinate along the axis.
    pub at: f64,
    /// Its stroke, when shown.
    pub line: Option<Segment>,
    /// Its label, when shown.
    pub label: Option<XyText>,
}

/// An axis's drawn parts.
#[derive(Debug, Clone, PartialEq)]
pub struct AxisLayout {
    /// Where it is.
    pub position: Position,
    /// The AST id of the `x-axis`/`y-axis` statement.
    pub ast: Option<String>,
    /// The ticks, in v12's order.
    pub ticks: Vec<Tick>,
    /// The ticks' stroke width.
    pub tick_width: f64,
    /// The axis line, when shown.
    pub line: Option<Segment>,
    /// Its stroke width.
    pub line_width: f64,
    /// The title, when shown.
    pub title: Option<XyText>,
}

/// One drawn bar.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bar {
    /// The bar.
    pub rect: Rect,
    /// The value, held to ±1e300.
    pub value: f64,
}

/// A plot's drawn parts.
#[derive(Debug, Clone, PartialEq)]
pub enum PlotLayout {
    /// Bars.
    Bar {
        /// The plot's index.
        index: usize,
        /// Its AST id.
        ast: String,
        /// One per data point with a value.
        bars: Vec<Bar>,
        /// `showDataLabel`'s values.
        data_labels: Vec<XyText>,
        /// `showDataLabelOutsideBar`: the labels sit on the canvas beside their bars, so the
        /// renderer draws them in `xyChartDataLabelOutsideColor` (D749).
        data_labels_outside: bool,
    },
    /// A line.
    Line {
        /// The plot's index.
        index: usize,
        /// Its AST id.
        ast: String,
        /// The points inside the plot box, in runs: each a stretch of the line the box keeps.
        runs: Vec<Vec<Point>>,
        /// d3 `line()`'s path through the runs.
        path: String,
        /// The stroke width.
        stroke_width: f64,
        /// The point labels.
        point_labels: Vec<XyText>,
    },
}

/// One legend row.
#[derive(Debug, Clone, PartialEq)]
pub struct LegendRow {
    /// The plot's index.
    pub index: usize,
    /// The plot's AST id.
    pub ast: String,
    /// A bar plot's square marker.
    pub swatch: Option<Rect>,
    /// A line plot's marker stroke and its width.
    pub stroke: Option<(Segment, f64)>,
    /// The name.
    pub label: XyText,
}

/// A laid-out XY chart.
#[derive(Debug, Clone, PartialEq)]
pub struct XyChartLayout {
    /// `useMaxWidth`.
    pub use_max_width: bool,
    /// The canvas width.
    pub width: f64,
    /// The canvas height.
    pub height: f64,
    /// The data axis.
    pub x_axis: AxisLayout,
    /// The value axis.
    pub y_axis: AxisLayout,
    /// The plots, in model order.
    pub plots: Vec<PlotLayout>,
    /// The legend rows (empty: no legend).
    pub legend: Vec<LegendRow>,
    /// The title.
    pub title: Option<XyText>,
    /// The canvas, grown to cover everything drawn.
    pub bounds: Rect,
}

// ---- text ----------------------------------------------------------------------------------

/// A measured text.
#[derive(Debug, Clone)]
pub(crate) struct Measured {
    pub(crate) text: String,
    pub(crate) size: f64,
    pub(crate) width: f64,
    pub(crate) height: f64,
    pub(crate) line_height: f64,
    pub(crate) baseline: f64,
    pub(crate) label: Option<LabelBox>,
}

struct Texts<'a> {
    measurer: &'a dyn Measurer,
    inline: &'a Inline,
    family: String,
    /// `markdownAlwaysOn`, for the label handler.
    markdown_always_on: bool,
    /// The texts the parser marked as quoted markdown strings.
    marked: std::collections::HashSet<String>,
}

/// Whether a text is a number as v12's categories and labels hold one: a value, never markdown
/// (`1.` is no list item). Upstream's `/^[-+]?(?:\d+\.?\d*|\.\d+)$/`.
fn is_number(text: &str) -> bool {
    let t = text.strip_prefix(['-', '+']).unwrap_or(text);
    let (before, after) = match t.split_once('.') {
        Some((a, b)) => (a, Some(b)),
        None => (t, None),
    };
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if before.is_empty() {
        // `.5`: digits after the point alone.
        return after.is_some_and(|a| !a.is_empty() && digits(a));
    }
    digits(before) && after.is_none_or(digits)
}

impl Texts<'_> {
    fn font(&self, size: f64) -> Font {
        Font {
            family: self.family.clone(),
            size,
            weight: NORMAL_WEIGHT,
        }
    }

    /// The label source of `text`: a text the parser marked is markdown without its backticks;
    /// any other is read by the label handler; a number is plain in every mode.
    fn source(&self, text: &str) -> LabelSource {
        if is_number(text) {
            return LabelSource {
                text: text.to_owned(),
                markup: Markup::Plain,
            };
        }
        let markdown = self.marked.contains(text);
        let read = if markdown {
            &text[1..text.len() - 1]
        } else {
            text
        };
        naiad_core::text::read_label(read, markdown, self.markdown_always_on, self.inline)
    }

    fn label(&self, text: &str, size: f64) -> Measured {
        let src = self.source(text);
        let label = layout_label_with(
            &src.text,
            &self.font(size),
            f64::INFINITY,
            self.measurer,
            LabelOptions {
                inline: Some(self.inline),
                markup: src.markup,
                ..LabelOptions::default()
            },
        );
        Measured {
            text: text.to_owned(),
            size,
            width: label.width,
            height: label.height,
            line_height: label.line_height,
            baseline: label.baseline,
            label: Some(label),
        }
    }

    fn plain(&self, text: &str, size: f64) -> Measured {
        let font = self.font(size);
        let m = self.measurer.metrics(&font);
        Measured {
            text: text.to_owned(),
            size,
            width: self.measurer.width(text, &font, Style::NONE),
            height: m.line_height,
            line_height: m.line_height,
            baseline: m.ascent,
            label: None,
        }
    }

    /// The widest and tallest; zero wide and one line high for none.
    fn max(&self, texts: &[Measured], size: f64) -> (f64, f64) {
        if texts.is_empty() {
            return (0.0, self.measurer.metrics(&self.font(size)).line_height);
        }
        texts.iter().fold((0.0, 0.0), |(w, h), t| {
            (jsnum::max(w, t.width), jsnum::max(h, t.height))
        })
    }
}

/// `m` placed at `at` as v12 placed a `TextElem`.
pub(crate) fn place(
    m: &Measured,
    at: Point,
    anchor: Anchor,
    baseline: Baseline,
    rotation: f64,
) -> XyText {
    let mut y = at.y;
    match baseline {
        Baseline::Middle => y -= m.height / 2.0,
        Baseline::Alphabetic => y -= m.baseline,
        _ => {}
    }
    XyText {
        x: at.x,
        y: at.y,
        text: m.text.clone(),
        anchor,
        baseline,
        rotation,
        font_size: m.size,
        bbox: Rect {
            x: at.x - anchor.shift() * m.width,
            y,
            width: m.width,
            height: m.height,
        },
        label: m.label.clone(),
        outside: None,
    }
}

/// The axis-aligned box around `t`'s box rotated about its anchor.
fn text_bounds(t: &XyText) -> Rect {
    let b = t.bbox;
    if t.rotation == 0.0 {
        return b;
    }
    let a = t.rotation * std::f64::consts::PI / 180.0;
    let (sin, cos) = (a.sin(), a.cos());
    let (mut x0, mut y0, mut x1, mut y1) = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for (cx, cy) in [
        (b.x, b.y),
        (b.x + b.width, b.y),
        (b.x, b.y + b.height),
        (b.x + b.width, b.y + b.height),
    ] {
        let dx = cx - t.x;
        let dy = cy - t.y;
        let x = t.x + dx * cos - dy * sin;
        let y = t.y + dx * sin + dy * cos;
        x0 = jsnum::min(x0, x);
        y0 = jsnum::min(y0, y);
        x1 = jsnum::max(x1, x);
        y1 = jsnum::max(y1, y);
    }
    Rect {
        x: x0,
        y: y0,
        width: x1 - x0,
        height: y1 - y0,
    }
}

// ---- scales --------------------------------------------------------------------------------

/// `v` held inside `[a, b]`, either way round.
fn clamp(v: f64, a: f64, b: f64) -> f64 {
    jsnum::min(jsnum::max(v, jsnum::min(a, b)), jsnum::max(a, b))
}

/// `v` held to ±1e300 (a 309-digit value is Infinity).
fn finite_value(v: f64) -> f64 {
    clamp(v, -VALUE_LIMIT, VALUE_LIMIT)
}

/// d3-scale `scaleLinear().domain(domain).range(range)`.
fn linear_scale(domain: (f64, f64), range: (f64, f64), x: f64) -> f64 {
    let (mut d0, mut d1) = domain;
    let (mut r0, mut r1) = range;
    if d1 < d0 {
        std::mem::swap(&mut d0, &mut d1);
        std::mem::swap(&mut r0, &mut r1);
    }
    let span = d1 - d0;
    // d3 `normalize`: an empty domain maps everything to the middle.
    let k = if span != 0.0 && !span.is_nan() {
        (x - d0) / span
    } else {
        0.5
    };
    r0 * (1.0 - k) + r1 * k
}

/// d3-path's default rounding for shapes: 3 decimals.
fn round3(v: f64) -> f64 {
    jsnum::round(v * 1000.0) / 1000.0
}

/// d3-shape `line()` with the linear curve: `M` then `L` for each run of defined points, `Z`
/// closing a run of one point; a `None` entry ends a run. Empty when no point is defined.
fn line_path(points: &[Option<Point>]) -> String {
    let mut out = String::new();
    let mut run = 0;
    for p in points {
        let Some(p) = p else {
            if run == 1 {
                out.push('Z');
            }
            run = 0;
            continue;
        };
        out.push(if run == 0 { 'M' } else { 'L' });
        out.push_str(&jsnum::to_string(round3(p.x)));
        out.push(',');
        out.push_str(&jsnum::to_string(round3(p.y)));
        run += 1;
    }
    if run == 1 {
        out.push('Z');
    }
    out
}

// ---- axes ----------------------------------------------------------------------------------

/// What an axis places.
#[derive(Debug, Clone)]
enum AxisData {
    Band {
        categories: Vec<String>,
        /// Each distinct category's place among the distinct ones.
        unique: HashMap<String, usize>,
    },
    Linear(f64, f64),
}

/// A value placed on an axis: a category or text read as a number, or a number.
#[derive(Clone, Copy)]
enum V<'a> {
    S(&'a str),
    N(f64),
}

/// A tick value: a category or a number.
#[derive(Debug, Clone)]
enum TickValue {
    Category(String),
    Number(f64),
}

/// v12's `BaseAxis`.
struct Axis {
    data: AxisData,
    ast: Option<String>,
    options: AxisOptions,
    position: Position,
    range: (f64, f64),
    bbox: Rect,
    show_title: bool,
    show_label: bool,
    show_tick: bool,
    show_line: bool,
    /// v12's `outerPadding`.
    padding: f64,
    title_height: f64,
    /// Radians.
    rotation: f64,
    /// The tick values in increasing-domain order, and their measured labels.
    values: Vec<TickValue>,
    labels: Vec<Measured>,
    label_size: (f64, f64),
    title_text: Option<Measured>,
}

impl Axis {
    fn new(
        data: AxisData,
        title: &str,
        ast: Option<String>,
        options: AxisOptions,
        texts: &Texts<'_>,
    ) -> Self {
        let values: Vec<TickValue> = match &data {
            AxisData::Band { categories, .. } => categories
                .iter()
                .map(|c| TickValue::Category(c.clone()))
                .collect(),
            &AxisData::Linear(a, b) => d3_ticks(a, b, TICK_COUNT)
                .into_iter()
                .map(TickValue::Number)
                .collect(),
        };
        let labels: Vec<Measured> = values
            .iter()
            .map(|v| match v {
                TickValue::Category(c) => texts.label(c, options.label_font_size),
                TickValue::Number(n) => texts.plain(&jsnum::to_string(*n), options.label_font_size),
            })
            .collect();
        let label_size = texts.max(&labels, options.label_font_size);
        let title_text = (!title.is_empty()).then(|| texts.label(title, options.title_font_size));
        Axis {
            data,
            ast,
            rotation: options.label_rotation * std::f64::consts::PI / 180.0,
            options,
            position: Position::Left,
            range: (0.0, INITIAL_AXIS_LENGTH),
            bbox: Rect::default(),
            show_title: false,
            show_label: false,
            show_tick: false,
            show_line: false,
            padding: 0.0,
            title_height: 0.0,
            values,
            labels,
            label_size,
            title_text,
        }
    }

    fn left(&self) -> bool {
        self.position == Position::Left
    }

    fn set_position(&mut self, position: Position) {
        self.position = position;
        self.set_range(self.range);
    }

    fn set_range(&mut self, range: (f64, f64)) {
        self.range = range;
        if self.left() {
            self.bbox.height = range.1 - range.0;
        } else {
            self.bbox.width = range.1 - range.0;
        }
    }

    fn set_origin(&mut self, x: f64, y: f64) {
        self.bbox.x = x;
        self.bbox.y = y;
    }

    /// The scale's range: the given range less the outer padding at each end.
    fn padded_range(&self) -> (f64, f64) {
        (self.range.0 + self.padding, self.range.1 - self.padding)
    }

    /// v12 `getTickDistance`: the padded length over the tick count (duplicates counted).
    fn tick_distance(&self) -> f64 {
        let (a, b) = self.padded_range();
        (a - b).abs() / (self.values.len().max(1) as f64)
    }

    /// v12 `recalculateOuterPaddingToDrawBar`: room for a bar at each end.
    fn pad_for_bars(&mut self) {
        if BAR_TO_TICK * self.tick_distance() > self.padding * 2.0 {
            self.padding = (BAR_TO_TICK * self.tick_distance() / 2.0).floor();
        }
    }

    /// A linear domain as the scale reads it: reversed on a left axis.
    fn domain(&self) -> (f64, f64) {
        match self.data {
            AxisData::Band { .. } => (0.0, 0.0),
            AxisData::Linear(a, b) => {
                if self.left() {
                    (b, a)
                } else {
                    (a, b)
                }
            }
        }
    }

    /// The coordinate of `value` along the axis; the range start for one the axis does not
    /// have.
    fn scale(&self, value: V<'_>) -> f64 {
        let range = self.padded_range();
        match &self.data {
            AxisData::Band { unique, .. } => {
                let key;
                let s = match value {
                    V::S(s) => s,
                    V::N(n) => {
                        key = jsnum::to_string(n);
                        &key
                    }
                };
                let Some(&i) = unique.get(s) else {
                    return range.0;
                };
                // d3 `scaleBand` with paddingInner 1, paddingOuter 0 and align 0.5.
                let n = unique.len();
                let (r0, r1) = range;
                let reverse = r1 < r0;
                let mut start = if reverse { r1 } else { r0 };
                let stop = if reverse { r0 } else { r1 };
                let step = (stop - start) / (n.saturating_sub(1).max(1) as f64);
                start += (stop - start - step * (n as f64 - 1.0)) * 0.5;
                let slot = if reverse { n - 1 - i } else { i };
                start + step * slot as f64
            }
            AxisData::Linear(..) => {
                let n = match value {
                    V::S(s) => jsnum::parse_number(s),
                    V::N(n) => n,
                };
                if n.is_finite() {
                    linear_scale(self.domain(), range, n)
                } else {
                    range.0
                }
            }
        }
    }

    fn linear(&self) -> bool {
        matches!(self.data, AxisData::Linear(..))
    }

    /// The tick values in v12's order: a left linear axis counts down.
    fn tick_order(&self) -> Vec<usize> {
        let n = self.values.len();
        if self.linear() && self.left() {
            (0..n).rev().collect()
        } else {
            (0..n).collect()
        }
    }

    /// v12 `calculateSpace`: what the axis takes across `available`, dropping parts that do
    /// not fit, in v12's order: the axis line, the labels (whose half size along the axis sets
    /// the outer padding), the ticks, the title.
    fn calculate_space(&mut self, available: (f64, f64)) -> (f64, f64) {
        let o = self.options;
        let left = self.left();
        let (across, along) = if left {
            (available.0, available.1)
        } else {
            (available.1, available.0)
        };
        let mut room = across;
        if o.show_axis_line && room > o.axis_line_width {
            room -= o.axis_line_width;
            self.show_line = true;
        }
        if o.show_label {
            let size_along = if left {
                self.label_size.1
            } else {
                self.label_size.0
            };
            self.padding = jsnum::min(size_along / 2.0, MAX_OUTER_PADDING * along);
            let need = self.label_depth() + o.label_padding * 2.0;
            if need <= room {
                room -= need;
                self.show_label = true;
            }
        }
        if o.show_tick && room >= o.tick_length {
            self.show_tick = true;
            room -= o.tick_length;
        }
        if o.show_title
            && let Some(t) = &self.title_text
        {
            let need = t.height + o.title_padding * 2.0;
            self.title_height = t.height;
            if need <= room {
                room -= need;
                self.show_title = true;
            }
        }
        if left {
            self.bbox.width = across - room;
            self.bbox.height = along;
        } else {
            self.bbox.height = across - room;
            self.bbox.width = along;
        }
        (self.bbox.width, self.bbox.height)
    }

    /// How deep the labels are across the axis: their width on a left axis, else their
    /// (rotated) height.
    fn label_depth(&self) -> f64 {
        let (w, h) = self.label_size;
        if self.left() {
            return w;
        }
        if self.position != Position::Bottom || self.rotation == 0.0 {
            return h;
        }
        jsnum::max(
            h,
            (self.rotation.sin() * w).abs() + (self.rotation.cos() * h).abs(),
        )
    }

    /// v12 `calculateOffsetByRotation`: a rotated label's shift, from the widest or tallest
    /// label.
    fn rotation_offset(&self, of_width: bool) -> f64 {
        if self.rotation == 0.0 {
            return 0.0;
        }
        let size = if of_width {
            self.label_size.0
        } else {
            self.label_size.1
        };
        self.rotation.sin() * size / 2.0
    }

    /// The axis's parts as v12 drew them.
    fn result(&self) -> AxisLayout {
        let o = self.options;
        let b = self.bbox;
        let line = o.axis_line_width;
        let tick_len = o.tick_length;
        let line_in = if self.show_line { line } else { 0.0 };
        let tick_at = |at: f64| match self.position {
            Position::Left => {
                let x = b.x + b.width - line_in;
                Segment {
                    x1: x,
                    y1: at,
                    x2: x - tick_len,
                    y2: at,
                }
            }
            Position::Bottom => {
                let y = b.y + line_in;
                Segment {
                    x1: at,
                    y1: y,
                    x2: at,
                    y2: y + tick_len,
                }
            }
            Position::Top => {
                let y = b.y + b.height - line_in;
                Segment {
                    x1: at,
                    y1: y,
                    x2: at,
                    y2: y - tick_len,
                }
            }
        };
        let label_at = |at: f64, m: &Measured| match self.position {
            Position::Left => {
                let x = b.x + b.width
                    - o.label_padding
                    - if self.show_tick { tick_len } else { 0.0 }
                    - line_in;
                place(m, Point { x, y: at }, Anchor::End, Baseline::Middle, 0.0)
            }
            Position::Bottom => {
                let y = b.y
                    + o.label_padding
                    + if self.show_tick { tick_len } else { 0.0 }
                    + line_in
                    + self.rotation_offset(true).abs();
                let x = at + self.rotation_offset(false);
                place(
                    m,
                    Point { x, y },
                    Anchor::Middle,
                    Baseline::Top,
                    self.rotation * 180.0 / std::f64::consts::PI,
                )
            }
            Position::Top => {
                let y =
                    b.y + if self.show_title {
                        self.title_height + o.title_padding * 2.0
                    } else {
                        0.0
                    } + o.label_padding;
                place(m, Point { x: at, y }, Anchor::Middle, Baseline::Top, 0.0)
            }
        };
        let mut axis_line = None;
        let mut title = None;
        match self.position {
            Position::Left => {
                if self.show_line {
                    let x = b.x + b.width - line / 2.0;
                    axis_line = Some(Segment {
                        x1: x,
                        y1: b.y,
                        x2: x,
                        y2: b.y + b.height,
                    });
                }
                if self.show_title
                    && let Some(t) = &self.title_text
                {
                    let at = Point {
                        x: b.x + o.title_padding,
                        y: b.y + b.height / 2.0,
                    };
                    title = Some(place(t, at, Anchor::Middle, Baseline::Top, 270.0));
                }
            }
            Position::Bottom => {
                if self.show_line {
                    let y = b.y + line / 2.0;
                    axis_line = Some(Segment {
                        x1: b.x,
                        y1: y,
                        x2: b.x + b.width,
                        y2: y,
                    });
                }
                if self.show_title
                    && let Some(t) = &self.title_text
                {
                    let at = Point {
                        x: self.range.0 + (self.range.1 - self.range.0) / 2.0,
                        y: b.y + b.height - o.title_padding - self.title_height,
                    };
                    title = Some(place(t, at, Anchor::Middle, Baseline::Top, 0.0));
                }
            }
            Position::Top => {
                if self.show_line {
                    let y = b.y + b.height - line / 2.0;
                    axis_line = Some(Segment {
                        x1: b.x,
                        y1: y,
                        x2: b.x + b.width,
                        y2: y,
                    });
                }
                if self.show_title
                    && let Some(t) = &self.title_text
                {
                    let at = Point {
                        x: b.x + b.width / 2.0,
                        y: b.y + o.title_padding,
                    };
                    title = Some(place(t, at, Anchor::Middle, Baseline::Top, 0.0));
                }
            }
        }
        let ticks = self
            .tick_order()
            .into_iter()
            .map(|i| {
                let at = match &self.values[i] {
                    TickValue::Category(c) => self.scale(V::S(c)),
                    &TickValue::Number(n) => self.scale(V::N(n)),
                };
                Tick {
                    at,
                    line: self.show_tick.then(|| tick_at(at)),
                    label: self.show_label.then(|| label_at(at, &self.labels[i])),
                }
            })
            .collect();
        AxisLayout {
            position: self.position,
            ast: self.ast.clone(),
            ticks,
            tick_width: o.tick_width,
            line: axis_line,
            line_width: line,
            title,
        }
    }
}

// ---- legend and title ----------------------------------------------------------------------

/// How much taller than one line a text is: 0 for one line.
fn extra_lines(m: &Measured) -> f64 {
    jsnum::max(0.0, m.height - m.line_height)
}

/// v12 `ChartLegend`: the named plots, right of the plot, dropped whole when it does not fit.
struct Legend {
    /// The named plots: index, AST id, kind and measured name.
    named: Vec<(usize, String, PlotKind, Measured)>,
    shown: bool,
    bbox: Rect,
    marker: f64,
    marker_spacing: f64,
    item_spacing: f64,
    /// A line marker's stroke width: the theme's `xyChartLineWidth`, as the line's own.
    line_width: f64,
}

impl Legend {
    fn new(model: &XyChartModel, o: &Options, texts: &Texts<'_>, line_width: f64) -> Self {
        let size = o.legend_font_size;
        let named = if o.show_legend {
            model
                .plots
                .iter()
                .filter(|p| !p.name.is_empty())
                .map(|p| (p.index, p.ast.clone(), p.kind, texts.label(&p.name, size)))
                .collect()
        } else {
            Vec::new()
        };
        Legend {
            named,
            shown: false,
            bbox: Rect::default(),
            marker: size * LEGEND_MARKER,
            marker_spacing: size * LEGEND_MARKER_SPACING,
            item_spacing: size * LEGEND_ITEM_SPACING,
            line_width,
        }
    }

    fn calculate_space(
        &mut self,
        o: &Options,
        texts: &Texts<'_>,
        available: (f64, f64),
    ) -> (f64, f64) {
        let n = self.named.len();
        if n == 0 {
            return (0.0, 0.0);
        }
        let measured: Vec<Measured> = self.named.iter().map(|r| r.3.clone()).collect();
        let (text_width, _) = texts.max(&measured, o.legend_font_size);
        let pad = o.legend_padding;
        let width = pad * 2.0 + self.marker + self.marker_spacing + text_width;
        let mut extra = 0.0;
        for r in &self.named {
            extra += extra_lines(&r.3);
        }
        let height = pad * 2.0
            + n as f64 * o.legend_font_size
            + extra
            + (n as f64 - 1.0) * self.item_spacing;
        if width <= available.0 && height <= available.1 {
            self.bbox.width = width;
            self.bbox.height = height;
            self.shown = true;
        }
        (self.bbox.width, self.bbox.height)
    }

    fn result(&self, o: &Options) -> Vec<LegendRow> {
        if !self.shown {
            return Vec::new();
        }
        let pad = o.legend_padding;
        let x = self.bbox.x + pad;
        let mut y = self.bbox.y + pad;
        self.named
            .iter()
            .map(|(index, ast, kind, text)| {
                let mid = y + self.marker / 2.0;
                // A name of several lines keeps its first line where one line sits.
                let at = Point {
                    x: x + self.marker + self.marker_spacing,
                    y: mid + extra_lines(text) / 2.0,
                };
                let (swatch, stroke) = if *kind == PlotKind::Bar {
                    (
                        Some(Rect {
                            x,
                            y,
                            width: self.marker,
                            height: self.marker,
                        }),
                        None,
                    )
                } else {
                    (
                        None,
                        Some((
                            Segment {
                                x1: x,
                                y1: mid,
                                x2: x + self.marker,
                                y2: mid,
                            },
                            self.line_width,
                        )),
                    )
                };
                let row = LegendRow {
                    index: *index,
                    ast: ast.clone(),
                    swatch,
                    stroke,
                    label: place(text, at, Anchor::Start, Baseline::Middle, 0.0),
                };
                y += o.legend_font_size + extra_lines(text) + self.item_spacing;
                row
            })
            .collect()
    }
}

/// v12 `ChartTitle`: a row above everything when it fits, centred over the plot.
struct Title {
    text: Option<Measured>,
    shown: bool,
    bbox: Rect,
    title_width: f64,
}

impl Title {
    fn calculate_space(&mut self, o: &Options, available: (f64, f64)) -> (f64, f64) {
        if let Some(t) = &self.text {
            let width = jsnum::max(t.width, available.0);
            let height = t.height + 2.0 * o.title_padding;
            if height <= available.1 && o.show_title {
                self.bbox.width = width;
                self.bbox.height = height;
                self.title_width = t.width;
                self.shown = true;
            }
        }
        (self.bbox.width, self.bbox.height)
    }

    /// Centred over `[start, end]`, shifted to stay inside the canvas.
    fn align_to(&mut self, o: &Options, start: f64, end: f64) {
        let half = jsnum::min(self.title_width, o.width) / 2.0;
        let center = jsnum::min(jsnum::max((start + end) / 2.0, half), o.width - half);
        self.bbox.x = center - half;
        self.bbox.width = half * 2.0;
    }

    fn result(&self) -> Option<XyText> {
        let t = self.text.as_ref().filter(|_| self.shown)?;
        let at = Point {
            x: self.bbox.x + self.bbox.width / 2.0,
            y: self.bbox.y + self.bbox.height / 2.0,
        };
        Some(place(t, at, Anchor::Middle, Baseline::Middle, 0.0))
    }
}

/// v12 `calculateVerticalSpace`/`calculateHorizontalSpace`: the plot reserves its share, the
/// title takes a row, the axes take what they need, the legend takes its width, and the plot
/// grows into what is left.
fn allot_space(
    o: &Options,
    horizontal: bool,
    texts: &Texts<'_>,
    title: &mut Title,
    x_axis: &mut Axis,
    y_axis: &mut Axis,
    legend: &mut Legend,
) -> Rect {
    let mut width = o.width;
    let mut height = o.height;
    let mut plot_width = (width * o.plot_reserved_space_percent / 100.0).floor();
    let mut plot_height = (height * o.plot_reserved_space_percent / 100.0).floor();
    width -= plot_width;
    height -= plot_height;
    let title_height = title.calculate_space(o, (o.width, height)).1;
    height -= title_height;
    let plot_x;
    let plot_y;
    if horizontal {
        x_axis.set_position(Position::Left);
        plot_x = x_axis.calculate_space((width, height)).0;
        width -= plot_x;
        y_axis.set_position(Position::Top);
        let y_height = y_axis.calculate_space((width, height)).1;
        height -= y_height;
        plot_y = title_height + y_height;
    } else {
        plot_y = title_height;
        x_axis.set_position(Position::Bottom);
        height -= x_axis.calculate_space((width, height)).1;
        y_axis.set_position(Position::Left);
        plot_x = y_axis.calculate_space((width, height)).0;
        width -= plot_x;
    }
    let legend_size = legend.calculate_space(o, texts, (width, plot_height));
    width -= legend_size.0;
    if width > 0.0 {
        plot_width += width;
    }
    if height > 0.0 {
        plot_height += height;
    }
    title.align_to(o, plot_x, plot_x + plot_width);
    legend.bbox.x = plot_x + plot_width;
    legend.bbox.y = plot_y + jsnum::max((plot_height - legend_size.1) / 2.0, 0.0);
    if horizontal {
        y_axis.set_range((plot_x, plot_x + plot_width));
        y_axis.set_origin(plot_x, title_height);
        x_axis.set_range((plot_y, plot_y + plot_height));
        x_axis.set_origin(0.0, plot_y);
    } else {
        x_axis.set_range((plot_x, plot_x + plot_width));
        x_axis.set_origin(plot_x, plot_y + plot_height);
        y_axis.set_range((plot_y, plot_y + plot_height));
        y_axis.set_origin(0.0, plot_y);
    }
    Rect {
        x: plot_x,
        y: plot_y,
        width: plot_width,
        height: plot_height,
    }
}

// ---- plots ---------------------------------------------------------------------------------

/// Whether a linear axis domain spans zero, so bars grow from zero (D857, #1374).
fn spans_zero(domain: (f64, f64)) -> bool {
    jsnum::min(domain.0, domain.1) < 0.0 && jsnum::max(domain.0, domain.1) >= 0.0
}

/// The span `[start, start + size]` cut to `[lo, hi]`, as `(start, size)`: as given when it is
/// inside.
fn within(start: f64, size: f64, lo: f64, hi: f64) -> (f64, f64) {
    if start >= lo && start + size <= hi {
        return (start, size);
    }
    let a = clamp(start, lo, hi);
    (a, clamp(start + size, lo, hi) - a)
}

/// v12 `BarPlot`: bars `0.95 · min(2 · outerPadding, tickDistance)` wide, from the plot's
/// bottom (vertical) or left edge (horizontal) to the value, held inside the plot box.
fn bar_plot(
    plot: &crate::model::Plot,
    b: Rect,
    x_axis: &Axis,
    y_axis: &Axis,
    horizontal: bool,
    from_zero: bool,
    missing: &mut bool,
) -> PlotLayout {
    let size = jsnum::min(x_axis.padding * 2.0, x_axis.tick_distance()) * (1.0 - BAR_PADDING);
    let right = b.x + b.width;
    let bottom = b.y + b.height;
    // A domain spanning zero grows the bars from the zero line, either way (D857, #1374).
    let axis_edge = if horizontal { b.x } else { bottom };
    let base = if from_zero {
        clamp(
            y_axis.scale(V::N(0.0)),
            if horizontal { b.x } else { b.y },
            if horizontal { right } else { bottom },
        )
    } else {
        axis_edge
    };
    let mut bars = Vec::new();
    for d in &plot.data {
        let Some(y) = d.y else {
            *missing = true;
            continue;
        };
        let value = finite_value(y);
        let lo = x_axis.scale(V::S(&d.x)) - size / 2.0;
        let rect = if horizontal {
            let end = clamp(y_axis.scale(V::N(value)), b.x, right);
            let (y, height) = within(lo, size, b.y, bottom);
            Rect {
                x: jsnum::min(base, end),
                y,
                width: (end - base).abs(),
                height,
            }
        } else {
            let end = clamp(y_axis.scale(V::N(value)), b.y, bottom);
            let (x, width) = within(lo, size, b.x, right);
            Rect {
                x,
                y: jsnum::min(base, end),
                width,
                height: (base - end).abs(),
            }
        };
        bars.push(Bar { rect, value });
    }
    PlotLayout::Bar {
        index: plot.index,
        ast: plot.ast.clone(),
        bars,
        data_labels: Vec::new(),
        data_labels_outside: false,
    }
}

/// A line plot before its point labels are placed: the plot, its segments as obstacles and the
/// labels waiting for a place.
struct BuiltLine {
    plot: PlotLayout,
    obstacles: Vec<LineObstacle>,
    pending: Vec<PendingLabel>,
}

/// The plot box as the sides a line is clipped to.
#[derive(Debug, Clone, Copy)]
struct Sides {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Sides {
    fn of(b: Rect) -> Self {
        Self {
            x0: b.x,
            y0: b.y,
            x1: b.x + b.width,
            y1: b.y + b.height,
        }
    }
}

/// Whether `p` lies in the closed box `s`.
fn in_sides(p: Point, s: Sides) -> bool {
    p.x >= s.x0 && p.x <= s.x1 && p.y >= s.y0 && p.y <= s.y1
}

/// Whether both ends lie strictly on the same outside of `s`.
fn trivially_out(a: Point, b: Point, s: Sides) -> bool {
    (a.x < s.x0 && b.x < s.x0)
        || (a.x > s.x1 && b.x > s.x1)
        || (a.y < s.y0 && b.y < s.y0)
        || (a.y > s.y1 && b.y > s.y1)
}

/// Other-axis value where segment `(p0, p1) -> (q0, q1)` crosses `edge` on the clipped axis.
/// Interpolates from whichever end is closer to `edge` and halves deltas to avoid float64
/// cancellation and overflow for extreme out-of-range coordinates (up to `valueLimit`).
fn cross_axis(p0: f64, p1: f64, q0: f64, q1: f64, edge: f64) -> f64 {
    if p1 == q1 || p0 == q0 {
        return p1;
    }
    let from_q = (edge - q0).abs() < (edge - p0).abs();
    let t = if from_q {
        (edge / 2.0 - q0 / 2.0) / (p0 / 2.0 - q0 / 2.0)
    } else {
        (edge / 2.0 - p0 / 2.0) / (q0 / 2.0 - p0 / 2.0)
    };
    let v = if from_q {
        q1 + (p1 - q1) * t
    } else {
        p1 + (q1 - p1) * t
    };
    clamp(v, p1, q1)
}

/// Moves `p` onto the x-boundary of `s` it violates, along `p -> q`.
fn clip_x(p: Point, q: Point, s: Sides) -> Point {
    if p.x < s.x0 {
        return Point {
            x: s.x0,
            y: cross_axis(p.x, p.y, q.x, q.y, s.x0),
        };
    }
    if p.x > s.x1 {
        return Point {
            x: s.x1,
            y: cross_axis(p.x, p.y, q.x, q.y, s.x1),
        };
    }
    p
}

/// Moves `p` onto the y-boundary of `s` it violates, along `p -> q`.
fn clip_y(p: Point, q: Point, s: Sides) -> Point {
    if p.y < s.y0 {
        return Point {
            x: cross_axis(p.y, p.x, q.y, q.x, s.y0),
            y: s.y0,
        };
    }
    if p.y > s.y1 {
        return Point {
            x: cross_axis(p.y, p.x, q.y, q.x, s.y1),
            y: s.y1,
        };
    }
    p
}

/// Clips `p` into `s` along `p -> q`, or `None` when the segment misses `s`.
fn clip_end(p: Point, q: Point, s: Sides) -> Option<Point> {
    let x = clip_x(p, q, s);
    if trivially_out(x, q, s) {
        return None;
    }
    let y = clip_y(x, q, s);
    if trivially_out(y, q, s) {
        return None;
    }
    Some(y)
}

/// One segment clipped to the box: its ends, and whether it joins the run before it (its start
/// is the segment's own) and the run after it (its end is).
struct ClippedEdge {
    start: Point,
    end: Point,
    joined: bool,
    open: bool,
}

/// Clips one segment `a -> b` to `s`, or `None` when it misses the box.
fn clip_edge(a: Point, b: Point, s: Sides) -> Option<ClippedEdge> {
    if in_sides(a, s) && in_sides(b, s) {
        return Some(ClippedEdge {
            start: a,
            end: b,
            joined: true,
            open: true,
        });
    }
    if trivially_out(a, b, s) {
        return None;
    }
    let start = clip_end(a, b, s)?;
    let end = clip_end(b, a, s)?;
    if start.x == end.x && start.y == end.y {
        return None;
    }
    Some(ClippedEdge {
        start,
        end,
        joined: start.x == a.x && start.y == a.y,
        open: end.x == b.x && end.y == b.y,
    })
}

/// Clips one contiguous run of defined line points to `s`, into `out`.
fn clip_run(run: &[Point], s: Sides, out: &mut Vec<Vec<Point>>) {
    if let [p] = run {
        if in_sides(*p, s) {
            out.push(vec![*p]);
        }
        return;
    }
    let mut current: Option<usize> = None;
    for pair in run.windows(2) {
        let Some(edge) = clip_edge(pair[0], pair[1], s) else {
            current = None;
            continue;
        };
        match current {
            Some(c) if edge.joined => out[c].push(edge.end),
            _ => {
                out.push(vec![edge.start, edge.end]);
                current = Some(out.len() - 1);
            }
        }
        if !edge.open {
            current = None;
        }
    }
}

/// Splits `all` at missing-value gaps and clips each contiguous run to `s`.
fn clip_line(all: &[Option<Point>], s: Sides) -> Vec<Vec<Point>> {
    let mut out = Vec::new();
    let mut run: Vec<Point> = Vec::new();
    for p in all {
        match p {
            Some(p) => run.push(*p),
            None if !run.is_empty() => {
                clip_run(&run, s, &mut out);
                run.clear();
            }
            None => {}
        }
    }
    if !run.is_empty() {
        clip_run(&run, s, &mut out);
    }
    out
}

/// v12 `LinePlot` (`plot/linePlot.ts`): d3 `line()` through the points, clipped to the plot box
/// `plot` (D935, #9283) so out-of-range values keep the canvas size and do not draw over the
/// title or axes; and the point labels to place.
fn line_plot(
    plot: &crate::model::Plot,
    frame: (Rect, &Axis, &Axis),
    horizontal: bool,
    texts: &Texts<'_>,
    line_width: f64,
    missing: &mut bool,
) -> BuiltLine {
    let (frame, x_axis, y_axis) = frame;
    let sides = Sides::of(frame);
    let all: Vec<Option<(usize, Point)>> = plot
        .data
        .iter()
        .enumerate()
        .map(|(datum, d)| {
            let Some(y) = d.y else {
                *missing = true;
                return None;
            };
            let along = x_axis.scale(V::S(&d.x));
            let across = y_axis.scale(V::N(finite_value(y)));
            Some((
                datum,
                if horizontal {
                    Point {
                        x: across,
                        y: along,
                    }
                } else {
                    Point {
                        x: along,
                        y: across,
                    }
                },
            ))
        })
        .collect();
    let mut pending = Vec::new();
    for &(datum, point) in all.iter().flatten() {
        if !in_sides(point, sides) {
            continue;
        }
        let Some(text) = plot
            .point_labels
            .as_ref()
            .and_then(|l| l.get(datum))
            .filter(|t| !t.is_empty())
        else {
            continue;
        };
        pending.push(PendingLabel {
            point,
            measured: texts.label(text, POINT_LABEL_FONT_SIZE),
        });
    }
    let points: Vec<Option<Point>> = all.iter().map(|p| p.map(|(_, p)| p)).collect();
    let runs = clip_line(&points, sides);
    let path: String = runs
        .iter()
        .map(|run| line_path(&run.iter().map(|&p| Some(p)).collect::<Vec<_>>()))
        .collect();
    BuiltLine {
        plot: PlotLayout::Line {
            index: plot.index,
            ast: plot.ast.clone(),
            runs: runs.clone(),
            path,
            stroke_width: line_width,
            point_labels: Vec::new(),
        },
        obstacles: line_obstacles(&runs, line_width),
        pending,
    }
}

/// v12's `while (!fits(f) && f > 0) f -= 1` from `start`, with the steps that cannot fit
/// skipped: halving towards the bound, then stepping as v12 did.
fn fit(start: f64, fits: impl Fn(f64) -> bool) -> f64 {
    if !start.is_finite() {
        // v12 (and upstream) loop for ever on an infinite start; no label fits it.
        return f64::NAN;
    }
    let mut f = start;
    let mut skip = (f / 2.0).floor();
    while skip >= DATA_LABEL_STEP {
        if !fits(f - skip) {
            f -= skip;
        }
        skip = (skip / 2.0).floor();
    }
    let mut steps = 0;
    while !fits(f) && f > 0.0 && f - DATA_LABEL_STEP != f && steps < MAX_FIT_STEPS {
        f -= DATA_LABEL_STEP;
        steps += 1;
    }
    f
}

/// One bar that has room for its data label.
struct Fitted {
    bar: Rect,
    text: String,
    size: f64,
    cross_size: f64,
}

/// The bars of one plot that have room for their data label, each with its fitted size.
fn fitted_labels(bars: &[Bar], horizontal: bool) -> Vec<Fitted> {
    let char_w = DATA_LABEL_CHAR_WIDTH;
    let margin = DATA_LABEL_MARGIN;
    bars.iter()
        .filter(|b| b.rect.width > 0.0 && b.rect.height > 0.0)
        .map(|b| {
            let bar = b.rect;
            let text = jsnum::to_string(b.value);
            let n = text.encode_utf16().count() as f64;
            let cross_start = if horizontal {
                bar.height * DATA_LABEL_START
            } else {
                bar.width / (n * char_w)
            };
            let fitted = if horizontal {
                fit(cross_start, |f| f * n * char_w <= bar.width - margin)
            } else {
                fit(cross_start, |f| {
                    let w = f * n * char_w;
                    let center = bar.x + bar.width / 2.0;
                    let across = center - w / 2.0 >= bar.x && center + w / 2.0 <= bar.x + bar.width;
                    across && bar.y + margin + f <= bar.y + bar.height
                })
            };
            Fitted {
                bar,
                text,
                size: fitted.floor(),
                cross_size: cross_start.floor(),
            }
        })
        .filter(|item| item.size > 0.0)
        .collect()
}

/// What the plots of one chart are built with.
struct PlotsEnv<'a> {
    plot: Rect,
    options: &'a Options,
    horizontal: bool,
    from_zero: bool,
    y_inverted: bool,
    texts: &'a Texts<'a>,
    /// A line plot's stroke width (`xyChartLineWidth`).
    line_width: f64,
}

/// Builds the bar and line plots, then attaches the bar data labels and the line point labels
/// (D748, D857).
fn build_plots(
    plots: &[crate::model::Plot],
    env: &PlotsEnv<'_>,
    x_axis: &Axis,
    y_axis: &Axis,
    missing: &mut bool,
) -> Vec<PlotLayout> {
    let mut lines: Vec<LineObstacle> = Vec::new();
    let mut pending_points: HashMap<usize, Vec<PendingLabel>> = HashMap::new();
    let mut initial_point_boxes: Vec<Rect> = Vec::new();
    let mut raw: Vec<PlotLayout> = Vec::new();
    for (index, p) in plots.iter().enumerate() {
        match p.kind {
            PlotKind::Bar => raw.push(bar_plot(
                p,
                env.plot,
                x_axis,
                y_axis,
                env.horizontal,
                env.from_zero,
                missing,
            )),
            PlotKind::Line => {
                let built = line_plot(
                    p,
                    (env.plot, x_axis, y_axis),
                    env.horizontal,
                    env.texts,
                    env.line_width,
                    missing,
                );
                lines.extend(built.obstacles);
                if !built.pending.is_empty() {
                    for pl in &built.pending {
                        initial_point_boxes
                            .push(default_point_label(pl.point, &pl.measured, env.horizontal).bbox);
                    }
                    pending_points.insert(index, built.pending);
                }
                raw.push(built.plot);
            }
        }
    }
    if env.options.show_data_label {
        with_data_labels(&mut raw, env, &lines, &initial_point_boxes);
    }
    if !pending_points.is_empty() {
        with_point_labels(&mut raw, env, &lines, &initial_point_boxes, &pending_points);
    }
    raw
}

/// Attaches the line point labels: v12's defaults alone, or resolved against the bar data
/// labels when there are any.
fn with_point_labels(
    plots: &mut [PlotLayout],
    env: &PlotsEnv<'_>,
    lines: &[LineObstacle],
    initial_point_boxes: &[Rect],
    pending_points: &HashMap<usize, Vec<PendingLabel>>,
) {
    let bar_label_boxes: Vec<Rect> = plots
        .iter()
        .flat_map(|p| match p {
            PlotLayout::Bar { data_labels, .. } => {
                data_labels.iter().map(|t| t.bbox).collect::<Vec<_>>()
            }
            PlotLayout::Line { .. } => Vec::new(),
        })
        .collect();
    if bar_label_boxes.is_empty() {
        for (i, p) in plots.iter_mut().enumerate() {
            let (Some(pending), PlotLayout::Line { point_labels, .. }) =
                (pending_points.get(&i), p)
            else {
                continue;
            };
            *point_labels = pending
                .iter()
                .map(|pl| default_point_label(pl.point, &pl.measured, env.horizontal))
                .collect();
        }
        return;
    }
    let mut index = CollisionIndex::new(
        env.plot,
        env.horizontal,
        lines,
        bar_label_boxes.len() + initial_point_boxes.len(),
    );
    for box_ in &bar_label_boxes {
        index.add_box(*box_);
    }
    let canvas = Rect {
        x: 0.0,
        y: 0.0,
        width: env.options.width,
        height: env.options.height,
    };
    for (i, p) in plots.iter_mut().enumerate() {
        let (Some(pending), PlotLayout::Line { point_labels, .. }) = (pending_points.get(&i), p)
        else {
            continue;
        };
        *point_labels = resolve_point_labels(pending, env.horizontal, env.plot, canvas, &mut index);
    }
}

/// v12's data labels, every bar plot of the chart at one font size (D611, D748): every bar with
/// an area may get one; each tries font sizes down from a start until its text fits by the 0.7
/// character-width approximation. A bar whose fitted size is under 1 px gets none. Collision
/// avoidance then places each label clear of the lines and of the labels placed before it.
fn with_data_labels(
    plots: &mut [PlotLayout],
    env: &PlotsEnv<'_>,
    lines: &[LineObstacle],
    initial_point_boxes: &[Rect],
) {
    let fitted: Vec<Vec<Fitted>> = plots
        .iter()
        .map(|p| match p {
            PlotLayout::Bar { bars, .. } => fitted_labels(bars, env.horizontal),
            PlotLayout::Line { .. } => Vec::new(),
        })
        .collect();
    let total: usize = fitted.iter().map(Vec::len).sum();
    if total == 0 {
        return;
    }
    // A label that is a stub of its bar does not hold the others down (D748).
    let stub =
        |item: &Fitted| item.size < DATA_LABEL_MIN_SIZE && item.cross_size >= DATA_LABEL_MIN_SIZE;
    let non_stubs = fitted.iter().flatten().filter(|i| !stub(i)).count() > 0;
    let raw = fitted
        .iter()
        .flatten()
        .filter(|i| !non_stubs || !stub(i))
        .fold(f64::INFINITY, |min, item| jsnum::min(min, item.size));
    let cap = jsnum::max(1.0, env.options.y_axis.label_font_size.floor());
    let size = jsnum::min(raw, cap);
    let prefer_outside = env.options.show_data_label_outside_bar;
    let mut index = CollisionIndex::new(
        env.plot,
        env.horizontal,
        lines,
        total + initial_point_boxes.len(),
    );
    for box_ in initial_point_boxes {
        index.add_box(*box_);
    }
    // The bars of the plots drawn after this one: a label may hide behind one.
    let later: Vec<Vec<Bar>> = {
        let mut out: Vec<Vec<Bar>> = Vec::with_capacity(plots.len());
        let mut tail: Vec<Bar> = Vec::new();
        for p in plots.iter().rev() {
            out.push(tail.clone());
            if let PlotLayout::Bar { bars, .. } = p {
                let mut next = bars.clone();
                next.extend(tail.iter().copied());
                tail = next;
            }
        }
        out.reverse();
        out
    };
    for (i, p) in plots.iter_mut().enumerate() {
        let items = &fitted[i];
        let PlotLayout::Bar {
            bars,
            data_labels,
            data_labels_outside,
            ..
        } = p
        else {
            continue;
        };
        if items.is_empty() {
            continue;
        }
        let later_bars =
            (!later[i].is_empty()).then(|| bars_grid(&later[i], env.plot, env.horizontal));
        let values: HashMap<usize, f64> =
            bars.iter().enumerate().map(|(n, b)| (n, b.value)).collect();
        let value_of = |bar: Rect| {
            bars.iter()
                .position(|b| b.rect == bar)
                .and_then(|n| values.get(&n).copied())
                .unwrap_or(0.0)
        };
        *data_labels = items
            .iter()
            .map(|item| {
                let value = value_of(item.bar);
                let placed = place_bar_data_label(&BarLabelInput {
                    measured: env.texts.plain(&item.text, size),
                    bar: item.bar,
                    horizontal: env.horizontal,
                    tip_reversed: env.from_zero
                        && if env.y_inverted {
                            value > 0.0
                        } else {
                            value < 0.0
                        },
                    prefer_outside,
                    force_outside: !prefer_outside && item.size < size,
                    plot: env.plot,
                    index: &index,
                    later_bars: later_bars.as_ref(),
                });
                index.add_box(placed.bbox);
                placed
            })
            .collect();
        *data_labels_outside = prefer_outside;
    }
}

// ---- the chart -----------------------------------------------------------------------------

/// Lays out an XY chart in px. `warnings` gets the layout's warnings, one per code, and
/// the inline span warnings of its labels (`inline`) in the order given.
#[allow(clippy::too_many_arguments)]
pub fn layout_xy_chart(
    model: &XyChartModel,
    o: &Options,
    family: &str,
    line_width: f64,
    measurer: &dyn Measurer,
    inline: &Inline,
    markdown_always_on: bool,
    warnings: &mut Vec<Diagnostic>,
) -> XyChartLayout {
    let mut warn = |code: &str, message: &str| {
        warnings.extend(inline.take());
        if !warnings.iter().any(|w| w.code == code) {
            warnings.push(Diagnostic::warning(code, message, Range::default()));
        }
    };
    let texts = Texts {
        measurer,
        inline,
        family: family.to_owned(),
        markdown_always_on,
        marked: model.markdown_strings.iter().cloned().collect(),
    };
    let horizontal = model.orientation.unwrap_or(o.chart_orientation) == Orientation::Horizontal;
    // The axes' data: v12's DB values, ranges held finite.
    let x_data = match &model.x_axis {
        XAxis::Band { categories, .. } => {
            let mut unique = HashMap::new();
            for c in categories {
                let n = unique.len();
                unique.entry(c.clone()).or_insert(n);
            }
            AxisData::Band {
                categories: categories.clone(),
                unique,
            }
        }
        &XAxis::Linear { min, max, .. } => AxisData::Linear(finite_value(min), finite_value(max)),
    };
    let y_data = AxisData::Linear(
        finite_value(model.y_axis.min),
        finite_value(model.y_axis.max),
    );
    let empty = |d: &AxisData| matches!(*d, AxisData::Linear(a, b) if a == b);
    if empty(&x_data) || empty(&y_data) {
        warn(
            XYCHART_EMPTY_RANGE,
            "An axis range is empty (min = max): its values are drawn at the axis middle",
        );
    }
    let mut x_axis = Axis::new(
        x_data,
        model.x_axis.title(),
        model.x_axis.ast().map(str::to_owned),
        o.x_axis,
        &texts,
    );
    let mut y_axis = Axis::new(
        y_data,
        &model.y_axis.title,
        model.y_axis.ast.clone(),
        o.y_axis,
        &texts,
    );
    let mut legend = Legend::new(model, o, &texts, line_width);
    let title_text = model
        .title
        .as_deref()
        .filter(|t| !t.is_empty())
        .map(|t| texts.label(t, o.title_font_size));
    let mut title = Title {
        text: title_text,
        shown: false,
        bbox: Rect::default(),
        title_width: 0.0,
    };
    let plot = allot_space(
        o,
        horizontal,
        &texts,
        &mut title,
        &mut x_axis,
        &mut y_axis,
        &mut legend,
    );
    if model.plots.iter().any(|p| p.kind == PlotKind::Bar) {
        x_axis.pad_for_bars();
    }
    let mut missing = false;
    let y_domain = (
        finite_value(model.y_axis.min),
        finite_value(model.y_axis.max),
    );
    let env = PlotsEnv {
        plot,
        options: o,
        horizontal,
        from_zero: spans_zero(y_domain),
        y_inverted: y_domain.0 > y_domain.1,
        texts: &texts,
        line_width,
    };
    let plots = build_plots(&model.plots, &env, &x_axis, &y_axis, &mut missing);
    if missing {
        warn(
            XYCHART_MISSING_VALUE,
            "A plot has fewer values than categories: those points are not drawn",
        );
    }
    let bar_plots: Vec<&PlotLayout> = plots
        .iter()
        .filter(|p| matches!(p, PlotLayout::Bar { bars, .. } if !bars.is_empty()))
        .collect();
    if o.show_data_label
        && !bar_plots.is_empty()
        && bar_plots
            .iter()
            .all(|p| matches!(p, PlotLayout::Bar { data_labels, .. } if data_labels.is_empty()))
    {
        warn(
            XYCHART_LABEL_TOO_SMALL,
            "No bar has room for a data label: none are drawn",
        );
    }
    let mut layout = XyChartLayout {
        use_max_width: o.use_max_width,
        width: o.width,
        height: o.height,
        x_axis: x_axis.result(),
        y_axis: y_axis.result(),
        plots,
        legend: legend.result(o),
        title: title.result(),
        bounds: Rect::default(),
    };
    layout.bounds = bounds_of(&layout);
    layout
}

/// Visits every part `l` draws, strokes and texts by what they cover: boxes as they are, dots
/// (a stroke's ends, a line's points) as squares of the stroke's width.
fn visit_drawn(l: &XyChartLayout, mut box_: impl FnMut(Rect)) {
    let dot = |p: Point, w: f64, box_: &mut dyn FnMut(Rect)| {
        box_(Rect {
            x: p.x - w / 2.0,
            y: p.y - w / 2.0,
            width: w,
            height: w,
        });
    };
    let stroke = |s: Option<&Segment>, w: f64, box_: &mut dyn FnMut(Rect)| {
        if let Some(s) = s {
            dot(Point { x: s.x1, y: s.y1 }, w, box_);
            dot(Point { x: s.x2, y: s.y2 }, w, box_);
        }
    };
    for axis in [&l.x_axis, &l.y_axis] {
        stroke(axis.line.as_ref(), axis.line_width, &mut box_);
        for t in &axis.ticks {
            stroke(t.line.as_ref(), axis.tick_width, &mut box_);
            if let Some(label) = &t.label {
                box_(text_bounds(label));
            }
        }
        if let Some(t) = &axis.title {
            box_(text_bounds(t));
        }
    }
    for p in &l.plots {
        match p {
            PlotLayout::Bar {
                bars, data_labels, ..
            } => {
                for b in bars {
                    box_(b.rect);
                }
                for t in data_labels {
                    box_(text_bounds(t));
                }
            }
            PlotLayout::Line {
                runs,
                stroke_width,
                point_labels,
                ..
            } => {
                for &pt in runs.iter().flatten() {
                    box_(Rect {
                        x: pt.x - stroke_width / 2.0,
                        y: pt.y - stroke_width / 2.0,
                        width: *stroke_width,
                        height: *stroke_width,
                    });
                }
                for t in point_labels {
                    box_(text_bounds(t));
                }
            }
        }
    }
    for r in &l.legend {
        if let Some(s) = r.swatch {
            box_(s);
        }
        match &r.stroke {
            Some((s, w)) => stroke(Some(s), *w, &mut box_),
            None => stroke(None, 0.0, &mut box_),
        }
        box_(text_bounds(&r.label));
    }
    if let Some(t) = &l.title {
        box_(text_bounds(t));
    }
}

/// The canvas grown to cover everything drawn, strokes included.
fn bounds_of(l: &XyChartLayout) -> Rect {
    let (mut x0, mut y0, mut x1, mut y1) = (0.0, 0.0, l.width, l.height);
    visit_drawn(l, |r| {
        x0 = jsnum::min(x0, r.x);
        y0 = jsnum::min(y0, r.y);
        x1 = jsnum::max(x1, r.x + r.width);
        y1 = jsnum::max(y1, r.y + r.height);
    });
    Rect {
        x: x0,
        y: y0,
        width: x1 - x0,
        height: y1 - y0,
    }
}

impl XyChartLayout {
    /// The first number the SVG would write that is not finite (upstream throws on it): the
    /// `viewBox` first, then the parts in drawing order.
    pub fn first_non_finite(&self) -> Option<f64> {
        let b = self.bounds;
        let mut out = None;
        let mut check = |v: f64| {
            if out.is_none() && !v.is_finite() {
                out = Some(v);
            }
        };
        check(b.x);
        check(b.y);
        check(jsnum::max(1.0, b.width.ceil()));
        check(jsnum::max(1.0, b.height.ceil()));
        check(self.width);
        check(self.height);
        // As the renderer writes a text: its font size, its transform, then a label's lines,
        // placed from its box.
        let text = |t: &XyText, check: &mut dyn FnMut(f64)| {
            check(t.font_size);
            check(t.x);
            check(t.y);
            check(t.rotation);
            if t.label.is_some() {
                check(t.bbox.x);
                check(t.bbox.y);
                check(t.bbox.width);
                check(t.bbox.height);
            }
        };
        if let Some(t) = &self.title {
            text(t, &mut check);
        }
        for p in &self.plots {
            match p {
                PlotLayout::Bar {
                    bars, data_labels, ..
                } => {
                    for b in bars {
                        check(b.rect.x);
                        check(b.rect.y);
                        check(b.rect.width);
                        check(b.rect.height);
                    }
                    for t in data_labels {
                        text(t, &mut check);
                    }
                }
                PlotLayout::Line {
                    point_labels,
                    stroke_width,
                    ..
                } => {
                    check(*stroke_width);
                    for t in point_labels {
                        text(t, &mut check);
                    }
                }
            }
        }
        let seg = |s: &Segment, check: &mut dyn FnMut(f64)| {
            check(s.x1);
            check(s.y1);
            check(s.x2);
            check(s.y2);
        };
        for r in &self.legend {
            if let Some(s) = r.swatch {
                check(s.x);
                check(s.y);
                check(s.width);
                check(s.height);
            }
            if let Some((s, w)) = &r.stroke {
                seg(s, &mut check);
                check(*w);
            }
            text(&r.label, &mut check);
        }
        for a in [&self.x_axis, &self.y_axis] {
            if let Some(l) = &a.line {
                seg(l, &mut check);
            }
            for t in &a.ticks {
                if let Some(l) = &t.label {
                    text(l, &mut check);
                }
            }
            for t in &a.ticks {
                if let Some(l) = &t.line {
                    seg(l, &mut check);
                }
            }
            if let Some(t) = &a.title {
                text(t, &mut check);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::fit;

    #[test]
    fn fit_ends_on_any_start() {
        // Upstream loops for ever on an infinite start; naiad gives up.
        assert!(fit(f64::INFINITY, |_| false).is_nan());
        // Past 2^53 a step of 1 changes nothing: the fit stops there.
        assert!(fit(1e300, |_| false).is_finite());
        assert_eq!(fit(1e300, |f| f <= 12.0), 12.0);
        assert_eq!(fit(40.0, |f| f <= 12.5), 12.0);
        assert_eq!(fit(5.0, |_| false), 0.0);
    }
}
