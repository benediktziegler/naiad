//! Block diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-block`): blocks laid out on a grid of columns, composites nesting
//! blocks, block arrows, and edges between blocks.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod ascii;
mod builder;
mod config;
mod edge_label;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;
mod shapes;
mod tokens;

pub use ascii::MAX_BOARD_CELLS;
pub use builder::{
    BLOCK_SIZE_INVALID, BLOCK_STYLE_UNKNOWN, BLOCK_TRUNCATED, MAX_SPACE_CELLS, MAX_SPAN,
};
pub use config::{BLOCK_CONFIG_INVALID, BlockConfig, DEFAULT_PADDING, MAX_PADDING};
pub use layout::{
    BlockLayout, MAX_GRID_CELLS, NORMAL_WEIGHT, Placed, PlacedEdge, PlacedLabel, Rect, TooLarge,
    layout_block,
};
pub use model::{Block, BlockClassDef, BlockEdge, BlockModel};
pub use parser::{ParseOptions, detect, parse};
pub use render::{RenderContext, render_block};
pub use shapes::{Outline, Point, Shape};

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig, tables};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, upstream's plugin id.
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

fn prepare(
    src: &str,
    pre: &Preprocessed,
    theme: &ThemeConfig,
    id: &str,
) -> Result<(BlockModel, Theme, Vec<Diagnostic>), Error> {
    let (model, mut diagnostics) = parse(src, Some(pre), &ParseOptions::with_limits(&theme.limits));
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::Parse { diagnostics });
    }
    let theme = Theme::with_tables(theme, &[&tables::BLOCK], id, &mut diagnostics);
    Ok((model, theme, diagnostics))
}

fn too_large() -> Error {
    Error::Internal {
        message: "the block diagram is too large to lay out".into(),
    }
}

/// [`render_svg`] for a source that is already preprocessed, with the warnings. A `padding`
/// the layout cannot use warns `BLOCK_CONFIG_INVALID`.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, and [`Error::Internal`]
/// when the layout is too large or not finite.
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &BlockConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let (model, theme, mut warnings) = prepare(src, pre, theme, id)?;
    let (padding, invalid) = config.padding();
    if let Some(message) = invalid {
        warnings.push(Diagnostic::warning(
            BLOCK_CONFIG_INVALID,
            message,
            Range::default(),
        ));
    }
    let laid = layout_block(&model, &theme, padding, measurer).map_err(|_| too_large())?;
    warnings.extend(theme.inline().take());
    if let Some(bad) = laid.first_non_finite() {
        return Err(naiad_core::svg::non_finite_error(bad));
    }
    let ctx = RenderContext {
        theme: &theme,
        use_max_width: config.use_max_width(),
        id,
    };
    let svg = render_block(&model, &laid, &ctx, &mut warnings);
    Ok(Rendered { svg, warnings })
}

/// Draws a block diagram as text in character cells (upstream's `format: 'ascii'`).
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, and [`Error::Internal`]
/// when the drawing is too large.
pub fn render_ascii_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &BlockConfig,
    theme: &ThemeConfig,
    ascii: &naiad_core::ascii::AsciiOptions,
    id: &str,
) -> Result<naiad_core::ascii::TextRendered, Error> {
    // The text grid has no padding: `block.padding` is the px layout's.
    let _ = config;
    let (model, labels, mut warnings) = prepare(src, pre, theme, id)?;
    let (text, more) =
        ascii::draw_block_text(&model, ascii, &labels).map_err(|_| Error::Internal {
            message: "the drawing is too large to draw as text".into(),
        })?;
    // Upstream lays the blocks out before the text hook runs: the labels' warnings come first.
    warnings.extend(labels.inline().take());
    warnings.extend(more);
    if let Some(inline) = theme.inline.as_deref() {
        note_dropped_tags(&model, inline);
    }
    Ok(naiad_core::ascii::TextRendered::new(text, warnings))
}

/// Notes the HTML tags the text labels drop, in the order the text grid reads the labels
/// (upstream's `textLabel(label, inline)`): the blocks, then the edges.
fn note_dropped_tags(model: &BlockModel, inline: &naiad_core::text::Inline) {
    let note = |raw: &str| {
        if raw.is_empty() {
            return;
        }
        let font = naiad_core::text::Font {
            family: String::new(),
            size: 1.0,
            weight: 400,
        };
        let options = naiad_core::text::LabelOptions {
            inline: Some(inline),
            tags_only: true,
            ..Default::default()
        };
        naiad_core::text::layout_label_with(
            raw,
            &font,
            f64::INFINITY,
            &naiad_core::ascii::CellMeasurer,
            options,
        );
    };
    fn label(b: &model::Block) -> &str {
        if b.kind == "space" { "" } else { &b.label }
    }
    for b in &model.blocks {
        note(label(b));
    }
    let mut stack: Vec<&model::Block> = model.blocks.iter().rev().collect();
    while let Some(b) = stack.pop() {
        for c in &b.children {
            note(label(c));
        }
        stack.extend(b.children.iter().rev());
    }
    for e in &model.edges {
        note(&e.label);
    }
}
