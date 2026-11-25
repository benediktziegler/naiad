// Ported from @mermaid-js/diagram-gantt 13.0.0-alpha.2, `src/layout/layout.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The gantt layout: schedules the model at `now` and places what v12's `ganttRenderer.js`
//! drew, as plain data.

mod bars;
mod chart;
mod env;
pub mod metrics;
mod parts;

pub use bars::{Bar, BarKind, Label, Side};
pub use chart::{Anchor, Domain, Rect};
pub use env::{Env, GANTT_CONFIG_IGNORED};
pub use parts::{
    Axis, Band, GANTT_EXCLUDES_NOT_DRAWN, GANTT_TICK_INTERVAL_IGNORED, SectionTitle, Tick, Title,
    Today,
};

use std::collections::HashSet;

use naiad_core::text::Measurer;
use naiad_core::theme::Theme;
use naiad_core::{Diagnostic, Range};

use crate::config::GanttConfig;
use crate::model::GanttModel;
use crate::schedule::{self, LimitError, Plan, ScheduleError, Steps, click_targets};
use crate::time::Time;

/// No task has an id `after`, `until` or a click names.
pub const GANTT_UNKNOWN_TASK: &str = "GANTT_UNKNOWN_TASK";
/// A task end is neither a date nor a duration.
pub const GANTT_BAD_DURATION: &str = "GANTT_BAD_DURATION";

/// A laid-out gantt chart.
#[derive(Debug, Clone, PartialEq)]
pub struct GanttLayout {
    /// The chart's width.
    pub width: f64,
    /// The chart's height.
    pub height: f64,
    /// The time domain, when a task resolved.
    pub domain: Option<Domain>,
    /// How many rows.
    pub rows: usize,
    /// `displayMode: compact`.
    pub compact: bool,
    /// The task labels' size.
    pub font_size: f64,
    /// The section titles' size.
    pub section_font_size: f64,
    /// The row bands.
    pub bands: Vec<Band>,
    /// The drawn tasks.
    pub bars: Vec<Bar>,
    /// The section titles.
    pub sections: Vec<SectionTitle>,
    /// The runs of excluded days.
    pub excludes: Vec<Rect>,
    /// The bottom axis.
    pub bottom_axis: Axis,
    /// The top axis.
    pub top_axis: Option<Axis>,
    /// The today line.
    pub today: Option<Today>,
    /// The title.
    pub title: Option<Title>,
    /// The box of everything drawn.
    pub bounds: Rect,
}

/// Why a chart cannot be laid out.
#[derive(Debug, Clone, PartialEq)]
pub enum LayoutError {
    /// Scheduling failed at a task: its code, message and the task data's range.
    Task {
        /// The diagnostic code.
        code: &'static str,
        /// The message.
        message: String,
        /// The task data.
        range: Range,
    },
    /// The work limit.
    Limit(String),
}

impl From<LimitError> for LayoutError {
    fn from(e: LimitError) -> Self {
        LayoutError::Limit(e.0)
    }
}

fn quoted<'s>(list: impl IntoIterator<Item = &'s str>) -> String {
    list.into_iter()
        .map(|s| format!("\"{s}\""))
        .collect::<Vec<_>>()
        .join(", ")
}

/// One warning each for unknown ids (`after`, `until`, `click`) and bad durations.
fn plan_warnings(model: &GanttModel, plan: &Plan, warnings: &mut Vec<Diagnostic>) {
    let mut unknown: Vec<&str> = Vec::new();
    let mut seen = HashSet::new();
    for id in &plan.unknown_ids {
        if seen.insert(id.as_str()) {
            unknown.push(id);
        }
    }
    for (i, targets) in click_targets(&model.tasks, &model.clicks)
        .iter()
        .enumerate()
    {
        for (k, at) in targets.iter().enumerate() {
            let id = model.clicks[i].ids[k].as_str();
            if at.is_none() && seen.insert(id) {
                unknown.push(id);
            }
        }
    }
    if !unknown.is_empty() {
        warnings.push(Diagnostic::warning(
            GANTT_UNKNOWN_TASK,
            format!(
                "No task has the id {} (for a click: none written before it): \"after\" then starts and \"until\" ends at midnight today, and a click does nothing. Milestones need an id and a duration, e.g. \"Milestone :milestone, m1, 2023-01-01, 0d\".",
                quoted(unknown)
            ),
            Range::default(),
        ));
    }
    if !plan.bad_durations.is_empty() {
        warnings.push(Diagnostic::warning(
            GANTT_BAD_DURATION,
            format!(
                "{}: neither a date in the dateFormat nor a duration such as \"3d\", so the task gets no duration.",
                quoted(plan.bad_durations.iter().map(String::as_str))
            ),
            Range::default(),
        ));
    }
}

/// Lays out a gantt chart at `now`.
///
/// # Errors
///
/// [`LayoutError::Task`] where v12's schedule threw, [`LayoutError::Limit`] past the work
/// limit.
pub fn layout_gantt(
    model: &GanttModel,
    config: &GanttConfig,
    theme: &Theme,
    measurer: &dyn Measurer,
    now: Time,
    warnings: &mut Vec<Diagnostic>,
) -> Result<GanttLayout, LayoutError> {
    let env = Env::new(config, theme, measurer, warnings);
    // Capped by the integrator's `limits.maxLayoutWork` (default `MAX_STEPS`).
    let mut steps = Steps::new(theme.limits().max_layout_work);
    let plan = match schedule::schedule(model, now, &mut steps) {
        Ok(p) => p,
        Err(ScheduleError::Limit(e)) => return Err(e.into()),
        Err(ScheduleError::Task {
            kind,
            index,
            message,
        }) => {
            return Err(LayoutError::Task {
                code: kind.code(),
                message,
                range: model.tasks[index].data_range,
            });
        }
    };
    plan_warnings(model, &plan, warnings);
    let mut c = chart::Chart::new(&env, model, &plan);
    let sections = parts::sections_of(&mut c);
    let bands = parts::bands_of(&mut c);
    warnings.extend(theme.inline().take());
    let excludes = if c.domain.is_some() {
        parts::excludes_of(&mut c, warnings, &mut steps)?
    } else {
        Vec::new()
    };
    let bars = if c.domain.is_some() {
        bars::bars_of(&mut c)
    } else {
        Vec::new()
    };
    let (bottom_axis, top_axis) = parts::axes_of(&mut c, warnings);
    let today = parts::today_of(&mut c, now);
    let title = parts::title_of(&mut c);
    Ok(GanttLayout {
        width: c.w,
        height: c.h,
        domain: c.domain,
        rows: c.rows.count,
        compact: env.compact,
        font_size: env.font_size,
        section_font_size: env.section_font_size,
        bands,
        bars,
        sections,
        excludes,
        bottom_axis,
        top_axis,
        today,
        title,
        bounds: c.bounds.rect_of(),
    })
}
