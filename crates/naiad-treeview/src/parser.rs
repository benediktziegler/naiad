// Ported from @mermaid-js/diagram-treeview 13.0.0-beta.5, `src/parser/parser.ts`,
// `src/parser/detect.ts`, `src/parser/index.ts` and `src/parser/normalise.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! TreeView parser: recursive descent over the significant tokens, producing a
//! [`TreeViewModel`] and diagnostics. The grammar is v12's `treeView.langium`:
//!
//! ```text
//! TreeView: "treeView-beta" (ACC_DESCR | ACC_TITLE | TITLE)* TreeNode* EOF
//! TreeNode: INDENTATION? (QUOTED_NAME | BARE_NAME)
//!           (CLASS_ANNOTATION | ICON_ANNOTATION | DESC_ANNOTATION)*
//! ```
//!
//! Line breaks end nothing (v12 skipped them): a node may start on the line of the node before
//! it, an annotation may sit on the next line, and a blank at the end of a line is the indent of
//! the next node. The parser reads them only for its messages, its warnings and its recovery:
//! after an error it skips to the next token that starts a line and carries on.

use std::collections::HashMap;

use naiad_core::parser_kit::{
    LineIndex, SourceView, SourceViewOptions, TokenStream, Utf16, cu, is_space, kind, source_view,
    string,
};
use naiad_core::preprocess::{Preprocessed, diagram_start, js_trim, preprocess};
use naiad_core::{Diagnostic, Range, Severity};

use crate::boxdraw::{BoxDrawing, BoxErrorKind};
use crate::convert::{
    ACC_DESCR, ACC_TITLE, TITLE, acc_descr_value, acc_title_value, bare_value, class_value,
    desc_value, icon_value, indent_value, markdown_name, node_name, quoted_value, title_value,
};
use crate::lexer::{Lexed, lex, source_of};
use crate::model::{ParsedNode, TreeViewModel, build_tree};
use crate::tokens::{self as t, HEADER};

/// A node starts on the line of the node before it (v12 reads it as a node of its own).
pub const TREEVIEW_NODES_ON_ONE_LINE: &str = "TREEVIEW_NODES_ON_ONE_LINE";
/// The blank at the end of a line, or a line of blanks, is the indent of the node on the next
/// line.
pub const TREEVIEW_TRAILING_BLANK: &str = "TREEVIEW_TRAILING_BLANK";
/// An annotation at the start of a line belongs to the node before it.
pub const TREEVIEW_ANNOTATION_NEXT_LINE: &str = "TREEVIEW_ANNOTATION_NEXT_LINE";
/// A first name that starts with `title` (`title.txt`) is read as a `title` and the rest.
pub const TREEVIEW_NAME_READ_AS_TITLE: &str = "TREEVIEW_NAME_READ_AS_TITLE";

const TEXT: [u16; 3] = [t::TITLE, t::ACC_TITLE, t::ACC_DESCR];
const NAME: [u16; 2] = [t::QUOTED_NAME, t::BARE_NAME];
const ANNOTATION: [u16; 3] = [t::CLASS_ANNOTATION, t::ICON_ANNOTATION, t::DESC_ANNOTATION];
/// What may start a statement before the first node.
const DOC_NEXT: [u16; 7] = [
    t::TITLE,
    t::ACC_TITLE,
    t::ACC_DESCR,
    t::INDENTATION,
    t::QUOTED_NAME,
    t::BARE_NAME,
    kind::EOF,
];
/// What may start a statement once a node has started.
const NODE_NEXT: [u16; 4] = [t::INDENTATION, t::QUOTED_NAME, t::BARE_NAME, kind::EOF];
/// What may follow a blank before the first node.
const AFTER_BLANK: [u16; 5] = [
    t::QUOTED_NAME,
    t::BARE_NAME,
    t::TITLE,
    t::ACC_TITLE,
    t::ACC_DESCR,
];

/// Human names for what the parser expects.
const EXPECTED: [(&str, &[u16]); 4] = [
    ("`treeView-beta`", &[t::TREEVIEW_BETA]),
    ("a name (`index.js`, `src/` or `\"my file\"`)", &NAME),
    ("`title`, `accTitle:` or `accDescr`", &TEXT),
    ("the end of the text", &[kind::EOF]),
];

/// The most names an "Expected …" lists.
const MAX_EXPECTED: usize = 5;

