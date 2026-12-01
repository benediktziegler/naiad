// Ported from @mermaid-js/diagram-timeline 13.0.0-alpha.2, `src/parser/parser.ts` and
// `src/parser/detect.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Timeline parser: recursive descent over the lexer's tokens, producing a [`TimelineModel`]
//! and diagnostics. The grammar is v12's `timeline.jison`, ported rule for rule: every token
//! starts a statement, and line breaks are only skipped. jison rejects a first token that is
//! not the header, a header keyword later, a `:` that starts no event, and a text that ends
//! inside an accessibility value; v12's DB adds an event before any period. Unlike jison the
//! parser does not stop at the first error: it reports it, skips to the next line and carries
//! on.
//!
//! Not ported: the typed AST, statement spans and the completion probe that upstream's
//! language services use.

use naiad_core::parser_kit::{
    AstIds, KindSet, LineIndex, SourceView, SourceViewOptions, TokenStream, Utf16, cook, kind,
    source_view, string,
};
use naiad_core::preprocess::{Preprocessed, diagram_start, js_trim, preprocess};
use naiad_core::{Diagnostic, Severity};

use crate::lexer::lex;
use crate::model::{Direction, Event, Period, Section, TimelineModel};
use crate::tokens as t;

/// Whether `src` is a timeline, as v12's detector saw it (`/^\s*timeline/`, case-sensitive).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("timeline")
}

const SKIPPED: KindSet = KindSet::of(&[kind::COMMENT, kind::DIRECTIVE, kind::SPACE]);

const HEADER: &[&str] = &["`timeline`"];
const TEXT: &[&str] = &["text"];
const STATEMENT: &[&str] = &[
    "a time period such as `2002`",
    "an event such as `: LinkedIn`",
    "a statement such as `section` or `title`",
];
const HEADER_HINT: &str = "a timeline starts with `timeline`, `timeline LR` or `timeline TD`";
const EVENT_HINT: &str = "an event is `:`, a blank and its text, e.g. `2002 : LinkedIn`";
const EVENT_BEFORE_PERIOD: &str = "An event needs a time period before it: write it as `<period> : <event>`, e.g. `2002 : LinkedIn`";
const BARE_SECTION: &str = "; a bare `section` takes the next line as its name";

fn is_header(k: u16) -> bool {
    matches!(k, t::TIMELINE | t::TIMELINE_LR | t::TIMELINE_TD)
}

/// Parses a timeline. Never fails: problems are error diagnostics. Without `pre`, the source
/// is preprocessed here and the preprocessor's diagnostics come first.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (TimelineModel, Vec<Diagnostic>) {
    parse_with_limits(src, pre, &naiad_core::limits::Limits::default())
}

/// [`parse`] under a render's limits: more sections, periods and
/// events than `max_nodes` is a `NODE_LIMIT` error.
pub fn parse_with_limits(
    src: &str,
    pre: Option<&Preprocessed>,
    limits: &naiad_core::limits::Limits,
) -> (TimelineModel, Vec<Diagnostic>) {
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
    let mut p = TimelineParser::new(&utf, pre);
    p.max_nodes = limits.max_nodes;
    p.header();
    p.document();
    diagnostics.extend(p.diags.iter().map(|(code, message, (s, e))| Diagnostic {
        code: (*code).to_owned(),
        message: message.clone(),
        severity: Severity::Error,
        range: utf.range(*s, *e),
    }));
    let mut model = p.model;
    // A non-empty in-text title wins; a blank one falls back to the front matter's.
    let front = pre.front_matter.as_ref().and_then(|f| f.title.clone());
    model.title = match p.title {
        Some(text) if !js_trim(&text).is_empty() || front.is_none() => Some(text),
        _ => front,
    };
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

/// `s.replace(/\n\s+/g, '\n')`.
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

/// `s.slice(n)` in UTF-16 code units.
fn slice_units(s: &str, n: usize) -> String {
    let units: Vec<u16> = s.encode_utf16().collect();
    string(&units[n.min(units.len())..])
}

/// v12's common DB: `setAccDescription` folds the blanks after each line break.
fn description(text: &str, title: bool) -> String {
    if title {
        text.to_owned()
    } else {
        drop_indents(text)
    }
}

/// What the last statement was, for the bare-`section` hint.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Last {
    Section(usize),
    Other,
}

