// Ported from @mermaid-js/diagram-sequence 13.0.0-alpha.2, `src/parser/parser.ts`,
// `src/parser/rules.ts`, `src/parser/tables.ts`, `src/parser/arrows.ts` and
// `src/parser/detect.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Sequence parser: recursive descent over the lexer's tokens, producing a [`SequenceModel`]
//! and diagnostics. The grammar is v12's `sequenceDiagram.jison`, ported rule by rule, so it
//! accepts and rejects what jison does; unlike jison it does not stop at the first error: it
//! reports it, skips to the next line break or `;` and carries on. Blocks are frames on a
//! stack, not recursion.
//!
//! Not ported: the typed AST, symbols, statement spans and the completion probe that upstream's
//! language services use.

use std::collections::HashMap;

use naiad_core::Diagnostic;
use naiad_core::parser_kit::{
    AstIds, KindSet, LineIndex, SourceView, SourceViewOptions, TokenStream, Utf16, cook, esc_name,
    kind, significant_tokens, skip_to, source_view, string,
};
use naiad_core::preprocess::{Preprocessed, diagram_start, js_trim, preprocess};

use crate::lexer::lex;
use crate::model::{Builder, Diag, MessageStmt, NoteStmt, Parts, SequenceModel, Statement};
use crate::normalise::{
    MenuType, menu_data, message_text, parse_box_data, parse_message, participant_data,
};
use crate::tokens as t;

/// Whether `src` is a sequence diagram, as v12's detector saw it.
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("sequenceDiagram")
}

/// Parse options.
#[derive(Debug, Clone, PartialEq)]
pub struct ParseOptions {
    /// The deepest block nesting (`DEPTH_LIMIT`).
    pub max_depth: f64,
    /// The most participants (`NODE_LIMIT`).
    pub max_nodes: f64,
    /// The most messages (`EDGE_LIMIT`).
    pub max_edges: f64,
}

impl Default for ParseOptions {
    fn default() -> Self {
        Self::with_limits(&naiad_core::limits::DEFAULT_LIMITS)
    }
}

impl ParseOptions {
    /// The options for a render's resource limits: upstream's plugin hands the parser the
    /// integrator's `maxDepth`, `maxNodes` and `maxEdges` (see [`naiad_core::limits`]).
    pub fn with_limits(limits: &naiad_core::limits::Limits) -> Self {
        Self {
            max_depth: limits.max_depth,
            max_nodes: limits.max_nodes,
            max_edges: limits.max_edges,
        }
    }
}

/// Parses a sequence diagram. Never fails: problems are error diagnostics. Without `pre`, the
/// source is preprocessed here and the preprocessor's diagnostics come first.
pub fn parse(
    src: &str,
    pre: Option<&Preprocessed>,
    options: &ParseOptions,
) -> (SequenceModel, Vec<Diagnostic>) {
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
    let mut p = SequenceParser::new(&utf, pre, options);
    p.header();
    p.document();
    // D218, D652: the front-matter title where the in-text `title` goes, when the text has none.
    if p.db.title.as_deref().is_none_or(str::is_empty)
        && let Some(t) = pre.front_matter.as_ref().and_then(|f| f.title.as_ref())
        && !t.is_empty()
    {
        p.db.title = Some(t.clone());
    }
    let (model, diags) = p.db.model();
    diagnostics.extend(diags.into_iter().map(|d| to_diagnostic(&utf, d)));
    (model, diagnostics)
}

fn to_diagnostic(utf: &Utf16, d: Diag) -> Diagnostic {
    Diagnostic {
        code: d.code,
        message: d.message,
        severity: d.severity,
        range: utf.range(d.start, d.end),
    }
}

/// Thrown inside the parser after a diagnostic is recorded; caught at statement level.
struct Stop;

type Rule<T = ()> = Result<T, Stop>;

// ---- tables ------------------------------------------------------------------------------

const LINE_END: &[u16] = &[kind::NEWLINE, t::SEMI, t::ALIAS_END, t::EOF];
const NEWLINE: KindSet = KindSet::of(LINE_END);
const BOUNDARY: KindSet = KindSet::of(&[kind::EOF, kind::NEWLINE, t::SEMI, t::ALIAS_END, t::EOF]);
const PARSER_TRIVIA: KindSet = KindSet::of(&[
    kind::COMMENT,
    kind::DIRECTIVE,
    kind::SPACE,
    t::ACC_DESCR_MULTILINE,
    t::ACC_DESCR_MULTILINE_END,
]);
const ACTOR: &[u16] = &[t::ACTOR];
const ACTOR_OR_LINK: &[u16] = &[t::ACTOR, t::LINK];
const PARTICIPANT_KEYWORDS: &[u16] = &[t::PARTICIPANT, t::PARTICIPANT_ACTOR, t::DESTROY];

