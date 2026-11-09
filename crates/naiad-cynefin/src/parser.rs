// Ported from @mermaid-js/parser 2.0.1, `src/language/cynefin/cynefin.langium` (as its
// generated grammar has it) and the common value converter, and from mermaid 12.3.0,
// `src/diagrams/cynefin/cynefinParser.ts`, `cynefinDb.ts` (`setDomains`, `setTransitions`),
// `cynefinDetector.ts` and `src/diagrams/common/populateCommonDb.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The cynefin parser. Mermaid 12 parses with Langium; any lexer or parser error fails the
//! diagram. The DB keeps one block per domain (a later block replaces an earlier one's items)
//! and drops transitions from a domain to itself.

use naiad_core::preprocess::{Preprocessed, diagram_start, is_space, preprocess};
use naiad_core::v12::langium::{Common, common_value, convert_string};
use naiad_core::v12::{Cleaned, clean, drop_continuation_indents, encode_entities};
use naiad_core::{Diagnostic, Range};
use naiad_marked::html::purify;

use crate::lexer::{Kind, Token, lex};
use crate::model::{CynefinModel, Domain, DomainName, Transition};

/// Whether `src` is a cynefin diagram, as v12's detector sees it
/// (`/^\s*cynefin-beta(?:\s|:|$)/`).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..]
        .strip_prefix("cynefin-beta")
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(':') || rest.starts_with(is_space))
}

fn describe(kind: Kind) -> &'static str {
    match kind {
        Kind::Header => "`cynefin-beta`",
        Kind::HeaderColon => "`cynefin-beta:`",
        Kind::Arrow => "`-->`",
        Kind::Colon => "`:`",
        Kind::Domain => "a domain",
        Kind::AccDescr => "`accDescr`",
        Kind::AccTitle => "`accTitle`",
        Kind::Title => "`title`",
        Kind::Str => "a string",
        Kind::Newline => "a line break",
        Kind::Eof => "the end of the text",
    }
}

struct Parser<'a> {
    text: &'a str,
    tokens: Vec<Token>,
    at: usize,
    cleaned: &'a Cleaned,
}

/// What the grammar reads, before the DB keeps it.
#[derive(Default)]
struct Ast {
    title: Option<String>,
    acc_title: Option<String>,
    acc_descr: Option<String>,
    domains: Vec<Domain>,
    transitions: Vec<(Transition, Range)>,
}

impl Parser<'_> {
    fn range(&self, t: &Token) -> Range {
        self.cleaned.range(t.span.0, t.span.1)
    }

    fn peek(&self) -> Token {
        self.tokens[self.at.min(self.tokens.len() - 1)]
    }

    fn peek2(&self) -> Token {
        self.tokens[(self.at + 1).min(self.tokens.len() - 1)]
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

    fn expect(&mut self, kind: Kind, what: &str) -> Result<Token, Diagnostic> {
        let t = self.peek();
        if t.kind == kind {
            Ok(self.bump())
        } else {
            Err(self.unexpected(&t, what))
        }
    }

    fn newlines(&mut self) {
        while self.peek().kind == Kind::Newline {
            self.bump();
        }
    }

    fn domain(&mut self) -> Result<DomainName, Diagnostic> {
        let t = self.expect(Kind::Domain, "a domain")?;
        Ok(DomainName::parse(self.image(&t)).expect("a DOMAIN_NAME token"))
    }

    /// `EOL: NEWLINE+ | EOF`.
    fn eol(&mut self) -> Result<(), Diagnostic> {
        let t = self.peek();
        match t.kind {
            Kind::Newline => {
                self.newlines();
                Ok(())
            }
            Kind::Eof => Ok(()),
            _ => Err(self.unexpected(&t, "the end of the line")),
        }
    }

    /// `Cynefin: NEWLINE* ('cynefin-beta' | 'cynefin-beta:') NEWLINE*
    /// (TitleAndAccessibilities | DomainBlock | Transition | NEWLINE)*`.
    fn cynefin(&mut self, ast: &mut Ast) -> Result<(), Diagnostic> {
        self.newlines();
        let t = self.peek();
        if !matches!(t.kind, Kind::Header | Kind::HeaderColon) {
            return Err(self.unexpected(&t, "`cynefin-beta`"));
        }
        self.bump();
        loop {
            let t = self.peek();
            match t.kind {
                Kind::Eof => return Ok(()),
                Kind::Newline => {
                    self.bump();
                }
                Kind::Title | Kind::AccTitle | Kind::AccDescr => {
                    self.bump();
                    let (common, slot) = match t.kind {
                        Kind::Title => (Common::Title, &mut ast.title),
                        Kind::AccTitle => (Common::AccTitle, &mut ast.acc_title),
                        _ => (Common::AccDescr, &mut ast.acc_descr),
                    };
                    *slot = Some(common_value(common, &self.text[t.span.0..t.span.1]));
                    self.eol()?;
                }
                // `Transition: from=DOMAIN_NAME '-->' to=DOMAIN_NAME (':' label=STRING)? EOL`.
                Kind::Domain if self.peek2().kind == Kind::Arrow => {
                    let from = self.domain()?;
                    self.bump();
                    let to = self.domain()?;
                    let mut end = self.tokens[self.at - 1].span.1;
                    let mut label = None;
                    if self.peek().kind == Kind::Colon {
                        self.bump();
                        let s = self.expect(Kind::Str, "a quoted string")?;
                        end = s.span.1;
                        label = Some(convert_string(self.image(&s)));
                    }
                    let range = self.cleaned.range(t.span.0, end);
                    self.eol()?;
                    ast.transitions.push((
                        Transition {
                            from,
                            to,
                            // `t.label || undefined`.
                            label: label.filter(|l| !l.is_empty()),
                        },
                        range,
                    ));
                }
                // `DomainBlock: domain=DOMAIN_NAME NEWLINE* (items+=STRING NEWLINE*)*`.
                Kind::Domain => {
                    let name = self.domain()?;
                    self.newlines();
                    let mut items = Vec::new();
                    while self.peek().kind == Kind::Str {
                        let s = self.bump();
                        items.push(convert_string(self.image(&s)));
                        self.newlines();
                    }
                    ast.domains.push(Domain { name, items });
                }
                _ => {
                    return Err(self.unexpected(
                        &t,
                        "a domain, a transition, `title`, `accTitle` or `accDescr`",
                    ));
                }
            }
        }
    }
}

