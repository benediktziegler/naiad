// Ported from @mermaid-js/diagram-eventmodeling 13.0.0-alpha.1, `src/parser/parser.ts`,
// `src/parser/normalise.ts`, `src/parser/detect.ts`, `src/frames.ts` and `src/codes.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Event modeling parser: recursive descent over the lexer's significant tokens, producing an
//! [`EventModel`] and diagnostics. The grammar is v12's `event-modeling.langium`:
//!
//! ```text
//! EventModel : 'eventmodeling' (AccDescr | AccTitle | Title | Entity | Frame | Data | Note | Gwt)* EOF
//! Frame      : ('tf'|'timeframe'|'rf'|'resetframe') FID Kind QualifiedName ('->>' FID)*
//!              ('[[' ID ']]')? (('`' DataType '`')? DATA_INLINE)?
//! Entity     : 'entity' QualifiedName
//! Data       : 'data' ID ('`' DataType '`')? DATA_BLOCK
//! Note       : 'note' FID ('`' DataType '`')? DATA_BLOCK
//! Gwt        : 'gwt' FID 'given' Step+ ('when' Step+)? 'then' Step+       Step: Kind ID
//! QualifiedName : ID ('.' ID)*
//! ```
//!
//! Whitespace, line breaks included, is not a token. Unlike v12 the parser does not stop at
//! the first error: it reports it, skips to the next token that starts a statement and carries
//! on. v12's one thrown error, a duplicate frame id, is an error with its message; what v12
//! dropped silently gets warnings.
//!
//! Not ported: the typed AST, symbols, statement spans and the completion probe that
//! upstream's language services use (the AST ids are kept).

use std::collections::{HashMap, HashSet};

use naiad_core::limits::{Limits, limit_breach};
use naiad_core::parser_kit::{
    KindSet, LineIndex, SourceView, TokenStream, Utf16, kind, significant_tokens, skip_to, string,
};
use naiad_core::preprocess::{Preprocessed, diagram_start, js_trim, preprocess};
use naiad_core::{Diagnostic, Severity};

use crate::convert::{acc_descr_value, acc_title_value, data_text, display_text, title_value};
use crate::lexer::lex;
use crate::model::{Data, DataBlock, Entity, EventModel, Frame, Gwt, Note, Step};
use crate::tokens as t;
use crate::view::event_modeling_view;

/// A `->>` source of the wrong kind (`evt ->> evt`), with v12's validator message.
pub const EVENTMODELING_INVALID_SOURCE: &str = "EVENTMODELING_INVALID_SOURCE";
/// A `->>` id that names no earlier frame; v12 drew no relation.
pub const EVENTMODELING_UNKNOWN_SOURCE: &str = "EVENTMODELING_UNKNOWN_SOURCE";
/// A `[[name]]` that names no `data` block; v12 showed no data for it.
pub const EVENTMODELING_UNKNOWN_DATA: &str = "EVENTMODELING_UNKNOWN_DATA";
/// A `note` or `gwt` on a frame id no frame has.
pub const EVENTMODELING_UNKNOWN_FRAME: &str = "EVENTMODELING_UNKNOWN_FRAME";
/// A frame id used twice (v12's thrown error). An error.
pub const EVENTMODELING_DUPLICATE_FRAME: &str = "EVENTMODELING_DUPLICATE_FRAME";

/// Whether `src` is an event model, as v12's detector saw the text (`/^\s*eventmodeling/`,
/// no boundary, case-sensitive): `eventmodelingX` is detected and then rejected.
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("eventmodeling")
}

// ---- tables ---------------------------------------------------------------------------------

const FRAMES: [u16; 4] = [t::TF, t::TIMEFRAME, t::RF, t::RESETFRAME];
const STARTS: [u16; 11] = [
    t::TF,
    t::TIMEFRAME,
    t::RF,
    t::RESETFRAME,
    t::ENTITY,
    t::DATA,
    t::NOTE,
    t::GWT,
    t::TITLE,
    t::ACC_TITLE,
    t::ACC_DESCR,
];
const STARTS_SET: KindSet = KindSet::of(&STARTS);
const AFTER_STATEMENT: [u16; 12] = [
    t::TF,
    t::TIMEFRAME,
    t::RF,
    t::RESETFRAME,
    t::ENTITY,
    t::DATA,
    t::NOTE,
    t::GWT,
    t::TITLE,
    t::ACC_TITLE,
    t::ACC_DESCR,
    kind::EOF,
];
const AFTER_GIVEN: [u16; 11] = [
    t::UI,
    t::PCR,
    t::PROCESSOR,
    t::CMD,
    t::COMMAND,
    t::RMO,
    t::READMODEL,
    t::EVT,
    t::EVENT,
    t::WHEN,
    t::THEN,
];
const AFTER_WHEN: [u16; 10] = [
    t::UI,
    t::PCR,
    t::PROCESSOR,
    t::CMD,
    t::COMMAND,
    t::RMO,
    t::READMODEL,
    t::EVT,
    t::EVENT,
    t::THEN,
];
const DATA_TYPE_SET: KindSet = KindSet::of(&t::DATA_TYPES);

