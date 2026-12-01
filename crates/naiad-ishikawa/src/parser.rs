// Ported from @mermaid-js/diagram-ishikawa 13.0.0-alpha.1, `src/parser/parser.ts`,
// `src/parser/detect.ts`, `src/parser/keywords.ts` and `src/codes.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Ishikawa parser: recursive descent over the lexer's tokens, producing an
//! [`IshikawaModel`] and diagnostics. The grammar is v12's `ishikawa.jison`, ported rule for
//! rule:
//!
//! ```text
//! start     = [ SPACELINE ( SPACELINE | NL )* ] ISHIKAWA [ NL ] ( statement stop )+
//! stop      = ( NL | EOF | SPACELINE ) ( NL | EOF )*
//! statement = SPACELIST [ TEXT ] | TEXT | SPACELINE
//! ```
//!
//! A `stop` takes one blank or comment line at most, and a blank or comment line is a
//! statement where one may start, so they pair up: a line of text after an even number of them
//! (an odd number right after the header) is a syntax error, as in v12.
//!
//! The model is v12's DB: the first line of text is the effect; the first cause's indent is
//! the baseline, each cause's level is `max(1, indent − baseline + 1)`, and the open causes are
//! popped while the top one's level is at least the new one's. Unlike jison the parser does not
//! stop at the first error: it reports it and goes on at the next line.
//!
//! Not ported: the typed AST, symbols, statement spans and the completion probe that
//! upstream's language services use.

use naiad_core::limits::{depth_breach, limit_breach};
use naiad_core::parser_kit::{
    KindSet, LineIndex, SourceView, SourceViewOptions, TokenStream, Utf16, cook, is_space, kind,
    source_view, string,
};
use naiad_core::preprocess::{Preprocessed, diagram_start, js_trim, preprocess};
use naiad_core::{Diagnostic, Severity};

use crate::lexer::{keyword_at, lex};
use crate::model::{Cause, EFFECT_ID, Effect, IshikawaModel};
use crate::tokens as t;

/// The diagram has no effect (an empty body), so nothing is drawn.
pub const ISHIKAWA_EMPTY: &str = "ISHIKAWA_EMPTY";
/// Causes indented less than the first cause, read as top-level causes; one per parse.
pub const ISHIKAWA_INDENT_CLAMPED: &str = "ISHIKAWA_INDENT_CLAMPED";

/// Whether `src` is an ishikawa diagram, as v12's detector saw it
/// (`/^\s*ishikawa(-beta)?\b/i` after the front matter, directives and comments).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    let rest: Vec<u16> = src[diagram_start(src, pre)..]
        .encode_utf16()
        .take("ishikawa-beta".len() + 1)
        .collect();
    // `/^ishikawa(?:-beta)?\b/i` on the slice: `ishikawa-beta` when it is a word, else
    // `ishikawa` when it is.
    keyword_at(&rest, 0, rest.len()) > 0
}

/// Blank and comment lines (jison's `SPACELINE`).
const BLANK_LINES: KindSet = KindSet::of(&[t::SPACE_LINE, t::COMMENT_LINE]);
/// What ends a statement: a line break, the end, or a blank or comment line.
const STOPS: KindSet = KindSet::of(&[kind::NEWLINE, t::EOF, t::SPACE_LINE, t::COMMENT_LINE]);
/// Comments, directives and dropped `;`.
const TRIVIA: KindSet = KindSet::of(&[kind::COMMENT, kind::DIRECTIVE, kind::SPACE]);

const HEADER: &[&str] = &["`ishikawa`", "`ishikawa-beta`"];
const LINE: &[&str] = &["a line of text: the effect or a cause"];
const LINE_BREAK: &[&str] = &["a line break"];
const HEADER_HINT: &str = "an Ishikawa diagram starts with `ishikawa` or `ishikawa-beta`";
const KEYWORD_HINT: &str = "a line may not start with the keyword: `ishikawa` starts the diagram and comes only once; reword the line, as in `The ishikawa way`";
const EMPTY_HEADER_HINT: &str = "end the header line with a line break, then write the effect";
const PAIRS_HINT: &str = "remove a blank or comment line above it, or add one: mermaid@12 reads the blank and comment lines between two lines in pairs (blank lines in a row count as one), and rejects a line here";
const SEPARATOR_HINT: &str = "a comment ends at a line separator (U+2028 or U+2029), and the text after it may not follow on that line; start it on a line of its own";

