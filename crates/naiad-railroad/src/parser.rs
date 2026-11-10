// Ported from @mermaid-js/parser 2.0.1, the railroad grammars (`src/language/railroad*/*.langium`,
// as their generated grammars have them) and value converters
// (`src/language/railroad*/valueConverter.ts`), and from mermaid 12.3.0,
// `src/diagrams/railroad/parser/{railroad,ebnf,abnf,peg}Parser.ts`, the four detectors,
// `railroadDb.ts` and `src/diagrams/common/populateCommonDb.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The railroad parsers. Mermaid 12 parses each dialect with Langium and fails the diagram on
//! any lexer or parser error; each parser then turns its syntax tree into the shared rule
//! model (a one-element sequence or choice is its element), and the DB sanitizes every text.

use naiad_core::preprocess::{Preprocessed, diagram_start, is_space, js_trim, preprocess};
use naiad_core::v12::langium::{Common, common_value};
use naiad_core::v12::{Cleaned, clean, drop_continuation_indents, encode_entities};
use naiad_core::{Diagnostic, Range};
use naiad_marked::html::purify;

use crate::lexer::{Dialect, Kind, Token, lex};
use crate::model::{Expr, RailroadModel, Rule};

/// The deepest an expression may nest (groups, and EBNF's postfix operators). Mermaid 12 has
/// no limit; deeper input fails with `DEPTH_LIMIT`.
pub const DEPTH_LIMIT: usize = 100;

/// The most expressions a diagram may have. Mermaid 12 has no limit; more fail with
/// `NODE_LIMIT`.
pub const NODE_LIMIT: usize = 10_000;

/// The dialect of `src`, as v12's detectors see it (`/^\s*railroad-beta/i`, then the EBNF,
/// ABNF and PEG keywords), or `None` when it is not a railroad diagram.
pub fn detect(src: &str, pre: &Preprocessed) -> Option<Dialect> {
    let rest = &src[diagram_start(src, pre)..];
    [
        Dialect::Railroad,
        Dialect::Ebnf,
        Dialect::Abnf,
        Dialect::Peg,
    ]
    .into_iter()
    .find(|d| {
        rest.get(..d.keyword().len())
            .is_some_and(|s| s.eq_ignore_ascii_case(d.keyword()))
    })
}

fn describe(kind: Kind) -> String {
    match kind {
        Kind::Header => "the diagram keyword".to_owned(),
        Kind::Keyword(k) => format!("`{k}`"),
        Kind::Title => "`title`".to_owned(),
        Kind::AccTitle => "`accTitle`".to_owned(),
        Kind::AccDescr => "`accDescr`".to_owned(),
        Kind::Id => "a name".to_owned(),
        Kind::Str => "a string".to_owned(),
        Kind::Special => "a special sequence".to_owned(),
        Kind::NumVal => "a numeric value".to_owned(),
        Kind::Repeat | Kind::ExactRepeat => "a repetition".to_owned(),
        Kind::Eof => "the end of the text".to_owned(),
    }
}

/// The rules' `decodeEscapedString`: the quotes dropped, `\n`, `\r` and `\t` read, and any
/// other escaped character kept as it is.
fn decode_escaped(image: &str) -> String {
    let inner = image.get(1..image.len().saturating_sub(1)).unwrap_or("");
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\'
            && let Some(e) = chars.next()
        {
            out.push(match e {
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                other => other,
            });
            continue;
        }
        out.push(c);
    }
    out
}

/// What the grammar reads, before `populateDb` applies it.
#[derive(Default)]
struct Ast {
    title: Option<String>,
    acc_title: Option<String>,
    acc_descr: Option<String>,
    rules: Vec<Rule>,
}

struct Parser<'a> {
    dialect: Dialect,
    text: &'a str,
    tokens: Vec<Token>,
    at: usize,
    cleaned: &'a Cleaned,
    depth: usize,
    nodes: usize,
}