type Table = [(&'static str, &'static [u16])];

/// Human names for what the parser expects.
const EXPECTED: &Table = &[
    ("a statement such as `tf 01 evt Name`", &STARTS),
    ("`eventmodeling`", &[t::HEADER]),
    ("a frame id such as `01`", &[t::FRAME_ID]),
    ("a kind (`ui`, `pcr`, `cmd`, `rmo` or `evt`)", &t::KIND_LIST),
    ("a name", &[t::ID]),
    ("`.` and a name", &[t::DOT]),
    ("`->>` and a source frame id", &[t::ARROW]),
    ("`[[data name]]`", &[t::OPEN_REF]),
    ("`]]`", &[t::CLOSE_REF]),
    ("a data type such as `json`", &t::DATA_TYPES),
    ("inline data such as `{ … }` or `\"…\"`", &[t::DATA_INLINE]),
    (
        "a data block: `{`, its lines, then `}` on a line of its own",
        &[t::DATA_BLOCK],
    ),
    ("`` ` ``", &[t::BACKTICK]),
    ("`given`", &[t::GIVEN]),
    ("`when`", &[t::WHEN]),
    ("`then`", &[t::THEN]),
    ("the end of the text", &[kind::EOF]),
];

/// `ExpectedTable.names`: the groups of `kinds`, deduplicated, in table order, at most five.
fn names(kinds: &[u16]) -> Vec<&'static str> {
    let mut hit: Vec<usize> = kinds
        .iter()
        .filter_map(|k| EXPECTED.iter().position(|(_, ks)| ks.contains(k)))
        .collect();
    hit.sort_unstable();
    hit.dedup();
    hit.into_iter().take(5).map(|g| EXPECTED[g].0).collect()
}