/// How many clamped causes the one `ISHIKAWA_INDENT_CLAMPED` names.
const CLAMP_NAMED: usize = 10;

/// JavaScript `formatExpected`: `a`, `a or b`, `a, b or c`.
fn format_expected(names: &[&str]) -> String {
    match names {
        [] => "something else".into(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

/// Author text as a message quotes it: in backticks, at most 24 UTF-16 units.
fn quote(text: &str) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    if units.len() > 24 {
        format!("`{}…`", string(&units[..24]))
    } else {
        format!("`{text}`")
    }
}

/// Parses an ishikawa diagram. Never fails: problems are error diagnostics. Without `pre`,
/// the source is preprocessed here and the preprocessor's diagnostics are among the
/// diagnostics, in source order.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (IshikawaModel, Vec<Diagnostic>) {
    parse_with_limits(src, pre, &naiad_core::limits::Limits::default())
}

/// [`parse`] under a render's limits: `maxNodes` caps the causes,
/// `maxDepth` their nesting (#721).
pub fn parse_with_limits(
    src: &str,
    pre: Option<&Preprocessed>,
    limits: &naiad_core::limits::Limits,
) -> (IshikawaModel, Vec<Diagnostic>) {
    let owned;
    let mut diagnostics = Vec::new();
    let own = pre.is_none();
    let pre = match pre {
        Some(p) => p,
        None => {
            owned = preprocess(src);
            diagnostics.extend(owned.diagnostics.iter().cloned());
            &owned
        }
    };
    let utf = Utf16::new(src);
    let mut p = IshikawaParser::new(&utf, pre, limits.max_nodes);
    p.start();
    p.document();
    p.warnings(&utf, pre, own);
    if let Some((depth, range)) = p.depths.iter().find(|&&(d, _)| d as f64 > limits.max_depth) {
        p.diags.push(Diag {
            code: "DEPTH_LIMIT".into(),
            message: depth_breach(*depth, limits.max_depth),
            severity: Severity::Error,
            range: *range,
        });
    }
    diagnostics.extend(p.diags.iter().map(|d| Diagnostic {
        code: d.code.clone(),
        message: d.message.clone(),
        severity: d.severity,
        range: utf.range(d.range.0, d.range.1),
    }));
    diagnostics.sort_by_key(|d| d.range.start);
    let title = pre
        .front_matter
        .as_ref()
        .and_then(|f| f.title.clone())
        .filter(|t| !t.is_empty());
    let model = IshikawaModel {
        effect: p.effect.take(),
        causes: std::mem::take(&mut p.causes),
        roots: std::mem::take(&mut p.roots),
        title,
    };
    (model, diagnostics)
}

/// Thrown inside the parser after a diagnostic is recorded; caught at statement level.
struct Stop;

type Rule<T = ()> = Result<T, Stop>;

/// A diagnostic in UTF-16 units.
struct Diag {
    code: String,
    message: String,
    severity: Severity,
    range: (usize, usize),
}

/// What a statement read.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Read {
    Indent,
    Line,
    Blank,
    Comment,
}

/// An open cause on v12's stack; `None` is the effect.
struct Open {
    level: i64,
    cause: Option<usize>,
}

struct IshikawaParser<'a> {
    src: &'a [u16],
    view: SourceView,
    tokens: TokenStream,
    pos: usize,
    diags: Vec<Diag>,
    header: Option<(usize, usize)>,
    effect: Option<Effect>,
    causes: Vec<Cause>,
    /// Each cause's trimmed source range, UTF-16.
    ranges: Vec<(usize, usize)>,
    roots: Vec<usize>,
    stack: Vec<Open>,
    /// v12's `baseLevel`: the first cause's indent.
    baseline: Option<i64>,
    /// Causes indented less than the baseline.
    clamped: Vec<usize>,
    /// Each cause's tree depth (the effect and the open causes above it) and range.
    depths: Vec<(usize, (usize, usize))>,
    /// The integrator's cap on causes (`maxNodes`).
    max_nodes: f64,
}

