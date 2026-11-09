// Ported from mermaid 12.3.0, `src/diagrams/xychart/chartBuilder/` (`orchestrator.ts`,
// `textDimensionCalculator.ts`, `components/chartTitle.ts`, `components/legend.ts`,
// `components/axis/{baseAxis,bandAxis,linearAxis}.ts`, `components/plot/{linePlot,barPlot}.ts`)
// and the layout parts of `src/diagrams/xychart/xychartRenderer.ts` (its groups and data
// labels), with the parts of d3-scale 4.0 (`scaleBand`, `scaleLinear`), d3-array 3.2
// (`ticks`) and d3-shape 3.2 (`line`) they use.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// d3: Copyright 2010-2026 Mike Bostock. ISC License (see THIRD_PARTY_NOTICES).

//! Lays an XY chart out as v12 does: the plot first gets a share of the size, then the
//! title, the axes and the legend take what they need, and the plot grows into the rest.
//! The result is the tree of groups and shapes v12's renderer draws.

use std::collections::HashMap;

use naiad_core::jsnum::{round as js_round, to_string as js};
use naiad_core::text::{Font, Measurer, Style};
use naiad_core::v12::d3::ticks;
use naiad_core::{Diagnostic, Range};

use crate::config::{AxisConfig, Orientation, XyChartConfig};
use crate::model::{Axis, PlotKind, XyChartModel};

/// The theme colour a shape uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paint {
    /// The chart title.
    Title,
    /// The legend's labels.
    LegendText,
    /// The x axis title.
    XTitle,
    /// The x axis tick labels.
    XLabel,
    /// The x axis ticks.
    XTick,
    /// The x axis line.
    XLine,
    /// The y axis title.
    YTitle,
    /// The y axis tick labels.
    YLabel,
    /// The y axis ticks.
    YTick,
    /// The y axis line.
    YLine,
    /// A plot's colour, by palette index.
    Plot(usize),
}

/// How a text sits vertically on its point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VPos {
    /// Its top (`dominant-baseline: text-before-edge`).
    Top,
    /// Its middle (`dominant-baseline: middle`).
    Middle,
}

/// How a text sits horizontally on its point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HPos {
    /// Its start.
    Left,
    /// Its middle.
    Center,
    /// Its end.
    Right,
}

/// A text, drawn at the origin and moved by `translate(x, y) rotate(rotation)`.
#[derive(Debug, Clone, PartialEq)]
pub struct Text {
    /// The text.
    pub text: String,
    /// Where it is translated to (`None`: v12's `undefined`).
    pub x: Option<f64>,
    /// Where it is translated to.
    pub y: Option<f64>,
    /// Its colour.
    pub fill: Paint,
    /// Its font size.
    pub font_size: f64,
    /// Its rotation in degrees.
    pub rotation: f64,
    /// Its vertical anchor.
    pub vertical: VPos,
    /// Its horizontal anchor.
    pub horizontal: HPos,
}

/// A rectangle (a bar or a legend marker).
#[derive(Debug, Clone, PartialEq)]
pub struct Rect {
    /// Left (`None`: v12's `undefined`, the attribute is left out).
    pub x: Option<f64>,
    /// Top.
    pub y: Option<f64>,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
    /// Its colour.
    pub fill: Paint,
}

/// A stroked path.
#[derive(Debug, Clone, PartialEq)]
pub struct Path {
    /// The path data.
    pub d: String,
    /// Its colour.
    pub stroke: Paint,
    /// Its stroke width.
    pub stroke_width: f64,
}

/// A bar's value written on it (`showDataLabel`).
#[derive(Debug, Clone, PartialEq)]
pub struct DataLabel {
    /// The value.
    pub text: String,
    /// Its anchor point.
    pub x: f64,
    /// Its anchor point.
    pub y: f64,
    /// Its font size, the same for all of a plot's labels (may be infinite or negative, as v12
    /// writes it).
    pub font_size: f64,
    /// `text-anchor`.
    pub anchor: &'static str,
    /// `dominant-baseline`.
    pub baseline: &'static str,
}

/// A node of the drawing.
#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    /// A `<g>` with a class.
    Group {
        /// Its class.
        class: String,
        /// Its children, in order.
        children: Vec<Node>,
    },
    /// A `<text>`.
    Text(Text),
    /// A `<rect>`.
    Rect(Rect),
    /// A `<path>`.
    Path(Path),
    /// A bar's value.
    DataLabel(DataLabel),
}

/// A laid-out XY chart.
#[derive(Debug, Clone, PartialEq)]
pub struct XyChartLayout {
    /// The chart's width (the viewBox's).
    pub width: f64,
    /// The chart's height.
    pub height: f64,
    /// What the main group holds after its background, in order.
    pub nodes: Vec<Node>,
}

/// The fonts the chart is measured with.
pub struct Fonts<'a> {
    /// The measurer.
    pub measurer: &'a dyn Measurer,
    /// The font family.
    pub family: &'a str,
}

/// A width and height.
#[derive(Debug, Clone, Copy, Default)]
struct Dim {
    width: f64,
    height: f64,
}

/// A box.
#[derive(Debug, Clone, Copy, Default)]
struct BoxRect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