const ARROWS: [(u16, &str); 26] = [
    (t::SOLID_OPEN_ARROW, "solid_open"),
    (t::DOTTED_OPEN_ARROW, "dotted_open"),
    (t::SOLID_ARROW, "solid"),
    (t::SOLID_ARROW_TOP, "solid_top"),
    (t::SOLID_ARROW_BOTTOM, "solid_bottom"),
    (t::STICK_ARROW_TOP, "stick_top"),
    (t::STICK_ARROW_BOTTOM, "stick_bottom"),
    (t::SOLID_ARROW_TOP_DOTTED, "solid_top_dotted"),
    (t::SOLID_ARROW_BOTTOM_DOTTED, "solid_bottom_dotted"),
    (t::STICK_ARROW_TOP_DOTTED, "stick_top_dotted"),
    (t::STICK_ARROW_BOTTOM_DOTTED, "stick_bottom_dotted"),
    (t::SOLID_ARROW_TOP_REVERSE, "solid_arrow_top_reverse"),
    (t::SOLID_ARROW_BOTTOM_REVERSE, "solid_arrow_bottom_reverse"),
    (t::STICK_ARROW_TOP_REVERSE, "stick_arrow_top_reverse"),
    (t::STICK_ARROW_BOTTOM_REVERSE, "stick_arrow_bottom_reverse"),
    (
        t::SOLID_ARROW_TOP_REVERSE_DOTTED,
        "solid_arrow_top_reverse_dotted",
    ),
    (
        t::SOLID_ARROW_BOTTOM_REVERSE_DOTTED,
        "solid_arrow_bottom_reverse_dotted",
    ),
    (
        t::STICK_ARROW_TOP_REVERSE_DOTTED,
        "stick_arrow_top_reverse_dotted",
    ),
    (
        t::STICK_ARROW_BOTTOM_REVERSE_DOTTED,
        "stick_arrow_bottom_reverse_dotted",
    ),
    (t::BIDIRECTIONAL_SOLID_ARROW, "bidirectional_solid"),
    (t::DOTTED_ARROW, "dotted"),
    (t::BIDIRECTIONAL_DOTTED_ARROW, "bidirectional_dotted"),
    (t::SOLID_CROSS, "solid_cross"),
    (t::DOTTED_CROSS, "dotted_cross"),
    (t::SOLID_POINT, "solid_point"),
    (t::DOTTED_POINT, "dotted_point"),
];

const ARROW_TOKENS: &[u16] = &[
    t::SOLID_OPEN_ARROW,
    t::DOTTED_OPEN_ARROW,
    t::SOLID_ARROW,
    t::SOLID_ARROW_TOP,
    t::SOLID_ARROW_BOTTOM,
    t::STICK_ARROW_TOP,
    t::STICK_ARROW_BOTTOM,
    t::SOLID_ARROW_TOP_DOTTED,
    t::SOLID_ARROW_BOTTOM_DOTTED,
    t::STICK_ARROW_TOP_DOTTED,
    t::STICK_ARROW_BOTTOM_DOTTED,
    t::SOLID_ARROW_TOP_REVERSE,
    t::SOLID_ARROW_BOTTOM_REVERSE,
    t::STICK_ARROW_TOP_REVERSE,
    t::STICK_ARROW_BOTTOM_REVERSE,
    t::SOLID_ARROW_TOP_REVERSE_DOTTED,
    t::SOLID_ARROW_BOTTOM_REVERSE_DOTTED,
    t::STICK_ARROW_TOP_REVERSE_DOTTED,
    t::STICK_ARROW_BOTTOM_REVERSE_DOTTED,
    t::BIDIRECTIONAL_SOLID_ARROW,
    t::DOTTED_ARROW,
    t::BIDIRECTIONAL_DOTTED_ARROW,
    t::SOLID_CROSS,
    t::DOTTED_CROSS,
    t::SOLID_POINT,
    t::DOTTED_POINT,
];

fn arrow_kind(k: u16) -> &'static str {
    ARROWS
        .iter()
        .find(|(a, _)| *a == k)
        .map_or("solid", |(_, n)| n)
}

fn fragment_of(k: u16) -> Option<&'static str> {
    Some(match k {
        t::LOOP => "loop",
        t::ALT => "alt",
        t::OPT => "opt",
        t::PAR => "par",
        t::PAR_OVER => "par_over",
        t::CRITICAL => "critical",
        t::BREAK => "break",
        _ => return None,
    })
}

/// The section keyword each fragment takes.
fn section_of(fragment: &str) -> Option<u16> {
    Some(match fragment {
        "alt" => t::ELSE,
        "par" | "par_over" => t::AND,
        "critical" => t::OPTION,
        _ => return None,
    })
}

fn section_name(k: u16) -> &'static str {
    match k {
        t::ELSE => "else",
        t::AND => "and",
        t::OPTION => "option",
        _ => "",
    }
}

fn section_owner(k: u16) -> &'static str {
    match k {
        t::ELSE => "`alt`",
        t::AND => "`par` or `par_over`",
        _ => "`critical`",
    }
}

