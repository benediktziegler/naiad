// Ported from @mermaid-js/diagram-xychart 13.0.0-alpha.2, `src/parser/parser.ts`,
// `src/parser/build.ts` and `src/parser/detect.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! XY chart parser: recursive descent over the lexer's tokens, producing an
//! [`XyChartModel`] and diagnostics. The grammar is v12's `xychart.jison`, ported rule for
//! rule, so it accepts and rejects what jison does: the header may repeat before the first
//! statement, statements need no separator, and an unclosed `accDescr {` is two descriptions
//! (its text, then an empty one). The quotes, `accDescr {`, its `}`, blanks and the dead
//! markdown rule are trivia here, as are comments. Values convert as v12's DB did. Unlike
//! jison it does not stop at the first error: it reports it, skips to the end of the
//! statement (a line break, `;` or the end of the text) and carries on.
//!
//! Not ported: the typed AST, symbols, statement spans and the completion probe that
//! upstream's language services use.

use naiad_core::jsnum;
use naiad_core::limits::limit_breach;
use naiad_core::parser_kit::{KindSet, LineIndex, TokenStream, Utf16, cu, is_space, kind, string};
use naiad_core::preprocess::{Preprocessed, diagram_start, js_trim, preprocess};
use naiad_core::{Diagnostic, Severity};

use crate::lexer::{Lexed, V12Text, lex, token_value, v12_text};
use crate::model::{Datum, Orientation, Plot, PlotKind, XAxis, XyChartModel, YAxis};
use crate::tokens as t;

/// v12's `No Plot to render…`: a chart with no plot is rejected at parse.
pub const XYCHART_NO_PLOT: &str = "XYCHART_NO_PLOT";
/// An `accDescr {` with no closing `}`: accepted with an empty description, as v12.
pub const XYCHART_UNCLOSED_DESCRIPTION: &str = "XYCHART_UNCLOSED_DESCRIPTION";
/// Plots read before an `x-axis` with other data keep the x values they saw.
pub const XYCHART_PLOT_BEFORE_AXIS: &str = "XYCHART_PLOT_BEFORE_AXIS";

/// Whether `src` is an XY chart, as v12's detector saw it (`/^\s*xychart/`, case-sensitive,
/// though the lexer is not).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("xychart")
}

/// jison's `alphaNumToken`: unquoted text.
const ALPHA_NUM: KindSet = KindSet::of(&[
    t::AMP,
    t::NUM,
    t::ALPHA,
    t::PLUS,
    t::EQUALS,
    t::MULT,
    t::DOT,
    t::BRKT,
    t::MINUS,
    t::UNDERSCORE,
]);
const TEXT_START: KindSet = KindSet(ALPHA_NUM.0 | KindSet::of(&[t::STR]).0);
/// jison's `eol`.
const EOL: KindSet = KindSet::of(&[kind::NEWLINE, t::SEMI, t::EOF]);
/// What may start a statement.
const STATEMENT_START: KindSet = KindSet::of(&[
    t::TITLE,
    t::X_AXIS,
    t::Y_AXIS,
    t::LINE,
    t::BAR,
    t::ACC_TITLE,
    t::ACC_DESCR,
    t::ACC_DESCR_MULTILINE_VALUE,
]);
/// What may follow a statement: the stream's end ends the text inside a string or
/// `accDescr {`.
const AFTER_STATEMENT: KindSet = KindSet(EOL.0 | STATEMENT_START.0 | KindSet::of(&[kind::EOF]).0);
/// Text jison matched without returning a token, and comments: trivia to the parser.
const SKIPPED: KindSet = KindSet::of(&[
    kind::COMMENT,
    kind::DIRECTIVE,
    t::STRING_START,
    t::STRING_END,
    t::ACC_DESCR_MULTILINE,
    t::ACC_DESCR_MULTILINE_END,
    t::DEAD_MD_RULE,
    t::BLANKS,
]);
/// Glue whose text counts towards the next token's range (an opening quote, `accDescr {`).
const OPENS: KindSet = KindSet::of(&[t::STRING_START, t::ACC_DESCR_MULTILINE]);
/// Glue whose text counts towards the previous token's range (a closing quote, the `}`).
const CLOSES: KindSet = KindSet::of(&[t::STRING_END, t::ACC_DESCR_MULTILINE_END]);
const COMMENTS: KindSet = KindSet::of(&[kind::COMMENT, kind::DIRECTIVE]);
/// Where recovery resumes, and the strings it checks on the way.
const RESUME: KindSet = KindSet(EOL.0 | KindSet::of(&[kind::EOF, t::STR]).0);

const LINE_END: &str = "a line break or `;`";
const STATEMENT: &[&str] =
    &["a statement such as `title`, `x-axis`, `y-axis`, `bar`, `line`, `accTitle:` or `accDescr`"];
