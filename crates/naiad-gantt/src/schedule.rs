// Ported from @mermaid-js/diagram-gantt 13.0.0-beta.5, `src/schedule/schedule.ts`,
// `src/schedule/types.ts`, `src/ids.ts` and `src/steps.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The gantt schedule: v12's `ganttDb.js` `getTasks()` as a pure function of the raw tasks,
//! the settings and `now`, quirks included: `after` takes the latest end and `until` the earliest
//! start of the tasks it names (last definition wins), unknown ids fall back to midnight of `now`,
//! excluded days push an end out one day each (at most 10,000), and an end written as
//! `YYYY-MM-DD` is never pushed. A task that refers forward is resolved in dependency-driven
//! waves until no more can be (#4424), not in a fixed number of passes.

use std::collections::{HashMap, HashSet};

use naiad_core::preprocess::js_trim;

use crate::dates::{self, Unit};
use crate::model::{Click, GanttModel, Task};
use crate::time::{self, Time};

const MAX_PUSHED_DAYS: f64 = 10_000.0;
const MANUAL_END_FORMAT: &str = "YYYY-MM-DD";

/// The id v12's plain-object `taskDb` never stores.
pub const NEVER_STORED: &str = "__proto__";

/// What one walked day costs with `dateFormat`: one step per 10 characters of the format.
pub fn day_cost(date_format: &str) -> f64 {
    let n = js_trim(date_format).encode_utf16().count();
    (n as f64 / 10.0).ceil().max(1.0)
}

/// The layout work limit was reached.
#[derive(Debug, Clone, PartialEq)]
pub struct LimitError(pub String);

/// A work counter for the schedule and the exclude ranges.
#[derive(Debug, Clone)]
pub struct Steps {
    max: f64,
    /// Steps taken so far.
    pub taken: f64,
}

impl Steps {
    /// A counter with the given limit.
    pub fn new(max: f64) -> Self {
        Self { max, taken: 0.0 }
    }

    /// Takes `n` more steps; past the limit, the render's limit error.
    pub fn take(&mut self, n: f64) -> Result<(), LimitError> {
        self.taken += n;
        if self.taken <= self.max {
            return Ok(());
        }
        Err(LimitError(format!(
            "The gantt chart's schedule needs more than {} steps (it had taken {} when it stopped): every day a task spans is walked for its excluded days, on each pass. Shorten the long tasks or drop the excludes; the limit is set by the page or app that renders the diagram (limits.maxLayoutWork).",
            naiad_core::jsnum::to_string(self.max),
            naiad_core::jsnum::to_string(self.taken)
        )))
    }
}

/// Why scheduling failed at a task, where v12's `getTasks` threw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleErrorKind {
    /// `Invalid date:`.
    InvalidDate,
    /// The first task has no start.
    NoStart,
    /// More than three fields.
    TooManyFields,
    /// Excludes pushed an end past 10,000 days.
    Excluded,
}

impl ScheduleErrorKind {
    /// The diagnostic code.
    pub fn code(self) -> &'static str {
        match self {
            ScheduleErrorKind::InvalidDate => "GANTT_INVALID_DATE",
            ScheduleErrorKind::NoStart => "GANTT_NO_START",
            ScheduleErrorKind::TooManyFields => "GANTT_TOO_MANY_FIELDS",
            ScheduleErrorKind::Excluded => "GANTT_EXCLUDED_ALL",
        }
    }
}

/// Scheduling failed.
#[derive(Debug, Clone, PartialEq)]
pub enum ScheduleError {
    /// At one task.
    Task {
        /// What went wrong.
        kind: ScheduleErrorKind,
        /// The task's index.
        index: usize,
        /// The message.
        message: String,
    },
    /// The work limit.
    Limit(LimitError),
}

impl From<LimitError> for ScheduleError {
    fn from(e: LimitError) -> Self {
        ScheduleError::Limit(e)
    }
}

/// A scheduled task.
#[derive(Debug, Clone, PartialEq)]
pub struct Scheduled {
    /// Its index in the model's tasks.
    pub index: usize,
    /// Its start.
    pub start: Option<Time>,
    /// Its end.
    pub end: Option<Time>,
    /// The end v12 drew (before excluded days pushed it), when the push loop ran.
    pub render_end: Option<Time>,
    /// The end is written as `YYYY-MM-DD`.
    pub manual_end: bool,
    /// Its row order; `vert` tasks have -1.
    pub order: i64,
}

