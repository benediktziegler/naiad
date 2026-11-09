// Ported from mermaid 12.3.0, `src/diagrams/radar/renderer.ts` (`draw`, `drawFrame`,
// `drawGraticule`, `drawAxes`, `drawCurves`, `relativeRadius`, `closedRoundCurve`,
// `drawLegend`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Lays out a radar chart. Every position is relative to the chart's centre, as v12 draws it
//! inside a translated group; numbers are computed in v12's order so they match it.

use std::f64::consts::PI;
use std::fmt::Write as _;

use naiad_core::jsnum::{max as js_max, min as js_min};

use crate::config::RadarConfig;
use crate::model::{Graticule, RadarModel};

/// A ring of the graticule.
#[derive(Debug, Clone, PartialEq)]
pub enum Ring {
    /// A circle of this radius.
    Circle(f64),
    /// A polygon through these points (none without axes).
    Polygon(Vec<(f64, f64)>),
}

/// An axis line and its label.
#[derive(Debug, Clone, PartialEq)]
pub struct AxisDraw {
    /// The line's outer end.
    pub end: (f64, f64),
    /// The label's anchor point.
    pub label_at: (f64, f64),
    /// `text-anchor`: `start`, `middle` or `end`.
    pub anchor: &'static str,
    /// `dominant-baseline`: `hanging`, `auto` or `central`.
    pub baseline: &'static str,
    /// The label.
    pub label: String,
}

/// A curve's outline, through one point per axis.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    /// A closed round path ([`round_path`]), with the circle graticule.
    Path(Vec<(f64, f64)>),
    /// A polygon, with the polygon graticule.
    Polygon(Vec<(f64, f64)>),
}

/// A drawn curve.
#[derive(Debug, Clone, PartialEq)]
pub struct CurveDraw {
    /// The curve's index (its colour).
    pub index: usize,
    /// Its outline.
    pub shape: Shape,
}

/// A legend entry.
#[derive(Debug, Clone, PartialEq)]
pub struct LegendItem {
    /// The curve's index (its colour).
    pub index: usize,
    /// The entry's top left corner.
    pub at: (f64, f64),
    /// The curve's label.
    pub label: String,
}

/// A laid-out radar chart.
#[derive(Debug, Clone, PartialEq)]
pub struct RadarLayout {
    /// The drawing's width, margins included.
    pub width: f64,
    /// Its height, margins included.
    pub height: f64,
    /// The chart's centre in the drawing.
    pub center: (f64, f64),
    /// The graticule's rings, inside out.
    pub rings: Vec<Ring>,
    /// The axes.
    pub axes: Vec<AxisDraw>,
    /// The curves that have one value per axis (v12 skips the others) and finite points.
    pub curves: Vec<CurveDraw>,
    /// The legend, empty when `showLegend` is off.
    pub legend: Vec<LegendItem>,
    /// The title's anchor point.
    pub title_at: (f64, f64),
}

/// `relativeRadius`.
fn relative_radius(value: f64, min: f64, max: f64, radius: f64) -> f64 {
    let clipped = js_min(js_max(value, min), max);
    radius * (clipped - min) / (max - min)
}

/// `closedRoundCurve`: the `d` of a closed cubic path through the points, with numbers
/// written by `fmt` (v12 writes them as JavaScript does).
pub fn round_path(points: &[(f64, f64)], tension: f64, fmt: &dyn Fn(f64) -> String) -> String {
    let Some(first) = points.first() else {
        return String::new();
    };
    let n = points.len();
    let js = fmt;
    let mut d = format!("M{},{}", js(first.0), js(first.1));
    for i in 0..n {
        let p0 = points[(i + n - 1) % n];
        let p1 = points[i];
        let p2 = points[(i + 1) % n];
        let p3 = points[(i + 2) % n];
        let cp1 = (
            p1.0 + (p2.0 - p0.0) * tension,
            p1.1 + (p2.1 - p0.1) * tension,
        );
        let cp2 = (
            p2.0 - (p3.0 - p1.0) * tension,
            p2.1 - (p3.1 - p1.1) * tension,
        );
        let _ = write!(
            d,
            " C{},{} {},{} {},{}",
            js(cp1.0),
            js(cp1.1),
            js(cp2.0),
            js(cp2.1),
            js(p2.0),
            js(p2.1)
        );
    }
    d.push_str(" Z");
    d
}