/// `decodeHTMLEntities`: `&amp;`, `&lt;` and `&gt;` read.
fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let (text, n) = if tail.starts_with("&amp;") {
            ("&", 5)
        } else if tail.starts_with("&lt;") {
            ("<", 4)
        } else if tail.starts_with("&gt;") {
            (">", 4)
        } else {
            ("&", 1)
        };
        out.push_str(text);
        rest = &tail[n..];
    }
    out.push_str(rest);
    out
}

impl Fonts<'_> {
    /// `getMaxDimension`: the widest and tallest of `texts` at `size`. A text is as wide as the
    /// measurer says and as tall as the font's ascent and descent.
    fn max_dimension(&self, texts: &[String], size: f64) -> Dim {
        let font = Font {
            family: self.family.to_owned(),
            size,
            weight: 400,
        };
        let m = self.measurer.metrics(&font);
        let mut d = Dim::default();
        for t in texts {
            let w = self.measurer.width(&decode_entities(t), &font, Style::NONE);
            d.width = d.width.max(w);
            d.height = d.height.max(m.ascent + m.descent);
        }
        d
    }
}

/// d3-scale's continuous `scaleLinear` with two domain and range values, unclamped.
fn linear(domain: (f64, f64), range: (f64, f64), x: f64) -> Option<f64> {
    if x.is_nan() {
        return None;
    }
    let ((d0, d1), (r0, r1)) = if domain.1 < domain.0 {
        ((domain.1, domain.0), (range.1, range.0))
    } else {
        (domain, range)
    };
    let span = d1 - d0;
    let t = if span != 0.0 && !span.is_nan() {
        (x - d0) / span
    } else if span.is_nan() {
        f64::NAN
    } else {
        0.5
    };
    Some(r0 * (1.0 - t) + r1 * t)
}

/// Which side an axis is drawn on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Left,
    Bottom,
    Top,
}

#[derive(Debug, Clone)]
enum AxisKind {
    Band {
        categories: Vec<String>,
        /// Each distinct category's index among the distinct ones (d3's band domain).
        index: HashMap<String, usize>,
    },
    Linear {
        domain: (f64, f64),
    },
}

/// `BaseAxis` with `BandAxis` and `LinearAxis`.
struct AxisLayout<'a> {
    config: &'a AxisConfig,
    title: String,
    kind: AxisKind,
    colors: [Paint; 4],
    rect: BoxRect,
    side: Side,
    show_title: bool,
    show_label: bool,
    show_tick: bool,
    show_axis_line: bool,
    outer_padding: f64,
    title_text_height: f64,
    rotation: f64,
    range: (f64, f64),
    /// The tick labels' size, measured once (it does not depend on the side).
    labels: std::cell::OnceCell<Dim>,
}

impl<'a> AxisLayout<'a> {
    fn new(axis: &Axis, config: &'a AxisConfig, colors: [Paint; 4]) -> Self {
        let kind = match axis {
            Axis::Band { categories, .. } => {
                let mut index = HashMap::new();
                for c in categories {
                    let next = index.len();
                    index.entry(c.clone()).or_insert(next);
                }
                AxisKind::Band {
                    categories: categories.clone(),
                    index,
                }
            }
            Axis::Linear { min, max, .. } => AxisKind::Linear {
                domain: (*min, *max),
            },
        };
        let r = config.label_rotation;
        Self {
            config,
            title: axis.title().to_owned(),
            kind,
            colors,
            rect: BoxRect::default(),
            side: Side::Left,
            show_title: false,
            show_label: false,
            show_tick: false,
            show_axis_line: false,
            outer_padding: 0.0,
            title_text_height: 0.0,
            rotation: if (-90.0..=90.0).contains(&r) {
                r * std::f64::consts::PI / 180.0
            } else {
                0.0
            },
            range: (0.0, 10.0),
            labels: std::cell::OnceCell::new(),
        }
    }

    fn set_range(&mut self, range: (f64, f64)) {
        self.range = range;
        if self.side == Side::Left {
            self.rect.height = range.1 - range.0;
        } else {
            self.rect.width = range.1 - range.0;
        }
    }

    fn get_range(&self) -> (f64, f64) {
        (
            self.range.0 + self.outer_padding,
            self.range.1 - self.outer_padding,
        )
    }

    fn set_side(&mut self, side: Side) {
        self.side = side;
        self.set_range(self.range);
    }

    /// The tick values as v12 writes them.
    fn tick_texts(&self) -> Vec<String> {
        match &self.kind {
            AxisKind::Band { categories, .. } => categories.clone(),
            AxisKind::Linear { .. } => self.tick_numbers().into_iter().map(js).collect(),
        }
    }

    fn tick_numbers(&self) -> Vec<f64> {
        match &self.kind {
            AxisKind::Band { .. } => Vec::new(),
            AxisKind::Linear { domain } => {
                let d = self.domain(*domain);
                ticks(d.0, d.1, 10.0)
            }
        }
    }

    fn tick_count(&self) -> usize {
        match &self.kind {
            AxisKind::Band { categories, .. } => categories.len(),
            AxisKind::Linear { .. } => self.tick_numbers().len(),
        }
    }

    /// The linear scale's domain: reversed on the left, so values go up.
    fn domain(&self, d: (f64, f64)) -> (f64, f64) {
        if self.side == Side::Left {
            (d.1, d.0)
        } else {
            d
        }
    }

    fn tick_distance(&self) -> f64 {
        let r = self.get_range();
        (r.0 - r.1).abs() / self.tick_count() as f64
    }

