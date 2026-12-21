// Ported from @mermaid-js/diagram-quadrant 13.0.0, `src/layout/layout.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Quadrant layout: v12's `QuadrantBuilder` placement of the square, its quadrants, borders,
//! axis labels, points and title over the resolved `quadrantChart` options.

use std::collections::HashMap;

use naiad_core::jsnum;
use naiad_core::{Diagnostic, Range};

use crate::config::Resolved;
use crate::model::{Axis, QuadrantModel, Text};

/// Fraction of its allocated span an axis or quadrant label may fill before wrapping (D809).
const WRAP_RATIO: f64 = 0.9;
/// A text anchor: where a label is drawn and how.
#[derive(Debug, Clone, PartialEq)]
pub struct Anchor {
    /// The label.
    pub label: Text,
    /// Anchor x.
    pub x: f64,
    /// Anchor y.
    pub y: f64,
    /// Font size in px.
    pub font_size: f64,
    /// `text-anchor`: `start` (else `middle`).
    pub start: bool,
    /// `dominant-baseline`: `hanging` (else `middle`).
    pub hanging: bool,
    /// Rotation in degrees.
    pub rotation: f64,
    /// The width it wraps at (D809); none for no wrapping.
    pub wrap_width: Option<f64>,
}

/// One quadrant.
#[derive(Debug, Clone, PartialEq)]
pub struct QuadrantBox {
    /// 1 to 4.
    pub quadrant: usize,
    /// `q:<n>` when labelled.
    pub ast: Option<String>,
    /// Left.
    pub x: f64,
    /// Top.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
    /// Its label.
    pub text: Anchor,
}

/// A border line.
#[derive(Debug, Clone, PartialEq)]
pub struct Border {
    /// An outer line (else an inner one).
    pub external: bool,
    /// Start x.
    pub x1: f64,
    /// Start y.
    pub y1: f64,
    /// End x.
    pub x2: f64,
    /// End y.
    pub y2: f64,
    /// Stroke width.
    pub stroke_width: f64,
}

/// An axis label.
#[derive(Debug, Clone, PartialEq)]
pub struct AxisLabel {
    /// The x axis (else y).
    pub x_axis: bool,
    /// The end label (else the start).
    pub end: bool,
    /// Above or left of the square (`top`, `left`).
    pub before: bool,
    /// `ax:x`, `ax:x/end`, …
    pub ast: String,
    /// The label.
    pub text: Anchor,
}

/// A drawn point.
#[derive(Debug, Clone, PartialEq)]
pub struct PointMark {
    /// `pt:<name>`.
    pub ast: String,
    /// Its label, trimmed (the `data-id`).
    pub name: String,
    /// Centre x.
    pub cx: f64,
    /// Centre y.
    pub cy: f64,
    /// Radius.
    pub radius: f64,
    /// Fill, as written (`#` added).
    pub fill: Option<String>,
    /// Stroke, as written (`#` added).
    pub stroke: Option<String>,
    /// Stroke width.
    pub stroke_width: f64,
    /// Its label.
    pub text: Anchor,
}

/// A laid-out quadrant chart.
#[derive(Debug, Clone, PartialEq)]
pub struct QuadrantLayout {
    /// `chartWidth`.
    pub width: f64,
    /// `chartHeight`.
    pub height: f64,
    /// Quadrants 1 to 4.
    pub quadrants: Vec<QuadrantBox>,
    /// The four outer lines, then the two inner ones.
    pub borders: Vec<Border>,
    /// x start and end, then y.
    pub axis_labels: Vec<AxisLabel>,
    /// The points drawn, in source order.
    pub points: Vec<PointMark>,
    /// The title.
    pub title: Option<(Option<String>, Anchor)>,
}

struct Square {
    left: f64,
    top: f64,
    width: f64,
    height: f64,
    title_space: f64,
}

fn square(c: &Resolved, x_bottom: bool, show_x: bool, show_y: bool, show_title: bool) -> Square {
    let x_space = if show_x {
        c.x_axis_label_padding * 2.0 + c.x_axis_label_font_size
    } else {
        0.0
    };
    let y_space = if show_y {
        c.y_axis_label_padding * 2.0 + c.y_axis_label_font_size
    } else {
        0.0
    };
    let x_top = if x_bottom { 0.0 } else { x_space };
    let x_bottom_space = if x_bottom { x_space } else { 0.0 };
    let y_left = if c.y_axis_right { 0.0 } else { y_space };
    let y_right = if c.y_axis_right { y_space } else { 0.0 };
    let title_space = if show_title {
        c.title_font_size + c.title_padding * 2.0
    } else {
        0.0
    };
    Square {
        left: c.quadrant_padding + y_left,
        top: c.quadrant_padding + x_top + title_space,
        width: (c.chart_width - c.quadrant_padding * 2.0 - y_left - y_right).max(0.0),
        height: (c.chart_height - c.quadrant_padding * 2.0 - x_top - x_bottom_space - title_space)
            .max(0.0),
        title_space,
    }
}

