// Ported from @mermaid-js/diagram-radar 13.0.0-beta.5, `src/layout/layout.ts`,
// `src/layout/curve.ts`, `src/layout/metrics.ts` and `src/layout/types.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Lays out a radar chart in px: v12's renderer geometry (`renderer.ts`), with every label
//! measured and the bounds of everything drawn.

use std::cmp::Ordering;
use std::f64::consts::PI;

use naiad_core::jsmath;
use naiad_core::jsnum;
use naiad_core::text::{Font, LabelBox, LabelOptions, Measurer, layout_label_with};
use naiad_core::theme::Theme;

use crate::config::RadarOptions;
use crate::model::{Graticule, RadarModel, largest_entry};

/// v12's fixed lengths and thresholds.
const LABEL_PAD: f64 = 4.0;
const ANCHOR_THRESHOLD: f64 = 0.01;
const LEGEND_ROW: f64 = 20.0;
/// The room between a moved title and the axis label it would meet.
const TITLE_LABEL_GAP: f64 = 4.0;
const LEGEND_TEXT_GAP: f64 = 4.0;
const LEGEND_FACTOR: f64 = 3.0 / 4.0;
/// v12 writes `radarCurve-0` … `radarCurve-11`: a curve takes slot `index mod 12`.
pub const SLOTS: usize = 12;
/// The CSS weight radar text is measured and drawn at.
const NORMAL_WEIGHT: u16 = 400;

/// A point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    /// x.
    pub x: f64,
    /// y.
    pub y: f64,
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

impl Rect {
    /// Its centre.
    pub fn centre(&self) -> Point {
        Point {
            x: self.x + self.width / 2.0,
            y: self.y + self.height / 2.0,
        }
    }
}

/// A measured label and its box.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    /// Its box.
    pub rect: Rect,
    /// The measured text.
    pub text: LabelBox,
}

/// One cubic segment of a closed round curve.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Segment {
    /// The first control point.
    pub c1: Point,
    /// The second control point.
    pub c2: Point,
    /// Where it ends.
    pub to: Point,
}

/// A graticule ring.
#[derive(Debug, Clone, PartialEq)]
pub struct Ring {
    /// Its radius.
    pub radius: f64,
    /// A polygon's corners; none for a circle.
    pub points: Vec<Point>,
}

/// An axis.
#[derive(Debug, Clone, PartialEq)]
pub struct Spoke {
    /// The axis's AST id.
    pub ast: String,
    /// Where its line ends.
    pub end: Point,
    /// Its label.
    pub label: Placed,
}

/// A drawn curve.
#[derive(Debug, Clone, PartialEq)]
pub struct CurveLayout {
    /// The curve's AST id.
    pub ast: String,
    /// Its colour slot.
    pub slot: usize,
    /// One point per axis.
    pub points: Vec<Point>,
    /// Its round segments (under a circle graticule only).
    pub segments: Vec<Segment>,
}

/// A legend row.
#[derive(Debug, Clone, PartialEq)]
pub struct LegendRow {
    /// The curve's AST id.
    pub ast: String,
    /// Its colour slot.
    pub slot: usize,
    /// The swatch.
    pub swatch: Rect,
    /// The label.
    pub label: Placed,
}

/// The stroke widths.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Strokes {
    /// Axis lines.
    pub axis: f64,
    /// Curves.
    pub curve: f64,
    /// Rings.
    pub graticule: f64,
}

/// The fonts.
#[derive(Debug, Clone, PartialEq)]
pub struct Fonts {
    /// Axis labels.
    pub axis: Font,
    /// Legend labels.
    pub legend: Font,
    /// The title.
    pub title: Font,
}

/// A laid-out radar chart.
#[derive(Debug, Clone, PartialEq)]
pub struct RadarLayout {
    /// The chart's centre.
    pub center: Point,
    /// Its radius.
    pub radius: f64,
    /// The graticule's shape.
    pub graticule: Graticule,
    /// The rings.
    pub rings: Vec<Ring>,
    /// The axes.
    pub spokes: Vec<Spoke>,
    /// The drawn curves.
    pub curves: Vec<CurveLayout>,
    /// The legend.
    pub legend: Vec<LegendRow>,
    /// The title.
    pub title: Option<Placed>,
    /// The stroke widths.
    pub strokes: Strokes,
    /// The fonts.
    pub fonts: Fonts,
    /// Everything drawn.
    pub bounds: Rect,
}

