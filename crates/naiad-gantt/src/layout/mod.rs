// Ported from @mermaid-js/diagram-gantt 13.0.0-beta.5, `src/layout/layout.ts`.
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
use crate::schedule::{
    self, LimitError, NEVER_STORED, Plan, RefKind, ScheduleError, Steps, click_targets,
};
use crate::time::Time;

/// No task has an id `after`, `until` or a click names.
pub const GANTT_UNKNOWN_TASK: &str = "GANTT_UNKNOWN_TASK";
/// A task end is neither a date nor a duration.
pub const GANTT_BAD_DURATION: &str = "GANTT_BAD_DURATION";
/// No dates could be worked out for a task: its `after` and `until` ids wait for each other.
pub const GANTT_UNRESOLVED_TASK: &str = "GANTT_UNRESOLVED_TASK";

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

/// What an unknown reference does, per statement (v12 fell back to midnight today): for a task
/// id, then for the reserved id.
fn consequence(kind: RefKind) -> (&'static str, &'static str) {
    match kind {
        RefKind::After => (
            "the task starts at midnight today",
            "an \"after\" naming it starts at midnight today",
        ),
        RefKind::Until => (
            "the task ends at midnight today",
            "an \"until\" naming it ends at midnight today",
        ),
        RefKind::Click => ("the click does nothing", "a click naming it does nothing"),
    }
}

const HINT_MILESTONE: &str =
    "A milestone needs an id and a duration, e.g. \"Milestone :milestone, m1, 2023-01-01, 0d\".";

const KINDS: [RefKind; 3] = [RefKind::After, RefKind::Until, RefKind::Click];

/// The unknown ids by statement, in first-seen order, and whether the milestone hint applies: a
/// milestone named one, or one is the id a milestone wrote where its duration goes (#4121). The
/// reserved id is never stored, so it never calls for the hint.
fn unknown_by_kind<'m>(model: &'m GanttModel, plan: &'m Plan) -> ([Vec<&'m str>; 3], bool) {
    let mut ids: [Vec<&str>; 3] = Default::default();
    let mut add = |kind: RefKind, id: &'m str| {
        let set = &mut ids[KINDS.iter().position(|&k| k == kind).unwrap_or(0)];
        if !set.contains(&id) {
            set.push(id);
        }
    };
    for r in &plan.unknown_refs {
        add(r.kind, &r.id);
    }
    // A click names the latest task with the id written before it, or nothing.
    for (i, targets) in click_targets(&model.tasks, &model.clicks)
        .iter()
        .enumerate()
    {
        for (k, at) in targets.iter().enumerate() {
            if at.is_none() {
                add(RefKind::Click, &model.clicks[i].ids[k]);
            }
        }
    }
    let written: HashSet<&str> = plan
        .milestone_bad_durations
        .iter()
        .map(String::as_str)
        .collect();
    let milestone = plan
        .unknown_refs
        .iter()
        .any(|r| r.id != NEVER_STORED && r.milestone)
        || ids
            .iter()
            .flatten()
            .any(|id| *id != NEVER_STORED && written.contains(id));
    (ids, milestone)
}

/// The clause for the ids one statement named that no task has, if any.
fn unknown_clause(kind: RefKind, named: &[&str]) -> Option<String> {
    let plain: Vec<&str> = named
        .iter()
        .copied()
        .filter(|id| *id != NEVER_STORED)
        .collect();
    if plain.is_empty() {
        return None;
    }
    let who = match kind {
        RefKind::Click => format!(
            "No task written before the click has the id {}",
            quoted(plain)
        ),
        RefKind::After => format!("No task has the id {} (named by \"after\")", quoted(plain)),
        RefKind::Until => format!("No task has the id {} (named by \"until\")", quoted(plain)),
    };
    Some(format!("{who}: {}.", consequence(kind).0))
}

/// The clause for the reserved id, naming what each statement that used it does.
fn reserved_clause(kinds: &[RefKind]) -> Option<String> {
    let mut effects: Vec<&str> = kinds.iter().map(|&k| consequence(k).1).collect();
    let last = effects.pop()?;
    let list = if effects.is_empty() {
        last.to_owned()
    } else {
        format!(
            "{}{} and {last}",
            effects.join(", "),
            if effects.len() > 1 { "," } else { "" }
        )
    };
    Some(format!(
        "The id \"{NEVER_STORED}\" is reserved and cannot be referenced: {list}."
    ))
}

/// D727: the text of the one `GANTT_UNKNOWN_TASK` warning: a clause per statement involved.
fn unknown_task_message(model: &GanttModel, plan: &Plan) -> Option<String> {
    let (ids, milestone) = unknown_by_kind(model, plan);
    let kinds: Vec<(RefKind, &Vec<&str>)> = KINDS
        .iter()
        .zip(ids.iter())
        .filter(|(_, named)| !named.is_empty())
        .map(|(&k, named)| (k, named))
        .collect();
    let reserved: Vec<RefKind> = kinds
        .iter()
        .filter(|(_, named)| named.contains(&NEVER_STORED))
        .map(|&(k, _)| k)
        .collect();
    let mut clauses: Vec<String> = kinds
        .iter()
        .filter_map(|&(k, named)| unknown_clause(k, named))
        .chain(reserved_clause(&reserved))
        .collect();
    if clauses.is_empty() {
        return None;
    }
    if milestone {
        clauses.push(HINT_MILESTONE.to_owned());
    }
    Some(clauses.join(" "))
}

/// D276, D727, D826: one warning for unknown ids (`after`, `until`, `click`), one for bad
/// durations; also one for the tasks whose dates cycle (#4424).
fn plan_warnings(model: &GanttModel, plan: &Plan, warnings: &mut Vec<Diagnostic>) {
    if let Some(message) = unknown_task_message(model, plan) {
        warnings.push(Diagnostic::warning(
            GANTT_UNKNOWN_TASK,
            message,
            Range::default(),
        ));
    }
    if !plan.bad_durations.is_empty() {
        let hint = if plan.milestone_bad_durations.is_empty() {
            String::new()
        } else {
            format!(" {HINT_MILESTONE}")
        };
        warnings.push(Diagnostic::warning(
            GANTT_BAD_DURATION,
            format!(
                "{}: neither a date in the dateFormat nor a duration such as \"3d\", so the task gets no duration.{hint}",
                quoted(plan.bad_durations.iter().map(String::as_str))
            ),
            Range::default(),
        ));
    }
    if !plan.unresolved_ids.is_empty() {
        warnings.push(Diagnostic::warning(
            GANTT_UNRESOLVED_TASK,
            format!(
                "No dates could be worked out for task(s) {}: check their \"after\" and \"until\" ids for tasks that wait for each other.",
                quoted(plan.unresolved_ids.iter().map(String::as_str))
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
