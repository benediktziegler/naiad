// Ported from mermaid 12.3.0, `src/diagrams/gantt/ganttDb.js`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The gantt DB: tasks as the parser adds them, then `getTasks()`, which resolves their dates
//! (`after`, `until`, durations, `excludes`) in up to eleven passes.
//!
//! Where v12 reads the clock (an `after` or `until` that names no known task), naiad uses
//! [`REFERENCE_NOW`](crate::time::REFERENCE_NOW) and warns. Where v12 falls back to the browser's
//! `Date` parser for a date that does not match `dateFormat`, naiad reads ISO 8601 dates only.

use std::collections::HashMap;

use naiad_core::preprocess::js_trim;
use naiad_core::{Diagnostic, Range};

use crate::dayjs::{self, Unit};
use crate::model::{GanttModel, Task, Weekday};
use crate::time::{self, REFERENCE_NOW, Time};

/// The tags a task's data may start with.
const TAGS: [&str; 5] = ["active", "done", "crit", "milestone", "vert"];
/// How many extra passes `getTasks()` makes.
const MAX_DEPTH: usize = 10;
/// `fixTaskDates` gives up after moving an end this many days.
const MAX_SHIFT_DAYS: f64 = 10_000.0;
/// naiad's bound on the days `excludes` checks in one chart, over all tasks and passes (v12
/// has none).
const MAX_CHECKED_DAYS: usize = 200_000;
/// naiad's bound on the bytes those checks work through, over the whole chart: each checked
/// day formats the date with the chart's `dateFormat` and compares it with every `includes`
/// and `excludes` entry, and both can be as long as the source (found by fuzzing). A chart
/// with a 10-byte format and a few entries reaches [`MAX_CHECKED_DAYS`] first.
const MAX_CHECK_BYTES: usize = 4_000_000;
/// naiad's bound on the tasks of one chart (v12 has none).
pub const NODE_LIMIT: usize = 5_000;

/// Where a task starts, before resolving.
#[derive(Debug, Clone, PartialEq)]
enum Start {
    /// After the previous task.
    PrevTaskEnd,
    /// A date or `after …`.
    Data(String),
    /// More than three data fields: v12 throws when it resolves the task.
    Missing,
}

#[derive(Debug, Clone)]
struct RawTask {
    section: String,
    task: String,
    id: Option<String>,
    prev_task_id: Option<String>,
    start: Start,
    end_data: String,
    active: bool,
    done: bool,
    crit: bool,
    milestone: bool,
    vert: bool,
    order: i64,
    classes: Vec<String>,
    start_time: Option<Time>,
    end_time: Option<Time>,
    render_end_time: Option<Time>,
    manual_end_time: bool,
    processed: bool,
    range: Range,
}

/// A failure where v12 throws, with the task's range.
#[derive(Debug, Clone, PartialEq)]
pub struct DbError {
    /// The diagnostic code.
    pub code: &'static str,
    /// The message.
    pub message: String,
    /// Where.
    pub range: Range,
}

fn fail(code: &'static str, message: impl Into<String>, range: Range) -> DbError {
    DbError {
        code,
        message: message.into(),
        range,
    }
}

