// Ported from mermaid 12.3.0, `src/diagrams/radar/types.ts` and `db.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The parsed radar chart.

/// An axis: its name and the label drawn at its end.
#[derive(Debug, Clone, PartialEq)]
pub struct Axis {
    /// The name curves refer to.
    pub name: String,
    /// The label (the name unless the chart gives one).
    pub label: String,
}

/// A curve: one value per axis, in the axes' order when the chart names the axes.
#[derive(Debug, Clone, PartialEq)]
pub struct Curve {
    /// The name.
    pub name: String,
    /// The label in the legend (the name unless the chart gives one).
    pub label: String,
    /// The values, as JavaScript numbers.
    pub entries: Vec<f64>,
}

/// How the background grid is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Graticule {
    /// Concentric circles, and round curves.
    #[default]
    Circle,
    /// Concentric polygons, and straight curves.
    Polygon,
}

/// The options the chart sets (`showLegend`, `ticks`, `max`, `min`, `graticule`).
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    /// Draw the legend (true).
    pub show_legend: bool,
    /// The graticule's rings (5, at most [`MAX_TICKS`](crate::MAX_TICKS)).
    pub ticks: f64,
    /// The value at the rim (the curves' largest value when `None`).
    pub max: Option<f64>,
    /// The value at the centre (0).
    pub min: f64,
    /// Circles or polygons.
    pub graticule: Graticule,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            show_legend: true,
            ticks: 5.0,
            max: None,
            min: 0.0,
            graticule: Graticule::Circle,
        }
    }
}

/// A parsed radar chart.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RadarModel {
    /// The title.
    pub title: String,
    /// The accessible title.
    pub acc_title: String,
    /// The accessible description.
    pub acc_descr: String,
    /// The axes, in order.
    pub axes: Vec<Axis>,
    /// The curves, in order.
    pub curves: Vec<Curve>,
    /// The options.
    pub options: Options,
}
