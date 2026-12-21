// Ported from @mermaid-js/diagram-zenuml 13.0.0, `src/index.ts` and `src/plugin.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! ZenUML sequence diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-zenuml`): a `zenuml` diagram of participants, messages, calls, returns,
//! fragments, refs, dividers, groups and comments, drawn as SVG.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod config;
mod emoji;
mod fragments;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;
mod tokens;
mod values;

pub use config::ZenumlConfig;
pub use model::*;
pub use parser::{
    ZENUML_DUPLICATE_STARTER, ZENUML_INCOMPLETE, ZENUML_INVALID_GROUP_COLOR, ZENUML_INVALID_WIDTH,
    ZENUML_PARSE, ZENUML_UNCLOSED_BLOCK, ZENUML_UNEXPECTED_CLOSER, parse,
};

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig, tables};
use naiad_core::{Diagnostic, Error, Rendered, Severity};

/// The diagram id, as upstream's plugin names it.
pub const ID: &str = "zenuml";

/// Parses, lays out and renders a ZenUML diagram with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_zenuml::render_svg(
///     "zenuml\nAlice->Bob: Hello\nBob-->Alice: Hi",
///     &naiad_zenuml::ZenumlConfig::default(),
///     &TableMeasurer,
///     "doc",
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
    config: &ZenumlConfig,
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
    config: &ZenumlConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let (model, mut diagnostics) = parse(src, Some(pre), &theme.limits);
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    if diagnostics
        .iter()
        .any(|d: &Diagnostic| d.severity == Severity::Error)
    {
        return Err(Error::Parse { diagnostics });
    }
    // Upstream draws each participant's shape from its kind, and an inherited kind has none.
    if model.participants.iter().any(|p| p.inherited_kind) {
        return Err(Error::Internal {
            message: "SHAPE_DRAWERS[p.kind] is not a function".to_owned(),
        });
    }
    let theme = Theme::with_tables(theme, &[&tables::ZENUML], id, &mut diagnostics);
    let ctx = layout::Ctx::new(&theme, measurer);
    let (laid, metrics) = match layout::layout_zenuml(&model, config, &ctx) {
        Ok(laid) => laid,
        Err(layout::LayoutError::TooMuchWork) => {
            diagnostics.push(Diagnostic::error(
                "LAYOUT_LIMIT",
                "The diagram is too large to lay out: naiad stops the layout after a bounded \
                 amount of work.",
                naiad_core::Range::default(),
            ));
            return Err(Error::Parse { diagnostics });
        }
        Err(layout::LayoutError::Limit(d)) => {
            diagnostics.push(d);
            return Err(Error::Parse { diagnostics });
        }
    };
    let mut warnings = diagnostics;
    warnings.extend(theme.inline().take());
    let svg = render::render(&model, &laid, &metrics, config, &theme, id, &mut warnings);
    Ok(Rendered { svg, warnings })
}
