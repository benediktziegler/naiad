// Ported from @mermaid-js/diagram-sankey 13.0.0-beta.5, `src/parser/parser.ts`,
// `src/parser/detect.ts` and `src/parser/limits.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Sankey parser: recursive descent over the lexer's tokens, producing a [`SankeyModel`] and
//! diagnostics. The grammar is v12's `sankey.jison`, rule for rule:
//!
//! ```text
//! start  = SANKEY NEWLINE record ( NEWLINE record )* [ EOF ]
//! record = field COMMA field COMMA field
//! field  = DQUOTE ESCAPED_TEXT DQUOTE | NON_ESCAPED_TEXT
//! ```
//!
//! Each name is its field trimmed, `""` read as `"`; the value is `parseFloat` of the trimmed
//! value field. Then, as v13 decided: a cycle (a self-link included) is an error, one per group
//! of nodes that reach each other, at the first link on it; a value that is NaN, negative or
//! infinite counts as 0, with one warning listing every such row; a value with text after its
//! number gets a warning of its own.
//!
//! Unlike jison the parser does not stop at the first syntax error: it reports it, skips to the
//! next line and carries on. A row with an error adds nothing to the model.
//!
//! Not ported: the typed AST, symbols, statement spans and the completion probe that
//! upstream's language services use.

use std::collections::HashMap;

use naiad_core::parser_kit::{
    LineIndex, SourceViewOptions, Utf16, is_space, kind, source_view, string,
};
use naiad_core::preprocess::{Preprocessed, diagram_start, js_trim, preprocess};
use naiad_core::{Diagnostic, Severity};

use crate::cycles::cycle_links;
use crate::lexer::{Lexed, lex};
use crate::model::{Link, Node, SankeyModel};
use crate::tokens as t;
use crate::values::{
    LinkIds, Read, drawable, field_name, invalidity, node_ast_id, read_value, trailing_text_message,
};

/// Whether `src` is a sankey diagram, as v12's detector saw it (`/^\s*sankey(-beta)?/`,
/// case-sensitive, no word boundary: `sankeyx` is detected, then rejected by the parser).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("sankey")
}

/// The integrator's limits on a sankey diagram: `None` checks nothing (a parse outside a
/// render, as upstream's raw parse).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParseOptions {
    /// Nodes past this are a `NODE_LIMIT` error (upstream's default `maxNodes`, 10,000).
    pub max_nodes: Option<f64>,
    /// Links past this are an `EDGE_LIMIT` error (upstream's default `maxEdges`, 5,000).
    pub max_edges: Option<f64>,
}

impl Default for ParseOptions {
    fn default() -> Self {
        Self {
            max_nodes: Some(10_000.0),
            max_edges: Some(5_000.0),
        }
    }
}

impl ParseOptions {
    /// The options for a render's resource limits: upstream's plugin hands the parser the
    /// integrator's `maxNodes` and `maxEdges` (see [`naiad_core::limits`]).
    pub fn with_limits(limits: &naiad_core::limits::Limits) -> Self {
        Self {
            max_nodes: Some(limits.max_nodes),
            max_edges: Some(limits.max_edges),
        }
    }
}

const ROW: &str = "a row such as `Coal,Electricity,12.5`";
const HEADER: &str = "`sankey`";
const COMMA: &str = "a comma";
const LINE_BREAK: &str = "a line break";
const QUOTED_TEXT: &str = "the text of the quoted field";
const CLOSE_QUOTE: &str = "the closing `\"`";
const HEADER_HINT: &str = "a sankey diagram starts with `sankey` on a line of its own";
const ROWS_HINT: &str = "rows such as `Coal,Electricity,12.5` follow `sankey`, one per line";
const HEADER_BLANKS_HINT: &str = "remove the blanks after `sankey`";
const THREE_FIELDS_HINT: &str = "a row has three fields: source, target and value";
const ONE_HEADER_HINT: &str = "`sankey` comes only once, on the first line";
const NO_TITLE_HINT: &str =
    "sankey has no `title`, `accTitle` or `accDescr` statements: set `title` in the front matter";