    fn label_dimension(&self, fonts: &Fonts) -> Dim {
        *self
            .labels
            .get_or_init(|| fonts.max_dimension(&self.tick_texts(), self.config.label_font_size))
    }

    fn recalculate_outer_padding_to_draw_bar(&mut self) {
        let d = self.tick_distance();
        if 0.7 * d > self.outer_padding * 2.0 {
            self.outer_padding = (0.7 * d / 2.0).floor();
        }
    }

    /// The position of `value` (a category, or a number as text) on the axis.
    fn scale(&self, value: &str) -> Option<f64> {
        match &self.kind {
            AxisKind::Band { index, .. } => {
                Some(index.get(value).map_or(self.get_range().0, |&i| {
                    band(index.len(), self.get_range(), i)
                }))
            }
            AxisKind::Linear { domain } => linear(
                self.domain(*domain),
                self.get_range(),
                naiad_core::jsnum::parse_number(value),
            ),
        }
    }

    fn scale_number(&self, value: f64) -> Option<f64> {
        match &self.kind {
            AxisKind::Band { .. } => self.scale(&js(value)),
            AxisKind::Linear { domain } => linear(self.domain(*domain), self.get_range(), value),
        }
    }

    fn calculate_space(&mut self, avail: Dim, fonts: &Fonts) -> Dim {
        let c = self.config;
        if self.side == Side::Left {
            let mut w = avail.width;
            if c.show_axis_line && w > c.axis_line_width {
                w -= c.axis_line_width;
                self.show_axis_line = true;
            }
            if c.show_label {
                let need = self.label_dimension(fonts);
                self.outer_padding = (need.height / 2.0).min(0.2 * avail.height);
                let req = need.width + c.label_padding * 2.0;
                if req <= w {
                    w -= req;
                    self.show_label = true;
                }
            }
            if c.show_tick && w >= c.tick_length {
                self.show_tick = true;
                w -= c.tick_length;
            }
            if c.show_title && !self.title.is_empty() {
                let need =
                    fonts.max_dimension(std::slice::from_ref(&self.title), c.title_font_size);
                let req = need.height + c.title_padding * 2.0;
                self.title_text_height = need.height;
                if req <= w {
                    w -= req;
                    self.show_title = true;
                }
            }
            self.rect.width = avail.width - w;
            self.rect.height = avail.height;
        } else {
            let mut h = avail.height;
            if c.show_axis_line && h > c.axis_line_width {
                h -= c.axis_line_width;
                self.show_axis_line = true;
            }
            if c.show_label {
                let need = self.label_dimension(fonts);
                self.outer_padding = (need.width / 2.0).min(0.2 * avail.width);
                let mut req = need.height;
                if self.side == Side::Bottom && self.rotation != 0.0 {
                    req = req.max(
                        (self.rotation.sin() * need.width).abs()
                            + (self.rotation.cos() * need.height).abs(),
                    );
                }
                req += c.label_padding * 2.0;
                if req <= h {
                    h -= req;
                    self.show_label = true;
                }
            }
            if c.show_tick && h >= c.tick_length {
                self.show_tick = true;
                h -= c.tick_length;
            }
            if c.show_title && !self.title.is_empty() {
                let need =
                    fonts.max_dimension(std::slice::from_ref(&self.title), c.title_font_size);
                let req = need.height + c.title_padding * 2.0;
                self.title_text_height = need.height;
                if req <= h {
                    h -= req;
                    self.show_title = true;
                }
            }
            self.rect.width = avail.width;
            self.rect.height = avail.height - h;
        }
        Dim {
            width: self.rect.width,
            height: self.rect.height,
        }
    }

    fn offset_by_rotation(&self, fonts: &Fonts, height: bool) -> f64 {
        if self.rotation == 0.0 {
            return 0.0;
        }
        let d = self.label_dimension(fonts);
        self.rotation.sin() * if height { d.height } else { d.width } / 2.0
    }

    fn text(&self, text: String, x: Option<f64>, y: Option<f64>, fill: Paint, size: f64) -> Text {
        Text {
            text,
            x,
            y,
            fill,
            font_size: size,
            rotation: 0.0,
            vertical: VPos::Middle,
            horizontal: HPos::Center,
        }
    }

