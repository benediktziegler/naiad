// Ported from @mermaid-js/diagram-pie 13.0.0-beta.5, `src/layout/layout.ts` and
// `src/layout/metrics.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The pie layout: v12's fixed 450 px canvas, the slices, the percentages, the legend and the
//! title, all in px.
//!

use naiad_core::jsnum;
use naiad_core::text::{Font, LabelBox, LabelOptions, Measurer, layout_label_with};
use naiad_core::theme::Theme;

use crate::arc::{Angles, centroid, pie_angles};
use crate::model::{LegendPosition, PieConfig, PieModel, pie_sum};

/// v12's `pieRenderer.ts` constants.
pub(crate) mod m {
    pub const HEIGHT: f64 = 450.0;
    pub const WIDTH: f64 = HEIGHT;
    pub const MARGIN: f64 = 40.0;
    pub const RADIUS: f64 = HEIGHT / 2.0 - MARGIN;
    pub const SWATCH: f64 = 18.0;
    const LEGEND_SPACING: f64 = 4.0;
    pub const ROW: f64 = SWATCH + LEGEND_SPACING;
    pub const LEGEND_TEXT_X: f64 = SWATCH + LEGEND_SPACING;
    pub const LEGEND_TEXT_Y: f64 = SWATCH - LEGEND_SPACING;
    pub const RIGHT_LEGEND_X: f64 = 12.0 * SWATCH;
    pub const TITLE_Y: f64 = (HEIGHT - 50.0) / 2.0;
    pub const HIGHLIGHT_SCALE: f64 = 1.05;
    pub const NORMAL_WEIGHT: u16 = 400;
    pub const MAX_DONUT_HOLE: f64 = 0.9;
    pub const COLOURS: usize = 12;
    pub const PERCENT: f64 = 100.0;
    pub const MIN_PERCENT: f64 = 1.0;
}

/// A rectangle.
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

/// A label placed with its first baseline at a given point.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    /// Its box.
    pub rect: Rect,
    /// The laid-out text.
    pub text: LabelBox,
}

impl Placed {
    fn new(text: LabelBox, x: f64, baseline: f64) -> Self {
        Self {
            rect: Rect {
                x,
                y: baseline - text.baseline,
                width: text.width,
                height: text.height,
            },
            text,
        }
    }

    /// The box's centre.
    pub fn centre(&self) -> (f64, f64) {
        (
            self.rect.x + self.rect.width / 2.0,
            self.rect.y + self.rect.height / 2.0,
        )
    }
}

/// A drawn slice.
#[derive(Debug, Clone, PartialEq)]
pub struct SliceLayout {
    /// The section's index in the model.
    pub index: usize,
    /// The section's AST id.
    pub ast: String,
    /// Angles.
    pub angles: Angles,
    /// Colour slot, 0..12.
    pub colour: usize,
    /// The percentage label.
    pub percent: Placed,
    /// Drawn enlarged and opaque.
    pub highlighted: bool,
}

/// A legend row.
#[derive(Debug, Clone, PartialEq)]
pub struct LegendRow {
    /// The section's AST id.
    pub ast: String,
    /// Colour slot, 0..12.
    pub colour: usize,
    /// The swatch.
    pub swatch: Rect,
    /// The label.
    pub label: Placed,
}

/// The fonts the chart is measured and drawn in.
#[derive(Debug, Clone, PartialEq)]
pub struct Fonts {
    /// The title.
    pub title: Font,
    /// The percentages.
    pub section: Font,
    /// The legend.
    pub legend: Font,
}

/// A laid-out pie chart.
#[derive(Debug, Clone, PartialEq)]
pub struct PieLayout {
    /// The pie's centre.
    pub center: (f64, f64),
    /// The pie's radius.
    pub radius: f64,
    /// The donut hole's radius, or 0.
    pub inner_radius: f64,
    /// The outer circle's radius.
    pub outer_radius: f64,
    /// The outer circle's stroke width.
    pub outer_stroke_width: f64,
    /// The slices' stroke width.
    pub stroke_width: f64,
    /// Slices of 1% or more.
    pub slices: Vec<SliceLayout>,
    /// One row per section.
    pub legend: Vec<LegendRow>,
    /// The title.
    pub title: Option<Placed>,
    /// `highlightSlice: hover`.
    pub hover: bool,
    /// Fonts.
    pub fonts: Fonts,
    /// The union of what is drawn, widened to v12's canvas.
    pub bounds: Rect,
}