const BLANK_LINE_HINT: &str =
    "a line of blanks may not come between rows: remove the blanks, or the line";
const AFTER_QUOTE_HINT: &str =
    "only a comma or a line break may follow the closing `\"` of a quoted field";
const QUOTE_HINT: &str = "a `\"` may only start a field; inside a quoted field write it as `\"\"`";
const EMPTY_FIELD_HINT: &str = "a field may not be empty";
const EMPTY_QUOTES_HINT: &str = "a quoted field may not be empty";
const ASCII_HINT: &str = "sankey text takes printable ASCII characters only";
const ENTITY_HINT: &str =
    "sankey text takes printable ASCII characters only, and no `#…;` entities";

/// Which field of a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    Source,
    Target,
    Value,
}

impl Role {
    fn expected(self) -> &'static str {
        match self {
            Role::Source => ROW,
            Role::Target => "a target name",
            Role::Value => "a value such as `12.5`",
        }
    }
}

/// A field as read.
struct Field {
    raw: String,
    text: String,
    quoted: bool,
    /// The trimmed text, or the whole quoted field (UTF-16).
    range: (usize, usize),
    /// The whole token, quotes included.
    whole: (usize, usize),
}

/// Thrown inside the parser after a diagnostic is recorded; caught at row level.
struct Stop;

type Rule<T = ()> = Result<T, Stop>;

/// Parses a sankey diagram. Never fails: problems are error diagnostics. Without `pre`, the
/// source is preprocessed here and the preprocessor's diagnostics are among the result's.
pub fn parse(
    src: &str,
    pre: Option<&Preprocessed>,
    options: &ParseOptions,
) -> (SankeyModel, Vec<Diagnostic>) {
    let owned;
    let (pre, own_diagnostics) = match pre {
        Some(p) => (p, false),
        None => {
            owned = preprocess(src);
            (&owned, true)
        }
    };
    let utf = Utf16::new(src);
    let mut p = SankeyParser::new(&utf, pre, *options);
    p.start();
    p.rows();
    p.cycles();
    p.values();
    let mut diagnostics: Vec<(usize, Diagnostic)> = Vec::new();
    if own_diagnostics {
        diagnostics.extend(
            pre.diagnostics
                .iter()
                .map(|d| (utf.unit(d.range.start), d.clone())),
        );
    }
    diagnostics.extend(
        p.diags
            .into_iter()
            .map(|(severity, code, message, (s, e))| {
                let range = utf.range(s, e);
                (
                    s,
                    Diagnostic {
                        code: code.to_owned(),
                        message,
                        severity,
                        range,
                    },
                )
            }),
    );
    // Cycles are found after the rows are read: keep source order (a stable sort).
    diagnostics.sort_by_key(|(s, _)| *s);
    let title = pre.front_matter.as_ref().and_then(|f| f.title.clone());
    let model = SankeyModel {
        nodes: p
            .nodes
            .into_iter()
            .map(|(id, ast, (s, e), markdown)| Node {
                id,
                ast,
                range: utf.range(s, e),
                markdown,
            })
            .collect(),
        links: p
            .links
            .into_iter()
            .map(|l| Link {
                source: l.source,
                target: l.target,
                value: l.value,
                flow: l.flow,
                ast: l.ast,
                range: utf.range(l.range.0, l.range.1),
                from: l.from,
                to: l.to,
            })
            .collect(),
        title,
    };
    (model, diagnostics.into_iter().map(|(_, d)| d).collect())
}

struct RawLink {
    source: String,
    target: String,
    value: f64,
    flow: f64,
    ast: String,
    range: (usize, usize),
    from: usize,
    to: usize,
    /// The value field's text and range.
    value_text: String,
    value_range: (usize, usize),
}