const ORIENTATION: &str = "`vertical` or `horizontal`";
const TITLE: &[&str] = &["a title such as `Sales` or `\"Sales 2024\"`"];
const AXIS_TITLE: &str = "an axis title such as `Month` or `\"Month of year\"`";
const CATEGORIES: &str = "categories such as `[jan, feb, mar]`";
const RANGE: &str = "a range such as `0 --> 100`";
const CATEGORY: &[&str] = &["a category such as `jan` or `\"Q1 2024\"`"];
const NUMBER: &[&str] = &["a number such as `12`, `-3.5` or `.25`"];
const ARROW: &[&str] = &["`-->` and the end of the range"];
const PLOT_NAME: &str = "a plot name such as `Sales` or `\"Sales 2024\"`";
const VALUES: &str = "`[` and the values, such as `[1, 2, 3]`";
const POINT_LABEL: &str = "a point label such as `\"peak\"`";
const NEXT_VALUE: &str = "`,` and a value";
const CLOSE: &str = "`]`";
const AXIS_HINT: &str = "write an axis as `x-axis <title> [a, b, c]` or `x-axis <title> <min> --> <max>`, e.g. `x-axis Month [jan, feb]`";
const Y_AXIS_HINT: &str = "write the y axis as `y-axis <title> <min> --> <max>`, e.g. `y-axis Revenue 0 --> 100`; it takes no categories";
const PLOT_HINT: &str = "write a plot as `bar <name> [1, 2, 3]` or `line <name> [1, 2, 3]`";
const NUMBER_HINT: &str = "a value is a plain number such as `12`, `-3.5` or `.25` (no exponent), with an optional quoted label after it";
const DIGITS_HINT: &str = "after `x-axis` and `y-axis`, digits start a range: quote a title with digits, e.g. `\"Year 2024\"`";
/// v12's message for a chart without plots.
const NO_PLOT: &str = "No Plot to render, please provide a plot with some data";

/// Parses an XY chart. Never fails: problems are error diagnostics, in source order. Without
/// `pre`, the source is preprocessed here and the preprocessor's diagnostics are among them.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (XyChartModel, Vec<Diagnostic>) {
    parse_with_limits(src, pre, &naiad_core::limits::Limits::default())
}

/// [`parse`] under a render's limits: `maxNodes` caps the data points
/// (#721).
pub fn parse_with_limits(
    src: &str,
    pre: Option<&Preprocessed>,
    limits: &naiad_core::limits::Limits,
) -> (XyChartModel, Vec<Diagnostic>) {
    let owned;
    let given = pre.is_some();
    let pre = match pre {
        Some(p) => p,
        None => {
            owned = preprocess(src);
            &owned
        }
    };
    let utf = Utf16::new(src);
    let mut p = XyChartParser::new(&utf, pre, limits.max_nodes);
    p.header();
    p.document();
    let front = pre.front_matter.as_ref().and_then(|f| f.title.clone());
    let (model, plot_warning) = build_model(&p.nodes, front);
    if let Some(range) = plot_warning {
        p.diags.push(Diag {
            code: XYCHART_PLOT_BEFORE_AXIS,
            message: "Plots before this `x-axis` keep the x positions they had without it (on categories they are drawn at the start of the axis); put the `x-axis` before the plots.".into(),
            severity: Severity::Warning,
            range,
        });
    }
    let mut diagnostics: Vec<Diagnostic> = if given {
        Vec::new()
    } else {
        pre.diagnostics.clone()
    };
    diagnostics.extend(p.diags.iter().map(|d| Diagnostic {
        code: d.code.to_owned(),
        message: d.message.clone(),
        severity: d.severity,
        range: utf.range(d.range.0, d.range.1),
    }));
    let errors = pre
        .diagnostics
        .iter()
        .chain(&diagnostics)
        .any(|d| d.severity == Severity::Error);
    if model.plots.is_empty() && !errors {
        // Zero-width after the header, where the plots would go.
        let range = match p.header_end {
            Some(e) => utf.range(e, e),
            None => naiad_core::Range {
                start: pre.body_start,
                end: src.len(),
            },
        };
        diagnostics.push(Diagnostic {
            code: XYCHART_NO_PLOT.into(),
            message: NO_PLOT.into(),
            severity: Severity::Error,
            range,
        });
    }
    // In source order (stable, as JavaScript's sort).
    diagnostics.sort_by_key(|d| d.range.start);
    (model, diagnostics)
}

/// Thrown inside the parser after a diagnostic is recorded; caught at statement level.
struct Stop;

type Rule<T = ()> = Result<T, Stop>;