type Res<T> = Result<T, Diagnostic>;

impl Parser<'_> {
    fn range(&self, t: &Token) -> Range {
        self.cleaned.range(t.span.0, t.span.1)
    }

    fn peek(&self) -> Token {
        self.tokens[self.at.min(self.tokens.len() - 1)]
    }

    fn bump(&mut self) -> Token {
        let t = self.peek();
        if t.kind != Kind::Eof {
            self.at += 1;
        }
        t
    }

    fn image(&self, t: &Token) -> &str {
        &self.text[t.span.0..t.span.1]
    }

    fn unexpected(&self, t: &Token, expected: &str) -> Diagnostic {
        Diagnostic::error(
            "UNEXPECTED",
            format!("Expected {expected}, found {}.", describe(t.kind)),
            self.range(t),
        )
    }

    fn expect(&mut self, kind: Kind) -> Res<Token> {
        let t = self.peek();
        if t.kind == kind {
            Ok(self.bump())
        } else {
            Err(self.unexpected(&t, &describe(kind)))
        }
    }

    fn eat(&mut self, kw: &'static str) -> bool {
        let hit = self.peek().kind == Kind::Keyword(kw);
        if hit {
            self.bump();
        }
        hit
    }

    fn is(&self, kw: &'static str) -> bool {
        self.peek().kind == Kind::Keyword(kw)
    }

    /// Counts an expression against [`NODE_LIMIT`].
    fn node(&mut self, e: Expr) -> Res<Expr> {
        self.nodes += 1;
        if self.nodes > NODE_LIMIT {
            let t = self.peek();
            return Err(Diagnostic::error(
                "NODE_LIMIT",
                format!("A railroad diagram has at most {NODE_LIMIT} expressions."),
                self.range(&t),
            ));
        }
        Ok(e)
    }

    /// Enters `extra` levels of nesting, failing past [`DEPTH_LIMIT`].
    fn enter(&mut self, extra: usize) -> Res<()> {
        self.depth += extra;
        if self.depth > DEPTH_LIMIT {
            let t = self.peek();
            return Err(Diagnostic::error(
                "DEPTH_LIMIT",
                format!("Railroad expressions nest at most {DEPTH_LIMIT} deep."),
                self.range(&t),
            ));
        }
        Ok(())
    }

    /// `<keyword> (title=TITLE | accTitle=ACC_TITLE | accDescr=ACC_DESCR)* rules+=Rule*`.
    fn diagram(&mut self, ast: &mut Ast) -> Res<()> {
        self.expect(Kind::Header)?;
        loop {
            let t = self.peek();
            let (common, slot) = match t.kind {
                Kind::Title => (Common::Title, &mut ast.title),
                Kind::AccTitle => (Common::AccTitle, &mut ast.acc_title),
                Kind::AccDescr => (Common::AccDescr, &mut ast.acc_descr),
                _ => break,
            };
            self.bump();
            let mut value = common_value(common, &self.text[t.span.0..t.span.1]);
            if common == Common::Title {
                value = self.title_value(value);
            }
            *slot = Some(value);
        }
        while self.peek().kind == Kind::Id {
            let rule = self.rule()?;
            ast.rules.push(rule);
        }
        self.expect(Kind::Eof)?;
        Ok(())
    }

    /// The dialects' `TITLE` converter: a quoted title loses its quotes (and, but in ABNF, has
    /// its escapes read).
    fn title_value(&self, value: String) -> String {
        let t = js_trim(&value);
        // A lone quote mark starts and ends with a quote too.
        let quoted =
            (t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\''));
        if !quoted {
            return value;
        }
        match self.dialect {
            Dialect::Abnf => t.get(1..t.len() - 1).unwrap_or("").to_owned(),
            _ => decode_escaped(t),
        }
    }

    fn rule(&mut self) -> Res<Rule> {
        let name = self.expect(Kind::Id)?;
        let name = self.image(&name).to_owned();
        let definition = match self.dialect {
            Dialect::Railroad => {
                self.expect(Kind::Keyword("="))?;
                self.railroad()?
            }
            Dialect::Ebnf => {
                if !self.eat("=") && !self.eat("::=") {
                    let t = self.peek();
                    return Err(self.unexpected(&t, "`=` or `::=`"));
                }
                self.ebnf_choice()?
            }
            Dialect::Abnf => {
                self.expect(Kind::Keyword("="))?;
                self.abnf_alternation()?
            }
            Dialect::Peg => {
                self.expect(Kind::Keyword("<-"))?;
                self.peg_choice()?
            }
        };
        self.expect(Kind::Keyword(";"))?;
        Ok(Rule { name, definition })
    }

    fn string(&mut self) -> Res<String> {
        let t = self.expect(Kind::Str)?;
        Ok(decode_escaped(self.image(&t)))
    }

    /// `RailroadExpression`: a `sequence(…)`, `choice(…)`, `optional(…)`, `oneOrMore(…)`,
    /// `zeroOrMore(…)`, `terminal("…")`, `nonterminal("…")` or `special("…")`.
    fn railroad(&mut self) -> Res<Expr> {
        let t = self.peek();
        let Kind::Keyword(kw) = t.kind else {
            return Err(self.unexpected(&t, "an expression"));
        };
        let e = match kw {
            "sequence" | "choice" | "optional" | "oneOrMore" | "zeroOrMore" => {
                self.bump();
                self.expect(Kind::Keyword("("))?;
                self.enter(1)?;
                let mut items = vec![self.railroad()?];
                if matches!(kw, "sequence" | "choice") {
                    while self.eat(",") {
                        items.push(self.railroad()?);
                    }
                }
                self.depth -= 1;
                self.expect(Kind::Keyword(")"))?;
                let one = |items: &mut Vec<Expr>| {
                    Box::new(items.pop().unwrap_or(Expr::Sequence {
                        elements: Vec::new(),
                    }))
                };
                match kw {
                    "sequence" if items.len() == 1 => return Ok(items.remove(0)),
                    "choice" if items.len() == 1 => return Ok(items.remove(0)),
                    "sequence" => Expr::Sequence { elements: items },
                    "choice" => Expr::Choice {
                        alternatives: items,
                    },
                    "optional" => Expr::Optional {
                        element: one(&mut items),
                    },
                    "oneOrMore" => Expr::Repetition {
                        element: one(&mut items),
                        min: 1.0,
                        max: None,
                    },
                    _ => Expr::Repetition {
                        element: one(&mut items),
                        min: 0.0,
                        max: None,
                    },
                }
            }
            "terminal" | "nonterminal" | "special" => {
                self.bump();
                self.expect(Kind::Keyword("("))?;
                let s = self.string()?;
                self.expect(Kind::Keyword(")"))?;
                match kw {
                    "terminal" => Expr::Terminal { value: s },
                    "nonterminal" => Expr::NonTerminal { name: s },
                    _ => Expr::Special { text: s },
                }
            }
            _ => return Err(self.unexpected(&t, "an expression")),
        };
        self.node(e)
    }

    /// One alternative, or a choice of several.
    fn choice(&mut self, mut alternatives: Vec<Expr>) -> Res<Expr> {
        if alternatives.len() == 1 {
            return Ok(alternatives.remove(0));
        }
        self.node(Expr::Choice { alternatives })
    }

    /// One element, or a sequence of several.
    fn sequence(&mut self, mut elements: Vec<Expr>) -> Res<Expr> {
        if elements.len() == 1 {
            return Ok(elements.remove(0));
        }
        self.node(Expr::Sequence { elements })
    }

    /// `EbnfChoice: EbnfSequence ("|" EbnfSequence)*`.
    fn ebnf_choice(&mut self) -> Res<Expr> {
        let mut alternatives = vec![self.ebnf_sequence()?];
        while self.eat("|") {
            alternatives.push(self.ebnf_sequence()?);
        }
        self.choice(alternatives)
    }

    fn ebnf_starts_term(&self) -> bool {
        matches!(self.peek().kind, Kind::Str | Kind::Special | Kind::Id)
            || self.is("(")
            || self.is("[")
            || self.is("{")
    }

    /// `EbnfSequence: EbnfTerm (","? EbnfTerm)*`.
    fn ebnf_sequence(&mut self) -> Res<Expr> {
        let mut elements = vec![self.ebnf_term()?];
        loop {
            if !self.eat(",") && !self.ebnf_starts_term() {
                break;
            }
            elements.push(self.ebnf_term()?);
        }
        self.sequence(elements)
    }

    /// `EbnfTerm: EbnfPrimary EbnfPostfix*`, each postfix wrapping what comes before it.
    fn ebnf_term(&mut self) -> Res<Expr> {
        let mut e = self.ebnf_primary()?;
        let mut wrapped = 0;
        loop {
            let next = if self.eat("?") {
                Expr::Optional {
                    element: Box::new(e),
                }
            } else if self.eat("*") {
                Expr::Repetition {
                    element: Box::new(e),
                    min: 0.0,
                    max: None,
                }
            } else if self.eat("+") {
                Expr::Repetition {
                    element: Box::new(e),
                    min: 1.0,
                    max: None,
                }
            } else if self.eat("-") {
                let except = self.ebnf_primary()?;
                let minus = self.node(Expr::Terminal {
                    value: "-".to_owned(),
                })?;
                Expr::Sequence {
                    elements: vec![e, minus, except],
                }
            } else {
                break;
            };
            self.enter(1)?;
            wrapped += 1;
            e = self.node(next)?;
        }
        self.depth -= wrapped;
        Ok(e)
    }

    /// `EbnfPrimary`: a string, a special sequence, a name, or `(…)`, `[…]`, `{…}`.
    fn ebnf_primary(&mut self) -> Res<Expr> {
        let t = self.peek();
        let e = match t.kind {
            Kind::Str => {
                self.bump();
                Expr::Terminal {
                    value: decode_escaped(self.image(&t)),
                }
            }
            Kind::Special => {
                self.bump();
                let image = self.image(&t);
                Expr::Special {
                    text: js_trim(&image[1..image.len() - 1]).to_owned(),
                }
            }
            Kind::Id => {
                self.bump();
                Expr::NonTerminal {
                    name: self.image(&t).to_owned(),
                }
            }
            Kind::Keyword(open @ ("(" | "[" | "{")) => {
                self.bump();
                self.enter(1)?;
                let inner = self.ebnf_choice()?;
                self.depth -= 1;
                let close = match open {
                    "(" => ")",
                    "[" => "]",
                    _ => "}",
                };
                self.expect(Kind::Keyword(close))?;
                match open {
                    "(" => return Ok(inner),
                    "[" => Expr::Optional {
                        element: Box::new(inner),
                    },
                    _ => Expr::Repetition {
                        element: Box::new(inner),
                        min: 0.0,
                        max: None,
                    },
                }
            }
            _ => return Err(self.unexpected(&t, "a term")),
        };
        self.node(e)
    }

    /// `AbnfAlternation: AbnfConcatenation ("/" AbnfConcatenation)*`.
    fn abnf_alternation(&mut self) -> Res<Expr> {
        let mut alternatives = vec![self.abnf_concatenation()?];
        while self.eat("/") {
            alternatives.push(self.abnf_concatenation()?);
        }
        self.choice(alternatives)
    }

    /// `AbnfConcatenation: AbnfElement+`.
    fn abnf_concatenation(&mut self) -> Res<Expr> {
        let mut elements = vec![self.abnf_element()?];
        while matches!(
            self.peek().kind,
            Kind::Repeat | Kind::ExactRepeat | Kind::Str | Kind::NumVal | Kind::Id
        ) || self.is("(")
            || self.is("[")
        {
            elements.push(self.abnf_element()?);
        }
        self.sequence(elements)
    }

    /// `AbnfElement: (ABNF_REPEAT | ABNF_EXACT_REPEAT)? AbnfPrimary`. `*1` (at most once) is
    /// an optional; any other repeat a repetition.
    fn abnf_element(&mut self) -> Res<Expr> {
        let t = self.peek();
        let repeat = match t.kind {
            Kind::Repeat | Kind::ExactRepeat => {
                self.bump();
                Some(self.image(&t).to_owned())
            }
            _ => None,
        };
        let inner = self.abnf_primary()?;
        let Some(repeat) = repeat else {
            return Ok(inner);
        };
        // `parseInt` of the digits on either side of `*`.
        let int = |s: &str| s.parse::<f64>().unwrap_or(f64::INFINITY);
        let (min, max) = match repeat.split_once('*') {
            Some((lo, hi)) => (
                if lo.is_empty() { 0.0 } else { int(lo) },
                if hi.is_empty() { None } else { Some(int(hi)) },
            ),
            None => (int(&repeat), Some(int(&repeat))),
        };
        let e = if min == 0.0 && max == Some(1.0) {
            Expr::Optional {
                element: Box::new(inner),
            }
        } else {
            Expr::Repetition {
                element: Box::new(inner),
                min,
                max,
            }
        };
        self.node(e)
    }

    /// `AbnfPrimary`: a string, a numeric value, a rule name, or `(…)`, `[…]`.
    fn abnf_primary(&mut self) -> Res<Expr> {
        let t = self.peek();
        let e = match t.kind {
            Kind::Str => {
                self.bump();
                let image = self.image(&t);
                Expr::Terminal {
                    value: image[1..image.len() - 1].to_owned(),
                }
            }
            Kind::NumVal => {
                self.bump();
                Expr::Terminal {
                    value: self.image(&t).to_owned(),
                }
            }
            Kind::Id => {
                self.bump();
                Expr::NonTerminal {
                    name: self.image(&t).to_owned(),
                }
            }
            Kind::Keyword(open @ ("(" | "[")) => {
                self.bump();
                self.enter(1)?;
                let inner = self.abnf_alternation()?;
                self.depth -= 1;
                if open == "(" {
                    self.expect(Kind::Keyword(")"))?;
                    return Ok(inner);
                }
                self.expect(Kind::Keyword("]"))?;
                Expr::Optional {
                    element: Box::new(inner),
                }
            }
            _ => return Err(self.unexpected(&t, "an element")),
        };
        self.node(e)
    }

    /// `PegOrderedChoice: PegSequence ("/" PegSequence)*`.
    fn peg_choice(&mut self) -> Res<Expr> {
        let mut alternatives = vec![self.peg_sequence()?];
        while self.eat("/") {
            alternatives.push(self.peg_sequence()?);
        }
        self.choice(alternatives)
    }

    /// `PegSequence: PegPrefix+`.
    fn peg_sequence(&mut self) -> Res<Expr> {
        let mut elements = vec![self.peg_prefix()?];
        while matches!(self.peek().kind, Kind::Str | Kind::Id)
            || ["&", "!", "(", "."].iter().any(|k| self.is(k))
        {
            elements.push(self.peg_prefix()?);
        }
        self.sequence(elements)
    }

    /// `PegPrefix: ("&" | "!")? PegSuffix`: a lookahead is drawn as a special sequence
    /// naming what it looks for.
    fn peg_prefix(&mut self) -> Res<Expr> {
        let op = if self.eat("&") {
            Some('&')
        } else if self.eat("!") {
            Some('!')
        } else {
            None
        };
        let inner = self.peg_suffix()?;
        let Some(op) = op else {
            return Ok(inner);
        };
        let label = match &inner {
            Expr::Terminal { value } => format!("\"{value}\""),
            Expr::NonTerminal { name } => name.clone(),
            Expr::Special { text } => text.clone(),
            _ => "(...)".to_owned(),
        };
        self.node(Expr::Special {
            text: format!("{op}{label}"),
        })
    }

    /// `PegSuffix: PegPrimary ("?" | "*" | "+")?`.
    fn peg_suffix(&mut self) -> Res<Expr> {
        let inner = self.peg_primary()?;
        let e = if self.eat("?") {
            Expr::Optional {
                element: Box::new(inner),
            }
        } else if self.eat("*") {
            Expr::Repetition {
                element: Box::new(inner),
                min: 0.0,
                max: None,
            }
        } else if self.eat("+") {
            Expr::Repetition {
                element: Box::new(inner),
                min: 1.0,
                max: None,
            }
        } else {
            return Ok(inner);
        };
        self.node(e)
    }

    /// `PegPrimary`: a string, a name, `(…)` or `.`.
    fn peg_primary(&mut self) -> Res<Expr> {
        let t = self.peek();
        let e = match t.kind {
            Kind::Str => {
                self.bump();
                Expr::Terminal {
                    value: decode_escaped(self.image(&t)),
                }
            }
            Kind::Id => {
                self.bump();
                Expr::NonTerminal {
                    name: self.image(&t).to_owned(),
                }
            }
            Kind::Keyword("(") => {
                self.bump();
                self.enter(1)?;
                let inner = self.peg_choice()?;
                self.depth -= 1;
                self.expect(Kind::Keyword(")"))?;
                return Ok(inner);
            }
            Kind::Keyword(".") => {
                self.bump();
                Expr::Special {
                    text: ".".to_owned(),
                }
            }
            _ => return Err(self.unexpected(&t, "an expression")),
        };
        self.node(e)
    }
}