impl<'a> IshikawaParser<'a> {
    fn new(utf: &'a Utf16, pre: &Preprocessed, max_nodes: f64) -> Self {
        let src = &utf.units[..];
        let body = utf.unit(pre.body_start);
        let directives: Vec<(usize, usize)> = pre
            .directives
            .iter()
            .map(|d| (utf.unit(d.range.start), utf.unit(d.range.end)))
            .collect();
        let view = source_view(src, body, &directives, SourceViewOptions::default());
        let tokens = lex(src, body, &view);
        let mut p = Self {
            src,
            view,
            tokens,
            pos: 0,
            diags: Vec::new(),
            header: None,
            effect: None,
            causes: Vec::new(),
            ranges: Vec::new(),
            roots: Vec::new(),
            stack: Vec::new(),
            baseline: None,
            clamped: Vec::new(),
            depths: Vec::new(),
            max_nodes,
        };
        p.pos = p.skip(0);
        p
    }

    // ---- tokens -----------------------------------------------------------------------------

    fn skip(&self, mut i: usize) -> usize {
        let last = self.tokens.len() - 1;
        while i < last && TRIVIA.has(self.tokens.kind[i]) {
            i += 1;
        }
        i.min(last)
    }

    fn kind_at(&self, j: usize) -> u16 {
        self.tokens.kind.get(j).copied().unwrap_or(kind::EOF)
    }

    fn kind(&self) -> u16 {
        self.kind_at(self.pos)
    }

    /// The kind of the next significant token.
    fn peek(&self) -> u16 {
        self.kind_at(self.skip(self.pos + 1))
    }

    /// Moves to the next significant token and returns the index moved from.
    fn next(&mut self) -> usize {
        let from = self.pos;
        self.pos = self.skip(from + 1);
        from
    }

    fn range(&self, j: usize) -> (usize, usize) {
        (
            self.tokens.start.get(j).map_or(0, |&s| s as usize),
            self.tokens.end.get(j).map_or(0, |&s| s as usize),
        )
    }

    /// A token's text as v12's parser read it.
    fn raw(&self, j: usize) -> String {
        let (s, e) = self.range(j);
        string(&cook(self.src, s, e, &self.view))
    }

    /// The source range of token `j` without the blanks at either end.
    fn trimmed(&self, j: usize) -> (usize, usize) {
        let (mut s, mut e) = self.range(j);
        let blank = |i: usize| is_space(u32::from(self.src[i]));
        while s < e && blank(s) {
            s += 1;
        }
        while e > s && blank(e - 1) {
            e -= 1;
        }
        (s, e)
    }

    // ---- errors and recovery ----------------------------------------------------------------

    fn after_indent(k: u16) -> bool {
        k == t::TEXT || k == t::ISHIKAWA
    }

    /// The kind of the token an error message names: the current one, or the one after blanks.
    fn named_kind(&self) -> u16 {
        if self.kind() == t::SPACE_LIST && Self::after_indent(self.peek()) {
            self.peek()
        } else {
            self.kind()
        }
    }

    /// The token an error names: the current one, or the text or keyword after blanks.
    fn named(&self) -> usize {
        if self.kind() == t::SPACE_LIST && Self::after_indent(self.peek()) {
            self.skip(self.pos + 1)
        } else {
            self.pos
        }
    }

    /// How an error message names token `j`.
    fn found(&self, j: usize) -> String {
        let k = self.kind_at(j);
        let (s, e) = self.range(j);
        if k == kind::EOF || k == t::EOF || s == e {
            return "the end of the text".into();
        }
        if k == kind::NEWLINE {
            return "a line break".into();
        }
        if k == t::COMMENT_LINE {
            return "a comment".into();
        }
        if k == t::SPACE_LINE {
            return "a blank line".into();
        }
        let raw = self.raw(j);
        let text = js_trim(&raw);
        if text.is_empty() {
            "blanks".into()
        } else {
            quote(text)
        }
    }