struct TimelineParser<'a> {
    src: &'a [u16],
    view: SourceView,
    tokens: TokenStream,
    pos: usize,
    ids: AstIds,
    diags: Vec<(&'static str, String, (usize, usize))>,
    lines: Option<LineIndex>,
    model: TimelineModel,
    title: Option<String>,
    end_reported: bool,
    header_seen: bool,
    last: Option<Last>,
    max_nodes: f64,
    items: usize,
}

impl<'a> TimelineParser<'a> {
    fn new(utf: &'a Utf16, pre: &Preprocessed) -> Self {
        let src = &utf.units[..];
        let body = utf.unit(pre.body_start);
        let directives: Vec<(usize, usize)> = pre
            .directives
            .iter()
            .map(|d| (utf.unit(d.range.start), utf.unit(d.range.end)))
            .collect();
        let view = source_view(src, body, &directives, SourceViewOptions::default());
        let tokens = lex(src, body, &view);
        let mut p = Self {
            src,
            view,
            tokens,
            pos: 0,
            ids: AstIds::default(),
            diags: Vec::new(),
            lines: None,
            model: TimelineModel::default(),
            title: None,
            end_reported: false,
            header_seen: false,
            last: None,
            max_nodes: naiad_core::limits::DEFAULT_LIMITS.max_nodes,
            items: 0,
        };
        p.pos = p.skip(0);
        p
    }

    /// The integrator's cap on sections, periods and events together, after one is added.
    fn check_nodes(&mut self, range: (usize, usize)) {
        self.items += 1;
        let what = "sections, periods and events";
        if let Some(m) = naiad_core::limits::limit_breach(self.items, self.max_nodes, what) {
            self.error("NODE_LIMIT", m, range);
        }
    }

    // ---- tokens -----------------------------------------------------------------------------

    fn skip(&self, mut i: usize) -> usize {
        let last = self.tokens.len() - 1;
        while i < last && SKIPPED.has(self.tokens.kind[i]) {
            i += 1;
        }
        i.min(last)
    }

    fn kind_at(&self, j: usize) -> u16 {
        self.tokens.kind.get(j).copied().unwrap_or(kind::EOF)
    }

    fn kind(&self) -> u16 {
        self.kind_at(self.pos)
    }

    /// Moves to the next significant token and returns the index moved from.
    fn next(&mut self) -> usize {
        let from = self.pos;
        self.pos = self.skip(from + 1);
        from
    }

    fn start(&self, j: usize) -> usize {
        self.tokens.start.get(j).map_or(0, |&s| s as usize)
    }

    fn end(&self, j: usize) -> usize {
        self.tokens.end.get(j).map_or(0, |&s| s as usize)
    }

    fn range(&self, j: usize) -> (usize, usize) {
        (self.start(j), self.end(j))
    }

    /// A token's text as v12's parser read it (removed spans dropped, entities decoded).
    fn raw(&self, j: usize) -> String {
        string(&cook(self.src, self.start(j), self.end(j), &self.view))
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
        // One line of it: a bare `title` or `section` takes the next line.
        let raw = self.raw(self.pos);
        let text = js_trim(&raw);
        let line = text.split(['\n', '\r']).next().unwrap_or("");
        let units: Vec<u16> = line.encode_utf16().collect();
        let cut = if units.len() > 24 {
            string(&units[..24])
        } else {
            line.to_owned()
        };
        if cut.encode_utf16().count() < text.encode_utf16().count() {
            format!("`{cut}…`")
        } else {
            format!("`{text}`")
        }
    }

    /// Reports what was found where `names` were expected, then stops the statement.
    fn fail<T>(&mut self, names: &[&str], hint: Option<&str>) -> Rule<T> {
        let at = self.range(self.pos);
        let mut message = format!("Expected {}, got {}.", format_expected(names), self.found());
        if let Some(hint) = hint {
            message.pop();
            message.push_str(&format!("; {hint}."));
        }
        self.error("UNEXPECTED", message, at);
        Err(Stop)
    }

