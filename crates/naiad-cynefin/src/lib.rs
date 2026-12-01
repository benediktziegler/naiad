//! Cynefin diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-cynefin`): the five Cynefin domains, the items placed in them and
//! the transitions between them.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod config;
mod convert;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;
mod tokens;

pub use config::{CynefinConfig, CynefinOptions, DEFAULTS, Problem};
pub use layout::{
    Arrow, Badge, CynefinLayout, Ellipse, Fixed, Fonts, Placed, Point, Quadrant, Rect, TextFont,
    hash_string, layout_cynefin, resolve_seed, seeded_random,
};
pub use model::{CynefinModel, Domain, DomainName, Item, Transition};
pub use parser::{detect, parse, parse_with_limits};
pub use render::render_cynefin;

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig, tables};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as upstream's plugin names it.
pub const ID: &str = "cynefin";

/// Parses, lays out and renders a cynefin diagram with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_cynefin::render_svg(
///     "cynefin-beta\n  complex\n    \"Probe\"\n  complex --> complicated",
///     &naiad_cynefin::CynefinConfig::default(),
///     &TableMeasurer,
///     "c",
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

/// [`render_svg`] for a source that is already preprocessed, with the warnings.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, and [`Error::Internal`]
/// when a theme length overflows to infinity (upstream's `Cannot write the number Infinity
/// into SVG`).
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &CynefinConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let (model, mut diagnostics) = parser::parse_with_limits(src, Some(pre), &theme.limits);
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::Parse { diagnostics });
    }
    let theme = Theme::with_tables(theme, &[&tables::CYNEFIN], id, &mut diagnostics);
    let (options, problems) = config.checked();
    diagnostics.extend(
        problems
            .into_iter()
            .map(|p| Diagnostic::warning("CYNEFIN_CONFIG_INVALID", p.message, Range::default())),
    );
    let laid = layout_cynefin(&model, &options, &theme, id, measurer);
    diagnostics.extend(theme.inline().take());
    if let Some(bad) = laid.first_non_finite() {
        return Err(naiad_core::svg::non_finite_error(bad));
    }
    let svg = render_cynefin(&model, &laid, &theme, config.use_max_width(), id);
    Ok(Rendered {
        svg,
        warnings: diagnostics,
    })
}
