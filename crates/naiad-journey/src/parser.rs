// Ported from @mermaid-js/diagram-journey 13.0.0-alpha.2, `src/parser/parser.ts` and
// `src/parser/detect.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! User journey parser: recursive descent over the lexer's tokens, producing a
//! [`JourneyModel`] and diagnostics. The grammar is v12's `journey.jison`, ported rule for
//! rule: `journey`, then statements and line breaks in any order, then the end of the text.
//! `accDescr {`, its `}` and comments are trivia here, as jison returns no token for them.
//! Unlike jison it does not stop at the first error: it reports it, skips to the next line
//! break and carries on.
//!
//! Not ported: the typed AST, symbols, statement spans and the completion probe that upstream's
//! language services use.

use std::collections::{BTreeSet, HashMap};

use naiad_core::parser_kit::{
    AstIds, KindSet, LineIndex, SourceView, SourceViewOptions, TokenStream, Utf16, cook, is_space,
    kind, node_id, source_view, string,
};
use naiad_core::preprocess::{Preprocessed, diagram_start, js_trim, preprocess};
use naiad_core::{Diagnostic, Severity};

use crate::lexer::lex;
use crate::model::{JourneyModel, Section, Task};
use crate::tokens as t;

/// Whether `src` is a user journey, as v12's detector saw it (`/^\s*journey/`).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("journey")
}

/// Text jison matched without returning a token, and comments: trivia to the parser.
const SKIPPED: KindSet = KindSet::of(&[
    kind::COMMENT,
    kind::DIRECTIVE,
    t::ACC_DESCR_MULTILINE,
    t::ACC_DESCR_MULTILINE_END,
]);
const COMMENTS: KindSet = KindSet::of(&[kind::COMMENT, kind::DIRECTIVE]);
/// Where recovery resumes: the next line break or the end of the text.
const BOUNDARY: KindSet = KindSet::of(&[kind::EOF, kind::NEWLINE, t::EOF]);

const HEADER: &[&str] = &["`journey`"];
const STATEMENT: &[&str] = &[
    "a statement such as `title`, `section` or `accTitle:`",
    "a task such as `Make tea: 5: Me`",
];
const TASK_DATA: &[&str] = &["`:` and a score, e.g. `Make tea: 5`"];

/// Parses a user journey. Never fails: problems are error diagnostics. Without `pre`, the
/// source is preprocessed here and the preprocessor's diagnostics come first.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (JourneyModel, Vec<Diagnostic>) {
    parse_with_limits(src, pre, &naiad_core::limits::Limits::default())
}