    /// Whether the source has a line break in `[from, to)`.
    fn breaks_in(&self, from: usize, to: usize) -> bool {
        (from..to.min(self.src.len())).any(|i| self.src[i] == 10 || self.src[i] == 13)
    }

    /// Skips to the next statement after an error: the next line, a line break or the end.
    fn recover(&mut self) {
        loop {
            let k = self.kind();
            if k == kind::EOF || k == t::EOF || k == kind::NEWLINE {
                return;
            }
            let start = self.start(self.pos);
            self.next();
            if self.breaks_in(start, self.start(self.pos)) {
                return;
            }
        }
    }

    /// Runs one statement rule; on failure, skips to the next statement.
    fn statement(&mut self, rule: fn(&mut Self) -> Rule) {
        if rule(self).is_err() {
            self.recover();
        }
    }

    // ---- grammar ----------------------------------------------------------------------------

    /// `timeline`, `timeline LR` or `timeline TD`. Without it the rest is still read.
    fn header(&mut self) {
        self.statement(|p| {
            if !is_header(p.kind()) {
                return p.fail(HEADER, Some(HEADER_HINT));
            }
            p.take_header();
            Ok(())
        });
    }

    fn take_header(&mut self) {
        self.header_seen = true;
        self.model.direction = if self.kind() == t::TIMELINE_TD {
            Direction::TD
        } else {
            Direction::LR
        };
        self.next();
        self.statement_id();
        self.last = Some(Last::Other);
    }

    /// `document EOF`: statements and line breaks up to jison's `EOF` token.
    fn document(&mut self) {
        loop {
            let k = self.kind();
            if k == kind::EOF {
                break;
            }
            if k == t::EOF {
                return;
            }
            if k == kind::NEWLINE {
                self.next();
                continue;
            }
            self.statement(Self::line);
        }
        if !self.end_reported {
            self.ends_in_value();
        }
    }

    /// The text ended inside an accessibility value and no statement reported it.
    fn ends_in_value(&mut self) {
        for j in (0..self.tokens.len()).rev() {
            let k = self.kind_at(j);
            if k == t::ACC_DESCR_MULTILINE {
                let at = self.start(j);
                return self.unclosed_description(at);
            }
            if k == t::ACC_TITLE || k == t::ACC_DESCR {
                let r = self.range(j);
                return self.empty_value_at_end(k, r);
            }
        }
    }

    /// `accTitle:` or `accDescr:` with nothing after it at the very end, reported after the
    /// keyword and the blanks on its line.
    fn empty_value_at_end(&mut self, k: u16, keyword: (usize, usize)) {
        self.end_reported = true;
        let word = if k == t::ACC_TITLE {
            "accTitle"
        } else {
            "accDescr"
        };
        let mut p = keyword.0;
        while p < keyword.1 && !self.breaks_in(p, p + 1) {
            p += 1;
        }
        let message = format!(
            "Expected {}, got the end of the text; write it as `{word}: <text>`.",
            format_expected(TEXT)
        );
        self.error("UNEXPECTED", message, (p, p));
    }

    /// `accDescr {` with no `}` after it.
    fn unclosed_description(&mut self, at: usize) {
        self.end_reported = true;
        let line = self.line_of(at);
        let end = self.src.len().min(at + "accDescr".len());
        self.error(
            "UNCLOSED_DESCRIPTION",
            format!(
                "Unclosed description: the `accDescr {{` at line {line} has no closing `}}`. Add `}}` after the description."
            ),
            (at, end),
        );
    }

    /// jison `statement`.
    fn line(&mut self) -> Rule {
        match self.kind() {
            t::PERIOD => self.period(),
            t::EVENT => self.event(),
            t::SECTION => self.section(),
            t::TITLE => self.title_statement(),
            t::ACC_TITLE | t::ACC_DESCR => self.acc_statement(),
            t::ACC_DESCR_MULTILINE => self.multiline_description(),
            t::ACC_DESCR_MULTILINE_VALUE | t::ACC_DESCR_MULTILINE_END => {
                // The rest of an `accDescr { … }` whose opener recovery skipped.
                self.next();
                Ok(())
            }
            k if is_header(k) => {
                if self.header_seen {
                    self.fail(
                        STATEMENT,
                        Some("`timeline` starts the diagram and comes only once"),
                    )
                } else {
                    self.take_header();
                    Ok(())
                }
            }
            k => {
                let hint = (k == t::INVALID).then_some(EVENT_HINT);
                self.fail(STATEMENT, hint)
            }
        }
    }

