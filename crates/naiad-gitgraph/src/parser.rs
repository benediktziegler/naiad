// Ported from @mermaid-js/parser 2.0.1, `src/language/gitGraph/gitGraph.langium`,
// `src/language/common/common.langium` and `src/language/common/valueConverter.ts`, and from
// mermaid 12.3.0, `src/diagrams/git/gitGraphParser.ts`, `src/diagrams/git/gitGraphDetector.ts`
// and `src/diagrams/common/populateCommonDb.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The git graph parser. Mermaid 12 parses with Langium and then runs each statement against
//! the DB; any lexer or parser error, or an error the DB throws, fails the diagram. naiad stops
//! at the first one.

use naiad_core::preprocess::{Preprocessed, diagram_start, is_space, js_trim, preprocess};
use naiad_core::v12::{Cleaned, clean};
use naiad_core::{Diagnostic, Range};

use crate::config::GitGraphConfig;
use crate::db::{Db, DbError, NODE_LIMIT};
use crate::lexer::{Kind, Token, lex};
use crate::model::{CommitType, Direction, GitGraphModel};

/// Whether `src` is a git graph, as v12's detector sees it (`/^\s*gitGraph/`).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("gitGraph")
}

/// Langium's `convertString`: the quotes dropped and backslash escapes read.
fn convert_string(image: &str) -> String {
    let inner = &image[1..image.len() - 1];
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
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
            Some(c) => out.push(c),
            None => {}
        }
    }
    out
}

/// `[\t ]{2,}` replaced by one space.
fn collapse_blanks(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut run = 0;
    let mut first = ' ';
    for c in s.chars() {
        if c == ' ' || c == '\t' {
            if run == 0 {
                first = c;
            }
            run += 1;
            continue;
        }
        flush_blanks(&mut out, run, first);
        run = 0;
        out.push(c);
    }
    flush_blanks(&mut out, run, first);
    out
}

fn flush_blanks(out: &mut String, run: usize, first: char) {
    match run {
        0 => {}
        1 => out.push(first),
        _ => out.push(' '),
    }
}