    fn drawables(&self, fonts: &Fonts) -> Vec<Shape> {
        let c = self.config;
        let [title_c, label_c, tick_c, line_c] = self.colors;
        let r = self.rect;
        let ticks = self.tick_texts();
        let at = |t: &str| self.scale(t);
        let mut out = Vec::new();
        let line_w = if self.show_axis_line {
            c.axis_line_width
        } else {
            0.0
        };
        let tick_l = if self.show_tick { c.tick_length } else { 0.0 };
        let fmt = |v: Option<f64>| v.map_or_else(|| "undefined".to_owned(), js);
        match self.side {
            Side::Left => {
                let g = |s: &str| vec!["left-axis".to_owned(), s.to_owned()];
                if self.show_axis_line {
                    let x = r.x + r.width - c.axis_line_width / 2.0;
                    out.push(Shape::paths(
                        g("axisl-line"),
                        vec![Path {
                            d: format!(
                                "M {},{} L {},{} ",
                                js(x),
                                js(r.y),
                                js(x),
                                js(r.y + r.height)
                            ),
                            stroke: line_c,
                            stroke_width: c.axis_line_width,
                        }],
                    ));
                }
                if self.show_label {
                    let x = r.x + r.width
                        - if self.show_label {
                            c.label_padding
                        } else {
                            0.0
                        }
                        - tick_l
                        - line_w;
                    out.push(Shape::texts(
                        g("label"),
                        ticks
                            .iter()
                            .map(|t| Text {
                                vertical: VPos::Middle,
                                horizontal: HPos::Right,
                                ..self.text(t.clone(), Some(x), at(t), label_c, c.label_font_size)
                            })
                            .collect(),
                    ));
                }
                if self.show_tick {
                    let x = r.x + r.width - line_w;
                    out.push(Shape::paths(
                        g("ticks"),
                        ticks
                            .iter()
                            .map(|t| Path {
                                d: format!(
                                    "M {},{} L {},{}",
                                    js(x),
                                    fmt(at(t)),
                                    js(x - c.tick_length),
                                    fmt(at(t))
                                ),
                                stroke: tick_c,
                                stroke_width: c.tick_width,
                            })
                            .collect(),
                    ));
                }
                if self.show_title {
                    out.push(Shape::texts(
                        g("title"),
                        vec![Text {
                            rotation: 270.0,
                            vertical: VPos::Top,
                            horizontal: HPos::Center,
                            ..self.text(
                                self.title.clone(),
                                Some(r.x + c.title_padding),
                                Some(r.y + r.height / 2.0),
                                title_c,
                                c.title_font_size,
                            )
                        }],
                    ));
                }
            }
            Side::Bottom => {
                let g = |s: &str| vec!["bottom-axis".to_owned(), s.to_owned()];
                if self.show_axis_line {
                    let y = r.y + c.axis_line_width / 2.0;
                    out.push(Shape::paths(
                        g("axis-line"),
                        vec![Path {
                            d: format!("M {},{} L {},{}", js(r.x), js(y), js(r.x + r.width), js(y)),
                            stroke: line_c,
                            stroke_width: c.axis_line_width,
                        }],
                    ));
                }
                if self.show_label {
                    let dx = self.offset_by_rotation(fonts, true);
                    let y = r.y
                        + c.label_padding
                        + tick_l
                        + line_w
                        + self.offset_by_rotation(fonts, false).abs();
                    let rotation = self.rotation * 180.0 / std::f64::consts::PI;
                    out.push(Shape::texts(
                        g("label"),
                        ticks
                            .iter()
                            .map(|t| Text {
                                rotation,
                                vertical: VPos::Top,
                                horizontal: HPos::Center,
                                ..self.text(
                                    t.clone(),
                                    at(t).map(|x| x + dx),
                                    Some(y),
                                    label_c,
                                    c.label_font_size,
                                )
                            })
                            .collect(),
                    ));
                }
                if self.show_tick {
                    let y = r.y + line_w;
                    out.push(Shape::paths(
                        g("ticks"),
                        ticks
                            .iter()
                            .map(|t| Path {
                                d: format!(
                                    "M {},{} L {},{}",
                                    fmt(at(t)),
                                    js(y),
                                    fmt(at(t)),
                                    js(y + c.tick_length)
                                ),
                                stroke: tick_c,
                                stroke_width: c.tick_width,
                            })
                            .collect(),
                    ));
                }
                if self.show_title {
                    out.push(Shape::texts(
                        g("title"),
                        vec![Text {
                            vertical: VPos::Top,
                            horizontal: HPos::Center,
                            ..self.text(
                                self.title.clone(),
                                Some(self.range.0 + (self.range.1 - self.range.0) / 2.0),
                                Some(r.y + r.height - c.title_padding - self.title_text_height),
                                title_c,
                                c.title_font_size,
                            )
                        }],
                    ));
                }
            }
            Side::Top => {
                let g = |s: &str| vec!["top-axis".to_owned(), s.to_owned()];
                if self.show_axis_line {
                    let y = r.y + r.height - c.axis_line_width / 2.0;
                    out.push(Shape::paths(
                        g("axis-line"),
                        vec![Path {
                            d: format!("M {},{} L {},{}", js(r.x), js(y), js(r.x + r.width), js(y)),
                            stroke: line_c,
                            stroke_width: c.axis_line_width,
                        }],
                    ));
                }
                if self.show_label {
                    let y =
                        r.y + if self.show_title {
                            self.title_text_height + c.title_padding * 2.0
                        } else {
                            0.0
                        } + c.label_padding;
                    out.push(Shape::texts(
                        g("label"),
                        ticks
                            .iter()
                            .map(|t| Text {
                                vertical: VPos::Top,
                                horizontal: HPos::Center,
                                ..self.text(t.clone(), at(t), Some(y), label_c, c.label_font_size)
                            })
                            .collect(),
                    ));
                }
                if self.show_tick {
                    let y = r.y;
                    out.push(Shape::paths(
                        g("ticks"),
                        ticks
                            .iter()
                            .map(|t| Path {
                                d: format!(
                                    "M {},{} L {},{}",
                                    fmt(at(t)),
                                    js(y + r.height - line_w),
                                    fmt(at(t)),
                                    js(y + r.height - c.tick_length - line_w)
                                ),
                                stroke: tick_c,
                                stroke_width: c.tick_width,
                            })
                            .collect(),
                    ));
                }
                if self.show_title {
                    out.push(Shape::texts(
                        g("title"),
                        vec![Text {
                            vertical: VPos::Top,
                            horizontal: HPos::Center,
                            ..self.text(
                                self.title.clone(),
                                Some(r.x + r.width / 2.0),
                                Some(r.y + c.title_padding),
                                title_c,
                                c.title_font_size,
                            )
                        }],
                    ));
                }
            }
        }
        out
    }
}