struct Options {
    text_position: f64,
    donut: f64,
    position: LegendPosition,
    highlight: String,
    hover: bool,
}

fn options_of(c: &PieConfig) -> Options {
    let hover = c.highlight_slice == "hover";
    Options {
        text_position: if c.text_position.is_finite() {
            c.text_position
        } else {
            0.75
        },
        donut: if c.donut_hole > 0.0 && c.donut_hole <= m::MAX_DONUT_HOLE {
            c.donut_hole
        } else {
            0.0
        },
        position: c.legend_position,
        highlight: c.highlight_slice.clone(),
        hover,
    }
}

/// How much taller than one line a label is.
fn extra_lines(t: &LabelBox) -> f64 {
    (t.height - t.line_height).max(0.0)
}

/// Lays out a pie chart in px.
pub fn layout(
    model: &PieModel,
    config: &PieConfig,
    theme: &Theme,
    measurer: &dyn Measurer,
) -> PieLayout {
    let family = theme.value("fontFamily");
    let font = |size: f64| Font {
        family: family.clone(),
        size,
        weight: m::NORMAL_WEIGHT,
    };
    let fonts = Fonts {
        title: font(theme.number("pieTitleTextSize")),
        section: font(theme.number("pieSectionTextSize")),
        legend: font(theme.number("pieLegendTextSize")),
    };
    // Title and legend go through core's label handler and label layout (D225, #1368),
    // unwrapped as v12 drew them; the handler also warns about markdown drawn as written. A
    // slice the parser marked as a markdown string holds its backticks, without its quotes.
    // `suffix` is plain text.
    let measure = |text: &str, f: &Font, suffix: &str, markdown: bool| {
        let written = if markdown {
            text.get(1..text.len().saturating_sub(1)).unwrap_or("")
        } else {
            text
        };
        let source = theme.read_label(written, markdown);
        layout_label_with(
            &(source.text + suffix),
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
    let outer_stroke_width = theme.number("pieOuterStrokeWidth");
    let stroke_width = theme.number("pieStrokeWidth");
    let o = options_of(config);

    let sections = &model.sections;
    let legend_text: Vec<LabelBox> = sections
        .iter()
        .map(|s| {
            let suffix = if model.show_data {
                format!(" [{}]", jsnum::to_string(s.value))
            } else {
                String::new()
            };
            measure(&s.label, &fonts.legend, &suffix, s.markdown)
        })
        .collect();
    let longest = legend_text.iter().map(|t| t.width).fold(0.0, f64::max);
    let title = model
        .title
        .as_deref()
        .map(|t| measure(t, &fonts.title, "", false));
    let pitches: Vec<f64> = legend_text
        .iter()
        .map(|t| m::ROW + extra_lines(t))
        .collect();
    let total: f64 = pitches.iter().sum();
    let middle = m::WIDTH / 2.0;
    let place = legend_place(o.position, total, longest);
    let center = (middle + place.shift.0, m::HEIGHT / 2.0 + place.shift.1);

    let values: Vec<f64> = sections.iter().map(|s| s.value).collect();
    let (unit, sum) = pie_sum(&values);
    let share = |v: f64| (v / unit / sum) * m::PERCENT;
    let shown: Vec<usize> = (0..sections.len())
        .filter(|i| share(sections[*i].value) >= m::MIN_PERCENT)
        .collect();
    let angles = pie_angles(
        &shown
            .iter()
            .map(|i| sections[*i].value / unit)
            .collect::<Vec<_>>(),
    );
    let text_radius = m::RADIUS * o.text_position;
    let slices: Vec<SliceLayout> = shown
        .iter()
        .zip(&angles)
        .map(|(&index, &a)| {
            let s = &sections[index];
            let (cx, cy) = centroid(a, text_radius, text_radius);
            let anchor = (center.0 + cx, center.1 + cy);
            let text = measure(
                &format!("{}%", jsnum::to_fixed0(share(s.value))),
                &fonts.section,
                "",
                false,
            );
            let x = anchor.0 - text.width / 2.0;
            SliceLayout {
                index,
                ast: s.ast_id.clone(),
                angles: a,
                colour: index % m::COLOURS,
                percent: Placed::new(text, x, anchor.1),
                highlighted: !o.hover && !o.highlight.is_empty() && s.label == o.highlight,
            }
        })
        .collect();

    let mut row_top = m::HEIGHT / 2.0 + place.row_y;
    let legend: Vec<LegendRow> = sections
        .iter()
        .zip(legend_text)
        .enumerate()
        .map(|(index, (s, text))| {
            let x = middle + place.row_x;
            let y = row_top;
            row_top += pitches[index];
            LegendRow {
                ast: s.ast_id.clone(),
                colour: index % m::COLOURS,
                swatch: Rect {
                    x,
                    y,
                    width: m::SWATCH,
                    height: m::SWATCH,
                },
                label: Placed::new(text, x + m::LEGEND_TEXT_X, y + m::LEGEND_TEXT_Y),
            }
        })
        .collect();

    let title_width = title.as_ref().map_or(0.0, |t| t.width);
    let title = title.map(|t| {
        let baseline = m::HEIGHT / 2.0 - m::TITLE_Y - extra_lines(&t);
        let x = middle - t.width / 2.0;
        Placed::new(t, x, baseline)
    });
    let outer_radius = m::RADIUS + outer_stroke_width / 2.0;

    let mut b = Bounds::default();
    b.add(Rect {
        x: 0.0,
        y: 0.0,
        width: place.chart_width,
        height: place.chart_height,
    });
    b.add(Rect {
        x: middle - title_width / 2.0,
        y: 0.0,
        width: title_width,
        height: 0.0,
    });
    b.circle(center, outer_radius + outer_stroke_width / 2.0);
    b.circle(center, m::RADIUS + stroke_width / 2.0);
    if slices.iter().any(|s| s.highlighted) {
        b.circle(
            center,
            (m::RADIUS + stroke_width / 2.0) * m::HIGHLIGHT_SCALE,
        );
    }
    for s in &slices {
        b.add(s.percent.rect);
    }
    for r in &legend {
        b.add(r.swatch);
        b.add(r.label.rect);
    }
    if let Some(t) = &title {
        b.add(t.rect);
    }

    PieLayout {
        center,
        radius: m::RADIUS,
        inner_radius: o.donut * m::RADIUS,
        outer_radius,
        outer_stroke_width,
        stroke_width,
        slices,
        legend,
        title,
        hover: o.hover,
        fonts,
        bounds: b.rect(),
    }
}

struct Place {
    row_x: f64,
    row_y: f64,
    shift: (f64, f64),
    chart_width: f64,
    chart_height: f64,
}

/// v12's legend offsets per position for rows `total` px tall in all.
fn legend_place(position: LegendPosition, total: f64, longest: f64) -> Place {
    let centred = -longest / 2.0 - m::LEGEND_TEXT_X;
    let side = m::WIDTH + m::MARGIN + m::LEGEND_TEXT_X + longest;
    let middle = -total / 2.0;
    let base = Place {
        row_x: 0.0,
        row_y: 0.0,
        shift: (0.0, 0.0),
        chart_width: m::WIDTH + m::MARGIN,
        chart_height: m::HEIGHT,
    };
    match position {
        LegendPosition::Center => Place {
            row_x: centred,
            row_y: middle,
            ..base
        },
        LegendPosition::Top => Place {
            row_x: centred,
            row_y: -m::RADIUS,
            shift: (0.0, total + m::ROW),
            chart_height: m::HEIGHT + total,
            ..base
        },
        LegendPosition::Bottom => Place {
            row_x: centred,
            row_y: m::RADIUS + m::ROW,
            chart_height: m::HEIGHT + total,
            ..base
        },
        LegendPosition::Left => Place {
            row_x: -m::RADIUS - m::LEGEND_TEXT_X,
            row_y: middle,
            shift: (longest + m::LEGEND_TEXT_X, 0.0),
            chart_width: side,
            ..base
        },
        LegendPosition::Right => Place {
            row_x: m::RIGHT_LEGEND_X,
            row_y: middle,
            chart_width: side,
            ..base
        },
    }
}

/// The union of what is drawn.
struct Bounds {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Default for Bounds {
    fn default() -> Self {
        Self {
            x0: f64::INFINITY,
            y0: f64::INFINITY,
            x1: f64::NEG_INFINITY,
            y1: f64::NEG_INFINITY,
        }
    }
}

impl Bounds {
    fn add(&mut self, r: Rect) {
        self.x0 = self.x0.min(r.x);
        self.y0 = self.y0.min(r.y);
        self.x1 = self.x1.max(r.x + r.width);
        self.y1 = self.y1.max(r.y + r.height);
    }

    fn circle(&mut self, c: (f64, f64), r: f64) {
        self.add(Rect {
            x: c.0 - r,
            y: c.1 - r,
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
