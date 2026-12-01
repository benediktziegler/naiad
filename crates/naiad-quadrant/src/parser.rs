// Ported from @mermaid-js/diagram-quadrant 13.0.0-alpha.2, `src/parser/parser.ts` and
// `src/parser/detect.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Quadrant parser: recursive descent over the lexer's tokens, producing a [`QuadrantModel`]
//! and diagnostics. The grammar is v12's `quadrant.jison`, ported rule for rule, so it accepts
//! and rejects what jison does. The parser reads the tokens jison returned: the quotes, `:::`,
//! `accDescr {`, `}`, the `,` between coordinates and the `]` are skipped, as are comments.
//! Values convert as v12's DB did: labels trimmed, styles checked as `parseStyles`. Unlike
//! jison it does not stop at the first error: it reports it, skips to the end of the statement
//! (a line break, `;` or the end of the text) and carries on.
//!
//! Not ported: the typed AST, symbols, statement spans and the completion probe that upstream's
//! language services use.

use naiad_core::parser_kit::{
    KindSet, LineIndex, TokenStream, Utf16, cu, esc_name, is_space, kind, string,
};
use naiad_core::preprocess::{Preprocessed, diagram_start, js_trim, preprocess};
use naiad_core::{Diagnostic, Severity};

use crate::lexer::{Lexed, V12Text, lex, token_value, v12_text};
use crate::model::{Axis, ClassDef, Point, PointStyles, QuadrantLabel, QuadrantModel, Text};
use crate::styles::apply_style;
use crate::tokens as t;

/// Whether `src` is a quadrant chart, as v12's detector saw it (`/^\s*quadrantChart/`,
/// case-sensitive, though the lexer is not).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("quadrantChart")
}

/// jison's `alphaNumToken`: what text starts with.
const TEXT_START: KindSet = KindSet::of(&[
    t::PUNCTUATION,
    t::AMP,
    t::NUM,
    t::ALPHA,
    t::COMMA,
    t::PLUS,
    t::EQUALS,
    t::MULT,
    t::DOT,
    t::BRKT,
    t::UNDERSCORE,
    t::UNICODE_TEXT,
]);
const LABEL_START: KindSet = KindSet(TEXT_START.0 | KindSet::of(&[t::STR, t::MD_STR]).0);
/// jison's `textNoTagsToken`: what text goes on with.
const TEXT_MORE: KindSet = KindSet(TEXT_START.0 | KindSet::of(&[t::SPACE, t::MINUS]).0);
/// jison's `idStringToken`, less its dead terminals: a `classDef` name.
const CLASS_NAME: KindSet = KindSet::of(&[
    t::ALPHA,
    t::NUM,
    t::MINUS,
    t::COMMA,
    t::COLON,
    t::AMP,
    t::BRKT,
    t::MULT,
    t::UNICODE_TEXT,
]);
/// jison's `styleComponent`, less its dead terminals.
const STYLE_PART: KindSet = KindSet::of(&[t::ALPHA, t::NUM, t::COLON, t::SPACE, t::BRKT, t::MINUS]);
/// jison's `eol`.
const EOL: KindSet = KindSet::of(&[kind::NEWLINE, t::SEMI, t::EOF]);
const STYLE_END: KindSet = KindSet(EOL.0 | KindSet::of(&[t::COMMA]).0);
const QUADRANTS: [u16; 4] = [t::QUADRANT_1, t::QUADRANT_2, t::QUADRANT_3, t::QUADRANT_4];
/// Text jison matched without returning a token, and comments: trivia to the parser.
const SKIPPED: KindSet = KindSet::of(&[
    kind::COMMENT,
    kind::DIRECTIVE,
    t::STRING_START,
    t::STRING_END,
    t::MD_STRING_START,
    t::MD_STRING_END,
    t::ACC_DESCR_MULTILINE,
    t::ACC_DESCR_MULTILINE_END,
    t::CLASS_MARKER,
    t::POINT_COMMA,
    t::POINT_END,
]);
/// Glue whose text counts towards the next token's range (an opening quote).
const OPENS: KindSet = KindSet::of(&[t::STRING_START, t::MD_STRING_START, t::ACC_DESCR_MULTILINE]);
/// Glue whose text counts towards the previous token's range (a closing quote, the `]`).
const CLOSES: KindSet = KindSet::of(&[
    t::STRING_END,
    t::MD_STRING_END,
    t::ACC_DESCR_MULTILINE_END,
    t::POINT_END,
]);
const COMMENTS: KindSet = KindSet::of(&[kind::COMMENT, kind::DIRECTIVE]);
/// Where recovery resumes, and the strings it checks on the way.
const RESUME: KindSet = KindSet(EOL.0 | KindSet::of(&[kind::EOF, t::STR, t::MD_STR]).0);