/// JavaScript `formatExpected`: `a`, `a or b`, `a, b or c`.
fn format_expected(names: &[&str]) -> String {
    match names {
        [] => "something else".into(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

/// `s.replace(/\n\s+/g, '\n')`.
fn drop_indents(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '\n' {
            while chars
                .peek()
                .is_some_and(|&n| naiad_core::preprocess::is_space(n))
            {
                chars.next();
            }
        }
    }
    out
}

/// A diagnostic in UTF-16 offsets.
struct Diag {
    code: &'static str,
    message: String,
    severity: Severity,
    range: (usize, usize),
}

/// A text as the grammar read it: words joined without blanks, or a string's contents.
#[derive(Debug, Clone)]
struct TextNode {
    /// Untrimmed, as jison built it.
    text: String,
    quoted: bool,
}

/// One value of a plot.
#[derive(Debug, Clone)]
struct PointNode {
    /// As written (`+2`, `.5`).
    value: String,
    label: Option<String>,
}

/// A statement the parser read.
#[derive(Debug, Clone)]
enum Node {
    Header {
        orientation: Option<String>,
    },
    Title(String),
    AccTitle(String),
    AccDescr(String),
    Axis {
        x: bool,
        title: Option<TextNode>,
        categories: Option<Vec<TextNode>>,
        data: Option<(String, String)>,
        range: (usize, usize),
    },
    Plot {
        kind: PlotKind,
        name: Option<TextNode>,
        points: Vec<PointNode>,
    },
}

struct XyChartParser<'a> {
    src: &'a [u16],
    v12: V12Text,
    lexed: Lexed,
    pos: usize,
    /// Each token's source range with the quotes and `accDescr {`/`}` next to it.
    outer_start: Vec<usize>,
    outer_end: Vec<usize>,
    /// Index of the last token consumed.
    last: usize,
    hint: Option<&'static str>,
    /// The unclosed string reported last, so recovery does not report it again.
    reported: Option<usize>,
    /// Whether an unclosed `accDescr {` was reported (once).
    unclosed_description: bool,
    diags: Vec<Diag>,
    lines: Option<LineIndex>,
    nodes: Vec<Node>,
    /// The end of the first header's span.
    header_end: Option<usize>,
    /// The integrator's cap on data points (`maxNodes`).
    max_nodes: f64,
    /// The data points so far, every plot's together.
    points: usize,
}

impl<'a> XyChartParser<'a> {
    fn new(utf: &'a Utf16, pre: &Preprocessed, max_nodes: f64) -> Self {
        let src = &utf.units[..];
        let body = utf.unit(pre.body_start);
        let v12 = v12_text(src, body);
        let lexed = lex(src, &v12);
        let (outer_start, outer_end) = outer_ranges(&lexed);
        let mut p = Self {
            src,
            v12,
            lexed,
            pos: 0,
            outer_start,
            outer_end,
            last: 0,
            hint: None,
            reported: None,
            unclosed_description: false,
            diags: Vec::new(),
            lines: None,
            nodes: Vec::new(),
            header_end: None,
            max_nodes,
            points: 0,
        };
        p.pos = p.skip(0);
        p
    }

    // ---- tokens -----------------------------------------------------------------------------

    fn tokens(&self) -> &TokenStream {
        &self.lexed.tokens
    }

    fn skip(&self, mut i: usize) -> usize {
        let last = self.tokens().len() - 1;
        while i < last && SKIPPED.has(self.tokens().kind[i]) {
            i += 1;
        }
        i.min(last)
    }

    fn kind_at(&self, j: usize) -> u16 {
        self.tokens().kind.get(j).copied().unwrap_or(kind::EOF)
    }

    fn kind(&self) -> u16 {
        self.kind_at(self.pos)
    }

    fn next(&mut self) -> usize {
        let from = self.pos;
        self.pos = self.skip(from + 1);
        from
    }

    fn start(&self, j: usize) -> usize {
        self.tokens().start.get(j).map_or(0, |&s| s as usize)
    }

    fn end(&self, j: usize) -> usize {
        self.tokens().end.get(j).map_or(0, |&s| s as usize)
    }

    fn is(&self, set: KindSet) -> bool {
        set.has(self.kind())
    }

    fn value(&self, j: usize) -> String {
        token_value(self.src, &self.v12, &self.lexed, j)
    }

    /// Whether blanks lie between the last token consumed and token `i`.
    fn blanks_before(&self, i: usize) -> bool {
        (self.last + 1..i).any(|j| self.tokens().kind.get(j) == Some(&t::BLANKS))
    }

    /// Consumes the current token; its text as v12 read it.
    fn take(&mut self) -> String {
        let text = self.value(self.pos);
        self.last = self.next();
        text
    }

    /// Consumes a token of `kinds` and returns its text, or fails.
    fn expect(&mut self, kinds: KindSet, names: &[&str]) -> Rule<String> {
        if !self.is(kinds) {
            return self.fail(names);
        }
        Ok(self.take())
    }

    /// `[start, end)` without the blanks at either end (unless that leaves nothing).
    fn trim(&self, start: usize, end: usize) -> (usize, usize) {
        let (mut s, mut e) = (start, end);
        while s < e && is_space(cu(self.src, s)) {
            s += 1;
        }
        while e > s && is_space(cu(self.src, e - 1)) {
            e -= 1;
        }
        if s < e { (s, e) } else { (start, end) }
    }

    /// The range from token `first` to the last token consumed, quotes and `}` included.
    fn span(&self, first: usize) -> (usize, usize) {
        self.trim(
            self.outer_start.get(first).copied().unwrap_or(0),
            self.outer_end.get(self.last).copied().unwrap_or(0),
        )
    }

    /// The kind of the next token after `i` that is not a comment.
    fn kind_after(&self, i: usize) -> u16 {
        let k = &self.tokens().kind;
        let mut j = i + 1;
        while j + 1 < k.len() && COMMENTS.has(k[j]) {
            j += 1;
        }
        self.kind_at(j)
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
        self.diags.push(Diag {
            code,
            message,
            severity: Severity::Error,
            range,
        });
    }

    fn here(&self) -> (usize, usize) {
        self.trim(self.start(self.pos), self.end(self.pos))
    }

    /// How an error message names the current token: at most 24 characters of one line.
    fn found(&self) -> String {
        let k = self.kind();
        if k == kind::EOF || k == t::EOF {
            return "the end of the text".into();
        }
        if k == kind::NEWLINE {
            return "a line break".into();
        }
        let (s, e) = self.here();
        let raw = string(&self.src[s..e]);
        let mut text = js_trim(&raw).to_owned();
        if text.is_empty() {
            text = js_trim(&self.value(self.pos)).to_owned();
        }
        let units: Vec<u16> = text.encode_utf16().collect();
        let mut line_end = units.len();
        for (i, &u) in units.iter().enumerate() {
            if matches!(u, 10 | 13 | 0x2028 | 0x2029) {
                line_end = i;
                break;
            }
        }
        let shown = &units[..line_end.min(24)];
        if shown.len() < units.len() {
            format!("`{}…`", string(shown))
        } else {
            format!("`{text}`")
        }
    }

    /// Reports what was found where `names` were expected, then stops the statement.
    fn fail<T>(&mut self, names: &[&str]) -> Rule<T> {
        let k = self.kind();
        // An unclosed quote swallows the rest of the text: that is the error to report.
        if k == t::STR {
            self.closed()?;
        }
        let at = self.here();
        if k == kind::ERROR {
            let ch = string(&self.src[self.start(self.pos)..self.end(self.pos)]);
            let message = if ch.is_empty() {
                match self.hint {
                    Some(h) => format!("Unexpected end of the line; {h}."),
                    None => "Unexpected end of the line.".to_owned(),
                }
            } else {
                let shown = if ch == "`" {
                    "`` ` ``".to_owned()
                } else {
                    format!("`{ch}`")
                };
                let why = if ch == "`" {
                    "a backtick can only be in a quoted text; markdown strings are not read"
                } else {
                    "quote the text to use it, e.g. `\"a (b)\"`"
                };
                format!("Unexpected character {shown}; {why}.")
            };
            self.error("UNEXPECTED_CHARACTER", message, at);
            return Err(Stop);
        }
        let mut message = format!("Expected {}, got {}.", format_expected(names), self.found());
        if let Some(w) = self.explain().or(self.hint) {
            message.pop();
            message.push_str(&format!("; {w}."));
        }
        self.error("UNEXPECTED", message, at);
        Err(Stop)
    }

    fn explain(&self) -> Option<&'static str> {
        if self.glued_comment() {
            return Some(
                "a `%%` comment right after a character takes that character with it: put a blank before `%%`",
            );
        }
        match self.kind() {
            t::COLON => Some("`:` can only be in a quoted text, e.g. `\"Q1: sales\"`"),
            t::XY_CHART => Some("`xychart` starts the chart, before its statements"),
            t::CHART_ORIENTATION => Some("`vertical` or `horizontal` goes right after `xychart`"),
            _ => None,
        }
    }

    /// Whether a `%%` comment glued to the character before it (which it took) ends right here.
    fn glued_comment(&self) -> bool {
        let k = &self.tokens().kind;
        let mut j = self.pos as isize - 1;
        while j >= 0 && SKIPPED.has(k[j as usize]) && k[j as usize] != kind::COMMENT {
            j -= 1;
        }
        if j < 0 || k[j as usize] != kind::COMMENT {
            return false;
        }
        let at = self.start(j as usize);
        cu(self.src, at) != u32::from(b'%')
            && naiad_core::parser_kit::starts_with(self.src, at + 1, "%%")
    }

    /// Runs one statement rule; on failure, skips to the end of the statement.
    fn statement(&mut self, rule: impl FnOnce(&mut Self) -> Rule) {
        self.hint = None;
        if rule(self).is_err() {
            self.recover();
        }
        self.hint = None;
    }

    fn sync_to(&mut self, set: KindSet) {
        while self.kind() != kind::EOF && !set.has(self.kind()) {
            self.next();
        }
    }

    /// Skips to the end of the statement, reporting an unclosed string on the way.
    fn recover(&mut self) {
        loop {
            self.sync_to(RESUME);
            if self.kind() != t::STR {
                return;
            }
            if self.unclosed() {
                self.sync_to(KindSet::of(&[kind::EOF]));
                return;
            }
            self.next();
        }
    }

    /// The string at the cursor must be closed.
    fn closed(&mut self) -> Rule {
        if self.unclosed() {
            return Err(Stop);
        }
        Ok(())
    }

    /// Whether the string at the cursor is unclosed; reported once if so.
    fn unclosed(&mut self) -> bool {
        let p = self.pos;
        if self.kind_after(p) == t::STRING_END {
            return false;
        }
        if self.reported == Some(p) {
            return true;
        }
        self.reported = Some(p);
        let quote = self.outer_start.get(p).copied().unwrap_or(self.start(p));
        let line = self.line_of(quote);
        self.error(
            "UNCLOSED_STRING",
            format!(
                "Unclosed string: the `\"` at line {line} has no closing `\"`. Add it after the text."
            ),
            (quote, quote + 1),
        );
        true
    }

    // ---- document ---------------------------------------------------------------------------

    /// `{ eol | Header }`: line breaks and headers before the first statement.
    fn header(&mut self) {
        loop {
            if self.is(EOL) {
                self.next();
            } else if self.kind() == t::XY_CHART {
                let first = self.pos;
                self.take();
                let mut orientation = None;
                if self.kind() == t::CHART_ORIENTATION {
                    orientation = Some(self.take());
                } else if !self.is(AFTER_STATEMENT) && self.kind() != t::XY_CHART {
                    let mut names = vec![ORIENTATION];
                    names.extend_from_slice(STATEMENT);
                    self.statement(|p| p.fail(&names));
                }
                if self.header_end.is_none() {
                    // The span as it stood after the header's own tokens.
                    self.header_end = Some(self.header_span_end(first, orientation.is_some()));
                }
                self.nodes.push(Node::Header { orientation });
            } else {
                return;
            }
        }
    }

    /// The end of a header's span: its keyword, or its orientation when it has one.
    fn header_span_end(&self, first: usize, oriented: bool) -> usize {
        let last = if oriented {
            self.last
        } else {
            // The keyword alone: `span(first)` right after `take()`.
            first
        };
        self.trim(
            self.outer_start.get(first).copied().unwrap_or(0),
            self.outer_end.get(last).copied().unwrap_or(0),
        )
        .1
    }

    /// `{ statement { eol } }`.
    fn document(&mut self) {
        loop {
            let k = self.kind();
            if k == kind::EOF {
                return;
            }
            if self.is(EOL) {
                self.next();
                continue;
            }
            self.statement(Self::stmt);
        }
    }

    /// The end of a statement; `names` are what else the statement could have gone on with.
    fn end_statement(&mut self, names: &[&str]) -> Rule {
        if !self.is(AFTER_STATEMENT) {
            let mut all = names.to_vec();
            all.push(LINE_END);
            return self.fail(&all);
        }
        Ok(())
    }

    fn stmt(&mut self) -> Rule {
        let k = self.kind();
        match k {
            t::TITLE => self.title(),
            t::X_AXIS | t::Y_AXIS => self.axis(k),
            t::LINE | t::BAR => self.plot(k),
            t::ACC_TITLE | t::ACC_DESCR => self.accessible(k),
            t::ACC_DESCR_MULTILINE_VALUE => self.multiline_description(),
            _ => self.fail(STATEMENT),
        }
    }

    /// `title <text>`.
    fn title(&mut self) -> Rule {
        self.take();
        let text = self.text(TITLE)?;
        self.end_statement(&[])?;
        self.nodes.push(Node::Title(js_trim(&text.text).to_owned()));
        Ok(())
    }

    /// `accTitle: …` or `accDescr: …`: the rest of the line, trimmed.
    fn accessible(&mut self, k: u16) -> Rule {
        self.take();
        // The value always follows: its rule matches the empty rest of a line too.
        let text = js_trim(&self.take()).to_owned();
        self.end_statement(&[])?;
        self.nodes.push(if k == t::ACC_TITLE {
            Node::AccTitle(text)
        } else {
            Node::AccDescr(text)
        });
        Ok(())
    }

    /// `accDescr { … }`: the text up to `}`, trimmed. Without the `}`, jison reads the text,
    /// then an empty description at the end; the chart keeps that empty one, so one warning
    /// says so.
    fn multiline_description(&mut self) -> Rule {
        let first = self.pos;
        let text = js_trim(&self.take()).to_owned();
        if self.kind_after(first) != t::ACC_DESCR_MULTILINE_END && !self.unclosed_description {
            self.unclosed_description = true;
            let at = self.outer_start.get(first).copied().unwrap_or(0);
            let line = self.line_of(at);
            self.diags.push(Diag {
                code: XYCHART_UNCLOSED_DESCRIPTION,
                message: format!(
                    "Unclosed description: the `accDescr {{` at line {line} has no closing `}}`, so the chart has no description. Add `}}` after the description."
                ),
                severity: Severity::Warning,
                range: (at, self.src.len().min(at + "accDescr".len())),
            });
        }
        self.end_statement(&[])?;
        self.nodes.push(Node::AccDescr(text));
        Ok(())
    }

    /// `x-axis [<text>] ( [<text>, …] | <min> --> <max> )`, or `y-axis` with a range only.
    fn axis(&mut self, k: u16) -> Rule {
        let first = self.pos;
        let x = k == t::X_AXIS;
        self.hint = Some(if x { AXIS_HINT } else { Y_AXIS_HINT });
        self.take();
        let data_names: &[&str] = if x { &[CATEGORIES, RANGE] } else { &[RANGE] };
        let mut title = None;
        if self.is(TEXT_START) {
            title = Some(self.text(&[])?);
        }
        let mut categories = None;
        let mut data = None;
        if x && self.kind() == t::SQUARE_BRACES_START {
            categories = Some(self.band()?);
        } else if self.kind() == t::NUMBER_WITH_DECIMAL {
            if title.as_ref().is_some_and(|t| !t.quoted) {
                self.hint = Some(DIGITS_HINT);
            }
            data = Some(self.range()?);
        } else if title.is_none() {
            let mut names = vec![AXIS_TITLE];
            names.extend_from_slice(data_names);
            return self.fail(&names);
        }
        let range = self.span(first);
        let given = categories.is_some() || data.is_some();
        self.end_statement(if given { &[] } else { data_names })?;
        self.nodes.push(Node::Axis {
            x,
            title,
            categories,
            data,
            range,
        });
        Ok(())
    }

    /// `[ <text> { , <text> } ]`.
    fn band(&mut self) -> Rule<Vec<TextNode>> {
        self.take();
        let mut categories = vec![self.text(CATEGORY)?];
        while self.kind() == t::COMMA {
            self.take();
            categories.push(self.text(CATEGORY)?);
        }
        self.expect(
            KindSet::of(&[t::SQUARE_BRACES_END]),
            &["`,` and a category", CLOSE],
        )?;
        Ok(categories)
    }

    /// `<min> --> <max>`.
    fn range(&mut self) -> Rule<(String, String)> {
        let min = self.take();
        self.expect(KindSet::of(&[t::ARROW_DELIMITER]), ARROW)?;
        self.hint = None;
        let max = self.expect(KindSet::of(&[t::NUMBER_WITH_DECIMAL]), NUMBER)?;
        Ok((min, max))
    }

    /// `bar [<text>] [ <point> { , <point> } ]` or `line …`.
    fn plot(&mut self, k: u16) -> Rule {
        self.hint = Some(PLOT_HINT);
        self.take();
        let mut name = None;
        if self.is(TEXT_START) {
            name = Some(self.text(&[])?);
        }
        let names: &[&str] = if name.is_some() {
            &[VALUES]
        } else {
            &[PLOT_NAME, VALUES]
        };
        self.expect(KindSet::of(&[t::SQUARE_BRACES_START]), names)?;
        self.hint = Some(NUMBER_HINT);
        let mut points = vec![self.point()?];
        while self.kind() == t::COMMA {
            self.take();
            points.push(self.point()?);
        }
        let last_labelled = points.last().is_some_and(|p| p.label.is_some());
        self.expect(
            KindSet::of(&[t::SQUARE_BRACES_END]),
            if last_labelled {
                &[NEXT_VALUE, CLOSE]
            } else {
                &[POINT_LABEL, NEXT_VALUE, CLOSE]
            },
        )?;
        self.end_statement(&[])?;
        self.nodes.push(Node::Plot {
            kind: if k == t::LINE {
                PlotKind::Line
            } else {
                PlotKind::Bar
            },
            name,
            points,
        });
        Ok(())
    }

    /// `<number> [<string>]`.
    fn point(&mut self) -> Rule<PointNode> {
        let first = self.pos;
        let value = self.expect(KindSet::of(&[t::NUMBER_WITH_DECIMAL]), NUMBER)?;
        let mut label = None;
        if self.kind() == t::STR {
            self.closed()?;
            label = Some(self.take());
        }
        self.points += 1;
        if let Some(m) = limit_breach(self.points, self.max_nodes, "data points") {
            let range = self.span(first);
            self.error("NODE_LIMIT", m, range);
        }
        Ok(PointNode { value, label })
    }

    /// jison's `text`: a run of `alphaNumToken`s, or a string. Blanks between two of the tokens
    /// are one space (#683, v12's fix mermaid-js/mermaid#8575; 12.2.0 joined them with none), so
    /// `title Sales Report` reads `Sales Report`; a line break after a blank is one of the blanks.
    fn text(&mut self, names: &[&str]) -> Rule<TextNode> {
        if !self.is(TEXT_START) {
            return self.fail(names);
        }
        if self.kind() == t::STR {
            self.closed()?;
            let text = self.take();
            return Ok(TextNode { text, quoted: true });
        }
        let mut text = self.take();
        while self.is(ALPHA_NUM) {
            if self.blanks_before(self.pos) {
                text.push(' ');
            }
            text.push_str(&self.take());
        }
        Ok(TextNode {
            text,
            quoted: false,
        })
    }
}

