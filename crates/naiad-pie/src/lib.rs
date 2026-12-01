//! Pie charts for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-pie`).
//!
//! ```
//! use naiad_core::{text::TableMeasurer, theme::Theme};
//!
//! let svg = naiad_pie::render_svg(
//!     "pie title Pets\n  \"Dogs\" : 386\n  \"Cats\" : 85",
//!     &naiad_pie::PieConfig::default(),
//!     &TableMeasurer,
//!     "pets",
//! )
//! .unwrap();
//! assert!(svg.starts_with("<svg"));
//! ```
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod arc;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;

pub use layout::{PieLayout, layout};
pub use model::{LegendPosition, PieConfig, PieModel, Section};
pub use parser::{detect, parse, parse_with_limits};
pub use render::render;

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Diagnostic, Error, Rendered, Severity};

/// The diagram id, as upstream's plugin names it.
pub const ID: &str = "pie";

/// Parses, lays out and renders a pie chart with the default theme.
///
/// # Errors
///
/// [`Error::Parse`] when the source has errors; warnings alone do not fail.
pub fn render_svg(
    src: &str,
    config: &PieConfig,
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
    config: &PieConfig,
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
        &[&naiad_core::theme::tables::PIE],
        id,
        &mut diagnostics,
    );
    let l = layout(&model, config, &theme, measurer);
    diagnostics.extend(theme.inline().take());
    // A huge `textPosition` moves the percentages to infinity; upstream throws then.
    if let Some(bad) = l
        .slices
        .iter()
        .flat_map(|s| [s.percent.rect.x, s.percent.rect.y])
        .find(|v| !v.is_finite())
    {
        return Err(naiad_core::svg::non_finite_error(bad));
    }
    if l.hover {
        diagnostics.push(Diagnostic::warning(
            "PIE_HOVER_IGNORED",
            "pie.highlightSlice \"hover\" is accepted but draws nothing extra: the SVG has no hover styles",
            naiad_core::Range::default(),
        ));
    }
    Ok(Rendered {
        svg: render(&model, &l, config, &theme, id),
        warnings: diagnostics,
    })
}