const LINE_END: &str = "a line break or `;`";
const LABEL: &[&str] = &["a label"];
const POINT_START: &[&str] = &["`: [x, y]`"];
const COORDINATE: &[&str] = &["a coordinate from 0 to 1"];
const STYLE: &[&str] = &["a style such as `radius: 10`"];
const STATEMENT: &[&str] = &[
    "a statement such as `title`, `x-axis`, `quadrant-1` or `classDef`",
    "a point such as `Name: [0.5, 0.5]`",
];
const COORDINATE_HINT: &str = "a coordinate is `0`, `1` or `0.` and digits, e.g. `0.25`; write a point as `Name: [0.25, 0.75]`";
const POINT_HINT: &str = "write a point as `Name: [x, y]`, e.g. `Campaign A: [0.3, 0.6]`";
const AXIS_HINT: &str = "write an axis as `x-axis <start> --> <end>`, e.g. `x-axis Low --> High`";
const QUADRANT_HINT: &str =
    "write a quadrant label as `quadrant-1 <label>`, e.g. `quadrant-1 Expand`";
const CLASS_DEF_HINT: &str = "write it as `classDef <name> <styles>` with one blank after `classDef`, e.g. `classDef hot radius: 10, color: #ff0000`";
const STYLES_HINT: &str = "styles are `radius: 10`, `color: #ff0000`, `stroke-color: #ff0000` and `stroke-width: 2px`, separated by `,`";

/// Parses a quadrant chart. Never fails: problems are error diagnostics. Without `pre`, the
/// source is preprocessed here and the preprocessor's diagnostics come first.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (QuadrantModel, Vec<Diagnostic>) {
    parse_with_limits(src, pre, &naiad_core::limits::Limits::default())
}

