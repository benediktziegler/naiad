//! Entity relationship diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-er`).
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

pub mod ascii;
mod config;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;
mod tokens;

pub use config::ErConfig;
pub use layout::{
    Band, EdgeView, EntityView, ErLayout, GroupView, Prepared, Row, generic_type, layout_er,
    prepare,
};
pub use model::{Attribute, End, Entity, ErModel, Relationship, StyleClass, Subgraph};
pub use parser::{ParseOptions, detect, parse};
pub use render::{RenderContext, render_er};

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as upstream's plugin names it.
pub const ID: &str = "er";

/// Parses, lays out and renders an ER diagram with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_er::render_svg(
///     "erDiagram\n  CUSTOMER ||--o{ ORDER : places",
///     &naiad_er::ErConfig::default(),
///     &TableMeasurer,
///     "er",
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
    config: &ErConfig,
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
    config: &ErConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let (model, mut diagnostics) = parse(src, Some(pre), &ParseOptions::with_limits(&theme.limits));
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::Parse { diagnostics });
    }
    let theme = Theme::with_tables(
        theme,
        &[&naiad_core::theme::tables::ER],
        id,
        &mut diagnostics,
    );
    let mut warnings = diagnostics.clone();
    let laid = layout_er(
        &model,
        config,
        &theme,
        measurer,
        &naiad_core::layout::units::PX_PROFILE,
        &mut warnings,
    )
    .map_err(|e| {
        diagnostics.push(Diagnostic::error("LAYOUT_FAILED", e.0, Range::default()));
        Error::Parse {
            diagnostics: diagnostics.clone(),
        }
    })?;
    let ctx = RenderContext {
        theme: &theme,
        config,
        id,
        measurer,
    };
    let svg = render_er(&model, &laid, &ctx);
    // The title's markdown warning (#1406).
    warnings.extend(theme.inline().take());
    Ok(Rendered { svg, warnings })
}

/// Parses an ER diagram and draws it as text (upstream's `format: 'ascii'`), with the
/// warnings. `ascii` holds the resolved `ascii` options (charset, padding, width budget);
/// `layout` is the resolved `layout` option, which text output does not use (it warns when it
/// is not a built-in one).
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, [`Error::Internal`] when
/// the layout fails or the drawing is too large to draw as text.
pub fn render_ascii_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &ErConfig,
    theme: &ThemeConfig,
    ascii: &naiad_core::ascii::AsciiOptions,
    layout: &str,
    id: &str,
) -> Result<naiad_core::ascii::TextRendered, Error> {
    let (model, mut diagnostics) = parse(src, Some(pre), &ParseOptions::with_limits(&theme.limits));
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::Parse { diagnostics });
    }
    let theme = Theme::with_tables(
        theme,
        &[&naiad_core::theme::tables::ER],
        id,
        &mut diagnostics,
    );
    // Upstream resolves the theme (and its warnings) before the diagram draws.
    diagnostics.extend(naiad_core::ascii::layout_warning(layout));
    let mut warnings = diagnostics;
    let title = pre.front_matter.as_ref().and_then(|f| f.title.as_deref());
    let text = ascii::ascii(&model, config, &theme, ascii, title, &mut warnings)
        .map_err(|e| Error::Internal { message: e.0 })?;
    Ok(naiad_core::ascii::TextRendered::new(text, warnings))
}
