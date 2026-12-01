//! Radar charts for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-radar`): values on axes around a centre, one closed curve per series.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod config;
mod convert;
mod layout;
mod lexer;
mod model;
mod normalise;
mod parser;
mod render;
mod tokens;

pub use config::{DEFAULTS, Problem, RadarConfig, RadarOptions};
pub use layout::{
    CurveLayout, Fonts, LegendRow, Placed, Point, RadarLayout, Rect, Ring, SLOTS, Segment, Spoke,
    Strokes, closed_round_curve, layout_radar, relative_radius,
};
pub use model::{Axis, Curve, Entry, Graticule, MAX_TICKS, Options, RadarModel, largest_entry};
pub use normalise::{
    RADAR_CURVE_SKIPPED, RADAR_EMPTY_RANGE, RADAR_MISSING_ENTRY, RADAR_NO_AXES,
    RADAR_TICKS_CLAMPED, RADAR_UNKNOWN_AXIS,
};
pub use parser::{detect, parse, parse_with_limits};
pub use render::render_radar;

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig, tables};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as upstream's plugin names it.
pub const ID: &str = "radar";

/// A config value the layout could not use.
pub const RADAR_CONFIG_INVALID: &str = "RADAR_CONFIG_INVALID";

/// Parses, lays out and renders a radar chart with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_radar::render_svg(
///     "radar-beta\n  axis a, b, c\n  curve x{1, 2, 3}",
///     &naiad_radar::RadarConfig::default(),
///     &TableMeasurer,
///     "skills",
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
    config: &RadarConfig,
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
/// when a length is not finite, an infinity or NaN past a double (upstream's `Cannot write
/// the number Infinity into SVG`).
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &RadarConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let (model, mut diagnostics) = parser::parse_with_limits(src, Some(pre), &theme.limits);
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::Parse { diagnostics });
    }
    let theme = Theme::with_tables(theme, &[&tables::RADAR], id, &mut diagnostics);
    let (options, problems) = config.checked();
    diagnostics.extend(
        problems
            .into_iter()
            .map(|p| Diagnostic::warning(RADAR_CONFIG_INVALID, p.message, Range::default())),
    );
    let laid = layout_radar(&model, &options, &theme, measurer);
    diagnostics.extend(theme.inline().take());
    if let Some(bad) = laid.first_non_finite(config.use_max_width()) {
        return Err(naiad_core::svg::non_finite_error(bad));
    }
    let svg = render_radar(&model, &laid, &theme, config.use_max_width(), id);
    Ok(Rendered {
        svg,
        warnings: diagnostics,
    })
}