fn shown(t: Option<&Text>) -> bool {
    t.is_some_and(|t| !t.text.is_empty())
}

fn axis_text(a: Option<&Axis>, end: bool) -> Option<&Text> {
    a.and_then(|a| {
        if end {
            a.end.as_ref()
        } else {
            a.start.as_ref()
        }
    })
}

/// A lexed coordinate as v12's d3 scale read it (`+text`), or NaN when not in [0, 1].
fn coordinate(text: &str) -> f64 {
    let v = if text
        .trim_matches(naiad_core::preprocess::is_space)
        .is_empty()
    {
        f64::NAN
    } else {
        jsnum::parse_number(text)
    };
    if (0.0..=1.0).contains(&v) {
        v
    } else {
        f64::NAN
    }
}

/// d3's `scaleLinear().domain([0, 1]).range([a, b])`.
fn scale(a: f64, b: f64, t: f64) -> f64 {
    a * (1.0 - t) + b * t
}

/// A colour as written, with the `#` v12 let authors leave out.
fn hex(c: &str) -> String {
    if c.starts_with('#') {
        c.to_owned()
    } else {
        format!("#{c}")
    }
}

/// Lays out `model` with the resolved options `c`. `warnings` gets one
/// `QUADRANT_POINT_INVALID` per point left out.
pub fn layout_quadrant(
    model: &QuadrantModel,
    c: &Resolved,
    warnings: &mut Vec<Diagnostic>,
) -> QuadrantLayout {
    let has_points = !model.points.is_empty();
    let (xa, ya) = (model.x_axis.as_ref(), model.y_axis.as_ref());
    let show_x = shown(axis_text(xa, false)) || shown(axis_text(xa, true));
    let show_y = shown(axis_text(ya, false)) || shown(axis_text(ya, true));
    let title = model.title.clone().unwrap_or_default();
    let show_title = !title.is_empty();
    let x_bottom = has_points || c.x_axis_bottom;
    let s = square(c, x_bottom, show_x, show_y, show_title);

    // Quadrants: q1 top right, q2 top left, q3 bottom left, q4 bottom right.
    let (half_w, half_h) = (s.width / 2.0, s.height / 2.0);
    let corners = [
        (s.left + half_w, s.top),
        (s.left, s.top),
        (s.left, s.top + half_h),
        (s.left + half_w, s.top + half_h),
    ];
    let quadrants = corners
        .iter()
        .enumerate()
        .map(|(i, &(x, y))| {
            let label = model.quadrants[i].as_ref();
            QuadrantBox {
                quadrant: i + 1,
                ast: label.map(|l| l.ast.clone()),
                x,
                y,
                width: half_w,
                height: half_h,
                text: Anchor {
                    label: label.map(|l| l.label.clone()).unwrap_or_default(),
                    x: x + half_w / 2.0,
                    y: if has_points {
                        y + c.quadrant_text_top_padding
                    } else {
                        y + half_h / 2.0
                    },
                    font_size: c.quadrant_label_font_size,
                    start: false,
                    hanging: has_points,
                    rotation: 0.0,
                    wrap_width: Some(half_w * WRAP_RATIO),
                },
            }
        })
        .collect();

    // Borders: the outer lines meet at the corners by overhanging half their stroke.
    let half = c.quadrant_external_border_stroke_width / 2.0;
    let right = s.left + s.width;
    let bottom = s.top + s.height;
    let mid_x = s.left + s.width / 2.0;
    let mid_y = s.top + s.height / 2.0;
    let line = |external: bool, x1, y1, x2, y2| Border {
        external,
        x1,
        y1,
        x2,
        y2,
        stroke_width: if external {
            c.quadrant_external_border_stroke_width
        } else {
            c.quadrant_internal_border_stroke_width
        },
    };
    let borders = vec![
        line(true, s.left - half, s.top, right + half, s.top),
        line(true, right, s.top + half, right, bottom - half),
        line(true, s.left - half, bottom, right + half, bottom),
        line(true, s.left, s.top + half, s.left, bottom - half),
        line(false, mid_x, s.top + half, mid_x, bottom - half),
        line(false, s.left + half, mid_y, right - half, mid_y),
    ];

    // Axis labels: with an end label both are centred in their halves; a lone start label is
    // start-anchored at the square's edge.
    let mut axis_labels = Vec::new();
    if let Some(x) = xa {
        let middle = shown(x.end.as_ref());
        let y = if x_bottom {
            c.x_axis_label_padding + s.top + s.height + c.quadrant_padding
        } else {
            c.x_axis_label_padding + s.title_space
        };
        for (end, from) in [(false, s.left), (true, s.left + half_w)] {
            let Some(t) = axis_text(xa, end).filter(|t| !t.text.is_empty()) else {
                continue;
            };
            axis_labels.push(AxisLabel {
                x_axis: true,
                end,
                before: !x_bottom,
                ast: if end {
                    format!("{}/end", x.ast)
                } else {
                    x.ast.clone()
                },
                text: Anchor {
                    label: t.clone(),
                    x: from + if middle { half_w / 2.0 } else { 0.0 },
                    y,
                    font_size: c.x_axis_label_font_size,
                    start: !middle,
                    hanging: true,
                    rotation: 0.0,
                    wrap_width: Some(if middle { half_w } else { s.width } * WRAP_RATIO),
                },
            });
        }
    }
    if let Some(yv) = ya {
        let middle = shown(yv.end.as_ref());
        let x_at = if c.y_axis_right {
            c.y_axis_label_padding + s.left + s.width + c.quadrant_padding
        } else {
            c.y_axis_label_padding
        };
        for (end, from) in [(false, s.top + s.height), (true, s.top + half_h)] {
            let Some(t) = axis_text(ya, end).filter(|t| !t.text.is_empty()) else {
                continue;
            };
            axis_labels.push(AxisLabel {
                x_axis: false,
                end,
                before: !c.y_axis_right,
                ast: if end {
                    format!("{}/end", yv.ast)
                } else {
                    yv.ast.clone()
                },
                text: Anchor {
                    label: t.clone(),
                    x: x_at,
                    y: from - if middle { half_h / 2.0 } else { 0.0 },
                    font_size: c.y_axis_label_font_size,
                    start: !middle,
                    hanging: true,
                    rotation: -90.0,
                    wrap_width: Some(if middle { half_h } else { s.height } * WRAP_RATIO),
                },
            });
        }
    }

    // Points; one whose coordinates are not in [0, 1] is left out.
    let classes: HashMap<&str, _> = model
        .classes
        .iter()
        .map(|(n, d)| (n.as_str(), &d.styles))
        .collect();
    let mut points = Vec::new();
    for p in &model.points {
        let (tx, ty) = (coordinate(&p.x), coordinate(&p.y));
        if tx.is_nan() || ty.is_nan() {
            warnings.push(Diagnostic::warning(
                "QUADRANT_POINT_INVALID",
                format!(
                    "Left out point \"{}\": its coordinates [{}, {}] are not numbers from 0 to 1",
                    p.label.text, p.x, p.y
                ),
                Range::default(),
            ));
            continue;
        }
        let style = p
            .class_name
            .as_deref()
            .and_then(|n| classes.get(n))
            .map_or_else(|| p.styles.clone(), |cls| cls.merged(&p.styles));
        let cx = scale(s.left, s.left + s.width, tx);
        let cy = scale(s.top + s.height, s.top, ty);
        points.push(PointMark {
            ast: p.ast.clone(),
            name: p.label.text.clone(),
            cx,
            cy,
            radius: style.radius.unwrap_or(c.point_radius),
            fill: style.color.as_deref().map(hex),
            stroke: style.stroke_color.as_deref().map(hex),
            stroke_width: style.stroke_width.unwrap_or(0.0),
            text: Anchor {
                label: p.label.clone(),
                x: cx,
                y: cy + c.point_text_padding,
                font_size: c.point_label_font_size,
                start: false,
                hanging: true,
                rotation: 0.0,
                wrap_width: None,
            },
        });
    }

    let title = show_title.then(|| {
        (
            model.title_ast.clone(),
            Anchor {
                label: Text {
                    text: title,
                    markdown: false,
                    trailing_arrow: false,
                },
                x: c.chart_width / 2.0,
                y: c.title_padding,
                font_size: c.title_font_size,
                start: false,
                hanging: true,
                rotation: 0.0,
                wrap_width: None,
            },
        )
    });

    QuadrantLayout {
        width: c.chart_width,
        height: c.chart_height,
        quadrants,
        borders,
        axis_labels,
        points,
        title,
    }
}