/// A polygon's `points`, `x,y` pairs separated by spaces, with numbers written by `fmt`.
pub fn point_list(p: &[(f64, f64)], fmt: &dyn Fn(f64) -> String) -> String {
    p.iter()
        .map(|(x, y)| format!("{},{}", fmt(*x), fmt(*y)))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Lays out the chart as v12's renderer draws it.
pub fn layout_radar(model: &RadarModel, config: &RadarConfig) -> RadarLayout {
    let width = config.width + config.margin_left + config.margin_right;
    let height = config.height + config.margin_top + config.margin_bottom;
    let center = (
        config.margin_left + config.width / 2.0,
        config.margin_top + config.height / 2.0,
    );
    let o = &model.options;
    let n = model.axes.len() as f64;
    let radius = config.width.min(config.height) / 2.0;
    // The axes' directions (drawGraticule and drawAxes compute the same angles).
    let unit: Vec<(f64, f64)> = (0..model.axes.len())
        .map(|i| {
            let angle = 2.0 * i as f64 * PI / n - PI / 2.0;
            (angle.cos(), angle.sin())
        })
        .collect();

    // drawGraticule: rings for i = 0, 1, … while i < ticks.
    let mut rings = Vec::new();
    let mut i = 0.0;
    while i < o.ticks {
        let r = radius * (i + 1.0) / o.ticks;
        rings.push(match o.graticule {
            Graticule::Circle => Ring::Circle(r),
            Graticule::Polygon => {
                Ring::Polygon(unit.iter().map(|&(cos, sin)| (r * cos, r * sin)).collect())
            }
        });
        i += 1.0;
    }

    // drawAxes.
    let axes = model
        .axes
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let (cos, sin) = unit[i];
            let pad = 4.0;
            AxisDraw {
                end: (
                    radius * config.axis_scale_factor * cos,
                    radius * config.axis_scale_factor * sin,
                ),
                label_at: (
                    radius * config.axis_label_factor * cos + pad * cos,
                    radius * config.axis_label_factor * sin + pad * sin,
                ),
                anchor: if cos > 0.01 {
                    "start"
                } else if cos < -0.01 {
                    "end"
                } else {
                    "middle"
                },
                baseline: if sin > 0.01 {
                    "hanging"
                } else if sin < -0.01 {
                    "auto"
                } else {
                    "central"
                },
                label: a.label.clone(),
            }
        })
        .collect();

    // drawCurves: the largest value of all curves is the rim unless `max` is set. A curve
    // whose points are not finite (its `min` is its `max`) draws nothing in v12 (`NaN` in the
    // path), so naiad leaves it out.
    let max = o.max.unwrap_or_else(|| {
        model.curves.iter().fold(f64::NEG_INFINITY, |m, c| {
            js_max(
                m,
                c.entries
                    .iter()
                    .fold(f64::NEG_INFINITY, |a, &b| js_max(a, b)),
            )
        })
    });
    let curves = model
        .curves
        .iter()
        .enumerate()
        .filter(|(_, c)| c.entries.len() == model.axes.len())
        .filter_map(|(index, c)| {
            let p: Vec<(f64, f64)> = c
                .entries
                .iter()
                .enumerate()
                .map(|(i, &v)| {
                    let angle = 2.0 * PI * i as f64 / n - PI / 2.0;
                    let r = relative_radius(v, o.min, max, radius);
                    (r * angle.cos(), r * angle.sin())
                })
                .collect();
            if p.iter().any(|(x, y)| !x.is_finite() || !y.is_finite()) {
                return None;
            }
            Some(CurveDraw {
                index,
                shape: match o.graticule {
                    Graticule::Circle => Shape::Path(p),
                    Graticule::Polygon => Shape::Polygon(p),
                },
            })
        })
        .collect();

    // drawLegend.
    let legend = if o.show_legend {
        let x = (config.width / 2.0 + config.margin_right) * 3.0 / 4.0;
        let y = -(config.height / 2.0 + config.margin_top) * 3.0 / 4.0;
        model
            .curves
            .iter()
            .enumerate()
            .map(|(index, c)| LegendItem {
                index,
                at: (x, y + index as f64 * 20.0),
                label: c.label.clone(),
            })
            .collect()
    } else {
        Vec::new()
    };

    RadarLayout {
        width,
        height,
        center,
        rings,
        axes,
        curves,
        legend,
        title_at: (0.0, -config.height / 2.0 - config.margin_top),
    }
}