fn names(kinds: &[u16]) -> Vec<&'static str> {
    let mut hit: Vec<usize> = kinds
        .iter()
        .filter_map(|k| EXPECTED.iter().position(|(_, ks)| ks.contains(k)))
        .collect();
    hit.sort_unstable();
    hit.dedup();
    hit.into_iter()
        .take(MAX_EXPECTED)
        .map(|g| EXPECTED[g].0)
        .collect()
}

/// `a`, `a or b`, `a, b or c`.
fn format_expected(names: &[&str]) -> String {
    match names {
        [] => "something else".into(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
    }
}

/// The annotation marks a name may not start with, and an example of each.
const MARKS: [(&str, &str); 3] = [
    (":::", ":::highlight"),
    ("##", "## notes"),
    ("icon(", "icon(file)"),
];

/// The longest text an error message quotes, in UTF-16 units.
const EXCERPT: usize = 24;

/// The first line of `text`, at most [`EXCERPT`] units, with `…` when anything is cut.
fn excerpt(text: &str) -> String {
    let line = text.split('\n').next().unwrap_or("");
    let units: Vec<u16> = line.encode_utf16().collect();
    if units.len() > EXCERPT || line.len() != text.len() {
        format!("{}…", string(&units[..units.len().min(EXCERPT)]))
    } else {
        line.to_owned()
    }
}

/// TreeView detection, as v12's detector saw the text: after the front matter, with directives
/// and `%%` comments removed, the text starts with `treeView-beta` (case-sensitive, no
/// boundary).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre).min(src.len())..].starts_with(HEADER)
}

/// Parses a treeView. Never fails: problems are error diagnostics. When `pre` is `None` the
/// source is preprocessed here and its diagnostics come first.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (TreeViewModel, Vec<Diagnostic>) {
    parse_with_limits(src, pre, &naiad_core::limits::Limits::default())
}

/// [`parse`] under a render's limits: `maxNodes` caps the nodes,
/// `maxDepth` their nesting (#721).
pub fn parse_with_limits(
    src: &str,
    pre: Option<&Preprocessed>,
    limits: &naiad_core::limits::Limits,
) -> (TreeViewModel, Vec<Diagnostic>) {
    let owned;
    let (pre, own) = match pre {
        Some(p) => (p, false),
        None => {
            owned = preprocess(src);
            (&owned, true)
        }
    };
    let utf = Utf16::new(src);
    let mut p = TreeViewParser::new(&utf, pre);
    if let BoxDrawing::Error(errors, _) = &p.lexed.box_drawing {
        for e in errors.clone() {
            p.box_error(e.kind, e.start, e.end, e.at);
        }
    }
    p.statement(TreeViewParser::header);
    p.document();
    let mut diagnostics: Vec<Diagnostic> = Vec::new();
    let mut found: Vec<(usize, Diagnostic)> = Vec::new();
    if own {
        for d in &pre.diagnostics {
            found.push((utf.unit(d.range.start), d.clone()));
        }
    }
    for (code, severity, message, (s, e)) in std::mem::take(&mut p.diags) {
        found.push((
            s,
            Diagnostic {
                code: code.to_owned(),
                message,
                severity,
                range: utf.range(s, e),
            },
        ));
    }
    for d in check_limits(&p.nodes, limits) {
        found.push((utf.unit(d.range.start), d));
    }
    // In source order, as upstream sorts them (stable).
    found.sort_by_key(|f| f.0);
    diagnostics.extend(found.into_iter().map(|f| f.1));
    let (nodes, roots) = build_tree(std::mem::take(&mut p.nodes));
    let mut model = TreeViewModel {
        roots,
        nodes,
        title: None,
        title_ast_id: None,
        acc_title: p.acc_title,
        acc_descr: p.acc_descr,
        acc_statements: p.acc_statements,
        warnings: diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Warning)
            .map(|d| d.code.clone())
            .collect(),
    };
    if !p.title.is_empty() {
        model.title = Some(p.title);
        model.title_ast_id = p.title_ast_id;
    } else if let Some(front) = pre.front_matter.as_ref().and_then(|f| f.title.clone())
        && !front.is_empty()
    {
        model.title = Some(front);
    }
    (model, diagnostics)
}

