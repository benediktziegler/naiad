//! Gantt charts for naiad, a Rust port of [Mermaid](https://mermaid.js.org) v13
//! (`@mermaid-js/diagram-gantt`): tasks in sections scheduled on a time axis, with milestones,
//! `vert` markers, excluded days, a today line and links.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. Day.js: Copyright (c)
//! 2018-present iamkun, MIT License. D3: Copyright 2010-2026 Mike Bostock, ISC License. The
//! date parser follows V8's (Copyright 2011 the V8 project authors, BSD-3-Clause). See
//! `THIRD_PARTY_NOTICES` at the repository root.

mod axis;
mod config;
mod dates;
mod layout;
mod lexer;
mod model;
mod paint;
mod parser;
mod render;
mod schedule;
mod time;
mod tokens;
mod v8date;

pub use config::GanttConfig;
pub use layout::{
    Anchor, Axis, Band, Bar, BarKind, Domain, GANTT_BAD_DURATION, GANTT_CONFIG_IGNORED,
    GANTT_EXCLUDES_NOT_DRAWN, GANTT_TICK_INTERVAL_IGNORED, GANTT_UNKNOWN_TASK,
    GANTT_UNRESOLVED_TASK, GanttLayout, Label, LayoutError, Rect, SectionTitle, Side, Tick, Title,
    Today, layout_gantt,
};
pub use model::{Call, Click, GanttModel, Section, Task};
pub use parser::{detect, parse, parse_with_limits};
pub use render::render_gantt;
pub use time::{REFERENCE_NOW, Time};

use naiad_core::preprocess::Preprocessed;
use naiad_core::text::Measurer;
use naiad_core::theme::{Theme, ThemeConfig, tables};
use naiad_core::{Diagnostic, Error, Range, Rendered, Severity};

/// The diagram id, as upstream's plugin names it.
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
/// [`Error::Parse`] when the source has errors or a task cannot be scheduled; warnings alone
/// do not fail.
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

/// [`render_svg`] for a source that is already preprocessed, with the warnings. The chart is
/// scheduled at [`REFERENCE_NOW`] (2000-01-01T00:00:00Z), in UTC.
///
/// # Errors
///
/// [`Error::Parse`] when the source or its preprocessing has errors, when a task cannot be
/// scheduled (`GANTT_INVALID_DATE`, `GANTT_NO_START`, …) or past the work limit
/// (`LAYOUT_LIMIT`), and [`Error::Internal`] when a number is not finite.
pub fn render_preprocessed(
    src: &str,
    pre: &Preprocessed,
    config: &GanttConfig,
    theme: &ThemeConfig,
    measurer: &dyn Measurer,
    id: &str,
) -> Result<Rendered, Error> {
    let (model, mut diagnostics) = parser::parse_with_limits(src, Some(pre), &theme.limits);
    diagnostics.splice(0..0, pre.diagnostics.iter().cloned());
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return Err(Error::Parse { diagnostics });
    }
    let theme = Theme::with_tables(theme, &[&tables::GANTT], id, &mut diagnostics);
    let laid = match layout_gantt(
        &model,
        config,
        &theme,
        measurer,
        REFERENCE_NOW,
        &mut diagnostics,
    ) {
        Ok(l) => l,
        Err(e) => {
            diagnostics.push(match e {
                LayoutError::Task {
                    code,
                    message,
                    range,
                } => Diagnostic::error(code, message, range),
                LayoutError::Limit(message) => {
                    Diagnostic::error("LAYOUT_LIMIT", message, Range::default())
                }
            });
            return Err(Error::Parse { diagnostics });
        }
    };
    diagnostics.extend(theme.inline().take());
    let svg = render_gantt(
        &model,
        &laid,
        &theme,
        config.use_max_width(),
        id,
        &mut diagnostics,
    )?;
    Ok(Rendered {
        svg,
        warnings: diagnostics,
    })
}
