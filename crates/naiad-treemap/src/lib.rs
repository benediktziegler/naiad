//! Treemaps for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-treemap`): nested rows drawn as nested rectangles, each leaf's area
//! its value.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. d3: Copyright 2010-2026
//! Mike Bostock, ISC License. See `THIRD_PARTY_NOTICES` at the repository root.

mod config;
mod convert;
mod format;
mod layout;
mod lexer;
mod model;
mod normalise;
mod parser;
mod render;
mod tiles;
mod tokens;

pub use config::{
    DIAGRAM_PADDING, NODE_HEIGHT, NODE_WIDTH, PADDING, TREEMAP_CONFIG_INVALID, TreemapConfig,
    TreemapOptions, VALUE_FORMAT,
};
pub use format::ValueFormat;
pub use layout::{
    Anchor, Baseline, COMPLEX, Fit, Leaf, Placed, Rect, SIMPLE, Section, TreemapLayout, class_font,
    layout_treemap, metrics, plain_text, text_width, truncate,
};
pub use model::{Class, Node, TreemapModel};
pub use normalise::TREEMAP_INVALID_VALUE;
pub use parser::{
    TREEMAP_CLASSDEF_NEXT_LINE, TREEMAP_ROWS_ON_ONE_LINE, TREEMAP_TRAILING_BLANK, detect, parse,
    parse_with_limits,
};
pub use render::render_treemap;

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig, tables};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as upstream's plugin names it.
pub const ID: &str = "treemap";

/// Parses, lays out and renders a treemap with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_treemap::render_svg(
///     "treemap\n\"Fruit\"\n  \"Apple\": 3\n  \"Pear\": 2",
///     &naiad_treemap::TreemapConfig::default(),
///     &TableMeasurer,
///     "fruit",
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
    config: &TreemapConfig,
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
/// when a number to write is not finite (upstream's `Cannot write the number Infinity into
/// SVG`), as a `nodeWidth` past a tenth of the largest double makes it.
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &TreemapConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let (model, mut diagnostics) = parser::parse_with_limits(src, Some(pre), &theme.limits);
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::Parse { diagnostics });
    }
    let theme = Theme::with_tables(theme, &[&tables::TREEMAP], id, &mut diagnostics);
    let (options, problems) = config.checked();
    diagnostics.extend(
        problems
            .into_iter()
            .map(|p| Diagnostic::warning(TREEMAP_CONFIG_INVALID, p, Range::default())),
    );
    let laid = layout_treemap(&model, &options, &theme, measurer);
    // The labels' warnings (#1368), before the render's.
    diagnostics.extend(theme.inline().take());
    let use_max_width = config.use_max_width();
    if let Some(bad) = laid.first_non_finite(use_max_width) {
        return Err(naiad_core::svg::non_finite_error(bad));
    }
    let svg = render_treemap(&model, &laid, &theme, use_max_width, id, &mut diagnostics);
    Ok(Rendered {
        svg,
        warnings: diagnostics,
    })
}
