//! Quadrant charts for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-quadrant`).
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod config;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;
mod styles;
mod tokens;

pub use config::{QuadrantChartConfig, Resolved};
pub use layout::{
    Anchor, AxisLabel, Border, PointMark, QuadrantBox, QuadrantLayout, layout_quadrant,
};
pub use model::{Axis, ClassDef, Point, PointStyles, QuadrantLabel, QuadrantModel, Text};
pub use parser::{detect, parse, parse_with_limits};
pub use render::{RenderContext, render_quadrant};

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Error, Rendered, Severity};

/// The diagram id, as upstream's plugin names it.
pub const ID: &str = "quadrantChart";

/// Parses, lays out and renders a quadrant chart with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_quadrant::render_svg(
///     "quadrantChart\n  title Reach\n  x-axis Low --> High\n  Campaign A: [0.3, 0.6]",
///     &naiad_quadrant::QuadrantChartConfig::default(),
///     &TableMeasurer,
///     "quadrant",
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
    config: &QuadrantChartConfig,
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
/// [`Error::Parse`] when the source or its preprocessing has errors.
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &QuadrantChartConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let (model, mut diagnostics) = parser::parse_with_limits(src, Some(pre), &theme.limits);
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::Parse { diagnostics });
    }
    let theme = Theme::with_tables(
        theme,
        &[&naiad_core::theme::tables::QUADRANT],
        id,
        &mut diagnostics,
    );
    let mut warnings = diagnostics;
    let resolved = config.resolve(&mut warnings);
    let laid = layout_quadrant(&model, &resolved, &mut warnings);
    let ctx = RenderContext {
        theme: &theme,
        config,
        measurer,
        id,
    };
    let svg = render_quadrant(&model, &laid, &ctx);
    warnings.extend(theme.inline().take());
    Ok(Rendered { svg, warnings })
}
