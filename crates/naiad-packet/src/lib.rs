//! Packet diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org).
//!
//! **Experimental.** Mermaid 13 ships a packet diagram of its own since `13.0.0-alpha.2`
//! (`@mermaid-js/diagram-packet`), a rewrite that draws differently. Until naiad ports it, this
//! crate draws Mermaid 12's, so there is no upstream output to match byte for byte. This crate
//! ports Mermaid 12.3.0's packet diagram (its Langium grammar from `@mermaid-js/parser` 2.0.1, the
//! parser's row layout and the renderer's geometry) and draws it in Mermaid 13's SVG style. The
//! tests check the parse model and the geometry against Mermaid 12; the SVG itself is naiad's own.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod config;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;

pub use config::{BitOrder, MAX_BITS_PER_ROW, MAX_SIZE, PacketConfig};
pub use layout::{BitNumber, BlockDraw, PacketLayout, layout_packet};
pub use model::{Block, PacketModel};
pub use parser::{MAX_ROWS, NODE_LIMIT, TEXT_LIMIT, detect, parse};
pub use render::{BIT_FONT_SIZE, LABEL_FONT_SIZE, TITLE_FONT_SIZE, render_packet};

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as Mermaid names it.
pub const ID: &str = "packet";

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

/// [`render_svg`] for a source that is already preprocessed, with the warnings. The first
/// warning is always `EXPERIMENTAL_DIAGRAM`. Packets measure no text, so `measurer` is unused.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, or when its blocks do
/// not follow each other (`PACKET_BLOCK`).
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &PacketConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let _ = measurer;
    let (model, mut diagnostics) = parse(src, Some(pre), config);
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
            "Packet diagrams are experimental: naiad has not ported Mermaid 13's yet, so it draws \
             Mermaid 12's diagram in its own style, which may change.",
            Range::default(),
        ),
    );
    for key in &config.refused {
        warnings.push(Diagnostic::warning(
            "PACKET_CONFIG_IGNORED",
            format!("The option {key} has an invalid value and was ignored."),
            Range::default(),
        ));
    }
    let laid = layout_packet(&model, config);
    let svg = render_packet(&model, &laid, config, &theme, id);
    Ok(Rendered { svg, warnings })
}
