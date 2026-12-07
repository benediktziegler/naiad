//! Sankey diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-sankey`): flows between nodes, laid out with d3-sankey.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. d3-sankey: Copyright 2015
//! Mike Bostock, BSD 3-Clause License. See `THIRD_PARTY_NOTICES` at the repository root.

mod config;
mod cycles;
mod d3_sankey;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;
mod tokens;
mod values;

pub use config::{Alignment, LabelStyle, LinkColor, Problem, SankeyConfig, SankeyOptions};
pub use layout::{SankeyLayout, TABLEAU10, layout_sankey};
pub use model::{Link, Node, SankeyModel};
pub use parser::{ParseOptions, detect, parse};
pub use render::render_sankey;

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as upstream's plugin names it.
pub const ID: &str = "sankey";

/// Parses, lays out and renders a sankey diagram with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_sankey::render_svg(
///     "sankey\nSolar,Grid,30\nWind,Grid,50\nGrid,Homes,80",
///     &naiad_sankey::SankeyConfig::default(),
///     &TableMeasurer,
///     "energy",
/// )
/// .unwrap();
/// assert!(svg.contains(">Homes 80</text>"));
/// ```
///
/// # Errors
///
/// [`Error::Parse`] when the source has errors (cycles included); warnings alone do not fail.
/// [`Error::Internal`] when sizes in the config overflow, as upstream throws.
pub fn render_svg(
    src: &str,
    config: &SankeyConfig,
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
/// [`Error::Parse`] when the source or its preprocessing has errors: syntax errors, links in a
/// cycle (`SANKEY_CYCLE`), more than 10,000 nodes or 5,000 links (`NODE_LIMIT`, `EDGE_LIMIT`).
/// [`Error::Internal`] when sizes in the config overflow to infinity (upstream's `Cannot
/// write the number Infinity into SVG`).
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &SankeyConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let (model, mut diagnostics) = parse(src, Some(pre), &ParseOptions::with_limits(&theme.limits));
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::Parse { diagnostics });
    }
    let theme = Theme::new(theme, id, &mut diagnostics);
    let (options, problems) = config.checked();
    diagnostics.extend(
        problems
            .into_iter()
            .map(|p| Diagnostic::warning(p.code, p.message, Range::default())),
    );
    let family = theme.value("fontFamily");
    let laid = layout_sankey(&model, &options, &family, measurer, &theme);
    if let Some(bad) = laid.first_non_finite() {
        return Err(naiad_core::svg::non_finite_error(bad));
    }
    let svg = render_sankey(&model, &laid, &theme, id);
    diagnostics.extend(theme.inline().take());
    Ok(Rendered {
        svg,
        warnings: diagnostics,
    })
}