/// d3's `scaleBand` with `paddingInner(1)`, `paddingOuter(0)` and `align(0.5)`: the position
/// of the `i`-th of `n` distinct categories.
fn band(n: usize, range: (f64, f64), i: usize) -> f64 {
    let (r0, r1) = range;
    let reverse = r1 < r0;
    let (mut start, stop) = if reverse { (r1, r0) } else { (r0, r1) };
    let nf = n as f64;
    let step = (stop - start) / (nf - 1.0).max(1.0);
    start += (stop - start - step * (nf - 1.0)) * 0.5;
    let i = if reverse { n - 1 - i } else { i };
    start + step * i as f64
}

/// One of v12's drawable elements: shapes of one kind in a group path.
#[derive(Debug, Clone)]
struct Shape {
    groups: Vec<String>,
    items: Vec<Node>,
}

impl Shape {
    fn texts(groups: Vec<String>, items: Vec<Text>) -> Self {
        Self {
            groups,
            items: items.into_iter().map(Node::Text).collect(),
        }
    }

    fn paths(groups: Vec<String>, items: Vec<Path>) -> Self {
        Self {
            groups,
            items: items.into_iter().map(Node::Path).collect(),
        }
    }

    fn rects(groups: Vec<String>, items: Vec<Rect>) -> Self {
        Self {
            groups,
            items: items.into_iter().map(Node::Rect).collect(),
        }
    }
}

/// d3-shape's `line()` with the linear curve and 3 digits: `M x,yLx,y…`, a lone point closed
/// with `Z`, nothing for no points.
fn line_path(points: &[(f64, f64)]) -> Option<String> {
    let r = |v: f64| js(js_round(v * 1000.0) / 1000.0);
    let mut out = String::new();
    for (i, &(x, y)) in points.iter().enumerate() {
        out.push(if i == 0 { 'M' } else { 'L' });
        out.push_str(&r(x));
        out.push(',');
        out.push_str(&r(y));
    }
    if points.len() == 1 {
        out.push('Z');
    }
    (!out.is_empty()).then_some(out)
}

/// v12 writes the first plot's values on every group of rectangles, so one with more of them
/// than the first plot has points (or an undefined value) fails there.
fn data_label_error() -> Diagnostic {
    Diagnostic::error(
        "XYCHART_LAYOUT",
        "Mermaid 12 cannot write the data labels: a bar plot has more points than the first plot.",
        Range::default(),
    )
}

/// The largest font size `start - k` (k = 0, 1, …) for which `fits` holds, or the first one
/// that is not above 0: v12's `while (!fits(size) && size > 0) size -= 1`, in closed form for
/// large sizes. `fits` must only get easier as the size falls.
fn shrink(start: f64, limit: f64, fits: impl Fn(f64) -> bool) -> f64 {
    if !start.is_finite() {
        // v12 would subtract forever from an infinite size; NaN stops at once.
        return if start.is_nan() { start } else { limit.floor() };
    }
    let mut size = start;
    // Jump close to where the loop would stop (where `fits` holds, or at 0), then walk the
    // last steps.
    let k = (size - limit - 2.0).floor().min(size.ceil() - 2.0);
    if k > 0.0 {
        size -= k;
    }
    let mut guard = 0;
    while !fits(size) && size > 0.0 && guard < 1_000_000 {
        size -= 1.0;
        guard += 1;
    }
    size
}

