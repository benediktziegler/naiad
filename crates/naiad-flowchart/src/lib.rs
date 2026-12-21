//! Flowcharts for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-flowchart`).
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. Parts of the upstream
//! flowchart are themselves based on Pele, Copyright (c) 2026 kepano, MIT License. See
//! `THIRD_PARTY_NOTICES` at the repository root.

pub mod ascii;
mod lexer;
mod model;
mod names;
mod parser;
pub mod render;
mod tokens;

pub use model::{Callback, ClassDef, Edge, FlowModel, LabelType, Link, Subgraph, Vertex};
pub use names::{SHAPE_GROUPS, is_valid_shape, shape_names};
pub use parser::{ParseOptions, detect, parse};
pub use render::{
    FlowLayout, FlowchartConfig, RenderContext, View, layout_flowchart, layout_flowchart_in,
    render_flowchart,
};

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as upstream's plugin names it.
pub const ID: &str = "flowchart";

/// Parses, lays out and renders a flowchart with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_flowchart::render_svg(
///     "flowchart TD\n  A[Start] --> B{Choice}",
///     &naiad_flowchart::FlowchartConfig::default(),
///     &TableMeasurer,
///     "flow",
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
    config: &FlowchartConfig,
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
    config: &FlowchartConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let options = ParseOptions {
        inherit_dir: config.inherit_dir,
        ..ParseOptions::with_limits(&theme.limits)
    };
    let (model, mut diagnostics) = parse(src, Some(pre), &options);
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::Parse { diagnostics });
    }
    let theme = Theme::with_tables(
        theme,
        &[&naiad_core::theme::tables::FLOWCHART],
        id,
        &mut diagnostics,
    );
    let mut warnings = diagnostics.clone();
    let laid = layout_flowchart(&model, config, &theme, measurer, &mut warnings).map_err(|e| {
        diagnostics.push(Diagnostic::error("LAYOUT_FAILED", e.0, Range::default()));
        Error::Parse {
            diagnostics: diagnostics.clone(),
        }
    })?;
    let ctx = RenderContext {
        theme: &theme,
        config,
        id,
        security_level: theme.security_level(),
        link_schemes: theme.link_schemes(),
        measurer,
    };
    let svg = render_flowchart(&model, &laid, &ctx, &mut warnings);
    Ok(Rendered { svg, warnings })
}

/// Parses a flowchart and draws it as text (upstream's `format: 'ascii'`), with the warnings.
/// `ascii` holds the resolved `ascii` options (charset, padding, width budget), and `layout`
/// the root `layout` option: text is always laid out with the built-in layered engine, so any
/// other name (`elk`, which `flowchart-elk` asks for by default) only warns.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, [`Error::Internal`] when
/// it cannot be laid out in cells.
pub fn render_ascii_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &FlowchartConfig,
    theme: &ThemeConfig,
    ascii: &naiad_core::ascii::AsciiOptions,
    layout: &str,
    id: &str,
) -> Result<naiad_core::ascii::TextRendered, Error> {
    let options = ParseOptions {
        inherit_dir: config.inherit_dir,
        ..ParseOptions::with_limits(&theme.limits)
    };
    let (model, mut diagnostics) = parse(src, Some(pre), &options);
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::Parse { diagnostics });
    }
    let theme = Theme::with_tables(
        theme,
        &[&naiad_core::theme::tables::FLOWCHART],
        id,
        &mut diagnostics,
    );
    // Upstream resolves the theme (and its warnings) before the diagram draws.
    diagnostics.extend(naiad_core::ascii::layout_warning(layout));
    let mut warnings = diagnostics;
    let title = pre.front_matter.as_ref().and_then(|f| f.title.as_deref());
    let text = ascii::ascii(&model, config, &theme, ascii, title, &mut warnings)
        .map_err(|e| Error::Internal { message: e.0 })?;
    Ok(naiad_core::ascii::TextRendered::new(text, warnings))
}
