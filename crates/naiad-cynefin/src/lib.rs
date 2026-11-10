//! Cynefin diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org).
//!
//! **Experimental.** Mermaid 13 ships a cynefin diagram of its own since `13.0.0-alpha.2`
//! (`@mermaid-js/diagram-cynefin`), a rewrite that draws differently. Until naiad ports it, this
//! crate draws Mermaid 12's, so there is no upstream output to match byte for byte. This crate
//! ports Mermaid 12.3.0's cynefin diagram (`cynefin-beta`: its Langium grammar from
//! `@mermaid-js/parser` 2.0.1, the DB, and the renderer's geometry with its seeded wavy boundaries)
//! and draws it in Mermaid 13's SVG style. The tests check the parse model and the geometry against
//! Mermaid 12; the SVG itself is naiad's own.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod config;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;

pub use config::{CynefinConfig, MAX_SIZE};
pub use layout::{
    Arrow, Badge, CynefinLayout, DOMAIN_FONT_SIZE, ITEM_FONT_SIZE, ITEM_HEIGHT, ITEM_PADDING_X,
    Label, MAX_CONFUSION_ITEMS, QUADRANTS, Region, domain_meta, hash_string, layout_cynefin,
    region, resolve_seed, seeded_random,
};
pub use model::{CynefinModel, Domain, DomainName, Transition};
pub use parser::{detect, parse};
pub use render::render_cynefin;

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as Mermaid names it.
pub const ID: &str = "cynefin";

/// Parses, lays out and renders a cynefin diagram with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_cynefin::render_svg(
///     "cynefin-beta\n  complex\n    \"New market\"\n  chaotic --> complex : \"Stabilise\"",
///     &naiad_cynefin::CynefinConfig::default(),
///     &TableMeasurer,
///     "sense",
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
    config: &CynefinConfig,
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
/// warning is always `EXPERIMENTAL_DIAGRAM`. The SVG's `id` seeds the wavy boundaries when the
/// config's `seed` is 0, as in Mermaid 12.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors.
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &CynefinConfig,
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
            "Cynefin diagrams are experimental: naiad has not ported Mermaid 13's yet, so it draws \
             Mermaid 12's diagram in its own style, which may change.",
            Range::default(),
        ),
    );
    for key in &config.refused {
        warnings.push(Diagnostic::warning(
            "CYNEFIN_CONFIG_IGNORED",
            format!("The option {key} has an invalid value and was ignored."),
            Range::default(),
        ));
    }
    let family = theme.value("fontFamily");
    let laid = layout_cynefin(&model, config, measurer, &family, id);
    let svg = render_cynefin(&model, &laid, config, &theme, id);
    Ok(Rendered { svg, warnings })
}