/// The integrator's limits (#721): the node over `maxNodes`, and the first node nested deeper
/// than `maxDepth` (a top node is 0 deep; a node sits under the nodes before it at lower levels).
fn check_limits(nodes: &[ParsedNode], limits: &naiad_core::limits::Limits) -> Vec<Diagnostic> {
    use naiad_core::limits::{check_depth, check_limit};
    let mut out: Vec<Diagnostic> = nodes
        .iter()
        .enumerate()
        .filter_map(|(i, n)| check_limit("NODE_LIMIT", i + 1, limits.max_nodes, "nodes", n.range))
        .collect();
    let mut stack: Vec<usize> = Vec::new();
    let depths = nodes.iter().map(|n| {
        while stack.last().is_some_and(|&level| n.level <= level) {
            stack.pop();
        }
        let depth = stack.len();
        stack.push(n.level);
        (depth, n.range)
    });
    out.extend(check_depth(depths, limits.max_depth));
    out
}

/// A range in UTF-16 units.
type Span = (usize, usize);

type Found = (&'static str, Severity, String, Span);

/// Recorded after a diagnostic; the statement loop recovers.
struct Stop;

type Rule<T = ()> = Result<T, Stop>;

/// The significant tokens (no trivia, no line breaks), each with its index in the stream and
/// whether a line break comes before it.
struct LineView {
    kind: Vec<u16>,
    start: Vec<usize>,
    end: Vec<usize>,
    index: Vec<usize>,
    line_start: Vec<bool>,
}

fn line_view(stream: &TokenStream) -> LineView {
    let mut v = LineView {
        kind: Vec::new(),
        start: Vec::new(),
        end: Vec::new(),
        index: Vec::new(),
        line_start: Vec::new(),
    };
    let mut line = true;
    for j in 0..stream.len() {
        let k = stream.kind[j];
        if k == kind::NEWLINE {
            line = true;
        }
        if matches!(
            k,
            kind::COMMENT | kind::DIRECTIVE | kind::SPACE | kind::NEWLINE
        ) {
            continue;
        }
        v.kind.push(k);
        v.start.push(stream.start[j] as usize);
        v.end.push(stream.end[j] as usize);
        v.index.push(j);
        v.line_start.push(line);
        line = false;
    }
    v
}

struct TreeViewParser<'a> {
    src: &'a [u16],
    view: SourceView,
    lexed: Lexed,
    t: LineView,
    i: usize,
    /// Where the statement that failed stopped.
    failed_at: usize,
    diags: Vec<Found>,
    lines: Option<LineIndex>,
    /// Mentions per id base, for the `@n` suffixes.
    mentions: HashMap<&'static str, usize>,
    nodes: Vec<ParsedNode>,
    /// Whether a node has started: `title`, `accTitle` and `accDescr` are allowed only before.
    started: bool,
    /// Whether the statement before is a node.
    after_node: bool,
    /// The `TREEVIEW_NODES_ON_ONE_LINE` warning of the current line.
    one_line: bool,
    title: String,
    title_ast_id: Option<String>,
    acc_title: String,
    acc_descr: String,
    acc_statements: bool,
    utf: &'a Utf16,
}

impl<'a> TreeViewParser<'a> {
    fn new(utf: &'a Utf16, pre: &Preprocessed) -> Self {
        let src = &utf.units[..];
        let body = utf.unit(pre.body_start);
        let mut directives: Vec<(usize, usize)> = pre
            .directives
            .iter()
            .map(|d| (utf.unit(d.range.start), utf.unit(d.range.end)))
            .collect();
        directives.sort_by_key(|d| d.0);
        let view = source_view(src, body, &directives, SourceViewOptions::default());
        let lexed = lex(src, body, &view);
        let t = line_view(&lexed.tokens);
        Self {
            src,
            view,
            lexed,
            t,
            i: 0,
            failed_at: 0,
            diags: Vec::new(),
            lines: None,
            mentions: HashMap::new(),
            nodes: Vec::new(),
            started: false,
            after_node: false,
            one_line: false,
            title: String::new(),
            title_ast_id: None,
            acc_title: String::new(),
            acc_descr: String::new(),
            acc_statements: false,
            utf,
        }
    }

    // ---- tokens -----------------------------------------------------------------------------

    fn kind_at(&self, j: Option<usize>) -> u16 {
        j.and_then(|j| self.t.kind.get(j).copied())
            .unwrap_or(kind::EOF)
    }