    /// Reports what was found where `names` were expected, with a hint.
    fn report(&mut self, names: &[&str], hint: Option<&str>) {
        let j = self.named();
        let mut message = format!(
            "Expected {}, got {}.",
            format_expected(names),
            self.found(j)
        );
        if let Some(hint) = hint {
            message.pop();
            message.push_str(&format!("; {hint}."));
        }
        let range = self.range(j);
        self.diags.push(Diag {
            code: "UNEXPECTED".into(),
            message,
            severity: Severity::Error,
            range,
        });
    }

    /// Reports, then stops the statement.
    fn fail<T>(&mut self, names: &[&str], hint: Option<&str>) -> Rule<T> {
        self.report(names, hint);
        Err(Stop)
    }

    /// Skips to the next statement after an error: the next line break, and past it.
    fn recover(&mut self) {
        while self.kind() != kind::EOF && !STOPS.has(self.kind()) {
            self.next();
        }
        self.separator();
    }

    // ---- grammar ----------------------------------------------------------------------------

    /// `start`: blank and comment lines, then the keyword and an optional line break.
    fn start(&mut self) {
        if BLANK_LINES.has(self.kind()) {
            self.next();
            while BLANK_LINES.has(self.kind()) || self.kind() == kind::NEWLINE {
                self.next();
            }
        }
        if self.kind() != t::ISHIKAWA {
            self.report(HEADER, Some(HEADER_HINT));
            // The lines are still read; line breaks before them are no statement.
            while self.kind() == kind::NEWLINE || self.kind() == t::EOF {
                self.next();
            }
            return;
        }
        self.header = Some(self.range(self.pos));
        self.next();
        if self.kind() == kind::NEWLINE {
            self.next();
        }
    }

    /// `document`: statements, each followed by a separator, to the end; at least one.
    fn document(&mut self) {
        // One statement at least, unless the header was reported missing.
        let mut first = self.header.is_some();
        while first || self.kind() != kind::EOF {
            first = false;
            let r = self.statement().and_then(|read| self.stop(read));
            if r.is_err() {
                self.recover();
            }
        }
    }

    /// `statement`: an indent and an optional line of text, a line of text, or a blank line.
    fn statement(&mut self) -> Rule<Read> {
        let k = self.kind();
        if k == t::SPACE_LIST {
            let j = self.next();
            let indent = self.raw(j).encode_utf16().count() as i64;
            if self.kind() != t::TEXT {
                return Ok(Read::Indent);
            }
            self.line(indent);
            return Ok(Read::Line);
        }
        if k == t::TEXT {
            self.line(0);
            return Ok(Read::Line);
        }
        if BLANK_LINES.has(k) {
            self.next();
            return Ok(if k == t::COMMENT_LINE {
                Read::Comment
            } else {
                Read::Blank
            });
        }
        if k == t::ISHIKAWA {
            return self.fail(LINE, Some(KEYWORD_HINT));
        }
        let hint = self.header.is_some().then_some(EMPTY_HEADER_HINT);
        self.fail(LINE, hint)
    }

    /// `stop` after a statement that read `read`: a line break, the end, or a blank or
    /// comment line; then line breaks.
    fn stop(&mut self, read: Read) -> Rule {
        if STOPS.has(self.kind()) {
            self.separator();
            return Ok(());
        }
        if self.named_kind() == t::ISHIKAWA {
            return self.fail(LINE, Some(KEYWORD_HINT));
        }
        if read == Read::Blank || read == Read::Comment {
            // A line one blank line too early or late: one error, and the line is still read.
            let hint = if read == Read::Comment {
                SEPARATOR_HINT
            } else {
                PAIRS_HINT
            };
            self.report(LINE_BREAK, Some(hint));
            return Ok(());
        }
        self.fail(LINE_BREAK, None)
    }

    /// The separator at the cursor (one of `stop`'s), then line breaks and the end.
    fn separator(&mut self) {
        if self.kind() == kind::EOF {
            return;
        }
        self.next();
        while self.kind() == kind::NEWLINE || self.kind() == t::EOF {
            self.next();
        }
    }

    // ---- model ------------------------------------------------------------------------------

