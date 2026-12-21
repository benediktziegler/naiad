// Ported from @mermaid-js/diagram-railroad 13.0.0, `src/parser/parser.ts`,
// `src/parser/parse.ts`, `src/parser/detect.ts`, `src/parser/tree.ts`, `src/parser/ir/parser.ts`,
// `src/parser/ebnf/parser.ts`, `src/parser/abnf/parser.ts` and `src/parser/peg/parser.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The four railroad parsers. What every v12 grammar has the same:
//!
//! ```text
//! entry: HEADER (TITLE | ACC_TITLE | ACC_DESCR)* Rule*
//! Rule:  NAME <define> <definition> ';'
//! ```
//!
//! and each notation reads its definition with v12's mappings. Recursive descent over the
//! significant tokens. Unlike v12 it does not stop at the first error: it reports it and resumes
//! at the next rule (after the next `;`, or at a name followed by the notation's `=`). A rule
//! that does not parse is left out of the model.
//!
//! Not ported: the typed AST, symbols, statement spans and the completion probe.

use naiad_core::parser_kit::{
    SourceView, SourceViewOptions, TokenStream, Utf16, cook, display_text, kind,
    significant_tokens, source_view, string,
};
use naiad_core::preprocess::{Preprocessed, diagram_start, js_trim, preprocess};
use naiad_core::{Diagnostic, Severity};

use crate::convert::{
    acc_descr_value, acc_title_value, repeat_bounds, special_value, string_value, title_value,
};
use crate::lexer::lex;
use crate::model::{Node, Notation, RailroadModel, Rule};
use crate::tokens as t;

/// The `maxDepth` limit's default: expressions nested deeper fail with `DEPTH_LIMIT`.
pub const MAX_DEPTH: usize = 100;

/// Groups and calls read inside one another before the parser stops (a stack guard).
const NESTING_GUARD: usize = 500;

/// Not a token: where a rule starts (a name, then `=`), for the expected tables.
const RULE_START: u16 = u16::MAX - 1;

const TEXT: [u16; 3] = [t::TITLE, t::ACC_TITLE, t::ACC_DESCR];

/// What ends an alternative: found where an element should start, the alternative is empty.
const EMPTY_ENDS: [u16; 6] = [
    t::PIPE,
    t::SLASH,
    t::SEMI,
    t::RPAREN,
    t::RBRACKET,
    t::RBRACE,
];

/// Parse limits.
#[derive(Debug, Clone, Copy)]
pub struct ParseOptions {
    /// Expressions nested deeper than this fail with `DEPTH_LIMIT`.
    pub max_depth: f64,
}

impl Default for ParseOptions {
    fn default() -> Self {
        Self {
            max_depth: MAX_DEPTH as f64,
        }
    }
}

impl ParseOptions {
    /// The options for a render's resource limits: upstream's plugin hands the parser the
    /// integrator's `maxDepth` (see [`naiad_core::limits`]).
    pub fn with_limits(limits: &naiad_core::limits::Limits) -> Self {
        Self {
            max_depth: limits.max_depth,
        }
    }
}

fn starts_ci(text: &str, word: &str) -> bool {
    text.get(..word.len())
        .is_some_and(|h| h.eq_ignore_ascii_case(word))
}

/// `body` with the `%%{…}%%` directives cut out, for as many characters as `n` needs.
fn without_directives(body: &str, n: usize) -> String {
    let mut text = String::new();
    let mut rest = body;
    while text.len() < n {
        if rest.starts_with("%%{")
            && let Some(end) = rest[3..].find("}%%")
        {
            rest = &rest[3 + end + 3..];
            continue;
        }
        let Some(c) = rest.chars().next() else { break };
        text.push(c);
        rest = &rest[c.len_utf8()..];
    }
    text
}

/// Whether `text` starts with the `-beta` header, or with the bare `bare` keyword at a word
/// boundary (not before `%%{` for `railroad`), ignoring case (v13's `matchesHeader`, D946).
fn matches_header(text: &str, bare: &str) -> bool {
    if starts_ci(text, &format!("{bare}-beta")) {
        return true;
    }
    if !starts_ci(text, bare) {
        return false;
    }
    // `bare` is ASCII and matched, so its length is a character boundary.
    let after = &text[bare.len()..];
    !after
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        && !(bare == "railroad" && after.starts_with("%%{"))
}

/// The notation v13 reads `src` as (`railroad`, `railroad-ebnf`, `railroad-abnf`,
/// `railroad-peg`, in that order, on the body as written, then with directives cut out), or
/// `None` when it is not a railroad diagram.
pub fn detect(src: &str, pre: &Preprocessed) -> Option<Notation> {
    let body = &src[diagram_start(src, pre)..];
    Notation::ALL.into_iter().find(|n| {
        let h = n.header();
        matches_header(body, h) || matches_header(&without_directives(body, body.len()), h)
    })
}

/// Parses a railroad diagram in the notation its header names (else IR). Never fails:
/// problems are error diagnostics. Without `pre`, the source is preprocessed here and the
/// preprocessor's diagnostics come first.
pub fn parse(
    src: &str,
    pre: Option<&Preprocessed>,
    options: &ParseOptions,
) -> (RailroadModel, Vec<Diagnostic>) {
    let owned;
    let utf = Utf16::new(src);
    let mut early = Vec::new();
    let pre = match pre {
        Some(p) => p,
        None => {
            owned = preprocess(src);
            for d in &owned.diagnostics {
                early.push(Diag {
                    code: d.code.clone(),
                    message: d.message.clone(),
                    severity: d.severity,
                    range: (utf.unit(d.range.start), utf.unit(d.range.end)),
                });
            }
            &owned
        }
    };
    let notation = detect(src, pre).unwrap_or(Notation::Ir);
    let mut p = Parser::new(notation, &utf, pre, options);
    p.diags = early;
    p.statement(Parser::header);
    p.header_statements();
    p.rule_list();
    let title = if p.title.is_empty() {
        pre.front_matter
            .as_ref()
            .and_then(|f| f.title.clone())
            .filter(|t| !t.is_empty())
    } else {
        Some(p.title.clone())
    };
    let model = RailroadModel {
        notation,
        rules: std::mem::take(&mut p.rules),
        title,
        acc_title: std::mem::take(&mut p.acc_title),
        acc_descr: std::mem::take(&mut p.acc_descr),
        has_acc: p.has_acc,
    };
    let diagnostics = p
        .diags
        .iter()
        .map(|d| Diagnostic {
            code: d.code.clone(),
            message: d.message.clone(),
            severity: d.severity,
            range: utf.range(d.range.0, d.range.1),
        })
        .collect();
    (model, diagnostics)
}

