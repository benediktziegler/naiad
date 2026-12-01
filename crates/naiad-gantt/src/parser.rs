// Ported from @mermaid-js/diagram-gantt 13.0.0-alpha.2, `src/parser/parser.ts`,
// `src/parser/detect.ts` and `src/parser/callbacks.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Gantt parser: recursive descent over the lexer's tokens, producing a [`GanttModel`] and
//! diagnostics. The grammar is v12's `gantt.jison`, ported rule for rule. Statements need no
//! separator. Unlike jison the parser does not stop at the first error: it reports it, skips
//! to the next statement and carries on. Nothing is scheduled here.
//!
//! Not ported: the typed AST, symbols, statement spans and the completion probe that
//! upstream's language services use.

use std::collections::{HashMap, HashSet};

use naiad_core::limits::limit_breach;
use naiad_core::parser_kit::{
    AstIds, KindSet, LineIndex, SourceView, SourceViewOptions, TokenStream, Utf16, cook, esc_name,
    is_space, kind, significant_tokens, skip_to, source_view, string,
};
use naiad_core::preprocess::{Preprocessed, diagram_start, js_trim, preprocess};
use naiad_core::{Diagnostic, Range, Severity};

use crate::lexer::lex;
use crate::model::{Call, Click, GanttModel, Section, Task};
use crate::tokens as t;

/// Whether `src` is a gantt chart, as v12's detector saw it (`/^\s*gantt/`).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("gantt")
}

/// Comments, directives and dropped `;`: trivia here.
const SKIPPED: KindSet = KindSet::of(&[kind::COMMENT, kind::DIRECTIVE, kind::SPACE]);
/// Where recovery stops: a line break, jison's `EOF`, the end.
const LINE_END: KindSet = KindSet::of(&[kind::NEWLINE, t::EOF, kind::EOF]);
/// Tokens that continue a statement on a later line (the values and closers of jison's start
/// conditions): recovery does not take them for the start of the next statement.
const CONTINUES: KindSet = KindSet::of(&[
    t::ACC_TITLE_VALUE,
    t::ACC_DESCR_VALUE,
    t::ACC_DESCR_MULTILINE_VALUE,
    t::ACC_DESCR_MULTILINE_END,
    t::CLICK_ID,
    t::CLICK_END,
    t::HREF,
    t::HREF_END,
    t::CALLBACK_NAME,
    t::CALLBACK_EMPTY_ARGS,
    t::CALLBACK_ARGS_OPEN,
    t::CALLBACK_ARGS,
    t::CALLBACK_ARGS_CLOSE,
    kind::ERROR,
]);

/// v12's `tags`, in the order `getTaskTags` tries them.
const TAGS: [&str; 5] = ["active", "done", "crit", "milestone", "vert"];

const HEADER: &[&str] = &["`gantt`"];
const STATEMENT: &[&str] = &[
    "a task such as `Design :a1, 2024-01-01, 3d`",
    "a section such as `section Planning`",
    "a setting such as `dateFormat YYYY-MM-DD`",
    "a statement such as `title` or `click`",
];
const TASK_DATA: &[&str] = &["task data such as `:3d` or `:a1, 2024-01-01, 3d`"];
const CLICK_ACTION: &[&str] = &[
    "a link such as `href \"https://…\"`",
    "a callback such as `call show()`",
];
const CLICK_IDS: &[&str] = &["task ids such as `a1,a2`"];
const LINK: &[&str] = &["a link between the quotes"];
const FUNCTION: &[&str] = &["a function name"];

/// A statement keyword v12 lexed as a task text because nothing follows it on its line: what
/// it needs, and how it is written.
fn bare_keyword(word: &str) -> Option<(&'static str, &'static str)> {
    Some(match word {
        "section" => ("a section name", "section <name>"),
        "title" => ("a title", "title <text>"),
        "dateformat" => ("a date format such as `YYYY-MM-DD`", "dateFormat <format>"),
        "axisformat" => ("an axis format such as `%Y-%m-%d`", "axisFormat <format>"),
        "tickinterval" => ("a tick interval such as `1week`", "tickInterval <interval>"),
        "includes" => ("days such as `weekends` or `2024-01-01`", "includes <days>"),
        "excludes" => ("days such as `weekends` or `2024-01-01`", "excludes <days>"),
        "todaymarker" => ("`off` or a style", "todayMarker <style>"),
        "weekday" => ("a day such as `monday`", "weekday <day>"),
        "weekend" => ("`friday` or `saturday`", "weekend <day>"),
        _ => return None,
    })
}