    /// The line of text at the cursor, indented `indent`: v12's `addNode(indent, text.trim())`.
    fn line(&mut self, indent: i64) {
        let j = self.next();
        let text = js_trim(&self.raw(j)).to_owned();
        let range = self.trimmed(j);
        if self.effect.is_none() {
            self.effect = Some(Effect {
                ast: EFFECT_ID.into(),
                text,
            });
            self.stack.push(Open {
                level: 0,
                cause: None,
            });
            return;
        }
        let baseline = *self.baseline.get_or_insert(indent);
        let level = (indent - baseline + 1).max(1);
        while self.stack.len() > 1 && self.stack.last().is_some_and(|top| top.level >= level) {
            self.stack.pop();
        }
        let parent = self.stack.last().and_then(|o| o.cause);
        let siblings = match parent {
            Some(c) => self.causes[c].causes.len(),
            None => self.roots.len(),
        };
        let ast = match parent {
            Some(c) => format!("{}.{}", self.causes[c].ast, siblings + 1),
            None => format!("cause:{}", siblings + 1),
        };
        let index = self.causes.len();
        self.causes.push(Cause {
            ast,
            text,
            level,
            causes: Vec::new(),
        });
        self.ranges.push(range);
        self.depths.push((self.stack.len(), range));
        if let Some(message) = limit_breach(self.depths.len(), self.max_nodes, "causes") {
            self.diags.push(Diag {
                code: "NODE_LIMIT".into(),
                message,
                severity: Severity::Error,
                range,
            });
        }
        match parent {
            Some(c) => self.causes[c].causes.push(index),
            None => self.roots.push(index),
        }
        if indent < baseline {
            self.clamped.push(index);
        }
        self.stack.push(Open {
            level,
            cause: Some(index),
        });
    }

    /// `ISHIKAWA_EMPTY` and `ISHIKAWA_INDENT_CLAMPED`.
    /// `own`: the parse preprocessed the source itself, so its diagnostics count.
    fn warnings(&mut self, utf: &Utf16, pre: &Preprocessed, own: bool) {
        let has_errors = self.diags.iter().any(|d| d.severity == Severity::Error)
            || own
                && pre
                    .diagnostics
                    .iter()
                    .any(|d| d.severity == Severity::Error);
        if self.effect.is_none() && !has_errors {
            let body = utf.unit(pre.body_start);
            let at = self.header.unwrap_or((body, body));
            let keyword = match self.header {
                Some((s, e)) => string(&self.src[s..e]),
                None => "ishikawa-beta".to_owned(),
            };
            self.diags.push(Diag {
                code: ISHIKAWA_EMPTY.into(),
                message: format!(
                    "The diagram has no effect, so nothing is drawn. Write the effect on the line after `{keyword}`."
                ),
                severity: Severity::Warning,
                range: at,
            });
        }
        let (Some(&first), Some(&baseline)) = (self.clamped.first(), self.roots.first()) else {
            return;
        };
        let lines = LineIndex::new(self.src);
        let shown = |c: usize| {
            format!(
                "{} at line {}",
                quote(&self.causes[c].text),
                lines.line(self.ranges[c].0) + 1
            )
        };
        let named: Vec<String> = self
            .clamped
            .iter()
            .take(CLAMP_NAMED)
            .map(|&c| shown(c))
            .collect();
        let more = self.clamped.len() - named.len();
        let mut list = named.join(", ");
        if more > 0 {
            list.push_str(&format!(", and {more} more"));
        }
        let message = if self.clamped.len() == 1 {
            format!(
                "A cause is indented less than the first cause ({}), so it is read as a top-level cause: {list}. Indent it at least as deep as the first cause to nest it.",
                shown(baseline)
            )
        } else {
            format!(
                "{} causes are indented less than the first cause ({}), so they are read as top-level causes: {list}. Indent them at least as deep as the first cause to nest them.",
                self.clamped.len(),
                shown(baseline)
            )
        };
        let range = self.ranges[first];
        self.diags.push(Diag {
            code: ISHIKAWA_INDENT_CLAMPED.into(),
            message,
            severity: Severity::Warning,
            range,
        });
    }
}