/// Each token's source range with the quotes and `accDescr {`/`}` jison matched next to it:
/// an opening one counts towards the next token, a closing one towards the token right before
/// it (adjacent in the text v12 lexed).
fn outer_ranges(l: &Lexed) -> (Vec<usize>, Vec<usize>) {
    let ts = &l.tokens;
    let mut os: Vec<usize> = ts.start.iter().map(|&s| s as usize).collect();
    let mut oe: Vec<usize> = ts.end.iter().map(|&s| s as usize).collect();
    let mut pending: Option<usize> = None;
    let mut prev: Option<usize> = None;
    for (i, &k) in ts.kind.iter().enumerate() {
        if COMMENTS.has(k) {
            continue;
        }
        if OPENS.has(k) {
            if pending.is_none() {
                pending = Some(ts.start[i] as usize);
            }
        } else if CLOSES.has(k) {
            let touches = prev.is_some_and(|p| l.text_end[p] == l.text_start[i]);
            if let (true, None, Some(p)) = (touches, pending, prev) {
                oe[p] = ts.end[i] as usize;
            }
            pending = None;
        } else if !SKIPPED.has(k) {
            if let Some(p) = pending {
                os[i] = p;
            }
            pending = None;
            prev = Some(i);
        }
    }
    (os, oe)
}

