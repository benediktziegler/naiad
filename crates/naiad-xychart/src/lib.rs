//! XY charts for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-xychart`): bar and line plots over a category or number axis and a
//! number axis, drawn vertically or horizontally, with a title and a legend.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. The layout re-implements
//! parts of d3 (Copyright 2010-2026 Mike Bostock, ISC License). See `THIRD_PARTY_NOTICES` at
//! the repository root.

mod clear;
mod config;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;
mod tokens;

pub use config::{AxisOptions, Options, XYCHART_CONFIG_INVALID, XYCHART_SECTION, XyChartConfig};
pub use layout::{
    Anchor, AxisLayout, Bar, Baseline, LegendRow, PlotLayout, Point, Position, Rect, Segment, Tick,
    XYCHART_EMPTY_RANGE, XYCHART_LABEL_TOO_SMALL, XYCHART_MISSING_VALUE, XyChartLayout, XyText,
    layout_xy_chart,
};
pub use model::{Datum, Orientation, Plot, PlotKind, XAxis, XyChartModel, YAxis};
pub use parser::{
    XYCHART_NO_PLOT, XYCHART_PLOT_BEFORE_AXIS, XYCHART_UNCLOSED_DESCRIPTION, detect, parse,
    parse_with_limits,
};
pub use render::render_xy_chart;

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig, tables};
use naiad_core::{Error, Rendered, Severity};

/// The diagram id, as upstream's plugin names it.
pub const ID: &str = "xychart";

/// Parses, lays out and renders an XY chart with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_xychart::render_svg(
///     "xychart\n  x-axis [a, b, c]\n  bar [1, 3, 2]",
///     &naiad_xychart::XyChartConfig::default(),
///     &TableMeasurer,
///     "xy",
/// )
/// .unwrap();
/// assert!(svg.starts_with("<svg"));
/// ```
///
/// # Errors
///
/// [`Error::Parse`] when the source has errors; warnings alone do not fail.
pub fn render_svg(
    src: &str,
    config: &XyChartConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<String, Error> {
    render_preprocessed(
        src,
        &naiad_core::preprocess::preprocess(src),
        config,
        &ThemeConfig::default(),
        measurer,
        id,
    )
    .map(|r| r.svg)
}

/// [`render_svg`] for a source that is already preprocessed, with the warnings.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, and [`Error::Internal`]
/// when a number is not finite (upstream's `Cannot write the number Infinity into SVG`).
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &XyChartConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let (model, mut diagnostics) = parser::parse_with_limits(src, Some(pre), &theme.limits);
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::Parse { diagnostics });
    }
    let theme = Theme::with_tables(theme, &[&tables::XYCHART], id, &mut diagnostics);
    let options = config.options(&mut diagnostics);
    let laid = layout_xy_chart(
        &model,
        &options,
        &theme.value("fontFamily"),
        // A line's stroke width is the theme's (`xyChartLineWidth`, v12's 2 unless a theme sets it).
        theme.number("xyChartLineWidth"),
        measurer,
        theme.inline(),
        theme.markdown_always_on(),
        &mut diagnostics,
    );
    diagnostics.extend(theme.inline().take());
    if let Some(bad) = laid.first_non_finite() {
        return Err(naiad_core::svg::non_finite_error(bad));
    }
    let svg = render_xy_chart(&model, &laid, &theme, id);
    Ok(Rendered {
        svg,
        warnings: diagnostics,
    })
}