/// Lays the chart out.
///
/// # Errors
///
/// `XYCHART_LAYOUT` where Mermaid 12's renderer fails: a chart without plots, or data labels
/// for a bar plot with more points than the first plot.
pub fn layout_xychart(
    model: &XyChartModel,
    config: &XyChartConfig,
    fonts: &Fonts,
) -> Result<XyChartLayout, Diagnostic> {
    if model.plots.is_empty() {
        return Err(Diagnostic::error(
            "XYCHART_LAYOUT",
            "The chart has no plot (`line` or `bar`) to draw.",
            Range::default(),
        ));
    }
    let horizontal = model.orientation == Orientation::Horizontal;
    let mut x_axis = AxisLayout::new(
        &model.x_axis,
        &config.x_axis,
        [Paint::XTitle, Paint::XLabel, Paint::XTick, Paint::XLine],
    );
    let mut y_axis = AxisLayout::new(
        &model.y_axis,
        &config.y_axis,
        [Paint::YTitle, Paint::YLabel, Paint::YTick, Paint::YLine],
    );

    // Orchestrator.calculateVerticalSpace / calculateHorizontalSpace.
    let mut avail_w = config.width;
    let mut avail_h = config.height;
    let mut chart_w = (avail_w * config.plot_reserved_space_percent / 100.0).floor();
    let mut chart_h = (avail_h * config.plot_reserved_space_percent / 100.0).floor();
    avail_w -= chart_w;
    avail_h -= chart_h;
    // The title.
    let title_dim = fonts.max_dimension(std::slice::from_ref(&model.title), config.title_font_size);
    let mut title = BoxRect::default();
    let mut title_width = 0.0;
    let mut show_title = false;
    {
        let need_w = title_dim.width.max(config.width);
        let need_h = title_dim.height + 2.0 * config.title_padding;
        if need_h <= avail_h && config.show_title && !model.title.is_empty() {
            title.width = need_w;
            title.height = need_h;
            title_width = title_dim.width;
            show_title = true;
        }
    }
    let title_h = title.height;
    avail_h -= title_h;
    let (plot_x, plot_y);
    if horizontal {
        x_axis.set_side(Side::Left);
        let used = x_axis.calculate_space(
            Dim {
                width: avail_w,
                height: avail_h,
            },
            fonts,
        );
        avail_w -= used.width;
        plot_x = used.width;
        y_axis.set_side(Side::Top);
        let used = y_axis.calculate_space(
            Dim {
                width: avail_w,
                height: avail_h,
            },
            fonts,
        );
        avail_h -= used.height;
        plot_y = title_h + used.height;
    } else {
        x_axis.set_side(Side::Bottom);
        let used = x_axis.calculate_space(
            Dim {
                width: avail_w,
                height: avail_h,
            },
            fonts,
        );
        avail_h -= used.height;
        y_axis.set_side(Side::Left);
        let used = y_axis.calculate_space(
            Dim {
                width: avail_w,
                height: avail_h,
            },
            fonts,
        );
        plot_x = used.width;
        avail_w -= used.width;
        plot_y = title_h;
    }
    // The legend.
    let legend_size = config.legend_font_size;
    let (marker, marker_gap, item_gap) =
        (legend_size * 0.75, legend_size * 0.35, legend_size * 0.5);
    let mut legend_plots: Vec<usize> = if config.show_legend {
        (0..model.plots.len())
            .filter(|&i| !model.plots[i].title.is_empty())
            .collect()
    } else {
        Vec::new()
    };
    let mut legend = BoxRect::default();
    if !legend_plots.is_empty() {
        let titles: Vec<String> = legend_plots
            .iter()
            .map(|&i| model.plots[i].title.clone())
            .collect();
        let d = fonts.max_dimension(&titles, legend_size);
        let n = legend_plots.len() as f64;
        let need_w = config.legend_padding * 2.0 + marker + marker_gap + d.width;
        let need_h = config.legend_padding * 2.0 + n * legend_size + (n - 1.0) * item_gap;
        if need_w <= avail_w && need_h <= chart_h {
            legend.width = need_w;
            legend.height = need_h;
        } else {
            legend_plots.clear();
        }
    }
    avail_w -= legend.width;
    if avail_w > 0.0 {
        chart_w += avail_w;
    }
    if avail_h > 0.0 {
        chart_h += avail_h;
    }
    let plot = BoxRect {
        x: plot_x,
        y: plot_y,
        width: chart_w,
        height: chart_h,
    };
    // title.alignTo(plotX, plotX + chartWidth)
    let half = title_width.min(config.width) / 2.0;
    let center = ((plot_x + plot_x + chart_w) / 2.0)
        .max(half)
        .min(config.width - half);
    title.x = center - half;
    title.width = half * 2.0;
    legend.x = plot_x + chart_w;
    legend.y = plot_y + ((chart_h - legend.height) / 2.0).max(0.0);
    if horizontal {
        y_axis.set_range((plot_x, plot_x + chart_w));
        y_axis.rect.x = plot_x;
        y_axis.rect.y = title_h;
        x_axis.set_range((plot_y, plot_y + chart_h));
        x_axis.rect.x = 0.0;
        x_axis.rect.y = plot_y;
    } else {
        x_axis.set_range((plot_x, plot_x + chart_w));
        x_axis.rect.x = plot_x;
        x_axis.rect.y = plot_y + chart_h;
        y_axis.set_range((plot_y, plot_y + chart_h));
        y_axis.rect.x = 0.0;
        y_axis.rect.y = plot_y;
    }
    if model.plots.iter().any(|p| p.kind == PlotKind::Bar) {
        x_axis.recalculate_outer_padding_to_draw_bar();
    }

    // The drawables, in v12's component order: title, plot, legend, x axis, y axis.
    let mut shapes: Vec<Shape> = Vec::new();
    if show_title {
        shapes.push(Shape::texts(
            vec!["chart-title".into()],
            vec![Text {
                text: model.title.clone(),
                x: Some(title.x + title.width / 2.0),
                y: Some(title.y + title.height / 2.0),
                fill: Paint::Title,
                font_size: config.title_font_size,
                rotation: 0.0,
                vertical: VPos::Middle,
                horizontal: HPos::Center,
            }],
        ));
    }
    // The plots, with the data labels the renderer adds to bar plots.
    let first_values: Vec<Option<f64>> = model.plots[0].data.iter().map(|d| d.1).collect();
    for (i, p) in model.plots.iter().enumerate() {
        let points: Vec<(Option<f64>, Option<f64>)> = p
            .data
            .iter()
            .map(|(x, y)| (x_axis.scale(x), y.and_then(|y| y_axis.scale_number(y))))
            .collect();
        let nan = |v: Option<f64>| v.unwrap_or(f64::NAN);
        match p.kind {
            PlotKind::Line => {
                let path_points: Vec<(f64, f64)> = points
                    .iter()
                    .map(|&(a, b)| {
                        if horizontal {
                            (nan(b), nan(a))
                        } else {
                            (nan(a), nan(b))
                        }
                    })
                    .collect();
                let Some(d) = line_path(&path_points) else {
                    continue;
                };
                let group = vec!["plot".to_owned(), format!("line-plot-{i}")];
                shapes.push(Shape::paths(
                    group.clone(),
                    vec![Path {
                        d,
                        stroke: Paint::Plot(p.color),
                        stroke_width: 2.0,
                    }],
                ));
                if let Some(labels) = &p.point_labels {
                    let mut texts = Vec::new();
                    for (k, &(px, py)) in points.iter().enumerate() {
                        let Some(label) = labels.get(k).filter(|l| !l.is_empty()) else {
                            continue;
                        };
                        texts.push(if horizontal {
                            Text {
                                text: label.clone(),
                                x: py.map(|v| v + 10.0).or(Some(f64::NAN)),
                                y: px,
                                fill: Paint::Plot(p.color),
                                font_size: 12.0,
                                rotation: 0.0,
                                vertical: VPos::Middle,
                                horizontal: HPos::Left,
                            }
                        } else {
                            Text {
                                text: label.clone(),
                                x: px,
                                y: py.map(|v| v - 10.0).or(Some(f64::NAN)),
                                fill: Paint::Plot(p.color),
                                font_size: 12.0,
                                rotation: 0.0,
                                vertical: VPos::Middle,
                                horizontal: HPos::Center,
                            }
                        });
                    }
                    if !texts.is_empty() {
                        let mut g = group;
                        g.push("labels".into());
                        shapes.push(Shape::texts(g, texts));
                    }
                }
            }
            PlotKind::Bar => {
                let bar_w = (x_axis.outer_padding * 2.0).min(x_axis.tick_distance()) * (1.0 - 0.05);
                let half_w = bar_w / 2.0;
                let rects: Vec<Rect> = points
                    .iter()
                    .map(|&(a, b)| {
                        if horizontal {
                            Rect {
                                x: Some(plot.x),
                                y: Some(nan(a) - half_w),
                                height: bar_w,
                                width: nan(b) - plot.x,
                                fill: Paint::Plot(p.color),
                            }
                        } else {
                            Rect {
                                x: Some(nan(a) - half_w),
                                y: b,
                                width: bar_w,
                                height: plot.y + plot.height - nan(b),
                                fill: Paint::Plot(p.color),
                            }
                        }
                    })
                    .collect();
                shapes.push(Shape::rects(
                    vec!["plot".to_owned(), format!("bar-plot-{i}")],
                    rects,
                ));
            }
        }
    }
    // The legend.
    if !legend_plots.is_empty() {
        let row = legend_size + item_gap;
        let sx = legend.x + config.legend_padding;
        let sy = legend.y + config.legend_padding;
        let mut bars = Vec::new();
        let mut lines = Vec::new();
        for (k, &i) in legend_plots.iter().enumerate() {
            let p = &model.plots[i];
            let k = k as f64;
            if p.kind == PlotKind::Bar {
                bars.push(Rect {
                    x: Some(sx),
                    y: Some(sy + k * row),
                    width: marker,
                    height: marker,
                    fill: Paint::Plot(p.color),
                });
            } else {
                let my = sy + k * row + marker / 2.0;
                lines.push(Path {
                    d: format!("M {},{} L {},{}", js(sx), js(my), js(sx + marker), js(my)),
                    stroke: Paint::Plot(p.color),
                    stroke_width: 2.0,
                });
            }
        }
        shapes.push(Shape::rects(vec!["legend".into(), "markers".into()], bars));
        shapes.push(Shape::paths(vec!["legend".into(), "markers".into()], lines));
        shapes.push(Shape::texts(
            vec!["legend".into(), "label".into()],
            legend_plots
                .iter()
                .enumerate()
                .map(|(k, &i)| Text {
                    text: model.plots[i].title.clone(),
                    x: Some(sx + marker + marker_gap),
                    y: Some(sy + k as f64 * row + marker / 2.0),
                    fill: Paint::LegendText,
                    font_size: legend_size,
                    rotation: 0.0,
                    vertical: VPos::Middle,
                    horizontal: HPos::Left,
                })
                .collect(),
        ));
    }
    shapes.extend(x_axis.drawables(fonts));
    shapes.extend(y_axis.drawables(fonts));

    // The renderer writes data labels after every group of rectangles it draws: the bars, and
    // the legend's markers too.
    if config.show_data_label {
        for shape in &mut shapes {
            let rects: Vec<Rect> = shape
                .items
                .iter()
                .filter_map(|n| match n {
                    Node::Rect(r) => Some(r.clone()),
                    _ => None,
                })
                .collect();
            if rects.is_empty() {
                continue;
            }
            // `labelData[i].toString()` throws past the first plot's end and for an undefined
            // value.
            if rects.len() > first_values.len()
                || first_values[..rects.len()].iter().any(Option::is_none)
            {
                return Err(data_label_error());
            }
            shape.items.extend(
                data_labels(
                    &rects,
                    &first_values,
                    horizontal,
                    config.show_data_label_outside_bar,
                )
                .into_iter()
                .map(Node::DataLabel),
            );
        }
    }

    Ok(XyChartLayout {
        width: config.width,
        height: config.height,
        nodes: group_tree(shapes),
    })
}

