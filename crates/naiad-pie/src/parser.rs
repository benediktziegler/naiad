// Ported from @mermaid-js/diagram-pie 13.0.0-beta.5, `src/parser/parser.ts`,
// `src/parser/convert.ts` and `src/parser/detect.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The pie parser: recursive descent over the significant tokens, ported rule for rule from
//! v12's `pie.langium`:
//!
//! ```text
//! Pie: NEWLINE* "pie" "showData"? (TitleAndAccessibilities | PieSection | NEWLINE)*
//! PieSection: STRING ":" NUMBER_PIE EOL
//! TitleAndAccessibilities: ((ACC_DESCR | ACC_TITLE | TITLE) EOL)+
//! EOL: NEWLINE+ | EOF
//! ```
//!
//! It does not stop at the first error: it reports it, skips to the next line break and
//! carries on.
//!
//! Not ported yet: the typed AST, symbols, statement spans and the completion probe that
//! upstream's language services use.

use naiad_core::limits::Limits;
use std::collections::HashMap;

use naiad_core::parser_kit::{SourceView, SourceViewOptions, Utf16, cook, source_view, string};
use naiad_core::preprocess::{Preprocessed, diagram_start, preprocess};
use naiad_core::{Diagnostic, Range};

use crate::lexer::{Kind, Token, lex};
use crate::model::{PieModel, Section};

/// Whether `src` is a pie chart, as v12's `pieDetector` saw it: `pie` after the front matter,
/// directives and comments.
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("pie")
}

/// Parses a pie chart. Never fails: problems are error diagnostics in the result. Without
/// `pre`, the source is preprocessed here and the preprocessor's diagnostics come first.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (PieModel, Vec<Diagnostic>) {
    parse_with_limits(src, pre, &Limits::default())
}

/// [`parse`] under a render's limits: more sections than `max_nodes` is a `NODE_LIMIT` error.
pub fn parse_with_limits(
    src: &str,
    pre: Option<&Preprocessed>,
    limits: &Limits,
) -> (PieModel, Vec<Diagnostic>) {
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
    let mut p = Parser::new(src, pre);
    p.max_nodes = limits.max_nodes;
    p.statement(Parser::header);
    p.document();
    let title = if p.title.is_empty() {
        pre.front_matter.as_ref().and_then(|f| f.title.clone())
    } else {
        Some(p.title.clone())
    };
    let model = PieModel {
        show_data: p.show_data,
        sections: p.sections,
        title,
        acc_title: p.acc_title,
        acc_descr: p.acc_descr,
    };
    diagnostics.extend(p.diagnostics);
    (model, diagnostics)
}

/// Thrown inside a rule after its diagnostic is recorded; the statement loop recovers.
struct Stop;

type Rule<T = ()> = Result<T, Stop>;

const ONE_PER_LINE: &str = "put each section and statement on a line of its own";
const TEXT: [Kind; 3] = [Kind::Title, Kind::AccTitle, Kind::AccDescr];
const STATEMENT: [Kind; 4] = [Kind::String, Kind::Title, Kind::AccTitle, Kind::AccDescr];
const DOC: [Kind; 6] = [
    Kind::String,
    Kind::Title,
    Kind::AccTitle,
    Kind::AccDescr,
    Kind::Newline,
    Kind::Eof,
];
const LINE_END: [Kind; 2] = [Kind::Newline, Kind::Eof];

/// Human names for what the parser expects, in table order.
fn expected_names(want: &[Kind]) -> Vec<&'static str> {
    const GROUPS: &[(&str, &[Kind])] = &[
        ("`pie`", &[Kind::Pie]),
        ("`showData`", &[Kind::ShowData]),
        ("a section such as `\"Dogs\" : 42`", &[Kind::String]),
        ("`title`, `accTitle:` or `accDescr`", &TEXT),
        ("`:` and a value", &[Kind::Colon]),
        ("a value such as `42` or `3.5`", &[Kind::Number]),
        ("a line break", &[Kind::Newline]),
        ("the end of the text", &[Kind::Eof]),
    ];
    GROUPS
        .iter()
        .filter(|(_, kinds)| kinds.iter().any(|k| want.contains(k)))
        .take(5)
        .map(|(name, _)| *name)
        .collect()
}

