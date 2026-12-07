//! Packet diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-packet`): the fields of a network packet, as rows of bits.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod ascii;
mod config;
mod convert;
mod label_source;
mod layout;
mod lexer;
mod model;
mod normalise;
mod parser;
mod render;
mod tokens;

pub use config::{DEFAULTS, PacketConfig, PacketOptions, Problem};
pub use layout::{
    Anchor, BitNumber, Fonts, PacketLayout, PieceLayout, Placed, Rect, RowLayout, layout_packet,
};
pub use model::{Field, PacketModel, Piece};
pub use normalise::MAX_PACKET_ROWS;
pub use parser::{PACKET_SEMANTIC_ERRORS, detect, parse, parse_with_limits};
pub use render::render_packet;

use naiad_core::ascii::{AsciiOptions, TextRendered};
use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig, tables};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as upstream's plugin names it.
pub const ID: &str = "packet";

/// The most label text a render draws, summed over the pieces of every row, in bytes: a long
/// label split over many rows is drawn once per row. naiad's own limit (upstream has none);
/// past it the render fails with `NODE_LIMIT`.
pub const TEXT_LIMIT: usize = 4_000_000;

/// Parses, lays out and renders a packet diagram with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_packet::render_svg(
///     "packet\n  0-15: \"Source Port\"\n  16-31: \"Destination Port\"",
///     &naiad_packet::PacketConfig::default(),
///     &TableMeasurer,
///     "udp",
/// )
/// .unwrap();
/// assert!(svg.starts_with("<svg"));
/// ```
///
/// # Errors
///
/// [`Error::Parse`] when the source has errors; warnings alone do not fail.
/// [`Error::Internal`] when sizes in the config overflow, as upstream throws.
pub fn render_svg(
    src: &str,
    config: &PacketConfig,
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

/// Parses `src` and builds the theme, as both outputs start.
fn prepare(
    src: &str,
    pre: &Preprocessed,
    config: &PacketConfig,
    theme: &ThemeConfig,
    id: &str,
) -> Result<(PacketModel, Theme, Vec<Diagnostic>), Error> {
    let (model, mut diagnostics) = parser::parse_with_limits(src, Some(pre), config, &theme.limits);
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    let drawn: usize = model
        .rows
        .iter()
        .flatten()
        .map(|p| model.fields[p.field].label.len())
        .sum();
    if drawn > TEXT_LIMIT {
        diagnostics.push(Diagnostic::error(
            "NODE_LIMIT",
            format!(
                "The packet draws more than {TEXT_LIMIT} bytes of labels (each row a long field \
                 spans draws its label again)."
            ),
            Range::default(),
        ));
    }
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::Parse { diagnostics });
    }
    let theme = Theme::with_tables(theme, &[&tables::PACKET], id, &mut diagnostics);
    Ok((model, theme, diagnostics))
}

/// [`render_svg`] for a source that is already preprocessed, with the warnings.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, and [`Error::Internal`]
/// when sizes in the config overflow to infinity (upstream's `Cannot write the number
/// Infinity into SVG`).
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &PacketConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let (model, theme, mut warnings) = prepare(src, pre, config, theme, id)?;
    // The parse already warned about each option it could not use.
    let (options, _) = config.checked();
    let laid = layout_packet(&model, &options, &theme, measurer);
    warnings.extend(theme.inline().take());
    // Huge sizes overflow to infinity; upstream throws when it writes one.
    if let Some(bad) = laid.first_non_finite() {
        return Err(naiad_core::svg::non_finite_error(bad));
    }
    let svg = render_packet(&model, &laid, &theme, config.use_max_width(), id);
    Ok(Rendered { svg, warnings })
}

/// Parses a packet diagram and draws it as text (upstream's `format: 'ascii'`).
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, and [`Error::Internal`]
/// when the drawing would be too large to draw as text (a naiad-only limit).
pub fn render_ascii_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &PacketConfig,
    theme: &ThemeConfig,
    ascii: &AsciiOptions,
    id: &str,
) -> Result<TextRendered, Error> {
    let (model, theme, mut warnings) = prepare(src, pre, config, theme, id)?;
    let (options, _) = config.checked();
    let (text, dropped) =
        ascii::ascii(&model, &options, ascii, &theme).map_err(|_| Error::Internal {
            message: "the drawing is too large to draw as text".into(),
        })?;
    warnings.extend(theme.inline().take());
    warnings.extend(dropped);
    Ok(TextRendered::new(text, warnings))
}
