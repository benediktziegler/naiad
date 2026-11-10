// Ported from @mermaid-js/diagram-info 13.0.0-alpha.1, `src/parser/parser.ts` and
// `src/parser/detect.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Info parser: recursive descent over the lexer's significant tokens, producing an
//! [`InfoModel`] and diagnostics. The grammar is v12's `info.langium` (with `common.langium`):
//!
//! ```text
//! Info: NEWLINE* "info" NEWLINE* ("showInfo" NEWLINE*)? TitleAndAccessibilities?
//! TitleAndAccessibilities: ((ACC_DESCR | ACC_TITLE | TITLE) EOL)+
//! EOL: NEWLINE+ | EOF
//! ```
//!
//! so it accepts and rejects what v12's parser does. Unlike v12 it does not stop at the first
//! error: it reports it, skips to the next line break and carries on.
//!
//! Not ported: the typed AST, statement spans and the completion probe that upstream's
//! language services use.

use naiad_core::parser_kit::{
    KindSet, LineIndex, SourceView, SourceViewOptions, TokenStream, Utf16, cook, kind,
    significant_tokens, skip_to, source_view, string,
};
use naiad_core::preprocess::{Preprocessed, diagram_start, js_trim, preprocess};
use naiad_core::{Diagnostic, Severity};

use crate::convert::{acc_descr_value, acc_title_value, title_value};
use crate::lexer::lex;
use crate::model::InfoModel;
use crate::tokens as t;

/// Whether `src` is an info diagram, as v12's `infoDetector` saw it (`/^\s*info/`,
/// case-sensitive). `infox` is detected too, and then rejected by the parser, as in v12.
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("info")
}

const TEXT: [u16; 3] = [t::TITLE, t::ACC_TITLE, t::ACC_DESCR];
const DOC: [u16; 5] = [
    t::TITLE,
    t::ACC_TITLE,
    t::ACC_DESCR,
    kind::NEWLINE,
    kind::EOF,
];
const LINE_END: [u16; 2] = [kind::NEWLINE, kind::EOF];
/// Where recovery resumes.
const BOUNDARY: KindSet = KindSet::of(&[kind::NEWLINE, kind::EOF]);

/// Human names for what the parser expects, in table order.
const EXPECTED: [(&str, &[u16]); 5] = [
    ("`info`", &[t::INFO]),
    ("`showInfo`", &[t::SHOW_INFO]),
    ("`title`, `accTitle:` or `accDescr`", &TEXT),
    ("a line break", &[kind::NEWLINE]),
    ("the end of the text", &[kind::EOF]),
];

const ONE_PER_LINE: &str = "put each statement on a line of its own";
const ONLY: &str = "an info diagram holds `info`, an optional `showInfo`, and `title`, `accTitle:` or `accDescr` statements";

/// `ExpectedTable.names`: the names of the groups holding `kinds`, in table order.
fn names(kinds: &[u16]) -> Vec<&'static str> {
    EXPECTED
        .iter()
        .filter(|(_, ks)| ks.iter().any(|k| kinds.contains(k)))
        .map(|(name, _)| *name)
        .take(5)
        .collect()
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
    let units: Vec<u16> = s.encode_utf16().collect();
    if units.len() > 24 {
        (string(&units[..24]), true)
    } else {
        (s.to_owned(), false)
    }
}

/// Parses an info diagram. Never fails: problems are error diagnostics. Without `pre`, the
/// source is preprocessed here and the preprocessor's diagnostics come first.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (InfoModel, Vec<Diagnostic>) {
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
    let mut p = InfoParser::new(&utf, pre);
    p.statement(InfoParser::header);
    p.document();
    diagnostics.extend(p.diags.iter().map(|(code, message, (s, e))| Diagnostic {
        code: (*code).to_owned(),
        message: message.clone(),
        severity: Severity::Error,
        range: utf.range(*s, *e),
    }));
    // The in-text title if non-empty, else the front matter's (drawn nowhere).
    let title = match p.title.take() {
        Some(t) if !t.is_empty() => Some(t),
        _ => pre.front_matter.as_ref().and_then(|f| f.title.clone()),
    };
    let model = InfoModel {
        show_info: p.show_info,
        title: title.filter(|t| !t.is_empty()),
        acc_title: p.acc_title,
        acc_descr: p.acc_descr,
    };
    (model, diagnostics)
}

/// Thrown inside the parser after a diagnostic is recorded; caught at statement level.
struct Stop;

type Rule<T = ()> = Result<T, Stop>;

struct InfoParser<'a> {
    src: &'a [u16],
    view: SourceView,
    tokens: TokenStream,
    i: usize,
    diags: Vec<(&'static str, String, (usize, usize))>,
    lines: Option<LineIndex>,
    show_info: bool,
    /// The last in-text value of each (v12's Langium assignments: the last one wins).
    title: Option<String>,
    acc_title: String,
    acc_descr: String,
}

impl<'a> InfoParser<'a> {
    fn new(utf: &'a Utf16, pre: &Preprocessed) -> Self {
        let src = &utf.units[..];
        let body = utf.unit(pre.body_start);
        let directives: Vec<(usize, usize)> = pre
            .directives
            .iter()
            .map(|d| (utf.unit(d.range.start), utf.unit(d.range.end)))
            .collect();
        let view = source_view(src, body, &directives, SourceViewOptions::default());
        let tokens = significant_tokens(lex(src, body, &view), t::TRIVIA);
        Self {
            src,
            view,
            tokens,
            i: 0,
            diags: Vec::new(),
            lines: None,
            show_info: false,
            title: None,
            acc_title: String::new(),
            acc_descr: String::new(),
        }
    }

