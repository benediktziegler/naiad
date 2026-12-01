//! Git graphs for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-gitgraph`): commits on branches, with merges, cherry-picks and tags,
//! drawn left to right, top to bottom or bottom to top.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod build;
mod config;
mod convert;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;
mod tokens;

pub use config::{
    DIAGRAM_PADDING, GIT_CONFIG_IGNORED, GitGraphConfig, Ignored, Settings, TITLE_TOP_MARGIN,
};
pub use layout::{
    Arrow, ArrowMetrics, AxisMetrics, BranchLabel, BranchLabelMetrics, Cmd, CommitLabel,
    CommitLabelMetrics, CommonMetrics, Fonts, GIT_METRICS, Geometry, GitLayout, Lane, Line,
    Metrics, PlacedCommit, Point, Rect, Tag, TagMetrics, Text, Transform, apply, fonts_of,
    layout_git_graph,
};
pub use model::{Branch, Commit, CommitType, Direction, GitGraphModel};
pub use parser::{ParseOptions, detect, parse};
pub use render::render_git_graph;

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig, tables};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as upstream's plugin names it.
pub const ID: &str = "gitGraph";

/// Parses, lays out and renders a git graph with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_gitgraph::render_svg(
///     "gitGraph\n  commit\n  branch develop\n  commit\n  checkout main\n  merge develop",
///     &naiad_gitgraph::GitGraphConfig::default(),
///     &TableMeasurer,
///     "git",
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
    config: &GitGraphConfig,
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
/// [`Error::Parse`] when the source or its preprocessing has errors, and [`Error::Internal`]
/// when a length is not finite (upstream's `Cannot write the number Infinity into SVG`).
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &GitGraphConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let options = ParseOptions {
        max_nodes: theme.limits.max_nodes,
        ..config.parse_options()
    };
    let (model, mut diagnostics) = parse(src, Some(pre), &options);
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::Parse { diagnostics });
    }
    let theme = Theme::with_tables(theme, &[&tables::GITGRAPH], id, &mut diagnostics);
    let (settings, ignored) = config.settings();
    diagnostics.extend(
        ignored
            .into_iter()
            .map(|i| Diagnostic::warning(GIT_CONFIG_IGNORED, i.message, Range::default())),
    );
    let laid = layout_git_graph(&model, settings, &theme, measurer);
    if let Some(bad) = laid.first_non_finite() {
        return Err(naiad_core::svg::non_finite_error(bad));
    }
    let svg = render_git_graph(&model, &laid, &theme, config.use_max_width(), id);
    Ok(Rendered {
        svg,
        warnings: diagnostics,
    })
}
