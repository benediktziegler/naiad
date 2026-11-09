// Ported from @mermaid-js/parser 2.0.1, `src/language/info/info.langium` and
// `src/language/common/common.langium`, and from mermaid 12.3.0, `src/diagrams/info/`
// (`infoParser.ts`, `infoDb.ts`, `infoDetector.ts`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The info parser. Mermaid 12 parses with Langium and keeps nothing from the parse: any lexer
//! or parser error fails the diagram, and otherwise it draws its version.

use naiad_core::Diagnostic;
use naiad_core::preprocess::{Preprocessed, diagram_start, preprocess};
use naiad_core::v12::{Cleaned, clean};

use crate::lexer::{Kind, Token, lex};
use crate::model::InfoModel;

/// Whether `src` is an info diagram, as v12's detector sees it (`/^\s*info/`).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("info")
}

fn describe(kind: Kind) -> &'static str {
    match kind {
        Kind::Info => "`info`",
        Kind::ShowInfo => "`showInfo`",
        Kind::AccDescr => "`accDescr`",
        Kind::AccTitle => "`accTitle`",
        Kind::Title => "`title`",
        Kind::Newline => "a line break",
        Kind::Eof => "the end of the text",
    }
}

struct Parser<'a> {
    tokens: Vec<Token>,
    at: usize,
    cleaned: &'a Cleaned,
}

impl Parser<'_> {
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

    fn newlines(&mut self) {
        while self.peek().kind == Kind::Newline {
            self.bump();
        }
    }

    fn unexpected(&self, t: &Token, expected: &str) -> Diagnostic {
        Diagnostic::error(
            "UNEXPECTED",
            format!("Expected {expected}, found {}.", describe(t.kind)),
            self.cleaned.range(t.span.0, t.span.1),
        )
    }

    /// `Info: NEWLINE* 'info' NEWLINE* ('showInfo' NEWLINE*)? TitleAndAccessibilities?`,
    /// then the end of the text.
    fn info(&mut self, model: &mut InfoModel) -> Result<(), Diagnostic> {
        self.newlines();
        let t = self.peek();
        if t.kind != Kind::Info {
            return Err(self.unexpected(&t, "`info`"));
        }
        self.bump();
        self.newlines();
        if self.peek().kind == Kind::ShowInfo {
            self.bump();
            model.show_info = true;
            self.newlines();
        }
        // `TitleAndAccessibilities: ((accDescr | accTitle | title) EOL)+`, with
        // `EOL: NEWLINE+ | EOF`. The values are not kept: the info DB has none.
        while matches!(
            self.peek().kind,
            Kind::AccDescr | Kind::AccTitle | Kind::Title
        ) {
            self.bump();
            let t = self.peek();
            match t.kind {
                Kind::Newline => self.newlines(),
                Kind::Eof => {}
                _ => return Err(self.unexpected(&t, "the end of the line")),
            }
        }
        let t = self.peek();
        if t.kind == Kind::Eof {
            Ok(())
        } else {
            Err(self.unexpected(&t, "the end of the text"))
        }
    }
}

/// Parses an info diagram. Problems are error diagnostics; the model is `None` when there is
/// one. Without `pre`, the source is preprocessed here and the preprocessor's diagnostics come
/// first.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (Option<InfoModel>, Vec<Diagnostic>) {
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
    let cleaned = clean(src, pre);
    // v12 hands the parser the cleaned text with a line break after it.
    let text = format!("{}\n", cleaned.text);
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
    let mut model = InfoModel::default();
    let mut p = Parser {
        tokens,
        at: 0,
        cleaned: &cleaned,
    };
    match p.info(&mut model) {
        Ok(()) => (Some(model), diagnostics),
        Err(d) => {
            diagnostics.push(d);
            (None, diagnostics)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses() {
        let (m, d) = parse("info showInfo\ntitle T\naccTitle: a\n", None);
        assert!(d.is_empty(), "{d:?}");
        assert!(m.unwrap().show_info);
        let (m, _) = parse("\n\ninfo", None);
        assert!(!m.unwrap().show_info);
    }

    #[test]
    fn errors() {
        for (src, code) in [
            ("info extra", "UNEXPECTED_CHARACTER"),
            ("information", "UNEXPECTED_CHARACTER"),
            ("info\nshowInfo\nshowInfo", "UNEXPECTED"),
            ("info\ntitle a\nshowInfo", "UNEXPECTED"),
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
