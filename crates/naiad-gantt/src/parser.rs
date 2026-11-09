// Ported from mermaid 12.3.0, `src/diagrams/gantt/parser/gantt.jison` (its grammar and
// actions), `src/diagrams/gantt/ganttDetector.ts` and `src/diagrams/common/commonDb.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The gantt parser: jison's grammar is a list of one-line statements after `gantt`. Like
//! jison it stops at the first error.

use naiad_core::preprocess::{Preprocessed, diagram_start, js_trim, preprocess};
use naiad_core::{Diagnostic, Range};

use crate::db::{Db, DbError};
use crate::lexer::{Kind, Token, lex};
use crate::model::{GanttModel, Weekday};
use naiad_core::v12::{Cleaned, clean};

/// Whether `src` is a gantt chart, as v12's detector sees it (`/^\s*gantt/`).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("gantt")
}

/// `s.substr(n)` in UTF-16 units (the keyword prefixes are ASCII, so bytes).
fn after(s: &str, n: usize) -> String {
    s.get(n..).unwrap_or("").to_owned()
}

/// commonDb's `setAccDescription`: `\n` followed by white space becomes `\n`.
fn drop_indents(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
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

fn name(kind: Kind) -> &'static str {
    match kind {
        Kind::Nl => "a line break",
        Kind::Eof => "the end of the text",
        Kind::TaskData => "task data such as `:a1, 2024-01-01, 3d`",
        Kind::Invalid(s) => s,
        Kind::Gantt => "`gantt`",
        _ => "a statement",
    }
}

struct Parser<'a> {
    tokens: Vec<Token>,
    at: usize,
    cleaned: &'a Cleaned,
    db: Db,
}

impl Parser<'_> {
    fn range(&self, t: &Token) -> Range {
        let start = self.cleaned.at(t.span.0);
        let end = if t.span.1 > t.span.0 {
            self.cleaned.at(t.span.1 - 1) + 1
        } else {
            start
        };
        Range::new(start, end.max(start))
    }

    fn peek(&self) -> &Token {
        &self.tokens[self.at.min(self.tokens.len() - 1)]
    }

    fn bump(&mut self) -> Token {
        let t = self.peek().clone();
        self.at += 1;
        t
    }

    fn unexpected(&self, t: &Token, expected: &str) -> Diagnostic {
        Diagnostic::error(
            "UNEXPECTED",
            format!("Expected {expected}, found {}.", name(t.kind)),
            self.range(t),
        )
    }

    fn statement(&mut self, t: Token) -> Result<(), Diagnostic> {
        let range = self.range(&t);
        let m = &mut self.db.model;
        match t.kind {
            Kind::Weekday(day) => self.db.set_weekday(match day {
                "monday" => Weekday::Monday,
                "tuesday" => Weekday::Tuesday,
                "wednesday" => Weekday::Wednesday,
                "thursday" => Weekday::Thursday,
                "friday" => Weekday::Friday,
                "saturday" => Weekday::Saturday,
                _ => Weekday::Sunday,
            }),
            Kind::Weekend(day) => m.weekend_friday = day == "friday",
            Kind::DateFormat => m.date_format = after(&t.text, 11),
            Kind::InclusiveEndDates => m.inclusive_end_dates = true,
            Kind::TopAxis => {
                return Err(Diagnostic::error(
                    "GANTT_TOP_AXIS",
                    "Mermaid 12 fails on a `topAxis` statement (it calls a function that does not exist); set the `gantt.topAxis` option instead.",
                    range,
                ));
            }
            Kind::AxisFormat => m.axis_format = after(&t.text, 11),
            Kind::TickInterval => m.tick_interval = Some(after(&t.text, 13)),
            Kind::Excludes => self.db.set_excludes(&after(&t.text, 9)),
            Kind::Includes => self.db.set_includes(&after(&t.text, 9)),
            Kind::TodayMarker => m.today_marker = after(&t.text, 12),
            Kind::Title => m.title = after(&t.text, 6),
            Kind::AccTitle => {
                let v = self.bump();
                if v.kind != Kind::AccTitleValue {
                    return Err(self.unexpected(&v, "an accessible title"));
                }
                self.db.model.acc_title = js_trim(&v.text).to_owned();
            }
            Kind::AccDescr => {
                let v = self.bump();
                if v.kind != Kind::AccDescrValue {
                    return Err(self.unexpected(&v, "an accessible description"));
                }
                self.db.model.acc_descr = drop_indents(js_trim(&v.text));
            }
            Kind::AccDescrMultilineValue => m.acc_descr = drop_indents(js_trim(&t.text)),
            Kind::Section => self.db.add_section(&after(&t.text, 8)),
            Kind::TaskTxt => {
                let data = self.bump();
                if data.kind != Kind::TaskData {
                    return Err(self.unexpected(&data, "`:` and the task's data"));
                }
                let r = Range::new(range.start, self.range(&data).end);
                self.db
                    .add_task(&t.text, &data.text, r)
                    .map_err(to_diagnostic)?;
            }
            Kind::Click => self.click(&t.text),
            _ => return Err(self.unexpected(&t, "a statement")),
        }
        Ok(())
    }

    /// The `clickStatement` productions.
    fn click(&mut self, ids: &str) {
        let kind = |p: &Self| p.peek().kind;
        match kind(self) {
            Kind::CallbackName => {
                self.bump();
                if kind(self) == Kind::CallbackArgs {
                    self.bump();
                }
                self.db.set_click_event(ids);
                if kind(self) == Kind::Href {
                    let url = self.bump().text;
                    self.db.set_link(ids, &url);
                }
            }
            Kind::Href => {
                let url = self.bump().text;
                if kind(self) == Kind::CallbackName {
                    self.bump();
                    if kind(self) == Kind::CallbackArgs {
                        self.bump();
                    }
                    self.db.set_click_event(ids);
                }
                self.db.set_link(ids, &url);
            }
            _ => {}
        }
    }
}

