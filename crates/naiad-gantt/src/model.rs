// Ported from mermaid 12.3.0, `src/diagrams/gantt/ganttDb.js`: what the DB holds after parsing
// and `getTasks()`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The gantt model.

use naiad_core::Range;
use serde::Serialize;

use crate::time::Time;

/// The day a week starts on for `tickInterval` weeks (`weekday …`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Weekday {
    /// `weekday monday`.
    Monday,
    /// `weekday tuesday`.
    Tuesday,
    /// `weekday wednesday`.
    Wednesday,
    /// `weekday thursday`.
    Thursday,
    /// `weekday friday`.
    Friday,
    /// `weekday saturday`.
    Saturday,
    /// The default.
    #[default]
    Sunday,
}

impl Weekday {
    /// 0 (Sunday) – 6.
    pub fn index(self) -> u8 {
        match self {
            Weekday::Sunday => 0,
            Weekday::Monday => 1,
            Weekday::Tuesday => 2,
            Weekday::Wednesday => 3,
            Weekday::Thursday => 4,
            Weekday::Friday => 5,
            Weekday::Saturday => 6,
        }
    }

    /// The lower-case name.
    pub fn name(self) -> &'static str {
        match self {
            Weekday::Sunday => "sunday",
            Weekday::Monday => "monday",
            Weekday::Tuesday => "tuesday",
            Weekday::Wednesday => "wednesday",
            Weekday::Thursday => "thursday",
            Weekday::Friday => "friday",
            Weekday::Saturday => "saturday",
        }
    }
}

/// A task (a bar, a milestone or a vertical marker), with its dates resolved.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    /// The id: written, or `task<n>`.
    pub id: String,
    /// The section the task is in; empty before the first `section`.
    pub section: String,
    /// The task text as written before the `:`, untrimmed.
    pub task: String,
    /// The start.
    pub start_time: Time,
    /// The end.
    pub end_time: Time,
    /// Where the bar ends when `excludes` moved the end past excluded days.
    pub render_end_time: Option<Time>,
    /// The end was a `YYYY-MM-DD` date, so `excludes` does not move it.
    pub manual_end_time: bool,
    /// Classes from `click` statements (`clickable`).
    pub classes: Vec<String>,
    /// `active`.
    pub active: bool,
    /// `done`.
    pub done: bool,
    /// `crit`.
    pub crit: bool,
    /// `milestone`.
    pub milestone: bool,
    /// `vert`: a vertical marker line.
    pub vert: bool,
    /// The row: declaration order, `-1` for markers.
    pub order: i64,
    /// The task's line in the source.
    #[serde(skip)]
    pub range: Range,
}

/// A parsed gantt chart.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GanttModel {
    /// `title`, or the front matter's.
    pub title: String,
    /// `accTitle`.
    pub acc_title: String,
    /// `accDescr`.
    pub acc_descr: String,
    /// `dateFormat`, as written (untrimmed); empty when unset.
    pub date_format: String,
    /// `axisFormat`, as written; empty when unset.
    pub axis_format: String,
    /// `tickInterval`, as written.
    pub tick_interval: Option<String>,
    /// `todayMarker`, as written. naiad draws no today marker.
    pub today_marker: String,
    /// `includes`, lower case.
    pub includes: Vec<String>,
    /// `excludes`, lower case.
    pub excludes: Vec<String>,
    /// `inclusiveEndDates`.
    pub inclusive_end_dates: bool,
    /// `weekday`.
    pub weekday: Weekday,
    /// `weekend friday` (else Saturday).
    pub weekend_friday: bool,
    /// The front matter's `displayMode`.
    pub display_mode: String,
    /// The sections, in order (repeats kept).
    pub sections: Vec<String>,
    /// Task links (`click … href`), by task id.
    pub links: Vec<(String, String)>,
    /// The tasks, in declaration order.
    pub tasks: Vec<Task>,
}