impl RadarLayout {
    /// The first number the SVG would write that is not finite (upstream throws on it), in
    /// upstream's order: the `max-width` style's width (with `useMaxWidth`), then the
    /// `viewBox`, its size rounded up as written.
    pub fn first_non_finite(&self, use_max_width: bool) -> Option<f64> {
        let b = self.bounds;
        let width = jsnum::max(1.0, b.width.ceil());
        let height = jsnum::max(1.0, b.height.ceil());
        let style = use_max_width.then_some(width);
        style
            .into_iter()
            .chain([
                b.x,
                b.y,
                width,
                height,
                self.strokes.graticule,
                self.strokes.axis,
                self.strokes.curve,
                self.fonts.axis.size,
                self.fonts.legend.size,
                self.fonts.title.size,
            ])
            .find(|v| !v.is_finite())
    }
}

/// v12 `closedRoundCurve`: one cubic segment per point, to the next, with control points
/// along the neighbours' chords.
pub fn closed_round_curve(points: &[Point], tension: f64) -> Vec<Segment> {
    let n = points.len();
    let at = |i: usize| points[i % n];
    (0..n)
        .map(|i| {
            let p0 = at(i + n - 1);
            let p1 = at(i);
            let p2 = at(i + 1);
            let p3 = at(i + 2);
            Segment {
                c1: Point {
                    x: p1.x + (p2.x - p0.x) * tension,
                    y: p1.y + (p2.y - p0.y) * tension,
                },
                c2: Point {
                    x: p2.x - (p3.x - p1.x) * tension,
                    y: p2.y - (p3.y - p1.y) * tension,
                },
                to: p2,
            }
        })
        .collect()
}

