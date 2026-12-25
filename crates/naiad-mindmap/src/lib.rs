//! Mindmaps for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-mindmap`): a tree of nodes round a root, laid out on both sides of it.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod config;
mod icons;
mod layout;
mod lexer;
mod model;
mod outline;
mod parser;
mod render;
mod tokens;

pub use config::{MAX_NODE_WIDTH, MindmapConfig, PADDING};
pub use layout::{EdgeView, Engine, Frame, IconView, MindmapLayout, NodeView, layout_mindmap};
pub use model::{ColorBy, Icon, MINDMAP_SECTIONS, MindmapModel, Node, Shape, mindmap_sections};
pub use outline::{Arc, Bounds, Outline, arc_box, bang_outline, cloud_outline, outline_box};
pub use parser::{ParseOptions, detect, parse, parse_with};
pub use render::{ICON_NOT_RENDERED, render_mindmap};

use naiad_core::layout::GraphEngine;
use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig, tables};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as upstream's plugin names it.
pub const ID: &str = "mindmap";

/// A config value the layout could not use.
pub const MINDMAP_CONFIG_IGNORED: &str = "MINDMAP_CONFIG_IGNORED";

/// The engine a `layout` name lays a mindmap out with: the layered engine for `layered` and
/// `dagre`, the compass engine for `compass`, the swimlane engine for `swimlane` (with the
/// default tuning), else the tree (the default, its alias `cose-bilkent`, and the stand-in for
/// `tidy-tree`, which is not registered, ELK and unknown names).
pub fn engine_for(layout: Option<&str>) -> Engine {
    match layout {
        Some("layered" | "dagre" | "compass" | "swimlane" | "grid") => {
            Engine::Graph(GraphEngine::named(layout))
        }
        _ => Engine::Tree,
    }
}

/// Parses, lays out and renders a mindmap with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_mindmap::render_svg(
///     "mindmap\n  root((Root))\n    A[One]\n    B(Two)",
///     &naiad_mindmap::MindmapConfig::default(),
///     &TableMeasurer,
///     "ideas",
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

/// [`render_svg`] for a source that is already preprocessed, with the warnings, laid out
/// with the tree engine.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, and [`Error::Internal`]
/// when a length is not finite (upstream's `Cannot write the number Infinity into SVG`).
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &MindmapConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    render_with_engine(src, pre, config, theme, measurer, id, Engine::Tree)
}

/// [`render_preprocessed`] with the layout engine `layout` asks for ([`engine_for`]).
///
/// # Errors
///
/// As [`render_preprocessed`].
pub fn render_with_engine(
    src: &str,
    pre: &Preprocessed,
    config: &MindmapConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
    engine: Engine,
) -> Result<Rendered, Error> {
    let options = ParseOptions {
        color_by: config.color_by(),
        ..ParseOptions::with_limits(&theme.limits)
    };
    let (model, mut diagnostics) = parse_with(src, Some(pre), &options);
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::Parse { diagnostics });
    }
    let theme = Theme::with_tables(theme, &[&tables::MINDMAP], id, &mut diagnostics);
    let (padding, max_width, problems) = config.lengths();
    diagnostics.extend(
        problems
            .into_iter()
            .map(|m| Diagnostic::warning(MINDMAP_CONFIG_IGNORED, m, Range::default())),
    );
    let mut laid = layout_mindmap(&model, padding, max_width, &engine, &theme, measurer)
        .map_err(|e| e.into_error(diagnostics.clone()))?;
    diagnostics.extend(theme.inline().take());
    laid.laid.report(&mut diagnostics);
    if let Some(bad) = first_non_finite(&laid) {
        return Err(naiad_core::svg::non_finite_error(bad));
    }
    let (svg, icons) = render_mindmap(&model, &laid, &theme, config.use_max_width(), id);
    if let Some(message) = icons {
        // Through the inline spans: it is the render's icon warning.
        theme.inline().warn(Diagnostic::warning(
            ICON_NOT_RENDERED,
            message,
            Range::default(),
        ));
    }
    diagnostics.extend(theme.inline().take());
    Ok(Rendered {
        svg,
        warnings: diagnostics,
    })
}

/// The first number the SVG would write that is not finite, in writing order: the canvas,
/// then the edges, then the nodes.
fn first_non_finite(laid: &MindmapLayout) -> Option<f64> {
    let m = &laid.laid;
    let canvas = [m.width.ceil(), m.height.ceil()];
    let edges = m
        .edges
        .iter()
        .flat_map(|e| e.points.iter().flat_map(|p| [p.x, p.y]));
    let nodes = m.nodes.iter().flat_map(|n| [n.x, n.y]);
    let frames = laid
        .nodes
        .iter()
        .flat_map(|v| [v.frame.dx, v.frame.dy, v.frame.width, v.frame.height]);
    canvas
        .into_iter()
        .chain(edges)
        .chain(nodes)
        .chain(frames)
        .find(|v| !v.is_finite())
}