/// JavaScript `formatExpected`: `a`, `a or b`, `a, b or c`.
fn format_expected(names: &[&str]) -> String {
    match names {
        [] => "something else".into(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

/// `s.slice(0, 24)` in UTF-16 units, and whether it cut anything.
fn first_24(s: &str) -> (String, bool) {
    let units: Vec<u16> = s.encode_utf16().take(25).collect();
    if units.len() > 24 {
        (string(&units[..24]), true)
    } else {
        (s.to_owned(), false)
    }
}

/// The text statements' words, which v12 lexes as a name at a line start.
const TEXT_WORDS: [&str; 3] = ["title", "accTitle", "accDescr"];

// ---- what the parse reads ---------------------------------------------------------------------

/// A range in UTF-16 units.
type Span = (usize, usize);

/// A token's text and range.
#[derive(Debug, Clone)]
struct Text {
    value: String,
    range: Span,
}

#[derive(Debug, Clone)]
struct DataNode {
    text: String,
    data_type: Option<Text>,
}

impl DataNode {
    fn data(&self) -> Data {
        Data {
            text: self.text.clone(),
            data_type: self.data_type.as_ref().map(|t| t.value.clone()),
        }
    }
}

#[derive(Debug, Clone)]
struct Source {
    id: String,
    frame: Text,
}

#[derive(Debug, Clone)]
struct FrameNode {
    id: String,
    reset: bool,
    frame: Text,
    kind: &'static str,
    keyword: String,
    name: String,
    sources: Vec<Source>,
    data_ref: Option<Text>,
    data: Option<DataNode>,
}

#[derive(Debug, Clone)]
struct StepNode {
    kind: &'static str,
    keyword: String,
    name: Text,
}

/// A statement the model is built from.
#[derive(Debug, Clone)]
enum Child {
    /// A frame (in `frames`).
    Frame,
    Entity {
        id: String,
        name: Text,
    },
    Data {
        id: String,
        name: Text,
        data: DataNode,
    },
    Note {
        id: String,
        frame: Text,
        data: DataNode,
    },
    Gwt {
        id: String,
        frame: Text,
        given: Vec<StepNode>,
        when: Vec<StepNode>,
        then: Vec<StepNode>,
    },
}

/// A diagnostic in UTF-16 units.
type Found = (&'static str, Severity, String, Span);

// ---- the parser -------------------------------------------------------------------------------

/// Parses an event model. Never fails: problems are error diagnostics. Without `pre`, the
/// source is preprocessed here and the preprocessor's diagnostics come first.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (EventModel, Vec<Diagnostic>) {
    parse_with_limits(src, pre, &naiad_core::limits::Limits::default())
}

/// [`parse`] under a render's limits: `maxNodes` caps the frames,
/// `maxEdges` the relations (#721).
pub fn parse_with_limits(
    src: &str,
    pre: Option<&Preprocessed>,
    limits: &naiad_core::limits::Limits,
) -> (EventModel, Vec<Diagnostic>) {
    let owned;
    let (pre, own) = match pre {
        Some(p) => (p, false),
        None => {
            owned = preprocess(src);
            (&owned, true)
        }
    };
    let utf = Utf16::new(src);
    let mut p = EventModelParser::new(&utf, pre, limits);
    p.statement(EventModelParser::header);
    p.document();
    let front_title = pre.front_matter.as_ref().and_then(|f| f.title.clone());
    let model = p.normalise(front_title);
    let mut diagnostics: Vec<Diagnostic> = Vec::new();
    if own {
        diagnostics.extend(pre.diagnostics.iter().cloned());
    }
    diagnostics.extend(
        p.diags
            .into_iter()
            .map(|(code, severity, message, (s, e))| Diagnostic {
                code: code.to_owned(),
                message,
                severity,
                range: utf.range(s, e),
            }),
    );
    let mut model = model;
    model.warnings = diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Warning && d.code.starts_with("EVENTMODELING_"))
        .map(|d| d.code.clone())
        .collect();
    (model, diagnostics)
}

/// Recorded after a diagnostic; the statement loop recovers.
struct Stop;

type Rule<T = ()> = Result<T, Stop>;

struct EventModelParser<'a> {
    src: &'a [u16],
    view: SourceView,
    tokens: TokenStream,
    i: usize,
    diags: Vec<Found>,
    lines: Option<LineIndex>,
    /// Mentions per id base, for the `@n` suffixes.
    mentions: HashMap<String, usize>,
    frame_ids: HashSet<String>,
    failed_ids: HashSet<String>,
    /// The id of the frame being read, until it completes.
    pending: Option<String>,
    frames: Vec<FrameNode>,
    children: Vec<Child>,
    title: Option<(String, String)>,
    acc_title: Option<String>,
    acc_descr: Option<String>,
    /// The integrator's caps on frames (`maxNodes`) and relations (`maxEdges`).
    limits: Limits,
    /// The relations read so far.
    relations: usize,
}

impl<'a> EventModelParser<'a> {
    fn new(utf: &'a Utf16, pre: &Preprocessed, limits: &Limits) -> Self {
        let src = &utf.units[..];
        let body = utf.unit(pre.body_start);
        let directives: Vec<(usize, usize)> = pre
            .directives
            .iter()
            .map(|d| (utf.unit(d.range.start), utf.unit(d.range.end)))
            .collect();
        let view = event_modeling_view(src, body, &directives);
        let tokens = significant_tokens(lex(src, body, &view), t::TRIVIA);
        Self {
            src,
            view,
            tokens,
            i: 0,
            diags: Vec::new(),
            lines: None,
            mentions: HashMap::new(),
            frame_ids: HashSet::new(),
            failed_ids: HashSet::new(),
            pending: None,
            frames: Vec::new(),
            children: Vec::new(),
            title: None,
            acc_title: None,
            acc_descr: None,
            limits: *limits,
            relations: 0,
        }
    }

    // ---- tokens -----------------------------------------------------------------------------

    fn kind_at(&self, j: usize) -> u16 {
        self.tokens.kind.get(j).copied().unwrap_or(kind::EOF)
    }

    fn kind(&self) -> u16 {
        self.kind_at(self.i)
    }

    fn range(&self, j: usize) -> Span {
        (
            self.tokens.start.get(j).map_or(0, |&s| s as usize),
            self.tokens.end.get(j).map_or(0, |&s| s as usize),
        )
    }

    /// A token's text as v12's lexer read it, `#name;` codes as their characters.
    fn displayed(&self, j: usize) -> String {
        let (s, e) = self.range(j);
        display_text(self.src, s, e, &self.view)
    }

    /// Consumes a token of `k` and returns its text, or fails.
    fn expect(&mut self, k: u16, hint: Option<&str>) -> Rule<Text> {
        if self.kind() != k {
            return self.fail(&[k], hint);
        }
        Ok(self.text())
    }

    /// The current token's text and range; consumes it.
    fn text(&mut self) -> Text {
        let range = self.range(self.i);
        let value = self.displayed(self.i);
        self.i += 1;
        Text { value, range }
    }

    /// The end of the last token read.
    fn end(&self) -> usize {
        self.i
            .checked_sub(1)
            .and_then(|j| self.tokens.end.get(j))
            .map_or(0, |&e| e as usize)
    }

    /// `base`, then `base@2`, `base@3`, …
    fn id(&mut self, base: String) -> String {
        match self.mentions.get_mut(&base) {
            Some(n) => {
                *n += 1;
                format!("{base}@{n}")
            }
            None => {
                self.mentions.insert(base.clone(), 1);
                base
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

    fn error(&mut self, code: &'static str, message: String, range: Span) {
        self.diags.push((code, Severity::Error, message, range));
    }

    /// How an error message names the current token.
    fn found(&self) -> String {
        if self.kind() == kind::EOF {
            return "the end of the text".into();
        }
        let raw = self.displayed(self.i);
        let text = js_trim(&raw);
        let line = text.split('\n').next().unwrap_or("");
        let (head, cut) = first_24(line);
        if cut || line != text {
            format!("`{head}…`")
        } else {
            format!("`{line}`")
        }
    }

    /// Reports what was found where one of `want` was expected, then stops the statement.
    fn fail<T>(&mut self, want: &[u16], hint: Option<&str>) -> Rule<T> {
        if self.kind() == kind::ERROR {
            return self.bad_characters();
        }
        let names = names(want);
        let why = match hint {
            Some(h) => Some(h.to_owned()),
            None => self.explain(want),
        };
        let message = format!(
            "Expected {}, got {}{}.",
            format_expected(&names),
            self.found(),
            why.map_or(String::new(), |w| format!("; {w}"))
        );
        let range = self.range(self.i);
        self.error("UNEXPECTED", message, range);
        Err(Stop)
    }

    /// Text no token rule matched: unclosed data, or stray characters.
    fn bad_characters<T>(&mut self) -> Rule<T> {
        let range = self.range(self.i);
        let text = self.displayed(self.i);
        let line = self.line_of(range.0);
        let c = text.encode_utf16().next();
        if c == Some(u16::from(b'"')) || c == Some(u16::from(b'\'')) {
            let q = if c == Some(u16::from(b'"')) {
                '"'
            } else {
                '\''
            };
            self.error(
                "UNCLOSED_STRING",
                format!(
                    "Unclosed quote: the `{q}` at line {line} has no closing `{q}` on its line. Inline data in quotes ends on the line it starts."
                ),
                range,
            );
            return Err(Stop);
        }
        if c == Some(u16::from(b'{')) {
            self.error(
                "UNCLOSED_DATA",
                format!(
                    "Unclosed data: the `{{` at line {line} is not closed. Inline data ends with `}}` on its line; a data block starts a new line after `{{` and ends with `}}` on a line of its own."
                ),
                range,
            );
            return Err(Stop);
        }
        let (head, cut) = first_24(&text);
        let shown = if cut {
            format!("{head}…")
        } else {
            text.clone()
        };
        let plain = text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.');
        let why = if plain {
            ""
        } else {
            "; names are ASCII letters, digits and `_`, and start with a letter or `_`"
        };
        self.error(
            "UNEXPECTED_CHARACTER",
            format!("Unexpected character `{shown}`{why}."),
            range,
        );
        Err(Stop)
    }

    fn explain(&self, want: &[u16]) -> Option<String> {
        let k = self.kind();
        let text = if k == kind::EOF {
            String::new()
        } else {
            self.displayed(self.i)
        };
        if want.contains(&t::TF) {
            return explain_statement(k, &text);
        }
        if want.contains(&t::ID) && t::is_keyword(&text) {
            return Some(format!("`{text}` is a keyword and cannot be a name"));
        }
        if want.contains(&t::ID) && k == t::FRAME_ID {
            return Some("a name starts with a letter or `_`".into());
        }
        if k == t::FRAME_ID && want.contains(&t::UI) {
            return Some("a frame id has one to three digits".into());
        }
        if k == t::DATA_BLOCK && want.contains(&t::DATA_INLINE) {
            return Some("inline data stays on one line; write a multi-line block as `data Name { … }` and refer to it with `[[Name]]`".into());
        }
        if k == t::DATA_INLINE && want.contains(&t::DATA_BLOCK) {
            return Some(
                "a block starts a new line after `{`, and its `}` stands on a line of its own"
                    .into(),
            );
        }
        if k == t::DOT && want.contains(&t::THEN) {
            return Some("a `gwt` step names an entity without a `.`".into());
        }
        None
    }

    /// Runs one statement rule; on failure, skips to the next statement start.
    fn statement(&mut self, rule: impl FnOnce(&mut Self) -> Rule) {
        let from = self.i;
        if rule(self).is_ok() {
            return;
        }
        if let Some(id) = self.pending.take() {
            self.failed_ids.insert(id);
        }
        // Resume at the failing token when it starts a statement, else after it.
        let resume = self.i > from && self.starts_statement(self.i);
        let at = if resume {
            self.i
        } else {
            (self.i + 1).max(from + 1)
        };
        self.i = skip_to(&self.tokens, at, STARTS_SET);
    }

    /// Whether token `j` starts a statement: a statement keyword followed by what that
    /// statement takes next.
    fn starts_statement(&self, j: usize) -> bool {
        let k = self.kind_at(j);
        if !STARTS_SET.has(k) {
            return false;
        }
        let next = self.kind_at(j + 1);
        match k {
            t::DATA | t::ENTITY => next == t::ID,
            t::TITLE | t::ACC_TITLE | t::ACC_DESCR => true,
            _ => next == t::FRAME_ID,
        }
    }

    // ---- rules ------------------------------------------------------------------------------

    /// `'eventmodeling'`
    fn header(&mut self) -> Rule {
        if self.kind() != t::HEADER {
            let text = if self.kind() == kind::EOF {
                String::new()
            } else {
                self.displayed(self.i)
            };
            let hint = if text.to_lowercase().starts_with("eventmodeling") {
                "an event model starts with `eventmodeling`, in lower case and followed by a blank or a line break"
            } else {
                "an event model starts with `eventmodeling`"
            };
            return self.fail(&[t::HEADER], Some(hint));
        }
        self.i += 1;
        Ok(())
    }

    /// `(AccDescr | AccTitle | Title | Entity | Frame | Data | Note | Gwt)* EOF`
    fn document(&mut self) {
        loop {
            let k = self.kind();
            if k == kind::EOF {
                return;
            }
            self.statement(|p| p.dispatch(k));
        }
    }

    fn dispatch(&mut self, k: u16) -> Rule {
        match k {
            _ if FRAMES.contains(&k) => self.frame(),
            t::ENTITY => self.entity(),
            t::DATA => self.data_block(),
            t::NOTE => self.note(),
            t::GWT => self.gwt(),
            t::TITLE | t::ACC_TITLE | t::ACC_DESCR => {
                self.text_statement(k);
                Ok(())
            }
            _ => self.fail(&AFTER_STATEMENT, None),
        }
    }

    /// `Kind`: one of the kind keywords; its text and short form.
    fn kind_of(&mut self) -> Rule<(Text, &'static str)> {
        let Some(short) = t::kind_of(self.kind()) else {
            return self.fail(&t::KIND_LIST, None);
        };
        Ok((self.text(), short))
    }

    /// `QualifiedName: ID ('.' ID)*`
    fn qualified_name(&mut self) -> Rule<Text> {
        let first = self.expect(t::ID, None)?;
        let mut value = first.value;
        while self.kind() == t::DOT {
            self.i += 1;
            let next = self.expect(t::ID, Some("a name goes after each `.`"))?;
            value.push('.');
            value.push_str(&next.value);
        }
        Ok(Text {
            value,
            range: (first.range.0, self.end()),
        })
    }

    /// An optional data type between backticks, then a data token of `k`.
    fn data(&mut self, k: u16) -> Rule<DataNode> {
        let mut data_type = None;
        if self.kind() == t::BACKTICK {
            self.i += 1;
            if !DATA_TYPE_SET.has(self.kind()) {
                return self.fail(&t::DATA_TYPES, None);
            }
            data_type = Some(self.text());
            self.expect(t::BACKTICK, None)?;
        }
        let token = self.expect(k, None)?;
        Ok(DataNode {
            text: data_text(&token.value),
            data_type,
        })
    }

    /// A frame keyword, its id, kind and qualified name, then its sources, a data reference
    /// and inline data, each optional.
    fn frame(&mut self) -> Rule {
        let k = self.kind();
        let keyword = self.text();
        let frame = self.expect(t::FRAME_ID, None)?;
        self.pending = Some(frame.value.clone());
        self.duplicate(&frame, keyword.range.0);
        let (kind_text, short) = self.kind_of()?;
        let name = self.qualified_name()?;
        let mut sources = Vec::new();
        while self.kind() == t::ARROW {
            let arrow = self.range(self.i).0;
            self.i += 1;
            let source = self.expect(t::FRAME_ID, None)?;
            self.relations += 1;
            if let Some(m) = limit_breach(self.relations, self.limits.max_edges, "relations") {
                let relation = (arrow, source.range.1);
                self.diags
                    .push(("EDGE_LIMIT", Severity::Error, m, relation));
            }
            sources.push(Source {
                id: String::new(),
                frame: source,
            });
        }
        let mut data_ref = None;
        if self.kind() == t::OPEN_REF {
            self.i += 1;
            data_ref = Some(self.expect(t::ID, None)?);
            self.expect(t::CLOSE_REF, None)?;
        }
        let mut data = None;
        if self.kind() == t::BACKTICK || self.kind() == t::DATA_INLINE {
            data = Some(self.data(t::DATA_INLINE)?);
        }
        let range = (keyword.range.0, self.end());
        let id = self.id(format!("frame:{}", frame.value));
        for s in &mut sources {
            let base = format!("relation:{}->{}", s.frame.value, frame.value);
            s.id = match self.mentions.get_mut(&base) {
                Some(n) => {
                    *n += 1;
                    format!("{base}@{n}")
                }
                None => {
                    self.mentions.insert(base.clone(), 1);
                    base
                }
            };
        }
        self.frame_ids.insert(frame.value.clone());
        self.pending = None;
        self.children.push(Child::Frame);
        self.frames.push(FrameNode {
            id,
            reset: k == t::RF || k == t::RESETFRAME,
            frame,
            kind: short,
            keyword: kind_text.value,
            name: name.value,
            sources,
            data_ref,
            data,
        });
        if let Some(m) = limit_breach(self.frames.len(), self.limits.max_nodes, "frames") {
            self.diags.push(("NODE_LIMIT", Severity::Error, m, range));
        }
        Ok(())
    }

    /// v12's thrown error: a frame id read before, tf and rf alike.
    fn duplicate(&mut self, frame: &Text, start: usize) {
        if !self.frame_ids.contains(&frame.value) {
            return;
        }
        let line = self.line_of(start);
        self.error(
            EVENTMODELING_DUPLICATE_FRAME,
            format!(
                "Duplicate event modeling frame ID \"{}\" on line {line}",
                frame.value
            ),
            frame.range,
        );
    }

    /// `'entity' QualifiedName`
    fn entity(&mut self) -> Rule {
        self.i += 1;
        let name = self.qualified_name()?;
        let id = self.id(format!("entity:{}", name.value));
        self.children.push(Child::Entity { id, name });
        Ok(())
    }

    /// `'data' ID ('`' DataType '`')? DATA_BLOCK`
    fn data_block(&mut self) -> Rule {
        self.i += 1;
        let name = self.expect(t::ID, None)?;
        let data = self.data(t::DATA_BLOCK)?;
        let id = self.id(format!("data:{}", name.value));
        self.children.push(Child::Data { id, name, data });
        Ok(())
    }

    /// `'note' FID ('`' DataType '`')? DATA_BLOCK`
    fn note(&mut self) -> Rule {
        self.i += 1;
        let frame = self.expect(t::FRAME_ID, None)?;
        let data = self.data(t::DATA_BLOCK)?;
        let id = self.id(format!("note:{}", frame.value));
        self.children.push(Child::Note { id, frame, data });
        Ok(())
    }

    /// `'gwt' FID 'given' Step+ ('when' Step+)? 'then' Step+`
    fn gwt(&mut self) -> Rule {
        self.i += 1;
        let frame = self.expect(t::FRAME_ID, None)?;
        self.expect(t::GIVEN, None)?;
        let given = self.steps()?;
        let mut when = Vec::new();
        if self.kind() == t::WHEN {
            self.i += 1;
            when = self.steps()?;
        } else if self.kind() != t::THEN {
            return self.fail(&AFTER_GIVEN, None);
        }
        if self.kind() != t::THEN {
            return self.fail(&AFTER_WHEN, None);
        }
        self.i += 1;
        let then = self.steps()?;
        let id = self.id(format!("gwt:{}", frame.value));
        self.children.push(Child::Gwt {
            id,
            frame,
            given,
            when,
            then,
        });
        Ok(())
    }

    /// `Step+`, `Step: Kind ID`
    fn steps(&mut self) -> Rule<Vec<StepNode>> {
        let mut out = Vec::new();
        loop {
            let (text, short) = self.kind_of()?;
            let name = self.expect(t::ID, None)?;
            out.push(StepNode {
                kind: short,
                keyword: text.value,
                name,
            });
            if t::kind_of(self.kind()).is_none() {
                return Ok(out);
            }
        }
    }

    /// `title …`, `accTitle: …`, `accDescr …` (the last of each wins).
    fn text_statement(&mut self, k: u16) {
        let token = self.text();
        match k {
            t::TITLE => {
                let id = self.id("title".into());
                self.title = Some((title_value(&token.value), id));
            }
            t::ACC_TITLE => {
                self.id("accTitle".into());
                self.acc_title = Some(acc_title_value(&token.value));
            }
            _ => {
                self.id("accDescr".into());
                self.acc_descr = Some(acc_descr_value(&token.value));
            }
        }
    }

    // ---- the model --------------------------------------------------------------------------

    fn normalise(&mut self, front_matter_title: Option<String>) -> EventModel {
        let frames: Vec<Frame> = self
            .frames
            .iter()
            .map(|f| Frame {
                id: f.frame.value.clone(),
                reset: f.reset,
                kind: f.kind,
                keyword: f.keyword.clone(),
                name: f.name.clone(),
                sources: f.sources.iter().map(|s| s.frame.value.clone()).collect(),
                source_ast_ids: f.sources.iter().map(|s| s.id.clone()).collect(),
                data_ref: f.data_ref.as_ref().map(|d| d.value.clone()),
                data: f.data.as_ref().map(DataNode::data),
                ast_id: f.id.clone(),
            })
            .collect();
        let mut model = EventModel::default();
        let mut data_names = HashSet::new();
        let step = |s: &StepNode| Step {
            kind: s.kind,
            keyword: s.keyword.clone(),
            name: s.name.value.clone(),
        };
        for child in &self.children {
            match child {
                Child::Frame => {}
                Child::Entity { id, name } => model.entities.push(Entity {
                    name: name.value.clone(),
                    ast_id: id.clone(),
                }),
                Child::Data { id, name, data } => {
                    data_names.insert(name.value.clone());
                    model.data_blocks.push(DataBlock {
                        name: name.value.clone(),
                        data: data.data(),
                        ast_id: id.clone(),
                    });
                }
                Child::Note { id, frame, data } => model.notes.push(Note {
                    frame: frame.value.clone(),
                    data: data.data(),
                    ast_id: id.clone(),
                }),
                Child::Gwt {
                    id,
                    frame,
                    given,
                    when,
                    then,
                } => model.gwts.push(Gwt {
                    frame: frame.value.clone(),
                    given: given.iter().map(step).collect(),
                    when: when.iter().map(step).collect(),
                    then: then.iter().map(step).collect(),
                    ast_id: id.clone(),
                }),
            }
        }
        let frame_at = first_frame_at(&frames);
        self.warnings(&frames, &frame_at, &data_names);
        match self.title.take() {
            Some((text, id)) if !text.is_empty() => {
                model.title = Some(text);
                model.title_ast_id = Some(id);
            }
            _ => model.title = front_matter_title.filter(|t| !t.is_empty()),
        }
        model.acc_title = self.acc_title.take().unwrap_or_default();
        model.acc_descr = self.acc_descr.take().unwrap_or_default();
        model.frames = frames;
        model
    }

    /// One warning per kind, at its first case.
    fn warnings(
        &mut self,
        frames: &[Frame],
        frame_at: &HashMap<String, usize>,
        data_names: &HashSet<String>,
    ) {
        let mut invalid: Option<(String, Span)> = None;
        let mut unknown_source: Option<(String, Span)> = None;
        let mut unknown_data: Option<(String, Span)> = None;
        let mut unknown_frame: Option<(String, Span)> = None;
        for (index, node) in self.frames.iter().enumerate() {
            for s in &node.sources {
                let id = &s.frame.value;
                let at = frame_at.get(id).copied();
                if let Some(a) = at
                    && a <= index
                    && !allows_source(node.kind, frames[a].kind)
                {
                    invalid.get_or_insert_with(|| {
                        (
                            invalid_source_message(node.kind, &frames[a].keyword),
                            s.frame.range,
                        )
                    });
                }
                match at {
                    None => {
                        if self.failed_ids.contains(id) {
                            continue;
                        }
                        unknown_source.get_or_insert_with(|| {
                            (
                                format!(
                                    "Frame {} names the source frame {id}, which no frame has, so no relation is drawn from it.",
                                    node.frame.value
                                ),
                                s.frame.range,
                            )
                        });
                    }
                    Some(a) if a > index => {
                        unknown_source.get_or_insert_with(|| {
                            (
                                format!(
                                    "Frame {} names the source frame {id}, which comes after it, so no relation is drawn from it: a source must come first.",
                                    node.frame.value
                                ),
                                s.frame.range,
                            )
                        });
                    }
                    Some(_) => {}
                }
            }
            if let Some(r) = &node.data_ref
                && !data_names.contains(&r.value)
            {
                unknown_data.get_or_insert_with(|| {
                    (
                        format!(
                            "Frame {} refers to the data `{}`, which no `data` block defines, so it shows no data from it.",
                            node.frame.value, r.value
                        ),
                        r.range,
                    )
                });
            }
        }
        for child in &self.children {
            let (what, frame) = match child {
                Child::Note { frame, .. } => ("This note", frame),
                Child::Gwt { frame, .. } => ("This `gwt`", frame),
                _ => continue,
            };
            let id = &frame.value;
            if !frame_at.contains_key(id) && !self.failed_ids.contains(id) {
                unknown_frame.get_or_insert_with(|| {
                    (
                        format!("{what} is on frame {id}, which no frame has."),
                        frame.range,
                    )
                });
            }
        }
        for (code, case) in [
            (EVENTMODELING_INVALID_SOURCE, invalid),
            (EVENTMODELING_UNKNOWN_SOURCE, unknown_source),
            (EVENTMODELING_UNKNOWN_DATA, unknown_data),
            (EVENTMODELING_UNKNOWN_FRAME, unknown_frame),
        ] {
            if let Some((message, range)) = case {
                self.diags.push((code, Severity::Warning, message, range));
            }
        }
    }
}

/// Why the token `k` (`text`) starts no statement.
fn explain_statement(k: u16, text: &str) -> Option<String> {
    if k == t::ID {
        if let Some(word) = TEXT_WORDS.iter().find(|w| **w == text) {
            let tail = if *word == "title" {
                " My model"
            } else {
                ": …"
            };
            return Some(format!(
                "`{word}` is read only after another statement on the same line, as in `eventmodeling {word}{tail}`"
            ));
        }
        if t::is_keyword(&text.to_lowercase()) {
            return Some("keywords are written in lower case".into());
        }
    }
    Some(match k {
        t::HEADER => "an event model has one `eventmodeling`, at its start".into(),
        t::DATA_BLOCK => "inline data after a frame stays on one line; write a multi-line block as `data Name { … }` and refer to it with `[[Name]]`".into(),
        t::ARROW | t::OPEN_REF | t::DATA_INLINE => "a frame takes its parts in this order: `->>` sources, then `[[data]]`, then inline data".into(),
        t::BACKTICK => "a data type goes right before its data, as in `` `json` { … } ``".into(),
        _ => return None,
    })
}

/// v12's validator: the kinds a frame of each kind may take input from, and their names.
fn allowed(target: &str) -> (&'static [&'static str], &'static str, &'static str) {
    match target {
        "cmd" => (&["ui", "pcr"], "command", "ui or processor"),
        "evt" => (&["cmd"], "event", "command"),
        "rmo" => (&["evt"], "read model", "event"),
        "pcr" => (&["rmo"], "processor", "read model"),
        _ => (&["rmo"], "ui", "read model"),
    }
}

/// v12's validator message for a `target` frame taking input from a `source` keyword.
fn invalid_source_message(target: &str, source: &str) -> String {
    let (_, label, expected) = allowed(target);
    format!("A {label} can only receive input from a {expected}, not from '{source}'.")
}

/// Whether v12's validator allows a `target` frame to take input from a `source` frame.
fn allows_source(target: &str, source: &str) -> bool {
    allowed(target).0.contains(&source)
}

/// Each frame id's first frame, by its index.
pub(crate) fn first_frame_at(frames: &[Frame]) -> HashMap<String, usize> {
    let mut at = HashMap::new();
    for (k, f) in frames.iter().enumerate() {
        at.entry(f.id.clone()).or_insert(k);
    }
    at
}