/// The DB's `sanitizeAstNode`: every text through `sanitizeText`.
fn sanitize(e: &mut Expr) {
    match e {
        Expr::Terminal { value } => *value = purify(value),
        Expr::NonTerminal { name } => *name = purify(name),
        Expr::Special { text } => *text = purify(text),
        Expr::Sequence { elements } => elements.iter_mut().for_each(sanitize),
        Expr::Choice { alternatives } => alternatives.iter_mut().for_each(sanitize),
        Expr::Optional { element } | Expr::Repetition { element, .. } => sanitize(element),
    }
}

/// Parses a railroad diagram of any dialect (the one [`detect`] finds; the railroad dialect
/// when none). Diagnostics are errors.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (Option<RailroadModel>, Vec<Diagnostic>) {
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
    let dialect = detect(src, pre).unwrap_or(Dialect::Railroad);
    // v12 parses `encodeEntities(cleaned) + "\n"`.
    let mut cleaned = encode_entities(&clean(src, pre));
    let end = cleaned.at(usize::MAX);
    cleaned.text.push('\n');
    cleaned.origin.pop();
    cleaned.origin.extend([end, end]);
    let text = cleaned.text.clone();
    let tokens = match lex(dialect, &text) {
        Ok(t) => t,
        Err(e) => {
            let c = text[e.at..].chars().next().unwrap_or(' ');
            diagnostics.push(Diagnostic::error(
                "UNEXPECTED_CHARACTER",
                format!("Unexpected character {c:?}."),
                cleaned.range(e.at, e.at + c.len_utf8()),
            ));
            return (None, diagnostics);
        }
    };
    let mut p = Parser {
        dialect,
        text: &text,
        tokens,
        at: 0,
        cleaned: &cleaned,
        depth: 0,
        nodes: 0,
    };
    let mut ast = Ast::default();
    if let Err(d) = p.diagram(&mut ast) {
        diagnostics.push(d);
        return (None, diagnostics);
    }
    let mut model = populate(ast);
    model.dialect = dialect;
    (Some(model), diagnostics)
}

