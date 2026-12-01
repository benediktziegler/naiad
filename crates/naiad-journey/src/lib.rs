//! User journeys for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-journey`).
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod config;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;
mod tokens;

pub use config::{JourneyConfig, Length};
pub use layout::{
    Activity, Band, Circle, Dot, Face, Fonts, JourneyLayout, LegendEntry, Metrics, Mouth, Placed,
    Rect, TaskBox, layout_journey,
};
pub use model::{JourneyModel, Section, Task};
pub use parser::{detect, parse, parse_with_limits};
pub use render::{RenderContext, render_journey};

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Error, Rendered, Severity};

/// The diagram id, as upstream's plugin names it.
pub const ID: &str = "journey";

/// Parses, lays out and renders a user journey with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_journey::render_svg(
///     "journey\n  title My day\n  section Work\n    Code: 5: Me",
///     &naiad_journey::JourneyConfig::default(),
///     &TableMeasurer,
///     "journey",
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
    config: &JourneyConfig,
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
    config: &JourneyConfig,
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
        &[&naiad_core::theme::tables::JOURNEY],
        id,
        &mut diagnostics,
    );
    let mut warnings = diagnostics;
    let laid = layout_journey(&model, config, &theme, measurer, &mut warnings);
    warnings.extend(theme.inline().take());
    let ctx = RenderContext {
        theme: &theme,
        config,
        id,
    };
    let svg = render_journey(&model, &laid, &ctx, &mut warnings);
    Ok(Rendered { svg, warnings })
}
