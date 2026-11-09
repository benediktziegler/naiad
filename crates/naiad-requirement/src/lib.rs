//! Requirement diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org).
//!
//! **Experimental.** Mermaid 13 (`13.0.0-alpha.1`, the release naiad ports) has no requirement
//! diagram yet, so there is no upstream output to match byte for byte. This crate ports
//! Mermaid 12.3.0's requirement diagram (its jison grammar, run from its own LALR tables, the
//! DB, the `requirementBox` shape, dagre's layout as dagre-d3-es does it, and the edges' paths
//! and labels) and draws it in Mermaid 13's SVG style. The tests check the parse model and the
//! geometry against Mermaid 12; the SVG itself is naiad's own and may change when Mermaid 13
//! ships its requirement diagram.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. dagre and graphlib:
//! Copyright (c) 2012-2014 Chris Pettitt; dagre-d3-es: Copyright (c) 2022-2024 Thibaut
//! Lassalle, David Newell, Alois Klink, Sidharth Vinod and dagre-es contributors; MIT License.
//! d3: Copyright 2010-2026 Mike Bostock, ISC License. jison: Copyright (c) 2009-2014 Zachary
//! Carter, MIT License. See `THIRD_PARTY_NOTICES` at the repository root.

mod config;
mod label;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;
mod tables;

pub use config::{MAX_SPACING, RequirementConfig};
pub use label::{FONT_SIZE, LINE_HEIGHT, Label};
pub use layout::{
    BoxDraw, BoxLabel, EdgeDraw, EdgeLabelDraw, NodeDraw, RequirementLayout, TitleDraw,
    layout_requirement,
};
pub use model::{Class, Element, Relation, Requirement, RequirementModel};
pub use parser::{EDGE_LIMIT, NODE_LIMIT, detect, parse};
pub use render::{RenderContext, render_requirement};

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Error, Rendered, Severity};

/// The diagram id, as Mermaid names it.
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
///     "reqs",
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

/// [`render_svg`] for a source that is already preprocessed, with the warnings. The first
/// warning is always `EXPERIMENTAL_DIAGRAM`.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, and when Mermaid 12
/// could not draw the diagram either: a relationship with a box that does not exist
/// (`REQUIREMENT_UNKNOWN_BOX`) or a layout dagre cannot finish (`REQUIREMENT_LAYOUT`).
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &RequirementConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let (model, mut diagnostics) = parse(src, Some(pre));
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    let model = match model {
        Some(m) if !diagnostics.iter().any(|d| d.severity == Severity::Error) => m,
        _ => return Err(Error::Parse { diagnostics }),
    };
    let theme = Theme::new(theme, id, &mut diagnostics);
    let mut warnings = diagnostics;
    warnings.insert(0, render::experimental());
    let family = theme.value("fontFamily");
    let laid = match layout_requirement(&model, config, measurer, &family) {
        Ok(l) => l,
        Err(d) => {
            warnings.push(d);
            return Err(Error::Parse {
                diagnostics: warnings,
            });
        }
    };
    let ctx = RenderContext {
        theme: &theme,
        config,
        id,
        measurer,
    };
    let svg = render_requirement(&model, &laid, &ctx, &mut warnings);
    Ok(Rendered { svg, warnings })
}