// ---- model ---------------------------------------------------------------------------------

/// The AST id of the plot at `index` (from 0): `plot:<index + 1>`.
fn plot_id(index: usize) -> String {
    format!("plot:{}", index + 1)
}

/// The id stem of each statement type, with `@n` for a repeat.
fn ids(nodes: &[Node]) -> Vec<String> {
    let mut seen: Vec<(&str, usize)> = Vec::new();
    let mut plots = 0;
    nodes
        .iter()
        .map(|n| {
            let stem = match n {
                Node::Plot { .. } => {
                    plots += 1;
                    return plot_id(plots - 1);
                }
                Node::Header { .. } => "header",
                Node::Title(_) => "title",
                Node::Axis { x: true, .. } => "x-axis",
                Node::Axis { x: false, .. } => "y-axis",
                Node::AccTitle(_) => "accTitle",
                Node::AccDescr(_) => "accDescr",
            };
            let count = match seen.iter_mut().find(|(s, _)| *s == stem) {
                Some((_, c)) => {
                    *c += 1;
                    *c
                }
                None => {
                    seen.push((stem, 1));
                    1
                }
            };
            if count == 1 {
                stem.to_owned()
            } else {
                format!("{stem}@{count}")
            }
        })
        .collect()
}

/// The x axis data a plot was read against.
#[derive(Debug, Clone, PartialEq)]
enum XData {
    Band(Vec<String>),
    Linear(f64, f64),
}