    // ---- tokens -----------------------------------------------------------------------------

    fn kind(&self) -> u16 {
        self.tokens.kind.get(self.i).copied().unwrap_or(kind::EOF)
    }

    fn range(&self, j: usize) -> (usize, usize) {
        (
            self.tokens.start.get(j).map_or(0, |&s| s as usize),
            self.tokens.end.get(j).map_or(0, |&s| s as usize),
        )
    }

    /// A token's text as v12's lexer read it (removed spans dropped, entities decoded).
    fn raw(&self, j: usize) -> String {
        let (s, e) = self.range(j);
        string(&cook(self.src, s, e, &self.view))
    }

    fn expect(&mut self, k: u16) -> Rule<usize> {
        if self.kind() != k {
            return self.fail(&[k], None);
        }
        self.i += 1;
        Ok(self.i - 1)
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
        match self.kind() {
            kind::EOF => "the end of the text".into(),
            kind::NEWLINE => "a line break".into(),
            _ => {
                let raw = self.raw(self.i);
                let text = js_trim(&raw);
                let line = text.split('\n').next().unwrap_or("");
                let (head, cut) = first_24(line);
                if cut || line != text {
                    format!("`{head}…`")
                } else {
                    format!("`{line}`")
                }
            }
        }
    }

    /// Reports what was found where one of `want` was expected, then stops the statement.
    fn fail<T>(&mut self, want: &[u16], hint: Option<&str>) -> Rule<T> {
        let at = self.range(self.i);
        if self.kind() == kind::ERROR {
            self.bad_characters(at);
            return Err(Stop);
        }
        let mut message = format!(
            "Expected {}, got {}.",
            format_expected(&names(want)),
            self.found()
        );
        if let Some(why) = hint.or_else(|| self.explain()) {
            message.pop();
            message.push_str(&format!("; {why}."));
        }
        self.error("UNEXPECTED", message, at);
        Err(Stop)
    }

    /// Text no token rule matched: an unclosed `accDescr {`, `accTitle` without `:`, or a word.
    fn bad_characters(&mut self, at: (usize, usize)) {
        let text = self.raw(self.i);
        let line = self.line_of(at.0);
        let word = text.trim_start_matches([' ', '\t']);
        if word.starts_with("accDescr") {
            self.error(
                "UNCLOSED_ACC_DESCR",
                format!(
                    "Unclosed accessible description: the `accDescr {{` at line {line} has no \
                     closing `}}`, and `accDescr` without `{{` takes a `:`. Write `accDescr: …` \
                     or `accDescr {{ … }}`."
                ),
                at,
            );
            return;
        }
        if word.starts_with("accTitle") {
            self.error(
                "UNEXPECTED_CHARACTER",
                "Expected `:` after `accTitle`; write it as `accTitle: …`.".into(),
                at,
            );
            return;
        }
        let (head, cut) = first_24(&text);
        let shown = if cut { format!("{head}…") } else { head };
        self.error(
            "UNEXPECTED_CHARACTER",
            format!("Unexpected text `{shown}`; {ONLY}."),
            at,
        );
    }

    fn explain(&self) -> Option<&'static str> {
        match self.kind() {
            t::SHOW_INFO => {
                Some("`showInfo` goes once, after `info` and before any other statement")
            }
            t::INFO => Some("a diagram has one `info`, at its start"),
            k if TEXT.contains(&k) => Some(ONE_PER_LINE),
            _ => None,
        }
    }

    /// Runs one statement rule; on failure, skips to the next line break.
    fn statement(&mut self, rule: fn(&mut Self) -> Rule) {
        if rule(self).is_err() {
            self.i = skip_to(&self.tokens, self.i, BOUNDARY);
        }
    }

    // ---- rules ------------------------------------------------------------------------------

    /// `NEWLINE* "info" NEWLINE* ("showInfo")?` (the `NEWLINE*` after it is the document's).
    fn header(&mut self) -> Rule {
        while self.kind() == kind::NEWLINE {
            self.i += 1;
        }
        self.expect(t::INFO)?;
        while self.kind() == kind::NEWLINE {
            self.i += 1;
        }
        if self.kind() == t::SHOW_INFO {
            self.i += 1;
            self.show_info = true;
        }
        Ok(())
    }

    /// `TitleAndAccessibilities? EOF`, with the line breaks between.
    fn document(&mut self) {
        loop {
            match self.kind() {
                kind::EOF => return,
                kind::NEWLINE => self.i += 1,
                k if TEXT.contains(&k) => self.statement(Self::text),
                _ => self.statement(|p| p.fail(&DOC, None)),
            }
        }
    }

    /// `EOL: NEWLINE+ | EOF` (the loop takes the line breaks after the first).
    fn eol(&mut self) -> Rule {
        match self.kind() {
            kind::EOF => Ok(()),
            kind::NEWLINE => {
                self.i += 1;
                Ok(())
            }
            k => {
                let hint = TEXT.contains(&k).then_some(ONE_PER_LINE);
                self.fail(&LINE_END, hint)
            }
        }
    }

    /// `(ACC_DESCR | ACC_TITLE | TITLE) EOL`
    fn text(&mut self) -> Rule {
        let j = self.i;
        let k = self.kind();
        self.i += 1;
        let image = self.raw(j);
        match k {
            t::TITLE => self.title = Some(title_value(&image)),
            t::ACC_TITLE => self.acc_title = acc_title_value(&image),
            _ => self.acc_descr = acc_descr_value(&image),
        }
        self.eol()
    }
}