    /// `period`: v12 `addTask($1, 0, '')`.
    fn period(&mut self) -> Rule {
        let j = self.next();
        let n = self.model.periods.len() + 1;
        let text = self.raw(j);
        let section = self.model.sections.len().checked_sub(1);
        self.model.periods.push(Period {
            ast: format!("per:{n}"),
            text,
            section,
            events: Vec::new(),
        });
        let range = self.range(j);
        self.check_nodes(range);
        self.last = Some(Last::Other);
        Ok(())
    }

    /// `event`: v12 `addEvent($1.substr(2))`, to the last period.
    fn event(&mut self) -> Rule {
        let j = self.next();
        let text = slice_units(&self.raw(j), 2);
        let range = self.range(j);
        let p = self.model.periods.len();
        if let Some(period) = self.model.periods.last_mut() {
            let ast = format!("ev:{p}.{}", period.events.len() + 1);
            period.events.push(Event { ast, text });
            self.check_nodes(range);
        } else {
            // v12's DB threw a TypeError here.
            self.statement_id();
            let bare = match self.last {
                Some(Last::Section(start)) => {
                    let s = &self.src[start..];
                    s.len() > 7
                        && s[..7]
                            .iter()
                            .zip(b"section")
                            .all(|(&c, &w)| (c | 0x20) == u16::from(w))
                        && (s[7] == 10 || s[7] == 13)
                }
                _ => false,
            };
            let message = format!(
                "{EVENT_BEFORE_PERIOD}{}.",
                if bare { BARE_SECTION } else { "" }
            );
            self.error("TIMELINE_EVENT_BEFORE_PERIOD", message, range);
        }
        self.last = Some(Last::Other);
        Ok(())
    }

    /// `section`: v12 `addSection($1.substr(8))`.
    fn section(&mut self) -> Rule {
        let j = self.next();
        let n = self.model.sections.len() + 1;
        let text = slice_units(&self.raw(j), 8);
        self.model.sections.push(Section {
            ast: format!("sec:{n}"),
            text,
        });
        let range = self.range(j);
        self.check_nodes(range);
        self.last = Some(Last::Section(self.start(j)));
        Ok(())
    }

    /// `title`: v12 `setDiagramTitle($1.substr(6))`; the last one wins.
    fn title_statement(&mut self) -> Rule {
        let j = self.next();
        self.statement_id();
        self.title = Some(slice_units(&self.raw(j), 6));
        self.last = Some(Last::Other);
        Ok(())
    }

    /// `acc_title acc_title_value` or `acc_descr acc_descr_value`, trimmed.
    fn acc_statement(&mut self) -> Rule {
        let k = self.kind();
        let first = self.next();
        // The value always follows: its rule matches the empty rest of a line too.
        let value = self.next();
        if self.kind() == kind::EOF {
            let r = self.range(first);
            self.empty_value_at_end(k, r);
            return Err(Stop);
        }
        let title = k == t::ACC_TITLE;
        let raw = self.raw(value);
        let text = description(js_trim(&raw), title);
        self.statement_id();
        if title {
            self.model.acc_title = text;
        } else {
            self.model.acc_descr = text;
        }
        self.last = Some(Last::Other);
        Ok(())
    }

    /// `accDescr { … }`: the text up to `}`, trimmed. `accDescr {}` sets nothing.
    fn multiline_description(&mut self) -> Rule {
        let open = self.next();
        let mut text = None;
        if self.kind() == t::ACC_DESCR_MULTILINE_VALUE {
            let value = self.next();
            if self.kind() != t::ACC_DESCR_MULTILINE_END {
                let at = self.start(open);
                self.unclosed_description(at);
                return Err(Stop);
            }
            let raw = self.raw(value);
            text = Some(description(js_trim(&raw), false));
        }
        self.next();
        if let Some(text) = text {
            self.model.acc_descr = text;
        }
        self.statement_id();
        self.last = Some(Last::Other);
        Ok(())
    }
}