/// Parses a cynefin diagram. Problems are error diagnostics, and self-loops are
/// `CYNEFIN_SELF_LOOP` warnings; the model is `None` when there is an error. Without `pre`, the
/// source is preprocessed here and the preprocessor's diagnostics come first.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (Option<CynefinModel>, Vec<Diagnostic>) {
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
    // v12 parses `encodeEntities(cleaned) + "\n"`.
    let mut cleaned = encode_entities(&clean(src, pre));
    let end = cleaned.at(usize::MAX);
    cleaned.text.push('\n');
    cleaned.origin.pop();
    cleaned.origin.extend([end, end]);
    let text = cleaned.text.clone();
    let tokens = match lex(&text) {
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
        text: &text,
        tokens,
        at: 0,
        cleaned: &cleaned,
    };
    let mut ast = Ast::default();
    if let Err(d) = p.cynefin(&mut ast) {
        diagnostics.push(d);
        return (None, diagnostics);
    }
    let mut model = CynefinModel::default();
    // The front matter's title, then what `populateCommonDb` sets (what is not empty).
    if let Some(title) = pre.front_matter.as_ref().and_then(|fm| fm.title.as_ref()) {
        model.title = purify(title);
    }
    if let Some(d) = ast.acc_descr.filter(|s| !s.is_empty()) {
        model.acc_descr = drop_continuation_indents(&purify(&d));
    }
    if let Some(t) = ast.acc_title.filter(|s| !s.is_empty()) {
        model.acc_title = purify(&t).trim_start_matches(is_space).to_owned();
    }
    if let Some(t) = ast.title.filter(|s| !s.is_empty()) {
        model.title = purify(&t);
    }
    // `setDomains`: a map from the domain to its block, so a later block replaces an earlier
    // one and keeps its place.
    for d in ast.domains {
        match model.domains.iter_mut().find(|k| k.name == d.name) {
            Some(kept) => *kept = d,
            None => model.domains.push(d),
        }
    }
    for (t, range) in ast.transitions {
        if t.from == t.to {
            diagnostics.push(Diagnostic::warning(
                "CYNEFIN_SELF_LOOP",
                format!(
                    "A transition from {} to itself is not drawn.",
                    t.from.as_str()
                ),
                range,
            ));
        } else {
            model.transitions.push(t);
        }
    }
    (Some(model), diagnostics)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses() {
        let (m, d) = parse(
            "cynefin-beta\ncomplex \"a\"\n\"b\"\ncomplex --> complex\nclear --> chaotic : \"x\"\n",
            None,
        );
        let m = m.unwrap();
        assert_eq!(m.domains[0].items, ["a", "b"]);
        assert_eq!(m.transitions.len(), 1);
        assert_eq!(m.transitions[0].label.as_deref(), Some("x"));
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].code, "CYNEFIN_SELF_LOOP");
    }

    #[test]
    fn errors() {
        for (src, code) in [
            ("cynefin-beta\nsimple", "UNEXPECTED_CHARACTER"),
            ("cynefin-beta\ncomplex -->", "UNEXPECTED"),
            ("cynefin-beta\ncomplex --> clear \"x\"", "UNEXPECTED"),
            ("cynefin-beta\ncynefin-beta", "UNEXPECTED"),
            ("complex", "UNEXPECTED"),
        ] {
            let (m, d) = parse(src, None);
            assert!(m.is_none(), "{src}");
            assert_eq!(d.last().unwrap().code, code, "{src}");
            for d in d {
                assert!(d.range.end <= src.len(), "{d:?}");
            }
        }
    }
}
