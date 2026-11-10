//! Info diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org).
//!
//! **Experimental.** Mermaid 13 ships an info diagram of its own since `13.0.0-alpha.2`
//! (`@mermaid-js/diagram-info`), a rewrite that draws differently. Until naiad ports it, this crate
//! draws Mermaid 12's, so there is no upstream output to match byte for byte. This crate ports
//! Mermaid 12.3.0's info diagram (its Langium grammar from `@mermaid-js/parser` 2.0.1, and the
//! renderer, which draws Mermaid's version) and draws it in Mermaid 13's SVG style. The tests check
//! the parse and the geometry against Mermaid 12; the SVG itself is naiad's own.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod lexer;
mod model;
mod parser;
mod render;

pub use model::{InfoModel, VERSION};
pub use parser::{detect, parse};
pub use render::{SIZE, VERSION_AT, VERSION_FONT_SIZE, render_info};

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as Mermaid names it.
pub const ID: &str = "info";

/// The info diagram's config. Mermaid 12 has no `info` config section, so this is empty; it
/// keeps the signature of [`render_preprocessed`] the same as the other diagrams'.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InfoConfig {}

/// Parses and renders an info diagram with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_info::render_svg("info", &Default::default(), &TableMeasurer, "about").unwrap();
/// assert!(svg.contains(">v12.3.0<"));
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

/// [`render_svg`] for a source that is already preprocessed, with the warnings. The first
/// warning is always `EXPERIMENTAL_DIAGRAM`. The info diagram measures no text, so the measurer
/// is unused.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors.
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    _config: &InfoConfig,
    theme: &ThemeConfig,
    _measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let (model, mut diagnostics) = parse(src, Some(pre));
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    let model = match model {
        Some(m) if !diagnostics.iter().any(|d| d.severity == Severity::Error) => m,
        _ => return Err(Error::Parse { diagnostics }),
    };
    let theme = Theme::new(theme, id, &mut diagnostics);
    let mut warnings = diagnostics;
    warnings.insert(
        0,
        Diagnostic::warning(
            "EXPERIMENTAL_DIAGRAM",
            "Info diagrams are experimental: naiad has not ported Mermaid 13's yet, so it draws \
             Mermaid 12's diagram in its own style, which may change.",
            Range::default(),
        ),
    );
    let svg = render_info(&model, &theme, id);
    Ok(Rendered { svg, warnings })
}
