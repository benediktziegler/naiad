//! Ishikawa (fishbone) diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-ishikawa`): an effect at the head of a spine, and its causes on bones
//! above and below it, each with its own causes along it.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod ascii;
mod config;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;
mod tokens;

pub use config::{DIAGRAM_PADDING, IshikawaConfig};
pub use layout::{
    Arrow, Bone, CauseLayout, Head, IshikawaLayout, Kind, Line, Pair, Placed, Point, Rect, Segment,
    SubCause, layout_ishikawa, metrics,
};
pub use model::{Cause, EFFECT_ID, Effect, IshikawaModel, upper};
pub use parser::{ISHIKAWA_EMPTY, ISHIKAWA_INDENT_CLAMPED, detect, parse, parse_with_limits};
pub use render::render_ishikawa;

use naiad_core::ascii::{AsciiOptions, TextRendered};
use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Diagnostic, Error, Rendered, Severity};

/// The diagram id, as upstream's plugin names it.
pub const ID: &str = "ishikawa";

/// Parses, lays out and renders an ishikawa diagram with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_ishikawa::render_svg(
///     "ishikawa\nLate delivery\n  People\n    Training\n  Process\n",
///     &naiad_ishikawa::IshikawaConfig::default(),
///     &TableMeasurer,
///     "fish",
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
    config: &IshikawaConfig,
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

/// Parses `src` and builds the render's theme; the warnings so far.
fn prepare(
    src: &str,
    pre: &Preprocessed,
    theme: &ThemeConfig,
    id: &str,
) -> Result<(IshikawaModel, Theme, Vec<Diagnostic>), Error> {
    let (model, mut diagnostics) = parser::parse_with_limits(src, Some(pre), &theme.limits);
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::Parse { diagnostics });
    }
    let theme = Theme::new(theme, id, &mut diagnostics);
    Ok((model, theme, diagnostics))
}

/// [`render_svg`] for a source that is already preprocessed, with the warnings.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, and [`Error::Internal`]
/// when a length is not finite (upstream's `Cannot write the number Infinity into SVG`).
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &IshikawaConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let (model, theme, mut warnings) = prepare(src, pre, theme, id)?;
    let family = theme.value("fontFamily");
    let laid = layout_ishikawa(
        &model,
        &family,
        theme.number("fontSize"),
        config.diagram_padding(),
        measurer,
        theme.inline(),
    );
    let b = laid.bounds;
    if let Some(bad) = [b.x, b.y, b.width.ceil(), b.height.ceil()]
        .into_iter()
        .find(|v| !v.is_finite())
    {
        return Err(naiad_core::svg::non_finite_error(bad));
    }
    warnings.extend(theme.inline().take());
    let svg = render_ishikawa(&model, &laid, &theme, config, id);
    Ok(Rendered { svg, warnings })
}

/// Parses an ishikawa diagram and draws it as text (upstream's `format: 'ascii'`), with the
/// warnings. `ascii` holds the resolved `ascii` options.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors.
pub fn render_ascii_preprocessed(
    src: &str,
    pre: &Preprocessed,
    theme: &ThemeConfig,
    ascii: &AsciiOptions,
    id: &str,
) -> Result<TextRendered, Error> {
    let (model, theme, mut warnings) = prepare(src, pre, theme, id)?;
    // Upstream lays the diagram out before its text hook runs (which does not read the
    // layout): the labels' inline spans warn in the layout's order.
    layout_ishikawa(
        &model,
        &theme.value("fontFamily"),
        theme.number("fontSize"),
        IshikawaConfig::default().diagram_padding(),
        &naiad_core::ascii::CellMeasurer,
        theme.inline(),
    );
    let (text, dropped) = ascii::ascii(&model, ascii, theme.inline());
    warnings.extend(theme.inline().take());
    warnings.extend(dropped);
    Ok(TextRendered::new(text, warnings))
}