/// v12 `relativeRadius`: `value` clamped to `[min, max]`, scaled to `[0, radius]`; never NaN.
pub fn relative_radius(value: f64, min: f64, max: f64, radius: f64) -> f64 {
    // An empty range, or a NaN end.
    if !matches!(
        max.partial_cmp(&min),
        Some(Ordering::Less | Ordering::Greater)
    ) {
        return 0.0;
    }
    let clipped = jsnum::min(jsnum::max(value, min), max);
    if clipped == max {
        return radius;
    }
    if clipped == min {
        return 0.0;
    }
    let share = (clipped - min) / (max - min);
    if share.is_finite() {
        radius * share
    } else {
        0.0
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Anchor {
    Start,
    Middle,
    End,
}

#[derive(Clone, Copy, PartialEq)]
enum Baseline {
    Hanging,
    Auto,
    Central,
}

/// v12's three-way choice by `cos θ` or `sin θ`, with its ±0.01 dead band.
fn side<T>(v: f64, positive: T, negative: T, near: T) -> T {
    if v > ANCHOR_THRESHOLD {
        positive
    } else if v < -ANCHOR_THRESHOLD {
        negative
    } else {
        near
    }
}

/// How much taller than one line a label is: 0 for one line, or none.
fn extra_lines(text: &LabelBox) -> f64 {
    jsnum::max(0.0, text.height - text.line_height)
}

/// A label's box for v12's `text-anchor` and `dominant-baseline` at `at`.
fn place_at(text: LabelBox, at: Point, anchor: Anchor, baseline: Baseline) -> Placed {
    let shift = match anchor {
        Anchor::Start => 0.0,
        Anchor::Middle => 0.5,
        Anchor::End => 1.0,
    };
    let x = at.x - shift * text.width;
    let y = match baseline {
        Baseline::Hanging => at.y,
        Baseline::Auto => at.y - text.baseline - extra_lines(&text),
        Baseline::Central => at.y - text.height / 2.0,
    };
    Placed {
        rect: Rect {
            x,
            y,
            width: text.width,
            height: text.height,
        },
        text,
    }
}

/// The title (`:41-45`): middle-anchored on the centre at the canvas top, `hanging`. When its
/// box meets an axis label, it moves up to `TITLE_LABEL_GAP` above that label's top, again
/// until it meets none (D739); with no overlap it is where v12 put it.
fn title_of(text: LabelBox, center: Point, spokes: &[Spoke]) -> Placed {
    let mut title = place_at(
        text,
        Point {
            x: center.x,
            y: 0.0,
        },
        Anchor::Middle,
        Baseline::Hanging,
    );
    // Each move puts the title above the label it met, so it meets that one no more.
    for _ in 0..=spokes.len() {
        let Some(hit) = spokes.iter().find(|s| meets(&title.rect, &s.label.rect)) else {
            break;
        };
        title.rect.y = hit.label.rect.y - TITLE_LABEL_GAP - title.rect.height;
    }
    title
}

fn meets(a: &Rect, b: &Rect) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

/// The union of what is drawn.
struct Bounds {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Bounds {
    fn add(&mut self, r: Rect) {
        self.x0 = jsnum::min(self.x0, r.x);
        self.y0 = jsnum::min(self.y0, r.y);
        self.x1 = jsnum::max(self.x1, r.x + r.width);
        self.y1 = jsnum::max(self.y1, r.y + r.height);
    }

    /// The square around the disc of radius `r` about `c`.
    fn disc(&mut self, c: Point, r: f64) {
        self.add(Rect {
            x: c.x - r,
            y: c.y - r,
            width: 2.0 * r,
            height: 2.0 * r,
        });
    }

    fn rect(&self) -> Rect {
        Rect {
            x: self.x0,
            y: self.y0,
            width: self.x1 - self.x0,
            height: self.y1 - self.y0,
        }
    }
}

/// Lays out a radar chart in px.
pub fn layout_radar(
    model: &RadarModel,
    config: &RadarOptions,
    theme: &Theme,
    measurer: &dyn Measurer,
) -> RadarLayout {
    let family = theme.value("fontFamily");
    let font = |size: f64| Font {
        family: family.clone(),
        size,
        weight: NORMAL_WEIGHT,
    };
    let fonts = Fonts {
        axis: font(theme.number("radarAxisLabelFontSize")),
        legend: font(theme.number("radarLegendFontSize")),
        title: font(theme.number("fontSize")),
    };
    let strokes = Strokes {
        axis: theme.number("radarAxisStrokeWidth"),
        curve: theme.number("radarCurveStrokeWidth"),
        graticule: theme.number("radarGraticuleStrokeWidth"),
    };
    // Every label through core's label handler (#1368, #1394), which also warns about markdown
    // that is drawn as written. A label the parser marked as a markdown string holds its
    // backticks, without its quotes; the text between them is the markdown.
    let measure = |text: &str, f: &Font, markdown: bool| {
        let written = if markdown {
            &text[1..text.len() - 1]
        } else {
            text
        };
        let source = theme.read_label(written, markdown);
        layout_label_with(
            &source.text,
            f,
            f64::INFINITY,
            measurer,
            LabelOptions {
                inline: Some(theme.inline()),
                markup: source.markup,
                ..LabelOptions::default()
            },
        )
    };
    // Measure first: axis labels, legend rows, the title.
    let axis_text: Vec<LabelBox> = model
        .axes
        .iter()
        .map(|a| measure(&a.label, &fonts.axis, a.markdown))
        .collect();
    let legend_text: Vec<LabelBox> = if model.options.show_legend {
        model
            .curves
            .iter()
            .map(|c| measure(&c.label, &fonts.legend, c.markdown))
            .collect()
    } else {
        Vec::new()
    };
    let title_text = model
        .title
        .as_deref()
        .map(|t| measure(t, &fonts.title, false));

    let n = model.axes.len();
    let center = Point {
        x: config.margin_left + config.width / 2.0,
        y: config.margin_top + config.height / 2.0,
    };
    let radius = jsnum::min(config.width, config.height) / 2.0;
    let angle = |i: usize| (2.0 * PI * i as f64) / n as f64 - PI / 2.0;
    let toward = |a: f64, r: f64| Point {
        x: center.x + r * jsmath::cos(a),
        y: center.y + r * jsmath::sin(a),
    };
    let graticule = model.options.graticule;
    let ticks = {
        let t = model.options.ticks;
        if t.is_finite() && t > 0.0 { t } else { 0.0 }
    };
    let mut rings = Vec::new();
    if !(graticule == Graticule::Polygon && n == 0) {
        // `ticks` is at most 32.
        let count = ticks.ceil() as usize;
        for k in 1..=count {
            let r = (radius * k as f64) / ticks;
            let points = match graticule {
                Graticule::Circle => Vec::new(),
                Graticule::Polygon => (0..n).map(|i| toward(angle(i), r)).collect(),
            };
            rings.push(Ring { radius: r, points });
        }
    }
    let axis_length = radius * config.axis_scale_factor;
    let label_radius = radius * config.axis_label_factor + LABEL_PAD;
    let spokes: Vec<Spoke> = model
        .axes
        .iter()
        .zip(axis_text)
        .enumerate()
        .map(|(i, (axis, text))| {
            let a = angle(i);
            let anchor = side(jsmath::cos(a), Anchor::Start, Anchor::End, Anchor::Middle);
            let baseline = side(
                jsmath::sin(a),
                Baseline::Hanging,
                Baseline::Auto,
                Baseline::Central,
            );
            Spoke {
                ast: axis.ast.clone(),
                end: toward(a, axis_length),
                label: place_at(text, toward(a, label_radius), anchor, baseline),
            }
        })
        .collect();

    let min = model.options.min;
    let max = model
        .options
        .max
        .unwrap_or_else(|| largest_entry(&model.curves));
    let curves: Vec<CurveLayout> = model
        .curves
        .iter()
        .enumerate()
        .filter(|(_, c)| n > 0 && c.entries.len() == n)
        .map(|(index, c)| {
            let points: Vec<Point> = c
                .entries
                .iter()
                .enumerate()
                .map(|(i, e)| toward(angle(i), relative_radius(e.value, min, max, radius)))
                .collect();
            let segments = match graticule {
                Graticule::Circle => closed_round_curve(&points, config.curve_tension),
                Graticule::Polygon => Vec::new(),
            };
            CurveLayout {
                ast: c.ast.clone(),
                slot: index % SLOTS,
                points,
                segments,
            }
        })
        .collect();

    let size = theme.number("radarLegendBoxSize");
    let x = center.x + LEGEND_FACTOR * (config.width / 2.0 + config.margin_right);
    let mut y = center.y - LEGEND_FACTOR * (config.height / 2.0 + config.margin_top);
    let legend: Vec<LegendRow> = legend_text
        .into_iter()
        .enumerate()
        .map(|(index, text)| {
            let extra = extra_lines(&text);
            let row = LegendRow {
                ast: model.curves[index].ast.clone(),
                slot: index % SLOTS,
                swatch: Rect {
                    x,
                    y,
                    width: size,
                    height: size,
                },
                label: Placed {
                    rect: Rect {
                        x: x + size + LEGEND_TEXT_GAP,
                        y,
                        width: text.width,
                        height: text.height,
                    },
                    text,
                },
            };
            y += LEGEND_ROW + extra;
            row
        })
        .collect();
    let title = title_text.map(|t| title_of(t, center, &spokes));

    let mut b = Bounds {
        x0: f64::INFINITY,
        y0: f64::INFINITY,
        x1: f64::NEG_INFINITY,
        y1: f64::NEG_INFINITY,
    };
    b.add(Rect {
        x: 0.0,
        y: 0.0,
        width: config.width + config.margin_left + config.margin_right,
        height: config.height + config.margin_top + config.margin_bottom,
    });
    let ring_stroke = strokes.graticule / 2.0;
    for ring in &rings {
        if ring.points.is_empty() {
            b.disc(center, ring.radius + ring_stroke);
        } else {
            for &corner in &ring.points {
                b.disc(corner, ring_stroke);
            }
        }
    }
    for spoke in &spokes {
        b.disc(center, strokes.axis / 2.0);
        b.disc(spoke.end, strokes.axis / 2.0);
        b.add(spoke.label.rect);
    }
    for curve in &curves {
        for &p in &curve.points {
            b.disc(p, strokes.curve / 2.0);
        }
        for s in &curve.segments {
            b.disc(s.c1, strokes.curve / 2.0);
            b.disc(s.c2, strokes.curve / 2.0);
        }
    }
    for row in &legend {
        b.add(row.swatch);
        b.add(row.label.rect);
    }
    if let Some(t) = &title {
        b.add(t.rect);
    }
    RadarLayout {
        center,
        radius,
        graticule,
        rings,
        spokes,
        curves,
        legend,
        title,
        strokes,
        fonts,
        bounds: b.rect(),
    }
}