/// Recorded inside the parser after a diagnostic; caught at rule level.
struct Stop;

type R<T = ()> = Result<T, Stop>;

type Span = (usize, usize);

struct Diag {
    code: String,
    message: String,
    severity: Severity,
    range: Span,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ty {
    Terminal,
    Nonterminal,
    Special,
    Sequence,
    Choice,
    Optional,
    Repetition,
}

/// An expression as read, before the AST ids are given. Boxed, so that the parser's recursive
/// frames move a pointer, not the node.
type Draft = Box<DraftNode>;

/// The fields of a [`Draft`].
struct DraftNode {
    ty: Ty,
    range: Span,
    text: String,
    /// A special made from tokens, which draws as written (D710).
    literal: bool,
    min: f64,
    max: f64,
    children: Vec<Draft>,
    height: usize,
}

/// A special made from tokens, which draws as written (D710): PEG's `&X`, `!X` and `.`.
fn literal_special(text: String, range: Span) -> Draft {
    let mut d = leaf(Ty::Special, text, range);
    d.literal = true;
    d
}

fn leaf(ty: Ty, text: String, range: Span) -> Draft {
    Box::new(DraftNode {
        ty,
        range,
        text,
        literal: false,
        min: 0.0,
        max: 0.0,
        children: Vec::new(),
        height: 1,
    })
}

fn above(items: &[Draft]) -> usize {
    1 + items.iter().map(|d| d.height).max().unwrap_or(0)
}

fn span_of(items: &[Draft]) -> Span {
    (
        items.first().map_or(0, |d| d.range.0),
        items.last().map_or(0, |d| d.range.1),
    )
}

/// A sequence or choice of `items`, or the one item.
fn list(ty: Ty, mut items: Vec<Draft>, range: Option<Span>) -> Draft {
    if items.len() == 1 {
        return items.pop().expect("one item");
    }
    Box::new(DraftNode {
        ty,
        range: range.unwrap_or_else(|| span_of(&items)),
        text: String::new(),
        literal: false,
        min: 0.0,
        max: 0.0,
        height: above(&items),
        children: items,
    })
}

fn optional(item: Draft, range: Span) -> Draft {
    Box::new(DraftNode {
        ty: Ty::Optional,
        range,
        text: String::new(),
        literal: false,
        min: 0.0,
        max: 0.0,
        height: item.height + 1,
        children: vec![item],
    })
}

fn repetition(item: Draft, min: f64, max: f64, range: Span) -> Draft {
    Box::new(DraftNode {
        ty: Ty::Repetition,
        range,
        text: String::new(),
        literal: false,
        min,
        max,
        height: item.height + 1,
        children: vec![item],
    })
}

/// The model node of `d`, whose id is `id`; its children's ids extend it.
fn build(d: DraftNode, id: String) -> Node {
    let mut nodes: Vec<Node> = d
        .children
        .into_iter()
        .enumerate()
        .map(|(k, c)| build(*c, format!("{id}/{k}")))
        .collect();
    let ast_id = id;
    match d.ty {
        Ty::Terminal => Node::Terminal {
            ast_id,
            value: d.text,
        },
        Ty::Nonterminal => Node::Nonterminal {
            ast_id,
            name: d.text,
        },
        Ty::Special => Node::Special {
            ast_id,
            text: d.text,
            literal: d.literal,
        },
        Ty::Sequence => Node::Sequence {
            ast_id,
            elements: nodes,
        },
        Ty::Choice => Node::Choice {
            ast_id,
            alternatives: nodes,
        },
        Ty::Optional => Node::Optional {
            ast_id,
            element: Box::new(nodes.remove(0)),
        },
        Ty::Repetition => Node::Repetition {
            ast_id,
            element: Box::new(nodes.remove(0)),
            min: d.min,
            max: d.max,
        },
    }
}

/// Each notation's expected table: names and the kinds each stands for, in order.
fn expected_table(n: Notation) -> &'static [(&'static str, &'static [u16])] {
    const IR_EXPRESSION: &[u16] = &[
        t::KW_SEQUENCE,
        t::KW_CHOICE,
        t::KW_OPTIONAL,
        t::KW_ONE_OR_MORE,
        t::KW_ZERO_OR_MORE,
        t::KW_TERMINAL,
        t::KW_NONTERMINAL,
        t::KW_SPECIAL,
    ];
    match n {
        Notation::Ir => &[
            ("`railroad` (or `railroad-beta`)", &[t::HEADER]),
            ("a rule such as `name = terminal(\"a\") ;`", &[RULE_START]),
            ("`=`", &[t::EQUALS]),
            (
                "an expression such as `terminal(\"a\")`, `nonterminal(\"b\")` or `sequence(…)`",
                IR_EXPRESSION,
            ),
            ("a string in quotes, such as `\"a\"`", &[t::STRING]),
            ("`(`", &[t::LPAREN]),
            ("`,` and another expression", &[t::COMMA]),
            ("`)`", &[t::RPAREN]),
            ("`;` at the end of the rule", &[t::SEMI]),
            ("the end of the text", &[kind::EOF]),
        ],
        Notation::Ebnf => &[
            ("`railroad-ebnf` (or `railroad-ebnf-beta`)", &[t::HEADER]),
            ("a rule such as `name = \"a\" ;`", &[RULE_START]),
            ("`=` or `::=`", &[t::EQUALS, t::DEFINE]),
            (
                "a string in quotes, such as `\"a\"`, or a rule name",
                &[t::STRING, t::ID],
            ),
            (
                "a special sequence such as `? any character ?`",
                &[t::SPECIAL],
            ),
            (
                "a group in `( )`, `[ ]` or `{ }`",
                &[t::LPAREN, t::LBRACKET, t::LBRACE],
            ),
            (
                "`?`, `*`, `+` or `-` after an element",
                &[t::QUESTION, t::STAR, t::PLUS, t::MINUS],
            ),
            ("`,` and another element", &[t::COMMA]),
            ("`|` and another alternative", &[t::PIPE]),
            ("`)`", &[t::RPAREN]),
            ("`]`", &[t::RBRACKET]),
            ("`}`", &[t::RBRACE]),
            ("`;` at the end of the rule", &[t::SEMI]),
            ("the end of the text", &[kind::EOF]),
        ],
        Notation::Abnf => &[
            ("`railroad-abnf` (or `railroad-abnf-beta`)", &[t::HEADER]),
            ("a rule such as `name = \"a\" ;`", &[RULE_START]),
            ("`=`", &[t::EQUALS]),
            (
                "a string in quotes, such as `\"a\"`, a value such as `%x41`, or a rule name",
                &[t::STRING, t::NUM_VAL, t::ID],
            ),
            (
                "a repeat such as `1*` or `2*4`",
                &[t::REPEAT, t::EXACT_REPEAT],
            ),
            ("a group in `( )` or `[ ]`", &[t::LPAREN, t::LBRACKET]),
            ("`/` and another alternative", &[t::SLASH]),
            ("`)`", &[t::RPAREN]),
            ("`]`", &[t::RBRACKET]),
            ("`;` at the end of the rule", &[t::SEMI]),
            ("the end of the text", &[kind::EOF]),
        ],
        Notation::Peg => &[
            ("`railroad-peg` (or `railroad-peg-beta`)", &[t::HEADER]),
            ("a rule such as `Name <- \"a\" ;`", &[RULE_START]),
            ("`<-`", &[t::ARROW]),
            (
                "a string in quotes, such as `\"a\"`, a rule name or `.`",
                &[t::STRING, t::ID, t::DOT],
            ),
            ("a group in `( )`", &[t::LPAREN]),
            ("`&` or `!` before an element", &[t::AMP, t::BANG]),
            (
                "`?`, `*` or `+` after an element",
                &[t::QUESTION, t::STAR, t::PLUS],
            ),
            ("`/` and another alternative", &[t::SLASH]),
            ("`)`", &[t::RPAREN]),
            ("`;` at the end of the rule", &[t::SEMI]),
            ("the end of the text", &[kind::EOF]),
        ],
    }
}