fn menu_of(k: u16) -> Option<MenuType> {
    Some(match k {
        t::LINKS => MenuType::Links,
        t::LINK => MenuType::Link,
        t::PROPERTIES => MenuType::Properties,
        t::DETAILS => MenuType::Details,
        _ => return None,
    })
}

const STATEMENT_START: &[u16] = &[
    t::ACTOR,
    t::PARTICIPANT,
    t::PARTICIPANT_ACTOR,
    t::CREATE,
    t::DESTROY,
    t::BOX,
    t::AUTONUMBER,
    t::ACTIVATE,
    t::DEACTIVATE,
    t::NOTE,
    t::LINKS,
    t::LINK,
    t::PROPERTIES,
    t::DETAILS,
    t::TITLE,
    t::LEGACY_TITLE,
    t::ACC_TITLE,
    t::ACC_DESCR,
    t::ACC_DESCR_MULTILINE_VALUE,
    t::LOOP,
    t::RECT,
    t::OPT,
    t::ALT,
    t::PAR,
    t::PAR_OVER,
    t::CRITICAL,
    t::BREAK,
];

fn doc_kinds() -> Vec<u16> {
    let mut v = STATEMENT_START.to_vec();
    v.extend_from_slice(LINE_END);
    v.extend_from_slice(&[t::INVALID, kind::EOF]);
    v
}

const HEADER: &[u16] = &[t::SD];
const PLACEMENTS: &[u16] = &[t::LEFT_OF, t::RIGHT_OF, t::OVER];
const TXT: &[u16] = &[t::TXT];
const REST: &[u16] = &[t::REST_OF_LINE];
const CONFIG_CONTENT: &[u16] = &[t::CONFIG_CONTENT];
const CONFIG_END: &[u16] = &[t::CONFIG_END];
const ACC_TITLE_VALUE: &[u16] = &[t::ACC_TITLE_VALUE];
const ACC_DESCR_VALUE: &[u16] = &[t::ACC_DESCR_VALUE];

/// Human names for what the parser expects, in table order.
fn expected_group(k: u16) -> Option<usize> {
    Some(match k {
        t::ACTOR | t::LINK => 0,
        k if ARROW_TOKENS.contains(&k) => 1,
        t::PLUS | t::MINUS => 2,
        t::PARENS => 3,
        t::TXT => 4,
        t::AS => 5,
        t::CONFIG_START => 6,
        t::CONFIG_CONTENT => 7,
        t::CONFIG_END => 8,
        t::LEFT_OF | t::RIGHT_OF | t::OVER => 9,
        t::COMMA => 10,
        t::NUM => 11,
        t::OFF => 12,
        t::PARTICIPANT | t::PARTICIPANT_ACTOR | t::DESTROY => 13,
        t::END => 14,
        t::ELSE => 15,
        t::AND => 16,
        t::OPTION => 17,
        kind::NEWLINE | t::SEMI | t::ALIAS_END => 18,
        k if STATEMENT_START.contains(&k) => 19,
        t::SD => 20,
        t::REST_OF_LINE
        | t::ACC_TITLE_VALUE
        | t::ACC_DESCR_VALUE
        | t::ACC_DESCR_MULTILINE_VALUE => 21,
        kind::EOF | t::EOF => 22,
        _ => return None,
    })
}

const GROUP_NAMES: [&str; 23] = [
    "a participant id",
    "an arrow such as `->>`",
    "an activation sign such as `+`",
    "a central connection `()`",
    "a message text such as `: Hello`",
    "`as`",
    "participant data `@{ … }`",
    "the participant data",
    "`}`",
    "a note position such as `left of`",
    "`,`",
    "a number",
    "`off`",
    "a participant line such as `participant A`",
    "`end`",
    "`else`",
    "`and`",
    "`option`",
    "a line break or `;`",
    "a statement such as `participant` or `loop`",
    "`sequenceDiagram`",
    "text",
    "the end of the text",
];

fn expected_names(kinds: &[u16]) -> Vec<&'static str> {
    let mut hit: Vec<usize> = Vec::new();
    for &k in kinds {
        if let Some(g) = expected_group(k)
            && !hit.contains(&g)
        {
            hit.push(g);
        }
    }
    hit.sort_unstable();
    hit.into_iter().take(5).map(|g| GROUP_NAMES[g]).collect()
}