type Diag = (Severity, &'static str, String, (usize, usize));

struct SankeyParser<'a> {
    src: &'a [u16],
    lexed: Lexed,
    /// The significant tokens, as indexes into `lexed.tokens` (the last is `kind::EOF`).
    sig: Vec<usize>,
    i: usize,
    options: ParseOptions,
    diags: Vec<Diag>,
    lines: Option<LineIndex>,
    ids: LinkIds,
    nodes: Vec<(String, String, (usize, usize), bool)>,
    by_name: HashMap<String, usize>,
    links: Vec<RawLink>,
    /// `sankey` was read; a missing one was reported once, so a later one is the header.
    header_seen: bool,
}

impl<'a> SankeyParser<'a> {
    fn new(utf: &'a Utf16, pre: &Preprocessed, options: ParseOptions) -> Self {
        let src = &utf.units[..];
        let body = utf.unit(pre.body_start);
        let directives: Vec<(usize, usize)> = pre
            .directives
            .iter()
            .map(|d| (utf.unit(d.range.start), utf.unit(d.range.end)))
            .collect();
        let view = source_view(src, body, &directives, SourceViewOptions::default());
        let lexed = lex(src, body, &view);
        let sig: Vec<usize> = (0..lexed.tokens.len())
            .filter(|&j| !t::TRIVIA.has(lexed.tokens[j].kind))
            .collect();
        Self {
            src,
            lexed,
            sig,
            i: 0,
            options,
            diags: Vec::new(),
            lines: None,
            ids: LinkIds::default(),
            nodes: Vec::new(),
            by_name: HashMap::new(),
            links: Vec::new(),
            header_seen: false,
        }
    }

    // ---- tokens -----------------------------------------------------------------------------

    fn tok(&self, i: usize) -> &crate::lexer::Tok {
        let j = self.sig[i.min(self.sig.len() - 1)];
        &self.lexed.tokens[j]
    }

    fn kind(&self) -> u16 {
        self.tok(self.i).kind
    }

    fn at(&self, k: u16) -> bool {
        self.kind() == k
    }

    /// Moves to the next token (stays on the end); returns the index moved from.
    fn next(&mut self) -> usize {
        let from = self.i;
        if self.i + 1 < self.sig.len() {
            self.i += 1;
        }
        from
    }

    fn eat(&mut self, k: u16) -> bool {
        if self.kind() != k {
            return false;
        }
        self.next();
        true
    }

    fn range(&self, i: usize) -> (usize, usize) {
        let t = self.tok(i);
        (t.start, t.end)
    }

    /// Token `i`'s text as v12's lexer matched it.
    fn raw(&self, i: usize) -> String {
        let j = self.sig[i.min(self.sig.len() - 1)];
        string(self.lexed.text(j, self.src))
    }

    fn src_slice(&self, (s, e): (usize, usize)) -> &[u16] {
        &self.src[s.min(self.src.len())..e.min(self.src.len()).max(s.min(self.src.len()))]
    }

    /// `[from, to)` of token `i`'s v12 text `text`, when the source there reads as `text`;
    /// else the token's range.
    fn exact(&self, i: usize, text: &str, from: usize, to: usize) -> (usize, usize) {
        let r = self.range(i);
        let units: Vec<u16> = text.encode_utf16().collect();
        if self.src_slice(r) != units.as_slice() {
            return r;
        }
        (r.0 + from, r.0 + to)
    }

    fn line_of(&mut self, at: usize) -> usize {
        let src = self.src;
        self.lines
            .get_or_insert_with(|| LineIndex::new(src))
            .line(at)
            + 1
    }

    /// Whether the row ends here: a line break or the end of the text.
    fn at_row_end(&self) -> bool {
        matches!(self.kind(), kind::NEWLINE | t::EOF | kind::EOF)
    }

    // ---- errors and recovery ----------------------------------------------------------------