/// The gantt DB.
#[derive(Debug, Default)]
pub struct Db {
    /// The directives and texts read so far.
    pub model: GanttModel,
    raw: Vec<RawTask>,
    by_id: HashMap<String, usize>,
    current_section: String,
    last_order: i64,
    task_count: usize,
    last_task_id: Option<String>,
    warned: Vec<(usize, &'static str, String)>,
    /// Days checked against `excludes` so far.
    checked_days: usize,
    /// Bytes those checks have worked through so far (see [`MAX_CHECK_BYTES`]).
    check_bytes: usize,
    /// Warnings found while resolving.
    pub warnings: Vec<Diagnostic>,
}

/// `txt.toLowerCase().split(/[\s,]+/)`, without empty tokens, added to `list` once each.
fn merge_tokens(list: &mut Vec<String>, txt: &str) {
    for t in txt
        .to_lowercase()
        .split(|c: char| c == ',' || naiad_core::preprocess::is_space(c))
    {
        if !t.is_empty() && !list.iter().any(|x| x == t) {
            list.push(t.to_owned());
        }
    }
}

/// `str.trim()`.
fn trim(s: &str) -> &str {
    js_trim(s)
}

/// `^(after|until)\s+(?<ids>[\d\w- ]+)`: the referenced ids.
fn reference<'s>(s: &'s str, keyword: &str) -> Option<Vec<&'s str>> {
    let rest = s.strip_prefix(keyword)?;
    let ws = rest
        .char_indices()
        .find(|&(_, c)| !naiad_core::preprocess::is_space(c))
        .map_or(rest.len(), |(i, _)| i);
    if ws == 0 {
        return None;
    }
    let rest = &rest[ws..];
    let n = rest
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == ' '))
        .unwrap_or(rest.len());
    if n == 0 {
        return None;
    }
    Some(rest[..n].split(' ').filter(|id| !id.is_empty()).collect())
}

/// `^(\d+(?:\.\d+)?)([Mdhmswy]|ms)$` on the trimmed text.
fn parse_duration(s: &str) -> Option<(f64, Unit)> {
    let s = trim(s);
    let digits = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    if digits == 0 {
        return None;
    }
    let mut num_end = digits;
    if s[digits..].starts_with('.') {
        let frac = s[digits + 1..]
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(s.len() - digits - 1);
        if frac > 0 {
            num_end = digits + 1 + frac;
        }
    }
    let unit = match &s[num_end..] {
        "M" => Unit::Month,
        "d" => Unit::Day,
        "h" => Unit::Hour,
        "m" => Unit::Minute,
        "s" => Unit::Second,
        "w" => Unit::Week,
        "y" => Unit::Year,
        "ms" => Unit::Millisecond,
        _ => return None,
    };
    Some((naiad_core::jsnum::parse_number(&s[..num_end]), unit))
}

/// `new Date(str)` for the ISO 8601 forms ECMAScript defines, also with a space for the `T`;
/// `NaN` for anything else (v12 falls back to the browser's lenient parser there, which differs
/// between browsers).
fn iso_date(s: &str) -> Time {
    let b = s.as_bytes();
    let num = |from: usize, len: usize| -> Option<f64> {
        let part = s.get(from..from + len)?;
        part.bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| naiad_core::jsnum::parse_number(part))
    };
    let (year, mut i) = match b.first() {
        Some(b'+' | b'-') => {
            let y = num(1, 6).unwrap_or(f64::NAN);
            (if b[0] == b'-' { -y } else { y }, 7)
        }
        _ => (num(0, 4).unwrap_or(f64::NAN), 4),
    };
    if year.is_nan() || (b.first() == Some(&b'-') && year == 0.0) {
        return f64::NAN;
    }
    let (mut month, mut day) = (1.0, 1.0);
    if b.get(i) == Some(&b'-') {
        let Some(m) = num(i + 1, 2) else {
            return f64::NAN;
        };
        month = m;
        i += 3;
        if b.get(i) == Some(&b'-') {
            let Some(d) = num(i + 1, 2) else {
                return f64::NAN;
            };
            day = d;
            i += 3;
        }
    }
    let (mut h, mut mi, mut sec, mut ms, mut offset) = (0.0, 0.0, 0.0, 0.0, 0.0);
    if i < b.len() {
        // ISO 8601's `T`, or the space every browser also takes.
        if b[i] != b'T' && b[i] != b' ' {
            return f64::NAN;
        }
        let (Some(hh), true, Some(mm)) =
            (num(i + 1, 2), b.get(i + 3) == Some(&b':'), num(i + 4, 2))
        else {
            return f64::NAN;
        };
        (h, mi) = (hh, mm);
        i += 6;
        if b.get(i) == Some(&b':') {
            let Some(ss) = num(i + 1, 2) else {
                return f64::NAN;
            };
            sec = ss;
            i += 3;
            if b.get(i) == Some(&b'.') {
                let n = s[i + 1..]
                    .find(|c: char| !c.is_ascii_digit())
                    .unwrap_or(s.len() - i - 1);
                if n == 0 {
                    return f64::NAN;
                }
                ms = naiad_core::jsnum::parse_number(&s[i + 1..i + 1 + n.min(3)])
                    * 10f64.powi(3 - n.min(3) as i32);
                i += 1 + n;
            }
        }
        match b.get(i) {
            None => {}
            Some(b'Z') if i + 1 == b.len() => {}
            Some(&sign @ (b'+' | b'-')) if i + 6 == b.len() && b[i + 3] == b':' => {
                let (Some(oh), Some(om)) = (num(i + 1, 2), num(i + 4, 2)) else {
                    return f64::NAN;
                };
                if oh > 23.0 || om > 59.0 {
                    return f64::NAN;
                }
                offset = (oh * 60.0 + om) * if sign == b'+' { 1.0 } else { -1.0 };
            }
            _ => return f64::NAN,
        }
        if h > 24.0 || mi > 59.0 || sec > 59.0 || (h == 24.0 && (mi, sec, ms) != (0.0, 0.0, 0.0)) {
            return f64::NAN;
        }
    }
    if !(1.0..=12.0).contains(&month) || day < 1.0 || day > time::days_in_month(year, month - 1.0) {
        return f64::NAN;
    }
    let day_n = time::make_day(year, month - 1.0, day);
    let t = time::make_date(day_n, time::make_time(h, mi, sec, ms)) - offset * 60_000.0;
    time::time_clip(t)
}