fn format_expected(names: &[&str]) -> String {
    match names {
        [] => "something else".into(),
        [one] => (*one).into(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

fn hint_of(k: u16) -> Option<&'static str> {
    Some(match k {
        t::PARTICIPANT => "write it as `participant <id>` or `participant <id> as <label>`",
        t::PARTICIPANT_ACTOR => "write it as `actor <id>` or `actor <id> as <label>`",
        t::DESTROY => "write it as `destroy <id>`",
        t::CREATE => "write it as `create participant <id>` or `create actor <id>`",
        t::NOTE => {
            "write it as `note left of <id>: <text>`, `note right of <id>: <text>` or `note over <id>,<id>: <text>`"
        }
        t::ACTIVATE => "write it as `activate <id>`",
        t::DEACTIVATE => "write it as `deactivate <id>`",
        t::AUTONUMBER => {
            "write it as `autonumber`, `autonumber <start>`, `autonumber <start> <step>` or `autonumber off`"
        }
        t::ACTOR => "write a message as `<from><arrow><to>: <text>`, e.g. `Alice->>Bob: Hello`",
        t::LINKS => "write it as `links <id>: {\"label\": \"url\"}`",
        t::LINK => "write it as `link <id>: <label> @ <url>`",
        t::PROPERTIES => "write it as `properties <id>: {\"key\": \"value\"}`",
        t::DETAILS => "write it as `details <id>: <element id>`",
        _ => return None,
    })
}

/// An open block.
struct Frame {
    keyword: u16,
    word: String,
    opener: (usize, usize),
    /// The fragment's kind, for its sections.
    fragment: Option<&'static str>,
}

struct SequenceParser<'a> {
    src: &'a [u16],
    view: SourceView,
    db: Builder,
    ids: AstIds,
    tokens: TokenStream,
    i: usize,
    lines: Option<LineIndex>,
    hint: Option<&'static str>,
    frames: Vec<Frame>,
    max_depth: f64,
    mentions: HashMap<String, usize>,
    pairs: HashMap<String, usize>,
    fragment_count: HashMap<&'static str, usize>,
    dangling_end: Option<usize>,
    doc_kinds: Vec<u16>,
}

impl<'a> SequenceParser<'a> {
    fn new(utf: &'a Utf16, pre: &Preprocessed, options: &ParseOptions) -> Self {
        let src = &utf.units[..];
        let body = utf.unit(pre.body_start);
        let directives: Vec<(usize, usize)> = pre
            .directives
            .iter()
            .map(|d| (utf.unit(d.range.start), utf.unit(d.range.end)))
            .collect();
        let view = source_view(src, body, &directives, SourceViewOptions::default());
        let tokens = significant_tokens(lex(src, body, &view), PARSER_TRIVIA);
        Self {
            src,
            view,
            db: Builder::with_caps(
                naiad_core::limits::count(options.max_depth).saturating_add(1),
                options.max_nodes,
                options.max_edges,
            ),
            ids: AstIds::default(),
            tokens,
            i: 0,
            lines: None,
            hint: None,
            frames: Vec::new(),
            max_depth: options.max_depth,
            mentions: HashMap::new(),
            pairs: HashMap::new(),
            fragment_count: HashMap::new(),
            dangling_end: None,
            doc_kinds: doc_kinds(),
        }
    }

    // ---- tokens -----------------------------------------------------------------------------

    fn kind_at(&self, j: usize) -> u16 {
        self.tokens.kind.get(j).copied().unwrap_or(kind::EOF)
    }

    fn kind(&self) -> u16 {
        self.kind_at(self.i)
    }

    fn start(&self, j: usize) -> usize {
        self.tokens.start.get(j).map_or(0, |&s| s as usize)
    }

    fn end(&self, j: usize) -> usize {
        self.tokens.end.get(j).map_or(0, |&s| s as usize)
    }

    fn raw_at(&self, j: usize) -> String {
        string(&cook(self.src, self.start(j), self.end(j), &self.view))
    }

    fn raw(&self) -> String {
        self.raw_at(self.i)
    }

    fn range(&self, a: usize, b: usize) -> (usize, usize) {
        (self.start(a), self.end(b))
    }

    fn span(&self, from: usize) -> (usize, usize) {
        let start = self.start(from);
        (
            start,
            if self.i > from {
                self.end(self.i - 1)
            } else {
                start
            },
        )
    }

    // ---- errors and recovery ----------------------------------------------------------------

    fn line_of(&mut self, at: usize) -> usize {
        let src = self.src;
        self.lines
            .get_or_insert_with(|| LineIndex::new(src))
            .line(at)
            + 1
    }

    fn found(&self, j: usize) -> String {
        let k = self.kind_at(j);
        if k == kind::EOF || k == t::EOF {
            return "the end of the text".into();
        }
        if k == kind::NEWLINE || k == t::ALIAS_END {
            return "a line break".into();
        }
        if k == kind::ERROR && self.start(j) == self.end(j) {
            return if self.start(j) >= self.src.len() {
                "the end of the text".into()
            } else {
                "a line break".into()
            };
        }
        let raw = self.raw_at(j);
        let text = js_trim(&raw);
        if text.is_empty() {
            return if k == t::SEMI {
                "`;`".into()
            } else {
                "nothing".into()
            };
        }
        let units: Vec<u16> = text.encode_utf16().collect();
        if units.len() > 24 {
            format!("`{}…`", string(&units[..24]))
        } else {
            format!("`{text}`")
        }
    }

    /// Reports what was found where one of `want` was expected, then stops the statement.
    fn fail(&mut self, want: &[u16], hint: Option<&'static str>) -> Stop {
        let hint = hint.or(self.hint);
        let k = self.kind();
        let at = self.range(self.i, self.i);
        if k == kind::ERROR && at.1 > at.0 {
            let message = format!(
                "Unexpected character `{}`{}.",
                self.raw(),
                hint.map(|h| format!("; {h}")).unwrap_or_default()
            );
            self.db.error("UNEXPECTED_CHARACTER", message, at);
            return Stop;
        }
        let mut message = format!(
            "Expected {}, got {}.",
            format_expected(&expected_names(want)),
            self.found(self.i)
        );
        if let Some(why) = self.explain().or(hint) {
            message.pop();
            message.push_str(&format!("; {why}."));
        }
        self.db.error("UNEXPECTED", message, at);
        Stop
    }

    fn explain(&self) -> Option<&'static str> {
        (self.kind() == t::INVALID && self.raw().contains(['<', '>'])).then_some(
            "a participant id cannot hold `<` or `>`: write the label with `as`, e.g. `participant A as <label>`",
        )
    }

    fn recover(&mut self) {
        self.i = skip_to(&self.tokens, self.i, BOUNDARY);
    }

    fn expect(&mut self, want: &[u16]) -> Rule<usize> {
        if !want.contains(&self.kind()) {
            return Err(self.fail(want, None));
        }
        self.i += 1;
        Ok(self.i - 1)
    }

    fn separator(&mut self) -> Rule {
        if !NEWLINE.has(self.kind()) {
            return Err(self.fail(LINE_END, None));
        }
        self.i += 1;
        Ok(())
    }

    // ---- participants -----------------------------------------------------------------------

    fn participant_ast(&mut self, name: &str) -> String {
        let n = self.mentions.entry(name.to_owned()).or_default();
        *n += 1;
        let id = format!("p:{}", esc_name(name));
        if *n == 1 { id } else { format!("{id}@{n}") }
    }

    fn actor(&mut self, want: &[u16]) -> Rule<(String, (usize, usize))> {
        let j = self.expect(want)?;
        Ok((self.raw_at(j), self.range(j, j)))
    }

    fn reference(&mut self, name: &str, range: (usize, usize)) {
        let id = self.participant_ast(name);
        self.db.mention(name, &id, range);
    }

    /// `participant …`, `actor …` or `destroy …`, after an optional `create` at `outer`.
    fn participant_statement(&mut self, from: usize, create: Option<usize>) -> Rule {
        let kw = self.kind();
        self.hint = hint_of(if create.is_some() { t::CREATE } else { kw });
        self.expect(PARTICIPANT_KEYWORDS)?;
        let (name, _) = self.actor(if kw == t::DESTROY {
            ACTOR_OR_LINK
        } else {
            ACTOR
        })?;
        let mut data = None;
        let mut alias = None;
        if kw != t::DESTROY {
            if self.kind() == t::CONFIG_START {
                let open = self.i;
                self.i += 1;
                let content = self.expect(CONFIG_CONTENT)?;
                let close = self.expect(CONFIG_END)?;
                data = Some((
                    js_trim(&self.raw_at(content)).to_owned(),
                    self.range(open, close),
                ));
            }
            if self.kind() == t::AS {
                self.i += 1;
                let rest = self.expect(REST)?;
                alias = Some(self.raw_at(rest));
            }
        }
        let mut range = self.span(from);
        self.separator()?;
        // The `create` statement's range starts at `create` (upstream shares the object).
        if let Some(outer) = create {
            range.0 = self.start(outer);
        }
        let adds = kw != t::DESTROY || create.is_some();
        let id = if adds {
            self.participant_ast(&name)
        } else {
            self.ids.statement("st")
        };
        if kw == t::DESTROY && create.is_none() {
            self.db.destroy(&name, &id, range);
            return Ok(());
        }
        let mut parts = Parts {
            id: name,
            ast: id,
            range,
            kind: match kw {
                t::PARTICIPANT => Some("participant"),
                t::PARTICIPANT_ACTOR => Some("actor"),
                _ => None,
            },
            description: alias.map(|a| parse_message(&a)),
            ..Parts::default()
        };
        if let Some((text, at)) = data {
            let d = participant_data(&text);
            if let Some(e) = d.error {
                self.db.error(
                    "SEQUENCE_PARTICIPANT_DATA",
                    format!("The participant data is not valid YAML: {e}"),
                    at,
                );
            }
            if let Some(u) = d.unknown_type {
                let kinds = crate::model::PARTICIPANT_KINDS
                    .iter()
                    .map(|k| format!("`{k}`"))
                    .collect::<Vec<_>>()
                    .join(", ");
                self.db.warn(
                    "SEQUENCE_PARTICIPANT_TYPE",
                    format!(
                        "Unknown participant type `{u}`: it is drawn as a participant. Use one of {kinds}."
                    ),
                    at,
                );
            }
            parts.data_type = d.kind;
            parts.data_alias = d.alias;
        }
        if create.is_some() {
            self.db.create(parts);
        } else {
            self.db.declare(parts);
        }
        Ok(())
    }

    // ---- statements -------------------------------------------------------------------------

    /// A message: `A->>B: text`, with `+`, `-` or `()` around the arrow.
    fn signal(&mut self, from: usize) -> Rule {
        self.hint = hint_of(t::ACTOR);
        let (from_name, from_range) = self.actor(ACTOR_OR_LINK)?;
        let mut central = None;
        let mut activation = None;
        let arrow_from = self.i;
        if self.kind() == t::PARENS {
            self.i += 1;
            central = Some("from");
        }
        let arrow_tok = self.expect(ARROW_TOKENS)?;
        let k = self.kind();
        if k == t::PARENS {
            self.i += 1;
            central = Some(if central.is_some() { "both" } else { "to" });
        } else if central.is_none() && (k == t::PLUS || k == t::MINUS) {
            self.i += 1;
            activation = Some(if k == t::PLUS {
                "activate"
            } else {
                "deactivate"
            });
        }
        let arrow_range = self.span(arrow_from);
        let (to_name, to_range) = self.actor(ACTOR_OR_LINK)?;
        let txt = self.expect(TXT)?;
        self.separator()?;
        let range = self.range(from, txt);
        self.reference(&from_name, from_range);
        self.reference(&to_name, to_range);
        let pair = format!("{}>{}", esc_name(&from_name), esc_name(&to_name));
        let n = self.pairs.entry(pair.clone()).or_default();
        *n += 1;
        let ast = if *n == 1 {
            format!("m:{pair}")
        } else {
            format!("m:{pair}#{n}")
        };
        let text = message_text(&self.raw_at(txt));
        let m = MessageStmt {
            ast,
            from: from_name.clone(),
            to: to_name.clone(),
            text: text.text,
            wrap: text.wrap,
            arrow: arrow_kind(self.kind_at(arrow_tok)),
            activation,
            central,
        };
        self.db.message(m, range);
        match activation {
            Some("activate") => self.db.activate(&to_name),
            Some(_) => {
                self.db.deactivate(&from_name, arrow_range);
            }
            None => {}
        }
        Ok(())
    }

    /// `note left of A: …`, `note right of A: …`, `note over A[,B]: …`.
    fn note(&mut self) -> Rule {
        self.hint = hint_of(t::NOTE);
        self.i += 1;
        let w = self.expect(PLACEMENTS)?;
        let where_ = self.kind_at(w);
        let placement = match where_ {
            t::LEFT_OF => "left",
            t::RIGHT_OF => "right",
            _ => "over",
        };
        let mut names = vec![self.actor(ACTOR_OR_LINK)?];
        if where_ == t::OVER && self.kind() == t::COMMA {
            self.i += 1;
            names.push(self.actor(ACTOR_OR_LINK)?);
        }
        let txt = self.expect(TXT)?;
        self.separator()?;
        for (n, r) in &names {
            self.reference(n, *r);
        }
        let ast = self.ids.statement("note");
        let text = message_text(&self.raw_at(txt));
        self.db.statement(Statement::Note(NoteStmt {
            ast,
            placement,
            participants: names.into_iter().map(|(n, _)| n).collect(),
            text: text.text,
            wrap: text.wrap,
        }));
        Ok(())
    }

    /// `links A: …`, `link A: …`, `properties A: …`, `details A: …`.
    fn menu(&mut self, kind: MenuType) -> Rule {
        let kw = self.kind();
        self.hint = hint_of(kw);
        self.i += 1;
        let (name, name_range) = self.actor(ACTOR_OR_LINK)?;
        let txt = self.expect(TXT)?;
        self.separator()?;
        self.reference(&name, name_range);
        self.ids.statement("st");
        let written = message_text(&string(
            &self.src[self.start(txt).min(self.src.len())..self.end(txt).min(self.src.len())],
        ))
        .text;
        match menu_data(kind, &written) {
            None => {
                let (word, example) = match kind {
                    MenuType::Links => ("links", "`{\"label\": \"url\"}`"),
                    MenuType::Link => ("link", "`{\"key\": \"value\"}`"),
                    MenuType::Properties => ("properties", "`{\"key\": \"value\"}`"),
                    MenuType::Details => ("details", "`{\"key\": \"value\"}`"),
                };
                let at = self.range(txt, txt);
                self.db.warn(
                    "SEQUENCE_MENU_DATA",
                    format!(
                        "The `{word}` text is not a JSON object, so it is ignored: write it as {example}."
                    ),
                    at,
                );
            }
            Some(data) => self.db.menu(&name, &data),
        }
        Ok(())
    }

    /// `activate A` / `deactivate A`: no participant is added (as v12).
    fn activation(&mut self, from: usize) -> Rule {
        let kw = self.kind();
        self.hint = hint_of(kw);
        self.i += 1;
        let (name, _) = self.actor(ACTOR_OR_LINK)?;
        self.separator()?;
        let range = self.range(from, self.i - 2);
        let active = kw == t::ACTIVATE;
        let ast = self.ids.statement("st");
        if active {
            self.db.activate(&name);
        }
        if active || self.db.deactivate(&name, range) {
            self.db.statement(Statement::Activation {
                ast,
                participant: name,
                active,
            });
        }
        Ok(())
    }

    /// `autonumber`, `autonumber N`, `autonumber N M`, `autonumber off`.
    fn autonumber(&mut self) -> Rule {
        self.hint = hint_of(t::AUTONUMBER);
        self.i += 1;
        let mut start = None;
        let mut step = None;
        let mut visible = true;
        if self.kind() == t::OFF {
            self.i += 1;
            visible = false;
        } else if self.kind() == t::NUM {
            start = Some(naiad_core::jsnum::parse_number(&self.raw()));
            self.i += 1;
            step = Some(1.0);
            if self.kind() == t::NUM {
                step = Some(naiad_core::jsnum::parse_number(&self.raw()));
                self.i += 1;
            }
        }
        self.separator()?;
        let ast = self.ids.statement("st");
        self.db.statement(Statement::Autonumber {
            ast,
            start,
            step,
            visible,
        });
        Ok(())
    }

    /// `title …`, `title: …`, `accTitle: …`, `accDescr: …`, `accDescr { … }`.
    fn text(&mut self, from: usize) -> Rule {
        let k = self.kind();
        if k == t::TITLE || k == t::LEGACY_TITLE {
            self.i += 1;
            let skip = if k == t::TITLE { 6 } else { 7 };
            let raw: Vec<u16> = self.raw_at(from).encode_utf16().collect();
            self.db.title = Some(string(&raw[skip.min(raw.len())..]));
        } else if k == t::ACC_TITLE {
            self.i += 1;
            self.db.has_acc = true;
            let last = self.expect(ACC_TITLE_VALUE)?;
            self.db.acc_title = js_trim(&self.raw_at(last)).to_owned();
        } else if k == t::ACC_DESCR {
            self.i += 1;
            self.db.has_acc = true;
            let last = self.expect(ACC_DESCR_VALUE)?;
            self.db.acc_descr = collapse_lines(js_trim(&self.raw_at(last)));
        } else {
            self.i += 1;
            self.db.has_acc = true;
            self.db.acc_descr = collapse_lines(js_trim(&self.raw_at(from)));
        }
        self.ids.statement("st");
        Ok(())
    }

    /// One statement of a document (jison `statement`), at token `from`.
    fn statement(&mut self, from: usize) -> Rule {
        let k = self.kind();
        self.hint = None;
        if PARTICIPANT_KEYWORDS.contains(&k) {
            return self.participant_statement(from, None);
        }
        if k == t::CREATE {
            self.hint = hint_of(t::CREATE);
            self.i += 1;
            if !PARTICIPANT_KEYWORDS.contains(&self.kind()) {
                return Err(self.fail(PARTICIPANT_KEYWORDS, None));
            }
            return self.participant_statement(self.i, Some(from));
        }
        if k == t::ACTOR {
            return self.signal(from);
        }
        if k == t::LINK {
            let next = self.kind_at(from + 1);
            if ARROW_TOKENS.contains(&next) || next == t::PARENS {
                return self.signal(from);
            }
        }
        if k == t::NOTE {
            return self.note();
        }
        if let Some(m) = menu_of(k) {
            return self.menu(m);
        }
        if k == t::ACTIVATE || k == t::DEACTIVATE {
            return self.activation(from);
        }
        if k == t::AUTONUMBER {
            return self.autonumber();
        }
        if matches!(
            k,
            t::TITLE | t::LEGACY_TITLE | t::ACC_TITLE | t::ACC_DESCR | t::ACC_DESCR_MULTILINE_VALUE
        ) {
            return self.text(from);
        }
        if fragment_of(k).is_some() || k == t::RECT || k == t::BOX {
            return self.open(from);
        }
        let want = self.doc_kinds.clone();
        Err(self.fail(&want, None))
    }

    // ---- blocks -----------------------------------------------------------------------------

    /// A block keyword and its text: `loop …`, `rect …`, `box …`, … Opens a frame.
    fn open(&mut self, from: usize) -> Rule {
        let k = self.kind();
        self.i += 1;
        let rest = self.expect(REST)?;
        let text = self.raw_at(rest);
        let opener = self.range(from, rest);
        let word = self.raw_at(from);
        let fragment = fragment_of(k);
        if let Some(f) = fragment {
            let n = self.fragment_count.entry(f).or_default();
            *n += 1;
            let ast = format!("f:{f}#{n}");
            self.db.open_fragment(ast, f, parse_message(&text));
        } else if k == t::RECT {
            let color = parse_message(&text).text;
            let ast = self.ids.statement("st");
            self.db.open_rect(ast, color);
        } else {
            let data = parse_box_data(&text);
            let ast = self.ids.statement("box");
            self.db.open_box(ast, &data);
        }
        self.frames.push(Frame {
            keyword: k,
            word,
            opener,
            fragment,
        });
        // `===`: a fractional cap never matches.
        if self.frames.len() as f64 == self.max_depth + 1.0 {
            let message = format!(
                "Blocks are nested {} deep here, over the limit of {}. The limit is set by the page or app that renders the diagram.",
                self.frames.len(),
                naiad_core::jsnum::to_string(self.max_depth)
            );
            self.db.error("DEPTH_LIMIT", message, opener);
        }
        Ok(())
    }

    /// `else …`, `and …` or `option …` inside its fragment.
    fn section(&mut self, from: usize) -> Rule {
        let k = self.kind();
        let frame = self.frames.last();
        let ok = frame
            .and_then(|f| f.fragment)
            .and_then(section_of)
            .is_some_and(|s| s == k);
        if !ok {
            let tail = frame
                .map(|f| format!(", and the innermost open block here is `{}`", f.word))
                .unwrap_or_default();
            let message = format!(
                "Unexpected `{}`: it divides {} blocks only{tail}.",
                section_name(k),
                section_owner(k)
            );
            let at = self.range(from, from);
            self.db.error("UNEXPECTED_SECTION", message, at);
            return Err(Stop);
        }
        self.i += 1;
        let rest = self.expect(REST)?;
        let label = parse_message(&self.raw_at(rest));
        let ast = self.ids.statement("st");
        self.db.section(ast, label);
        Ok(())
    }

    /// `end`: closes the innermost block.
    fn close(&mut self, from: usize) -> Rule {
        if self.dangling_end == Some(self.frames.len()) {
            self.dangling_end = None;
            self.i += 1;
            return Ok(());
        }
        let Some(frame) = self.frames.pop() else {
            let at = self.range(from, from);
            self.db.error(
                "UNEXPECTED_END",
                "Unexpected `end`: there is no open block (`loop`, `alt`, `box`, …) to close here."
                    .into(),
                at,
            );
            self.i += 1;
            return Err(Stop);
        };
        self.i += 1;
        if frame.keyword == t::BOX {
            self.db.close_box();
        } else {
            self.db.close();
        }
        Ok(())
    }

    /// The `box … end` body: participant statements and line breaks only.
    fn box_line(&mut self, from: usize) -> Rule {
        if PARTICIPANT_KEYWORDS.contains(&self.kind()) {
            return self.participant_statement(from, None);
        }
        let Some(frame) = self.frames.pop() else {
            return Ok(());
        };
        let line = self.line_of(frame.opener.0);
        self.db.error(
            "UNCLOSED_BLOCK",
            format!(
                "Unclosed `box`: the `box` at line {line} holds participant lines only, and this line comes before its `end`. Add `end` after its participants."
            ),
            frame.opener,
        );
        self.db.close_box();
        self.dangling_end = Some(self.frames.len());
        Ok(())
    }

    /// `sequenceDiagram`, after optional line breaks.
    fn header(&mut self) {
        while NEWLINE.has(self.kind()) {
            self.i += 1;
        }
        if self.kind() != t::SD {
            let _ = self.fail(
                HEADER,
                Some("a sequence diagram starts with `sequenceDiagram`"),
            );
            self.recover();
            return;
        }
        self.i += 1;
        self.ids.statement("header");
    }

    /// The statements up to the end of the text, through every block.
    fn document(&mut self) {
        loop {
            let in_box = self.frames.last().is_some_and(|f| f.keyword == t::BOX);
            let k = self.kind();
            if k == kind::EOF {
                break;
            }
            let from = self.i;
            let r = if NEWLINE.has(k) || (k == t::INVALID && !in_box) {
                self.i += 1;
                Ok(())
            } else if k == t::END {
                self.close(from)
            } else if in_box {
                self.box_line(from)
            } else if k == t::ELSE || k == t::AND || k == t::OPTION {
                self.section(from)
            } else {
                self.statement(from)
            };
            if r.is_err() {
                self.recover();
            }
        }
        while let Some(frame) = self.frames.pop() {
            let line = self.line_of(frame.opener.0);
            let word = &frame.word;
            self.db.error(
                "UNCLOSED_BLOCK",
                format!(
                    "Unclosed `{word}`: the `{word}` at line {line} has no `end`. Add `end` to close it."
                ),
                frame.opener,
            );
            if frame.keyword == t::BOX {
                self.db.close_box();
            } else {
                self.db.close();
            }
        }
    }
}

/// `text.replace(/\n\s+/g, '\n')`.
fn collapse_lines(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut cs = text.chars().peekable();
    while let Some(c) = cs.next() {
        out.push(c);
        if c == '\n'
            && cs
                .peek()
                .is_some_and(|&d| naiad_core::preprocess::is_space(d))
        {
            while cs
                .peek()
                .is_some_and(|&d| naiad_core::preprocess::is_space(d))
            {
                cs.next();
            }
        }
    }
    out
}
