//! Use case diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-usecase`): actors, use cases, system boundaries, notes and JSON
//! tables joined by associations, includes, extends and generalizations, laid out with core's
//! graph layout, in SVG and as text.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. Pele: Copyright (c) 2026
//! kepano, MIT License. See `THIRD_PARTY_NOTICES` at the repository root.

pub mod ascii;
mod builder;
mod config;
mod json;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;
mod text;
mod tokens;

pub use builder::{
    USECASE_CONFLICT, USECASE_DUPLICATE_ID, USECASE_INVALID_ELEMENT, USECASE_INVALID_JSON,
    USECASE_INVALID_METADATA, USECASE_INVALID_NOTE, USECASE_INVALID_RELATION,
    USECASE_UNCLOSED_ACC_DESCR, USECASE_UNCLOSED_BOUNDARY, USECASE_UNCLOSED_JSON,
    USECASE_UNCLOSED_MARKDOWN, USECASE_UNCLOSED_STEREOTYPE, USECASE_UNDECLARED_CLASS,
    USECASE_UNRESOLVED,
};
pub use config::{ConfigFont, LayoutConfig, USECASE_CONFIG_IGNORED, UsecaseConfig};
pub use json::{DEPTH_LIMIT, Json};
pub use layout::{
    BoundaryView, EdgeKind, EdgeView, Marker, NodeKind, NodeView, Prepared, USECASE_STYLE_IGNORED,
    UsecaseLayout, layout_usecase, usecase_labels,
};
pub use model::{
    Actor, Boundary, ClassDef, JsonRow, JsonTable, LabelType, Note, Relationship, UseCase,
    UsecaseModel,
};
pub use parser::{detect, parse, parse_with_limits};
pub use render::{ICON_NOT_RENDERED, RenderContext, render_usecase};

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, upstream's plugin id.
pub const ID: &str = "usecase";

/// Parses, lays out and renders a use case diagram with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_usecase::render_svg(
///     "usecase-beta\nactor Clerk\nClerk --> Refund",
///     &naiad_usecase::UsecaseConfig::default(),
///     &TableMeasurer,
///     "uc",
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
    config: &UsecaseConfig,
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

/// Parses with `pre`'s diagnostics first; fails on any error.
fn parsed(
    src: &str,
    pre: &Preprocessed,
    theme: &ThemeConfig,
) -> Result<(UsecaseModel, Vec<Diagnostic>), Error> {
    let (model, mut diagnostics) = parser::parse_with_limits(src, Some(pre), &theme.limits);
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::Parse { diagnostics });
    }
    Ok((model, diagnostics))
}

/// [`render_svg`] for a source that is already preprocessed, with the warnings.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, or the layout fails.
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &UsecaseConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let (model, mut diagnostics) = parsed(src, pre, theme)?;
    let theme = Theme::with_tables(
        theme,
        &[&naiad_core::theme::tables::USECASE],
        id,
        &mut diagnostics,
    );
    let mut warnings = diagnostics.clone();
    let laid = layout_usecase(&model, config, &theme, measurer, &mut warnings).map_err(|e| {
        diagnostics.push(Diagnostic::error("LAYOUT_FAILED", e.0, Range::default()));
        Error::Parse {
            diagnostics: diagnostics.clone(),
        }
    })?;
    let ctx = RenderContext {
        theme: &theme,
        id,
        measurer,
    };
    let svg = render_usecase(&model, &laid, &ctx, &mut warnings);
    Ok(Rendered { svg, warnings })
}

/// Parses a use case diagram and draws it as text (upstream's `format: 'ascii'`), with the
/// warnings. `ascii` holds the resolved `ascii` options; `layout` is the resolved `layout`
/// option, which text output does not use (it warns when it is not a built-in one).
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, [`Error::Internal`] when
/// the layout fails or the drawing is too large to draw as text.
pub fn render_ascii_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &UsecaseConfig,
    theme: &ThemeConfig,
    ascii: &naiad_core::ascii::AsciiOptions,
    layout: &str,
    id: &str,
) -> Result<naiad_core::ascii::TextRendered, Error> {
    let (model, mut diagnostics) = parsed(src, pre, theme)?;
    let theme = Theme::with_tables(
        theme,
        &[&naiad_core::theme::tables::USECASE],
        id,
        &mut diagnostics,
    );
    // Upstream resolves the theme (and its warnings) before the diagram draws.
    diagnostics.extend(naiad_core::ascii::layout_warning(layout));
    let mut warnings = diagnostics;
    let text = ascii::ascii(&model, config, &theme, ascii, &mut warnings)
        .map_err(|e| Error::Internal { message: e.0 })?;
    Ok(naiad_core::ascii::TextRendered::new(text, warnings))
}
