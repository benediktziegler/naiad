//! Info diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-info`): a diagram that prints the version of Mermaid that renders it.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod ascii;
mod convert;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;
mod tokens;

pub use layout::{Bounds, InfoLayout, layout_info};
pub use model::InfoModel;
pub use parser::{detect, parse};
pub use render::render_info;

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Error, Rendered, Severity, UPSTREAM_MERMAID_VERSION};

/// The diagram id, as upstream's plugin names it.
pub const ID: &str = "info";

/// The info diagram's config. Upstream has no `info` config section (v12 read none), so this
/// is empty; it keeps the signature of [`render_preprocessed`] the same as the other diagrams'.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InfoConfig {}

/// Parses and renders an info diagram with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_info::render_svg("info", &Default::default(), &TableMeasurer, "about").unwrap();
/// assert!(svg.contains(&format!(">v{}<", naiad_core::UPSTREAM_MERMAID_VERSION)));
/// ```
///
/// # Errors
///
/// [`Error::Parse`] when the source has errors; warnings alone do not fail.
pub fn render_svg(
    src: &str,
    config: &InfoConfig,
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

/// Parses `src` and builds the theme, as both outputs start.
fn prepare(
    src: &str,
    pre: &Preprocessed,
    theme: &ThemeConfig,
    id: &str,
) -> Result<(InfoModel, Theme, Vec<naiad_core::Diagnostic>), Error> {
    let (model, mut diagnostics) = parse(src, Some(pre));
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::Parse { diagnostics });
    }
    let theme = Theme::new(theme, id, &mut diagnostics);
    Ok((model, theme, diagnostics))
}

/// [`render_svg`] for a source that is already preprocessed, with the warnings.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors.
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    _config: &InfoConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let (model, theme, warnings) = prepare(src, pre, theme, id)?;
    let laid = layout_info(&theme, measurer, UPSTREAM_MERMAID_VERSION);
    let svg = render_info(&model, &laid, &theme, id);
    Ok(Rendered { svg, warnings })
}

/// Parses an info diagram and draws it as text (upstream's `format: 'ascii'`): `v<version>`.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors.
pub fn render_ascii_preprocessed(
    src: &str,
    pre: &Preprocessed,
    _config: &InfoConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<naiad_core::ascii::TextRendered, Error> {
    let (_, theme, warnings) = prepare(src, pre, theme, id)?;
    let laid = layout_info(&theme, measurer, UPSTREAM_MERMAID_VERSION);
    Ok(naiad_core::ascii::TextRendered::new(
        ascii::ascii(&laid),
        warnings,
    ))
}