/// [`parse`] under a render's limits: more points than `max_nodes` is a
/// `NODE_LIMIT` error.
pub fn parse_with_limits(
    src: &str,
    pre: Option<&Preprocessed>,
    limits: &naiad_core::limits::Limits,
) -> (QuadrantModel, Vec<Diagnostic>) {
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
    let mut p = QuadrantParser::new(&utf, pre);
    p.max_nodes = limits.max_nodes;
    p.header();
    p.document();
    diagnostics.extend(p.diags.iter().map(|(code, message, (s, e))| Diagnostic {
        code: (*code).to_owned(),
        message: message.clone(),
        severity: Severity::Error,
        range: utf.range(*s, *e),
    }));
    let front = pre.front_matter.as_ref().and_then(|f| f.title.clone());
    let model = build_model(&p.nodes, front);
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

/// A label as the grammar read it: the text (untrimmed) and whether it was markdown.
#[derive(Debug, Clone)]
struct Label {
    text: String,
    markdown: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AxisName {
    X,
    Y,
}

/// A statement the parser read.
#[derive(Debug, Clone)]
enum Node {
    Header,
    Title(String),
    AccTitle(String),
    AccDescr(String),
    Axis {
        axis: AxisName,
        label: Label,
        arrow: bool,
        end: Option<Label>,
    },
    Quadrant {
        n: usize,
        label: Label,
    },
    Point {
        name: String,
        label: Label,
        x: String,
        y: String,
        styles: Vec<String>,
        class_name: Option<String>,
    },
    ClassDef {
        name: String,
        styles: Vec<String>,
    },
}

struct QuadrantParser<'a> {
    src: &'a [u16],
    v12: V12Text,
    lexed: Lexed,
    pos: usize,
    /// Each token's source range with the quotes and `]` next to it.
    outer_start: Vec<usize>,
    outer_end: Vec<usize>,
    /// Index of the last token consumed.
    last: usize,
    hint: Option<&'static str>,
    /// The unclosed string reported last, so recovery does not report it again.
    reported: Option<usize>,
    diags: Vec<(&'static str, String, (usize, usize))>,
    lines: Option<LineIndex>,
    nodes: Vec<Node>,
    max_nodes: f64,
    points: usize,
}

impl<'a> QuadrantParser<'a> {
    fn new(utf: &'a Utf16, pre: &Preprocessed) -> Self {
        let src = &utf.units[..];
        let body = utf.unit(pre.body_start);
        let directives: Vec<(usize, usize)> = pre
            .directives
            .iter()
            .map(|d| (utf.unit(d.range.start), utf.unit(d.range.end)))
            .collect();
        let v12 = v12_text(src, body, &directives);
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
            diags: Vec::new(),
            lines: None,
            nodes: Vec::new(),
            max_nodes: naiad_core::limits::DEFAULT_LIMITS.max_nodes,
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
        self.diags.push((code, message, range));
    }

    /// The current token's range, without the blanks a padded keyword takes.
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
        if k == t::SPACE {
            return "a blank".into();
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
        // An unclosed quote anywhere swallows the rest of the text: that is the error to report.
        if k == t::STR || k == t::MD_STR {
            self.closed(k)?;
        }
        let at = self.here();
        if k == kind::ERROR {
            let ch = string(&self.src[self.start(self.pos)..self.end(self.pos)]);
            let what = if ch.is_empty() {
                "Unexpected end of the line".to_owned()
            } else {
                format!("Unexpected character `{ch}`")
            };
            let why = if !ch.is_empty() && "()<>[]{}@^~|".contains(ch.as_str()) {
                Some("quote the label to use it, e.g. `\"a (b)\"`")
            } else {
                self.hint
            };
            let message = match why {
                Some(w) => format!("{what}; {w}."),
                None => format!("{what}."),
            };
            self.error("UNEXPECTED_CHARACTER", message, at);
            return Err(Stop);
        }
        let mut message = format!("Expected {}, got {}.", format_expected(names), self.found());
        let why = match k {
            t::COLON => Some("`:` can only be in a quoted label, e.g. `\"Q: x\"`"),
            t::QUADRANT => Some("`quadrantChart` starts the chart and comes only once"),
            _ => self.hint,
        };
        if let Some(w) = why {
            message.pop();
            message.push_str(&format!("; {w}."));
        }
        self.error("UNEXPECTED", message, at);
        Err(Stop)
    }

    /// Runs one statement rule; on failure, skips to the end of the statement.
    fn statement(&mut self, rule: fn(&mut Self) -> Rule) {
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
            let k = self.kind();
            if k != t::STR && k != t::MD_STR {
                return;
            }
            if self.unclosed(k) {
                self.sync_to(KindSet::of(&[kind::EOF]));
                return;
            }
            self.next();
        }
    }

    /// A string or markdown string at the cursor must be closed.
    fn closed(&mut self, k: u16) -> Rule {
        if self.unclosed(k) {
            return Err(Stop);
        }
        Ok(())
    }

    /// Whether the string at the cursor is unclosed; reported once if so.
    fn unclosed(&mut self, k: u16) -> bool {
        let p = self.pos;
        let close = if k == t::STR {
            t::STRING_END
        } else {
            t::MD_STRING_END
        };
        if self.kind_after(p) == close {
            return false;
        }
        if self.reported == Some(p) {
            return true;
        }
        self.reported = Some(p);
        let quote = self.outer_start.get(p).copied().unwrap_or(self.start(p));
        let (mark, closing) = if k == t::STR {
            ("\"", "\"")
        } else {
            ("\"`", "`\"")
        };
        let line = self.line_of(quote);
        self.error(
            "UNCLOSED_STRING",
            format!(
                "Unclosed string: the `{mark}` at line {line} has no closing `{closing}`. Add it after the text."
            ),
            (quote, quote + mark.len()),
        );
        true
    }

    // ---- document ---------------------------------------------------------------------------

    /// `{ eol | SPACE } QUADRANT`. Text before a later `quadrantChart` is one error, and the
    /// chart starts there; without a header at all, the rest is still read as statements.
    fn header(&mut self) {
        while self.kind() == t::SPACE || self.is(EOL) {
            self.next();
        }
        if self.kind() != t::QUADRANT {
            let at = self.tokens().kind[self.pos..]
                .iter()
                .position(|&k| k == t::QUADRANT)
                .map(|i| i + self.pos);
            let _ = self.fail::<()>(&["`quadrantChart`"]);
            let Some(at) = at else {
                self.recover();
                return;
            };
            while self.pos < at {
                self.next();
            }
        }
        self.take();
        self.nodes.push(Node::Header);
    }

    /// `{ { SPACE } [ statement ] eol }`.
    fn document(&mut self) {
        loop {
            let k = self.kind();
            if k == kind::EOF {
                break;
            }
            if k == t::SPACE || EOL.has(k) {
                self.next();
                continue;
            }
            self.statement(Self::stmt);
        }
    }

    /// The end of a statement; `names` are what else the statement could have gone on with.
    fn eol(&mut self, names: &[&str]) -> Rule {
        if !self.is(EOL) {
            let mut all = names.to_vec();
            all.push(LINE_END);
            return self.fail(&all);
        }
        Ok(())
    }

    fn stmt(&mut self) -> Rule {
        let k = self.kind();
        match k {
            t::TITLE | t::ACC_TITLE | t::ACC_DESCR => self.text_statement(k),
            t::ACC_DESCR_MULTILINE_VALUE => self.multiline_description(),
            t::X_AXIS | t::Y_AXIS => self.axis(k),
            t::QUADRANT_1 | t::QUADRANT_2 | t::QUADRANT_3 | t::QUADRANT_4 => self.quadrant(k),
            t::CLASS_DEF => self.class_def(),
            _ if LABEL_START.has(k) => self.point(),
            _ => self.fail(STATEMENT),
        }
    }

    /// `title …`, `accTitle: …`, `accDescr: …`: the rest of the line, trimmed.
    fn text_statement(&mut self, k: u16) -> Rule {
        self.take();
        let text = js_trim(&self.take()).to_owned();
        self.eol(&[])?;
        self.nodes.push(match k {
            t::TITLE => Node::Title(text),
            t::ACC_TITLE => Node::AccTitle(text),
            _ => Node::AccDescr(text),
        });
        Ok(())
    }

    /// `accDescr { … }`: the text up to `}`, trimmed.
    fn multiline_description(&mut self) -> Rule {
        let first = self.pos;
        let text = js_trim(&self.take()).to_owned();
        if self.kind_after(first) != t::ACC_DESCR_MULTILINE_END {
            // The range starts at `accDescr {`, which counts towards the value.
            let at = self.outer_start[first];
            let line = self.line_of(at);
            self.error(
                "UNCLOSED_DESCRIPTION",
                format!(
                    "Unclosed description: the `accDescr {{` at line {line} has no closing `}}`. Add `}}` after the description."
                ),
                (at, self.src.len().min(at + "accDescr".len())),
            );
            return Err(Stop);
        }
        self.eol(&[])?;
        self.nodes.push(Node::AccDescr(text));
        Ok(())
    }

    /// `x-axis <text> [--> [<text>]]`.
    fn axis(&mut self, k: u16) -> Rule {
        self.hint = Some(AXIS_HINT);
        self.take();
        let label = self.text()?;
        let mut end = None;
        let mut arrow = false;
        if self.kind() == t::AXIS_TEXT_DELIMITER {
            arrow = true;
            self.take();
            if self.is(LABEL_START) {
                end = Some(self.text()?);
            }
            self.eol(if end.is_some() { &[] } else { LABEL })?;
        } else {
            self.eol(&["`-->` and an end label"])?;
        }
        self.nodes.push(Node::Axis {
            axis: if k == t::X_AXIS {
                AxisName::X
            } else {
                AxisName::Y
            },
            label,
            arrow,
            end,
        });
        Ok(())
    }

    /// `quadrant-N <text>`.
    fn quadrant(&mut self, k: u16) -> Rule {
        self.hint = Some(QUADRANT_HINT);
        self.take();
        let label = self.text()?;
        self.eol(&[])?;
        let n = QUADRANTS.iter().position(|&q| q == k).unwrap_or(0) + 1;
        self.nodes.push(Node::Quadrant { n, label });
        Ok(())
    }

    /// `<text>[:::class] : [x, y] [styles]`.
    fn point(&mut self) -> Rule {
        let first = self.pos;
        let label = self.text()?;
        self.hint = Some(POINT_HINT);
        let class_name = if self.kind() == t::CLASS_NAME {
            Some(self.take())
        } else {
            None
        };
        self.expect(KindSet::of(&[t::POINT_START]), POINT_START)?;
        self.hint = Some(COORDINATE_HINT);
        let x = self.expect(KindSet::of(&[t::POINT_X]), COORDINATE)?;
        let y = self.expect(KindSet::of(&[t::POINT_Y]), COORDINATE)?;
        self.hint = Some(STYLES_HINT);
        let styles = if self.is(STYLE_PART) {
            self.styles()?
        } else {
            Vec::new()
        };
        self.eol(if styles.is_empty() {
            STYLE
        } else {
            &["`,` and a style"]
        })?;
        self.nodes.push(Node::Point {
            name: js_trim(&label.text).to_owned(),
            label,
            x,
            y,
            styles,
            class_name,
        });
        self.points += 1;
        if let Some(m) = naiad_core::limits::limit_breach(self.points, self.max_nodes, "points") {
            let range = self.span(first);
            self.error("NODE_LIMIT", m, range);
        }
        Ok(())
    }

    /// `classDef SPACE <name> SPACE <styles>`.
    fn class_def(&mut self) -> Rule {
        self.hint = Some(CLASS_DEF_HINT);
        self.take();
        self.expect(KindSet::of(&[t::SPACE]), &["a blank and a class name"])?;
        let mut name = self.expect(CLASS_NAME, &["a class name"])?;
        while self.is(CLASS_NAME) {
            name.push_str(&self.take());
        }
        if self.kind() == t::UNDERSCORE {
            self.hint = Some("a class name defined with `classDef` cannot hold `_`");
        }
        self.expect(KindSet::of(&[t::SPACE]), &["a blank and styles"])?;
        self.hint = Some(STYLES_HINT);
        let styles = self.styles()?;
        self.eol(&["`,` and a style"])?;
        self.nodes.push(Node::ClassDef { name, styles });
        Ok(())
    }

    /// `style { COMMA style }`, each style checked as v12's `parseStyles`.
    fn styles(&mut self) -> Rule<Vec<String>> {
        let mut out = vec![self.style()?];
        while self.kind() == t::COMMA {
            self.take();
            out.push(self.style()?);
        }
        Ok(out)
    }

    fn style(&mut self) -> Rule<String> {
        let first = self.pos;
        let mut raw = self.expect(STYLE_PART, STYLE)?;
        while self.is(STYLE_PART) {
            raw.push_str(&self.take());
        }
        let range = self.span(first);
        let text = js_trim(&raw).to_owned();
        // A style cut short by a syntax error is not checked: that error is the one reported.
        if self.is(STYLE_END)
            && let Some((code, message)) = apply_style(&text, &mut PointStyles::default())
        {
            self.error(code, message, range);
        }
        Ok(text)
    }

    /// The range from token `first` to the last token consumed, quotes and `]` included.
    fn span(&self, first: usize) -> (usize, usize) {
        self.trim(self.outer_start[first], self.outer_end[self.last])
    }

    /// jison's `text`: a word, a string or a markdown string, then words, blanks and `-`.
    fn text(&mut self) -> Rule<Label> {
        let k = self.kind();
        if !LABEL_START.has(k) {
            return self.fail(LABEL);
        }
        if k == t::STR || k == t::MD_STR {
            self.closed(k)?;
        }
        let mut text = self.take();
        while self.is(TEXT_MORE) {
            text.push_str(&self.take());
        }
        Ok(Label {
            text,
            markdown: k == t::MD_STR,
        })
    }
}

/// Each token's source range with the quotes and `]` jison matched next to it: an opening
/// quote counts towards the next token, a closing quote or `]` towards the token right before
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
            if touches && pending.is_none() {
                oe[prev.unwrap_or(0)] = ts.end[i] as usize;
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

/// `label(t, suffix)`: the text and suffix, trimmed.
fn label(t: &Label, suffix: &str) -> Text {
    Text {
        text: js_trim(&format!("{}{suffix}", t.text)).to_owned(),
        markdown: t.markdown,
    }
}

fn styles_of(styles: &[String]) -> PointStyles {
    let mut out = PointStyles::default();
    for s in styles {
        apply_style(s, &mut out);
    }
    out
}

/// Gives every node its id and builds the model as v12's DB did: the last `quadrant-N`,
/// `title`, `accTitle`, `accDescr` and `classDef` of a name win, an axis statement sets the
/// labels it names, points keep source order and repeats.
fn build_model(nodes: &[Node], front_title: Option<String>) -> QuadrantModel {
    // The kept node of each kind: the last quadrant-N, axis, axis end and classDef of a name.
    let mut kept_quadrant = [usize::MAX; 5];
    let mut kept_axis = [usize::MAX; 2];
    let mut kept_end = [usize::MAX; 2];
    let mut kept_class: std::collections::HashMap<&str, usize> = Default::default();
    for (i, n) in nodes.iter().enumerate() {
        match n {
            Node::Quadrant { n, .. } => kept_quadrant[*n] = i,
            Node::Axis { axis, end, .. } => {
                kept_axis[*axis as usize] = i;
                if end.is_some() {
                    kept_end[*axis as usize] = i;
                }
            }
            Node::ClassDef { name, .. } => {
                kept_class.insert(name, i);
            }
            _ => {}
        }
    }
    let mut statements = 0usize;
    let mut statement = || {
        statements += 1;
        format!("st:{statements}")
    };
    let mut seen: std::collections::HashMap<&str, usize> = Default::default();
    let mut class_at: std::collections::HashMap<&str, usize> = Default::default();
    let mut model = QuadrantModel::default();
    let mut title: Option<(String, String)> = None;
    let mut axes: [Option<Axis>; 2] = [None, None];
    for (i, n) in nodes.iter().enumerate() {
        match n {
            Node::Header => {
                statement();
            }
            Node::Title(text) => title = Some((text.clone(), statement())),
            Node::AccTitle(text) => {
                statement();
                model.acc_title = text.clone();
            }
            Node::AccDescr(text) => {
                statement();
                model.acc_descr = drop_indents(text);
            }
            Node::Quadrant { n, label: l } => {
                if kept_quadrant[*n] == i {
                    model.quadrants[*n - 1] = Some(QuadrantLabel {
                        ast: format!("q:{n}"),
                        label: label(l, ""),
                    });
                } else {
                    statement();
                }
            }
            Node::Axis {
                axis,
                label: l,
                arrow,
                end,
            } => {
                let a = *axis as usize;
                if kept_axis[a] != i {
                    statement();
                }
                if end.is_some() && kept_end[a] != i {
                    statement();
                }
                let name = if a == 0 { "x" } else { "y" };
                let slot = axes[a].get_or_insert_with(|| Axis {
                    ast: format!("ax:{name}"),
                    ..Axis::default()
                });
                let suffix = if *arrow && end.is_none() { " ⟶ " } else { "" };
                slot.start = Some(label(l, suffix));
                if let Some(e) = end {
                    slot.end = Some(label(e, ""));
                }
            }
            Node::Point {
                name,
                label: l,
                x,
                y,
                styles,
                class_name,
            } => {
                let count = seen.entry(name).or_insert(0);
                *count += 1;
                let ast = if *count == 1 {
                    format!("pt:{}", esc_name(name))
                } else {
                    format!("pt:{}@{count}", esc_name(name))
                };
                model.points.push(Point {
                    ast,
                    label: label(l, ""),
                    x: x.clone(),
                    y: y.clone(),
                    styles: styles_of(styles),
                    class_name: class_name.clone().filter(|c| !c.is_empty()),
                });
            }
            Node::ClassDef { name, styles } => {
                if kept_class.get(name.as_str()) != Some(&i) {
                    statement();
                }
                let def = ClassDef {
                    ast: format!("c:{}", esc_name(name)),
                    styles: styles_of(styles),
                };
                // The map keeps the first definition's place, as v12's `Map.set`.
                match class_at.get(name.as_str()) {
                    Some(&k) => model.classes[k].1 = def,
                    None => {
                        class_at.insert(name, model.classes.len());
                        model.classes.push((name.clone(), def));
                    }
                }
            }
        }
    }
    match title {
        Some((text, ast)) => {
            model.title = Some(text);
            model.title_ast = Some(ast);
        }
        None => model.title = front_title,
    }
    let [x, y] = axes;
    model.x_axis = x;
    model.y_axis = y;
    model
}