/// The schedule of a chart.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    /// Every task, in source order.
    pub tasks: Vec<Scheduled>,
    /// Ids `after` or `until` named that no task has, in order.
    pub unknown_ids: Vec<String>,
    /// Ids of the tasks that were never scheduled (dependency cycles), in order, once each.
    pub unresolved_ids: Vec<String>,
    /// One entry per statement and unknown id, in order.
    pub unknown_refs: Vec<UnknownRef>,
    /// Ends that are neither dates nor durations, in order.
    pub bad_durations: Vec<String>,
    /// The bad durations a milestone wrote, in order.
    pub milestone_bad_durations: Vec<String>,
}

/// Which statement named an id no task has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RefKind {
    /// A task's `after`.
    After,
    /// A task's `until`.
    Until,
    /// A `click`.
    Click,
}

/// An id no task has, with the statement that named it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownRef {
    /// The id.
    pub id: String,
    /// The statement that named it.
    pub kind: RefKind,
    /// A milestone named it.
    pub milestone: bool,
}

/// Each id's last task (index); [`NEVER_STORED`] left out.
pub fn last_by_id(tasks: &[Task]) -> HashMap<&str, usize> {
    let mut out = HashMap::new();
    for (i, t) in tasks.iter().enumerate() {
        out.insert(t.id.as_str(), i);
    }
    out.remove(NEVER_STORED);
    out
}

/// For each click, the task (index) each of its ids names: the latest task with the id
/// written before the click.
pub fn click_targets(tasks: &[Task], clicks: &[Click]) -> Vec<Vec<Option<usize>>> {
    let mut latest: HashMap<&str, usize> = HashMap::new();
    let mut t = 0;
    clicks
        .iter()
        .map(|click| {
            while t < tasks.len() && tasks[t].range.start < click.range.start {
                if tasks[t].id != NEVER_STORED {
                    latest.insert(tasks[t].id.as_str(), t);
                }
                t += 1;
            }
            click
                .ids
                .iter()
                .map(|id| latest.get(id.as_str()).copied())
                .collect()
        })
        .collect()
}

/// The weekday a `weekend` starts on.
pub fn weekend_start(weekend: &str) -> f64 {
    if weekend == "friday" { 5.0 } else { 6.0 }
}

/// v12 `isInvalidDate`: a day an include names is never excluded; otherwise `weekends`, a
/// weekday name, or the day as `YYYY-MM-DD` or in `dateFormat` excludes it.
pub fn is_excluded(
    t: Time,
    date_format: &str,
    includes: &HashSet<&str>,
    excludes: &HashSet<&str>,
    weekend: f64,
) -> bool {
    // Formatting is the costly part: only when an include or a date exclude could match.
    let mut both: Option<(Option<String>, String)> = None;
    let mut formats = || {
        both.get_or_insert_with(|| {
            let manual = dates::format(t, MANUAL_END_FORMAT).unwrap_or_default();
            let own = js_trim(date_format);
            let formatted = if own == MANUAL_END_FORMAT {
                Some(manual.clone())
            } else {
                dates::format(t, own)
            };
            (formatted, manual)
        })
        .clone()
    };
    let named = |f: &(Option<String>, String), set: &HashSet<&str>| {
        f.0.as_deref().is_some_and(|f| set.contains(f)) || set.contains(f.1.as_str())
    };
    if !includes.is_empty() && named(&formats(), includes) {
        return false;
    }
    let iso = dates::iso_weekday(t);
    if excludes.contains("weekends") && (iso == weekend || iso == weekend + 1.0) {
        return true;
    }
    let day = if iso == 7.0 { 0 } else { iso as usize };
    if excludes.contains(DAY_NAMES[day]) {
        return true;
    }
    // A day word can only equal a formatted date through a `[…]` literal in `dateFormat`
    // (every unbracketed letter of those words is a numeric token or `w`, which fails).
    let dated = date_format.contains('[')
        || excludes
            .iter()
            .any(|e| *e != "weekends" && !DAY_NAMES.contains(e));
    dated && named(&formats(), excludes)
}

/// The weekday names, lower case, from Sunday.
const DAY_NAMES: [&str; 7] = [
    "sunday",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
];

/// `^after\s+([\d\w- ]+)` (and `until`): the id list.
fn refs<'s>(s: &'s str, word: &str) -> Option<&'s str> {
    let rest = s.strip_prefix(word)?;
    let after = rest.trim_start_matches(|c: char| naiad_core::preprocess::is_space(c));
    if after.len() == rest.len() {
        return None;
    }
    let n = after
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b' '))
        .count();
    if n > 0 {
        return Some(&after[..n]);
    }
    // `\s+` gives back a last blank to the list when it took more than one.
    let blanks = &rest[..rest.len() - after.len()];
    (blanks.chars().count() > 1 && blanks.ends_with(' ')).then_some(" ")
}

