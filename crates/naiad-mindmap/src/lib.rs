//! Mindmaps for naiad, a Rust port of [Mermaid](https://mermaid.js.org).
//!
//! **Experimental.** Mermaid 13 ships a mindmap of its own since `13.0.0-alpha.2`
//! (`@mermaid-js/diagram-mindmap`), a rewrite that draws differently. Until naiad ports it, this
//! crate draws Mermaid 12's, so there is no upstream output to match byte for byte. This crate
//! ports Mermaid 12.3.0's mindmap (its jison grammar, run from its own LALR tables, the DB, the
//! node shapes and labels, read as markdown with `naiad_marked`, and the cose-bilkent layout v12
//! runs through cytoscape) and draws it in Mermaid 13's SVG style. The tests check the parse model
//! and the geometry against Mermaid 12; the SVG itself is naiad's own.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. cytoscape and
//! cytoscape-cose-bilkent: Copyright (c) 2016 - present, The Cytoscape Consortium, MIT
//! License. cose-base and layout-base: Copyright (c) 2019 - present, iVis@Bilkent, MIT
//! License. d3: Copyright 2010-2026 Mike Bostock, ISC License. jison: Copyright (c) 2009-2014
//! Zachary Carter, MIT License. ts-dedent: Copyright (c) 2018 Tamino Martinius, MIT License.
//! See `THIRD_PARTY_NOTICES` at the repository root.

mod config;
mod cose;
mod geometry;
mod label;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;
mod tables;

pub use config::{ColorBy, MAX_SIZE, MindmapConfig};
pub use geometry::BBox;
pub use label::{Run, TextBlock};
pub use layout::{
    EdgeLayout, Fonts, MAX_SECTIONS, MindmapLayout, NodeLayout, Shape, layout_mindmap,
};
pub use model::{MindmapModel, MindmapNode, NodeType};
pub use parser::{DEPTH_LIMIT, NODE_LIMIT, detect, parse};
pub use render::render_mindmap;

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as Mermaid names it.
pub const ID: &str = "mindmap";

/// Parses, lays out and renders a mindmap with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_mindmap::render_svg(
///     "mindmap\n  root((Plans))\n    Garden\n    Kitchen",
///     &naiad_mindmap::MindmapConfig::default(),
///     &TableMeasurer,
///     "plans",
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
    config: &MindmapConfig,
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
/// [`Error::Parse`] when the source or its preprocessing has errors.
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &MindmapConfig,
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
    warnings.insert(
        0,
        Diagnostic::warning(
            "EXPERIMENTAL_DIAGRAM",
            "Mindmaps are experimental: naiad has not ported Mermaid 13's yet, so it draws Mermaid \
             12's mindmap in its own style, which may change.",
            Range::default(),
        ),
    );
    for key in &config.refused {
        warnings.push(Diagnostic::warning(
            "MINDMAP_CONFIG_IGNORED",
            format!("The option {key} has an invalid value and was ignored."),
            Range::default(),
        ));
    }
    let family = theme.value("fontFamily");
    let fonts = Fonts {
        measurer,
        family: &family,
        size: theme.number("fontSize"),
        radius: theme.number("radius"),
        redux: theme.name().contains("redux"),
    };
    let laid = layout_mindmap(&model, config, &fonts);
    let svg = render_mindmap(&model, &laid, config, &theme, id);
    Ok(Rendered { svg, warnings })
}
