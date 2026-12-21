//! Agentflows for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-agentflow`): tasks, tools, inputs, decisions, reference documents and
//! actions in flows, laid out with core's graph layout, in SVG and as text.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. Parts of the upstream
//! agentflow are based on Pele, Copyright (c) 2026 kepano, MIT License. See
//! `THIRD_PARTY_NOTICES` at the repository root.

pub mod ascii;
mod config;
mod containment;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;
mod shapes;
mod source;
mod tokens;
mod trailing_commas;

pub use config::{AGENTFLOW_CONFIG_INVALID, AgentflowConfig, AgentflowSection};
pub use layout::{
    AgentflowLayout, EdgeView, GroupView, Prepared, View, layout_agentflow, layout_agentflow_in,
};
pub use model::{AgentflowModel, Callback, ClassDef, Edge, Finding, Flow, LabelType, Link, Vertex};
pub use parser::{ParseOptions, detect, parse};
pub use render::{RenderContext, render_agentflow};

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, upstream's plugin id.
pub const ID: &str = "agentflow";

/// Parses, lays out and renders an agentflow with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_agentflow::render_svg(
///     "agentflow-beta\n  a[Plan] --> b[Act]",
///     &naiad_agentflow::AgentflowConfig::default(),
///     &TableMeasurer,
///     "af",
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
    config: &AgentflowConfig,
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
    config: &AgentflowConfig,
    theme: &ThemeConfig,
) -> Result<(AgentflowModel, Vec<Diagnostic>), Error> {
    let defaults = ParseOptions::with_limits(&theme.limits);
    let options = ParseOptions {
        inherit_dir: config.inherit_dir,
        max_text_size: config
            .max_text_size
            .map_or(defaults.max_text_size, naiad_core::limits::count),
        ..defaults
    };
    let (model, mut diagnostics) = parse(src, Some(pre), &options);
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
    config: &AgentflowConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let (model, mut diagnostics) = parsed(src, pre, config, theme)?;
    let theme = Theme::with_tables(
        theme,
        &[&naiad_core::theme::tables::AGENTFLOW],
        id,
        &mut diagnostics,
    );
    let mut warnings = diagnostics.clone();
    let laid = layout_agentflow(&model, config, &theme, measurer, &mut warnings).map_err(|e| {
        diagnostics.push(Diagnostic::error("LAYOUT_FAILED", e.0, Range::default()));
        Error::Parse {
            diagnostics: diagnostics.clone(),
        }
    })?;
    let ctx = RenderContext {
        theme: &theme,
        config,
        id,
        measurer,
    };
    let svg = render_agentflow(&model, &laid, &ctx, &mut warnings);
    Ok(Rendered { svg, warnings })
}

/// Parses an agentflow and draws it as text (upstream's `format: 'ascii'`), with the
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
    config: &AgentflowConfig,
    theme: &ThemeConfig,
    ascii: &naiad_core::ascii::AsciiOptions,
    layout: &str,
    id: &str,
) -> Result<naiad_core::ascii::TextRendered, Error> {
    let (model, mut diagnostics) = parsed(src, pre, config, theme)?;
    let theme = Theme::with_tables(
        theme,
        &[&naiad_core::theme::tables::AGENTFLOW],
        id,
        &mut diagnostics,
    );
    // Upstream resolves the theme (and its warnings) before the diagram draws.
    diagnostics.extend(naiad_core::ascii::layout_warning(layout));
    let mut warnings = diagnostics;
    let title = model.title.clone();
    let text = ascii::ascii(
        &model,
        config,
        &theme,
        ascii,
        title.as_deref(),
        &mut warnings,
    )
    .map_err(|e| Error::Internal { message: e.0 })?;
    Ok(naiad_core::ascii::TextRendered::new(text, warnings))
}