fn format_expected(names: &[&str]) -> String {
    match names {
        [] => "something else".into(),
        [one] => (*one).into(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

struct Parser<'a> {
    src: &'a str,
    /// The source as UTF-16 and the text v12's parser saw of it, for [`Parser::raw`].
    utf: Utf16,
    view: SourceView,
    t: Vec<Token>,
    i: usize,
    diagnostics: Vec<Diagnostic>,
    mentions: HashMap<String, usize>,
    by_label: HashMap<String, f64>,
    sections: Vec<Section>,
    show_data: bool,
    title: String,
    acc_title: String,
    acc_descr: String,
    max_nodes: f64,
    slices: usize,
}

impl<'a> Parser<'a> {
    fn new(src: &'a str, pre: &Preprocessed) -> Self {
        // Upstream removes directives before lexing, and an unclosed one takes the rest of
        // the text, so tokens inside a directive's range are not there.
        let in_directive = |at: usize| {
            pre.directives
                .iter()
                .any(|d| d.range.start <= at && at < d.range.end)
        };
        let mut t: Vec<Token> = lex(src, pre.body_start)
            .into_iter()
            .filter(|t| !t.kind.is_trivia() && !in_directive(t.start))
            .map(|mut t| {
                // A string that runs into a directive loses its closing quote with the
                // directive's text: it is an unclosed string, up to the directive.
                if t.kind == Kind::String
                    && let Some(d) = pre
                        .directives
                        .iter()
                        .find(|d| t.start < d.range.start && d.range.start < t.end)
                {
                    t.kind = Kind::Error;
                    t.end = d.range.start;
                }
                t
            })
            .collect();
        t.push(Token {
            kind: Kind::Eof,
            start: src.len(),
            end: src.len(),
        });
        let utf = Utf16::new(src);
        let directives: Vec<(usize, usize)> = pre
            .directives
            .iter()
            .map(|d| (utf.unit(d.range.start), utf.unit(d.range.end)))
            .collect();
        let view = source_view(
            &utf.units,
            utf.unit(pre.body_start),
            &directives,
            SourceViewOptions::default(),
        );
        Self {
            src,
            utf,
            view,
            t,
            i: 0,
            diagnostics: Vec::new(),
            max_nodes: naiad_core::limits::DEFAULT_LIMITS.max_nodes,
            slices: 0,
            mentions: HashMap::new(),
            by_label: HashMap::new(),
            sections: Vec::new(),
            show_data: false,
            title: String::new(),
            acc_title: String::new(),
            acc_descr: String::new(),
        }
    }

    fn kind(&self) -> Kind {
        self.t.get(self.i).map_or(Kind::Eof, |t| t.kind)
    }

    fn range(&self, j: usize) -> Range {
        let t = self.t[j.min(self.t.len() - 1)];
        Range::new(t.start, t.end)
    }

    /// Token `j`'s text as v12's lexer read it: removed spans dropped, entities decoded.
    fn raw(&self, j: usize) -> String {
        let r = self.range(j);
        let (start, end) = (self.utf.unit(r.start), self.utf.unit(r.end));
        string(&cook(&self.utf.units, start, end, &self.view))
    }

    fn expect(&mut self, kind: Kind, hint: Option<&str>) -> Rule<usize> {
        if self.kind() != kind {
            return Err(self.fail(&[kind], hint));
        }
        self.i += 1;
        Ok(self.i - 1)
    }

    fn id(&mut self, base: String) -> String {
        let n = self.mentions.entry(base.clone()).or_insert(0);
        *n += 1;
        if *n == 1 { base } else { format!("{base}@{n}") }
    }

    fn line_of(&self, at: usize) -> usize {
        self.src[..at].matches('\n').count() + 1
    }

    fn found(&self) -> String {
        match self.kind() {
            Kind::Eof => "the end of the text".into(),
            Kind::Newline => "a line break".into(),
            _ => {
                let raw = self.raw(self.i);
                let text = raw.trim();
                let line = text.split('\n').next().unwrap_or("");
                let short: String = line.chars().take(24).collect();
                if line.chars().count() > 24 || line != text {
                    format!("`{short}…`")
                } else {
                    format!("`{line}`")
                }
            }
        }
    }

    fn fail(&mut self, want: &[Kind], hint: Option<&str>) -> Stop {
        let at = self.range(self.i);
        if self.kind() == Kind::Error {
            self.bad_characters(at);
            return Stop;
        }
        let mut message = format!(
            "Expected {}, got {}.",
            format_expected(&expected_names(want)),
            self.found()
        );
        if let Some(why) = hint.map(str::to_owned).or_else(|| self.explain()) {
            message.pop();
            message.push_str(&format!("; {why}."));
        }
        self.diagnostics
            .push(Diagnostic::error("UNEXPECTED", message, at));
        Stop
    }

    fn bad_characters(&mut self, at: Range) {
        let text = self.raw(self.i);
        let line = self.line_of(at.start);
        let d = if let Some(q) = text.chars().next().filter(|c| *c == '"' || *c == '\'') {
            Diagnostic::error(
                "UNCLOSED_STRING",
                format!(
                    "Unclosed label: the `{q}` at line {line} has no closing `{q}`. Add `{q}` after the label."
                ),
                at,
            )
        } else if text.trim_start_matches([' ', '\t']).starts_with("accDescr") {
            Diagnostic::error(
                "UNCLOSED_ACC_DESCR",
                format!(
                    "Unclosed accessible description: the `accDescr {{` at line {line} has no closing `}}`, and `accDescr` without `{{` takes a `:`. Write `accDescr: …` or `accDescr {{ … }}`."
                ),
                at,
            )
        } else if text.trim_start_matches([' ', '\t']).starts_with("accTitle") {
            Diagnostic::error(
                "UNEXPECTED_CHARACTER",
                "Expected `:` after `accTitle`; write it as `accTitle: …`.",
                at,
            )
        } else {
            let shown: String = if text.chars().count() > 24 {
                text.chars().take(24).collect::<String>() + "…"
            } else {
                text.to_owned()
            };
            let why = if text == ";" {
                format!("; `;` does not end a statement in a pie chart: {ONE_PER_LINE}")
            } else if text.starts_with(|c: char| c.is_ascii_digit()) {
                "; a value is a number such as `42` or `3.5`, with digits on both sides of a `.`"
                    .into()
            } else {
                String::new()
            };
            Diagnostic::error(
                "UNEXPECTED_CHARACTER",
                format!("Unexpected character `{shown}`{why}."),
                at,
            )
        };
        self.diagnostics.push(d);
    }

    fn explain(&self) -> Option<String> {
        let k = self.kind();
        Some(match k {
            Kind::Number => "a value has no leading zeros, and only one per section".into(),
            Kind::ShowData => "`showData` goes on the `pie` line, right after `pie`".into(),
            Kind::Pie => "a chart has one `pie`, at its start".into(),
            k if STATEMENT.contains(&k) => ONE_PER_LINE.into(),
            _ => return None,
        })
    }

    fn statement(&mut self, rule: fn(&mut Self) -> Rule) {
        if rule(self).is_err() {
            // Skip to the next line break.
            while !matches!(self.kind(), Kind::Newline | Kind::Eof) {
                self.i += 1;
            }
        }
    }

    /// `NEWLINE* "pie" "showData"?`
    fn header(&mut self) -> Rule {
        while self.kind() == Kind::Newline {
            self.i += 1;
        }
        self.expect(Kind::Pie, None)?;
        if self.kind() == Kind::ShowData {
            self.i += 1;
            self.show_data = true;
        }
        Ok(())
    }

    /// `(TitleAndAccessibilities | PieSection | NEWLINE)* EOF`
    fn document(&mut self) {
        loop {
            match self.kind() {
                Kind::Eof => return,
                Kind::Newline => self.i += 1,
                Kind::String => self.statement(Self::section),
                k if TEXT.contains(&k) => self.statement(Self::text),
                _ => self.statement(|p| Err(p.fail(&DOC, None))),
            }
        }
    }

    /// `EOL: NEWLINE+ | EOF`
    fn eol(&mut self) -> Rule {
        match self.kind() {
            Kind::Eof => Ok(()),
            Kind::Newline => {
                self.i += 1;
                Ok(())
            }
            k => {
                let hint = STATEMENT.contains(&k).then_some(ONE_PER_LINE);
                Err(self.fail(&LINE_END, hint))
            }
        }
    }

    /// `PieSection: STRING ":" NUMBER_PIE EOL`
    fn section(&mut self) -> Rule {
        let s = self.i;
        self.i += 1;
        self.expect(
            Kind::Colon,
            Some("write a section as `\"label\" : value`, e.g. `\"Dogs\" : 42`"),
        )?;
        let v = self.expect(Kind::Number, None)?;
        let raw = self.raw(s);
        let label = label_value(&raw);
        let markdown = is_markdown_string(&raw);
        let value: f64 = self.raw(v).parse().unwrap_or(f64::NAN);
        let range = Range::new(self.range(s).start, self.range(v).end);
        let id = self.id(format!("slice:{}", escape_id(&label)));
        self.slices += 1;
        self.diagnostics.extend(naiad_core::limits::check_limit(
            "NODE_LIMIT",
            self.slices,
            self.max_nodes,
            "sections",
            range,
        ));
        if value < 0.0 {
            self.diagnostics.push(Diagnostic::error(
                "PIE_NEGATIVE_VALUE",
                format!(
                    "\"{label}\" has invalid value: {}. Negative values are not allowed in pie charts. All slice values must be >= 0.",
                    naiad_core::jsnum::to_string(value)
                ),
                self.range(v),
            ));
        } else if !value.is_finite() {
            self.diagnostics.push(Diagnostic::warning(
                "PIE_VALUE_TOO_LARGE",
                format!("\"{label}\" has a value too large to draw: the section is left out. Slice values must be below 1.8e308."),
                self.range(v),
            ));
        } else if let Some(first) = self.by_label.get(&label) {
            self.diagnostics.push(Diagnostic::warning(
                "PIE_DUPLICATE_SLICE",
                format!(
                    "Section \"{label}\" is repeated: the value {} is ignored and the first value, {}, is kept. Give each section its own label.",
                    naiad_core::jsnum::to_string(value),
                    naiad_core::jsnum::to_string(*first)
                ),
                range,
            ));
        } else {
            self.by_label.insert(label.clone(), value);
            self.sections.push(Section {
                label,
                markdown,
                value,
                ast_id: id,
            });
        }
        self.eol()
    }

    /// `(ACC_DESCR | ACC_TITLE | TITLE) EOL`
    fn text(&mut self) -> Rule {
        let j = self.i;
        self.i += 1;
        let raw = self.raw(j);
        let image = raw.as_str();
        match self.t[j].kind {
            Kind::Title => {
                self.title = title_value(image);
                self.id("title".into());
            }
            Kind::AccTitle => {
                self.acc_title = acc_title_value(image);
                self.id("accTitle".into());
            }
            _ => {
                self.acc_descr = acc_descr_value(image);
                self.id("accDescr".into());
            }
        }
        self.eol()
    }
}

/// `%`, `>`, `@`, `#` and the characters XML cannot hold, percent-encoded, as in every AST id.
fn escape_id(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        let n = u32::from(c);
        let escaped = matches!(c, '%' | '>' | '@' | '#')
            || matches!(n, 0x00..=0x08 | 0x0b | 0x0c | 0x0e..=0x1f | 0x7f | 0xfffe | 0xffff);
        if escaped {
            if n < 0x80 {
                out.push_str(&format!("%{n:02X}"));
            } else {
                out.push_str(&format!("%{n:04X}"));
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Whether a slice's STRING is a quoted markdown string: `/^(["'])`[^`]*`\1$/`.
fn is_markdown_string(image: &str) -> bool {
    let b = image.as_bytes();
    b.len() >= 4
        && matches!(b[0], b'"' | b'\'')
        && b[b.len() - 1] == b[0]
        && b[1] == b'`'
        && b[b.len() - 2] == b'`'
        && !image[2..image.len() - 2].contains('`')
}

/// A slice label: the string without its quotes, `\x` unescaped (Langium's converter).
fn label_value(image: &str) -> String {
    let body = image
        .get(1..image.len().saturating_sub(1))
        .unwrap_or_default();
    if !body.contains('\\') {
        return body.to_owned();
    }
    let mut out = String::new();
    let mut chars = body.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('b') => out.push('\u{8}'),
            Some('f') => out.push('\u{c}'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('v') => out.push('\u{b}'),
            Some('0') => out.push('\0'),
            Some(e) => out.push(e),
            None => {}
        }
    }
    out
}

/// Trimmed, with runs of two or more blanks as one space.
fn one_line(text: &str) -> String {
    let t = text.trim_matches(naiad_core::preprocess::is_space);
    collapse_blanks(t)
}

fn collapse_blanks(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let mut run = String::new();
    for c in t.chars() {
        if c == ' ' || c == '\t' {
            run.push(c);
            continue;
        }
        out.push_str(if run.chars().count() >= 2 { " " } else { &run });
        run.clear();
        out.push(c);
    }
    out.push_str(if run.chars().count() >= 2 { " " } else { &run });
    out
}

fn title_value(image: &str) -> String {
    let k = image.find("title").map_or(0, |i| i + 5);
    one_line(&image[k..])
}

fn acc_title_value(image: &str) -> String {
    let a = image.find("accTitle").unwrap_or(0);
    let k = image[a..].find(':').map_or(a, |i| a + i + 1);
    one_line(&image[k..])
}

fn acc_descr_value(image: &str) -> String {
    let mut j = image.find("accDescr").map_or(0, |i| i + 8);
    while matches!(image.as_bytes().get(j), Some(b' ' | b'\t')) {
        j += 1;
    }
    if image.as_bytes().get(j) == Some(&b':') {
        return one_line(&image[j + 1..]);
    }
    let open = image[j..].find('{').map_or(j, |i| j + i + 1);
    let close = image.rfind('}').unwrap_or(image.len());
    let body = &image[open..close.max(open)];
    // `.replace(/^\s*/gm, '')`, `.replace(/\s+$/gm, '')`, then blank runs and line-break runs.
    let lines: Vec<&str> = body
        .split('\n')
        .map(|l| l.trim_matches(naiad_core::preprocess::is_space))
        .filter(|l| !l.is_empty())
        .collect();
    collapse_blanks(&lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(src: &str) -> PieModel {
        let (m, d) = parse(src, None);
        assert!(d.is_empty(), "{d:?}");
        m
    }

    #[test]
    fn parses_sections_and_text() {
        let m = ok(
            "pie showData\n  title  Key   elements\n accTitle: A\n accDescr {\n  one\n\n  two\n }\n \"Ca\" : 42.96\n 'K' : 5\n",
        );
        assert!(m.show_data);
        assert_eq!(m.title.as_deref(), Some("Key elements"));
        assert_eq!(m.acc_title, "A");
        assert_eq!(m.acc_descr, "one\ntwo");
        assert_eq!(m.sections.len(), 2);
        assert_eq!(m.sections[0].value, 42.96);
        assert_eq!(m.sections[1].ast_id, "slice:K");
    }

    #[test]
    fn reports_errors() {
        let (_, d) = parse("pie\n\"a\" 1\n\"b\" : -1\n\"c", None);
        let codes: Vec<&str> = d.iter().map(|d| d.code.as_str()).collect();
        assert_eq!(
            codes,
            ["UNEXPECTED", "PIE_NEGATIVE_VALUE", "UNCLOSED_STRING"]
        );
        assert_eq!(
            d[0].message,
            "Expected `:` and a value, got `1`; write a section as `\"label\" : value`, e.g. `\"Dogs\" : 42`."
        );
    }

    #[test]
    fn duplicate_keeps_first() {
        let (m, d) = parse("pie\n\"a\":1\n\"a\":2", None);
        assert_eq!(m.sections.len(), 1);
        assert_eq!(d[0].code, "PIE_DUPLICATE_SLICE");
    }

    #[test]
    fn escapes_ids() {
        assert_eq!(escape_id("50% @home#1>"), "50%25 %40home%231%3E");
    }
}