/// v12's DB, statement by statement.
struct Builder {
    x_title: String,
    x: XData,
    y_title: String,
    y_min: f64,
    y_max: f64,
    /// v12's `hasSetXAxis`.
    has_x: bool,
    /// v12's `hasSetYAxis`.
    has_y: bool,
    /// Counts the changes of `x`.
    x_version: usize,
    /// Each x axis data a plot was read against, once, with its version.
    axes: Vec<(usize, XData)>,
    /// Each plot's place in `axes`.
    seen: Vec<usize>,
    plots: Vec<Plot>,
}

/// Whether two x axes place the same x values alike (titles aside).
fn same_data(a: &XData, b: &XData) -> bool {
    match (a, b) {
        (XData::Linear(a0, a1), XData::Linear(b0, b1)) => a0 == b0 && a1 == b1,
        (XData::Band(a), XData::Band(b)) => a == b,
        _ => false,
    }
}

impl Builder {
    fn new() -> Self {
        Builder {
            x_title: String::new(),
            x: XData::Band(Vec::new()),
            y_title: String::new(),
            y_min: f64::INFINITY,
            y_max: f64::NEG_INFINITY,
            has_x: false,
            has_y: false,
            x_version: 0,
            axes: Vec::new(),
            seen: Vec::new(),
            plots: Vec::new(),
        }
    }

