//! Timelines for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-timeline`).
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

pub use config::{Length, TimelineConfig};
pub use layout::{
    Arrowhead, Connector, Line, NodeBox, PeriodBox, Point, Rect, SectionBox, TimelineLayout, Title,
    layout_timeline,
};
pub use model::{Direction, Event, Period, Section, TimelineModel};
pub use parser::{detect, parse, parse_with_limits};
pub use render::{RenderContext, TIMELINE_PALETTE_IGNORED, render_timeline};

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Error, Rendered, Severity};

/// The diagram id, as upstream's plugin names it.
pub const ID: &str = "timeline";

/// Parses, lays out and renders a timeline with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_timeline::render_svg(
///     "timeline\n  title History\n  2002 : LinkedIn\n  2004 : Facebook",
///     &naiad_timeline::TimelineConfig::default(),
///     &TableMeasurer,
///     "timeline",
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
    config: &TimelineConfig,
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
    config: &TimelineConfig,
    theme_config: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let (model, mut diagnostics) = parser::parse_with_limits(src, Some(pre), &theme_config.limits);
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::Parse { diagnostics });
    }
    let theme = Theme::with_tables(
        theme_config,
        &[&naiad_core::theme::tables::TIMELINE],
        id,
        &mut diagnostics,
    );
    let mut warnings = diagnostics;
    let laid = layout_timeline(&model, config, &theme, measurer, &mut warnings);
    warnings.extend(theme.inline().take());
    warnings.extend(render::unread_palettes_warning(
        &theme,
        theme_config.variables.as_ref(),
    ));
    let ctx = RenderContext {
        theme: &theme,
        config,
        id,
        variables: theme_config.variables.as_ref(),
    };
    let svg = render_timeline(&model, &laid, &ctx);
    Ok(Rendered { svg, warnings })
}
