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
pub use parser::{detect, parse, parse_with_limits};
pub use render::{
    ARCHITECTURE_ARROW_SHRUNK, ARCHITECTURE_EDGE_NOT_DRAWN, ICON_NOT_RENDERED, render_architecture,
};

use naiad_core::layout::GraphEngine;
use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig, tables};
use naiad_core::{Diagnostic, Error, Rendered, Severity};

/// The diagram id, as upstream's plugin names it.
pub const ID: &str = "architecture";

/// The `architecture` section sets a key v13 reads nowhere (#1222, D763): one of the six fcose
/// settings, `fontSize` (D507) or `useWidth`. One per render, naming every set key.
pub const ARCHITECTURE_SETTINGS_IGNORED: &str = "ARCHITECTURE_SETTINGS_IGNORED";
/// `architecture.iconSize` or `architecture.padding` is not a number from 0 up to 10000.
pub const ARCHITECTURE_CONFIG_IGNORED: &str = "ARCHITECTURE_CONFIG_IGNORED";

/// `layout` names `layered` or `dagre`, which do not honour the sides edges name, `{group}` on
/// an edge end or `align`.
pub const ARCHITECTURE_PLACEMENT_IGNORED: &str = "ARCHITECTURE_PLACEMENT_IGNORED";

/// The engine a `layout` name lays an architecture diagram out with: the layered engine for
/// `layered` and `dagre`, the swimlane and grid engines for `swimlane` and `grid` (with the
/// default tuning and settings), else `compass` (the default, and the stand-in for ELK and
/// unknown names).
pub fn engine_for(layout: Option<&str>) -> GraphEngine {
    match layout {
        Some("layered" | "dagre" | "swimlane" | "grid") => GraphEngine::named(layout),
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
    render_with_layout(src, pre, config, theme, measurer, id, engine, None)
}

/// The `layered`, `dagre` and `grid` layouts, which place services by their own rules.
fn flow_engine(layout: Option<&str>) -> bool {
    matches!(layout, Some("layered" | "dagre" | "grid"))
}

/// What a flow engine leaves out of the graph's placement, as one
/// [`ARCHITECTURE_PLACEMENT_IGNORED`] warning; none for another engine.
fn placement_ignored(model: &ArchitectureModel, layout: Option<&str>) -> Option<Diagnostic> {
    let name = layout.filter(|l| flow_engine(Some(l)))?;
    let head = format!("Layout \"{name}\"");
    let mut parts = Vec::new();
    if !model.edges.is_empty() {
        parts.push(format!(
            "{head} does not place services on the sides their edges name (L, R, T, B); the sides only set where lines attach."
        ));
    }
    let mut also = Vec::new();
    if model.edges.iter().any(|e| e.lhs_group || e.rhs_group) {
        also.push("`{group}` on an edge end (the line meets the service, not the group border)");
    }
    if !model.alignments.is_empty() {
        also.push("`align` rows and columns");
    }
    if !also.is_empty() {
        let lead = if parts.is_empty() {
            head
        } else {
            "It also".to_owned()
        };
        parts.push(format!("{lead} ignores {}.", also.join(" and ")));
    }
    (!parts.is_empty()).then(|| {
        Diagnostic::warning(
            ARCHITECTURE_PLACEMENT_IGNORED,
            parts.join(" "),
            naiad_core::Range::default(),
        )
    })
}

/// [`render_with_engine`], naming the `layout` the engine came from, for the warning on what a
/// flow engine (`layered`, `dagre`, `grid`) leaves out.
///
/// # Errors
///
/// As [`render_preprocessed`].
#[allow(clippy::too_many_arguments)]
pub fn render_with_layout(
    src: &str,
    pre: &Preprocessed,
    config: &ArchitectureConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
    engine: GraphEngine,
    layout: Option<&str>,
) -> Result<Rendered, Error> {
    let (model, mut diagnostics) = parser::parse_with_limits(src, Some(pre), &theme.limits);
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::Parse { diagnostics });
    }
    let (icon_size, padding) = config.lengths(&mut diagnostics);
    diagnostics.extend(config.settings_ignored());
    let theme = Theme::with_tables(theme, &[&tables::ARCHITECTURE], id, &mut diagnostics);
    let laid = layout_architecture(&model, icon_size, padding, &engine, &theme, measurer);
    diagnostics.extend(theme.inline().take());
    diagnostics.extend(placement_ignored(&model, layout));
    let mut laid = laid.map_err(|e| e.into_error(diagnostics.clone()))?;
    laid.laid.report(&mut diagnostics);
    if let Some(bad) = first_non_finite(&laid) {
        return Err(naiad_core::svg::non_finite_error(bad));
    }
    let (svg, warnings) =
        render_architecture(&model, &laid, &theme, measurer, config.use_max_width, id);
    diagnostics.extend(warnings);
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