    fn set_x_range(&mut self, min: f64, max: f64) {
        self.x = XData::Linear(min, max);
        self.x_version += 1;
        self.has_x = true;
    }

    fn set_x_band(&mut self, categories: &[TextNode]) {
        self.x = XData::Band(
            categories
                .iter()
                .map(|c| js_trim(&c.text).to_owned())
                .collect(),
        );
        self.x_version += 1;
        self.has_x = true;
    }

    fn set_y_range(&mut self, min: f64, max: f64) {
        self.y_min = min;
        self.y_max = max;
        self.has_y = true;
    }

    /// A `bar` or `line` statement. Bar point labels are read and dropped, as in v12.
    fn add_plot(&mut self, kind: PlotKind, name: &str, points: &[(f64, String)]) {
        let values: Vec<f64> = points.iter().map(|p| p.0).collect();
        let index = self.plots.len();
        let data = self.transform(&values);
        let point_labels = (kind == PlotKind::Line)
            .then(|| {
                points
                    .iter()
                    .map(|p| js_trim(&p.1).to_owned())
                    .collect::<Vec<_>>()
            })
            .filter(|l| l.iter().any(|s| !s.is_empty()));
        if self.axes.last().is_none_or(|(v, _)| *v != self.x_version) {
            self.axes.push((self.x_version, self.x.clone()));
        }
        self.seen.push(self.axes.len() - 1);
        self.plots.push(Plot {
            ast: plot_id(index),
            kind,
            name: js_trim(name).to_owned(),
            index,
            values,
            data,
            point_labels,
        });
    }

    /// The indexes of the plots read against x axis data the final x axis does not have.
    fn plots_off_axis(&self) -> Vec<usize> {
        let off: Vec<bool> = self
            .axes
            .iter()
            .map(|(_, x)| !same_data(x, &self.x))
            .collect();
        (0..self.seen.len())
            .filter(|&i| off[self.seen[i]])
            .collect()
    }

    /// v12's `transformDataWithoutCategory`.
    fn transform(&mut self, values: &[f64]) -> Vec<Datum> {
        if values.is_empty() {
            return Vec::new();
        }
        if !self.has_x {
            let (pmin, pmax) = match self.x {
                XData::Linear(a, b) => (a, b),
                XData::Band(_) => (f64::INFINITY, f64::NEG_INFINITY),
            };
            self.set_x_range(jsnum::min(pmin, 1.0), jsnum::max(pmax, values.len() as f64));
        }
        let data: &[f64] = match &self.x {
            XData::Band(c) if values.len() > c.len() => &values[..c.len()],
            _ => values,
        };
        if !self.has_y {
            for &v in data {
                self.y_min = jsnum::min(self.y_min, v);
                self.y_max = jsnum::max(self.y_max, v);
            }
        }
        match &self.x {
            XData::Band(categories) => categories
                .iter()
                .enumerate()
                .map(|(i, c)| Datum {
                    x: c.clone(),
                    y: data.get(i).copied(),
                })
                .collect(),
            &XData::Linear(min, max) => {
                if data.len() == 1 {
                    return vec![Datum {
                        x: jsnum::to_string(min),
                        y: Some(data[0]),
                    }];
                }
                let step = (max - min) / (data.len() - 1) as f64;
                data.iter()
                    .enumerate()
                    .map(|(i, &y)| Datum {
                        x: jsnum::to_string(min + i as f64 * step),
                        y: Some(y),
                    })
                    .collect()
            }
        }
    }
}

