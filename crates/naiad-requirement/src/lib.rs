//! Requirement diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-requirement`): requirements and elements as boxes of fields, joined
//! by relations such as `satisfies` or `contains`, in SVG and as text.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. Pele: Copyright (c) 2026
//! kepano, MIT License. See `THIRD_PARTY_NOTICES` at the repository root.

pub mod ascii;
mod builder;
mod config;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;
mod tokens;

pub use builder::{
    MAX_STYLE_COPIES, REQUIREMENT_DUPLICATE, REQUIREMENT_SHARED_NAME, REQUIREMENT_STYLE_DROPPED,
    REQUIREMENT_UNKNOWN_NODE,
};
pub use config::RequirementConfig;
pub use layout::{
    BoxView, Line, MarkerGeometry, Part, Prepared, RelationView, RequirementLayout,
    layout_requirement, prepare,
};
pub use model::{BoxFields, Relation, ReqBox, RequirementClass, RequirementModel};
pub use parser::{ParseOptions, detect, parse};
pub use render::{RenderContext, render_requirement};

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as upstream's plugin names it.
pub const ID: &str = "requirement";

/// Parses, lays out and renders a requirement diagram with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_requirement::render_svg(
///     "requirementDiagram\nrequirement r {\nid: 1\n}\nelement e {\ntype: code\n}\ne - satisfies -> r",
///     &naiad_requirement::RequirementConfig::default(),
///     &TableMeasurer,
///     "req",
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
    config: &RequirementConfig,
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

/// Parses with `pre`'s diagnostics first; fails on any error, and on a model past the
/// style-copy limit (`LAYOUT_LIMIT`, before anything is measured).
fn parsed(
    src: &str,
    pre: &Preprocessed,
    theme: &ThemeConfig,
) -> Result<(RequirementModel, Vec<Diagnostic>), Error> {
    let options = ParseOptions {
        max_nodes: theme.limits.max_nodes,
        max_edges: theme.limits.max_edges,
        ..ParseOptions::default()
    };
    let (model, mut diagnostics) = parse(src, Some(pre), &options);
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::Parse { diagnostics });
    }
    if let Some(message) = &model.style_copies {
        diagnostics.push(Diagnostic::error(
            "LAYOUT_LIMIT",
            message.clone(),
            Range::default(),
        ));
        return Err(Error::Parse { diagnostics });
    }
    Ok((model, diagnostics))
}

/// [`render_svg`] for a source that is already preprocessed, with the warnings.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, or the styling passes
/// the style-copy limit.
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &RequirementConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let (model, mut diagnostics) = parsed(src, pre, theme)?;
    let theme = Theme::with_tables(
        theme,
        &[&naiad_core::theme::tables::REQUIREMENT],
        id,
        &mut diagnostics,
    );
    let mut warnings = diagnostics.clone();
    let laid = layout_requirement(
        &model,
        &theme,
        measurer,
        config.curve.as_deref(),
        &mut warnings,
    )
    .map_err(|e| {
        diagnostics.push(Diagnostic::error("LAYOUT_FAILED", e.0, Range::default()));
        Error::Parse {
            diagnostics: diagnostics.clone(),
        }
    })?;
    let ctx = RenderContext {
        theme: &theme,
        use_max_width: config.use_max_width,
        id,
    };
    let svg = render_requirement(&model, &laid, &ctx);
    Ok(Rendered { svg, warnings })
}

/// Parses a requirement diagram and draws it as text (upstream's `format: 'ascii'`), with
/// the warnings. `ascii` holds the resolved `ascii` options; `layout` is the resolved
/// `layout` option, which text output does not use (it warns when it is not a built-in one).
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, [`Error::Internal`] when
/// the layout fails or the drawing is too large to draw as text.
pub fn render_ascii_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &RequirementConfig,
    theme: &ThemeConfig,
    ascii: &naiad_core::ascii::AsciiOptions,
    layout: &str,
    id: &str,
) -> Result<naiad_core::ascii::TextRendered, Error> {
    let (model, mut diagnostics) = parsed(src, pre, theme)?;
    diagnostics.extend(naiad_core::ascii::layout_warning(layout));
    let theme = Theme::with_tables(
        theme,
        &[&naiad_core::theme::tables::REQUIREMENT],
        id,
        &mut diagnostics,
    );
    let mut warnings = diagnostics;
    let title = pre.front_matter.as_ref().and_then(|f| f.title.as_deref());
    let text = ascii::ascii(
        &model,
        &theme,
        ascii,
        config.curve.as_deref(),
        title,
        &mut warnings,
    )
    .map_err(|e| Error::Internal { message: e.0 })?;
    Ok(naiad_core::ascii::TextRendered::new(text, warnings))
}
