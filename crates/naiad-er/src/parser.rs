// Ported from @mermaid-js/diagram-er 13.0.0-beta.5, `src/parser/parser.ts` and
// `src/parser/detect.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! ER parser: recursive descent over the lexer's tokens, producing an [`ErModel`] and
//! diagnostics. The grammar is v12's `erDiagram.jison`, ported rule for rule, so it accepts and
//! rejects what jison does. Statements need no separator (`A B` is two entities). Unlike jison
//! it does not stop at the first error: it reports it, skips to the next line (or past the `}`
//! of an attribute block it is in) and carries on.
//!
//! Not ported: the typed AST, symbols, statement spans and the completion probe that upstream's
//! language services use. The AST ids the model carries are handed out as upstream does.

use std::collections::HashMap;

use naiad_core::parser_kit::{AstIds, KindSet, LineIndex, Utf16, kind, node_id};
use naiad_core::preprocess::{Preprocessed, diagram_start, is_space, js_trim, preprocess};
use naiad_core::{Diagnostic, Severity};

use crate::lexer::{Lexed, lex};
use crate::model::{
    Attribute, End, ErBuilder, ErModel, ItemEntry, Marks, Relationship, attribute_id,
    is_markdown_string,
};
use crate::tokens as t;

/// Whether `src` is an ER diagram, as v12's detector saw it (`/^\s*erDiagram/`).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("erDiagram")
}

/// Parse options: the limits.
#[derive(Debug, Clone, PartialEq)]
pub struct ParseOptions {
    /// The most entities (`NODE_LIMIT`).
    pub max_nodes: f64,
    /// The most relationships (`EDGE_LIMIT`).
    pub max_edges: f64,
    /// The deepest subgraph nesting (`DEPTH_LIMIT`).
    pub max_depth: f64,
}

impl Default for ParseOptions {
    fn default() -> Self {
        Self {
            max_nodes: 10_000.0,
            max_edges: 5_000.0,
            max_depth: 100.0,
        }
    }
}

impl ParseOptions {
    /// The options for a render's resource limits: upstream's plugin hands the parser the
    /// integrator's `maxEdges`, `maxNodes` and `maxDepth` (see [`naiad_core::limits`]).
    pub fn with_limits(limits: &naiad_core::limits::Limits) -> Self {
        Self {
            max_edges: limits.max_edges,
            max_nodes: limits.max_nodes,
            max_depth: limits.max_depth,
        }
    }
}

/// Parses an ER diagram. Never fails: problems are error diagnostics. Without `pre`, the source
/// is preprocessed here and the preprocessor's diagnostics come first.
pub fn parse(
    src: &str,
    pre: Option<&Preprocessed>,
    options: &ParseOptions,
) -> (ErModel, Vec<Diagnostic>) {
    let owned;
    let mut diagnostics = Vec::new();
    let mut pre_errors = false;
    let pre = match pre {
        Some(p) => p,
        None => {
            owned = preprocess(src);
            diagnostics.extend(owned.diagnostics.iter().cloned());
            pre_errors = owned
                .diagnostics
                .iter()
                .any(|d| d.severity == Severity::Error);
            &owned
        }
    };
    let utf = Utf16::new(src);
    let mut p = ErParser::new(&utf, pre, options);
    p.has_errors = pre_errors;
    p.statement(ErParser::header);
    p.document();
    p.drain();
    let db = std::mem::take(&mut p.db);
    let mut model = db.build();
    model.title = pre
        .front_matter
        .as_ref()
        .and_then(|f| f.title.clone())
        .filter(|t| !t.is_empty());
    diagnostics.extend(p.diags.into_iter().map(|d| Diagnostic {
        code: d.code.into(),
        message: d.message,
        severity: Severity::Error,
        range: utf.range(d.range.0, d.range.1),
    }));
    (model, diagnostics)
}

struct Diag {
    code: &'static str,
    message: String,
    range: (usize, usize),
}

/// Recorded after a diagnostic; caught at statement level.
struct Stop;

type Rule<T = ()> = Result<T, Stop>;

// ---- tables ------------------------------------------------------------------------------