impl Db {
    /// `setDiagramTitle`, `setAccTitle`, `setAccDescription` and the other directive setters
    /// write into [`Db::model`] directly; these are the ones with logic.
    pub fn set_includes(&mut self, txt: &str) {
        merge_tokens(&mut self.model.includes, txt);
    }

    /// `setExcludes`.
    pub fn set_excludes(&mut self, txt: &str) {
        merge_tokens(&mut self.model.excludes, txt);
    }

    /// `addSection`.
    pub fn add_section(&mut self, txt: &str) {
        self.current_section = txt.to_owned();
        self.model.sections.push(txt.to_owned());
    }

    /// `parseId`.
    fn parse_id(&mut self, id: Option<&str>) -> String {
        match id {
            Some(id) => id.to_owned(),
            None => {
                self.task_count += 1;
                format!("task{}", self.task_count)
            }
        }
    }

    /// `addTask(descr, data)`: `Err` where v12 throws (data made of tags only).
    pub fn add_task(&mut self, descr: &str, data: &str, range: Range) -> Result<(), DbError> {
        if self.raw.len() >= NODE_LIMIT {
            return Err(fail(
                "NODE_LIMIT",
                format!("The chart has more than {NODE_LIMIT} tasks."),
                range,
            ));
        }
        let ds = data.strip_prefix(':').unwrap_or(data);
        let mut parts: Vec<String> = ds.split(',').map(str::to_owned).collect();
        let mut flags = [false; 5];
        let mut matched = true;
        while matched {
            matched = false;
            for (k, tag) in TAGS.iter().enumerate() {
                let Some(first) = parts.first() else {
                    return Err(fail(
                        "GANTT_TASK_DATA",
                        "A task needs a date or a duration after its tags, e.g. `Task :done, 2024-01-01, 3d`.",
                        range,
                    ));
                };
                if trim(first) == *tag {
                    flags[k] = true;
                    parts.remove(0);
                    matched = true;
                }
            }
        }
        for p in &mut parts {
            *p = trim(p).to_owned();
        }
        let (id, start, end_data) = match parts.len() {
            1 => (
                Some(self.parse_id(None)),
                Start::PrevTaskEnd,
                parts[0].clone(),
            ),
            2 => (
                Some(self.parse_id(None)),
                Start::Data(parts[0].clone()),
                parts[1].clone(),
            ),
            3 => (
                Some(self.parse_id(Some(&parts[0]))),
                Start::Data(parts[1].clone()),
                parts[2].clone(),
            ),
            _ => (None, Start::Missing, String::new()),
        };
        let [active, done, crit, milestone, vert] = flags;
        let order = if vert {
            -1
        } else {
            self.last_order += 1;
            self.last_order - 1
        };
        let pos = self.raw.len();
        self.raw.push(RawTask {
            section: self.current_section.clone(),
            task: descr.to_owned(),
            id: id.clone(),
            prev_task_id: self.last_task_id.clone(),
            start,
            end_data,
            active,
            done,
            crit,
            milestone,
            vert,
            order,
            classes: Vec::new(),
            start_time: None,
            end_time: None,
            render_end_time: None,
            manual_end_time: false,
            processed: false,
            range,
        });
        // `taskDb[undefined]` is the key "undefined"; `__proto__` cannot be set on an object.
        let key = id.clone().unwrap_or_else(|| "undefined".into());
        if key != "__proto__" {
            self.by_id.insert(key, pos);
        }
        self.last_task_id = id;
        Ok(())
    }

