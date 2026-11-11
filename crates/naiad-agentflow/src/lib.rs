//! Agentflow diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org): Mermaid 12's
//! `agentflow-beta`.
//!
//! **Experimental.** Mermaid 13 (`13.0.0-alpha.2`, the release naiad ports) has no agentflow
//! diagrams yet, so there is no upstream output to match byte for byte. This crate ports
//! Mermaid 12.3.0's: agentflow diagrams are a fork of flowcharts for describing agent
//! workflows (`flow … end` containers, `connector` declarations, `global … end` blocks, the
//! `-->`, `--x` and `-.-` links and a handful of shapes that say what each step is), read by
//! v12's agentflow grammar (its jison tables) into its agentflow DB, laid out by v12's dagre
//! wrapper ([`layout`]: flows laid out as graphs of their own, dagre on the rest) and drawn
//! as v12 draws it in naiad's v13 style. The tests check the parse model and the drawing's
//! geometry against Mermaid 12.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod config;
mod db;
mod edges;
mod label;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;
mod scene;
mod shapes;
mod tables;
mod url;

pub use config::{AgentflowConfig, AgentflowSection};
pub use db::{EDGE_LIMIT, NODE_LIMIT, SUBGRAPH_LIMIT};
pub use layout::{AgentflowLayout, DRAW_LIMIT, layout};
pub use model::{
    AgentflowData, AgentflowDiagnostic, AgentflowModel, Connector, EdgeData, LabelType, NodeData,
    Other,
};
pub use parser::{detect, parse};

/// The diagram id of `agentflow-beta`, as Mermaid names it.
pub const ID: &str = "agentflow";

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Error, Rendered, Severity};

/// Parses, lays out and renders an agentflow diagram with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_agentflow::render_svg(
///     "agentflow-beta\nflow Plan\n  a[Ask] --> b[Answer]\nend",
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

/// [`render_svg`] for a source that is already preprocessed, with the warnings. The first
/// warning is always `EXPERIMENTAL_DIAGRAM`.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, when the diagram is
/// larger than naiad draws (`NODE_LIMIT`, `EDGE_LIMIT`), and when Mermaid 12 could not draw
/// it either (`AGENTFLOW_LAYOUT`: an empty flow, a shape v12 does not know, …).
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &AgentflowConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let (model, mut diagnostics) = parse(src, Some(pre), config);
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    let model = match model {
        Some(m) if !diagnostics.iter().any(|d| d.severity == Severity::Error) => m,
        _ => return Err(Error::Parse { diagnostics }),
    };
    let theme = Theme::new(theme, id, &mut diagnostics);
    let mut warnings = diagnostics;
    warnings.insert(0, render::experimental());
    let family = theme.value("fontFamily");
    let laid = match layout(&model, config, measurer, &family, &config.look, id) {
        Ok(l) => l,
        Err(d) => {
            warnings.push(d);
            return Err(Error::Parse {
                diagnostics: warnings,
            });
        }
    };
    let svg = render::render_agentflow(
        &model,
        &laid,
        config.security_level,
        &theme,
        id,
        &mut warnings,
    );
    Ok(Rendered { svg, warnings })
}