fn is_line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// `s.replace(/^\s*/gm, '')`.
fn drop_line_indents(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        let line_start = i == 0 || is_line_terminator(chars[i - 1]);
        if line_start {
            let mut j = i;
            while j < chars.len() && is_space(chars[j]) {
                j += 1;
            }
            if j > i {
                i = j;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// `s.replace(/\s+$/gm, '')`.
fn drop_line_ends(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let n = chars.len();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < n {
        if is_space(chars[i]) {
            let mut r = i;
            while r < n && is_space(chars[r]) {
                r += 1;
            }
            // The longest `\s+` from `i` that ends at the end or before a line terminator.
            let end = if r == n {
                Some(n)
            } else {
                (i + 1..r).rev().find(|&q| is_line_terminator(chars[q]))
            };
            if let Some(q) = end {
                i = q;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// `[\n\r]{2,}` replaced by `\n`.
fn collapse_breaks(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut run = 0;
    let mut first = '\n';
    for c in s.chars() {
        if c == '\n' || c == '\r' {
            if run == 0 {
                first = c;
            }
            run += 1;
            continue;
        }
        match run {
            0 => {}
            1 => out.push(first),
            _ => out.push('\n'),
        }
        run = 0;
        out.push(c);
    }
    match run {
        0 => {}
        1 => out.push(first),
        _ => out.push('\n'),
    }
    out
}

/// `AbstractMermaidValueConverter`'s single-line value: trimmed, blanks collapsed.
fn single_line(v: &str) -> String {
    collapse_blanks(js_trim(v))
}

/// The value of an `ACC_DESCR`, `ACC_TITLE` or `TITLE` token.
fn common_value(kind: Kind, image: &str) -> String {
    match kind {
        Kind::Title => {
            let at = image.find("title").expect("a title") + 5;
            single_line(&image[at..])
        }
        Kind::AccTitle => {
            let at = image.find(':').expect("a colon") + 1;
            single_line(&image[at..])
        }
        _ => {
            let at = image.find("accDescr").expect("accDescr") + 8;
            let rest = &image[at..];
            let t = rest.trim_start_matches([' ', '\t']);
            if let Some(v) = t.strip_prefix(':') {
                return single_line(v);
            }
            let open = rest.find('{').expect("a brace");
            let body = &rest[open + 1..rest.len() - 1];
            collapse_breaks(&collapse_blanks(&drop_line_ends(&drop_line_indents(body))))
        }
    }
}

/// `commitType[type]` for `type:`'s keyword.
fn commit_type(kw: &str) -> CommitType {
    match kw {
        "REVERSE" => CommitType::Reverse,
        "HIGHLIGHT" => CommitType::Highlight,
        _ => CommitType::Normal,
    }
}

fn describe(kind: Kind) -> String {
    match kind {
        Kind::Keyword(k) => format!("`{k}`"),
        Kind::AccDescr => "`accDescr`".into(),
        Kind::AccTitle => "`accTitle`".into(),
        Kind::Title => "`title`".into(),
        Kind::Int => "a number".into(),
        Kind::Str => "a string".into(),
        Kind::Newline => "a line break".into(),
        Kind::Reference => "a name".into(),
        Kind::Eof => "the end of the text".into(),
    }
}

struct Parser<'a> {
    text: &'a str,
    tokens: Vec<Token>,
    at: usize,
    cleaned: &'a Cleaned,
    db: Db,
}

/// What a statement says: Langium's AST node.
enum Statement {
    Commit {
        id: Option<String>,
        message: Option<String>,
        tags: Vec<String>,
        kind: Option<CommitType>,
    },
    Branch {
        name: String,
        order: Option<f64>,
    },
    Merge {
        branch: String,
        id: Option<String>,
        tags: Vec<String>,
        kind: Option<CommitType>,
    },
    Checkout(String),
    CherryPick {
        id: Option<String>,
        tags: Vec<String>,
        parent: Option<String>,
    },
}

impl Parser<'_> {
    fn range_of(&self, start: usize, end: usize) -> Range {
        let s = self.cleaned.at(start);
        let e = if end > start {
            self.cleaned.at(end - 1) + 1
        } else {
            s
        };
        Range::new(s, e.max(s))
    }

    fn range(&self, t: &Token) -> Range {
        self.range_of(t.span.0, t.span.1)
    }

    fn peek(&self) -> Token {
        self.tokens[self.at.min(self.tokens.len() - 1)]
    }

    fn peek_at(&self, n: usize) -> Token {
        self.tokens[(self.at + n).min(self.tokens.len() - 1)]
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

    fn string(&mut self) -> Result<String, Diagnostic> {
        let t = self.expect(Kind::Str, "a quoted string")?;
        Ok(convert_string(self.image(&t)))
    }

    /// `(REFERENCE | STRING)`.
    fn name(&mut self) -> Result<String, Diagnostic> {
        let t = self.peek();
        match t.kind {
            Kind::Reference => {
                self.bump();
                Ok(self.image(&t).to_owned())
            }
            Kind::Str => self.string(),
            _ => Err(self.unexpected(&t, "a branch name")),
        }
    }

    /// `EOL: NEWLINE+ | EOF`.
    fn eol(&mut self) -> Result<(), Diagnostic> {
        let t = self.peek();
        match t.kind {
            Kind::Newline => {
                while self.peek().kind == Kind::Newline {
                    self.bump();
                }
                Ok(())
            }
            Kind::Eof => Ok(()),
            _ => Err(self.unexpected(&t, "the end of the line")),
        }
    }

    fn commit_type(&mut self) -> Result<CommitType, Diagnostic> {
        let t = self.peek();
        match t.kind {
            Kind::Keyword(k @ ("NORMAL" | "REVERSE" | "HIGHLIGHT")) => {
                self.bump();
                Ok(commit_type(k))
            }
            _ => Err(self.unexpected(&t, "`NORMAL`, `REVERSE` or `HIGHLIGHT`")),
        }
    }

    fn statement(&mut self, kw: &str) -> Result<Statement, Diagnostic> {
        match kw {
            "commit" => {
                let (mut id, mut message, mut tags, mut kind) = (None, None, Vec::new(), None);
                loop {
                    match self.peek().kind {
                        Kind::Keyword("id:") => {
                            self.bump();
                            id = Some(self.string()?);
                        }
                        Kind::Keyword("msg:") => {
                            self.bump();
                            message = Some(self.string()?);
                        }
                        Kind::Str => message = Some(self.string()?),
                        Kind::Keyword("tag:") => {
                            self.bump();
                            tags.push(self.string()?);
                        }
                        Kind::Keyword("type:") => {
                            self.bump();
                            kind = Some(self.commit_type()?);
                        }
                        _ => break,
                    }
                }
                self.eol()?;
                Ok(Statement::Commit {
                    id,
                    message,
                    tags,
                    kind,
                })
            }
            "branch" => {
                let name = self.name()?;
                let mut order = None;
                if self.peek().kind == Kind::Keyword("order:") {
                    self.bump();
                    let t = self.expect(Kind::Int, "a whole number")?;
                    order = Some(self.image(&t).parse::<f64>().unwrap_or(f64::INFINITY));
                }
                self.eol()?;
                Ok(Statement::Branch { name, order })
            }
            "merge" => {
                let branch = self.name()?;
                let (mut id, mut tags, mut kind) = (None, Vec::new(), None);
                loop {
                    match self.peek().kind {
                        Kind::Keyword("id:") => {
                            self.bump();
                            id = Some(self.string()?);
                        }
                        Kind::Keyword("tag:") => {
                            self.bump();
                            tags.push(self.string()?);
                        }
                        Kind::Keyword("type:") => {
                            self.bump();
                            kind = Some(self.commit_type()?);
                        }
                        _ => break,
                    }
                }
                self.eol()?;
                Ok(Statement::Merge {
                    branch,
                    id,
                    tags,
                    kind,
                })
            }
            "checkout" | "switch" => {
                let name = self.name()?;
                self.eol()?;
                Ok(Statement::Checkout(name))
            }
            _ => {
                let (mut id, mut tags, mut parent) = (None, Vec::new(), None);
                loop {
                    match self.peek().kind {
                        Kind::Keyword("id:") => {
                            self.bump();
                            id = Some(self.string()?);
                        }
                        Kind::Keyword("tag:") => {
                            self.bump();
                            tags.push(self.string()?);
                        }
                        Kind::Keyword("parent:") => {
                            self.bump();
                            parent = Some(self.string()?);
                        }
                        _ => break,
                    }
                }
                self.eol()?;
                Ok(Statement::CherryPick { id, tags, parent })
            }
        }
    }

    /// Runs a statement against the DB (`parseStatement`).
    fn run(&mut self, s: Statement) -> Result<(), DbError> {
        match s {
            Statement::Commit {
                id,
                message,
                tags,
                kind,
            } => self.db.commit(
                id.as_deref(),
                message.as_deref().unwrap_or(""),
                kind.unwrap_or(CommitType::Normal),
                &tags,
            ),
            Statement::Branch { name, order } => self.db.branch(&name, order.unwrap_or(0.0)),
            Statement::Merge {
                branch,
                id,
                tags,
                kind,
            } => self
                .db
                .merge(&branch, id.as_deref().unwrap_or(""), kind, &tags),
            Statement::Checkout(name) => self.db.checkout(&name),
            Statement::CherryPick { id, tags, parent } => self.db.cherry_pick(
                id.as_deref(),
                (!tags.is_empty()).then_some(tags.as_slice()),
                parent.as_deref(),
            ),
        }
    }

    /// The header: `gitGraph`, `gitGraph :`, `gitGraph:` or `gitGraph <dir> :`.
    fn header(&mut self) -> Result<Option<Direction>, Diagnostic> {
        let t = self.peek();
        match t.kind {
            Kind::Keyword("gitGraph:") => {
                self.bump();
                Ok(None)
            }
            Kind::Keyword("gitGraph") => {
                self.bump();
                let next = self.peek();
                match next.kind {
                    Kind::Keyword(":") => {
                        self.bump();
                        Ok(None)
                    }
                    Kind::Keyword(d @ ("LR" | "TB" | "BT"))
                        if self.peek_at(1).kind == Kind::Keyword(":") =>
                    {
                        self.bump();
                        self.bump();
                        Ok(Some(match d {
                            "TB" => Direction::Tb,
                            "BT" => Direction::Bt,
                            _ => Direction::Lr,
                        }))
                    }
                    _ => Ok(None),
                }
            }
            _ => Err(self.unexpected(&t, "`gitGraph`")),
        }
    }

    /// The whole graph: the header, then line breaks, titles and statements.
    fn graph(&mut self) -> Result<(), Diagnostic> {
        while self.peek().kind == Kind::Newline {
            self.bump();
        }
        let dir = self.header()?;
        let (mut title, mut acc_title, mut acc_descr) = (None, None, None);
        let mut statements = Vec::new();
        loop {
            let t = self.peek();
            match t.kind {
                Kind::Eof => break,
                Kind::Newline => {
                    self.bump();
                }
                Kind::Title | Kind::AccTitle | Kind::AccDescr => {
                    self.bump();
                    let v = common_value(t.kind, self.image(&t));
                    match t.kind {
                        Kind::Title => title = Some(v),
                        Kind::AccTitle => acc_title = Some(v),
                        _ => acc_descr = Some(v),
                    }
                    self.eol()?;
                }
                Kind::Keyword(
                    kw @ ("commit" | "branch" | "merge" | "checkout" | "switch" | "cherry-pick"),
                ) => {
                    let first = self.at;
                    self.bump();
                    let s = self.statement(kw)?;
                    // The statement's last token, before the line breaks `eol` took.
                    let mut last = self.at.saturating_sub(1).max(first);
                    while last > first && self.tokens[last].kind == Kind::Newline {
                        last -= 1;
                    }
                    let r = Range::new(self.range(&t).start, self.range(&self.tokens[last]).end);
                    statements.push((s, r));
                }
                _ => return Err(self.unexpected(&t, "a statement")),
            }
        }
        // populateCommonDb, then the statements in order.
        let m = self.db.model_mut();
        if let Some(d) = acc_descr.filter(|s| !s.is_empty()) {
            m.acc_descr = drop_continuation_indents(&d);
        }
        if let Some(t) = acc_title.filter(|s| !s.is_empty()) {
            m.acc_title = t.trim_start_matches(is_space).to_owned();
        }
        if let Some(t) = title.filter(|s| !s.is_empty()) {
            m.title = t;
        }
        if let Some(d) = dir {
            m.direction = d;
        }
        for (s, range) in statements {
            if self.db.len() >= NODE_LIMIT
                && matches!(
                    s,
                    Statement::Commit { .. }
                        | Statement::Branch { .. }
                        | Statement::Merge { .. }
                        | Statement::CherryPick { .. }
                )
            {
                return Err(Diagnostic::error(
                    "NODE_LIMIT",
                    format!("The graph has more than {NODE_LIMIT} commits and branches."),
                    range,
                ));
            }
            self.run(s)
                .map_err(|e| Diagnostic::error(e.code, e.message, range))?;
        }
        Ok(())
    }
}

/// commonDb's `setAccDescription`: `\n` followed by white space becomes `\n`.
fn drop_continuation_indents(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\n' && chars.peek().is_some_and(|&n| is_space(n)) {
            while chars.peek().is_some_and(|&n| is_space(n)) {
                chars.next();
            }
        }
        out.push(c);
    }
    out
}

/// Parses a git graph and runs its commands. Problems are error diagnostics; the model is
/// `None` when there is one. Without `pre`, the source is preprocessed here and the
/// preprocessor's diagnostics come first.
pub fn parse(
    src: &str,
    pre: Option<&Preprocessed>,
    config: &GitGraphConfig,
) -> (Option<GitGraphModel>, Vec<Diagnostic>) {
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
    let mut db = Db::new(config);
    if let Some(title) = pre.front_matter.as_ref().and_then(|fm| fm.title.as_ref()) {
        db.model_mut().title.clone_from(title);
    }
    let tokens = match lex(&text) {
        Ok(t) => t,
        Err(e) => {
            let at = cleaned.at(e.at);
            let len = text[e.at..].chars().next().map_or(0, char::len_utf8);
            diagnostics.push(Diagnostic::error(
                "UNEXPECTED_CHARACTER",
                format!(
                    "Unexpected character {:?}.",
                    text[e.at..].chars().next().unwrap_or(' ')
                ),
                Range::new(at, at + len),
            ));
            return (None, diagnostics);
        }
    };
    let mut p = Parser {
        text: &text,
        tokens,
        at: 0,
        cleaned: &cleaned,
        db,
    };
    match p.graph() {
        Ok(()) => (Some(p.db.finish()), diagnostics),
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
    fn values_read_as_langium_does() {
        assert_eq!(convert_string(r#""a\"b\tc\\""#), "a\"b\tc\\");
        assert_eq!(common_value(Kind::Title, "  title   a  b "), "a b");
        assert_eq!(common_value(Kind::Title, "title"), "");
        assert_eq!(common_value(Kind::AccTitle, "accTitle :  x"), "x");
        assert_eq!(
            common_value(Kind::AccDescr, "accDescr {\n  a  b \n\n\n  c\n}"),
            "a b\nc"
        );
    }

    #[test]
    fn parses_a_graph() {
        let (m, d) = parse(
            "gitGraph TB:\n  commit id: \"a\"\n  branch b\n  commit\n",
            None,
            &GitGraphConfig::default(),
        );
        assert!(d.is_empty(), "{d:?}");
        let m = m.unwrap();
        assert_eq!(m.direction, Direction::Tb);
        assert_eq!(m.commits.len(), 2);
        assert_eq!(m.commits[1].parents, ["a"]);
    }
}
