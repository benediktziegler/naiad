//! Railroad diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org): Mermaid 12's
//! `railroad-beta` and its EBNF, ABNF and PEG dialects (`railroad-ebnf-beta`,
//! `railroad-abnf-beta`, `railroad-peg-beta`).
//!
//! **Experimental.** Mermaid 13 (`13.0.0-alpha.1`, the release naiad ports) has no railroad
//! diagrams yet, so there is no upstream output to match byte for byte. This crate ports
//! Mermaid 12.3.0's (the four Langium grammars from `@mermaid-js/parser` 2.0.1, the parsers'
//! transforms, the DB and the renderer's geometry) and draws them in Mermaid 13's SVG style.
//! The tests check the parse model and the geometry against Mermaid 12; the SVG itself is
//! naiad's own and may change when Mermaid 13 ships railroad diagrams.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod config;
mod lexer;
mod model;
mod parser;
mod renderer;

pub use config::{MAX_SIZE, RailroadConfig};
pub use lexer::Dialect;
pub use model::{Expr, RailroadModel, Rule};
pub use parser::{DEPTH_LIMIT, NODE_LIMIT, detect, parse};
pub use renderer::{EMPTY_SIZE, render_railroad};

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id of `railroad-beta`, as Mermaid names it.
pub const ID: &str = "railroad";
/// The diagram id of `railroad-ebnf-beta`.
pub const EBNF_ID: &str = "railroadEbnf";
/// The diagram id of `railroad-abnf-beta`.
pub const ABNF_ID: &str = "railroadAbnf";
/// The diagram id of `railroad-peg-beta`.
pub const PEG_ID: &str = "railroadPeg";

/// Parses and renders a railroad diagram (of any dialect) with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_railroad::render_svg(
///     "railroad-ebnf-beta\n  digits = digit, { digit } ;",
///     &naiad_railroad::RailroadConfig::default(),
///     &TableMeasurer,
///     "rr",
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
    config: &RailroadConfig,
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
/// warning is always `EXPERIMENTAL_DIAGRAM`; refused config values warn
/// `RAILROAD_CONFIG_IGNORED`.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors.
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &RailroadConfig,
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
            "Railroad diagrams are experimental: Mermaid 13 has none yet, so naiad draws \
             Mermaid 12's diagrams in its own style, which may change.",
            Range::default(),
        ),
    );
    for key in &config.refused {
        warnings.push(Diagnostic::warning(
            "RAILROAD_CONFIG_IGNORED",
            format!("The option {key} has an invalid value and was ignored."),
            Range::default(),
        ));
    }
    let svg = render_railroad(&model, config, &theme, measurer, id);
    Ok(Rendered { svg, warnings })
}