fn to_diagnostic(e: DbError) -> Diagnostic {
    Diagnostic::error(e.code, e.message, e.range)
}

/// Parses a gantt chart and resolves its dates. Problems are error diagnostics; the model is
/// `None` when there is one. Without `pre`, the source is preprocessed here and the
/// preprocessor's diagnostics come first.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (Option<GanttModel>, Vec<Diagnostic>) {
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
    let cleaned = clean(src, pre);
    let mut p = Parser {
        tokens: lex(&cleaned.text),
        at: 0,
        cleaned: &cleaned,
        db: Db::default(),
    };
    if let Some(fm) = &pre.front_matter {
        if let Some(title) = &fm.title {
            p.db.model.title.clone_from(title);
        }
        p.db.model.display_mode = display_mode(src, fm);
    }
    let first = p.bump();
    if first.kind != Kind::Gantt {
        diagnostics.push(p.unexpected(&first, "`gantt`"));
        return (None, diagnostics);
    }
    loop {
        let t = p.bump();
        match t.kind {
            Kind::Nl => {}
            Kind::Eof => break,
            _ => {
                if let Err(d) = p.statement(t) {
                    diagnostics.push(d);
                    return (None, diagnostics);
                }
            }
        }
    }
    match p.db.finish() {
        Ok((model, warnings)) => {
            diagnostics.extend(warnings);
            (Some(model), diagnostics)
        }
        Err(e) => {
            diagnostics.push(to_diagnostic(e));
            (None, diagnostics)
        }
    }
}

/// The front matter's `displayMode`, as v12 keeps it: when truthy, as a string.
fn display_mode(src: &str, fm: &naiad_core::preprocess::FrontMatter) -> String {
    use naiad_core::yaml::{get, parse_yaml_range};
    let r = parse_yaml_range(src, fm.yaml_range.start, fm.yaml_range.end, "");
    r.value
        .as_map()
        .and_then(|map| get(map, "displayMode"))
        .filter(|v| v.truthy())
        .map(|v| v.to_js_string())
        .unwrap_or_default()
}