const HEADER_HINT: &str = "a gantt chart starts with `gantt`";
const TASK_HINT: &str = "a task is its text, `:` and its data, e.g. `Design :a1, 2024-01-01, 3d`";
const DATA_HINT: &str = "task data comes after the task text, e.g. `Design :3d`";
const DATE_HINT: &str = "a task text cannot start with a date such as `2024-01-01`";
const ACC_DESCRIPTION_HINT: &str = "write an accessible description as `accDescr: <text>`";
const DIRECTIVE_HINT: &str = "a directive is written `%%{init: {…}}%%`";
const CLICK_HINT: &str = "write `click <ids> href \"<url>\"` or `click <ids> call <function>()`";
const LINK_HINT: &str = "a link is written `href \"<url>\"` after `click <ids>`";
const CALL_HINT: &str = "a callback is written `call <function>()` after `click <ids>`";

/// The warning for a `click … call` (no interactions plugin runs callbacks in naiad).
pub const CALLBACK_IGNORED: &str = "CALLBACK_IGNORED";

/// Parses a gantt chart. Never fails: problems are error diagnostics. Without `pre`, the
/// source is preprocessed here and the preprocessor's diagnostics come first. A `click … call`
/// warns [`CALLBACK_IGNORED`].
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (GanttModel, Vec<Diagnostic>) {
    parse_with_limits(src, pre, &naiad_core::limits::Limits::default())
}

/// [`parse`] under a render's limits: `maxNodes` caps the sections and
/// tasks together (#721).
pub fn parse_with_limits(
    src: &str,
    pre: Option<&Preprocessed>,
    limits: &naiad_core::limits::Limits,
) -> (GanttModel, Vec<Diagnostic>) {
    let owned;
    let mut diagnostics = Vec::new();
    let pre = match pre {
        Some(p) => p,
        None => {
            owned = preprocess(src);
            diagnostics.extend(owned.diagnostics.iter().cloned());
            &owned
        }
    };
    let utf = Utf16::new(src);
    let mut p = GanttParser::new(&utf, pre, limits.max_nodes);
    p.header();
    p.document();
    diagnostics.extend(p.diags.iter().map(|(code, message, (s, e))| Diagnostic {
        code: (*code).to_owned(),
        message: message.clone(),
        severity: Severity::Error,
        range: utf.range(*s, *e),
    }));
    let mut model = p.model;
    model.sections = p.sections;
    model.tasks = p.tasks;
    model.clicks = p.clicks;
    // v12 set the front-matter title before parsing, so an in-text one replaces it.
    if model.title.is_none() {
        model.title = pre
            .front_matter
            .as_ref()
            .and_then(|f| f.title.clone())
            .filter(|t| !t.is_empty());
    }
    if let Some(call) = model.clicks.iter().find(|c| c.call.is_some()) {
        diagnostics.push(Diagnostic::warning(
            CALLBACK_IGNORED,
            "`click … call` is ignored: install the interactions plugin to run callbacks.",
            call.range,
        ));
    }
    (model, diagnostics)
}

/// Thrown inside the parser after a diagnostic is recorded; caught at statement level.
struct Stop;

type Rule<T = ()> = Result<T, Stop>;

