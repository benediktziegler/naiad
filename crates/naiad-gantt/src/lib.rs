//! Gantt charts for naiad, a Rust port of [Mermaid](https://mermaid.js.org).
//!
//! **Experimental.** Mermaid 13 ships a gantt chart of its own since `13.0.0-alpha.2`
//! (`@mermaid-js/diagram-gantt`), a rewrite that draws differently. Until naiad ports it, this
//! crate draws Mermaid 12's, so there is no upstream output to match byte for byte. This crate
//! ports Mermaid 12.3.0's gantt parser, date handling and geometry, and draws them in Mermaid 13's
//! SVG style. The tests check the parse model and the geometry against Mermaid 12; the SVG itself
//! is naiad's own.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. Day.js: Copyright (c)
//! 2018-present iamkun, MIT License. D3: Copyright 2010-2026 Mike Bostock, ISC License.
//! See `THIRD_PARTY_NOTICES` at the repository root.

mod config;
mod d3time;
mod dayjs;
mod db;
mod layout;
mod lexer;
mod model;
mod parser;
mod render;
mod time;

pub use config::GanttConfig;
pub use db::NODE_LIMIT;
pub use layout::{
    Axis, Bar, BarKind, Exclude, GanttLayout, Label, Placement, Rect, Row, SectionLabel, Tick,
    layout_gantt,
};
pub use model::{GanttModel, Task, Weekday};
pub use parser::{detect, parse};
pub use render::{RenderContext, render_gantt};
pub use time::REFERENCE_NOW;

use naiad_core::preprocess::Preprocessed;
use naiad_core::svg::SecurityLevel;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as Mermaid 12 names it.
pub const ID: &str = "gantt";

/// Parses, lays out and renders a gantt chart with the default theme.
///
/// ```
/// use naiad_core::text::TableMeasurer;
///
/// let svg = naiad_gantt::render_svg(
///     "gantt\n  dateFormat YYYY-MM-DD\n  section A\n  Task :a1, 2024-01-01, 3d",
///     &naiad_gantt::GanttConfig::default(),
///     &TableMeasurer,
///     "gantt",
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
    config: &GanttConfig,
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
    config: &GanttConfig,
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
    let theme = Theme::with_tables(
        theme,
        // Mermaid 12 draws its task and excluded-day fills with journey's and state's colours.
        &[
            &naiad_core::theme::tables::JOURNEY,
            &naiad_core::theme::tables::STATE,
        ],
        id,
        &mut diagnostics,
    );
    let mut warnings = diagnostics;
    warnings.insert(
        0,
        Diagnostic::warning(
            "EXPERIMENTAL_DIAGRAM",
            "Gantt charts are experimental: naiad has not ported Mermaid 13's yet, so it draws \
             Mermaid 12's chart in its own style, which may change.",
            Range::default(),
        ),
    );
    for key in &config.refused {
        warnings.push(Diagnostic::warning(
            "GANTT_CONFIG_IGNORED",
            format!("The option {key} has an invalid value and was ignored."),
            Range::default(),
        ));
    }
    if !model.today_marker.is_empty() && model.today_marker != "off" {
        warnings.push(Diagnostic::warning(
            "GANTT_TODAY_MARKER",
            "naiad draws no today marker: its output does not depend on the clock.",
            Range::default(),
        ));
    }
    let family = theme.value("fontFamily");
    let laid = layout_gantt(&model, config, &family, measurer, &mut warnings).map_err(|d| {
        let mut diagnostics: Vec<Diagnostic> = warnings
            .iter()
            .filter(|w| w.code != "EXPERIMENTAL_DIAGRAM")
            .cloned()
            .collect();
        diagnostics.push(d);
        Error::Parse { diagnostics }
    })?;
    let ctx = RenderContext {
        theme: &theme,
        config,
        id,
        security_level: SecurityLevel::Default,
    };
    let svg = render_gantt(&model, &laid, &ctx, &mut warnings);
    Ok(Rendered { svg, warnings })
}
