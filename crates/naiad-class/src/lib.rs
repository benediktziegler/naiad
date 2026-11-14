//! Class diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-class`).
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. Parts of the upstream
//! class diagram (its edge routes) are themselves based on Pele, Copyright (c) 2026 kepano,
//! MIT License. See `THIRD_PARTY_NOTICES` at the repository root.

mod config;
mod layout;
mod lexer;
mod member;
mod model;
mod parser;
mod render;
mod tokens;

pub use config::ClassConfig;
pub use layout::{ClassLayout, Prepared, class_title, layout_class};
pub use member::{ClassMember, member_display, parse_generic_types};
pub use model::{
    Callback, ClassModel, ClassNode, Interface, Namespace, NamespaceGroup, Note, Relation,
    RelationEnd, StyleClass, namespace_groups,
};
pub use parser::{ParseOptions, detect, parse};
pub use render::{RenderContext, render_class};

use naiad_core::preprocess::Preprocessed;
use naiad_core::svg::SecurityLevel;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as upstream's plugin names it.
pub const ID: &str = "class";

/// Parses, lays out and renders a class diagram with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_class::render_svg(
///     "classDiagram\n  Animal <|-- Duck",
///     &naiad_class::ClassConfig::default(),
///     &TableMeasurer,
///     "class",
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
    config: &ClassConfig,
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
    config: &ClassConfig,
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
        &[&naiad_core::theme::tables::CLASS],
        id,
        &mut diagnostics,
    );
    let mut warnings = diagnostics.clone();
    let laid = layout_class(&model, config, &theme, measurer, &mut warnings).map_err(|e| {
        diagnostics.push(Diagnostic::error("LAYOUT_FAILED", e.0, Range::default()));
        Error::Parse {
            diagnostics: diagnostics.clone(),
        }
    })?;
    let ctx = RenderContext {
        theme: &theme,
        config,
        id,
        security_level: SecurityLevel::Default,
        link_schemes: None,
    };
    let svg = render_class(&model, &laid, &ctx, &mut warnings);
    Ok(Rendered { svg, warnings })
}