/// The renderer's data labels for a bar plot's rectangles, with the first plot's values as
/// their texts.
fn data_labels(
    rects: &[Rect],
    values: &[Option<f64>],
    horizontal: bool,
    outside: bool,
) -> Vec<DataLabel> {
    let items: Vec<(&Rect, String)> = rects
        .iter()
        .enumerate()
        .map(|(i, r)| (r, values[i].map_or_else(String::new, js)))
        .filter(|(r, _)| r.width > 0.0 && r.height > 0.0)
        .collect();
    let len = |s: &str| s.encode_utf16().count() as f64;
    let sizes: Vec<f64> = items
        .iter()
        .map(|(r, label)| {
            let n = len(label);
            if horizontal {
                let fits = |size: f64| size * n * 0.7 <= r.width - 10.0;
                let limit = (r.width - 10.0) / (n * 0.7);
                shrink(r.height * 0.7, limit, fits)
            } else {
                let y = r.y.unwrap_or(f64::NAN);
                let x = r.x.unwrap_or(f64::NAN);
                let fits = |size: f64| {
                    let w = size * n * 0.7;
                    let cx = x + r.width / 2.0;
                    cx - w / 2.0 >= x
                        && cx + w / 2.0 <= x + r.width
                        && y + 10.0 + size <= y + r.height
                };
                shrink(
                    r.width / (n * 0.7),
                    (r.height - 10.0).min(r.width / (n * 0.7)),
                    fits,
                )
            }
        })
        .collect();
    let size = sizes
        .iter()
        .fold(f64::INFINITY, |a, &b| {
            if b.is_nan() || a.is_nan() {
                f64::NAN
            } else {
                a.min(b)
            }
        })
        .floor();
    items
        .into_iter()
        .map(|(r, text)| {
            let x = r.x.unwrap_or(f64::NAN);
            let y = r.y.unwrap_or(f64::NAN);
            if horizontal {
                DataLabel {
                    text,
                    x: if outside {
                        x + r.width + 10.0
                    } else {
                        x + r.width - 10.0
                    },
                    y: y + r.height / 2.0,
                    font_size: size,
                    anchor: if outside { "start" } else { "end" },
                    baseline: "middle",
                }
            } else {
                DataLabel {
                    text,
                    x: x + r.width / 2.0,
                    y: if outside { y - 10.0 } else { y + 10.0 },
                    font_size: size,
                    anchor: "middle",
                    baseline: if outside { "auto" } else { "hanging" },
                }
            }
        })
        .collect()
}