/// Builds the model as v12's DB did, statement by statement: the last `title`, `accTitle`,
/// `accDescr` and orientation win. Also the range of the `x-axis` the plots-before-axis
/// warning points at, when there is one.
fn build_model(
    nodes: &[Node],
    front_title: Option<String>,
) -> (XyChartModel, Option<(usize, usize)>) {
    let ids = ids(nodes);
    let mut b = Builder::new();
    let mut orientation = None;
    let mut title: Option<(String, String)> = None;
    let mut acc_title = String::new();
    let mut acc_descr = String::new();
    let mut x_ast = None;
    let mut y_ast = None;
    let mut last_x: Option<(usize, usize)> = None;
    for (n, id) in nodes.iter().zip(&ids) {
        match n {
            Node::Header { orientation: o } => {
                if let Some(o) = o {
                    // v12's `setOrientation`: only `horizontal` as written turns the chart.
                    orientation = Some(if o == "horizontal" {
                        Orientation::Horizontal
                    } else {
                        Orientation::Vertical
                    });
                }
            }
            Node::Title(text) => title = Some((text.clone(), id.clone())),
            Node::AccTitle(text) => acc_title = text.clone(),
            Node::AccDescr(text) => acc_descr = drop_indents(text),
            Node::Axis {
                x,
                title,
                categories,
                data,
                range,
            } => {
                let text = title.as_ref().map_or("", |t| t.text.as_str());
                if *x {
                    if let Some(c) = categories {
                        b.set_x_band(c);
                    } else if let Some((min, max)) = data {
                        b.set_x_range(jsnum::parse_number(min), jsnum::parse_number(max));
                    }
                    b.x_title = js_trim(text).to_owned();
                    x_ast = Some(id.clone());
                    if categories.is_some() || data.is_some() {
                        last_x = Some(*range);
                    }
                } else {
                    if let Some((min, max)) = data {
                        b.set_y_range(jsnum::parse_number(min), jsnum::parse_number(max));
                    }
                    b.y_title = js_trim(text).to_owned();
                    y_ast = Some(id.clone());
                }
            }
            Node::Plot { kind, name, points } => {
                let points: Vec<(f64, String)> = points
                    .iter()
                    .map(|p| {
                        (
                            jsnum::parse_number(&p.value),
                            p.label.clone().unwrap_or_default(),
                        )
                    })
                    .collect();
                b.add_plot(*kind, name.as_ref().map_or("", |n| &n.text), &points);
            }
        }
    }
    let warning = last_x.filter(|_| !b.plots_off_axis().is_empty());
    let x_axis = match &b.x {
        XData::Band(categories) => XAxis::Band {
            title: b.x_title.clone(),
            categories: categories.clone(),
            ast: x_ast,
        },
        &XData::Linear(min, max) => XAxis::Linear {
            title: b.x_title.clone(),
            min,
            max,
            ast: x_ast,
        },
    };
    let empty = b.y_min > b.y_max && !b.has_y;
    let y_axis = YAxis {
        kind: "linear",
        title: b.y_title.clone(),
        min: if empty { 0.0 } else { b.y_min },
        max: if empty { 0.0 } else { b.y_max },
        explicit: b.has_y,
        ast: y_ast,
    };
    let (title, title_ast) = match title {
        Some((text, ast)) => (Some(text), Some(ast)),
        None => (front_title, None),
    };
    let mut model = XyChartModel {
        orientation,
        title,
        title_ast,
        acc_title,
        acc_descr,
        x_axis,
        y_axis,
        plots: b.plots,
        markdown_strings: Vec::new(),
    };
    // The in-text title alone: the front-matter one is never read as markdown.
    let in_text_title = model.title_ast.is_some();
    model.markdown_strings = markdown_strings(&model, in_text_title);
    (model, warning)
}

/// Whether a text was written as a quoted markdown string: backticks at both ends, none within.
/// Only a quoted text can hold a backtick, so the test needs no quote mark.
fn is_markdown_string(t: &str) -> bool {
    let b = t.as_bytes();
    b.len() >= 2 && b[0] == b'`' && b[b.len() - 1] == b'`' && !t[1..t.len() - 1].contains('`')
}

/// The model's texts written as a quoted markdown string, each once: the in-text `title`, the
/// axis titles, the categories, the plot names and the point labels.
fn markdown_strings(model: &XyChartModel, in_text_title: bool) -> Vec<String> {
    let mut texts: Vec<&str> = Vec::new();
    texts.push(if in_text_title {
        model.title.as_deref().unwrap_or("")
    } else {
        ""
    });
    texts.push(model.x_axis.title());
    texts.push(&model.y_axis.title);
    if let XAxis::Band { categories, .. } = &model.x_axis {
        texts.extend(categories.iter().map(String::as_str));
    }
    for p in &model.plots {
        texts.push(&p.name);
        if let Some(labels) = &p.point_labels {
            texts.extend(labels.iter().map(String::as_str));
        }
    }
    let mut out: Vec<String> = Vec::new();
    for t in texts {
        if is_markdown_string(t) && !out.iter().any(|s| s == t) {
            out.push(t.to_owned());
        }
    }
    out
}