/// The table a waiting task is registered in: tasks waiting for a task's start (`until`) or its
/// end (`after`, and a task's previous task).
#[derive(Clone, Copy)]
enum Wait {
    Start,
    End,
}

#[derive(Default, Clone)]
struct State {
    start: Option<Time>,
    end: Option<Time>,
    render_end: Option<Time>,
    manual_end: bool,
    processed: bool,
}

struct Scheduler<'a> {
    model: &'a GanttModel,
    steps: &'a mut Steps,
    state: Vec<State>,
    by_id: HashMap<&'a str, usize>,
    now: Time,
    today: Time,
    format: &'a str,
    includes: HashSet<&'a str>,
    excludes: HashSet<&'a str>,
    weekend: f64,
    unknown: Vec<String>,
    unknown_seen: HashSet<String>,
    unknown_refs: Vec<UnknownRef>,
    ref_at: HashMap<(RefKind, String), usize>,
    bad: Vec<String>,
    bad_seen: HashSet<String>,
    milestone_bad: Vec<String>,
    milestone_bad_seen: HashSet<String>,
    cost: f64,
    /// Task index → tasks waiting for its start.
    wait_start: HashMap<usize, Vec<usize>>,
    /// Task index → tasks waiting for its end.
    wait_end: HashMap<usize, Vec<usize>>,
    /// Waiting task index → the number of dependencies it still waits for.
    remaining: HashMap<usize, usize>,
    /// Tasks whose dependencies are all resolved, to compile in the next wave.
    next_wave: Vec<usize>,
}

/// Schedules the model's tasks against `now` as v12's `getTasks()` did.
///
/// # Errors
///
/// Where v12 threw, at the task, or when the work runs past `steps`' limit.
pub fn schedule(model: &GanttModel, now: Time, steps: &mut Steps) -> Result<Plan, ScheduleError> {
    let mut s = Scheduler {
        model,
        cost: day_cost(&model.date_format),
        steps,
        state: vec![State::default(); model.tasks.len()],
        by_id: last_by_id(&model.tasks),
        now,
        today: time::set_hours(now, 0.0, 0.0, 0.0, 0.0),
        format: js_trim(&model.date_format),
        includes: model.includes.iter().map(String::as_str).collect(),
        excludes: model.excludes.iter().map(String::as_str).collect(),
        weekend: weekend_start(&model.weekend),
        unknown: Vec::new(),
        unknown_seen: HashSet::new(),
        unknown_refs: Vec::new(),
        ref_at: HashMap::new(),
        bad: Vec::new(),
        bad_seen: HashSet::new(),
        milestone_bad: Vec::new(),
        milestone_bad_seen: HashSet::new(),
        wait_start: HashMap::new(),
        wait_end: HashMap::new(),
        remaining: HashMap::new(),
        next_wave: Vec::new(),
    };
    // Pass 1 in source order (preserves first-seen errors and warnings).
    for i in 0..model.tasks.len() {
        s.compile(i)?;
    }
    // Resolve forward-referencing tasks in dependency-driven waves until no more can be.
    while !s.next_wave.is_empty() {
        let mut wave = std::mem::take(&mut s.next_wave);
        if wave.len() > 1 {
            wave.sort_unstable();
        }
        for i in wave {
            s.compile(i)?;
        }
    }
    let mut unresolved: Vec<String> = Vec::new();
    let mut unresolved_seen: HashSet<&str> = HashSet::new();
    for (i, task) in model.tasks.iter().enumerate() {
        if !s.state[i].processed && unresolved_seen.insert(task.id.as_str()) {
            unresolved.push(task.id.clone());
        }
    }
    let mut order = 0;
    let tasks = model
        .tasks
        .iter()
        .enumerate()
        .map(|(index, task)| {
            let st = &s.state[index];
            let o = if task.has("vert") {
                -1
            } else {
                order += 1;
                order - 1
            };
            Scheduled {
                index,
                start: st.start,
                end: st.end,
                render_end: st.render_end,
                manual_end: st.manual_end,
                order: o,
            }
        })
        .collect();
    Ok(Plan {
        tasks,
        unknown_ids: s.unknown,
        unresolved_ids: unresolved,
        unknown_refs: s.unknown_refs,
        bad_durations: s.bad,
        milestone_bad_durations: s.milestone_bad,
    })
}

