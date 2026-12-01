// Ported from @mermaid-js/diagram-usecase 13.0.0-alpha.1, `src/parser/parser.ts`,
// `src/parser/reader.ts`, `src/parser/items.ts`, `src/parser/tables.ts` and
// `src/parser/detect.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Use case parser: recursive descent over the lexer's tokens, producing a [`UsecaseModel`]
//! and diagnostics. The grammar is v12's `usecase.parser.ts` (a Chevrotain `CstParser`), rule
//! for rule:
//!
//! ```text
//! start      := 'usecase-beta' lineEnd ( NEWLINE | COMMENT lineEnd | statement )*
//! statement  := accTitle | accDescr | 'direction' DIR lineEnd
//!             | 'actor' actorItem ( (',' actorItem)+ | relationTail )? lineEnd
//!             | 'systemBoundary' bName metadata? classSuffix? lineEnd
//!                 ( NEWLINE | COMMENT lineEnd | 'actor' actorItem (',' actorItem)* lineEnd
//!                 | entityName lineEnd )* 'end' lineEnd
//!             | 'note' 'for' ID label lineEnd
//!             | JSON_DECLARATION_START JSON_OBJECT classSuffix? lineEnd
//!             | 'classDef' ID (',' ID)* styles lineEnd
//!             | 'class' ID (',' ID)* ID (',' ID)* lineEnd | 'style' ID styles lineEnd
//!             | (ID | STR | MD) metadata lineEnd | entityName relationTail? lineEnd
//! actorItem  := (ID ('(' label ')')? | STR | MD) metadata? stereotype? classSuffix?
//! entityName := (ID ('(' label ')' | '[' label ']')? | STR | MD) metadata? stereotype? classSuffix?
//! relationTail := (ID '@')? arrow entityName
//! ```
//!
//! Chevrotain chose between alternatives with up to three tokens of lookahead and reported a
//! failed choice at its first token; the lookahead sets repeat its decisions, so the first
//! syntax error is where v12 reported it. Unlike v12 the parser does not stop at the first
//! error: it reports it, skips to the line end and carries on.
//!
//! Not ported: the typed AST, symbols, statement spans and the completion probe that
//! upstream's language services use.

use std::collections::{HashMap, HashSet};

use naiad_core::parser_kit::{
    KindSet, LineIndex, SourceViewOptions, Utf16, is_space, kind, skip_to, source_view,
};
use naiad_core::preprocess::{Preprocessed, diagram_start, js_trim, preprocess};
use naiad_core::{Diagnostic, Severity};

use crate::builder::{
    BoundaryDraft, Builder, ElementDraft, ElementKind, EndDraft, JsonDraft, Label, MetaValue,
    Metadata, Property, RelationDraft, Span, USECASE_INVALID_JSON, USECASE_UNCLOSED_ACC_DESCR,
    USECASE_UNCLOSED_BOUNDARY, USECASE_UNCLOSED_JSON, USECASE_UNCLOSED_MARKDOWN,
    USECASE_UNCLOSED_STEREOTYPE,
};
use crate::json::{DEPTH_LIMIT, JsonError, parse_ordered_json};
use crate::lexer::{Lexed, lex};
use crate::model::{LabelType, UsecaseModel};
use crate::text::{esc, generated_id, shown};
use crate::tokens as t;

/// Whether `src` is a use case diagram: `usecase-beta` first, then a blank or the end.
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    let body = src[diagram_start(src, pre)..].trim_start_matches(|c: char| is_space(c as u32));
    body.strip_prefix("usecase-beta")
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(|c: char| is_space(c as u32)))
}

// ---- tables ---------------------------------------------------------------------------------

const NEWLINE: u16 = kind::NEWLINE;
const EOF: u16 = kind::EOF;
const COMMENT: u16 = kind::COMMENT;

const NAMES: [u16; 3] = [t::IDENTIFIER, t::PLAIN_STRING, t::MARKDOWN_STRING];
const NAME_SET: KindSet = KindSet::of(&NAMES);
const LINE_END: [u16; 2] = [NEWLINE, EOF];
const ARROWS: [u16; 9] = [
    t::DEPENDENCY_ARROW,
    t::GENERALIZATION,
    t::FORWARD_SOLID,
    t::BACKWARD_SOLID,
    t::MARKERLESS_SOLID,
    t::FORWARD_CIRCLE,
    t::BACKWARD_CIRCLE,
    t::FORWARD_CROSS,
    t::BACKWARD_CROSS,
];
const ARROW_SET: KindSet = KindSet::of(&ARROWS);
const AFTER_DASH_LABEL: [u16; 4] = [
    t::FORWARD_SOLID,
    t::MARKERLESS_SOLID,
    t::FORWARD_CIRCLE,
    t::FORWARD_CROSS,
];
const AFTER_DASH_LABEL_SET: KindSet = KindSet::of(&AFTER_DASH_LABEL);
const AFTER_BACK_LABEL: [u16; 1] = [t::MARKERLESS_SOLID];
/// v12's `isLabelToken`: a `LABEL_TEXT` token or a quoted text.
const LABEL_PART: KindSet =
    KindSet(t::LABEL_TEXT.0 | KindSet::of(&[t::PLAIN_STRING, t::MARKDOWN_STRING]).0);
const RELATION_START: KindSet = KindSet(KindSet::of(&[t::IDENTIFIER]).0 | ARROW_SET.0);
const ENTITY_TAIL: KindSet = KindSet(
    KindSet::of(&[
        t::METADATA_START,
        t::STEREOTYPE_START,
        t::CLASS_SEPARATOR,
        t::IDENTIFIER,
        NEWLINE,
        EOF,
    ])
    .0 | ARROW_SET.0,
);
const ENTITY_SECOND_ID: KindSet = KindSet(ENTITY_TAIL.0 | KindSet::of(&[t::LPAREN, t::LBRACKET]).0);
const ENTITY_SECOND_QUOTED: KindSet = ENTITY_TAIL;
const METADATA_THIRD: KindSet = KindSet::of(&[NEWLINE, t::IDENTIFIER, t::PLAIN_STRING, t::RBRACE]);
const PROPERTY_KEYS: [u16; 2] = [t::IDENTIFIER, t::PLAIN_STRING];
const PROPERTY_KEY_SET: KindSet = KindSet::of(&PROPERTY_KEYS);
const PROPERTY_VALUES: [u16; 4] = [t::IDENTIFIER, t::PLAIN_STRING, t::TRUE, t::FALSE];
const PROPERTY_VALUE_SET: KindSet = KindSet::of(&PROPERTY_VALUES);
const AFTER_COMMA: KindSet = KindSet::of(&[t::IDENTIFIER, t::PLAIN_STRING]);
const AFTER_NEWLINE: KindSet = KindSet::of(&[t::COMMA, t::IDENTIFIER, t::PLAIN_STRING]);
const DIRECTIONS: [u16; 5] = [t::TD, t::TB, t::BT, t::LR, t::RL];
const DIRECTION_SET: KindSet = KindSet::of(&DIRECTIONS);
const STYLE_PART: KindSet = KindSet(
    t::WORD.0
        | KindSet::of(&[
            t::PLAIN_STRING,
            t::NUMBER,
            t::HASH_COLOR,
            t::CSS_IDENTIFIER,
            t::CSS_ESCAPED_COMMA,
            t::DASH,
            t::DOT,
            t::PERCENT,
            t::CSS_PUNCTUATION,
            t::COLON,
            t::LPAREN,
            t::RPAREN,
            t::LBRACKET,
            t::RBRACKET,
            t::LBRACE,
            t::RBRACE,
            t::AT,
            t::MARKERLESS_SOLID,
        ])
        .0,
);
const STYLE_PROPERTY_SET: KindSet =
    KindSet(t::WORD.0 | KindSet::of(&[t::CSS_IDENTIFIER, t::MARKERLESS_SOLID]).0);