/// [`parse`] under a render's limits: more sections and tasks than
/// `max_nodes` is a `NODE_LIMIT` error.
pub fn parse_with_limits(
    src: &str,
    pre: Option<&Preprocessed>,
    limits: &naiad_core::limits::Limits,
) -> (JourneyModel, Vec<Diagnostic>) {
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
    let mut p = JourneyParser::new(&utf, pre);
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
    model.actors = p.actors.into_iter().map(|u| string(&u)).collect();
    if model.title.is_none() {
        model.title = pre.front_matter.as_ref().and_then(|f| f.title.clone());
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

/// `s.replace(/\n\s+/g, '\n')`.
fn drop_indents(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '\n'
            && chars
                .peek()
                .is_some_and(|&n| naiad_core::preprocess::is_space(n))
        {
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

/// The index of `c` in `s` from `from`, in UTF-16 units (`indexOf`).
fn index_of(s: &[u16], c: u8, from: usize) -> Option<usize> {
    s.get(from..)?
        .iter()
        .position(|&x| x == u16::from(c))
        .map(|k| from + k)
}

struct JourneyParser<'a> {
    src: &'a [u16],
    view: SourceView,
    tokens: TokenStream,
    pos: usize,
    ids: AstIds,
    diags: Vec<(&'static str, String, (usize, usize))>,
    lines: Option<LineIndex>,
    /// Mentions per actor name, for `a:<name>@<n>`.
    mentions: HashMap<String, usize>,
    model: JourneyModel,
    actors: BTreeSet<Vec<u16>>,
    max_nodes: f64,
    items: usize,
}

impl<'a> JourneyParser<'a> {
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
            mentions: HashMap::new(),
            model: JourneyModel::default(),
            actors: BTreeSet::new(),
            max_nodes: naiad_core::limits::DEFAULT_LIMITS.max_nodes,
            items: 0,
        };
        p.pos = p.skip(0);
        p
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

    fn at(&self, k: u16) -> bool {
        self.kind() == k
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

    /// A token's text as v12's parser read it (removed spans dropped, entities decoded).
    fn raw(&self, j: usize) -> String {
        string(&cook(self.src, self.start(j), self.end(j), &self.view))
    }

    /// `[start, end)` without the blanks at either end (unless that leaves nothing).
    fn trim(&self, start: usize, end: usize) -> (usize, usize) {
        let blank = |i: usize| is_space(u32::from(self.src[i]));
        let (mut s, mut e) = (start, end);
        while s < e && blank(s) {
            s += 1;
        }
        while e > s && blank(e - 1) {
            e -= 1;
        }
        if s < e { (s, e) } else { (start, end) }
    }

    /// The range of tokens `a` to `b`, blanks off both ends.
    fn span(&self, a: usize, b: usize) -> (usize, usize) {
        self.trim(self.start(a), self.end(b))
    }

    /// The nearest token before (`back`) or after `j` that is not a comment.
    fn neighbour(&self, j: usize, back: bool) -> Option<usize> {
        let mut k = j;
        loop {
            if back {
                k = k.checked_sub(1)?;
            } else {
                k += 1;
                if k >= self.tokens.len() {
                    return None;
                }
            }
            if !COMMENTS.has(self.tokens.kind[k]) {
                return Some(k);
            }
        }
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
        let raw = self.raw(self.pos);
        let text = js_trim(&raw);
        if text.is_empty() {
            return "nothing".into();
        }
        let units: Vec<u16> = text.encode_utf16().collect();
        if units.len() > 24 {
            format!("`{}…`", string(&units[..24]))
        } else {
            format!("`{text}`")
        }
    }

    /// Reports what was found where `names` were expected, then stops the statement.
    fn fail<T>(&mut self, names: &[&str], why: Option<String>) -> Rule<T> {
        let k = self.kind();
        let empty = k == kind::NEWLINE || k == t::EOF || k == kind::EOF;
        let start = self.start(self.pos);
        let at = if empty {
            (start, start)
        } else {
            self.span(self.pos, self.pos)
        };
        let mut message = format!("Expected {}, got {}.", format_expected(names), self.found());
        if let Some(why) = why {
            message.pop();
            message.push_str(&format!("; {why}."));
        }
        self.error("UNEXPECTED", message, at);
        Err(Stop)
    }

    /// Runs one statement rule; on failure, skips to the end of the line.
    fn statement(&mut self, rule: fn(&mut Self) -> Rule) {
        if rule(self).is_err() {
            while self.kind() != kind::EOF && !BOUNDARY.has(self.kind()) {
                self.next();
            }
        }
    }

    // ---- document ---------------------------------------------------------------------------

    /// `journey`. Without it, the rest is still read as statements.
    fn header(&mut self) {
        self.statement(|p| {
            if !p.at(t::JOURNEY) {
                return p.fail(HEADER, Some("a user journey starts with `journey`".into()));
            }
            p.next();
            Ok(())
        });
    }

    /// `{ statement | NEWLINE } EOF`.
    fn document(&mut self) {
        loop {
            let k = self.kind();
            if k == kind::EOF {
                break;
            }
            if k == kind::NEWLINE || k == t::EOF {
                self.next();
                continue;
            }
            self.statement(Self::line);
        }
    }

    /// One statement (jison `statement`).
    fn line(&mut self) -> Rule {
        match self.kind() {
            t::TITLE => self.title(),
            t::ACC_TITLE | t::ACC_DESCR => self.accessibility(),
            t::ACC_DESCR_MULTILINE_VALUE => self.multiline_description(),
            t::SECTION => self.section(),
            t::TASK_NAME => self.task(),
            _ => {
                let why = self.explain();
                self.fail(STATEMENT, why)
            }
        }
    }

    /// Why the current token cannot start a statement.
    fn explain(&self) -> Option<String> {
        match self.kind() {
            t::JOURNEY => Some("`journey` starts the diagram and comes only once".into()),
            t::INVALID => Some(
                "`;` does not end a statement in a user journey: put each statement on its own line"
                    .into(),
            ),
            t::TASK_DATA | t::COLON => {
                let before = self.neighbour(self.pos, true).map(|j| self.kind_at(j));
                Some(if before == Some(t::SECTION) {
                    "a section name cannot hold `:`".into()
                } else {
                    "a task needs a name before its `:`, e.g. `Make tea: 5`".into()
                })
            }
            _ => None,
        }
    }

    /// `title <text>`: v12 `substr(6)`, untrimmed.
    fn title(&mut self) -> Rule {
        let j = self.next();
        self.model.title = Some(slice_units(&self.raw(j), 6));
        Ok(())
    }

    /// `accTitle: …` and `accDescr: …`: the rest of the line, trimmed.
    fn accessibility(&mut self) -> Rule {
        let title = self.kind() == t::ACC_TITLE;
        let first = self.next();
        // The value always follows: its rule matches the empty rest of the text too.
        let value = self.next();
        if self.start(value) == self.end(value) {
            let (code, message) = if title {
                (
                    "MISSING_ACC_TITLE",
                    "The text ends after `accTitle:` without a title. Write the accessible title after it, e.g. `accTitle: My working day`.",
                )
            } else {
                (
                    "MISSING_ACC_DESCR",
                    "The text ends after `accDescr:` without a description. Write the accessible description after it, e.g. `accDescr: How a day at work feels`.",
                )
            };
            let at = self.span(first, first);
            self.error(code, message.into(), at);
            return Err(Stop);
        }
        let raw = self.raw(value);
        let raw = js_trim(&raw);
        if title {
            self.model.acc_title = raw.to_owned();
        } else {
            self.model.acc_descr = drop_indents(raw);
        }
        Ok(())
    }

    /// `accDescr { … }`: the text up to `}`, trimmed, line indents dropped.
    fn multiline_description(&mut self) -> Rule {
        let j = self.pos;
        let opener = match self.neighbour(j, true) {
            Some(o) if self.kind_at(o) == t::ACC_DESCR_MULTILINE => o,
            _ => j,
        };
        let close = self.neighbour(j, false);
        if close.is_none_or(|c| self.kind_at(c) != t::ACC_DESCR_MULTILINE_END) {
            let at = self.start(opener);
            let line = self.line_of(at);
            let range = self.span(opener, opener);
            self.error(
                "UNCLOSED_DESCRIPTION",
                format!(
                    "Unclosed description: the `accDescr {{` at line {line} has no closing `}}`. Add `}}` after the description."
                ),
                range,
            );
            return Err(Stop);
        }
        self.next();
        let raw = self.raw(j);
        self.model.acc_descr = drop_indents(js_trim(&raw));
        Ok(())
    }

    /// `section <name>`: v12 `substr(8)`, untrimmed.
    fn section(&mut self) -> Rule {
        let j = self.next();
        let name = slice_units(&self.raw(j), 8);
        let ast = self.ids.subgraph(&name);
        self.model.sections.push(Section { ast, name });
        self.counted(self.span(j, j));
        Ok(())
    }

    /// `<name> :<data>`: the score and actors as v12's `addTask` read them.
    fn task(&mut self) -> Rule {
        let first = self.next();
        let name = self.raw(first);
        if !self.at(t::TASK_DATA) {
            let why = self.explain_task(first, &name);
            return self.fail(TASK_DATA, Some(why));
        }
        let j = self.next();
        let data = self.raw(j);
        let rest = slice_units(&data, 1);
        let pieces: Vec<&str> = rest.split(':').collect();
        let people: Vec<String> = if pieces.len() == 1 {
            Vec::new()
        } else {
            pieces[1]
                .split(',')
                .map(|s| js_trim(s).to_owned())
                .collect()
        };
        let score = naiad_core::jsnum::parse_number(pieces[0]);
        let ast = self.ids.statement("t");
        let mentions = self.actors(j, &people);
        for p in &people {
            self.actors.insert(p.encode_utf16().collect());
        }
        let at = self.model.sections.len().checked_sub(1);
        self.model.tasks.push(Task {
            ast,
            name,
            score,
            people,
            mentions,
            section: at
                .map(|a| self.model.sections[a].name.clone())
                .unwrap_or_default(),
            section_index: at,
        });
        self.counted(self.span(first, j));
        Ok(())
    }

    /// One more section or task, against the node cap.
    fn counted(&mut self, range: (usize, usize)) {
        self.items += 1;
        if let Some(m) =
            naiad_core::limits::limit_breach(self.items, self.max_nodes, "sections and tasks")
        {
            self.error("NODE_LIMIT", m, range);
        }
    }

    /// Why the task name at token `first` has no data after it.
    fn explain_task(&self, first: usize, name: &str) -> String {
        if (first + 1..self.pos).any(|k| self.kind_at(k) == kind::COMMENT) {
            return "the rest of the line is a comment (`%%` or `#`), so the task has no `:` and score"
                .into();
        }
        let word = js_trim(name).to_lowercase();
        if word == "title" {
            return "write the title after `title`, e.g. `title My working day`".into();
        }
        if word == "section" {
            return "write the name after `section`, e.g. `section Go to work`".into();
        }
        if self.at(t::COLON) {
            return "write the score after the `:`, e.g. `Make tea: 5`".into();
        }
        "a task is written `<name>: <score>: <actors>`, e.g. `Make tea: 5: Me`".into()
    }

    /// The AST ids of the named actors of the data token `j`, counting each name's mentions.
    fn actors(&mut self, j: usize, people: &[String]) -> Vec<String> {
        let (s, e) = (self.start(j), self.end(j));
        let text = &self.src[s..e];
        let mut at = index_of(text, b':', 1).map_or(0, |i| i + 1);
        let last = index_of(text, b':', at).unwrap_or(text.len());
        let mut out = Vec::new();
        for name in people {
            let stop = match index_of(text, b',', at) {
                Some(c) if c <= last => c,
                _ => last,
            };
            at = stop + 1;
            if name.is_empty() {
                continue;
            }
            let n = self.mentions.entry(name.clone()).or_insert(0);
            *n += 1;
            let id = &node_id(name)[2..];
            out.push(if *n == 1 {
                format!("a:{id}")
            } else {
                format!("a:{id}@{n}")
            });
        }
        out
    }
}