const ENTITY_NAME: &[u16] = &[
    t::ENTITY_NAME,
    t::UNICODE_TEXT,
    t::NUM,
    t::DECIMAL_NUM,
    t::ENTITY_ONE,
];
const CARDINALITY: &[u16] = &[
    t::ZERO_OR_ONE,
    t::ZERO_OR_MORE,
    t::ONE_OR_MORE,
    t::ONLY_ONE,
    t::MD_PARENT,
];
const REL_TYPE: &[u16] = &[t::IDENTIFYING, t::NON_IDENTIFYING];
const ROLE: &[u16] = &[t::WORD, t::ENTITY_NAME, t::UNICODE_TEXT];
const ID: &[u16] = &[t::UNICODE_TEXT, t::STYLE_TEXT];
const STYLE_PART: &[u16] = &[t::STYLE_TEXT, t::NUM, t::COLON, t::BRKT];
const SEPARATOR: &[u16] = &[t::SEMI, kind::NEWLINE, t::END_OF_INPUT];
const DIRECTIONS: &[u16] = &[
    t::DIRECTION_TB,
    t::DIRECTION_BT,
    t::DIRECTION_RL,
    t::DIRECTION_LR,
];
const STATEMENT: &[u16] = &[
    t::ENTITY_NAME,
    t::UNICODE_TEXT,
    t::NUM,
    t::DECIMAL_NUM,
    t::ENTITY_ONE,
    t::ACC_TITLE,
    t::ACC_DESCR,
    t::ACC_DESCR_MULTILINE_VALUE,
    t::DIRECTION_TB,
    t::DIRECTION_BT,
    t::DIRECTION_RL,
    t::DIRECTION_LR,
    t::CLASS_DEF,
    t::CLASS,
    t::STYLE,
    t::SUBGRAPH,
];
const AFTER_ALIAS: &[u16] = &[t::STYLE_SEPARATOR, t::BLOCK_START];
const ATTRIBUTE_START: &[u16] = &[t::ATTRIBUTE_WORD, t::BLOCK_STOP];
const COLON_OR_CLASSES: &[u16] = &[t::COLON, t::STYLE_SEPARATOR];

const BOUNDARY: KindSet = KindSet::of(&[kind::EOF, kind::NEWLINE, t::END_OF_INPUT, t::END]);
const BLOCK_END: KindSet = KindSet::of(&[kind::EOF, t::BLOCK_STOP]);
const TRIVIA: KindSet = KindSet::of(&[kind::COMMENT, kind::DIRECTIVE, kind::SPACE]);

fn cardinality_of(k: u16) -> &'static str {
    match k {
        t::ZERO_OR_ONE => "zeroOrOne",
        t::ZERO_OR_MORE => "zeroOrMore",
        t::ONE_OR_MORE => "oneOrMore",
        t::ONLY_ONE => "onlyOne",
        _ => "mdParent",
    }
}

fn direction_of(k: u16) -> &'static str {
    match k {
        t::DIRECTION_TB => "TB",
        t::DIRECTION_BT => "BT",
        t::DIRECTION_RL => "RL",
        _ => "LR",
    }
}

