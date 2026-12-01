//! Wardley maps for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-wardley`): anchors and components placed by visibility and evolution,
//! with links, trends, pipelines, strategies, inertia, notes, annotations and
//! (de)accelerators, written `wardley-beta` and configured by the `wardley-beta` section.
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

pub use config::{LayoutConfig, SECTION, WARDLEY_CONFIG_INVALID, WardleyConfig};
pub use layout::{
    Anchor, AnnotationLayout, AnnotationsBox, ArrowLayout, Axes, Baseline, DEFAULT_STAGES, Glyph,
    LinkLayout, NodeLayout, NoteLayout, PipelineLayout, Point, Rect, Segment, StageLayout, Text,
    TrendLayout, WARDLEY_STAGE_CLAMPED, WardleyLayout, layout_wardley, metrics,
};
pub use model::{
    Accelerator, Annotation, Evolution, Flow, Link, Node, NodeClass, Note, Pipeline, Placed, Size,
    Trend, WardleyModel,
};
pub use normalise::{
    WARDLEY_COORDINATE_AMBIGUOUS, WARDLEY_LINK_DROPPED, WARDLEY_PIPELINE_REPLACED,
    WARDLEY_UNKNOWN_TARGET,
};
pub use parser::{detect, parse, parse_with_limits};
pub use render::render_wardley;

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig, tables};
use naiad_core::{Error, Rendered, Severity};

/// The diagram id, as upstream's plugin names it.
pub const ID: &str = "wardley";

/// Parses, lays out and renders a Wardley map with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_wardley::render_svg(
///     "wardley-beta\n  anchor User [0.95, 0.6]\n  component Tea [0.6, 0.8]\n  User -> Tea",
///     &naiad_wardley::WardleyConfig::default(),
///     &TableMeasurer,
///     "map",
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
    config: &WardleyConfig,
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
    config: &WardleyConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let (model, mut diagnostics) = parser::parse_with_limits(src, Some(pre), &theme.limits);
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::Parse { diagnostics });
    }
    let theme = Theme::with_tables(theme, &[&tables::WARDLEY], id, &mut diagnostics);
    let laid = layout_wardley(
        &model,
        config,
        &theme.value("fontFamily"),
        measurer,
        &mut diagnostics,
    );
    let svg = render_wardley(&model, &laid, &theme, config.use_max_width(), id)?;
    Ok(Rendered {
        svg,
        warnings: diagnostics,
    })
}
