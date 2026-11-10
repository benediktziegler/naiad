//! Wardley maps for naiad, a Rust port of [Mermaid](https://mermaid.js.org).
//!
//! **Experimental.** Mermaid 13 ships a wardley map of its own since `13.0.0-alpha.2`
//! (`@mermaid-js/diagram-wardley`), a rewrite that draws differently. Until naiad ports it, this
//! crate draws Mermaid 12's, so there is no upstream output to match byte for byte. This crate
//! ports Mermaid 12.3.0's wardley map (`wardley-beta`: its Langium grammar from
//! `@mermaid-js/parser` 2.0.1, the builder, and the renderer's geometry) and draws it in Mermaid
//! 13's SVG style. The tests check the parse model and the geometry against Mermaid 12; the SVG
//! itself is naiad's own.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod config;
mod lexer;
mod model;
mod parser;
mod renderer;

pub use config::{MAX_SIZE, WardleyConfig};
pub use model::{Annotation, Flow, Link, Node, Pipeline, Placed, Strategy, Trend, WardleyModel};
pub use parser::{detect, parse};
pub use renderer::{DEFAULT_STAGES, map_size, render_wardley};

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as Mermaid names it.
pub const ID: &str = "wardley";

/// Parses and renders a wardley map with the default theme.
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

/// [`render_svg`] for a source that is already preprocessed, with the warnings. The first
/// warning is always `EXPERIMENTAL_DIAGRAM`; a `size` larger than [`MAX_SIZE`] warns
/// `WARDLEY_SIZE` and is clamped.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors.
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &WardleyConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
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
            "Wardley maps are experimental: naiad has not ported Mermaid 13's yet, so it draws \
             Mermaid 12's map in its own style, which may change.",
            Range::default(),
        ),
    );
    if let Some((w, h)) = model.size
        && (w > MAX_SIZE || h > MAX_SIZE)
    {
        warnings.push(Diagnostic::warning(
            "WARDLEY_SIZE",
            format!("The map's size is limited to {MAX_SIZE} by {MAX_SIZE}."),
            Range::default(),
        ));
    }
    for key in &config.refused {
        warnings.push(Diagnostic::warning(
            "WARDLEY_CONFIG_IGNORED",
            format!("The option {key} has an invalid value and was ignored."),
            Range::default(),
        ));
    }
    let svg = render_wardley(&model, config, &theme, measurer, id);
    Ok(Rendered { svg, warnings })
}
