// Ported from @mermaid-js/diagram-radar 13.0.0-beta.5, `src/model.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The radar chart model: axes, curves and options, resolved as v12's DB resolved them.

/// More rings than this are clamped (`RADAR_TICKS_CLAMPED`).
pub const MAX_TICKS: f64 = 32.0;

/// An axis.
#[derive(Debug, Clone, PartialEq)]
pub struct Axis {
    /// Its name.
    pub name: String,
    /// Its label: the one in `["…"]`, else the name.
    pub label: String,
    /// Its label is a quoted markdown string (it keeps its backticks).
    pub markdown: bool,
    /// Its AST id: `axis:A`, then `axis:A@2`, … for a repeat.
    pub ast: String,
}

/// A curve's value.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// The value, as JavaScript's `Number` reads it.
    pub value: f64,
    /// Its AST id: `curve:c#0` for a positional entry, `curve:c>A` for a named one.
    pub ast: String,
}

/// A curve.
#[derive(Debug, Clone, PartialEq)]
pub struct Curve {
    /// Its name.
    pub name: String,
    /// Its label: the one in `["…"]`, else the name.
    pub label: String,
    /// Its label is a quoted markdown string (it keeps its backticks).
    pub markdown: bool,
    /// Its values: as written, or one per axis for named entries.
    pub entries: Vec<Entry>,
    /// Its AST id: `curve:c`, then `curve:c@2`, …
    pub ast: String,
}

/// The graticule's shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Graticule {
    /// Circles, and round curves.
    Circle,
    /// Polygons, and polygon curves.
    Polygon,
}

impl Graticule {
    /// As written: `circle` or `polygon`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Circle => "circle",
            Self::Polygon => "polygon",
        }
    }
}

/// The chart's options: the last of each name, else v12's default.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Options {
    /// `showLegend` (true).
    pub show_legend: bool,
    /// `ticks` (5), at most [`MAX_TICKS`].
    pub ticks: f64,
    /// `max` (none: the largest entry).
    pub max: Option<f64>,
    /// `min` (0).
    pub min: f64,
    /// `graticule` (`circle`).
    pub graticule: Graticule,
}

/// A parsed radar chart.
#[derive(Debug, Clone, PartialEq)]
pub struct RadarModel {
    /// The axes, in order.
    pub axes: Vec<Axis>,
    /// The curves, in order.
    pub curves: Vec<Curve>,
    /// The options.
    pub options: Options,
    /// The in-text title if non-empty, else the front matter's.
    pub title: Option<String>,
    /// The last `title` statement's AST id, when its text is the title.
    pub title_ast: Option<String>,
    /// `accTitle`.
    pub acc_title: String,
    /// `accDescr`.
    pub acc_descr: String,
}

/// The value at the radius when `max` is unset: the largest entry of any curve, drawn or not;
/// 0 when there is none.
pub fn largest_entry(curves: &[Curve]) -> f64 {
    let mut max = f64::NEG_INFINITY;
    for e in curves.iter().flat_map(|c| &c.entries) {
        if e.value > max {
            max = e.value;
        }
    }
    if max == f64::NEG_INFINITY { 0.0 } else { max }
}