/// JavaScript `formatExpected`: `a`, `a or b`, `a, b or c`.
fn format_expected(names: &[&str]) -> String {
    match names {
        [] => "something else".into(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

/// `s.slice(n)` in UTF-16 code units.
fn slice_units(s: &str, n: usize) -> String {
    let units: Vec<u16> = s.encode_utf16().collect();
    string(&units[n.min(units.len())..])
}

/// v12's common DB: `setAccDescription` folds the blanks after each line break
/// (`s.replace(/\n\s+/g, '\n')`).
fn description(text: &str, title: bool) -> String {
    if title {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '\n' {
            while chars
                .peek()
                .is_some_and(|&n| naiad_core::preprocess::is_space(n))
            {
                chars.next();
            }
        }
    }
    out
}

/// v12 `mergeTokens`: lower case, split on blanks and commas, each token once, appended.
fn merge_tokens(list: &mut Vec<String>, seen: &mut HashSet<String>, text: &str) {
    let lower = text.to_lowercase();
    for token in lower.split(|c: char| c == ',' || naiad_core::preprocess::is_space(c)) {
        if token.is_empty() || seen.contains(token) {
            continue;
        }
        seen.insert(token.to_owned());
        list.push(token.to_owned());
    }
}

/// Whether `part` is `^\s*tag\s*$`.
fn is_tag(part: &str, tag: &str) -> bool {
    js_trim(part) == tag
}

/// The tags and fields of task data, or `None` when it is only tags.
fn split_data(data: &str) -> Option<(Vec<String>, Vec<String>)> {
    let body = data.strip_prefix(':').unwrap_or(data);
    let parts: Vec<&str> = body.split(',').collect();
    let mut tags: Vec<String> = Vec::new();
    let mut k = 0;
    let mut found = true;
    while found {
        found = false;
        for tag in TAGS {
            let part = parts.get(k)?;
            if !is_tag(part, tag) {
                continue;
            }
            if !tags.iter().any(|t| t == tag) {
                tags.push(tag.to_owned());
            }
            k += 1;
            found = true;
        }
    }
    if k >= parts.len() {
        return None;
    }
    let fields = parts[k..].iter().map(|p| js_trim(p).to_owned()).collect();
    Some((tags, fields))
}

struct GanttParser<'a> {
    src: &'a [u16],
    view: SourceView,
    t: TokenStream,
    i: usize,
    ids: AstIds,
    diags: Vec<(&'static str, String, (usize, usize))>,
    lines: Option<LineIndex>,
    utf: &'a Utf16,
    model: GanttModel,
    seen_includes: HashSet<String>,
    seen_excludes: HashSet<String>,
    sections: Vec<Section>,
    tasks: Vec<Task>,
    clicks: Vec<Click>,
    /// v12 `taskCnt`: the tasks given an id `task<n>`.
    auto_ids: usize,
    /// Tasks per id, for `t:<id>@n`.
    task_ids: HashMap<String, usize>,
    /// An error at the end of the text was reported (the text ends inside a value).
    end_reported: bool,
    /// A header was read.
    header_seen: bool,
    /// jison's `EOF` token was read.
    eof_seen: bool,
    /// The first token of the statement being read.
    statement_start: usize,
    /// The integrator's cap on sections and tasks together (`maxNodes`).
    max_nodes: f64,
}

impl<'a> GanttParser<'a> {
    fn new(utf: &'a Utf16, pre: &Preprocessed, max_nodes: f64) -> Self {
        let src = &utf.units[..];
        let body = utf.unit(pre.body_start);
        let directives: Vec<(usize, usize)> = pre
            .directives
            .iter()
            .map(|d| (utf.unit(d.range.start), utf.unit(d.range.end)))
            .collect();
        let view = source_view(src, body, &directives, SourceViewOptions::default());
        let stream = lex(src, body, &view);
        let t = significant_tokens(stream, SKIPPED);
        Self {
            src,
            view,
            t,
            i: 0,
            ids: AstIds::default(),
            diags: Vec::new(),
            lines: None,
            utf,
            model: GanttModel::default(),
            seen_includes: HashSet::new(),
            seen_excludes: HashSet::new(),
            sections: Vec::new(),
            tasks: Vec::new(),
            clicks: Vec::new(),
            auto_ids: 0,
            task_ids: HashMap::new(),
            end_reported: false,
            header_seen: false,
            eof_seen: false,
            statement_start: 0,
            max_nodes,
        }
    }

    /// The cap on sections and tasks together, after each is added (#721).
    fn check_nodes(&mut self, range: (usize, usize)) {
        let count = self.sections.len() + self.tasks.len();
        if let Some(m) = limit_breach(count, self.max_nodes, "sections and tasks") {
            self.error("NODE_LIMIT", m, range);
        }
    }

    // ---- tokens -----------------------------------------------------------------------------

    fn kind_at(&self, j: usize) -> u16 {
        self.t.kind.get(j).copied().unwrap_or(kind::EOF)
    }

    fn kind(&self) -> u16 {
        self.kind_at(self.i)
    }

    /// Moves to the next token (stays on the last) and returns the index moved from.
    fn next(&mut self) -> usize {
        let j = self.i;
        if j + 1 < self.t.len() {
            self.i += 1;
        }
        j
    }

    fn start(&self, j: usize) -> usize {
        self.t.start.get(j).map_or(0, |&s| s as usize)
    }

    fn end(&self, j: usize) -> usize {
        self.t.end.get(j).map_or(0, |&s| s as usize)
    }

    /// A token's text as v12's parser read it (removed spans cut, entities decoded).
    fn raw(&self, j: usize) -> String {
        string(&cook(self.src, self.start(j), self.end(j), &self.view))
    }

    fn range(&self, j: usize) -> (usize, usize) {
        (self.start(j), self.end(j))
    }

    fn span(&self, a: usize, b: usize) -> (usize, usize) {
        (self.start(a), self.end(b))
    }

    fn bytes(&self, r: (usize, usize)) -> Range {
        self.utf.range(r.0, r.1)
    }

    fn statement_id(&mut self) -> String {
        self.ids.statement("st")
    }

    // ---- errors and recovery ----------------------------------------------------------------

    fn line_of(&mut self, at: usize) -> usize {
        let src = self.src;
        self.lines
            .get_or_insert_with(|| LineIndex::new(src))
            .line(at)
            + 1
    }

    fn error(&mut self, code: &'static str, message: String, range: (usize, usize)) {
        self.diags.push((code, message, range));
    }

    /// How an error message names the current token.
    fn found(&self) -> String {
        let k = self.kind();
        if k == kind::EOF || k == t::EOF {
            return "the end of the text".into();
        }
        if k == kind::NEWLINE {
            return "a line break".into();
        }
        let raw = self.raw(self.i);
        let text = js_trim(&raw);
        if text.is_empty() {
            return "the end of the text".into();
        }
        let line = text.split(['\n', '\r']).next().unwrap_or("");
        let units: Vec<u16> = line.encode_utf16().collect();
        let cut = &units[..units.len().min(24)];
        if cut.len() < text.encode_utf16().count() {
            format!("`{}…`", string(cut))
        } else {
            format!("`{text}`")
        }
    }

    /// Reports what was found where `names` were expected, then stops the statement.
    fn fail<T>(
        &mut self,
        names: &[&str],
        hint: Option<&str>,
        at: Option<(usize, usize)>,
    ) -> Rule<T> {
        let at = at.unwrap_or_else(|| self.range(self.i));
        let mut message = format!("Expected {}, got {}.", format_expected(names), self.found());
        if let Some(hint) = hint {
            message.pop();
            message.push_str(&format!("; {hint}."));
        }
        if self.kind() == kind::EOF || at.0 >= self.src.len() {
            self.end_reported = true;
        }
        self.error("UNEXPECTED", message, at);
        Err(Stop)
    }

    /// Tokens `a` to `b` without the blanks and line breaks after them (never empty).
    fn trimmed_range(&self, a: usize, b: usize) -> (usize, usize) {
        let (s, mut e) = self.span(a, b);
        while e > s + 1 && is_space(u32::from(self.src[e - 1])) {
            e -= 1;
        }
        (s, e)
    }

    /// The empty range after token `j`'s text and blanks on its first line.
    fn line_end_in(&self, j: usize) -> (usize, usize) {
        let mut p = self.start(j);
        let end = self.end(j).max(p);
        while p < end && !self.breaks_in(p, p + 1) {
            p += 1;
        }
        (p, p)
    }

    /// Whether the source has a line break in `[from, to)`.
    fn breaks_in(&self, from: usize, to: usize) -> bool {
        self.src[from.min(self.src.len())..to.min(self.src.len())]
            .iter()
            .any(|&c| c == 10 || c == 13)
    }

    /// Whether the token at `j` starts a line: a line break lies between `from` and it.
    fn starts_line(&self, from: usize, j: usize) -> bool {
        !CONTINUES.has(self.kind_at(j)) && self.breaks_in(from, self.start(j))
    }

    /// Skips to the next statement after an error.
    fn recover(&mut self) {
        let first = self.statement_start;
        if self.i > first && self.starts_line(self.start(first), self.i) {
            return;
        }
        let end = skip_to(&self.t, self.i, LINE_END);
        if end == self.i {
            return;
        }
        let mut k = self.i + 1;
        while k < end && !self.starts_line(self.start(k - 1), k) {
            k += 1;
        }
        self.i = k.min(self.t.len() - 1);
    }

    /// Runs one statement rule; on failure, skips to the next statement.
    fn statement(&mut self, rule: fn(&mut Self) -> Rule) {
        self.statement_start = self.i;
        if rule(self).is_err() {
            self.recover();
        }
    }

    // ---- grammar ----------------------------------------------------------------------------

    /// `gantt`. Without it the rest is still read.
    fn header(&mut self) {
        self.statement(|p| {
            if p.kind() != t::GANTT {
                return p.fail(HEADER, Some(HEADER_HINT), None);
            }
            p.take_header();
            Ok(())
        });
    }

    fn take_header(&mut self) {
        self.header_seen = true;
        self.next();
        self.statement_id();
    }

    /// `document EOF`.
    fn document(&mut self) {
        loop {
            let k = self.kind();
            if k == kind::EOF {
                break;
            }
            if k == t::EOF {
                self.eof_seen = true;
                self.next();
                // `next` stays on the last token, which is the stream's EOF.
                if self.kind() == t::EOF {
                    break;
                }
                continue;
            }
            if k == kind::NEWLINE {
                let before = self.i;
                self.next();
                if self.i == before {
                    break;
                }
                continue;
            }
            self.statement(Self::line);
        }
        if !self.eof_seen && !self.end_reported {
            self.ends_in_value();
        }
    }

    /// jison `statement`.
    fn line(&mut self) -> Rule {
        let k = self.kind();
        match k {
            t::DATE_FORMAT => self.value_setting(Setting::DateFormat, 11),
            t::AXIS_FORMAT => self.value_setting(Setting::AxisFormat, 11),
            t::TICK_INTERVAL => self.value_setting(Setting::TickInterval, 13),
            t::INCLUDES => self.value_setting(Setting::Includes, 9),
            t::EXCLUDES => self.value_setting(Setting::Excludes, 9),
            t::TODAY_MARKER => self.value_setting(Setting::TodayMarker, 12),
            t::TASK_TEXT => self.task(),
            t::SECTION => self.section(),
            t::CLICK_KEYWORD => self.click(),
            t::TITLE => self.title_statement(),
            t::ACC_TITLE | t::ACC_DESCR => self.acc_statement(k),
            t::ACC_DESCR_MULTILINE => self.multiline_description(),
            t::INCLUSIVE_END_DATES | t::TOP_AXIS => self.flag_setting(k),
            t::WEEKDAY_MONDAY..=t::WEEKEND_SATURDAY => self.week_setting(k),
            t::GANTT => {
                if !self.header_seen {
                    self.take_header();
                    Ok(())
                } else {
                    self.fail(
                        STATEMENT,
                        Some("`gantt` starts the chart and comes only once"),
                        None,
                    )
                }
            }
            t::OPEN_DIRECTIVE => self.open_directive(),
            _ if CONTINUES.has(k) => {
                // The rest of a value whose opener recovery skipped: already reported.
                self.next();
                Ok(())
            }
            _ => {
                let hint = match k {
                    t::TASK_DATA | t::COLON => Some(DATA_HINT),
                    t::DATE => Some(DATE_HINT),
                    t::ACC_DESCRIPTION => Some(ACC_DESCRIPTION_HINT),
                    t::HREF_KEYWORD => Some(LINK_HINT),
                    t::CALL_KEYWORD => Some(CALL_HINT),
                    _ => None,
                };
                self.fail(STATEMENT, hint, None)
            }
        }
    }

    /// `%%{` where no directive starts.
    fn open_directive(&mut self) -> Rule {
        let j = self.next();
        let mut end = self.end(j);
        if self.kind() == kind::ERROR {
            let e = self.next();
            end = end.max(self.end(e));
        }
        let at = self.start(j);
        let line = self.line_of(at);
        self.error(
            "UNEXPECTED",
            format!("Unexpected `%%{{` at line {line}: {DIRECTIVE_HINT}, and a comment `%% …`."),
            (at, end),
        );
        Err(Stop)
    }

    /// `dateFormat`, `axisFormat`, `tickInterval`, `includes`, `excludes`, `todayMarker`.
    fn value_setting(&mut self, setting: Setting, prefix: usize) -> Rule {
        let j = self.next();
        let value = slice_units(&self.raw(j), prefix);
        let m = &mut self.model;
        match setting {
            Setting::DateFormat => m.date_format = value,
            Setting::AxisFormat => m.axis_format = value,
            Setting::TickInterval => m.tick_interval = Some(value),
            Setting::TodayMarker => m.today_marker = value,
            Setting::Includes => merge_tokens(&mut m.includes, &mut self.seen_includes, &value),
            Setting::Excludes => merge_tokens(&mut m.excludes, &mut self.seen_excludes, &value),
        }
        self.statement_id();
        Ok(())
    }

    /// `inclusiveEndDates`; `topAxis`.
    fn flag_setting(&mut self, k: u16) -> Rule {
        self.next();
        if k == t::TOP_AXIS {
            self.model.top_axis = true;
        } else {
            self.model.inclusive_end_dates = true;
        }
        self.statement_id();
        Ok(())
    }

    /// `weekday <day>`, `weekend friday|saturday`.
    fn week_setting(&mut self, k: u16) -> Rule {
        self.next();
        const DAYS: [&str; 7] = [
            "monday",
            "tuesday",
            "wednesday",
            "thursday",
            "friday",
            "saturday",
            "sunday",
        ];
        if k <= t::WEEKDAY_SUNDAY {
            self.model.weekday = Some(DAYS[usize::from(k - t::WEEKDAY_MONDAY)].to_owned());
        } else {
            self.model.weekend = if k == t::WEEKEND_FRIDAY {
                "friday"
            } else {
                "saturday"
            }
            .to_owned();
        }
        self.statement_id();
        Ok(())
    }

    /// `title`: v12 `setDiagramTitle($1.substr(6))`; the last one wins.
    fn title_statement(&mut self) -> Rule {
        let j = self.next();
        let text = slice_units(&self.raw(j), 6);
        let id = self.statement_id();
        self.model.title = Some(text);
        self.model.title_ast = Some(id);
        Ok(())
    }

    /// `acc_title acc_title_value` or `acc_descr acc_descr_value`, trimmed.
    fn acc_statement(&mut self, k: u16) -> Rule {
        let first = self.next();
        let value = self.next();
        if self.kind() == kind::EOF {
            self.empty_value_at_end(k, first);
            return Err(Stop);
        }
        let title = k == t::ACC_TITLE;
        let raw = self.raw(value);
        let text = description(js_trim(&raw), title);
        if title {
            self.model.acc_title = text;
        } else {
            self.model.acc_descr = text;
        }
        self.statement_id();
        Ok(())
    }

    /// `accDescr { … }`: the text up to `}`, trimmed.
    fn multiline_description(&mut self) -> Rule {
        let open = self.next();
        let mut text = None;
        if self.kind() == t::ACC_DESCR_MULTILINE_VALUE {
            let value = self.next();
            if self.kind() != t::ACC_DESCR_MULTILINE_END {
                return self.unclosed(
                    "UNCLOSED_DESCRIPTION",
                    "description",
                    "accDescr {",
                    "}",
                    open,
                );
            }
            let raw = self.raw(value);
            text = Some(description(js_trim(&raw), false));
        }
        self.next();
        if let Some(text) = text {
            self.model.acc_descr = text;
        }
        self.statement_id();
        Ok(())
    }

    /// `section`: v12 `addSection($1.substr(8))`.
    fn section(&mut self) -> Rule {
        let j = self.next();
        let text = slice_units(&self.raw(j), 8);
        let ast = self.ids.subgraph(js_trim(&text));
        self.sections.push(Section { ast, text });
        let range = (self.start(j), self.end(j));
        self.check_nodes(range);
        Ok(())
    }

    /// `taskTxt taskData`: v12 `addTask($1, $2)`.
    fn task(&mut self) -> Rule {
        let text_at = self.next();
        let k = self.kind();
        if k != t::TASK_DATA {
            let raw = self.raw(text_at);
            let word = js_trim(&raw).to_lowercase();
            let bare = if k == t::COLON {
                None
            } else {
                bare_keyword(&word)
            };
            if let Some((needs, written)) = bare {
                let at = self.line_end_in(text_at);
                let hint = format!("write it as `{written}`");
                return self.fail(&[needs], Some(&hint), Some(at));
            }
            if k == t::COLON {
                return self.fail(TASK_DATA, None, None);
            }
            let at = self.trimmed_range(text_at, text_at);
            return self.fail(TASK_DATA, Some(TASK_HINT), Some(at));
        }
        let data_at = self.next();
        let text = self.raw(text_at);
        let data = self.raw(data_at);
        let span = self.span(text_at, data_at);
        let range = self.bytes(span);
        let data_range = self.bytes(self.range(data_at));
        let Some((tags, fields)) = split_data(&data) else {
            // v12's `addTask` threw a TypeError here.
            self.statement_id();
            let at = self.range(data_at);
            self.error(
                "GANTT_TASK_NO_DATA",
                "A task needs a start, an end or a duration after its tags, e.g. `Design :done, 2024-01-01, 3d`.".into(),
                at,
            );
            return Ok(());
        };
        let many = fields.len() >= 3;
        let too_many = fields.len() > 3;
        let id = if !many {
            self.auto_ids += 1;
            format!("task{}", self.auto_ids)
        } else if !too_many {
            fields[0].clone()
        } else {
            String::new()
        };
        let ast = if too_many {
            self.statement_id()
        } else {
            let n = self.task_ids.entry(id.clone()).or_insert(0);
            *n += 1;
            if *n == 1 {
                format!("t:{}", esc_name(&id))
            } else {
                format!("t:{}@{n}", esc_name(&id))
            }
        };
        let prev_id = self
            .tasks
            .last()
            .filter(|p| p.fields.len() <= 3)
            .map(|p| p.id.clone());
        let section = self.sections.len().checked_sub(1);
        let end = fields[if many { 2 } else { fields.len() - 1 }].clone();
        let start = (fields.len() > 1).then(|| fields[if many { 1 } else { 0 }].clone());
        self.tasks.push(Task {
            ast,
            id,
            text,
            tags,
            fields,
            end,
            start,
            section,
            prev_id,
            range,
            data_range,
        });
        self.check_nodes(span);
        Ok(())
    }

    /// `clickStatement`: `click <ids>`, then `call …` and/or `href "…"`, either first.
    fn click(&mut self) -> Rule {
        let first = self.next();
        if self.kind() != t::CLICK_ID || self.end(self.i) == self.start(self.i) {
            return self.fail(CLICK_IDS, Some(CLICK_HINT), None);
        }
        let ids_at = self.next();
        let ids: Vec<String> = self.raw(ids_at).split(',').map(str::to_owned).collect();
        if self.kind() == t::CLICK_END {
            self.next();
        }
        let mut href = None;
        let mut call = None;
        let last;
        match self.kind() {
            t::CALL_KEYWORD => {
                let (c, l) = self.callback()?;
                call = Some(c);
                last = if self.kind() == t::HREF_KEYWORD {
                    let (h, l) = self.link()?;
                    href = Some(h);
                    l
                } else {
                    l
                };
            }
            t::HREF_KEYWORD => {
                let (h, l) = self.link()?;
                href = Some(h);
                last = if self.kind() == t::CALL_KEYWORD {
                    let (c, l) = self.callback()?;
                    call = Some(c);
                    l
                } else {
                    l
                };
            }
            _ => {
                let wrapped = self.breaks_in(self.start(first), self.end(first));
                let at = if wrapped {
                    self.line_end_in(first)
                } else {
                    self.trimmed_range(first, ids_at)
                };
                return self.fail(CLICK_ACTION, Some(CLICK_HINT), Some(at));
            }
        }
        let ast = self.ids.statement("click");
        let range = self.bytes(self.span(first, last));
        self.clicks.push(Click {
            ast,
            ids,
            href,
            call,
            range,
        });
        Ok(())
    }

    /// `call <name>(<args>)`, `call <name>()`. Returns the call and its last token.
    fn callback(&mut self) -> Rule<(Call, usize)> {
        let keyword = self.next();
        if self.kind() != t::CALLBACK_NAME {
            return self.fail(FUNCTION, Some(CALL_HINT), None);
        }
        let name_at = self.next();
        let name = self.raw(name_at);
        let k = self.kind();
        if k == t::CALLBACK_EMPTY_ARGS {
            let last = self.next();
            return Ok((Call { name, args: None }, last));
        }
        if k != t::CALLBACK_ARGS_OPEN {
            self.end_reported = true;
            let line = self.line_of(self.start(keyword));
            let at = self.first_line(keyword, name_at);
            self.error(
                "UNCLOSED_CALLBACK",
                format!(
                    "The `call` at line {line} has no `(` after its function name. Write it as `call <function>()`."
                ),
                at,
            );
            return Err(Stop);
        }
        let open = self.next();
        let args_at = self.next();
        if self.kind() != t::CALLBACK_ARGS_CLOSE {
            return self.unclosed(
                "UNCLOSED_CALLBACK_ARGS",
                "callback arguments",
                "(",
                ")",
                open,
            );
        }
        let args = self.raw(args_at);
        let last = self.next();
        Ok((
            Call {
                name,
                args: Some(args),
            },
            last,
        ))
    }

    /// `href "<url>"`. Returns the link and its last token.
    fn link(&mut self) -> Rule<(String, usize)> {
        let open = self.next();
        if self.kind() != t::HREF {
            return self.fail(LINK, Some(LINK_HINT), None);
        }
        let at = self.next();
        let url = self.raw(at);
        if self.kind() != t::HREF_END {
            return self.unclosed("UNCLOSED_STRING", "link", "href \"", "\"", open);
        }
        let last = self.next();
        Ok((url, last))
    }

    /// The source range from token `a` to the end of the first line of token `b`.
    fn first_line(&self, a: usize, b: usize) -> (usize, usize) {
        let start = self.start(a);
        let mut end = self.start(b);
        let stop = self.end(b);
        while end < stop && !self.breaks_in(end, end + 1) {
            end += 1;
        }
        (start, end.max(self.end(a)))
    }

    /// A value that runs to the end of the text: its opener at token `open` is never closed.
    fn unclosed<T>(
        &mut self,
        code: &'static str,
        what: &str,
        opener: &str,
        closer: &str,
        open: usize,
    ) -> Rule<T> {
        self.end_reported = true;
        let line = self.line_of(self.start(open));
        let at = self.range(open);
        self.error(
            code,
            format!(
                "Unclosed {what}: the `{opener}` at line {line} has no closing `{closer}`. Add `{closer}` after it."
            ),
            at,
        );
        Err(Stop)
    }

    /// The text ended inside a value and no statement reported it: report it at its opener.
    fn ends_in_value(&mut self) {
        for j in (0..self.t.len()).rev() {
            let k = self.kind_at(j);
            let at = self.start(j);
            let _: Rule = match k {
                t::ACC_DESCR_MULTILINE => {
                    self.unclosed("UNCLOSED_DESCRIPTION", "description", "accDescr {", "}", j)
                }
                t::HREF_KEYWORD => self.unclosed("UNCLOSED_STRING", "link", "href \"", "\"", j),
                t::CALLBACK_ARGS_OPEN => {
                    self.unclosed("UNCLOSED_CALLBACK_ARGS", "callback arguments", "(", ")", j)
                }
                t::ACC_TITLE | t::ACC_DESCR => {
                    self.empty_value_at_end(k, j);
                    Ok(())
                }
                t::CALL_KEYWORD | t::CLICK_KEYWORD => {
                    self.end_reported = true;
                    let call = k == t::CALL_KEYWORD;
                    let line = self.line_of(at);
                    let range = self.line_end_in(j);
                    self.error(
                        "UNEXPECTED",
                        format!(
                            "The `{}` at line {line} runs to the end of the text; {}.",
                            if call { "call" } else { "click" },
                            if call { CALL_HINT } else { CLICK_HINT }
                        ),
                        range,
                    );
                    Ok(())
                }
                _ => continue,
            };
            return;
        }
    }

    /// `accTitle:` or `accDescr:` with nothing after it at the very end.
    fn empty_value_at_end(&mut self, k: u16, keyword: usize) {
        self.end_reported = true;
        let word = if k == t::ACC_TITLE {
            "accTitle"
        } else {
            "accDescr"
        };
        let at = self.line_end_in(keyword);
        self.error(
            "UNEXPECTED",
            format!("Expected text, got the end of the text; write it as `{word}: <text>`."),
            at,
        );
    }
}

#[derive(Clone, Copy)]
enum Setting {
    DateFormat,
    AxisFormat,
    TickInterval,
    Includes,
    Excludes,
    TodayMarker,
}