    fn kind(&self) -> u16 {
        self.kind_at(Some(self.i))
    }

    fn range(&self, j: usize) -> Span {
        (
            self.t.start.get(j).copied().unwrap_or(0),
            self.t.end.get(j).copied().unwrap_or(0),
        )
    }

    /// The range of the token at `j` without the blanks it starts or ends with.
    fn trimmed(&self, j: usize) -> Span {
        let (mut s, mut e) = self.range(j);
        while s < e && matches!(cu(self.src, s), 32 | 9) {
            s += 1;
        }
        while e > s && matches!(cu(self.src, e - 1), 32 | 9) {
            e -= 1;
        }
        (s, e)
    }

    /// Whether a line break comes before the token at `j`.
    fn starts_line(&self, j: usize) -> bool {
        self.t.line_start.get(j).copied().unwrap_or(false)
    }

    /// Whether the token at `j` ends where the next one starts.
    fn glued(&self, j: Option<usize>) -> bool {
        let Some(j) = j else { return false };
        match (self.t.end.get(j), self.t.start.get(j + 1)) {
            (Some(e), Some(s)) => e == s,
            _ => false,
        }
    }

    /// A token's text as v12's lexer read it.
    fn text(&self, j: usize) -> String {
        let index = self
            .t
            .index
            .get(j)
            .copied()
            .unwrap_or(self.lexed.tokens.len().saturating_sub(1));
        string(&self.lexed.text(index, self.src, &self.view))
    }

    /// `id`, then `id@2`, `id@3`, …
    fn id(&mut self, base: &'static str) -> String {
        let n = self.mentions.entry(base).or_insert(0);
        *n += 1;
        if *n == 1 {
            base.to_owned()
        } else {
            format!("{base}@{n}")
        }
    }

    // ---- errors and recovery ----------------------------------------------------------------

    fn line_of(&mut self, at: usize) -> usize {
        let src = self.src;
        self.lines
            .get_or_insert_with(|| LineIndex::new(src))
            .line(at)
            + 1
    }

    /// How an error message names the token at `j`.
    fn found(&self, j: usize) -> String {
        match self.kind_at(Some(j)) {
            kind::EOF => "the end of the text".into(),
            t::INDENTATION => "a blank".into(),
            _ => format!("`{}`", excerpt(js_trim(&self.text(j)))),
        }
    }

    fn error(&mut self, code: &'static str, message: String, at: Span) {
        self.diags.push((code, Severity::Error, message, at));
    }

    fn warning(&mut self, code: &'static str, message: String, at: Span) {
        self.diags.push((code, Severity::Warning, message, at));
    }

    /// Records an error and stops the statement.
    fn stop<T>(&mut self, code: &'static str, message: String, at: Span) -> Rule<T> {
        self.error(code, message, at);
        self.failed_at = self.i;
        Err(Stop)
    }

    /// Reports what was found where one of `want` was expected, then stops the statement.
    fn fail<T>(&mut self, want: &[u16], hint: Option<&str>) -> Rule<T> {
        if self.kind() == kind::ERROR {
            return self.bad_characters();
        }
        let message = format!(
            "Expected {}, got {}{}.",
            format_expected(&names(want)),
            self.found(self.i),
            hint.map(|h| format!("; {h}")).unwrap_or_default()
        );
        let at = self.range(self.i);
        self.stop("UNEXPECTED", message, at)
    }

    /// Whether a `)` follows `at` on its line.
    fn closed_on_line(&self, at: usize) -> bool {
        for &c in &self.src[at.min(self.src.len())..] {
            match c {
                0x29 => return true,
                10 | 13 => return false,
                _ => {}
            }
        }
        false
    }