/// Human names for what the parser expects.
fn expected(kinds: &[u16]) -> String {
    const GROUPS: &[(&str, &[u16])] = &[
        ("an entity name", ENTITY_NAME),
        ("a cardinality such as `||` or `o{`", CARDINALITY),
        ("a line such as `--` or `..`", REL_TYPE),
        ("`:` and a label", &[t::COLON]),
        ("a label", &[t::WORD]),
        ("`:::` and a class name", &[t::STYLE_SEPARATOR]),
        ("a name", &[t::STYLE_TEXT]),
        ("`{` and attributes", &[t::BLOCK_START]),
        ("`}`", &[t::BLOCK_STOP]),
        ("an attribute type or name", &[t::ATTRIBUTE_WORD]),
        ("a key such as `PK`", &[t::ATTRIBUTE_KEY]),
        ("an attribute comment `\"…\"`", &[t::ATTRIBUTE_COMMENT]),
        ("`[` and an alias", &[t::SQS]),
        ("`]`", &[t::SQE]),
        ("a style such as `fill:#f9f`", &[t::NUM, t::COLON, t::BRKT]),
        ("`,`", &[t::COMMA]),
        ("a line break or `;`", &[kind::NEWLINE, t::SEMI]),
        (
            "a statement such as `style`, `classDef`, `class` or `subgraph`",
            &[
                t::ACC_TITLE,
                t::ACC_DESCR,
                t::ACC_DESCR_MULTILINE_VALUE,
                t::DIRECTION_TB,
                t::DIRECTION_BT,
                t::DIRECTION_RL,
                t::DIRECTION_LR,
                t::CLASS_DEF,
                t::CLASS,
                t::STYLE,
                t::SUBGRAPH,
            ],
        ),
        ("the accessible title", &[t::ACC_TITLE_VALUE]),
        ("the accessible description", &[t::ACC_DESCR_VALUE]),
        ("`erDiagram`", &[t::ER_DIAGRAM]),
        ("`end`", &[t::END]),
        ("the end of the text", &[kind::EOF, t::END_OF_INPUT]),
    ];
    let mut hit: Vec<usize> = Vec::new();
    for &k in kinds {
        // The first group that lists the kind names it.
        if let Some(g) = GROUPS.iter().position(|(_, ks)| ks.contains(&k))
            && !hit.contains(&g)
        {
            hit.push(g);
        }
    }
    hit.sort_unstable();
    let names: Vec<&str> = hit.into_iter().take(5).map(|g| GROUPS[g].0).collect();
    match names.as_slice() {
        [] => "something else".into(),
        [one] => (*one).into(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

fn hint_of(k: u16) -> Option<&'static str> {
    Some(match k {
        t::STYLE => "write it as `style <entity> <styles>`, e.g. `style CUSTOMER fill:#f9f`",
        t::CLASS_DEF => "write it as `classDef <name> <styles>`, e.g. `classDef hot fill:#f96`",
        t::CLASS => "write it as `class <entities> <class name>`, e.g. `class A,B hot`",
        t::SUBGRAPH => {
            "write it as `subgraph <id>` or `subgraph <id> [title]`, then statements and `end`"
        }
        _ => return None,
    })
}

const RELATIONSHIP_HINT: &str =
    "write a relationship as `A ||--o{ B : label`, with a cardinality at each end and a label";
const ATTRIBUTE_HINT: &str =
    "write each attribute as `type name`, e.g. `string name PK \"comment\"`";
const ALIAS_HINT: &str = "write an alias as `A[Alias]`, e.g. `CUSTOMER[Customer]`";

/// A token's text and range.
struct Taken {
    name: String,
    range: (usize, usize),
    /// An entity name written as a markdown string (#1368).
    markdown: bool,
}

/// An open subgraph.
struct Frame {
    /// The id once its header was read.
    name: Option<String>,
    title: String,
    title_markdown: bool,
    id: String,
    name_range: (usize, usize),
    /// Where the `subgraph` keyword starts.
    start: usize,
    items: Vec<ItemEntry>,
}

// What upstream's `take` and `fail` name in place of the kinds' own names.
const NAME: &str = "a name";
const KEY_COMMA: &str = "`,` between keys, e.g. `PK, FK`";
const LABEL: &str = "a label such as `places` or `\"places order\"`";
const STYLE_NAMES: &str = "a style such as `fill:#f9f`";

struct ErParser<'a> {
    src: &'a [u16],
    lines: Option<LineIndex>,
    lx: Lexed,
    pos: usize,
    db: ErBuilder,
    ids: AstIds,
    diags: Vec<Diag>,
    has_errors: bool,
    max_depth: f64,
    frames: Vec<Frame>,
    /// The `{` of the attribute block being read.
    block: Option<(usize, usize)>,
    hint: Option<&'static str>,
    attribute_counts: HashMap<String, HashMap<String, usize>>,
    trimmed: Option<usize>,
}

impl<'a> ErParser<'a> {
    fn new(utf: &'a Utf16, pre: &Preprocessed, options: &ParseOptions) -> Self {
        let src = &utf.units[..];
        let directives: Vec<(usize, usize)> = pre
            .directives
            .iter()
            .map(|d| (utf.unit(d.range.start), utf.unit(d.range.end)))
            .collect();
        let lx = lex(src, utf.unit(pre.body_start), &directives);
        let mut p = Self {
            src,
            lx,
            pos: 0,
            db: ErBuilder::new(options.max_nodes, options.max_edges),
            ids: AstIds::default(),
            diags: Vec::new(),
            has_errors: false,
            max_depth: options.max_depth,
            lines: None,
            frames: Vec::new(),
            block: None,
            hint: None,
            attribute_counts: HashMap::new(),
            trimmed: None,
        };
        p.pos = p.skip(0);
        p
    }

    /// Moves the builder's limit errors into the diagnostics, in order.
    fn drain(&mut self) {
        for (code, message, range) in std::mem::take(&mut self.db.limits) {
            self.has_errors = true;
            self.diags.push(Diag {
                code,
                message,
                range,
            });
        }
    }

    fn error(&mut self, code: &'static str, message: String, range: (usize, usize)) {
        self.drain();
        self.has_errors = true;
        self.diags.push(Diag {
            code,
            message,
            range,
        });
    }

    // ---- tokens -------------------------------------------------------------------------

    fn skip(&self, mut i: usize) -> usize {
        let last = self.lx.len() - 1;
        while i < last && TRIVIA.has(self.lx.kind[i]) {
            i += 1;
        }
        i.min(last)
    }

    fn next(&mut self) {
        self.pos = self.skip(self.pos + 1);
    }

    fn kind(&self) -> u16 {
        self.lx.kind[self.pos]
    }

    fn at(&self, k: u16) -> bool {
        self.kind() == k
    }

    fn in_(&self, kinds: &[u16]) -> bool {
        kinds.contains(&self.kind())
    }

    fn start(&self) -> usize {
        self.lx.start[self.pos]
    }

    fn end(&self) -> usize {
        self.lx.end[self.pos]
    }

    /// The end of the token before the current one in the stream (trivia included).
    fn prev_end(&self, fallback: usize) -> usize {
        if self.pos == 0 {
            fallback
        } else {
            self.lx.end[self.pos - 1]
        }
    }

    fn text(&self) -> String {
        self.lx.text(self.pos)
    }

    fn blank(&self, i: usize) -> bool {
        self.src
            .get(i)
            .is_some_and(|&c| char::from_u32(u32::from(c)).is_some_and(is_space))
    }

    /// The current token's range, without trailing blanks.
    fn range(&self) -> (usize, usize) {
        let start = self.start();
        let mut end = self.end();
        while end > start && self.blank(end - 1) {
            end -= 1;
        }
        (start, end)
    }

    fn take(&mut self, kinds: &[u16]) -> Rule<Taken> {
        self.take_as(kinds, None)
    }

    /// [`take`](Self::take), naming what is expected as `names` in an error.
    fn take_as(&mut self, kinds: &[u16], names: Option<&str>) -> Rule<Taken> {
        if !self.in_(kinds) {
            return self.fail_as(kinds, names);
        }
        let out = Taken {
            name: self.text(),
            range: self.range(),
            markdown: false,
        };
        self.next();
        Ok(out)
    }

    /// Consumes a `.` token jison returned as the character itself.
    fn char(&mut self, ch: &str) -> bool {
        if self.kind() != t::CHAR || self.text() != ch {
            return false;
        }
        self.next();
        true
    }

    fn text_end(&mut self) -> usize {
        if let Some(t) = self.trimmed {
            return t;
        }
        let mut e = self.src.len();
        while e > 0 && self.blank(e - 1) {
            e -= 1;
        }
        self.trimmed = Some(e);
        e
    }

    fn slice(&self, a: usize, b: usize) -> String {
        String::from_utf16_lossy(&self.src[a.min(self.src.len())..b.min(self.src.len())])
    }

    fn found(&self) -> String {
        let k = self.kind();
        if k == kind::EOF || k == t::END_OF_INPUT {
            return "the end of the text".into();
        }
        if k == kind::NEWLINE {
            return "a line break".into();
        }
        let r = self.range();
        let s = self.slice(r.0, r.1);
        let mut t = js_trim(&s).to_owned();
        if t.is_empty() {
            t = js_trim(&self.text()).to_owned();
        }
        // Upstream counts and cuts UTF-16 units.
        let units: Vec<u16> = t.encode_utf16().collect();
        if units.len() > 24 {
            format!("`{}…`", String::from_utf16_lossy(&units[..24]))
        } else {
            format!("`{t}`")
        }
    }

    // ---- errors and recovery ------------------------------------------------------------

    fn line_of(&mut self, at: usize) -> usize {
        let src = self.src;
        self.lines
            .get_or_insert_with(|| LineIndex::new(src))
            .line(at)
            + 1
    }

    fn fail<T>(&mut self, want: &[u16]) -> Rule<T> {
        self.fail_as(want, None)
    }

    /// Reports what was found where one of `want` (named `names`, or by their kinds) was
    /// expected, then stops the statement.
    fn fail_as<T>(&mut self, want: &[u16], names: Option<&str>) -> Rule<T> {
        let at = self.range();
        let k = self.kind();
        if let Some(block) = self.block
            && (k == kind::EOF || k == t::END_OF_INPUT)
        {
            let line = self.line_of(block.0);
            self.error(
                "UNCLOSED_BLOCK",
                format!(
                    "Unclosed attribute block: the `{{` at line {line} has no closing `}}`. Add `}}` after the last attribute."
                ),
                block,
            );
            return Err(Stop);
        }
        if k == kind::ERROR {
            let why = self.hint.map(|h| format!("; {h}")).unwrap_or_default();
            let ch = self.text();
            self.error(
                "UNEXPECTED_CHARACTER",
                format!("Unexpected character `{ch}`{why}."),
                at,
            );
            return Err(Stop);
        }
        let why = self.hint.map(str::to_owned).or_else(|| self.explain());
        let wanted = names.map_or_else(|| expected(want), str::to_owned);
        let mut message = format!("Expected {wanted}, got {}.", self.found());
        if let Some(why) = why {
            message.pop();
            message.push_str(&format!("; {why}."));
        }
        self.error("UNEXPECTED", message, at);
        Err(Stop)
    }

    fn explain(&self) -> Option<String> {
        let k = self.kind();
        let text = self.text();
        let word = js_trim(&text);
        if (CARDINALITY.contains(&k) || REL_TYPE.contains(&k))
            && text.starts_with(|c: char| c.is_ascii_alphabetic())
        {
            return Some(format!(
                "`{word}` is a cardinality or line word: quote it to use it as text, e.g. `\"{word}\"`"
            ));
        }
        if k == t::END || k == t::ER_DIAGRAM || k == t::SUBGRAPH {
            return Some(format!(
                "`{word}` is a keyword: quote it to use it as a name, e.g. `\"{word}\"`"
            ));
        }
        None
    }

    fn sync_to(&mut self, set: KindSet) {
        while self.kind() != kind::EOF && !set.has(self.kind()) {
            self.next();
        }
    }

    fn recover(&mut self) {
        if self.block.is_some() {
            self.sync_to(BLOCK_END);
            if self.at(t::BLOCK_STOP) {
                self.next();
            }
            self.block = None;
            return;
        }
        self.sync_to(BOUNDARY);
    }

    fn statement(&mut self, rule: fn(&mut Self) -> Rule) {
        self.hint = None;
        if rule(self).is_err() {
            self.recover();
        }
        self.hint = None;
        self.block = None;
    }

    // ---- document -----------------------------------------------------------------------

    fn header(&mut self) -> Rule {
        self.take(&[t::ER_DIAGRAM])?;
        Ok(())
    }

    fn document(&mut self) {
        let mut ended = false;
        loop {
            let k = self.kind();
            if k == kind::EOF {
                break;
            }
            if k == kind::NEWLINE {
                self.next();
                continue;
            }
            if k == t::END_OF_INPUT {
                ended = true;
                self.next();
                continue;
            }
            if k == t::END {
                if self.frames.is_empty() {
                    let r = self.range();
                    self.error(
                        "UNEXPECTED_END",
                        "`end` without a `subgraph`: remove it, or open a subgraph before it with `subgraph <id>`.".into(),
                        r,
                    );
                } else {
                    self.close_subgraph();
                }
                self.next();
                continue;
            }
            self.statement(Self::stmt);
        }
        while let Some(f) = self.frames.pop() {
            if f.name.is_some() {
                let line = self.line_of(f.start);
                self.error(
                    "UNCLOSED_SUBGRAPH",
                    format!(
                        "Unclosed subgraph: the subgraph opened at line {line} has no `end`. Add `end` after its last statement."
                    ),
                    f.name_range,
                );
            }
        }
        self.drain();
        if !ended && !self.has_errors {
            let n = self.src.len();
            self.error("UNEXPECTED", "Unexpected end of the text.".into(), (n, n));
        }
    }

    fn push_item(&mut self, item: ItemEntry) {
        if let Some(f) = self.frames.last_mut() {
            f.items.push(item);
        }
    }

    fn stmt(&mut self) -> Rule {
        let k = self.kind();
        if self.in_(ENTITY_NAME) {
            return self.entity_statement();
        }
        if k == t::ACC_TITLE || k == t::ACC_DESCR {
            return self.accessible(k);
        }
        if k == t::ACC_DESCR_MULTILINE_VALUE {
            // jison reads an empty value once more where the text ends inside `accDescr {`.
            if self.start() == self.end() && self.start() == self.src.len() {
                self.next();
                return Ok(());
            }
            let v = self.take(&[k])?;
            let unclosed =
                self.src.get(v.range.1) != Some(&u16::from(b'}')) && v.range.1 >= self.text_end();
            if unclosed {
                let r = self.multiline_range(v.range);
                let line = self.line_of(r.0);
                self.error(
                    "UNCLOSED_DESCRIPTION",
                    format!(
                        "Unclosed description: the `accDescr {{` at line {line} has no closing `}}`. Add `}}` after the description."
                    ),
                    (r.0, r.1.min(r.0 + 10)),
                );
                return Err(Stop);
            }
            let value = js_trim(&v.name).to_owned();
            self.db.set_acc_descr(&value);
            self.db.has_acc = true;
            self.push_item(ItemEntry::Name(value));
            return Ok(());
        }
        if self.in_(DIRECTIONS) {
            self.take(DIRECTIONS)?;
            let dir = direction_of(k);
            if self.frames.is_empty() {
                self.db.set_direction(dir);
            } else {
                self.push_item(ItemEntry::Dir(dir));
            }
            return Ok(());
        }
        if k == t::STYLE || k == t::CLASS_DEF {
            return self.style_statement(k);
        }
        if k == t::CLASS {
            return self.class_statement();
        }
        if k == t::SUBGRAPH {
            return self.open_subgraph();
        }
        self.fail(STATEMENT)
    }

    /// `accDescr { … }` around its value.
    fn multiline_range(&self, value: (usize, usize)) -> (usize, usize) {
        let src = self.src;
        let mut b = value.0;
        while b > 0 && self.blank(b - 1) {
            b -= 1;
        }
        if b > 0 && src[b - 1] == u16::from(b'{') {
            b -= 1;
            while b > 0 && self.blank(b - 1) {
                b -= 1;
            }
            if b >= 8 && self.slice(b - 8, b).to_lowercase() == "accdescr" {
                b -= 8;
            } else {
                b = value.0;
            }
        } else {
            b = value.0;
        }
        let mut e = self.prev_end(value.1);
        if src.get(e) == Some(&u16::from(b'}')) {
            e += 1;
        }
        (b, e)
    }

    fn accessible(&mut self, k: u16) -> Rule {
        self.take(&[k])?;
        let value_kind = if k == t::ACC_TITLE {
            t::ACC_TITLE_VALUE
        } else {
            t::ACC_DESCR_VALUE
        };
        let value = self.take(&[value_kind])?;
        let v = js_trim(&value.name).to_owned();
        self.db.has_acc = true;
        if k == t::ACC_TITLE {
            self.db.set_acc_title(&v);
        } else {
            self.db.set_acc_descr(&v);
        }
        self.push_item(ItemEntry::Name(v));
        Ok(())
    }

    // ---- entities and relationships -----------------------------------------------------

    fn entity_name(&mut self) -> Rule<Taken> {
        let k = self.kind();
        let mut n = self.take(ENTITY_NAME)?;
        if k == t::ENTITY_NAME {
            n.markdown = is_markdown_string(&n.name);
            n.name = n.name.replace('"', "");
        }
        Ok(n)
    }

    fn mention(&mut self, n: &Taken) {
        self.ids.node(&n.name);
    }

    fn class_list(&mut self) -> Rule<Vec<String>> {
        self.take(&[t::STYLE_SEPARATOR])?;
        self.id_list()
    }

    fn id_list(&mut self) -> Rule<Vec<String>> {
        let mut out = vec![self.take_as(ID, Some(NAME))?.name];
        while self.at(t::COMMA) {
            self.next();
            out.push(self.take_as(ID, Some(NAME))?.name);
        }
        Ok(out)
    }

    fn entity_statement(&mut self) -> Rule {
        let a = self.entity_name()?;
        self.mention(&a);
        if self.at(t::SQS) {
            self.next();
            self.hint = Some(ALIAS_HINT);
            let alias = self.entity_name()?;
            self.take(&[t::SQE])?;
            let classes = if self.at(t::STYLE_SEPARATOR) {
                Some(self.class_list()?)
            } else {
                None
            };
            let attributes = if self.in_(AFTER_ALIAS) && self.at(t::BLOCK_START) {
                Some(self.attributes(&a.name)?)
            } else {
                None
            };
            let marks = Marks {
                name: a.markdown,
                alias: alias.markdown,
            };
            self.end_entity(&a, &alias.name, attributes, classes, marks);
            return Ok(());
        }
        let classes_a = if self.at(t::STYLE_SEPARATOR) {
            Some(self.class_list()?)
        } else {
            None
        };
        if CARDINALITY.contains(&self.kind()) {
            return self.relationship(a, classes_a);
        }
        let attributes = if self.at(t::BLOCK_START) {
            Some(self.attributes(&a.name)?)
        } else {
            None
        };
        let marks = Marks {
            name: a.markdown,
            alias: false,
        };
        self.end_entity(&a, "", attributes, classes_a, marks);
        Ok(())
    }

    fn end_entity(
        &mut self,
        node: &Taken,
        alias: &str,
        attributes: Option<Vec<Attribute>>,
        classes: Option<Vec<String>>,
        marks: Marks,
    ) {
        self.db
            .add_entity(&node.name, &node_id(&node.name), node.range, alias, marks);
        if let Some(attributes) = attributes {
            self.db.add_attributes(&node.name, attributes);
        }
        if let Some(classes) = classes {
            self.db
                .set_class(std::slice::from_ref(&node.name), &classes);
        }
        self.push_item(ItemEntry::Name(node.name.clone()));
    }

    fn cardinality(&mut self) -> Rule<&'static str> {
        let k = self.kind();
        self.take(CARDINALITY)?;
        Ok(cardinality_of(k))
    }

    fn relationship(&mut self, a: Taken, classes_a: Option<Vec<String>>) -> Rule {
        self.hint = Some(RELATIONSHIP_HINT);
        let card_a = self.cardinality()?;
        let identifying = self.at(t::IDENTIFYING);
        self.take(REL_TYPE)?;
        let card_b = self.cardinality()?;
        let b = self.entity_name()?;
        self.mention(&b);
        let classes_b = if self.in_(COLON_OR_CLASSES) && self.at(t::STYLE_SEPARATOR) {
            Some(self.class_list()?)
        } else {
            None
        };
        self.take(&[t::COLON])?;
        let role_kind = self.kind();
        let role = self.take_as(ROLE, Some(LABEL))?;
        let label_markdown = is_markdown_string(&role.name);
        let label = if role_kind == t::UNICODE_TEXT {
            role.name.clone()
        } else {
            role.name.replace('"', "")
        };
        let range = (a.range.0, a.range.0.max(role.range.1));
        let marks = |name| Marks { name, alias: false };
        self.db
            .add_entity(&a.name, &node_id(&a.name), a.range, "", marks(a.markdown));
        self.db
            .add_entity(&b.name, &node_id(&b.name), b.range, "", marks(b.markdown));
        let id = self.ids.edge(&a.name, &b.name);
        let rel = Relationship {
            id,
            from: End {
                name: a.name.clone(),
                subgraph: self.db.is_subgraph(&a.name),
                cardinality: card_a.into(),
            },
            to: End {
                name: b.name.clone(),
                subgraph: self.db.is_subgraph(&b.name),
                cardinality: card_b.into(),
            },
            identifying,
            label,
            label_markdown,
        };
        self.db.add_relationship(rel, range);
        if let Some(c) = classes_a {
            self.db.set_class(std::slice::from_ref(&a.name), &c);
        }
        if let Some(c) = classes_b {
            self.db.set_class(std::slice::from_ref(&b.name), &c);
        }
        self.push_item(ItemEntry::Name(a.name));
        self.push_item(ItemEntry::Name(b.name));
        Ok(())
    }

    /// `{ … }`: the attributes in source order.
    fn attributes(&mut self, entity: &str) -> Rule<Vec<Attribute>> {
        let open = self.take(&[t::BLOCK_START])?;
        self.block = Some(open.range);
        self.hint = Some(ATTRIBUTE_HINT);
        let mut out = Vec::new();
        while !self.at(t::BLOCK_STOP) {
            if !self.in_(ATTRIBUTE_START) {
                return self.fail(ATTRIBUTE_START);
            }
            let mut ty = self.take(&[t::ATTRIBUTE_WORD])?.name;
            if self.char("?") {
                ty.push('?');
            }
            let name = self.take(&[t::ATTRIBUTE_WORD])?;
            let mut keys = Vec::new();
            if self.at(t::ATTRIBUTE_KEY) {
                keys.push(self.take(&[t::ATTRIBUTE_KEY])?.name);
                while self.char(",") {
                    keys.push(self.take(&[t::ATTRIBUTE_KEY])?.name);
                }
            }
            if !keys.is_empty() && self.at(t::ATTRIBUTE_KEY) {
                return self.fail_as(&[t::CHAR], Some(KEY_COMMA));
            }
            let mut comment = String::new();
            let mut comment_markdown = false;
            if self.at(t::ATTRIBUTE_COMMENT) {
                let cm = self.take(&[t::ATTRIBUTE_COMMENT])?;
                comment_markdown = is_markdown_string(&cm.name);
                comment = cm.name.replace('"', "");
            }
            let seen = self.attribute_counts.entry(entity.to_owned()).or_default();
            let n = seen.entry(name.name.clone()).or_default();
            *n += 1;
            out.push(Attribute {
                id: attribute_id(entity, &name.name, *n),
                ty,
                name: name.name,
                keys,
                comment,
                comment_markdown,
            });
        }
        self.take(&[t::BLOCK_STOP])?;
        self.block = None;
        Ok(out)
    }

    // ---- style, classDef, class ---------------------------------------------------------

    fn style(&mut self) -> Rule<String> {
        let mut s = self.take_as(STYLE_PART, Some(STYLE_NAMES))?.name;
        while self.in_(STYLE_PART) {
            s.push_str(&self.take(STYLE_PART)?.name);
        }
        Ok(s)
    }

    fn style_statement(&mut self, k: u16) -> Rule {
        self.hint = hint_of(k);
        let start = self.start();
        self.take(&[k])?;
        let ids = self.id_list()?;
        let mut styles = vec![self.style()?];
        while self.at(t::COMMA) {
            self.next();
            styles.push(self.style()?);
        }
        self.take(SEPARATOR)?;
        self.db.has_style = true;
        if k == t::STYLE {
            self.db.add_css_styles(&ids, &styles);
        } else {
            self.db.add_class(&ids, &styles);
        }
        let w = self.word(start);
        self.push_item(ItemEntry::Name(w));
        Ok(())
    }

    /// The keyword at `start` as written.
    fn word(&self, start: usize) -> String {
        let mut e = start;
        while e < self.src.len() && u8::try_from(self.src[e]).is_ok_and(|c| c.is_ascii_alphabetic())
        {
            e += 1;
        }
        self.slice(start, e)
    }

    fn class_statement(&mut self) -> Rule {
        self.hint = hint_of(t::CLASS);
        let start = self.start();
        self.take(&[t::CLASS])?;
        let ids = self.id_list()?;
        let classes = self.id_list()?;
        self.db.has_style = true;
        self.db.set_class(&ids, &classes);
        let w = self.word(start);
        self.push_item(ItemEntry::Name(w));
        Ok(())
    }

    // ---- subgraphs ----------------------------------------------------------------------

    fn open_subgraph(&mut self) -> Rule {
        let keyword = self.take(&[t::SUBGRAPH])?;
        self.frames.push(Frame {
            name: None,
            title: String::new(),
            title_markdown: false,
            id: String::new(),
            name_range: keyword.range,
            start: keyword.range.0,
            items: Vec::new(),
        });
        if self.frames.len() as f64 > self.max_depth {
            let n = self.frames.len();
            let max = naiad_core::jsnum::to_string(self.max_depth);
            self.error(
                "DEPTH_LIMIT",
                format!("Subgraphs are nested {n} deep here, over the limit of {max}. The limit is set by the page or app that renders the diagram."),
                keyword.range,
            );
        }
        let result = self.subgraph_header();
        let f = self.frames.last_mut().expect("the frame just pushed");
        f.id = match &f.name {
            Some(name) => self.ids.subgraph(name),
            None => self.ids.statement("subgraph"),
        };
        result
    }

    fn subgraph_header(&mut self) -> Rule {
        self.hint = hint_of(t::SUBGRAPH);
        let id = self.entity_name()?;
        let name = js_trim(&id.name).to_owned();
        if let Some(f) = self.frames.last_mut() {
            f.name_range = id.range;
        }
        let mut title = id.name.clone();
        let mut title_markdown = id.markdown;
        if self.at(t::SQS) {
            self.next();
            let mut parts = vec![self.entity_name()?];
            while self.in_(ENTITY_NAME) {
                parts.push(self.entity_name()?);
            }
            self.take(&[t::SQE])?;
            title = parts
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            // A title of several names is a markdown string only when it is one.
            title_markdown = parts.len() == 1 && parts[0].markdown;
        }
        self.take(SEPARATOR)?;
        if let Some(f) = self.frames.last_mut() {
            f.name = Some(name);
            f.title = title;
            f.title_markdown = title_markdown;
        }
        Ok(())
    }

    fn close_subgraph(&mut self) {
        let Some(f) = self.frames.pop() else {
            return;
        };
        let Some(name) = f.name else {
            return;
        };
        self.db
            .add_subgraph(&f.id, &name, &f.title, &f.items, f.title_markdown);
        self.push_item(ItemEntry::Name(name));
    }
}
