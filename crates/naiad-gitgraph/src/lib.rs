//! Git graphs for naiad, a Rust port of [Mermaid](https://mermaid.js.org).
//!
//! **Experimental.** Mermaid 13 ships a git graph of its own since `13.0.0-alpha.2`
//! (`@mermaid-js/diagram-gitgraph`), a rewrite that draws differently. Until naiad ports it, this
//! crate draws Mermaid 12's, so there is no upstream output to match byte for byte. This crate
//! ports Mermaid 12.3.0's git graph (its Langium grammar from `@mermaid-js/parser` 2.0.1, its DB
//! and its geometry) and draws it in Mermaid 13's SVG style. The tests check the parse model and
//! the geometry against Mermaid 12; the SVG itself is naiad's own.
//!
//! Where Mermaid 12 gives commits random ids (`<seq>-<7 hex digits>`), naiad's digits are
//! fixed, so the same source always draws the same graph.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See `THIRD_PARTY_NOTICES`
//! at the repository root.

mod config;
mod db;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;

pub use config::GitGraphConfig;
pub use db::NODE_LIMIT;
pub use layout::{
    Arrow, BRANCH_COLORS, BranchDraw, Bullet, COMMIT_COLORS, CommitDraw, CommitLabel, Fonts,
    GitGraphLayout, LABEL_SIZE, Part, Rect, Shape, TITLE_SIZE, Tag, Transform, color_index,
    label_rows, layout_gitgraph,
};
pub use model::{Branch, Commit, CommitType, Direction, GitGraphModel};
pub use parser::{detect, parse};
pub use render::render_gitgraph;

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as Mermaid names it.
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

/// [`render_svg`] for a source that is already preprocessed, with the warnings. The first
/// warning is always `EXPERIMENTAL_DIAGRAM`.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, or when Mermaid 12 could
/// not draw the graph (`GITGRAPH_LAYOUT`).
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &GitGraphConfig,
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
    warnings.insert(
        0,
        Diagnostic::warning(
            "EXPERIMENTAL_DIAGRAM",
            "Git graphs are experimental: naiad has not ported Mermaid 13's yet, so it draws \
             Mermaid 12's graph in its own style, which may change.",
            Range::default(),
        ),
    );
    for key in &config.refused {
        warnings.push(Diagnostic::warning(
            "GITGRAPH_CONFIG_IGNORED",
            format!("The option {key} has an invalid value and was ignored."),
            Range::default(),
        ));
    }
    let family = theme.value("fontFamily");
    let size = theme.number("fontSize");
    let fonts = Fonts {
        measurer,
        family: &family,
        size,
    };
    let laid = layout_gitgraph(&model, config, &fonts).map_err(|d| {
        let mut diagnostics: Vec<Diagnostic> = warnings
            .iter()
            .filter(|w| w.code != "EXPERIMENTAL_DIAGRAM")
            .cloned()
            .collect();
        diagnostics.push(d);
        Error::Parse { diagnostics }
    })?;
    let svg = render_gitgraph(&model, &laid, config, &theme, id);
    Ok(Rendered { svg, warnings })
}