    /// Text no token rule matched.
    fn bad_characters<T>(&mut self) -> Rule<T> {
        let at = self.range(self.i);
        let c = cu(self.src, at.0);
        let line = self.line_of(at.0);
        if c == u32::from(b'"') || c == u32::from(b'\'') {
            let q = char::from_u32(c).unwrap_or('"');
            return self.stop(
                "UNCLOSED_STRING",
                format!(
                    "Unclosed name: the `{q}` at line {line} has no closing `{q}`. Add `{q}` after the name."
                ),
                at,
            );
        }
        let prev = self.i.checked_sub(1);
        let at_start = self.starts_line(self.i)
            || (self.kind_at(prev) == t::INDENTATION && prev.is_some_and(|p| self.starts_line(p)));
        let mark = MARKS
            .iter()
            .find(|(m, _)| naiad_core::parser_kit::starts_with(self.src, at.0, m));
        let mut why = format!(
            "`{}` is not part of a name or an annotation",
            excerpt(&self.text(self.i))
        );
        match mark {
            Some((m, example)) if at_start => {
                why = format!(
                    "`{m}` annotates the name before it on its line, so a line cannot start with it: write the name first (`index.js {example}`), or put a name that starts so in quotes"
                );
            }
            Some((m, example)) if self.kind_at(prev) == t::QUOTED_NAME && self.glued(prev) => {
                why = format!(
                    "`{m}` after a quoted name needs a blank before it, as in `\"my file\" {example}`"
                );
            }
            Some((m, _)) if *m == "icon(" && !self.closed_on_line(at.0) => {
                return self.stop(
                    "UNCLOSED_ICON",
                    format!(
                        "Unclosed icon: the `icon(` at line {line} has no closing `)`. Add `)` after the icon name, as in `icon(logos:react)`."
                    ),
                    at,
                );
            }
            Some((m, _)) if *m == "icon(" => {
                why = "`icon(` needs its `)`, and an icon name is letters, digits, `-` and `_`, with an optional `pack:` before it, as in `icon(logos:react)`".into();
            }
            _ => {}
        }
        self.stop(
            "UNEXPECTED_CHARACTER",
            format!("Unexpected character at line {line}: {why}."),
            at,
        )
    }

    /// A box-drawing error (v12's box pass threw), at its source line and column.
    fn box_error(&mut self, kind: BoxErrorKind, s: usize, e: usize, at: usize) {
        let start = source_of(&self.view, at);
        let end = if e > s {
            source_of(&self.view, e - 1) + 1
        } else {
            start
        };
        let line = self.line_of(start);
        match kind {
            BoxErrorKind::EmptyNode => self.error(
                "BOX_EMPTY_NODE",
                format!(
                    "Empty node: line {line} has a box-drawing prefix and no name after it. Write a name after the prefix, or remove the line."
                ),
                (start, end),
            ),
            BoxErrorKind::Indent => {
                let mut b = start;
                while b < end && is_space(cu(self.src, b)) {
                    b += 1;
                }
                self.error(
                    "BOX_UNEXPECTED_INDENT",
                    format!(
                        "Unexpected indentation: line {line} starts with blanks but has no `├──` or `└──` prefix, and the diagram is drawn with box-drawing lines. Write the prefix before its name, or remove the blanks."
                    ),
                    (start, b),
                );
            }
        }
    }

    /// After an error, skips to the next token that starts a line.
    fn recover(&mut self, from: usize) {
        let mut j = if self.failed_at > from {
            self.failed_at
        } else {
            from + 1
        };
        let n = self.t.kind.len();
        while j < n && self.kind_at(Some(j)) != kind::EOF && !self.starts_line(j) {
            j += 1;
        }
        self.i = j.min(n.saturating_sub(1));
        self.after_node = false;
        self.one_line = false;
    }

    /// Runs one statement rule; on failure, recovers.
    fn statement(&mut self, rule: fn(&mut Self) -> Rule) {
        let from = self.i;
        if rule(self).is_err() {
            self.recover(from);
        }
    }

    // ---- rules ------------------------------------------------------------------------------

    /// `"treeView-beta"`
    fn header(&mut self) -> Rule {
        if self.kind() != t::TREEVIEW_BETA {
            let text = self.text(self.i);
            let mut hint = "a treeView starts with `treeView-beta`, alone on its line".to_owned();
            if self.kind() == t::BARE_NAME && text.starts_with(HEADER) {
                let rest = &text[HEADER.len()..];
                hint = if rest.starts_with(|c: char| is_space(c as u32) || c == '%') {
                    "nothing may follow `treeView-beta` on its line, not even blanks or a `%%` comment"
                        .into()
                } else {
                    format!(
                        "`{}` is not a diagram type: write `treeView-beta`",
                        excerpt(js_trim(&text))
                    )
                };
            }
            return self.fail(&[t::TREEVIEW_BETA], Some(&hint));
        }
        self.i += 1;
        Ok(())
    }