impl Scheduler<'_> {
    fn fail(&self, kind: ScheduleErrorKind, index: usize, message: String) -> ScheduleError {
        ScheduleError::Task {
            kind,
            index,
            message,
        }
    }

    /// The table `wait` names.
    fn table(&mut self, wait: Wait) -> &mut HashMap<usize, Vec<usize>> {
        match wait {
            Wait::Start => &mut self.wait_start,
            Wait::End => &mut self.wait_end,
        }
    }

    /// Registers `waiter` on each unique dependency in `deps` inside `wait`'s table.
    fn defer(&mut self, waiter: usize, deps: &[usize], wait: Wait) {
        let mut seen: HashSet<usize> = HashSet::new();
        for &dep in deps {
            if !seen.insert(dep) {
                continue;
            }
            self.table(wait).entry(dep).or_default().push(waiter);
        }
        self.remaining.insert(waiter, seen.len());
    }

    /// Notifies the tasks waiting on `target` in `wait`'s table, queueing those with no pending
    /// dependencies left.
    fn wake(&mut self, target: usize, wait: Wait) {
        let Some(waiters) = self.table(wait).remove(&target) else {
            return;
        };
        for w in waiters {
            let left = self
                .remaining
                .get(&w)
                .copied()
                .unwrap_or(0)
                .saturating_sub(1);
            if left == 0 {
                self.remaining.remove(&w);
                self.next_wave.push(w);
            } else {
                self.remaining.insert(w, left);
            }
        }
    }

    /// v12 `compileTask`: resolves `start` and `end` once their dependencies are ready.
    fn compile(&mut self, i: usize) -> Result<(), ScheduleError> {
        if self.state[i].processed {
            return Ok(());
        }
        let task = &self.model.tasks[i];
        if task.fields.len() > 3 {
            return Err(self.fail(
                ScheduleErrorKind::TooManyFields,
                i,
                format!(
                    "Task \"{}\" has too many fields: a task takes tags, then an id, a start, and an end or a duration.",
                    js_trim(&task.text)
                ),
            ));
        }
        if self.state[i].start.is_none() {
            let Some(start) = self.resolve_start(i)? else {
                return Ok(());
            };
            self.state[i].start = Some(start);
            self.wake(i, Wait::Start);
        }
        let Some(start) = self.state[i].start else {
            return Ok(());
        };
        let Some(end) = self.end_date(i, start, &task.end) else {
            return Ok(());
        };
        let manual = dates::parse_strict(&task.end, MANUAL_END_FORMAT, self.now).is_some();
        let st = &mut self.state[i];
        st.end = Some(end);
        st.processed = true;
        st.manual_end = manual;
        if !self.excludes.is_empty() && !manual {
            self.push_end(i)?;
        }
        self.wake(i, Wait::End);
        Ok(())
    }

    /// The start of task `i`, or `None` while it waits for a task it depends on.
    fn resolve_start(&mut self, i: usize) -> Result<Option<Time>, ScheduleError> {
        let task = &self.model.tasks[i];
        if let Some(raw) = &task.start {
            return self.start_date(i, raw);
        }
        let prev = task
            .prev_id
            .as_deref()
            .and_then(|p| self.by_id.get(p).copied());
        let Some(prev) = prev else {
            return Err(self.fail(
                ScheduleErrorKind::NoStart,
                i,
                format!(
                    "Task \"{}\" has no start: the first task needs a start date or \"after <id>\".",
                    js_trim(&task.text)
                ),
            ));
        };
        let end = self.state[prev].end;
        if end.is_none() {
            self.defer(i, &[prev], Wait::End);
        }
        Ok(end)
    }

    /// The tasks `list` names (space-separated), unknown ones noted.
    fn referenced(&mut self, list: &str, kind: RefKind, by: usize) -> Vec<usize> {
        let mut out = Vec::new();
        for id in list.split(' ') {
            if id.is_empty() {
                continue;
            }
            match self.by_id.get(id) {
                Some(&at) => out.push(at),
                None => self.note_unknown(id, kind, by),
            }
        }
        out
    }

    /// Notes an id no task has, with the statement and whether a milestone (task `by`) named it.
    fn note_unknown(&mut self, id: &str, kind: RefKind, by: usize) {
        if self.unknown_seen.insert(id.to_owned()) {
            self.unknown.push(id.to_owned());
        }
        let milestone = self.model.tasks[by].has("milestone");
        match self.ref_at.get(&(kind, id.to_owned())) {
            Some(&at) => {
                if milestone {
                    self.unknown_refs[at].milestone = true;
                }
            }
            None => {
                self.ref_at
                    .insert((kind, id.to_owned()), self.unknown_refs.len());
                self.unknown_refs.push(UnknownRef {
                    id: id.to_owned(),
                    kind,
                    milestone,
                });
            }
        }
    }

    /// The start a `after` (latest end) or `until` (earliest start) reference list gives, once
    /// every task it names has that date: `None` while one is still pending (#4424).
    fn resolve_ref_date(
        &mut self,
        i: usize,
        list: &str,
        kind: RefKind,
        wait: Wait,
        latest: bool,
    ) -> Option<Time> {
        let refs = self.referenced(list, kind, i);
        if refs.is_empty() {
            return Some(self.today);
        }
        let mut best: Option<Time> = None;
        let mut pending = Vec::new();
        for at in refs {
            let value = match wait {
                Wait::Start => self.state[at].start,
                Wait::End => self.state[at].end,
            };
            match value {
                None => pending.push(at),
                Some(v) => {
                    best = Some(match best {
                        None => v,
                        Some(b) if latest => {
                            if v > b {
                                v
                            } else {
                                b
                            }
                        }
                        Some(b) => {
                            if v < b {
                                v
                            } else {
                                b
                            }
                        }
                    });
                }
            }
        }
        if !pending.is_empty() {
            // Waits for the referenced tasks' `wait` dates, under the table that wakes it.
            self.defer(i, &pending, wait);
            return None;
        }
        best
    }

    /// v12 `getStartDate`: waits for every referenced `after` task to have an end date (#4424).
    fn start_date(&mut self, i: usize, raw: &str) -> Result<Option<Time>, ScheduleError> {
        let str = js_trim(raw);
        if let Some(list) = refs(str, "after") {
            return Ok(self.resolve_ref_date(i, list, RefKind::After, Wait::End, true));
        }
        match dates::read_start_date(str, self.format, self.now) {
            Some(d) if dates::is_valid(d) => Ok(Some(d)),
            _ => Err(self.fail(
                ScheduleErrorKind::InvalidDate,
                i,
                format!(
                    "Invalid date:{str} (it is not a date in the \"{}\" format, nor one JavaScript can read).",
                    self.format
                ),
            )),
        }
    }

    /// v12 `getEndDate`: waits for every referenced `until` task to have a start date (#4424).
    fn end_date(&mut self, i: usize, start: Time, raw: &str) -> Option<Time> {
        let s = js_trim(raw);
        if let Some(list) = refs(s, "until") {
            return self.resolve_ref_date(i, list, RefKind::Until, Wait::Start, false);
        }
        if let Some(d) = dates::read_end_date(s, self.format, self.now) {
            return Some(if self.model.inclusive_end_dates {
                dates::add(d, 1.0, Unit::Day)
            } else {
                d
            });
        }
        let Some((value, unit)) = dates::parse_duration(s) else {
            self.note_bad_duration(i, s);
            return Some(start);
        };
        let end = dates::add(start, value, unit);
        Some(if dates::is_valid(end) { end } else { start })
    }

    /// Notes an end field that is no date or duration, and whether a milestone (task `i`) wrote it.
    fn note_bad_duration(&mut self, i: usize, text: &str) {
        if self.bad_seen.insert(text.to_owned()) {
            self.bad.push(text.to_owned());
        }
        if self.model.tasks[i].has("milestone") && self.milestone_bad_seen.insert(text.to_owned()) {
            self.milestone_bad.push(text.to_owned());
        }
    }

    /// v12 `checkTaskDates` and `fixTaskDates`: each excluded day pushes the end one day.
    fn push_end(&mut self, i: usize) -> Result<(), ScheduleError> {
        let st = self.state[i].clone();
        let (Some(start), Some(end0)) = (st.start, st.end) else {
            return Ok(());
        };
        let mut day = dates::add_days(start, 1.0);
        let mut end = end0;
        let limit = dates::add_days(end, MAX_PUSHED_DAYS);
        let mut invalid = false;
        let mut render_end = None;
        while day <= end {
            self.steps.take(self.cost)?;
            if !invalid {
                render_end = Some(end);
            }
            invalid = is_excluded(
                day,
                self.format,
                &self.includes,
                &self.excludes,
                self.weekend,
            );
            if invalid {
                end = dates::add_days(end, 1.0);
                if end > limit {
                    return Err(self.fail(
                        ScheduleErrorKind::Excluded,
                        i,
                        format!(
                            "Failed to find a valid date that was not excluded by `excludes` after 10,000 iterations (task \"{}\").",
                            js_trim(&self.model.tasks[i].text)
                        ),
                    ));
                }
            }
            day = dates::add_days(day, 1.0);
        }
        let st = &mut self.state[i];
        st.end = Some(end);
        st.render_end = render_end;
        Ok(())
    }
}
