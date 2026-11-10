//! Block diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org).
//!
//! **Experimental.** Mermaid 13 (`13.0.0-alpha.2`, the release naiad ports) has no block
//! diagram yet, so there is no upstream output to match byte for byte. This crate ports
//! Mermaid 12.3.0's block diagram (`block-beta` and `block`: its jison grammar, run from its own
//! LALR tables, the DB, the column layout, the shapes and the edges) and draws it in Mermaid
//! 13's SVG style. The tests check the parse model and the geometry against Mermaid 12; the SVG
//! itself is naiad's own and may change when Mermaid 13 ships its block diagram.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. d3: Copyright 2010-2026
//! Mike Bostock, ISC License. jison: Copyright (c) 2009-2014 Zachary Carter, MIT License. See
//! `THIRD_PARTY_NOTICES` at the repository root.

mod config;
mod label;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;
mod shapes;
mod tables;

pub use config::{BlockConfig, MAX_PADDING};
pub use layout::{
    BlockLayout, EdgeDraw, EdgeLabel, LAYOUT_LIMIT, NodeDraw, Seg, Size, layout_block,
};
pub use model::{Block, BlockModel, Class, Edge};
pub use naiad_core::v12::curve::Curve;
pub use parser::{DEPTH_LIMIT, EDGE_LIMIT, NODE_LIMIT, detect, display_id, parse};
pub use render::render_block;
pub use shapes::{BBox, Draw, Shape};

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as Mermaid names it.
pub const ID: &str = "block";

/// Parses, lays out and renders a block diagram with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_block::render_svg(
///     "block-beta\ncolumns 2\na[\"Front\"] b[\"Back\"]\na --> b",
///     &naiad_block::BlockConfig::default(),
///     &TableMeasurer,
///     "blocks",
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
    config: &BlockConfig,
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
/// [`Error::Parse`] when the source or its preprocessing has errors, or when v12 could not lay
/// the diagram out (`BLOCK_LAYOUT`: a `columns` of 0, a block spanning part of a column, a
/// layout too large to be finite; `BLOCK_LIMIT`: a layout that takes too long).
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &BlockConfig,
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
            "Block diagrams are experimental: Mermaid 13 has none yet, so naiad draws Mermaid \
             12's diagram in its own style, which may change.",
            Range::default(),
        ),
    );
    for key in &config.refused {
        warnings.push(Diagnostic::warning(
            "BLOCK_CONFIG_IGNORED",
            format!("The option {key} has an invalid value and was ignored."),
            Range::default(),
        ));
    }
    let family = theme.value("fontFamily");
    let laid = match layout_block(&model, config, measurer, &family, 5.0) {
        Ok(l) => l,
        Err(d) => {
            warnings.push(d);
            return Err(Error::Parse {
                diagnostics: warnings,
            });
        }
    };
    let svg = render_block(&model, &laid, config, &theme, id, &mut warnings);
    Ok(Rendered { svg, warnings })
}