    /// `(ACC_DESCR | ACC_TITLE | TITLE)* TreeNode* EOF`
    fn document(&mut self) {
        loop {
            let k = self.kind();
            if k == kind::EOF {
                return;
            }
            if TEXT.contains(&k) {
                self.statement(Self::text_statement);
            } else {
                self.statement(Self::node);
            }
        }
    }

    /// `(ACC_DESCR | ACC_TITLE | TITLE)`: the last of each wins; only before the first node.
    fn text_statement(&mut self) -> Rule {
        let k = self.kind();
        let word = match k {
            t::TITLE => TITLE,
            t::ACC_TITLE => ACC_TITLE,
            _ => ACC_DESCR,
        };
        if self.started {
            return self.late_text(word);
        }
        let j = self.i;
        self.i += 1;
        let image = self.text(j);
        let id = self.id(word);
        match k {
            t::TITLE => {
                self.title = title_value(&image);
                self.title_ast_id = Some(id);
                if js_trim(&image) == TITLE {
                    self.title_trap(j);
                }
            }
            t::ACC_TITLE => {
                self.acc_title = acc_title_value(&image);
                self.acc_statements = true;
            }
            _ => {
                self.acc_descr = acc_descr_value(&image);
                self.acc_statements = true;
            }
        }
        self.after_node = false;
        self.one_line = false;
        Ok(())
    }

    /// The text statement at the cursor comes after a node (v12 allows them only before).
    fn late_text(&mut self, word: &str) -> Rule {
        let j = self.i;
        let glued = self.kind_at(Some(j + 1)) == t::BARE_NAME && self.glued(Some(j));
        let why = if glued {
            let name = format!(
                "{}{}",
                js_trim(&self.text(j)),
                bare_value(&self.text(j + 1))
            );
            format!(
                "the name `{}` is read as `{word}`: put it in quotes, `\"{}\"`",
                excerpt(&name),
                excerpt(&name)
            )
        } else {
            "`title`, `accTitle` and `accDescr` go before the first node".to_owned()
        };
        self.fail(&NODE_NEXT, Some(&why))
    }

    /// A `title` glued to a bare name: the first node `title.txt` is a title and `.txt`.
    fn title_trap(&mut self, j: usize) {
        if self.kind_at(Some(j + 1)) != t::BARE_NAME || !self.glued(Some(j)) {
            return;
        }
        let rest = bare_value(&self.text(j + 1));
        let name = format!("{TITLE}{rest}");
        let at = (self.trimmed(j).0, self.trimmed(j + 1).1);
        self.warning(
            TREEVIEW_NAME_READ_AS_TITLE,
            format!(
                "`{}` is read as an empty `title` and a node `{}`. Put the name in quotes, `\"{}\"`.",
                excerpt(&name),
                excerpt(&rest),
                excerpt(&name)
            ),
            at,
        );
    }

    /// `TreeNode: INDENTATION? (QUOTED_NAME | BARE_NAME) (annotation)*`
    fn node(&mut self) -> Rule {
        let first = !self.started;
        self.started = true;
        let blank = if self.kind() == t::INDENTATION {
            self.i += 1;
            Some(self.i - 1)
        } else {
            None
        };
        let want: &[u16] = match (blank, first) {
            (None, true) => &DOC_NEXT,
            (None, false) => &NODE_NEXT,
            (Some(_), true) => &AFTER_BLANK,
            (Some(_), false) => &NAME,
        };
        let level = blank.map_or(0, |b| indent_value(&self.text(b)));
        let k = self.kind();
        if k != t::QUOTED_NAME && k != t::BARE_NAME {
            return self.not_name(blank, want);
        }
        let head = self.i;
        self.i += 1;
        self.line_warnings(blank, head);
        let image = self.text(head);
        let quoted = k == t::QUOTED_NAME;
        let (name, directory) = node_name(if quoted {
            quoted_value(&image)
        } else {
            bare_value(&image)
        });
        let mut name_range = self.trimmed(head);
        if quoted {
            name_range.1 = self.range(head).1;
        }
        let mut node = ParsedNode {
            name,
            // A quoted name wholly in backticks, with no backtick inside, is a markdown string.
            markdown: quoted && markdown_name(&quoted_value(&image)),
            directory,
            level,
            range: Range::default(),
            icon: None,
            css_class: None,
            description: None,
        };
        let mut end = name_range.1;
        while ANNOTATION.contains(&self.kind()) {
            end = self.annotation(&mut node);
        }
        node.range = self.utf.range(name_range.0, end);
        self.nodes.push(node);
        self.after_node = true;
        Ok(())
    }