    fn find(&self, id: &str) -> Option<usize> {
        self.by_id.get(id).copied()
    }

    /// `setClass(ids, className)`.
    fn set_class(&mut self, ids: &str, class: &str) {
        for id in ids.split(',') {
            if let Some(p) = self.find(id) {
                self.raw[p].classes.push(class.to_owned());
            }
        }
    }

    /// `setLink(ids, url)`.
    pub fn set_link(&mut self, ids: &str, url: &str) {
        for id in ids.split(',') {
            if self.find(id).is_some() {
                match self.model.links.iter_mut().find(|(k, _)| k == id) {
                    Some(entry) => entry.1 = url.to_owned(),
                    None => self.model.links.push((id.to_owned(), url.to_owned())),
                }
            }
        }
        self.set_class(ids, "clickable");
    }

    /// `setClickEvent(ids, functionName, args)`: callbacks need a browser, so only the class.
    pub fn set_click_event(&mut self, ids: &str) {
        self.set_class(ids, "clickable");
    }

    fn warn(&mut self, task: usize, code: &'static str, message: String) {
        if self
            .warned
            .iter()
            .any(|(t, c, m)| *t == task && *c == code && *m == message)
        {
            return;
        }
        self.warned.push((task, code, message.clone()));
        let range = self.raw[task].range;
        self.warnings
            .push(Diagnostic::warning(code, message, range));
    }

    fn unknown_ids(&mut self, task: usize, keyword: &str, ids: &[&str]) {
        let message = format!(
            "The `{keyword}` statement names unknown task id(s): {}. naiad uses the reference date 2000-01-01 where Mermaid uses today.",
            ids.join(", ")
        );
        self.warn(task, "GANTT_UNKNOWN_TASK", message);
    }

    fn today() -> Time {
        time::set_hours(REFERENCE_NOW, 0.0, 0.0, 0.0, 0.0)
    }