const KEYWORD_STARTS: [u16; 11] = [
    t::ACTOR,
    t::SYSTEM_BOUNDARY,
    t::NOTE,
    t::JSON_DECLARATION_START,
    t::CLASS_DEF,
    t::CLASS,
    t::STYLE,
    t::DIRECTION,
    t::ACC_TITLE_LINE,
    t::ACC_DESCR_LINE,
    t::ACC_DESCR_BLOCK,
];
const KEYWORD_LINE: KindSet = KindSet(KindSet::of(&KEYWORD_STARTS).0 | KindSet::of(&[t::END]).0);
const INCLUDE_EXTEND: [u16; 2] = [t::INCLUDE, t::EXTEND];
const INCLUDE_EXTEND_SET: KindSet = KindSet::of(&INCLUDE_EXTEND);
const PLANTUML: [&str; 5] = [
    "allowmixing",
    "newpage",
    "package",
    "rectangle",
    "skinparam",
];

const STYLE_NAMES: &[&str] = &["a CSS property such as `fill` or `stroke-width`"];
const STYLE_VALUE_NAMES: &[&str] = &["a CSS value such as `red`, `#f96` or `2px`"];

/// What starts a statement.
fn starts() -> Vec<u16> {
    let mut v = KEYWORD_STARTS.to_vec();
    v.extend(NAMES);
    v
}

/// The kinds of a set, in order.
fn kinds_of(set: KindSet) -> Vec<u16> {
    (0..128).filter(|&k| set.has(k)).collect()
}

/// Human names of what a rule expects, by group, in table order.
const EXPECTED: &[(&str, &[u16])] = &[
    ("`usecase-beta`", &[t::USECASE]),
    (
        "a statement such as `actor User` or `User --> Login`",
        &[
            t::ACTOR,
            t::SYSTEM_BOUNDARY,
            t::NOTE,
            t::JSON_DECLARATION_START,
            t::CLASS_DEF,
            t::CLASS,
            t::STYLE,
        ],
    ),
    ("`direction`", &[t::DIRECTION]),
    (
        "`accTitle: …` or `accDescr: …`",
        &[t::ACC_TITLE_LINE, t::ACC_DESCR_LINE, t::ACC_DESCR_BLOCK],
    ),
    ("a name such as `Login`", &[t::IDENTIFIER]),
    ("a text in quotes", &[t::PLAIN_STRING]),
    (
        "a Markdown text such as \"`**bold**`\"",
        &[t::MARKDOWN_STRING],
    ),
    (
        "a label",
        &[
            t::NUMBER,
            t::HASH_COLOR,
            t::CSS_IDENTIFIER,
            t::DASH,
            t::DOT,
            t::PERCENT,
        ],
    ),
    ("an arrow such as `-->`", &ARROWS),
    ("a line break", &[NEWLINE]),
    ("the end of the text", &[EOF]),
    ("`(`", &[t::LPAREN]),
    ("`)`", &[t::RPAREN]),
    ("`[`", &[t::LBRACKET]),
    ("`]`", &[t::RBRACKET]),
    ("`@{`", &[t::METADATA_START]),
    ("`}`", &[t::RBRACE]),
    ("`:`", &[t::COLON]),
    ("`,`", &[t::COMMA]),
    ("`@`", &[t::AT]),
    ("`<<`", &[t::STEREOTYPE_START]),
    ("a stereotype text", &[t::STEREOTYPE_TEXT]),
    ("`>>`", &[t::STEREOTYPE_END]),
    ("`:::`", &[t::CLASS_SEPARATOR]),
    ("`for`", &[t::FOR]),
    ("`end`", &[t::END]),
    ("`include` or `extend`", &INCLUDE_EXTEND),
    ("`true` or `false`", &[t::TRUE, t::FALSE]),
    ("a direction: `TB`, `TD`, `BT`, `LR` or `RL`", &DIRECTIONS),
    (
        "a JSON object such as `{ \"key\": \"value\" }`",
        &[t::JSON_OBJECT_LITERAL],
    ),
];

/// The human names of `kinds`, deduplicated, in table order, at most five.
fn expected_names(kinds: &[u16]) -> Vec<&'static str> {
    let mut hit = Vec::new();
    for &k in kinds {
        if let Some(g) = EXPECTED.iter().position(|(_, ks)| ks.contains(&k))
            && !hit.contains(&g)
        {
            hit.push(g);
        }
    }
    hit.sort_unstable();
    hit.into_iter().take(5).map(|g| EXPECTED[g].0).collect()
}

/// `a`, `a or b`, `a, b or c`.
fn format_expected(names: &[&str]) -> String {
    match names {
        [] => "something else".into(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

/// An accessible description as v12 kept it: `/\n\s+/g` → `\n`.
fn acc_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '\n' && chars.peek().is_some_and(|&n| is_space(n as u32)) {
            while chars.peek().is_some_and(|&n| is_space(n as u32)) {
                chars.next();
            }
        }
    }
    out
}

// ---- the parse ------------------------------------------------------------------------------

/// How a failed rule recovers: to the line end, through the `}` of the `@{ … }` the error is
/// in, or past the lines of an `accDescr {` that has no `}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stop {
    Line,
    Metadata,
    Description,
}

type Rule<T = ()> = Result<T, Stop>;

/// A name and its suffixes (`actorItem` / `entityName`).
#[derive(Debug, Clone)]
struct Item {
    id: String,
    label: Label,
    range: Span,
    generated: bool,
    shape: Option<&'static str>,
    classes: Vec<String>,
    explicit: bool,
    metadata: Option<Metadata>,
    stereotype: Option<String>,
}

struct Arrow {
    kind: &'static str,
    arrow_type: &'static str,
    minlen: f64,
    label: Option<Label>,
}

struct Tail {
    arrow: Arrow,
    target: Item,
    range: Span,
    edge_id: Option<(String, Span)>,
}

/// Parses a use case diagram. Never fails: problems are error diagnostics. Without `pre`, the
/// source is preprocessed here and the preprocessor's diagnostics are among them.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (UsecaseModel, Vec<Diagnostic>) {
    parse_with_limits(src, pre, &naiad_core::limits::Limits::default())
}

/// [`parse`] under a render's limits: `maxNodes` caps the actors, use
/// cases, boundaries, JSON nodes and notes, `maxEdges` the relationships (#721).
pub fn parse_with_limits(
    src: &str,
    pre: Option<&Preprocessed>,
    limits: &naiad_core::limits::Limits,
) -> (UsecaseModel, Vec<Diagnostic>) {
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
    let units = &utf.units[..];
    let body = utf.unit(pre.body_start);
    let directives: Vec<(usize, usize)> = pre
        .directives
        .iter()
        .map(|d| (utf.unit(d.range.start), utf.unit(d.range.end)))
        .collect();
    let view = source_view(units, body, &directives, SourceViewOptions::default());
    let lexed = lex(units, body, &view);
    let mut p = Parser {
        src: units,
        t: lexed,
        i: 0,
        b: Builder::default(),
        diags: Vec::new(),
        reported: HashSet::new(),
        lines: None,
        relation_ids: HashMap::new(),
        notes: 0,
        label_run: None,
        has_style: false,
        has_acc: false,
    };
    p.b.limits = *limits;
    p.statement(|p| p.header());
    p.document();
    let title = pre.front_matter.as_ref().and_then(|f| f.title.clone());
    let has_style = p.has_style;
    let has_acc = p.has_acc;
    let mut reports = std::mem::take(&mut p.diags);
    let (mut model, built) = std::mem::take(&mut p.b).build(title);
    reports.extend(built.into_iter().map(|(c, m, r)| (c.to_owned(), m, r)));
    model.has_style = has_style;
    model.has_acc = has_acc;
    diagnostics.extend(
        reports
            .into_iter()
            .map(|(code, message, (s, e))| Diagnostic {
                code,
                message,
                severity: Severity::Error,
                range: utf.range(s, e),
            }),
    );
    // The model's diagnostics are found after the parse: keep the list in source order.
    diagnostics.sort_by_key(|d| d.range.start);
    (model, diagnostics)
}