    /// One annotation of `node`: the last of each kind wins. Returns its end.
    fn annotation(&mut self, node: &mut ParsedNode) -> usize {
        let j = self.i;
        let k = self.kind();
        self.i += 1;
        let image = self.text(j);
        let range = self.trimmed(j);
        if self.starts_line(j) {
            self.warning(
                TREEVIEW_ANNOTATION_NEXT_LINE,
                format!(
                    "`{}` starts a line, so it annotates `{}`, the node before it. Write it after that name, on its line.",
                    excerpt(js_trim(&image)),
                    excerpt(&node.name)
                ),
                range,
            );
        }
        match k {
            t::CLASS_ANNOTATION => node.css_class = Some(class_value(&image)),
            t::ICON_ANNOTATION => node.icon = Some(icon_value(&image)),
            _ => node.description = Some(desc_value(&image)),
        }
        range.1
    }

    /// The token after a node's indent (or where a node starts) is no name.
    fn not_name(&mut self, blank: Option<usize>, want: &[u16]) -> Rule {
        let k = self.kind();
        if let Some(b) = blank
            && (k == t::INDENTATION || k == kind::EOF)
        {
            return self.stray_blank(b);
        }
        if k == t::TREEVIEW_BETA {
            return self.fail(
                want,
                Some(
                    "a treeView has one `treeView-beta`, at its start: write `\"treeView-beta\"` for a node of that name",
                ),
            );
        }
        if ANNOTATION.contains(&k) {
            return self.fail(
                want,
                Some("an annotation follows the name it belongs to, as in `index.js :::highlight`"),
            );
        }
        self.fail(want, None)
    }

    /// Where the blank run at `blank` is, for messages: whether it is on a line of its own.
    fn blank_at(&mut self, blank: usize) -> (bool, String) {
        let r = self.range(blank);
        let line = self.line_of(r.0);
        if self.starts_line(blank) {
            return (true, format!("line {line} holds only blanks"));
        }
        if cu(self.src, r.1) == u32::from(b'%') {
            return (
                false,
                format!("there is a blank before the `%%` comment on line {line}"),
            );
        }
        (false, format!("there is a blank at the end of line {line}"))
    }

    /// A blank run with no name after it on its line.
    fn stray_blank(&mut self, blank: usize) -> Rule {
        let (own, place) = self.blank_at(blank);
        let next = if self.kind() == kind::EOF {
            "and no node follows it"
        } else {
            "and the next node has an indent of its own"
        };
        let at = self.range(blank);
        self.stop(
            "STRAY_BLANK",
            format!(
                "Unexpected blank: {place}, which a treeView reads as the indent of the next node, {next}. Remove {}.",
                if own { "the blanks" } else { "it" }
            ),
            at,
        )
    }

    /// Warnings at a node's start: a second node on a line, and an indent that is a blank at
    /// the end of the line before, or a line of blanks.
    fn line_warnings(&mut self, blank: Option<usize>, head: usize) {
        let same_line = !self.starts_line(head) && blank.is_none_or(|b| !self.starts_line(b));
        if !same_line {
            self.one_line = false;
        }
        if same_line && self.after_node && !self.one_line {
            let shown = self.found(head);
            let at = self.range(head);
            self.warning(
                TREEVIEW_NODES_ON_ONE_LINE,
                format!(
                    "{shown} starts a second node on this line. It is read as a node of its own, indented by the blanks before it, so it may nest under the node before it. Put each node on its own line."
                ),
                at,
            );
            self.one_line = true;
        }
        if let Some(b) = blank
            && self.starts_line(head)
        {
            let (own, place) = self.blank_at(b);
            let at = self.range(b);
            self.warning(
                TREEVIEW_TRAILING_BLANK,
                format!(
                    "This node is indented by the blanks before it, and {place}: a treeView reads the blanks before a name as its indent, wherever they are. Remove {}.",
                    if own { "them" } else { "it" }
                ),
                at,
            );
        }
    }
}