    /// `getStartDate`.
    fn start_date(&mut self, task: usize, s: &str) -> Result<Option<Time>, DbError> {
        let s = trim(s);
        let fmt = trim(&self.model.date_format).to_owned();
        if (fmt == "x" || fmt == "X") && !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()) {
            return Ok(Some(time::time_clip(naiad_core::jsnum::parse_number(s))));
        }
        if let Some(ids) = reference(s, "after") {
            let mut latest: Option<usize> = None;
            let mut unknown = Vec::new();
            for id in &ids {
                match self.find(id) {
                    None => unknown.push(*id),
                    Some(p) => {
                        let later = latest.is_none_or(|l| {
                            self.raw[p].end_time.unwrap_or(f64::NAN)
                                > self.raw[l].end_time.unwrap_or(f64::NAN)
                        });
                        if later {
                            latest = Some(p);
                        }
                    }
                }
            }
            if !unknown.is_empty() {
                self.unknown_ids(task, "after", &unknown);
            }
            return Ok(match latest {
                Some(l) => self.raw[l].end_time,
                None => Some(Self::today()),
            });
        }
        let range = self.raw[task].range;
        let t = dayjs::parse_strict(s, &fmt).map_err(|e| unsupported(&e, range))?;
        if !t.is_nan() {
            return Ok(Some(t));
        }
        let d = iso_date(s);
        let year = time::fields(d).map_or(f64::NAN, |f| f.year);
        if d.is_nan() || !(-10_000.0..=10_000.0).contains(&year) {
            return Err(fail(
                "GANTT_INVALID_DATE",
                format!("Invalid date: `{s}` does not match the date format `{fmt}`."),
                range,
            ));
        }
        Ok(Some(d))
    }

    /// `getEndDate`.
    fn end_date(&mut self, task: usize, prev: Time, s: &str) -> Result<Option<Time>, DbError> {
        let s = trim(s);
        if let Some(ids) = reference(s, "until") {
            let mut earliest: Option<usize> = None;
            let mut unknown = Vec::new();
            for id in &ids {
                match self.find(id) {
                    None => unknown.push(*id),
                    Some(p) => {
                        let earlier = earliest.is_none_or(|l| {
                            self.raw[p].start_time.unwrap_or(f64::NAN)
                                < self.raw[l].start_time.unwrap_or(f64::NAN)
                        });
                        if earlier {
                            earliest = Some(p);
                        }
                    }
                }
            }
            if !unknown.is_empty() {
                self.unknown_ids(task, "until", &unknown);
            }
            return Ok(match earliest {
                Some(e) => self.raw[e].start_time,
                None => Some(Self::today()),
            });
        }
        let fmt = trim(&self.model.date_format).to_owned();
        let range = self.raw[task].range;
        let parsed = dayjs::parse_strict(s, &fmt).map_err(|e| unsupported(&e, range))?;
        if !parsed.is_nan() {
            return Ok(Some(if self.model.inclusive_end_dates {
                dayjs::add(parsed, 1.0, Unit::Day)
            } else {
                parsed
            }));
        }
        let mut end = prev;
        match parse_duration(s) {
            None => self.warn(
                task,
                "GANTT_INVALID_DURATION",
                format!(
                    "`{s}` is neither a date in the format `{fmt}` nor a duration (e.g. `3d`); the task gets no duration."
                ),
            ),
            Some((n, unit)) => {
                let moved = dayjs::add(end, n, unit);
                if !moved.is_nan() {
                    end = moved;
                }
            }
        }
        Ok(Some(end))
    }

    /// The bytes one `is_invalid_date` works through, about: the format, and every entry it
    /// compares with (each list is searched more than once).
    fn check_cost(model: &GanttModel) -> usize {
        let entries: usize = model
            .includes
            .iter()
            .chain(&model.excludes)
            .map(|e| e.len() + 1)
            .sum();
        trim(&model.date_format).len() + 3 * entries + 1
    }

    /// `isInvalidDate(date, dateFormat, excludes, includes)`.
    fn is_invalid_date(&self, t: Time, range: Range) -> Result<bool, DbError> {
        let fmt = trim(&self.model.date_format);
        let formatted = dayjs::format(t, fmt).map_err(|e| unsupported(&e, range))?;
        let date_only = dayjs::format(t, "YYYY-MM-DD").expect("plain tokens");
        let has = |list: &[String], s: &str| list.iter().any(|x| x == s);
        if has(&self.model.includes, &formatted) || has(&self.model.includes, &date_only) {
            return Ok(false);
        }
        let first = if self.model.weekend_friday { 5.0 } else { 6.0 };
        let wd = dayjs::iso_weekday(t);
        if has(&self.model.excludes, "weekends") && (wd == first || wd == first + 1.0) {
            return Ok(true);
        }
        let name = dayjs::format(t, "dddd")
            .expect("plain tokens")
            .to_lowercase();
        if has(&self.model.excludes, &name) {
            return Ok(true);
        }
        Ok(has(&self.model.excludes, &formatted) || has(&self.model.excludes, &date_only))
    }

    /// Whether `t` is excluded, for the layout's exclude ranges.
    pub fn excluded(&self, t: Time) -> Result<bool, DbError> {
        self.is_invalid_date(t, Range::default())
    }

    /// `checkTaskDates` with `fixTaskDates`.
    fn check_task_dates(&mut self, pos: usize) -> Result<(), DbError> {
        let task = &self.raw[pos];
        if self.model.excludes.is_empty() || task.manual_end_time {
            return Ok(());
        }
        let range = task.range;
        let mut start = dayjs::add(task.start_time.unwrap_or(f64::NAN), 1.0, Unit::Day);
        let mut end = task.end_time.unwrap_or(f64::NAN);
        let max_end = dayjs::add(end, MAX_SHIFT_DAYS, Unit::Day);
        let mut invalid = false;
        let mut render_end = None;
        let per_day = Self::check_cost(&self.model);
        while start <= end {
            if !invalid {
                render_end = Some(end);
            }
            invalid = self.is_invalid_date(start, range)?;
            if invalid {
                end = dayjs::add(end, 1.0, Unit::Day);
                if end > max_end {
                    return Err(fail(
                        "GANTT_EXCLUDES",
                        "`excludes` leaves no day to end the task on within 10,000 days.",
                        range,
                    ));
                }
            }
            start = dayjs::add(start, 1.0, Unit::Day);
            self.checked_days += 1;
            self.check_bytes += per_day;
            if self.check_bytes > MAX_CHECK_BYTES {
                return Err(fail(
                    "GANTT_LIMIT",
                    "The tasks are too long to check against `excludes` with a `dateFormat`, `includes` and `excludes` this long.",
                    range,
                ));
            }
            if self.checked_days > MAX_CHECKED_DAYS {
                return Err(fail(
                    "GANTT_LIMIT",
                    format!(
                        "The tasks are too long to check against `excludes` (more than {MAX_CHECKED_DAYS} days in all)."
                    ),
                    range,
                ));
            }
        }
        let task = &mut self.raw[pos];
        task.end_time = Some(end);
        task.render_end_time = render_end;
        Ok(())
    }

    fn compile_task(&mut self, pos: usize) -> Result<bool, DbError> {
        let range = self.raw[pos].range;
        match self.raw[pos].start.clone() {
            Start::PrevTaskEnd => {
                let prev = self.raw[pos]
                    .prev_task_id
                    .clone()
                    .unwrap_or_else(|| "undefined".into());
                let Some(p) = self.find(&prev) else {
                    return Err(fail(
                        "GANTT_NO_PREVIOUS_TASK",
                        "A task with only a duration starts after the previous task, but it is the first task; give it a start date.",
                        range,
                    ));
                };
                self.raw[pos].start_time = self.raw[p].end_time;
            }
            Start::Data(s) => {
                if let Some(t) = self.start_date(pos, &s)? {
                    self.raw[pos].start_time = Some(t);
                }
            }
            Start::Missing => {
                return Err(fail(
                    "GANTT_TASK_DATA",
                    "A task takes at most three fields after its tags: an id, a start and an end or duration.",
                    range,
                ));
            }
        }
        if let Some(start) = self.raw[pos].start_time {
            let data = self.raw[pos].end_data.clone();
            let end = self.end_date(pos, start, &data)?;
            self.raw[pos].end_time = end;
            if end.is_some() {
                self.raw[pos].processed = true;
                self.raw[pos].manual_end_time = !dayjs::parse_strict(js_trim(&data), "YYYY-MM-DD")
                    .expect("plain tokens")
                    .is_nan();
                self.check_task_dates(pos)?;
            }
        }
        Ok(self.raw[pos].processed)
    }

    fn compile_tasks(&mut self) -> Result<bool, DbError> {
        let mut all = true;
        for pos in 0..self.raw.len() {
            self.compile_task(pos)?;
            all = all && self.raw[pos].processed;
        }
        Ok(all)
    }

    /// `getTasks()`: resolves every task. `Err` where v12 throws, or when a task cannot be
    /// resolved (v12 then draws it at `NaN`).
    pub fn finish(mut self) -> Result<(GanttModel, Vec<Diagnostic>), DbError> {
        let mut all = self.compile_tasks()?;
        let mut n = 0;
        while !all && n < MAX_DEPTH {
            all = self.compile_tasks()?;
            n += 1;
        }
        let mut tasks = Vec::with_capacity(self.raw.len());
        for r in self.raw {
            let (Some(start), Some(end)) = (r.start_time, r.end_time) else {
                return Err(fail(
                    "GANTT_UNRESOLVED",
                    "The task's dates cannot be resolved (an `after` or `until` that loops, or names a task that never resolves).",
                    r.range,
                ));
            };
            if start.is_nan() || end.is_nan() || r.render_end_time.is_some_and(f64::is_nan) {
                return Err(fail(
                    "GANTT_INVALID_DATE",
                    "The task's dates are out of range.",
                    r.range,
                ));
            }
            tasks.push(Task {
                id: r.id.unwrap_or_default(),
                section: r.section,
                task: r.task,
                start_time: start,
                end_time: end,
                render_end_time: r.render_end_time,
                manual_end_time: r.manual_end_time,
                classes: r.classes,
                active: r.active,
                done: r.done,
                crit: r.crit,
                milestone: r.milestone,
                vert: r.vert,
                order: r.order,
                range: r.range,
            });
        }
        self.model.tasks = tasks;
        Ok((self.model, self.warnings))
    }

    /// Sets the weekday.
    pub fn set_weekday(&mut self, w: Weekday) {
        self.model.weekday = w;
    }
}