/// Human names for `kinds`, deduplicated, in table order, at most five.
fn expected_names(n: Notation, kinds: &[u16]) -> Vec<&'static str> {
    let table = expected_table(n);
    let mut hit: Vec<usize> = Vec::new();
    for k in kinds {
        if let Some(g) = table.iter().position(|(_, ks)| ks.contains(k))
            && !hit.contains(&g)
        {
            hit.push(g);
        }
    }
    hit.sort_unstable();
    hit.into_iter().take(5).map(|g| table[g].0).collect()
}

/// `a`, `a or b`, `a, b or c`.
fn format_expected(names: &[&str]) -> String {
    match names {
        [] => "something else".into(),
        [one] => (*one).into(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

/// The first `n` UTF-16 units of `s`, and whether it was longer.
fn units_prefix(s: &str, n: usize) -> (String, bool) {
    let units: Vec<u16> = s.encode_utf16().collect();
    if units.len() <= n {
        return (s.to_owned(), false);
    }
    (String::from_utf16_lossy(&units[..n]), true)
}

fn units_len(s: &str) -> usize {
    s.encode_utf16().count()
}

struct Parser<'a> {
    notation: Notation,
    src: &'a [u16],
    view: SourceView,
    full: TokenStream,
    t: TokenStream,
    i: usize,
    diags: Vec<Diag>,
    rules: Vec<Rule>,
    /// Rules per name so far: the count and the first one's line.
    named: Vec<(String, usize)>,
    /// `maxDepth` rounded down, and as given (for the message).
    max_depth: usize,
    max_depth_given: f64,
    nest: usize,
    title: String,
    acc_title: String,
    acc_descr: String,
    has_acc: bool,
    defines: &'static [u16],
}

impl<'a> Parser<'a> {
    fn new(notation: Notation, utf: &'a Utf16, pre: &Preprocessed, options: &ParseOptions) -> Self {
        let src = &utf.units[..];
        let body = utf.unit(pre.body_start);
        let directives: Vec<(usize, usize)> = pre
            .directives
            .iter()
            .map(|d| (utf.unit(d.range.start), utf.unit(d.range.end)))
            .collect();
        let view = source_view(src, body, &directives, SourceViewOptions::default());
        let full = lex(notation, src, body, &view);
        let tokens = significant_tokens(full.clone(), t::TRIVIA);
        Self {
            notation,
            src,
            view,
            full,
            t: tokens,
            i: 0,
            diags: Vec::new(),
            rules: Vec::new(),
            named: Vec::new(),
            max_depth: naiad_core::limits::count(options.max_depth),
            max_depth_given: options.max_depth,
            nest: 0,
            title: String::new(),
            acc_title: String::new(),
            acc_descr: String::new(),
            has_acc: false,
            defines: match notation {
                Notation::Ebnf => &[t::EQUALS, t::DEFINE],
                Notation::Peg => &[t::ARROW],
                Notation::Ir | Notation::Abnf => &[t::EQUALS],
            },
        }
    }

    // ---- tokens ------------------------------------------------------------------------------

    fn kind_at(&self, j: Option<usize>) -> u16 {
        j.and_then(|j| self.t.kind.get(j).copied())
            .unwrap_or(kind::EOF)
    }

    fn kind(&self) -> u16 {
        self.kind_at(Some(self.i))
    }

    fn prev_kind(&self) -> u16 {
        self.kind_at(self.i.checked_sub(1))
    }

    fn range_at(&self, j: Option<usize>) -> Span {
        let Some(j) = j else { return (0, 0) };
        (
            self.t.start.get(j).map_or(0, |&s| s as usize),
            self.t.end.get(j).map_or(0, |&s| s as usize),
        )
    }

    fn range(&self) -> Span {
        self.range_at(Some(self.i))
    }

    fn span(&self, from: usize, to: usize) -> Span {
        (self.range_at(Some(from)).0, self.range_at(Some(to)).1)
    }

    /// A token's text as v12's lexer read it.
    fn raw_at(&self, j: Option<usize>) -> String {
        let (s, e) = self.range_at(j);
        string(&cook(self.src, s, e, &self.view))
    }

    fn raw(&self) -> String {
        self.raw_at(Some(self.i))
    }

    /// Token `j`'s text as a terminal, nonterminal or rule name draws it, which is as written
    /// (D710, amending D563): each `#name;` code is its character, as v12 drew it, and an
    /// `&name;` the author typed stays as written. `convert` is a string's value conversion.
    fn written(&self, j: usize, convert: impl Fn(&str) -> String) -> String {
        let (s, e) = self.range_at(Some(j));
        display_text(self.src, s, e, &self.view, convert)
    }

    /// [`Self::written`] of a name.
    fn written_name(&self, j: usize) -> String {
        self.written(j, str::to_owned)
    }

    /// Whether token `j` is a name followed by the notation's `=`.
    fn starts_rule_at(&self, j: usize) -> bool {
        self.kind_at(Some(j)) == t::ID && self.defines.contains(&self.kind_at(Some(j + 1)))
    }

    fn starts_rule(&self) -> bool {
        self.starts_rule_at(self.i)
    }

    fn expect(&mut self, k: u16) -> R<usize> {
        if self.kind() != k {
            return self.fail(&[k], None, None);
        }
        self.i += 1;
        Ok(self.i - 1)
    }

    fn deep(&mut self, d: Draft) -> R<Draft> {
        if d.height <= self.max_depth {
            return Ok(d);
        }
        self.too_deep(&d)
    }

    #[cold]
    #[inline(never)]
    fn too_deep<T>(&mut self, d: &Draft) -> R<T> {
        let message = format!(
            "Expressions are nested {} deep here, over the limit of {}. The limit is set by the page or app that renders the diagram.",
            d.height,
            naiad_core::jsnum::to_string(self.max_depth_given)
        );
        self.error("DEPTH_LIMIT", message, d.range);
        Err(Stop)
    }

    fn nested<T>(&mut self, at: Span, read: impl FnOnce(&mut Self) -> R<T>) -> R<T> {
        self.nest += 1;
        let guard = self.max_depth.max(NESTING_GUARD);
        let out = if self.nest > guard {
            self.too_nested(guard, at)
        } else {
            read(self)
        };
        self.nest -= 1;
        out
    }

    #[cold]
    #[inline(never)]
    fn too_nested<T>(&mut self, guard: usize, at: Span) -> R<T> {
        let message =
            format!("Groups are nested more than {guard} deep here, more than the parser reads.");
        self.error("DEPTH_LIMIT", message, at);
        Err(Stop)
    }

    fn start_element(&mut self, want: &[u16]) -> R {
        if self.starts_rule() || self.kind() == kind::EOF {
            let gap = self.gap();
            return self.fail(want, None, Some(gap));
        }
        Ok(())
    }

    fn gap(&self) -> Span {
        let at = self.range_at(self.i.checked_sub(1)).1;
        (at, at)
    }

    // ---- errors and recovery -----------------------------------------------------------------

    #[cold]
    #[inline(never)]
    fn error(&mut self, code: &str, message: String, range: Span) {
        self.diags.push(Diag {
            code: code.to_owned(),
            message,
            severity: Severity::Error,
            range,
        });
    }

    #[cold]
    #[inline(never)]
    fn found(&self) -> String {
        if self.kind() == kind::EOF {
            return "the end of the text".into();
        }
        let raw = self.raw();
        let text = js_trim(&raw);
        let line = text.split('\n').next().unwrap_or("");
        let (cut, _) = units_prefix(line, 24);
        if units_len(line) > 24 || line != text {
            format!("`{cut}…`")
        } else {
            format!("`{line}`")
        }
    }

    #[cold]
    #[inline(never)]
    fn fail<T>(&mut self, want: &[u16], hint: Option<String>, at: Option<Span>) -> R<T> {
        if self.kind() == kind::ERROR {
            return self.bad_characters(self.range());
        }
        let at = at.unwrap_or_else(|| self.range());
        let names = expected_names(self.notation, want);
        let mut message = format!(
            "Expected {}, got {}.",
            format_expected(&names),
            self.found()
        );
        if let Some(why) = hint.or_else(|| self.explain(want)) {
            message.pop();
            message.push_str(&format!("; {why}."));
        }
        self.error("UNEXPECTED", message, at);
        Err(Stop)
    }

    #[cold]
    #[inline(never)]
    fn explain(&self, want: &[u16]) -> Option<String> {
        let k = self.kind();
        let has = |x: u16| want.contains(&x);
        match self.notation {
            Notation::Ir => {
                let word = match k {
                    t::KW_SEQUENCE => Some("sequence"),
                    t::KW_CHOICE => Some("choice"),
                    t::KW_OPTIONAL => Some("optional"),
                    t::KW_ONE_OR_MORE => Some("oneOrMore"),
                    t::KW_ZERO_OR_MORE => Some("zeroOrMore"),
                    t::KW_TERMINAL => Some("terminal"),
                    t::KW_NONTERMINAL => Some("nonterminal"),
                    t::KW_SPECIAL => Some("special"),
                    _ => None,
                };
                if let Some(word) = word
                    && has(RULE_START)
                {
                    return Some(format!(
                        "`{word}` is a keyword in this notation and cannot name a rule; rename the rule"
                    ));
                }
                let expression = want.iter().any(|w| IR_EXPRESSION.contains(w));
                if k == t::ID && expression {
                    return Some(format!(
                        "a rule is referred to as `nonterminal(\"{}\")`, and text as `terminal(\"…\")`",
                        self.raw()
                    ));
                }
                if k == t::STRING && expression {
                    return Some("write text as `terminal(\"…\")`".into());
                }
                if k == t::RPAREN && expression {
                    if self.prev_kind() == t::COMMA {
                        return Some("a `,` needs an expression after it".into());
                    }
                    return Some("a call needs an expression between its parentheses".into());
                }
            }
            Notation::Abnf => {
                if has(t::SEMI) && self.comment_before() {
                    return Some("in ABNF a `;` followed by more text on its line starts a comment, so end each rule with `;` at the end of its line".into());
                }
            }
            Notation::Peg => {
                let predicate = k == t::AMP || k == t::BANG;
                if has(t::STRING) && predicate {
                    return Some("an element takes at most one `&` or `!`".into());
                }
                if has(t::SEMI) && matches!(k, t::QUESTION | t::STAR | t::PLUS) {
                    return Some("an element takes at most one `?`, `*` or `+`".into());
                }
                if k == t::EQUALS && has(t::ARROW) {
                    return Some("a PEG rule is written `Name <- … ;`".into());
                }
            }
            Notation::Ebnf => {}
        }
        self.explain_common(want)
    }

    #[cold]
    #[inline(never)]
    fn explain_common(&self, want: &[u16]) -> Option<String> {
        let k = self.kind();
        let has = |x: u16| want.contains(&x);
        if has(t::SEMI) && self.starts_rule() {
            return Some("every rule ends with `;`".into());
        }
        if k == t::TITLE
            && self.kind_at(Some(self.i + 1)) == t::ID
            && self.range_at(Some(self.i + 1)).0 == self.range().1
        {
            return Some(format!(
                "a name that starts with `title` reads as a `title` line, so `{}{}` cannot be a name; rename it",
                self.raw(),
                self.raw_at(Some(self.i + 1))
            ));
        }
        if has(t::STRING) && has(t::ID) {
            let before = self.prev_kind();
            let operand = match before {
                t::MINUS => Some("`-` needs an element after it"),
                t::COMMA => Some("`,` needs an element after it"),
                t::REPEAT | t::EXACT_REPEAT => Some("a repeat needs an element after it"),
                t::AMP => Some("`&` needs an element after it"),
                t::BANG => Some("`!` needs an element after it"),
                _ => None,
            };
            if let Some(o) = operand {
                return Some(o.into());
            }
            if self.defines.contains(&before) {
                return Some(format!(
                    "a rule needs a definition after `{}`",
                    self.raw_at(self.i.checked_sub(1))
                ));
            }
            if EMPTY_ENDS.contains(&k) || self.starts_rule() {
                return Some("an alternative cannot be empty".into());
            }
        }
        if TEXT.contains(&k) {
            let word = match k {
                t::ACC_TITLE => "accTitle",
                t::ACC_DESCR => "accDescr",
                _ => "title",
            };
            return Some(format!(
                "`{word}` goes on its own line after `{}`, before the rules",
                self.notation.header()
            ));
        }
        if k == t::HEADER {
            return Some(format!(
                "a diagram has one `{}`, at its start",
                self.notation.header()
            ));
        }
        None
    }

    /// Whether a `;` comment is the last token before the current one.
    fn comment_before(&self) -> bool {
        let at = self.range().0 as u32;
        let full = &self.full;
        let lo = full.start.partition_point(|&s| s < at);
        lo > 0 && full.kind.get(lo - 1) == Some(&t::SEMI_COMMENT)
    }

    #[cold]
    #[inline(never)]
    fn bad_characters<T>(&mut self, at: Span) -> R<T> {
        let text = self.raw();
        let q = text.chars().next();
        if q == Some('"') || (q == Some('\'') && self.notation != Notation::Abnf) {
            let q = q.unwrap_or('"');
            let message = format!(
                "Unclosed string: the `{q}` has no closing `{q}`. Add `{q}` after the text."
            );
            self.error("UNCLOSED_STRING", message, at);
            return Err(Stop);
        }
        let open = &self.src[at.0.min(self.src.len())..(at.0 + 2).min(self.src.len())];
        if string(open) == "/*" {
            let message = "Unclosed comment: the `/*` has no closing `*/`.".to_string();
            self.error("UNCLOSED_COMMENT", message, at);
            return Err(Stop);
        }
        let (cut, longer) = units_prefix(&text, 24);
        let shown = if longer {
            format!("{cut}…")
        } else {
            text.clone()
        };
        let message = format!(
            "Unexpected character `{shown}`{}.",
            self.character_hint(&text)
        );
        self.error("UNEXPECTED_CHARACTER", message, at);
        Err(Stop)
    }

    fn character_hint(&self, text: &str) -> &'static str {
        match self.notation {
            Notation::Ebnf if text.starts_with('#') => {
                "; EBNF has no `#` comments: write `(* … *)`"
            }
            Notation::Abnf if text.starts_with('_') => {
                "; an ABNF rule name has letters, digits and `-` only"
            }
            Notation::Abnf if text.starts_with('\'') => {
                "; ABNF strings are written in double quotes"
            }
            Notation::Abnf if text.starts_with('<') => {
                "; ABNF prose values (`<…>`) are not supported"
            }
            Notation::Peg if text.starts_with('[') => {
                "; PEG character classes (`[a-z]`) are not supported"
            }
            Notation::Peg if text.starts_with('=') => "; a PEG rule is written `Name <- … ;`",
            _ => "",
        }
    }

    /// Skips to where the next rule can start: past the next `;`, at a name followed by `=`,
    /// or the end.
    fn recover(&mut self) {
        loop {
            let k = self.kind();
            if k == kind::EOF || self.starts_rule() {
                return;
            }
            self.i += 1;
            if k == t::SEMI {
                return;
            }
        }
    }

    fn statement(&mut self, rule: impl FnOnce(&mut Self) -> R) {
        if rule(self).is_err() {
            self.recover();
        }
    }

    // ---- rules -------------------------------------------------------------------------------

    fn header(&mut self) -> R {
        let k = self.kind();
        if k == t::HEADER {
            self.i += 1;
            return Ok(());
        }
        let word = self.notation.header();
        let text = self.raw();
        let found = self.found();
        let at = self.range();
        let lower = text.to_lowercase();
        let beta = self.notation.beta_header();
        if k == kind::EOF || (!self.starts_rule() && lower.starts_with(word)) {
            if k != kind::EOF {
                self.i += 1;
            }
            let why = if text != word && text != beta && (lower == word || lower == beta) {
                format!(
                    "mermaid@12 detects the diagram whatever the case, then its parser reads the keyword in lower case only: write `{word}`"
                )
            } else if k == kind::EOF {
                format!("a diagram starts with `{word}`")
            } else {
                format!("put a blank or a line break after `{word}`")
            };
            self.error(
                "UNEXPECTED",
                format!("Expected `{word}`, got {found}; {why}."),
                at,
            );
            return Ok(());
        }
        if !self.starts_rule() && !TEXT.contains(&k) {
            self.i += 1;
        }
        self.error(
            "UNEXPECTED",
            format!("Expected `{word}`, got {found}; a diagram starts with `{word}`."),
            at,
        );
        Ok(())
    }

    fn header_statements(&mut self) {
        loop {
            let k = self.kind();
            if !TEXT.contains(&k) {
                return;
            }
            let image = self.raw();
            self.i += 1;
            self.has_acc |= k != t::TITLE;
            match k {
                t::TITLE => self.title = title_value(self.notation, &image),
                t::ACC_TITLE => self.acc_title = acc_title_value(&image),
                _ => self.acc_descr = acc_descr_value(&image),
            }
        }
    }

    fn rule_list(&mut self) {
        loop {
            let k = self.kind();
            if k == kind::EOF {
                return;
            }
            let before = self.i;
            self.statement(|p| {
                if k != t::ID {
                    return p.fail(&[RULE_START, kind::EOF], None, None);
                }
                p.rule()
            });
            if self.i == before && self.kind() != kind::EOF {
                self.i += 1;
            }
        }
    }

    fn rule(&mut self) -> R {
        let n = self.i;
        self.i += 1;
        let name = self.written_name(n);
        let name_range = self.range_at(Some(n));
        if !self.defines.contains(&self.kind()) {
            let defines = self.defines;
            return self.fail(defines, None, None);
        }
        self.i += 1;
        let draft = self.definition()?;
        if self.kind() != t::SEMI && (self.starts_rule() || self.kind() == kind::EOF) {
            let gap = self.gap();
            return self.fail(&[t::SEMI], None, Some(gap));
        }
        self.expect(t::SEMI)?;
        let count = match self.named.iter_mut().find(|(n, _)| *n == name) {
            Some((_, count)) => {
                *count += 1;
                self.diags.push(Diag {
                    code: "RAILROAD_DUPLICATE_RULE".into(),
                    message: format!(
                        "The rule `{name}` is already defined: both definitions are drawn."
                    ),
                    severity: Severity::Warning,
                    range: name_range,
                });
                self.named
                    .iter()
                    .find(|(n, _)| *n == name)
                    .map_or(1, |e| e.1)
            }
            None => {
                self.named.push((name.clone(), 1));
                1
            }
        };
        let ast_id = if count == 1 {
            format!("rule:{name}")
        } else {
            format!("rule:{name}@{count}")
        };
        let definition = build(*draft, format!("{ast_id}/0"));
        self.rules.push(Rule {
            name,
            ast_id,
            definition,
        });
        Ok(())
    }

    fn definition(&mut self) -> R<Draft> {
        match self.notation {
            Notation::Ir => self.ir_expression(),
            Notation::Ebnf => self.ebnf_choice(),
            Notation::Abnf => self.abnf_alternation(),
            Notation::Peg => self.peg_choice(),
        }
    }

    // ---- IR ----------------------------------------------------------------------------------

    fn ir_expression(&mut self) -> R<Draft> {
        self.start_element(IR_EXPRESSION)?;
        let k = self.kind();
        if !IR_EXPRESSION.contains(&k) {
            return self.fail(IR_EXPRESSION, None, None);
        }
        let kw = self.i;
        self.i += 1;
        self.expect(t::LPAREN)?;
        let at = self.range_at(Some(kw));
        if matches!(k, t::KW_TERMINAL | t::KW_NONTERMINAL | t::KW_SPECIAL) {
            let s = self.expect(t::STRING)?;
            let close = self.expect(t::RPAREN)?;
            let ty = match k {
                t::KW_NONTERMINAL => Ty::Nonterminal,
                t::KW_SPECIAL => Ty::Special,
                _ => Ty::Terminal,
            };
            // A special's text follows the label rule (D710), which decodes its references; a
            // terminal's or nonterminal's is as written.
            let value = |c: &str| string_value(Notation::Ir, c);
            let text = if ty == Ty::Special {
                value(&self.raw_at(Some(s)))
            } else {
                self.written(s, value)
            };
            return Ok(leaf(ty, text, self.span(kw, close)));
        }
        if matches!(k, t::KW_OPTIONAL | t::KW_ONE_OR_MORE | t::KW_ZERO_OR_MORE) {
            let inner = self.nested(at, Self::ir_expression)?;
            let close = self.expect(t::RPAREN)?;
            let range = self.span(kw, close);
            let d = if k == t::KW_OPTIONAL {
                optional(inner, range)
            } else {
                let min = if k == t::KW_ONE_OR_MORE { 1.0 } else { 0.0 };
                repetition(inner, min, f64::INFINITY, range)
            };
            return self.deep(d);
        }
        let items = self.nested(at, Self::ir_list)?;
        let close = self.expect(t::RPAREN)?;
        let range = self.span(kw, close);
        let ty = if k == t::KW_SEQUENCE {
            Ty::Sequence
        } else {
            Ty::Choice
        };
        let d = list(ty, items, Some(range));
        self.deep(d)
    }

    fn ir_list(&mut self) -> R<Vec<Draft>> {
        let mut items = vec![self.ir_expression()?];
        while self.kind() == t::COMMA {
            self.i += 1;
            items.push(self.ir_expression()?);
        }
        Ok(items)
    }

    // ---- EBNF --------------------------------------------------------------------------------

    fn ebnf_choice(&mut self) -> R<Draft> {
        let mut items = vec![self.ebnf_sequence()?];
        while self.kind() == t::PIPE {
            self.i += 1;
            items.push(self.ebnf_sequence()?);
        }
        let d = list(Ty::Choice, items, None);
        self.deep(d)
    }

    fn ebnf_sequence(&mut self) -> R<Draft> {
        let mut items = vec![self.ebnf_term()?];
        loop {
            let k = self.kind();
            if k == t::COMMA {
                self.i += 1;
                items.push(self.ebnf_term()?);
            } else if EBNF_PRIMARY.contains(&k) && !self.starts_rule() {
                items.push(self.ebnf_term()?);
            } else {
                break;
            }
        }
        let d = list(Ty::Sequence, items, None);
        self.deep(d)
    }

    fn ebnf_term(&mut self) -> R<Draft> {
        let start = self.range().0;
        let mut d = self.ebnf_primary()?;
        loop {
            let k = self.kind();
            if !matches!(k, t::QUESTION | t::STAR | t::PLUS | t::MINUS) {
                return Ok(d);
            }
            let op = self.range();
            self.i += 1;
            if k == t::MINUS {
                let except = self.ebnf_primary()?;
                let range = (start, self.range_at(self.i.checked_sub(1)).1);
                d = list(
                    Ty::Sequence,
                    vec![d, leaf(Ty::Terminal, "-".into(), op), except],
                    Some(range),
                );
            } else {
                let range = (start, op.1);
                d = if k == t::QUESTION {
                    optional(d, range)
                } else {
                    let min = if k == t::PLUS { 1.0 } else { 0.0 };
                    repetition(d, min, f64::INFINITY, range)
                };
            }
            d = self.deep(d)?;
        }
    }

    /// A string, name or special at `j`; kept out of the recursive frames.
    #[inline(never)]
    fn ebnf_leaf(&mut self, k: u16, j: usize, range: Span) -> Option<Draft> {
        let (ty, text) = match k {
            t::STRING => (
                Ty::Terminal,
                self.written(j, |c| string_value(Notation::Ebnf, c)),
            ),
            t::ID => (Ty::Nonterminal, self.written_name(j)),
            t::SPECIAL => (Ty::Special, special_value(&self.raw_at(Some(j)))),
            _ => return None,
        };
        self.i += 1;
        Some(leaf(ty, text, range))
    }

    fn ebnf_primary(&mut self) -> R<Draft> {
        self.start_element(EBNF_PRIMARY)?;
        let k = self.kind();
        let j = self.i;
        let range = self.range();
        if let Some(d) = self.ebnf_leaf(k, j, range) {
            return Ok(d);
        }
        let closer = match k {
            t::LPAREN => t::RPAREN,
            t::LBRACKET => t::RBRACKET,
            t::LBRACE => t::RBRACE,
            _ => return self.fail(EBNF_PRIMARY, None, None),
        };
        self.i += 1;
        let inner = self.nested(range, Self::ebnf_choice)?;
        let close = self.expect(closer)?;
        if k == t::LPAREN {
            return Ok(inner);
        }
        let whole = self.span(j, close);
        let d = if k == t::LBRACKET {
            optional(inner, whole)
        } else {
            repetition(inner, 0.0, f64::INFINITY, whole)
        };
        self.deep(d)
    }

    // ---- ABNF --------------------------------------------------------------------------------

    fn abnf_alternation(&mut self) -> R<Draft> {
        let mut items = vec![self.abnf_concatenation()?];
        while self.kind() == t::SLASH {
            self.i += 1;
            items.push(self.abnf_concatenation()?);
        }
        let d = list(Ty::Choice, items, None);
        self.deep(d)
    }

    fn abnf_concatenation(&mut self) -> R<Draft> {
        let mut items = vec![self.abnf_element()?];
        loop {
            if !ABNF_ELEMENT.contains(&self.kind()) || self.starts_rule() {
                break;
            }
            items.push(self.abnf_element()?);
        }
        let d = list(Ty::Sequence, items, None);
        self.deep(d)
    }

    fn abnf_element(&mut self) -> R<Draft> {
        self.start_element(ABNF_ELEMENT)?;
        if !matches!(self.kind(), t::REPEAT | t::EXACT_REPEAT) {
            return self.abnf_primary();
        }
        let r = self.i;
        self.i += 1;
        let inner = self.abnf_primary()?;
        let (min, max) = repeat_bounds(&self.raw_at(Some(r)));
        let range = self.span(r, self.i - 1);
        let d = if min == 0.0 && max == 1.0 {
            optional(inner, range)
        } else {
            repetition(inner, min, max, range)
        };
        self.deep(d)
    }

    fn abnf_primary(&mut self) -> R<Draft> {
        self.start_element(ABNF_PRIMARY)?;
        let k = self.kind();
        let j = self.i;
        let range = self.range();
        if k == t::STRING || k == t::NUM_VAL {
            self.i += 1;
            let text = if k == t::STRING {
                self.written(j, |c| string_value(Notation::Abnf, c))
            } else {
                self.written_name(j)
            };
            return Ok(leaf(Ty::Terminal, text, range));
        }
        if k == t::ID {
            self.i += 1;
            return Ok(leaf(Ty::Nonterminal, self.written_name(j), range));
        }
        if k != t::LPAREN && k != t::LBRACKET {
            return self.fail(ABNF_PRIMARY, None, None);
        }
        self.i += 1;
        let inner = self.nested(range, Self::abnf_alternation)?;
        let close = self.expect(if k == t::LPAREN {
            t::RPAREN
        } else {
            t::RBRACKET
        })?;
        if k == t::LPAREN {
            return Ok(inner);
        }
        let d = optional(inner, self.span(j, close));
        self.deep(d)
    }

    // ---- PEG ---------------------------------------------------------------------------------

    fn peg_choice(&mut self) -> R<Draft> {
        let mut items = vec![self.peg_sequence()?];
        while self.kind() == t::SLASH {
            self.i += 1;
            items.push(self.peg_sequence()?);
        }
        let d = list(Ty::Choice, items, None);
        self.deep(d)
    }

    fn peg_sequence(&mut self) -> R<Draft> {
        let mut items = vec![self.peg_prefix()?];
        loop {
            if !PEG_PREFIX.contains(&self.kind()) || self.starts_rule() {
                break;
            }
            items.push(self.peg_prefix()?);
        }
        let d = list(Ty::Sequence, items, None);
        self.deep(d)
    }

    fn peg_prefix(&mut self) -> R<Draft> {
        self.start_element(PEG_PREFIX)?;
        let k = self.kind();
        if k != t::AMP && k != t::BANG {
            return self.peg_suffix();
        }
        let op = self.range();
        self.i += 1;
        let inner = self.peg_suffix()?;
        let label = match inner.ty {
            Ty::Terminal => format!("\"{}\"", inner.text),
            Ty::Nonterminal | Ty::Special => inner.text.clone(),
            _ => "(...)".into(),
        };
        let text = format!("{}{label}", if k == t::AMP { '&' } else { '!' });
        let end = self.range_at(self.i.checked_sub(1)).1;
        Ok(literal_special(text, (op.0, end)))
    }

    fn peg_suffix(&mut self) -> R<Draft> {
        let start = self.range().0;
        let inner = self.peg_primary()?;
        let k = self.kind();
        if !matches!(k, t::QUESTION | t::STAR | t::PLUS) {
            return Ok(inner);
        }
        let range = (start, self.range().1);
        self.i += 1;
        let d = if k == t::QUESTION {
            optional(inner, range)
        } else {
            let min = if k == t::PLUS { 1.0 } else { 0.0 };
            repetition(inner, min, f64::INFINITY, range)
        };
        self.deep(d)
    }

    fn peg_primary(&mut self) -> R<Draft> {
        self.start_element(PEG_PRIMARY)?;
        let k = self.kind();
        let j = self.i;
        let range = self.range();
        match k {
            t::STRING => {
                self.i += 1;
                let text = self.written(j, |c| string_value(Notation::Peg, c));
                Ok(leaf(Ty::Terminal, text, range))
            }
            t::ID => {
                self.i += 1;
                Ok(leaf(Ty::Nonterminal, self.written_name(j), range))
            }
            t::DOT => {
                self.i += 1;
                Ok(literal_special(".".into(), range))
            }
            t::LPAREN => {
                self.i += 1;
                let inner = self.nested(range, Self::peg_choice)?;
                self.expect(t::RPAREN)?;
                Ok(inner)
            }
            _ => self.fail(PEG_PRIMARY, None, None),
        }
    }
}

const IR_EXPRESSION: &[u16] = &[
    t::KW_SEQUENCE,
    t::KW_CHOICE,
    t::KW_OPTIONAL,
    t::KW_ONE_OR_MORE,
    t::KW_ZERO_OR_MORE,
    t::KW_TERMINAL,
    t::KW_NONTERMINAL,
    t::KW_SPECIAL,
];
const EBNF_PRIMARY: &[u16] = &[
    t::STRING,
    t::ID,
    t::SPECIAL,
    t::LPAREN,
    t::LBRACKET,
    t::LBRACE,
];
const ABNF_PRIMARY: &[u16] = &[t::STRING, t::NUM_VAL, t::ID, t::LPAREN, t::LBRACKET];
const ABNF_ELEMENT: &[u16] = &[
    t::REPEAT,
    t::EXACT_REPEAT,
    t::STRING,
    t::NUM_VAL,
    t::ID,
    t::LPAREN,
    t::LBRACKET,
];
const PEG_PRIMARY: &[u16] = &[t::STRING, t::ID, t::LPAREN, t::DOT];
const PEG_PREFIX: &[u16] = &[t::AMP, t::BANG, t::STRING, t::ID, t::LPAREN, t::DOT];
