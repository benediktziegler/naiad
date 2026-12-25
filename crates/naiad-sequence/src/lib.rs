//! Sequence diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-sequence`).
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

pub mod ascii;
mod config;
mod layout;
mod lexer;
mod model;
mod normalise;
mod parser;
mod render;
mod tokens;

pub use config::SequenceConfig;
pub use layout::{SequenceLayout, layout_sequence};
pub use model::{
    MessageStmt, NoteStmt, PARTICIPANT_KINDS, Participant, Section, SeqBox, SequenceModel,
    Statement,
};
pub use parser::{ParseOptions, detect, parse};
pub use render::{RenderContext, render_sequence};

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Error, Rendered, Severity};

/// The diagram id, as upstream's plugin names it.
pub const ID: &str = "sequence";

/// Parses, lays out and renders a sequence diagram with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_sequence::render_svg(
///     "sequenceDiagram\n  Alice->>Bob: Hello",
///     &naiad_sequence::SequenceConfig::default(),
///     &TableMeasurer,
///     "seq",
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
    config: &SequenceConfig,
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
    config: &SequenceConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let (model, mut diagnostics) = parse(src, Some(pre), &ParseOptions::with_limits(&theme.limits));
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::Parse { diagnostics });
    }
    let theme = Theme::with_tables(
        theme,
        &[&naiad_core::theme::tables::SEQUENCE],
        id,
        &mut diagnostics,
    );
    let mut warnings = diagnostics;
    let laid = layout_sequence(
        &model,
        config,
        &theme,
        measurer,
        &naiad_core::layout::units::PX_PROFILE,
        &mut warnings,
    );
    let ctx = RenderContext {
        theme: &theme,
        config,
        id,
    };
    let svg = render_sequence(&model, &laid, &ctx, &mut warnings);
    Ok(Rendered { svg, warnings })
}

/// Parses a sequence diagram and draws it as text (upstream's `format: 'ascii'`), with the
/// warnings. `ascii` holds the resolved `ascii` options: the charset and padding. The width
/// budget does not change a sequence layout; the facade warns `ASCII_TOO_WIDE`.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, [`Error::Internal`] when
/// the drawing is too large to draw as text.
pub fn render_ascii_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &SequenceConfig,
    theme: &ThemeConfig,
    ascii: &naiad_core::ascii::AsciiOptions,
    id: &str,
) -> Result<naiad_core::ascii::TextRendered, Error> {
    let (model, mut diagnostics) = parse(src, Some(pre), &ParseOptions::with_limits(&theme.limits));
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::Parse { diagnostics });
    }
    let theme = Theme::with_tables(
        theme,
        &[&naiad_core::theme::tables::SEQUENCE],
        id,
        &mut diagnostics,
    );
    let mut warnings = diagnostics;
    let title = pre.front_matter.as_ref().and_then(|f| f.title.as_deref());
    let text = ascii::ascii(&model, config, &theme, ascii, title, &mut warnings)
        .map_err(|e| Error::Internal { message: e.message })?;
    Ok(naiad_core::ascii::TextRendered::new(text, warnings))
}
