// Ported from @mermaid-js/diagram-gantt 13.0.0-alpha.2, `src/model.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The gantt model: what v12's DB stored, unscheduled.

use naiad_core::Range;
use serde::Serialize;

/// A parsed gantt chart.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GanttModel {
    /// The accessible title.
    pub acc_title: String,
    /// The accessible description.
    pub acc_descr: String,
    /// `dateFormat`, as written after the keyword (`''` when unset).
    pub date_format: String,
    /// `axisFormat`, as written (`''` when unset).
    pub axis_format: String,
    /// `todayMarker`, as written (`''` when unset).
    pub today_marker: String,
    /// `includes`: lower-case tokens, each once.
    pub includes: Vec<String>,
    /// `excludes`: lower-case tokens, each once.
    pub excludes: Vec<String>,
    /// `inclusiveEndDates`.
    pub inclusive_end_dates: bool,
    /// `topAxis`.
    pub top_axis: bool,
    /// `weekend friday|saturday` (`saturday` by default).
    pub weekend: String,
    /// Section statements in source order.
    pub sections: Vec<Section>,
    /// Tasks in source order.
    pub tasks: Vec<Task>,
    /// `click` statements in source order.
    pub clicks: Vec<Click>,
    /// `tickInterval`, as written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tick_interval: Option<String>,
    /// `weekday <day>`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weekday: Option<String>,
    /// The last `title`, else the front-matter title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The AST id of the last `title` statement.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_ast: Option<String>,
}

impl Default for GanttModel {
    fn default() -> Self {
        Self {
            acc_title: String::new(),
            acc_descr: String::new(),
            date_format: String::new(),
            axis_format: String::new(),
            today_marker: String::new(),
            includes: Vec::new(),
            excludes: Vec::new(),
            inclusive_end_dates: false,
            top_axis: false,
            weekend: "saturday".into(),
            sections: Vec::new(),
            tasks: Vec::new(),
            clicks: Vec::new(),
            tick_interval: None,
            weekday: None,
            title: None,
            title_ast: None,
        }
    }
}

/// A `section` statement.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Section {
    /// AST id, such as `s:Planning`.
    pub ast: String,
    /// The name as written after `section `.
    pub text: String,
}

/// A task, as written.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    /// AST id: `t:<id>`, `t:<id>@<n>` for a repeated id, or a statement id.
    pub ast: String,
    /// Its id: written, `task<n>`, or `''` (more than three fields).
    pub id: String,
    /// The task text as written.
    pub text: String,
    /// Its tags (`active`, `done`, `crit`, `milestone`, `vert`), each once.
    pub tags: Vec<String>,
    /// The data fields after the tags, trimmed.
    pub fields: Vec<String>,
    /// The end or duration field.
    pub end: String,
    /// The start field, when there are at least two fields.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    /// The index of the section it is under.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section: Option<usize>,
    /// The previous task's id, for a task with no start.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prev_id: Option<String>,
    /// The text and data in the source.
    #[serde(skip)]
    pub range: Range,
    /// The data in the source.
    #[serde(skip)]
    pub data_range: Range,
}

impl Task {
    /// Whether it has `tag`.
    pub fn has(&self, tag: &str) -> bool {
        self.tags.iter().any(|t| t == tag)
    }
}

/// A `click` statement.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Click {
    /// AST id, such as `click:1`.
    pub ast: String,
    /// The task ids, split at `,`.
    pub ids: Vec<String>,
    /// `href "<url>"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub href: Option<String>,
    /// `call <name>(<args>)`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub call: Option<Call>,
    /// The statement in the source.
    #[serde(skip)]
    pub range: Range,
}

/// A `call` of a click.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Call {
    /// The function name.
    pub name: String,
    /// The arguments as written, when there are parentheses with something in them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub args: Option<String>,
}