/// `populateDb`: `populateCommonDb`, the title, and each rule through `addRule`.
fn populate(ast: Ast) -> RailroadModel {
    // The front matter's title is set before the parse, whose `clear` drops it again.
    let mut m = RailroadModel::default();
    if let Some(d) = ast.acc_descr.filter(|s| !s.is_empty()) {
        m.acc_descr = drop_continuation_indents(&purify(&d));
    }
    if let Some(t) = ast.acc_title.filter(|s| !s.is_empty()) {
        m.acc_title = purify(&t).trim_start_matches(is_space).to_owned();
    }
    if let Some(t) = ast.title.filter(|s| !s.is_empty()) {
        m.title = purify(&t);
    }
    m.rules = ast
        .rules
        .into_iter()
        .map(|mut r| {
            r.name = purify(&r.name);
            sanitize(&mut r.definition);
            r
        })
        .collect();
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(src: &str) -> Vec<Rule> {
        let (m, d) = parse(src, None);
        assert!(d.is_empty(), "{src}: {d:?}");
        m.unwrap().rules
    }

    #[test]
    fn reads_every_dialect() {
        let t = |v: &str| Expr::Terminal { value: v.into() };
        let nt = |v: &str| Expr::NonTerminal { name: v.into() };
        assert_eq!(
            rules("railroad-beta\na = sequence(terminal(\"x\\ty\"), choice(nonterminal('b')));")[0]
                .definition,
            Expr::Sequence {
                elements: vec![t("x\ty"), nt("b")]
            }
        );
        assert_eq!(
            rules("railroad-ebnf-beta\na ::= b - c , ? digit ? ;")[0].definition,
            Expr::Sequence {
                elements: vec![
                    Expr::Sequence {
                        elements: vec![nt("b"), t("-"), nt("c")]
                    },
                    Expr::Special {
                        text: "digit".into()
                    }
                ]
            }
        );
        assert_eq!(
            rules("railroad-abnf-beta\na = *1\"x\" / 2*3b ;")[0].definition,
            Expr::Choice {
                alternatives: vec![
                    Expr::Optional {
                        element: Box::new(t("x"))
                    },
                    Expr::Repetition {
                        element: Box::new(nt("b")),
                        min: 2.0,
                        max: Some(3.0)
                    }
                ]
            }
        );
        assert_eq!(
            rules("railroad-peg-beta\na <- !\"x\" . ;")[0].definition,
            Expr::Sequence {
                elements: vec![
                    Expr::Special {
                        text: "!\"x\"".into()
                    },
                    Expr::Special { text: ".".into() }
                ]
            }
        );
    }

    #[test]
    fn errors() {
        for (src, code) in [
            ("railroad-beta\na = terminal(\"x\")", "UNEXPECTED"),
            ("railroad-abnf-beta\na = b ; trailing", "UNEXPECTED"),
            ("Railroad-beta\na = terminal(\"x\");", "UNEXPECTED"),
            ("railroad-peg-beta\na <- @ ;", "UNEXPECTED_CHARACTER"),
        ] {
            let (m, d) = parse(src, None);
            assert!(m.is_none(), "{src}");
            assert_eq!(d.last().unwrap().code, code, "{src}");
        }
        let deep = format!(
            "railroad-ebnf-beta\na = {}b{} ;",
            "(".repeat(200),
            ")".repeat(200)
        );
        let (m, d) = parse(&deep, None);
        assert!(m.is_none());
        assert_eq!(d.last().unwrap().code, "DEPTH_LIMIT");
        let postfix = format!("railroad-ebnf-beta\na = b{} ;", "?".repeat(200));
        assert_eq!(parse(&postfix, None).1.last().unwrap().code, "DEPTH_LIMIT");
        let wide = format!("railroad-ebnf-beta\na = {} ;", "b ".repeat(20_000));
        assert_eq!(parse(&wide, None).1.last().unwrap().code, "NODE_LIMIT");
    }
}