fn unsupported(e: &dayjs::Unsupported, range: Range) -> DbError {
    fail(
        "GANTT_DATE_FORMAT",
        format!(
            "The date format token `{}` needs a dayjs plugin Mermaid does not load.",
            e.0
        ),
        range,
    )
}

/// Whether `t` and the day after are both excluded and so on: the excluded day ranges between
/// `min` and `max`, as v12's `drawExcludeDays` finds them.
pub fn exclude_ranges(
    model: &GanttModel,
    min: Time,
    max: Time,
) -> Result<Vec<(Time, Time)>, DbError> {
    let db = Db {
        model: model.clone(),
        ..Db::default()
    };
    let mut out = Vec::new();
    let mut range: Option<(Time, Time)> = None;
    let mut d = min;
    let mut n = 0;
    // Each day is checked as a task's days are: stop within a budget of the same size, as the
    // 10,000-day bound does, without a diagnostic (the ranges are decoration).
    let per_day = Db::check_cost(model);
    while d <= max && n < 10_000 && n * per_day < MAX_CHECK_BYTES {
        // v12 formats each day with the chart's `dateFormat`, which throws on tokens dayjs
        // cannot format.
        if db.excluded(d)? {
            range = Some(range.map_or((d, d), |(s, _)| (s, d)));
        } else if let Some(r) = range.take() {
            out.push(r);
        }
        d = dayjs::add(d, 1.0, Unit::Day);
        n += 1;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_dates() {
        assert_eq!(
            iso_date("2024-04-01"),
            time::utc(2024.0, 3.0, 1.0, 0.0, 0.0, 0.0, 0.0)
        );
        assert_eq!(
            iso_date("2024-04"),
            time::utc(2024.0, 3.0, 1.0, 0.0, 0.0, 0.0, 0.0)
        );
        assert_eq!(
            iso_date("2024-04-01T10:30:00.5+01:00"),
            time::utc(2024.0, 3.0, 1.0, 9.0, 30.0, 0.0, 500.0)
        );
        assert!(iso_date("2024-02-30").is_nan());
        assert!(iso_date("01.04.2024").is_nan());
    }

    #[test]
    fn durations() {
        assert_eq!(parse_duration(" 1.5h "), Some((1.5, Unit::Hour)));
        assert_eq!(parse_duration("90ms"), Some((90.0, Unit::Millisecond)));
        assert_eq!(parse_duration("2 days"), None);
        assert_eq!(parse_duration("1."), None);
    }
}