    fn error(&mut self, code: &'static str, message: String, range: (usize, usize)) {
        self.diags.push((Severity::Error, code, message, range));
    }

    /// How an error message names the current token.
    fn found(&self) -> String {
        match self.kind() {
            kind::EOF | t::EOF => return "the end of the text".into(),
            kind::NEWLINE => return "a line break".into(),
            kind::ERROR => return found_characters(&string(self.src_slice(self.range(self.i)))),
            _ => {}
        }
        let raw = self.raw(self.i);
        let text = js_trim(&raw);
        if text.is_empty() {
            return if raw.is_empty() {
                "the end of the text".into()
            } else {
                "blanks".into()
            };
        }
        let line = text.split('\n').next().unwrap_or("");
        let units: Vec<u16> = line.encode_utf16().collect();
        let cut = if units.len() > 24 {
            string(&units[..24])
        } else {
            line.to_owned()
        };
        if cut.encode_utf16().count() < text.encode_utf16().count() {
            format!("`{cut}…`")
        } else {
            format!("`{cut}`")
        }
    }

    /// The hint for the current token, else `fallback`.
    fn hint(&self, fallback: Option<&'static str>) -> Option<&'static str> {
        match self.kind() {
            kind::ERROR => {
                let run = string(self.src_slice(self.range(self.i)));
                Some(if entity_prefix(&run).is_some() {
                    ENTITY_HINT
                } else {
                    ASCII_HINT
                })
            }
            t::OPEN_QUOTE => Some(QUOTE_HINT),
            _ => fallback,
        }
    }

    /// Reports what was found where `name` was expected, then stops the row. The range and
    /// what the message names are the current token's, unless `at` gives them.
    fn fail<T>(
        &mut self,
        name: &str,
        hint: Option<&'static str>,
        at: Option<((usize, usize), &str)>,
    ) -> Rule<T> {
        let here = match self.kind() {
            kind::EOF | t::EOF => {
                let s = self.range(self.i).0;
                (s, s)
            }
            _ => self.range(self.i),
        };
        let (range, found) = match at {
            Some((r, f)) => (r, f.to_owned()),
            None => (here, self.found()),
        };
        let mut message = format!("Expected {name}, got {found}.");
        if let Some(h) = self.hint(hint) {
            message.pop();
            message.push_str(&format!("; {h}."));
        }
        self.error("UNEXPECTED", message, range);
        Err(Stop)
    }

    /// Skips to the next line after an error, and past its line break.
    fn recover(&mut self) {
        while !matches!(self.kind(), kind::EOF | kind::NEWLINE) {
            self.next();
        }
        self.eat(kind::NEWLINE);
    }

    fn unclosed<T>(&mut self, open: usize) -> Rule<T> {
        let at = self.range(open);
        let line = self.line_of(at.0);
        self.error(
            "UNCLOSED_STRING",
            format!(
                "Unclosed quote: the `\"` at line {line} has no closing `\"`. Add `\"` after the field's text."
            ),
            at,
        );
        Err(Stop)
    }

    // ---- grammar ----------------------------------------------------------------------------

    /// `SANKEY NEWLINE`. Without it the rows are still read, and a later `sankey` is taken as it.
    fn start(&mut self) {
        let r = if self.at(t::SANKEY) {
            self.header()
        } else {
            self.fail(HEADER, Some(HEADER_HINT), None)
        };
        if r.is_err() {
            self.recover();
        }
    }

    fn header(&mut self) -> Rule {
        self.header_seen = true;
        self.next();
        if self.eat(kind::NEWLINE) {
            return Ok(());
        }
        let blanks = self.at(t::TEXT) && js_trim(&self.raw(self.i)).is_empty();
        self.fail(
            LINE_BREAK,
            Some(if blanks {
                HEADER_BLANKS_HINT
            } else {
                ROWS_HINT
            }),
            None,
        )
    }

    /// `record { NEWLINE record } [ EOF ]`.
    fn rows(&mut self) {
        while !self.at(kind::EOF) {
            // The `EOF` after the last row (jison's `opt_eof`); once rows were read, the end.
            if self.at(t::EOF) && !self.links.is_empty() {
                self.next();
                continue;
            }
            let r = if !self.header_seen && self.at(t::SANKEY) {
                self.header()
            } else {
                self.line()
            };
            if r.is_err() {
                self.recover();
            }
        }
    }

    /// A row and the line break after it.
    fn line(&mut self) -> Rule {
        self.row()?;
        if self.at(kind::NEWLINE) {
            self.next();
        } else if !matches!(self.kind(), t::EOF | kind::EOF) {
            let hint = match self.kind() {
                t::COMMA => Some(THREE_FIELDS_HINT),
                t::TEXT => Some(AFTER_QUOTE_HINT),
                _ => None,
            };
            return self.fail(LINE_BREAK, hint, None);
        }
        Ok(())
    }

    /// `field COMMA field COMMA field`.
    fn row(&mut self) -> Rule {
        let source = self.field(Role::Source)?;
        self.comma(&source)?;
        let target = self.field(Role::Target)?;
        self.comma(&target)?;
        let value = self.field(Role::Value)?;
        self.add_link(&source, &target, &value);
        Ok(())
    }

    /// The `,` after a source or target field.
    fn comma(&mut self, after: &Field) -> Rule {
        if self.eat(t::COMMA) {
            return Ok(());
        }
        let mut hint = None;
        if after.quoted && self.at(t::TEXT) {
            hint = Some(AFTER_QUOTE_HINT);
        } else if self.at_row_end() {
            // A line of blanks: the error is at the blanks.
            if !after.quoted && js_trim(&after.raw).is_empty() {
                return self.fail(
                    ROW,
                    Some(BLANK_LINE_HINT),
                    Some((after.whole, "a line of blanks")),
                );
            }
            hint = Some(if is_keyword(&after.text) {
                ONE_HEADER_HINT
            } else if is_title_word(&after.text) {
                NO_TITLE_HINT
            } else {
                THREE_FIELDS_HINT
            });
        }
        self.fail(COMMA, hint, None)
    }

    /// `DQUOTE ESCAPED_TEXT DQUOTE | NON_ESCAPED_TEXT`, read as v12's record action did.
    fn field(&mut self, role: Role) -> Rule<Field> {
        if self.at(t::TEXT) {
            let j = self.next();
            let raw = self.raw(j);
            let trimmed_start = raw.trim_start_matches(|c: char| is_space(c as u32));
            let from = raw.encode_utf16().count() - trimmed_start.encode_utf16().count();
            let len = js_trim(&raw).encode_utf16().count();
            let range = self.exact(j, &raw, from, from + len);
            let whole = self.range(j);
            return Ok(self.read(role, j, false, range, whole));
        }
        if !self.at(t::OPEN_QUOTE) {
            let hint = if self.at(t::COMMA) {
                Some(EMPTY_FIELD_HINT)
            } else if role != Role::Source && self.at_row_end() {
                Some(THREE_FIELDS_HINT)
            } else {
                None
            };
            return self.fail(role.expected(), hint, None);
        }
        let open = self.next();
        if self.at(t::CLOSE_QUOTE) {
            return self.fail(QUOTED_TEXT, Some(EMPTY_QUOTES_HINT), None);
        }
        if !self.at(t::ESCAPED_TEXT) {
            return self.fail(QUOTED_TEXT, None, None);
        }
        let j = self.next();
        if self.at(t::CLOSE_QUOTE) {
            let close = self.next();
            let whole = (self.range(open).0, self.range(close).1);
            return Ok(self.read(role, j, true, whole, whole));
        }
        // The text ended inside the quotes: jison's empty `ESCAPED_TEXT` at the end.
        if matches!(self.kind(), t::ESCAPED_TEXT | kind::EOF) {
            return self.unclosed(open);
        }
        self.fail(CLOSE_QUOTE, None, None)
    }

    /// Field `j` as read: its text trimmed, and for a name `""` as `"`.
    fn read(
        &self,
        role: Role,
        j: usize,
        quoted: bool,
        range: (usize, usize),
        whole: (usize, usize),
    ) -> Field {
        let raw = self.raw(j);
        let text = if role == Role::Value {
            js_trim(&raw).to_owned()
        } else {
            field_name(&raw)
        };
        Field {
            raw,
            text,
            quoted,
            range,
            whole,
        }
    }

    // ---- model ------------------------------------------------------------------------------

    /// Reports a cap once, at the first node or link over it.
    fn check_limit(&mut self, nodes: bool, count: usize, range: (usize, usize)) {
        let cap = if nodes {
            self.options.max_nodes
        } else {
            self.options.max_edges
        };
        let Some(cap) = cap else { return };
        let (code, what) = if nodes {
            ("NODE_LIMIT", "nodes")
        } else {
            ("EDGE_LIMIT", "links")
        };
        if let Some(message) = naiad_core::limits::limit_breach(count, cap, what) {
            self.error(code, message, range);
        }
    }

    /// v12's `findOrCreateNode`: the node's index, added at its first occurrence.
    fn node(&mut self, field: &Field) -> usize {
        if let Some(&known) = self.by_name.get(&field.text) {
            return known;
        }
        let index = self.nodes.len();
        self.by_name.insert(field.text.clone(), index);
        // A quoted field's name in one pair of backticks is a quoted markdown string (#1368).
        let markdown = field.quoted && in_backticks(&field.text);
        self.nodes.push((
            field.text.clone(),
            node_ast_id(&field.text),
            field.range,
            markdown,
        ));
        self.check_limit(true, self.nodes.len(), field.range);
        index
    }

    /// v12's record action: both nodes, then the link with `parseFloat` of the value.
    fn add_link(&mut self, source: &Field, target: &Field, value: &Field) {
        let from = self.node(source);
        let to = self.node(target);
        let read = read_value(&value.text);
        let range = (source.range.0, value.range.1);
        let ast = self.ids.next(&source.text, &target.text, from, to);
        self.links.push(RawLink {
            source: source.text.clone(),
            target: target.text.clone(),
            value: read.value,
            flow: if drawable(read.value) {
                read.value
            } else {
                0.0
            },
            ast,
            range,
            from,
            to,
            value_text: value.text.clone(),
            value_range: value.range,
        });
        self.check_limit(false, self.links.len(), range);
        self.trailing_text(value, &read);
    }

    /// `1;`, `1 2`: v12's `parseFloat` read the number and dropped the rest.
    fn trailing_text(&mut self, value: &Field, read: &Read) {
        let Some(rest) = &read.rest else { return };
        let range = self.rest_range(value, rest);
        self.diags.push((
            Severity::Warning,
            "SANKEY_VALUE_TRAILING_TEXT",
            trailing_text_message(&value.text, read),
            range,
        ));
    }

    /// The source range of a value's last `rest` characters, else the whole field.
    fn rest_range(&self, value: &Field, rest: &str) -> (usize, usize) {
        let r = value.range;
        let in_source = self.src_slice(r);
        let text: Vec<u16> = value.text.encode_utf16().collect();
        let at = if value.quoted {
            match in_source.windows(text.len().max(1)).position(|w| w == text) {
                Some(k) if !text.is_empty() => k,
                _ if text.is_empty() => 0,
                _ => return r,
            }
        } else {
            0
        };
        if in_source.get(at..at + text.len()) != Some(text.as_slice()) {
            return r;
        }
        let end = r.0 + at + text.len();
        (end - rest.encode_utf16().count(), end)
    }

    /// One error per group of nodes on a cycle, at its first link in row order.
    fn cycles(&mut self) {
        let pairs: Vec<(usize, usize)> = self.links.iter().map(|l| (l.from, l.to)).collect();
        for k in cycle_links(self.nodes.len(), &pairs) {
            let (source, range) = (self.links[k].source.clone(), self.links[k].range);
            self.error(
                "SANKEY_CYCLE",
                format!(
                    "Sankey diagrams cannot have circular links, and \"{source}\" is part of one."
                ),
                range,
            );
        }
    }

    /// One warning for every value that is NaN, negative or infinite, at the first.
    fn values(&mut self) {
        let bad: Vec<&RawLink> = self.links.iter().filter(|l| !drawable(l.value)).collect();
        let Some(first) = bad.first() else { return };
        let describe = |l: &RawLink| {
            format!(
                "the value \"{}\" of the link from \"{}\" to \"{}\"",
                l.value_text, l.source, l.target
            )
        };
        let message = if bad.len() == 1 {
            format!(
                "{} {}, so the link counts as 0.",
                upper(&describe(first)),
                invalidity(first.value)
            )
        } else {
            format!(
                "{} links have a value that is not a finite number of 0 or more (the first is {}), so each counts as 0.",
                bad.len(),
                describe(first)
            )
        };
        let range = first.value_range;
        self.diags
            .push((Severity::Warning, "SANKEY_INVALID_VALUE", message, range));
    }
}

fn upper(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// `/^sankey(?:-beta)?$/i`.
fn is_keyword(s: &str) -> bool {
    s.eq_ignore_ascii_case("sankey") || s.eq_ignore_ascii_case("sankey-beta")
}

/// `/^(?:title|acctitle|accdescr)\b/i`.
fn is_title_word(s: &str) -> bool {
    ["title", "acctitle", "accdescr"].iter().any(|w| {
        s.len() >= w.len()
            && s.as_bytes()[..w.len()].eq_ignore_ascii_case(w.as_bytes())
            && !s
                .as_bytes()
                .get(w.len())
                .is_some_and(|&c| c.is_ascii_alphanumeric() || c == b'_')
    })
}

/// `/^#\w+;/`: the entity at the start of `s`.
fn entity_prefix(s: &str) -> Option<&str> {
    let b = s.as_bytes();
    if b.first() != Some(&b'#') {
        return None;
    }
    let mut j = 1;
    while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
        j += 1;
    }
    (j > 1 && b.get(j) == Some(&b';')).then(|| &s[..=j])
}

/// The characters of a run no rule reads, for messages.
fn found_characters(run: &str) -> String {
    if let Some(e) = entity_prefix(run) {
        return format!("`{e}`");
    }
    let ch = run.chars().next().unwrap_or('\0');
    if ch == '\t' {
        return "a tab".into();
    }
    if is_space(ch as u32) {
        return "a blank other than a space".into();
    }
    if ch.is_control() || is_format(ch) {
        return "a control character".into();
    }
    format!("`{ch}`")
}

/// Unicode general category Cf (format), as JavaScript's `\p{Cf}` (Unicode 15.1).
fn is_format(c: char) -> bool {
    matches!(
        c as u32,
        0xad | 0x600..=0x605
            | 0x61c
            | 0x6dd
            | 0x70f
            | 0x890..=0x891
            | 0x8e2
            | 0x180e
            | 0x200b..=0x200f
            | 0x202a..=0x202e
            | 0x2060..=0x2064
            | 0x2066..=0x206f
            | 0xfeff
            | 0xfff9..=0xfffb
            | 0x110bd
            | 0x110cd
            | 0x13430..=0x1343f
            | 0x1bca0..=0x1bca3
            | 0x1d173..=0x1d17a
            | 0xe0001
            | 0xe0020..=0xe007f
    )
}

/// `/^`[^`]*`$/`: one pair of backticks around text with no backtick.
fn in_backticks(name: &str) -> bool {
    name.len() >= 2
        && name.starts_with('`')
        && name.ends_with('`')
        && !name[1..name.len() - 1].contains('`')
}
