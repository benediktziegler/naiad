//! Swimlane diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org): Mermaid 12's
//! `swimlane-beta`.
//!
//! **Experimental.** Mermaid 13 (`13.0.0-alpha.2`, the release naiad ports) has no swimlane
//! diagrams yet, so there is no upstream output to match byte for byte. This crate ports
//! Mermaid 12.3.0's: swimlane diagrams are flowcharts whose subgraphs are lanes, read by v12's
//! flowchart grammar (its jison tables) into its flowchart DB, and laid out by v12's swimlane
//! layout ([`layout`]: lanes, a layered layout, an orthogonal edge router and its clean-up
//! passes). Nodes are sized by drawing them as v12 does ([`shapes`], [`measure`]: v12's
//! flowchart shapes, with the outlines roughjs draws at roughness 0), and the diagram is drawn
//! as v12 draws it ([`paint`], [`edges`], [`line_jump`], [`steps`]) in naiad's v13 style. The
//! tests check the parse model, the node sizes, the layout and the drawing's geometry against
//! Mermaid 12.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod config;
mod db;
pub mod edges;
mod label;
pub mod layout;
mod lexer;
pub mod line_jump;
pub mod measure;
mod model;
pub mod paint;
mod parser;
mod render;
pub mod scene;
pub mod shapes;
pub mod steps;
mod tables;
mod url;

pub use config::{LineHops, SwimlaneConfig, SwimlaneSection};
pub use db::{EDGE_LIMIT, NODE_LIMIT, SUBGRAPH_LIMIT};
pub use model::{DroppedMember, EdgeData, LabelType, NodeData, Other, SwimlaneData, SwimlaneModel};
pub use parser::{detect, parse};

/// The diagram id of `swimlane-beta`, as Mermaid names it.
pub const ID: &str = "swimlane";

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Error, Rendered, Severity};

/// Parses, lays out and renders a swimlane diagram with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_swimlane::render_svg(
///     "swimlane-beta LR\nsubgraph Team\nA --> B\nend",
///     &naiad_swimlane::SwimlaneConfig::default(),
///     &TableMeasurer,
///     "sl",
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
    config: &SwimlaneConfig,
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
/// larger than naiad lays out (`LAYOUT_LIMIT`), and when Mermaid 12 could not draw it either
/// (`SWIMLANE_LAYOUT`: a shape v12 does not know, an edge its router leaves without a route).
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &SwimlaneConfig,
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
    let fail = |mut warnings: Vec<naiad_core::Diagnostic>, d: naiad_core::Diagnostic| {
        warnings.push(d);
        Err(Error::Parse {
            diagnostics: warnings,
        })
    };
    let mut layout = layout::build::from_model(&model, config.layout.clone());
    layout.look.clone_from(&config.look);
    layout::helpers::prepare(&mut layout);
    if let Err(d) = layout::check_size(&layout) {
        return fail(warnings, d);
    }
    let family = theme.value("fontFamily");
    let drawn = match measure::measure(&mut layout, &model, config, measurer, &family) {
        Ok(d) => d,
        Err(shape) => {
            let d = naiad_core::Diagnostic::error(
                "SWIMLANE_LAYOUT",
                format!("No such shape: {shape} (Mermaid 12 cannot draw it either)"),
                naiad_core::Range::default(),
            );
            return fail(warnings, d);
        }
    };
    layout::run_core(&mut layout);
    let painted = match paint::paint(&mut layout, drawn, &model, config, measurer, &family, id) {
        Ok(p) => p,
        Err(d) => return fail(warnings, d),
    };
    let svg = render::render_swimlane(
        &model,
        &painted,
        config.use_max_width,
        config.security_level,
        &theme,
        id,
        &mut warnings,
    );
    Ok(Rendered { svg, warnings })
}