struct Parser<'a> {
    src: &'a [u16],
    t: Lexed,
    i: usize,
    b: Builder,
    diags: Vec<(String, String, Span)>,
    /// Error tokens already reported.
    reported: HashSet<usize>,
    lines: Option<LineIndex>,
    relation_ids: HashMap<String, usize>,
    notes: usize,
    /// Per token, the first token at or after it that is not a label part.
    label_run: Option<Vec<i64>>,
    has_style: bool,
    has_acc: bool,
}

impl Parser<'_> {
    // ---- tokens -------------------------------------------------------------------------------

    fn kind_at(&self, j: usize) -> u16 {
        self.t.kind.get(j).copied().unwrap_or(EOF)
    }

    fn kind(&self) -> u16 {
        self.kind_at(self.i)
    }

    fn range_at(&self, j: usize) -> Span {
        let k = j.min(self.t.kind.len() - 1);
        (self.t.start[k] as usize, self.t.end[k] as usize)
    }

    fn range(&self) -> Span {
        self.range_at(self.i)
    }

    /// Token `j` as v12's lexer read it (without the line break v12 appended).
    fn raw(&self, j: usize, trim: usize) -> String {
        let k = j.min(self.t.kind.len() - 1);
        let last = self.t.text.len().saturating_sub(1);
        let at = (self.t.at[k] as usize + trim).min(last);
        let to = (self.t.to[k] as usize)
            .min(last)
            .saturating_sub(trim)
            .max(at);
        String::from_utf16_lossy(&self.t.text[at..to])
    }

    fn raw_units(&self, j: usize) -> &[u16] {
        let k = j.min(self.t.kind.len() - 1);
        let last = self.t.text.len().saturating_sub(1);
        let at = (self.t.at[k] as usize).min(last);
        let to = (self.t.to[k] as usize).min(last).max(at);
        &self.t.text[at..to]
    }

    /// The raw text from token `a` to token `b`, both included.
    fn raw_span(&self, a: usize, b: usize) -> String {
        let last = self.t.text.len().saturating_sub(1);
        let at = (self.t.at[a] as usize).min(last);
        let to = (self.t.to[b] as usize).min(last).max(at);
        String::from_utf16_lossy(&self.t.text[at..to])
    }

    /// The end of the last token read.
    fn end(&self) -> usize {
        self.i
            .checked_sub(1)
            .and_then(|j| self.t.end.get(j))
            .map_or(0, |&e| e as usize)
    }

    fn expect(&mut self, k: u16, hint: Option<&str>) -> Rule<usize> {
        if self.kind() != k {
            return Err(self.fail(&[k], hint, None));
        }
        self.i += 1;
        Ok(self.i - 1)
    }

    fn expect_one(
        &mut self,
        set: KindSet,
        kinds: &[u16],
        hint: Option<&str>,
        names: Option<&[&str]>,
    ) -> Rule<usize> {
        if !set.has(self.kind()) {
            return Err(self.fail(kinds, hint, names));
        }
        self.i += 1;
        Ok(self.i - 1)
    }

    fn skip_newlines(&mut self) {
        while self.kind() == NEWLINE {
            self.i += 1;
        }
    }

    /// `read`, then `',' read` while a `,` follows.
    fn comma_list<T>(&mut self, mut read: impl FnMut(&mut Self) -> Rule<T>) -> Rule<Vec<T>> {
        let mut out = vec![read(self)?];
        while self.kind() == t::COMMA {
            self.i += 1;
            out.push(read(self)?);
        }
        Ok(out)
    }

    /// `lineEnd: NEWLINE | EOF`; what else may come here is `want`, for the message.
    fn line_end(&mut self, want: &[u16], hint: Option<&str>) -> Rule {
        let k = self.kind();
        if k == EOF {
            return Ok(());
        }
        if k != NEWLINE {
            let mut all = want.to_vec();
            all.extend(LINE_END);
            return Err(self.fail(&all, hint, None));
        }
        self.i += 1;
        Ok(())
    }

    // ---- errors and recovery ------------------------------------------------------------------

    fn error(&mut self, code: &str, message: String, range: Span) {
        self.diags.push((code.to_owned(), message, range));
    }

    fn line_of(&mut self, at: usize) -> usize {
        let src = self.src;
        self.lines
            .get_or_insert_with(|| LineIndex::new(src))
            .line(at)
            + 1
    }

    /// How an error message names the token at `j`.
    fn found(&self, j: usize) -> String {
        let k = self.kind_at(j);
        if k == EOF {
            return "the end of the text".into();
        }
        if k == NEWLINE {
            return "a line break".into();
        }
        let text = shown(&self.raw(j, 0));
        let text = js_trim(&text);
        let line = text.split('\n').next().unwrap_or("");
        let units: Vec<u16> = line.encode_utf16().collect();
        if units.len() > 24 || line != text {
            let cut = String::from_utf16_lossy(&units[..units.len().min(24)]);
            format!("`{cut}…`")
        } else {
            format!("`{line}`")
        }
    }

    /// Reports what was found where one of `want` was expected; the stop to raise.
    fn fail(&mut self, want: &[u16], hint: Option<&str>, names: Option<&[&str]>) -> Stop {
        let i = self.i;
        self.unexpected(i, i, want, hint, names);
        Stop::Line
    }

    /// Reports token `at` where one of `want` was expected, the range from token `from`.
    fn unexpected(
        &mut self,
        from: usize,
        at: usize,
        want: &[u16],
        hint: Option<&str>,
        names: Option<&[&str]>,
    ) {
        let k = self.kind_at(at);
        if k == kind::ERROR {
            self.lex_error(at);
            return;
        }
        if k == t::UNCLOSED_MARKDOWN_STRING {
            return self.unclosed(at, from, "markdown");
        }
        if k == t::UNCLOSED_STEREOTYPE_TEXT {
            return self.unclosed(at, from, "stereotype");
        }
        if k == t::UNCLOSED_JSON_OBJECT_LITERAL {
            return self.unclosed(at, from, "json");
        }
        let names: Vec<&str> = match names {
            Some(n) => n.to_vec(),
            None => expected_names(want),
        };
        let why = match hint {
            Some(h) => Some(h.to_owned()),
            None => self.hint(at, want),
        };
        let range = (self.range_at(from).0, self.range_at(at).1);
        let found = format!(
            "{}{}",
            self.found(at),
            why.map_or(String::new(), |w| format!("; {w}"))
        );
        let message = format!("Expected {}, got {found}.", format_expected(&names));
        self.error("UNEXPECTED", message, range);
    }

    /// A hint for the token at `j` where one of `want` was expected, when one helps.
    fn hint(&self, j: usize, want: &[u16]) -> Option<String> {
        let k = self.kind_at(j);
        let wants_id = want.contains(&t::IDENTIFIER);
        if k == t::PERCENT && self.kind_at(j + 1) == t::PERCENT {
            return Some("a comment `%%` goes on a line of its own".into());
        }
        if k == t::END {
            return Some("this `end` closes no `systemBoundary`".into());
        }
        if k == t::USECASE {
            return Some("a diagram has one `usecase-beta`, at its start".into());
        }
        if k == t::CSS_IDENTIFIER && wants_id {
            return Some(
                "an id is letters, digits and `_`; write `my_node`, or a label in quotes".into(),
            );
        }
        if k == t::LABEL_SYMBOL && wants_id {
            return Some(
                "an id is ASCII letters, digits and `_`; put other text in a label, such as `A(\"…\")`"
                    .into(),
            );
        }
        if wants_id && t::KEYWORD_KINDS.contains(&k) {
            return Some(format!(
                "`{}` is a keyword; quote it to use it as a name",
                self.raw(j, 0)
            ));
        }
        if want.contains(&NEWLINE) && KEYWORD_LINE.has(k) {
            return Some("each statement goes on a line of its own".into());
        }
        None
    }

    /// Text no token rule matched: a quote without its closing quote, or `<<` before a line
    /// break.
    fn lex_error(&mut self, j: usize) {
        if !self.reported.insert(j) {
            return;
        }
        let where_ = self.range_at(j);
        let line = self.line_of(where_.0);
        let text = self.raw(j, 0);
        if let Some(q) = text.chars().next().filter(|&c| c == '"' || c == '\'') {
            self.error(
                "UNCLOSED_STRING",
                format!(
                    "Unclosed quote: the `{q}` at line {line} has no closing `{q}` on its line. Add `{q}` after the text."
                ),
                where_,
            );
            return;
        }
        self.error(
            USECASE_UNCLOSED_STEREOTYPE,
            format!(
                "Unclosed stereotype: the `<<` before line {} has no text and `>>` on its line. Write `<<text>>` on one line.",
                line + 1
            ),
            where_,
        );
    }

    /// An unclosed Markdown text, stereotype or JSON object.
    fn unclosed(&mut self, j: usize, from: usize, what: &str) {
        let where_ = (self.range_at(from).0, self.range_at(j).1);
        let line = self.line_of(self.range_at(j).0);
        let (code, message) = match what {
            "markdown" => (
                USECASE_UNCLOSED_MARKDOWN,
                format!(
                    "Unclosed Markdown text: the quote and backtick at line {line} have no closing backtick and quote. Close the text with a backtick and a quote."
                ),
            ),
            "stereotype" => (
                USECASE_UNCLOSED_STEREOTYPE,
                format!(
                    "Unclosed stereotype: the `<<` at line {line} has no `>>` on its line. Write `<<text>>` on one line."
                ),
            ),
            _ => (
                USECASE_UNCLOSED_JSON,
                format!(
                    "Unclosed JSON object: the `{{` at line {line} has no closing `}}`. Close every `{{` and `\"` of the object."
                ),
            ),
        };
        self.error(code, message, where_);
    }

    /// Skips to the first token of `stops` (or EOF), reporting the unmatched text on the way.
    fn skip(&mut self, stops: KindSet) {
        loop {
            self.i = skip_to_kinds(&self.t.kind, self.i, stops);
            if self.kind() != kind::ERROR {
                return;
            }
            let i = self.i;
            self.lex_error(i);
            self.i += 1;
        }
    }

    /// The first token of the line after the line breaks at `j`.
    fn line_start(&self, j: usize) -> usize {
        let mut n = j;
        while self.kind_at(n) == NEWLINE {
            n += 1;
        }
        n
    }

    /// Recovers after `stop`: skips to the next line break. Inside `@{ … }`, first through its
    /// `}` (unless a line that starts with a keyword comes first); after an unclosed
    /// `accDescr {`, on to a line that starts with a keyword.
    fn recover(&mut self, stop: Stop) {
        let skip_to = KindSet::of(&[NEWLINE, kind::ERROR]);
        if stop == Stop::Metadata {
            let in_metadata = KindSet::of(&[NEWLINE, kind::ERROR, t::RBRACE]);
            loop {
                self.skip(in_metadata);
                let k = self.kind();
                if k == t::RBRACE {
                    self.i += 1;
                    break;
                }
                if k != NEWLINE || KEYWORD_LINE.has(self.kind_at(self.line_start(self.i))) {
                    break;
                }
                self.i += 1;
            }
        }
        loop {
            self.skip(skip_to);
            if stop != Stop::Description || self.kind() != NEWLINE {
                return;
            }
            let next = self.line_start(self.i);
            let nk = self.kind_at(next);
            self.i = next;
            if KEYWORD_LINE.has(nk) || nk == EOF {
                return;
            }
        }
    }

    /// Runs one statement rule; on failure, recovers and returns none.
    fn statement<T>(&mut self, rule: impl FnOnce(&mut Self) -> Rule<T>) -> Option<T> {
        match rule(self) {
            Ok(v) => Some(v),
            Err(stop) => {
                self.recover(stop);
                None
            }
        }
    }

    // ---- rules: names and items ---------------------------------------------------------------

    /// A quoted or Markdown token's label: the text between the quotes.
    fn quoted_label(&self, j: usize) -> (Label, Span) {
        let markdown = self.kind_at(j) == t::MARKDOWN_STRING;
        let trim = if markdown { 2 } else { 1 };
        let r = self.range_at(j);
        (
            Label {
                raw: self.raw(j, trim),
                kind: if markdown {
                    LabelType::Markdown
                } else {
                    LabelType::Text
                },
            },
            (r.0 + trim, (r.0 + trim).max(r.1.saturating_sub(trim))),
        )
    }

    /// `ID ('(' label ')' | '[' label ']')? | STR | MD`; `brackets` allows `[ … ]`.
    fn name(&mut self, brackets: bool) -> Rule<Item> {
        let k = self.kind();
        let item = |id: String, label: Label, range: Span, generated: bool, shape| Item {
            id,
            label,
            range,
            generated,
            shape,
            classes: Vec::new(),
            explicit: false,
            metadata: None,
            stereotype: None,
        };
        if k == t::IDENTIFIER {
            let j = self.i;
            self.i += 1;
            let range = self.range_at(j);
            let id = self.raw(j, 0);
            let open = self.kind();
            if open == t::LPAREN || (brackets && open == t::LBRACKET) {
                self.i += 1;
                let close = if open == t::LPAREN {
                    t::RPAREN
                } else {
                    t::RBRACKET
                };
                let (label, _) = self.node_label(close)?;
                self.expect(close, None)?;
                let shape = if open == t::LPAREN { "ellipse" } else { "rect" };
                return Ok(item(id, label, range, false, Some(shape)));
            }
            let label = Label::text(id.clone());
            return Ok(item(id, label, range, false, None));
        }
        if k == t::PLAIN_STRING || k == t::MARKDOWN_STRING {
            let (label, range) = self.quoted_label(self.i);
            self.i += 1;
            let id = generated_id(&label.raw);
            return Ok(item(id, label, range, true, None));
        }
        Err(self.fail(&NAMES, None, None))
    }

    /// `nodeLabel: STR | MD | LABEL_TEXT+` before `close`.
    fn node_label(&mut self, close: u16) -> Rule<(Label, Span)> {
        let k = self.kind();
        if k == t::PLAIN_STRING || k == t::MARKDOWN_STRING {
            let read = self.quoted_label(self.i);
            self.i += 1;
            return Ok(read);
        }
        if !t::LABEL_TEXT.has(k) {
            let mut want = NAMES.to_vec();
            want.extend([t::NUMBER, close]);
            return Err(self.fail(&want, None, None));
        }
        let first = self.i;
        while t::LABEL_TEXT.has(self.kind()) {
            self.i += 1;
        }
        let last = self.i - 1;
        Ok((
            Label::text(self.raw_span(first, last)),
            (self.range_at(first).0, self.range_at(last).1),
        ))
    }

    /// `actorItem` / `entityName`: a name, then metadata, a stereotype and classes.
    fn item(&mut self, entity: bool) -> Rule<Item> {
        let mut read = self.name(entity)?;
        if !entity {
            read.shape = None;
        }
        if self.kind() == t::METADATA_START {
            read.metadata = Some(self.metadata()?);
        }
        if self.kind() == t::STEREOTYPE_START {
            read.stereotype = Some(self.stereotype()?);
        }
        if self.kind() == t::CLASS_SEPARATOR {
            read.classes = self.class_suffix()?;
        }
        read.explicit =
            read.shape.is_some() || read.metadata.is_some() || read.stereotype.is_some();
        Ok(read)
    }

    /// `'@{' NEWLINE* ( property ( separator property )* ','? NEWLINE* )? '}'`.
    fn metadata(&mut self) -> Rule<Metadata> {
        self.metadata_body()
            .map_err(|e| if e == Stop::Line { Stop::Metadata } else { e })
    }

    fn metadata_body(&mut self) -> Rule<Metadata> {
        self.i += 1;
        let mut properties = Vec::new();
        self.skip_newlines();
        if PROPERTY_KEY_SET.has(self.kind()) {
            properties.push(self.property()?);
            while self.separator_ahead() {
                self.separator();
                properties.push(self.property()?);
            }
            if self.kind() == t::COMMA {
                self.i += 1;
            }
            self.skip_newlines();
        }
        let hint = (self.kind() == t::COMMA).then_some("a `,` separates two properties");
        self.expect(t::RBRACE, hint)?;
        Ok(Metadata { properties })
    }

    /// Whether a separator and another property follow, as v12's parser decided it with three
    /// tokens.
    fn separator_ahead(&self) -> bool {
        let k1 = self.kind();
        let k2 = self.kind_at(self.i + 1);
        let k3 = self.kind_at(self.i + 2);
        if k1 == t::COMMA {
            return AFTER_COMMA.has(k2)
                || (k2 == NEWLINE && (k3 == NEWLINE || AFTER_COMMA.has(k3)));
        }
        if k1 == NEWLINE {
            return AFTER_NEWLINE.has(k2)
                || (k2 == NEWLINE && (k3 == NEWLINE || AFTER_NEWLINE.has(k3)));
        }
        false
    }

    /// `',' NEWLINE* | NEWLINE+ ','? NEWLINE*`
    fn separator(&mut self) {
        if self.kind() == t::COMMA {
            self.i += 1;
            self.skip_newlines();
            return;
        }
        self.skip_newlines();
        if self.kind() == t::COMMA {
            self.i += 1;
        }
        self.skip_newlines();
    }

    /// `(ID | STR) ':' (ID | STR | 'true' | 'false')`
    fn property(&mut self) -> Rule<Property> {
        let key_at = self.expect_one(PROPERTY_KEY_SET, &PROPERTY_KEYS, None, None)?;
        self.expect(t::COLON, None)?;
        let hint = matches!(self.kind(), t::LABEL_SYMBOL | t::CSS_IDENTIFIER).then_some(
            "a value is a word of letters, digits and `_`, `true`, `false`, or a text in quotes",
        );
        let value_at = self.expect_one(PROPERTY_VALUE_SET, &PROPERTY_VALUES, hint, None)?;
        let quoted = |p: &Self, j: usize| p.kind_at(j) == t::PLAIN_STRING;
        let vk = self.kind_at(value_at);
        let value = match vk {
            t::TRUE => MetaValue::Bool(true),
            t::FALSE => MetaValue::Bool(false),
            _ => MetaValue::Str(self.raw(value_at, usize::from(quoted(self, value_at)))),
        };
        let r = self.range_at(key_at);
        let key_quoted = quoted(self, key_at);
        let range = if key_quoted {
            (r.0 + 1, r.1.saturating_sub(1))
        } else {
            r
        };
        Ok(Property {
            key: self.raw(key_at, usize::from(key_quoted)),
            value,
            range,
        })
    }

    /// `'<<' STEREOTYPE_TEXT '>>'`: the text, trimmed.
    fn stereotype(&mut self) -> Rule<String> {
        self.i += 1;
        let hint = (self.kind() == t::STEREOTYPE_END)
            .then_some("a stereotype has a text, such as `<<Human>>`");
        let j = self.expect(t::STEREOTYPE_TEXT, hint)?;
        self.expect(t::STEREOTYPE_END, None)?;
        Ok(js_trim(&self.raw(j, 0)).to_owned())
    }

    /// `':::' ID (',' ID)*`
    fn class_suffix(&mut self) -> Rule<Vec<String>> {
        self.i += 1;
        self.comma_list(|p| {
            let j = p.expect(t::IDENTIFIER, None)?;
            Ok(p.raw(j, 0))
        })
    }

    // ---- rules: relations ---------------------------------------------------------------------

    /// `(ID '@')? arrow entityName`
    fn relation_tail(&mut self) -> Rule<Tail> {
        let start = self.range().0;
        let mut edge_id = None;
        if self.kind() == t::IDENTIFIER && self.kind_at(self.i + 1) == t::AT {
            edge_id = Some((self.raw(self.i, 0), self.range()));
            self.i += 2;
        }
        let arrow = self.arrow()?;
        let target = self.item(true)?;
        Ok(Tail {
            arrow,
            target,
            range: (start, self.end()),
            edge_id,
        })
    }

    /// v12's `arrow`: the eight operators and the labelled forms.
    fn arrow(&mut self) -> Rule<Arrow> {
        let j = self.i;
        let k = self.kind();
        let plain = |kind, arrow_type, minlen| Arrow {
            kind,
            arrow_type,
            minlen,
            label: None,
        };
        Ok(match k {
            t::DEPENDENCY_ARROW => self.dependency()?,
            t::GENERALIZATION => {
                self.i += 1;
                plain("generalization", "point", 1.0)
            }
            t::FORWARD_SOLID => {
                self.i += 1;
                plain("association", "point", self.minlen(j))
            }
            t::FORWARD_CIRCLE => {
                self.i += 1;
                plain("association", "circle", 1.0)
            }
            t::FORWARD_CROSS => {
                self.i += 1;
                plain("association", "cross", 1.0)
            }
            t::MARKERLESS_SOLID => self.dashes(j)?,
            t::BACKWARD_SOLID | t::BACKWARD_CIRCLE | t::BACKWARD_CROSS => self.backward(j, k)?,
            _ => {
                let hint = self.arrow_hint();
                return Err(self.fail(&ARROWS, hint, None));
            }
        })
    }

    /// `'..>' ':' ('include' | 'extend')`, any case.
    fn dependency(&mut self) -> Rule<Arrow> {
        self.i += 1;
        self.expect(t::COLON, Some("write `..> : include` or `..> : extend`"))?;
        let word = self.expect_one(INCLUDE_EXTEND_SET, &INCLUDE_EXTEND, None, None)?;
        let kind = if self.kind_at(word) == t::INCLUDE {
            "include"
        } else {
            "extend"
        };
        Ok(Arrow {
            kind,
            arrow_type: "point",
            minlen: 1.0,
            label: Some(Label::text(kind)),
        })
    }

    /// The arrow type a `-- label` closes with.
    fn closed_by(k: u16) -> &'static str {
        match k {
            t::FORWARD_SOLID => "point",
            t::FORWARD_CIRCLE => "circle",
            t::FORWARD_CROSS => "cross",
            _ => "line",
        }
    }

    /// `--` (`---`, …), or exactly `--` with a label closed by `-->`, `--`, `--o` or `--x`.
    fn dashes(&mut self, j: usize) -> Rule<Arrow> {
        self.i += 1;
        if self.raw_units(j) != [45, 45] || !self.label_ahead(&AFTER_DASH_LABEL) {
            return Ok(Arrow {
                kind: "association",
                arrow_type: "line",
                minlen: self.minlen(j),
                label: None,
            });
        }
        let (label, _) = self.node_label(t::FORWARD_SOLID)?;
        let last = self.expect_one(AFTER_DASH_LABEL_SET, &AFTER_DASH_LABEL, None, None)?;
        let arrow_type = Self::closed_by(self.kind_at(last));
        let minlen = if arrow_type == "point" || arrow_type == "line" {
            self.minlen(last)
        } else {
            1.0
        };
        Ok(Arrow {
            kind: "association",
            arrow_type,
            minlen,
            label: Some(label),
        })
    }

    /// `<--` (`<---`, …), `o--`, `x--`; exactly `<--`, `o--` or `x--` may take a label and `--`.
    fn backward(&mut self, j: usize, k: u16) -> Rule<Arrow> {
        self.i += 1;
        let arrow_type = match k {
            t::BACKWARD_CIRCLE => "reversedCircle",
            t::BACKWARD_CROSS => "reversedCross",
            _ => "reversedPoint",
        };
        let solid = k == t::BACKWARD_SOLID;
        if (solid && self.raw_units(j) != [60, 45, 45]) || !self.label_ahead(&AFTER_BACK_LABEL) {
            return Ok(Arrow {
                kind: "association",
                arrow_type,
                minlen: if solid { self.minlen(j) } else { 1.0 },
                label: None,
            });
        }
        let (label, _) = self.node_label(t::MARKERLESS_SOLID)?;
        let last = self.expect(t::MARKERLESS_SOLID, None)?;
        Ok(Arrow {
            kind: "association",
            arrow_type,
            minlen: if solid { self.minlen(last) } else { 1.0 },
            label: Some(label),
        })
    }

    fn arrow_hint(&self) -> Option<&'static str> {
        let k = self.kind();
        if k == t::IDENTIFIER && self.kind_at(self.i + 1) != t::AT {
            return Some("an id before an arrow is followed by `@`, as `A e1@--> B`");
        }
        if k == t::DASH {
            return Some("an arrow has at least two dashes, as `-->`");
        }
        None
    }

    /// v12's `solidMinlen`: dashes − 1, at least 1.
    fn minlen(&self, j: usize) -> f64 {
        let dashes = self.raw_units(j).iter().filter(|&&c| c == 45).count();
        let d = if dashes == 0 { 2 } else { dashes };
        (d as f64 - 1.0).max(1.0)
    }

    /// v12's `hasLabeledRight`: label tokens from the cursor on, and then one of `close`.
    fn label_ahead(&mut self, close: &[u16]) -> bool {
        let j = self.i;
        if !LABEL_PART.has(self.kind_at(j)) {
            return false;
        }
        let e = self.label_run_end(j);
        close.contains(&self.kind_at(e))
    }

    /// The first token at or after `j` that is not a label part; each run is scanned once.
    fn label_run_end(&mut self, j: usize) -> usize {
        let n = self.t.kind.len();
        if self.label_run.is_none() {
            self.label_run = Some(vec![-1; n + 1]);
        }
        let mut e = j;
        let mut stop: i64 = -1;
        while LABEL_PART.has(self.kind_at(e)) {
            let known = self
                .label_run
                .as_ref()
                .and_then(|m| m.get(e).copied())
                .unwrap_or(-1);
            if known >= 0 {
                stop = known;
                break;
            }
            e += 1;
        }
        if stop < 0 {
            stop = e as i64;
        }
        if let Some(memo) = self.label_run.as_mut() {
            for p in j..e.min(memo.len()) {
                memo[p] = stop;
            }
        }
        stop as usize
    }

    // ---- rules: document ----------------------------------------------------------------------

    /// `'usecase-beta' lineEnd`
    fn header(&mut self) -> Rule {
        self.expect(t::USECASE, None)?;
        self.line_end(
            &[],
            Some("a diagram starts with `usecase-beta` on a line of its own"),
        )
    }

    /// `( NEWLINE | COMMENT lineEnd | statement )* EOF`
    fn document(&mut self) {
        loop {
            let k = self.kind();
            if k == EOF {
                return;
            }
            if k == NEWLINE || k == COMMENT {
                self.i += 1;
                continue;
            }
            self.statement(|p| p.dispatch(k));
        }
    }

    /// v12's `statement` choice.
    fn dispatch(&mut self, k: u16) -> Rule {
        match k {
            t::ACC_TITLE_LINE => self.acc_title(),
            t::ACC_DESCR_LINE | t::ACC_DESCR_BLOCK => self.acc_descr(),
            t::DIRECTION => self.direction(),
            t::ACTOR => self.actor_statement(),
            t::SYSTEM_BOUNDARY => {
                self.boundary();
                Ok(())
            }
            t::NOTE => self.note(),
            t::JSON_DECLARATION_START => self.json(),
            t::CLASS_DEF => self.class_def(),
            t::CLASS => self.class_statement(),
            t::STYLE => self.style(),
            _ if NAME_SET.has(k) => self.named(k),
            _ => Err(self.fail(&starts(), None, None)),
        }
    }

    /// A statement that starts with a name: `Name@{ … }` or an element and its relation.
    fn named(&mut self, k: u16) -> Rule {
        let s = self.i;
        let k2 = self.kind_at(s + 1);
        if k2 == t::METADATA_START {
            if METADATA_THIRD.has(self.kind_at(s + 2)) {
                return self.metadata_statement();
            }
            let mut want = PROPERTY_KEYS.to_vec();
            want.extend([t::RBRACE, NEWLINE]);
            self.unexpected(s, s + 2, &want, None, None);
            return Err(Stop::Line);
        }
        if k == t::IDENTIFIER && self.raw(s, 0) == "accDescr" && k2 == t::LBRACE {
            let line = self.line_of(self.range_at(s).0);
            let range = (self.range_at(s).0, self.range_at(s + 1).1);
            self.error(
                USECASE_UNCLOSED_ACC_DESCR,
                format!(
                    "Unclosed accessible description: the `accDescr {{` at line {line} has no closing `}}`. Write `accDescr {{ … }}` or `accDescr: …`."
                ),
                range,
            );
            return Err(Stop::Description);
        }
        if k == t::IDENTIFIER {
            let word = self.raw(s, 0);
            if PLANTUML.contains(&word.to_ascii_lowercase().as_str()) {
                let range = self.range_at(s);
                self.error(
                    "UNEXPECTED",
                    format!(
                        "Unexpected `{word}`: it is PlantUML syntax, which a usecase diagram does not take. Use `systemBoundary … end` for a frame, or quote the name."
                    ),
                    range,
                );
                return Err(Stop::Line);
            }
        }
        let second = if k == t::IDENTIFIER {
            ENTITY_SECOND_ID
        } else {
            ENTITY_SECOND_QUOTED
        };
        if !second.has(k2) {
            let suffixes = [t::METADATA_START, t::STEREOTYPE_START, t::CLASS_SEPARATOR];
            let mut want: Vec<u16> = if k == t::IDENTIFIER {
                vec![t::LPAREN, t::LBRACKET]
            } else {
                Vec::new()
            };
            want.extend(suffixes);
            want.extend(ARROWS);
            want.extend(LINE_END);
            self.unexpected(s, s + 1, &want, None, None);
            return Err(Stop::Line);
        }
        self.entity_statement()
    }

    // ---- rules: statements --------------------------------------------------------------------

    /// `'actor' actorItem ( (',' actorItem)+ | relationTail )? lineEnd`
    fn actor_statement(&mut self) -> Rule {
        self.i += 1;
        let items = self.comma_list(|p| p.item(false))?;
        let tail = if items.len() == 1 && RELATION_START.has(self.kind()) {
            Some(self.relation_tail()?)
        } else {
            None
        };
        let listed = items.len() > 1 && ARROW_SET.has(self.kind());
        let mut want = vec![t::COMMA];
        if tail.is_none() && items.len() == 1 {
            want.extend(ARROWS);
        }
        self.line_end(
            &want,
            listed.then_some(
                "a list of actors takes no relation; write the relation on its own line",
            ),
        )?;
        for it in &items {
            self.declare(it, ElementKind::Actor, None);
        }
        if let Some(tail) = tail {
            self.relation(&items[0], tail, true);
        }
        Ok(())
    }

    /// `entityName relationTail? lineEnd`
    fn entity_statement(&mut self) -> Rule {
        let mut source = self.item(true)?;
        let tail = if RELATION_START.has(self.kind()) {
            Some(self.relation_tail()?)
        } else {
            None
        };
        let want: &[u16] = if tail.is_some() { &[] } else { &ARROWS };
        self.line_end(want, None)?;
        match tail {
            None => {
                if source.shape.is_none() {
                    source.shape = Some("ellipse");
                }
                self.declare(&source, ElementKind::Usecase, None);
            }
            Some(tail) => {
                if source.explicit {
                    self.declare(&source, ElementKind::Usecase, None);
                }
                self.relation(&source, tail, false);
            }
        }
        Ok(())
    }

    /// A relation's model draft.
    fn relation(&mut self, source: &Item, tail: Tail, source_declares: bool) {
        let target = &tail.target;
        if target.explicit {
            self.declare(target, ElementKind::Usecase, None);
        }
        let end = |it: &Item, declaration: bool| EndDraft {
            id: it.id.clone(),
            label: it.label.clone(),
            range: it.range,
            generated: it.generated,
            declaration,
            classes: !it.classes.is_empty(),
        };
        let base = match &tail.edge_id {
            Some((id, _)) => format!("rel:{}", esc(id)),
            None => format!("rel:{}->{}", esc(&source.id), esc(&target.id)),
        };
        let ast_id = self.bump(base);
        let draft = RelationDraft {
            ast_id,
            source: end(source, source_declares || source.explicit),
            target: end(target, target.explicit),
            range: tail.range,
            kind: tail.arrow.kind,
            arrow_type: tail.arrow.arrow_type,
            minlen: tail.arrow.minlen,
            explicit_id: tail.edge_id.clone(),
            label: tail.arrow.label,
        };
        self.b.add_relationship(draft);
    }

    /// `id`, then `id@2`, `id@3`, …
    fn bump(&mut self, base: String) -> String {
        let n = self.relation_ids.entry(base.clone()).or_insert(0);
        *n += 1;
        if *n == 1 { base } else { format!("{base}@{n}") }
    }

    /// An element declaration's model draft.
    fn declare(&mut self, it: &Item, kind: ElementKind, parent: Option<(String, Span)>) {
        self.b.add_element(ElementDraft {
            id: it.id.clone(),
            kind,
            label: it.label.clone(),
            range: it.range,
            generated: it.generated,
            classes: it.classes.clone(),
            parent,
            shape: if kind == ElementKind::Usecase {
                it.shape
            } else {
                None
            },
            metadata: it.metadata.clone(),
            stereotype: it.stereotype.clone(),
        });
    }

    /// `'systemBoundary' bName metadata? classSuffix? lineEnd content 'end' lineEnd`. A header
    /// that fails still opens the block, so its `end` closes it.
    fn boundary(&mut self) {
        let keyword = self.range();
        self.i += 1;
        let header = self.statement(|p| p.boundary_header());
        let name = header.as_ref().map(|h| h.0.clone());
        if let Some((name, _, classes)) = &header {
            self.b.add_boundary(BoundaryDraft {
                id: name.id.clone(),
                label: name.label.clone(),
                range: name.range,
                generated: name.generated,
                classes: classes.clone(),
            });
        }
        self.boundary_body(name.as_ref().map(|n| (n.id.clone(), n.range)), keyword);
        // Inline metadata resolves like a standalone `id@{ … }` after the body (v12's order).
        if let Some((name, Some(metadata), _)) = header {
            self.b.add_metadata(name.id, name.range, metadata);
        }
    }

    /// `bName metadata? classSuffix? lineEnd`
    fn boundary_header(&mut self) -> Rule<(Item, Option<Metadata>, Vec<String>)> {
        let name = self.name(true)?;
        let metadata = if self.kind() == t::METADATA_START {
            Some(self.metadata()?)
        } else {
            None
        };
        let classes = if self.kind() == t::CLASS_SEPARATOR {
            self.class_suffix()?
        } else {
            Vec::new()
        };
        let misplaced = self.kind() == t::STEREOTYPE_START
            || (self.kind() == t::METADATA_START && !classes.is_empty());
        let want: &[u16] = if metadata.is_some() {
            &[t::CLASS_SEPARATOR]
        } else {
            &[t::METADATA_START, t::CLASS_SEPARATOR]
        };
        self.line_end(
            want,
            misplaced
                .then_some("a `systemBoundary` takes `@{ … }` and then `:::`, and no stereotype"),
        )?;
        Ok((name, metadata, classes))
    }

    /// The body of a boundary, through its `end` (or to the end of the text). A boundary inside
    /// is an error, read as a block, and its `end` is its own; its members belong to none.
    fn boundary_body(&mut self, parent: Option<(String, Span)>, keyword: Span) {
        let mut open = 1usize;
        loop {
            let k = self.kind();
            if k == NEWLINE || k == COMMENT {
                self.i += 1;
                continue;
            }
            if k == EOF {
                let line = self.line_of(keyword.0);
                let range = self.range();
                self.error(
                    USECASE_UNCLOSED_BOUNDARY,
                    format!(
                        "Unclosed `systemBoundary`: the one at line {line} has no `end`. Add a line with `end` after its elements."
                    ),
                    range,
                );
                return;
            }
            if k == t::END {
                self.i += 1;
                open -= 1;
                self.statement(|p| p.line_end(&LINE_END, None));
                if open == 0 {
                    return;
                }
                continue;
            }
            if k == t::SYSTEM_BOUNDARY {
                open += 1;
            }
            let inner = if open > 1 { None } else { parent.clone() };
            self.statement(|p| p.boundary_line(k, inner));
        }
    }

    /// `'actor' actorItem (',' actorItem)* lineEnd | entityName lineEnd` inside a boundary.
    fn boundary_line(&mut self, k: u16, parent: Option<(String, Span)>) -> Rule {
        let outside = "a relation goes outside the `systemBoundary`";
        if k == t::ACTOR {
            self.i += 1;
            let items = self.comma_list(|p| p.item(false))?;
            let hint = ARROW_SET.has(self.kind()).then_some(outside);
            self.line_end(&[t::COMMA], hint)?;
            for it in &items {
                self.declare(it, ElementKind::Actor, parent.clone());
            }
            return Ok(());
        }
        if NAME_SET.has(k) {
            let mut it = self.item(true)?;
            let hint = RELATION_START.has(self.kind()).then_some(outside);
            self.line_end(&[], hint)?;
            if it.shape.is_none() {
                it.shape = Some("ellipse");
            }
            self.declare(&it, ElementKind::Usecase, parent);
            return Ok(());
        }
        let hint = if k == t::SYSTEM_BOUNDARY {
            Some("a `systemBoundary` cannot hold another one")
        } else if KEYWORD_LINE.has(k) {
            Some("a `systemBoundary` holds only actors and use cases")
        } else {
            None
        };
        let mut want = vec![t::ACTOR];
        want.extend(NAMES);
        want.push(t::END);
        Err(self.fail(&want, hint, None))
    }

    /// `(ID | STR | MD) metadata lineEnd`
    fn metadata_statement(&mut self) -> Rule {
        let j = self.i;
        self.i += 1;
        let (id, range) = if self.kind_at(j) == t::IDENTIFIER {
            (self.raw(j, 0), self.range_at(j))
        } else {
            let (label, range) = self.quoted_label(j);
            (generated_id(&label.raw), range)
        };
        let metadata = self.metadata()?;
        self.line_end(&LINE_END, None)?;
        self.b.add_metadata(id, range, metadata);
        Ok(())
    }

    /// `'note' 'for' ID label lineEnd`
    fn note(&mut self) -> Rule {
        self.i += 1;
        self.expect(t::FOR, Some("write `note for Id \"text\"`"))?;
        let tj = self.expect(t::IDENTIFIER, None)?;
        let (label, _) = self.node_label(NEWLINE)?;
        self.line_end(&LINE_END, None)?;
        let target = self.raw(tj, 0);
        self.notes += 1;
        let id = format!("note:{}", self.notes);
        let range = self.range_at(tj);
        self.b.add_note(id, target, range, label);
        Ok(())
    }

    /// `JSON_DECLARATION_START JSON_OBJECT classSuffix? lineEnd`
    fn json(&mut self) -> Rule {
        let decl = self.i;
        self.i += 1;
        let image = self.raw(decl, 0);
        // `^json[\t ]+(\w+)`
        let rest = image.strip_prefix("json").unwrap_or("");
        let blanks = rest.len() - rest.trim_start_matches([' ', '\t']).len();
        let id: String = rest[blanks..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        let from = self.range_at(decl).0
            + if blanks > 0 && !id.is_empty() {
                4 + blanks
            } else {
                0
            };
        let name_range = (from, from + id.len());
        let body = self.expect(t::JSON_OBJECT_LITERAL, None)?;
        let classes = if self.kind() == t::CLASS_SEPARATOR {
            self.class_suffix()?
        } else {
            Vec::new()
        };
        self.line_end(&LINE_END, None)?;
        let body_range = self.range_at(body);
        let parsed = parse_ordered_json(self.raw_units(body));
        match parsed {
            Err(JsonError::Invalid(offset, expected)) => {
                let at = self.t.source(self.t.at[body] as usize + offset);
                let line = self.line_of(at);
                self.error(
                    USECASE_INVALID_JSON,
                    format!("Invalid JSON in `json {id}`: expected {expected} at line {line}."),
                    (at, (at + 1).min(body_range.1)),
                );
            }
            Err(JsonError::TooDeep) => {
                self.error(
                    "DEPTH_LIMIT",
                    format!(
                        "The JSON object of `json {id}` nests deeper than {DEPTH_LIMIT} levels."
                    ),
                    (body_range.0, (body_range.0 + 1).min(body_range.1)),
                );
            }
            Ok(value) => self.b.add_json(JsonDraft {
                id,
                range: name_range,
                value,
                classes,
            }),
        }
        Ok(())
    }

    /// `'direction' (TD | TB | BT | LR | RL) lineEnd`
    fn direction(&mut self) -> Rule {
        self.i += 1;
        let j = self.expect_one(
            DIRECTION_SET,
            &DIRECTIONS,
            Some("a direction is upper case"),
            None,
        )?;
        self.line_end(&LINE_END, None)?;
        let d = self.raw(j, 0);
        self.b.set_direction(&d);
        Ok(())
    }

    /// `'classDef' ID (',' ID)* styles lineEnd`
    fn class_def(&mut self) -> Rule {
        self.i += 1;
        let ids = self.comma_list(|p| {
            let j = p.expect(t::IDENTIFIER, None)?;
            Ok(p.raw(j, 0))
        })?;
        let styles = self.comma_list(|p| p.style_value())?;
        self.line_end(&[t::COMMA], None)?;
        self.b.add_class_def(ids, styles);
        self.has_style = true;
        Ok(())
    }

    /// `'class' ID (',' ID)* ID (',' ID)* lineEnd`: the targets, then the class names.
    fn class_statement(&mut self) -> Rule {
        self.i += 1;
        let id = |p: &mut Self| -> Rule<(String, Span)> {
            let j = p.expect(t::IDENTIFIER, None)?;
            Ok((p.raw(j, 0), p.range_at(j)))
        };
        let targets = self.comma_list(id)?;
        let classes = self
            .comma_list(id)?
            .into_iter()
            .map(|c| c.0)
            .collect::<Vec<_>>();
        self.line_end(&[t::COMMA], None)?;
        self.b.add_class_assignment(targets, classes);
        self.has_style = true;
        Ok(())
    }

    /// `'style' ID styles lineEnd`
    fn style(&mut self) -> Rule {
        self.i += 1;
        let tj = self.expect(t::IDENTIFIER, None)?;
        let styles = self.comma_list(|p| p.style_value())?;
        self.line_end(&[t::COMMA], None)?;
        let target = self.raw(tj, 0);
        let range = self.range_at(tj);
        self.b.add_style(target, range, styles);
        self.has_style = true;
        Ok(())
    }

    /// `(WORD | CSS_IDENTIFIER | '--' WORD) ':' styleComponent+`, as written (`\,` read as `,`).
    fn style_value(&mut self) -> Rule<String> {
        let first = self.i;
        let hint = Some("write a style as `fill:#f9f`");
        if self.kind() == t::MARKERLESS_SOLID {
            self.i += 1;
            let words = kinds_of(t::WORD);
            self.expect_one(t::WORD, &words, hint, Some(STYLE_NAMES))?;
        } else {
            let props = kinds_of(STYLE_PROPERTY_SET);
            self.expect_one(STYLE_PROPERTY_SET, &props, hint, Some(STYLE_NAMES))?;
        }
        self.expect(t::COLON, hint)?;
        if !STYLE_PART.has(self.kind()) {
            return Err(self.fail(&[], hint, Some(STYLE_VALUE_NAMES)));
        }
        while STYLE_PART.has(self.kind()) {
            self.i += 1;
        }
        Ok(self.raw_span(first, self.i - 1).replace("\\,", ","))
    }

    /// `ACC_TITLE_LINE lineEnd`: the text after `:`, trimmed.
    fn acc_title(&mut self) -> Rule {
        let j = self.i;
        self.i += 1;
        let image = self.raw(j, 0);
        self.line_end(&LINE_END, None)?;
        let text = image.find(':').map_or(image.as_str(), |c| &image[c + 1..]);
        self.b.acc_title = js_trim(text).to_owned();
        self.has_acc = true;
        Ok(())
    }

    /// `(ACC_DESCR_LINE | ACC_DESCR_BLOCK) lineEnd`: the text after `:` or between the braces,
    /// trimmed, a line break and the blanks after it as one line break.
    fn acc_descr(&mut self) -> Rule {
        let j = self.i;
        self.i += 1;
        let image = self.raw(j, 0);
        self.line_end(&LINE_END, None)?;
        let text = if self.kind_at(j) == t::ACC_DESCR_LINE {
            image.find(':').map_or("", |c| &image[c + 1..])
        } else {
            let open = image.find('{').map_or(0, |o| o + 1);
            let close = image.rfind('}').unwrap_or(image.len()).max(open);
            &image[open..close]
        };
        self.b.acc_descr = acc_text(js_trim(text));
        self.has_acc = true;
        Ok(())
    }
}

/// [`skip_to`] over a kind list.
fn skip_to_kinds(kinds: &[u16], i: usize, stops: KindSet) -> usize {
    let mut j = i;
    while j < kinds.len() && !stops.has(kinds[j]) {
        j += 1;
    }
    j
}

#[allow(dead_code)]
fn _uses(s: &naiad_core::parser_kit::TokenStream) -> usize {
    skip_to(s, 0, KindSet::default())
}
