//! Architecture diagrams for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-architecture`): services, junctions and groups joined by edges that
//! name the sides they meet, laid out on a grid by core's `compass` engine.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod builtins;
mod config;
mod convert;
mod layout;
mod lexer;
mod model;
mod normalise;
mod parser;
mod render;
mod tokens;

pub use builtins::BUILTIN_PACK;
pub use config::{ArchitectureConfig, ICON_SIZE, PADDING};
pub use layout::{
    ArchitectureLayout, EdgeView, GroupView, METRICS, Metrics, NodeKind, NodeView, Sizes,
    layout_architecture, sizes,
};
pub use model::{
    AlignDirection, Alignment, ArchitectureModel, Edge, Group, Junction, Service, Side,
};
pub use normalise::{
    ARCHITECTURE_ALIGN_MEMBER, ARCHITECTURE_ALIGN_REPEAT, ARCHITECTURE_ALIGN_SHORT,
    ARCHITECTURE_DUPLICATE_ID, ARCHITECTURE_GROUP_EDGE_END, ARCHITECTURE_GROUP_EDGE_SAME_GROUP,
    ARCHITECTURE_GROUP_EDGE_UNGROUPED, ARCHITECTURE_PARENT_NOT_GROUP, ARCHITECTURE_SELF_PARENT,
    ARCHITECTURE_UNKNOWN_ID, ARCHITECTURE_UNKNOWN_PARENT,
};
pub use parser::{detect, parse};
pub use render::{
    ARCHITECTURE_ARROW_SHRUNK, ARCHITECTURE_EDGE_NOT_DRAWN, ICON_NOT_RENDERED, render_architecture,
};

use naiad_core::layout::GraphEngine;
use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig, tables};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as upstream's plugin names it.
pub const ID: &str = "architecture";

/// `architecture.iconSize` or `architecture.padding` is not a number from 0 up to 10000.
pub const ARCHITECTURE_CONFIG_IGNORED: &str = "ARCHITECTURE_CONFIG_IGNORED";

/// The engine a `layout` name lays an architecture diagram out with: the layered engine for
/// `layered` and `dagre`, the swimlane engine for `swimlane` (with the default tuning), else
/// `compass` (the default, and the stand-in for ELK and unknown
/// names).
pub fn engine_for(layout: Option<&str>) -> GraphEngine {
    match layout {
        Some("layered" | "dagre") => GraphEngine::Layered,
        Some("swimlane") => GraphEngine::Swimlane(naiad_core::layout::swimlane::Tuning::default()),
        _ => GraphEngine::Compass,
    }
}

/// Parses, lays out and renders an architecture diagram with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_architecture::render_svg(
///     "architecture-beta\n  service db(database)[Database]\n  service api(server)[API]\n  db:L -- R:api",
///     &naiad_architecture::ArchitectureConfig::default(),
///     &TableMeasurer,
///     "arch",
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
    config: &ArchitectureConfig,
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
/// with `compass`.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, and [`Error::Internal`]
/// when a length is not finite (upstream's `Cannot write the number Infinity into SVG`).
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &ArchitectureConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    render_with_engine(src, pre, config, theme, measurer, id, GraphEngine::Compass)
}

/// [`render_preprocessed`] with the layout engine `layout` asks for ([`engine_for`]).
///
/// # Errors
///
/// As [`render_preprocessed`].
pub fn render_with_engine(
    src: &str,
    pre: &Preprocessed,
    config: &ArchitectureConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
    engine: GraphEngine,
) -> Result<Rendered, Error> {
    let (model, mut diagnostics) = parse(src, Some(pre));
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::Parse { diagnostics });
    }
    let (icon_size, padding) = config.lengths(&mut diagnostics);
    let theme = Theme::with_tables(theme, &[&tables::ARCHITECTURE], id, &mut diagnostics);
    let laid =
        layout_architecture(&model, icon_size, padding, engine, &theme, measurer).map_err(|e| {
            Error::Internal {
                message: e.to_string(),
            }
        })?;
    if let Some(bad) = first_non_finite(&laid) {
        return Err(naiad_core::svg::non_finite_error(bad));
    }
    let (svg, warnings) =
        render_architecture(&model, &laid, &theme, measurer, config.use_max_width, id);
    diagnostics.extend(
        warnings
            .into_iter()
            .map(|(code, message)| Diagnostic::warning(code, message, Range::default())),
    );
    Ok(Rendered {
        svg,
        warnings: diagnostics,
    })
}

/// The first length of the layout that is not finite.
fn first_non_finite(laid: &ArchitectureLayout) -> Option<f64> {
    let m = &laid.laid;
    [m.width, m.height]
        .into_iter()
        .chain(m.nodes.iter().flat_map(|n| [n.x, n.y, n.width, n.height]))
        .chain(
            m.edges
                .iter()
                .flat_map(|e| e.points.iter().flat_map(|p| [p.x, p.y])),
        )
        .chain(
            m.groups
                .iter()
                .flat_map(|g| [g.x, g.y, g.width, g.height, g.title.x, g.title.y]),
        )
        .find(|v| !v.is_finite())
}