/// The renderer's `getGroup`: each shape goes into the group its class list names, created
/// on first use under the group of the list's prefix.
fn group_tree(shapes: Vec<Shape>) -> Vec<Node> {
    struct G {
        class: String,
        children: Vec<Child>,
    }
    enum Child {
        Group(usize),
        Item(Node),
    }
    let mut groups: Vec<G> = vec![G {
        class: String::new(),
        children: Vec::new(),
    }];
    let mut by_prefix: HashMap<String, usize> = HashMap::new();
    for shape in shapes {
        if shape.items.is_empty() {
            continue;
        }
        let mut elem = 0;
        let mut prefix = String::new();
        for (i, class) in shape.groups.iter().enumerate() {
            let parent = if i > 0 {
                by_prefix.get(&prefix).copied().unwrap_or(0)
            } else {
                0
            };
            prefix.push_str(class);
            elem = match by_prefix.get(&prefix) {
                Some(&g) => g,
                None => {
                    groups.push(G {
                        class: class.clone(),
                        children: Vec::new(),
                    });
                    let g = groups.len() - 1;
                    groups[parent].children.push(Child::Group(g));
                    by_prefix.insert(prefix.clone(), g);
                    g
                }
            };
        }
        groups[elem]
            .children
            .extend(shape.items.into_iter().map(Child::Item));
    }
    fn build(groups: &mut Vec<G>, g: usize) -> Vec<Node> {
        let children = std::mem::take(&mut groups[g].children);
        children
            .into_iter()
            .map(|c| match c {
                Child::Item(n) => n,
                Child::Group(k) => Node::Group {
                    class: groups[k].class.clone(),
                    children: build(groups, k),
                },
            })
            .collect()
    }
    build(&mut groups, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_as_d3() {
        assert_eq!(
            ticks(0.0, 10.0, 10.0),
            (0..=10).map(f64::from).collect::<Vec<_>>()
        );
        assert_eq!(ticks(11000.0, 4000.0, 10.0)[0], 11000.0);
        assert_eq!(ticks(0.0, 1.0, 10.0)[3], 0.3);
        assert!(ticks(f64::INFINITY, f64::NEG_INFINITY, 10.0).is_empty());
    }

    #[test]
    fn lines_as_d3() {
        assert_eq!(
            line_path(&[(1.23456, 2.0), (3.0, 4.0015)]).unwrap(),
            "M1.235,2L3,4.002"
        );
        assert_eq!(line_path(&[(1.0, 2.0)]).unwrap(), "M1,2Z");
        assert_eq!(line_path(&[]), None);
    }

    #[test]
    fn shrinking_matches_the_loop() {
        for limit in [37.5, 0.5, -0.5, -9.5, -1000.25] {
            let fits = |s: f64| s <= limit;
            for start in [-3.0, 0.0, 0.5, 10.0, 40.25, 73.15, 1000.5, 123_456.75] {
                let mut slow = start;
                while !fits(slow) && slow > 0.0 {
                    slow -= 1.0;
                }
                assert_eq!(shrink(start, limit, fits), slow, "{start} {limit}");
            }
        }
    }
}
