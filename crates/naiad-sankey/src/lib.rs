//! Sankey diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org).
//!
//! **Experimental.** Mermaid 13 ships a sankey diagram of its own since `13.0.0-alpha.2`
//! (`@mermaid-js/diagram-sankey`), a rewrite that draws differently. Until naiad ports it, this
//! crate draws Mermaid 12's, so there is no upstream output to match byte for byte. This crate
//! ports Mermaid 12.3.0's sankey diagram (its jison grammar, run from its own LALR tables, the DB,
//! d3-sankey's layout and the renderer's geometry) and draws it in Mermaid 13's SVG style. The
//! tests check the parse model and the geometry against Mermaid 12; the SVG itself is naiad's own.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. d3: Copyright 2010-2026
//! Mike Bostock, ISC License. d3-sankey: Copyright 2015 Mike Bostock, BSD 3-Clause License.
//! jison: Copyright (c) 2009-2014 Zachary Carter, MIT License. See
//! `THIRD_PARTY_NOTICES` at the repository root.

mod config;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;
mod tables;

pub use config::{Alignment, LabelStyle, MAX_SIZE, SankeyConfig};
pub use layout::{
    LABEL_SIZE, LinkDraw, NodeDraw, SankeyLayout, TABLEAU10, WORK_LIMIT, collapse, layout_sankey,
};
pub use model::{Link, SankeyModel};
pub use parser::{EDGE_LIMIT, detect, parse};
pub use render::render_sankey;

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as Mermaid names it.
pub const ID: &str = "sankey";

/// Parses, lays out and renders a sankey diagram with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_sankey::render_svg(
///     "sankey-beta\nSolar,Grid,30\nWind,Grid,50\nGrid,Homes,80",
///     &naiad_sankey::SankeyConfig::default(),
///     &TableMeasurer,
///     "energy",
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

/// [`render_svg`] for a source that is already preprocessed, with the warnings. The first
/// warning is always `EXPERIMENTAL_DIAGRAM`.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, and when Mermaid 12
/// could not draw the diagram either: links in a cycle (`SANKEY_CYCLE`), an empty column
/// (`SANKEY_LAYOUT`), or values that give positions that are not finite (`SANKEY_VALUE`).
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &SankeyConfig,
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
            "Sankey diagrams are experimental: naiad has not ported Mermaid 13's yet, so it draws \
             Mermaid 12's diagram in its own style, which may change.",
            Range::default(),
        ),
    );
    for key in &config.refused {
        warnings.push(Diagnostic::warning(
            "SANKEY_CONFIG_IGNORED",
            format!("The option {key} has an invalid value and was ignored."),
            Range::default(),
        ));
    }
    let family = theme.value("fontFamily");
    let laid = match layout_sankey(&model, config, measurer, &family) {
        Ok(l) => l,
        Err(d) => {
            warnings.push(d);
            return Err(Error::Parse {
                diagnostics: warnings,
            });
        }
    };
    let svg = render_sankey(&laid, config, &theme, id);
    Ok(Rendered { svg, warnings })
}
