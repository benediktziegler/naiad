//! State diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-state`).
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. Parts of the upstream
//! state diagram (its transition routes) are themselves based on Pele, Copyright (c) 2026
//! kepano, MIT License. See `THIRD_PARTY_NOTICES` at the repository root.

mod config;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;
mod symbol_ends;
mod tokens;

pub use config::StateConfig;
pub use layout::{
    Divider, EdgeView, GroupView, NodeView, Prepared, Shape, StateLayout, StateLayoutError,
    layout_state, prepare,
};
pub use model::{Link, Note, Region, State, StateModel, StyleClass, Transition};
pub use parser::{ParseOptions, detect, parse};
pub use render::{RenderContext, render_state};

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as upstream's plugin names it.
pub const ID: &str = "state";

/// Parses, lays out and renders a state diagram with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_state::render_svg(
///     "stateDiagram-v2\n  [*] --> Idle\n  Idle --> [*]",
///     &naiad_state::StateConfig::default(),
///     &TableMeasurer,
///     "state",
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
    config: &StateConfig,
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
    config: &StateConfig,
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
        &[&naiad_core::theme::tables::STATE],
        id,
        &mut diagnostics,
    );
    let mut warnings = diagnostics.clone();
    let laid = layout_state(&model, config, &theme, measurer, &mut warnings).map_err(|e| {
        diagnostics.push(match e {
            // Upstream's `LIMIT` error for a stack overflow (core `asLimitError`).
            StateLayoutError::TooDeep => Diagnostic::error(
                "DEPTH_LIMIT",
                "The diagram is nested too deeply to draw.",
                Range::default(),
            ),
            StateLayoutError::Layout(e) => {
                Diagnostic::error("LAYOUT_FAILED", e.0, Range::default())
            }
        });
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
    let svg = render_state(&model, &laid, &ctx, &mut warnings);
    Ok(Rendered { svg, warnings })
}
