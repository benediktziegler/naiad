// Ported from mermaid 12.3.0, `src/diagrams/xychart/chartBuilder/interfaces.ts` (the chart
// data types).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The parsed chart.

use crate::config::Orientation;

/// An axis's data.
#[derive(Debug, Clone, PartialEq)]
pub enum Axis {
    /// Named categories, in order (duplicates kept).
    Band {
        /// The axis title.
        title: String,
        /// The categories.
        categories: Vec<String>,
    },
    /// A range of numbers.
    Linear {
        /// The axis title.
        title: String,
        /// The range's start (`Infinity` while unknown).
        min: f64,
        /// The range's end (`-Infinity` while unknown).
        max: f64,
    },
}

impl Axis {
    /// The axis title.
    pub fn title(&self) -> &str {
        match self {
            Axis::Band { title, .. } | Axis::Linear { title, .. } => title,
        }
    }
}

/// A plot's kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlotKind {
    /// A line through the points.
    Line,
    /// A bar per point.
    Bar,
}

/// A plot.
#[derive(Debug, Clone, PartialEq)]
pub struct Plot {
    /// Line or bar.
    pub kind: PlotKind,
    /// The plot's title (empty for none; titled plots get a legend entry).
    pub title: String,
    /// Its colour's index in the palette.
    pub color: usize,
    /// The points: the x value (a category, or a number written as JavaScript writes it) and
    /// the y value (`None` where v12's is `undefined`).
    pub data: Vec<(String, Option<f64>)>,
    /// The points' labels, when any point of a line has one.
    pub point_labels: Option<Vec<String>>,
}

/// A parsed XY chart.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct XyChartModel {
    /// The chart title.
    pub title: String,
    /// The accessible title.
    pub acc_title: String,
    /// The accessible description.
    pub acc_descr: String,
    /// Which way the bars go.
    pub orientation: Orientation,
    /// The x axis (categories, or a range).
    pub x_axis: Axis,
    /// The y axis (a range).
    pub y_axis: Axis,
    /// The plots, in order.
    pub plots: Vec<Plot>,
}

impl Default for Axis {
    fn default() -> Self {
        Axis::Band {
            title: String::new(),
            categories: Vec::new(),
        }
    }
}
