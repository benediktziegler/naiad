// Ported from @mermaid-js/diagram-gitgraph 13.0.0-alpha.1, `src/parser/parser.ts` and
// `src/parser/detect.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! gitGraph parser: recursive descent over the lexer's significant tokens, producing a
//! [`GitGraphModel`] and diagnostics. The grammar is v12's `gitGraph.langium` (with
//! `common.langium`):
//!
//! ```text
//! GitGraph: NEWLINE* ("gitGraph" | "gitGraph" ":" | "gitGraph:" | "gitGraph" Direction ":")
//!           (NEWLINE | TitleAndAccessibilities | Statement)*
//! Commit: "commit" ("id:" STRING | "msg:"? STRING | "tag:" STRING | "type:" CommitType)* EOL
//! Branch: "branch" (REFERENCE | STRING) ("order:" INT)? EOL
//! Merge: "merge" (REFERENCE | STRING) ("id:" STRING | "tag:" STRING | "type:" CommitType)* EOL
//! Checkout: ("checkout" | "switch") (REFERENCE | STRING) EOL
//! CherryPicking: "cherry-pick" ("id:" STRING | "tag:" STRING | "parent:" STRING)* EOL
//! EOL: NEWLINE+ | EOF
//! ```
//!
//! so it accepts and rejects what v12's parser does. Each statement that parses is handed to
//! the model builder (v12's DB), whose checks are diagnostics. Unlike v12 the parser does not
//! stop at the first error: it reports it, skips to the next line break and carries on. A
//! statement with a syntax error changes nothing.
//!
//! Not ported: the typed AST, symbols, statement spans and the completion probe that
//! upstream's language services use (the AST ids are kept). naiad stops building commits at
//! [`MAX_COMMITS`] (`NODE_LIMIT`, a naiad-only limit).

use std::collections::{HashMap, HashSet};

use naiad_core::parser_kit::{
    LineIndex, SourceView, SourceViewOptions, TokenStream, Utf16, cook, kind, significant_tokens,
    source_view, string,
};
use naiad_core::preprocess::{Preprocessed, diagram_start, js_trim, preprocess};
use naiad_core::{Diagnostic, Severity};

use crate::build::{CommitInput, GitBuilder, MergeInput, PickInput, Spanned};
use crate::convert::{acc_descr_value, acc_title_value, string_value, title_value};
use crate::lexer::lex;
use crate::model::{CommitType, Direction, GitGraphModel};
use crate::tokens as t;

/// The most commits naiad builds (a naiad-only limit: upstream has none). Past it, a
/// `NODE_LIMIT` error.
pub const MAX_COMMITS: usize = 10_000;

/// Whether `src` is a git graph, as v12's detector saw the text (`/^\s*gitGraph/`,
/// case-sensitive): `gitGraphx` is detected too, and then rejected by the parser.
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("gitGraph")
}

/// What [`parse`] reads besides the source: the main branch from the config.
#[derive(Debug, Clone, PartialEq)]
pub struct ParseOptions {
    /// `mainBranchName` (`main`).
    pub main_branch_name: String,
    /// `mainBranchOrder` (0).
    pub main_branch_order: f64,
    /// The most commits ([`MAX_COMMITS`]).
    pub max_commits: usize,
}

impl Default for ParseOptions {
    fn default() -> Self {
        Self {
            main_branch_name: "main".into(),
            main_branch_order: 0.0,
            max_commits: MAX_COMMITS,
        }
    }
}

const TEXT: [u16; 3] = [t::TITLE, t::ACC_TITLE, t::ACC_DESCR];
const STATEMENT: [u16; 6] = [
    t::COMMIT,
    t::BRANCH,
    t::MERGE,
    t::CHECKOUT,
    t::SWITCH,
    t::CHERRY_PICK,
];
const LINE_END: [u16; 2] = [kind::NEWLINE, kind::EOF];
const DIRECTIONS: [u16; 3] = [t::LR, t::TB, t::BT];
const NAME: [u16; 2] = [t::REFERENCE, t::STRING];
const TYPES: [u16; 3] = [t::NORMAL, t::REVERSE, t::HIGHLIGHT];
const COMMIT_OPTIONS: [u16; 5] = [t::ID, t::MSG, t::STRING, t::TAG, t::TYPE];
const MERGE_OPTIONS: [u16; 3] = [t::ID, t::TAG, t::TYPE];
const PICK_OPTIONS: [u16; 3] = [t::ID, t::TAG, t::PARENT];
const ONE_PER_LINE: &str = "put each statement on a line of its own";
/// The word keywords, for "case-sensitive" and "put a blank after" hints.
const KEYWORDS: [&str; 6] = [
    "cherry-pick",
    "checkout",
    "commit",
    "branch",
    "switch",
    "merge",
];

type Table = [(&'static str, &'static [u16])];

/// Human names for what the parser expects.
const EXPECTED: &Table = &[
    ("`gitGraph`", &[t::GIT_GRAPH, t::GIT_GRAPH_COLON]),
    ("a direction `LR`, `TB` or `BT`", &DIRECTIONS),
    ("`:`", &[t::COLON]),
    (
        "a statement such as `commit`, `branch`, `checkout`, `merge` or `cherry-pick`",
        &STATEMENT,
    ),
    ("`title`, `accTitle:` or `accDescr`", &TEXT),
    ("a branch name", &[t::REFERENCE]),
    ("a quoted text such as `\"text\"`", &[t::STRING]),
    (
        "an option such as `id:` or `tag:`",
        &[t::ID, t::MSG, t::TAG, t::TYPE, t::PARENT, t::ORDER],
    ),
    ("a commit type `NORMAL`, `REVERSE` or `HIGHLIGHT`", &TYPES),
    ("a whole number such as `1`", &[t::INT]),
    ("a line break", &[kind::NEWLINE]),
    ("the end of the text", &[kind::EOF]),
];

/// `ExpectedTable.names`: the groups of `kinds` (each kind in the first group that has it),
/// deduplicated, in table order, at most five.
fn names(kinds: &[u16]) -> Vec<&'static str> {
    let mut hit: Vec<usize> = kinds
        .iter()
        .filter_map(|k| EXPECTED.iter().position(|(_, ks)| ks.contains(k)))
        .collect();
    hit.sort_unstable();
    hit.dedup();
    hit.into_iter().take(5).map(|g| EXPECTED[g].0).collect()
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
    let units: Vec<u16> = s.encode_utf16().take(25).collect();
    if units.len() > 24 {
        (string(&units[..24]), true)
    } else {
        (s.to_owned(), false)
    }
}

/// `%`, `>`, `@` and `#` percent-encoded, as in every AST id, and so are the characters XML 1.0
/// cannot hold (C0 controls but tab, LF and CR; DEL; U+FFFE, U+FFFF): two hex digits up to
/// U+007F, four above.
fn esc(name: &str) -> String {
    let needs = |c: char| {
        matches!(
            c,
            '%' | '>' | '@' | '#' | '\u{7f}' | '\u{fffe}' | '\u{ffff}'
        ) || (c < ' ' && !matches!(c, '\t' | '\n' | '\r'))
    };
    if !name.chars().any(needs) {
        return name.to_owned();
    }
    let mut out = String::with_capacity(name.len() + 8);
    for c in name.chars() {
        if needs(c) {
            let n = c as u32;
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

/// A diagnostic in UTF-16 units: code, severity, message and range.
pub(crate) type Found = (&'static str, Severity, String, (usize, usize));

/// Parses a git graph. Never fails: problems are error diagnostics. Without `pre`, the source is
/// preprocessed here and the preprocessor's diagnostics come first.
pub fn parse(
    src: &str,
    pre: Option<&Preprocessed>,
    options: &ParseOptions,
) -> (GitGraphModel, Vec<Diagnostic>) {
    let owned;
    let (pre, own) = match pre {
        Some(p) => (p, false),
        None => {
            owned = preprocess(src);
            (&owned, true)
        }
    };
    let utf = Utf16::new(src);
    let mut p = GitParser::new(&utf, pre, options);
    p.statement(GitParser::header);
    p.document();
    let title = Some(p.title.clone())
        .filter(|t| !t.is_empty())
        .or_else(|| pre.front_matter.as_ref().and_then(|f| f.title.clone()))
        .filter(|t| !t.is_empty());
    let model = GitGraphModel {
        direction: p.direction,
        commits: p.git.commit_list(),
        branches: p.git.branch_list(),
        main_branch: p.git.main_branch.clone(),
        current_branch: p.git.current.clone(),
        head: p.git.head(),
        title,
        acc_title: std::mem::take(&mut p.acc_title),
        acc_descr: std::mem::take(&mut p.acc_descr),
    };
    let mut diagnostics: Vec<Diagnostic> = Vec::new();
    if own {
        diagnostics.extend(pre.diagnostics.iter().cloned());
    }
    diagnostics.extend(
        p.diags
            .into_iter()
            .map(|(code, severity, message, (s, e))| Diagnostic {
                code: code.to_owned(),
                message,
                severity,
                range: utf.range(s, e),
            }),
    );
    (model, diagnostics)
}

/// Every `id:` value a `commit` or `merge` writes, which derived ids keep clear of. A
/// cherry-pick's `id:` names an existing commit, so it may name a derived id.
fn written_ids(src: &[u16], view: &SourceView, tokens: &TokenStream) -> HashSet<String> {
    let kind_at = |j: usize| tokens.kind.get(j).copied().unwrap_or(kind::EOF);
    let mut ids = HashSet::new();
    let mut statement: Option<u16> = None;
    for j in 0..tokens.kind.len().saturating_sub(1) {
        let k = kind_at(j);
        if k == kind::NEWLINE {
            statement = None;
        } else if STATEMENT.contains(&k) {
            statement = Some(k);
        } else if k == t::ID
            && kind_at(j + 1) == t::STRING
            && matches!(statement, Some(t::COMMIT | t::MERGE))
        {
            let (s, e) = (tokens.start[j + 1] as usize, tokens.end[j + 1] as usize);
            ids.insert(string_value(&string(&cook(src, s, e, view))));
        }
    }
    ids
}

/// Thrown inside the parser after a diagnostic is recorded; caught at statement level.
struct Stop;

type Rule<T = ()> = Result<T, Stop>;

struct GitParser<'a> {
    src: &'a [u16],
    view: SourceView,
    tokens: TokenStream,
    i: usize,
    diags: Vec<Found>,
    lines: Option<LineIndex>,
    git: GitBuilder,
    max_commits: usize,
    /// Whether `NODE_LIMIT` fired.
    limited: bool,
    /// `@n` mentions per id base (`c:A`, `b:dev`).
    mentions: HashMap<String, usize>,
    /// `#k` ordinals per id base (`c`, `m:dev`, `cp:A`, `co:dev`).
    ordinals: HashMap<String, usize>,
    direction: Direction,
    /// The last in-text value of each (v12's Langium assignments: the last one wins).
    title: String,
    acc_title: String,
    acc_descr: String,
}

impl<'a> GitParser<'a> {
    fn new(utf: &'a Utf16, pre: &Preprocessed, options: &ParseOptions) -> Self {
        let src = &utf.units[..];
        let body = utf.unit(pre.body_start);
        let directives: Vec<(usize, usize)> = pre
            .directives
            .iter()
            .map(|d| (utf.unit(d.range.start), utf.unit(d.range.end)))
            .collect();
        let view = source_view(src, body, &directives, SourceViewOptions::default());
        let tokens = significant_tokens(lex(src, body, &view), t::TRIVIA);
        let written = written_ids(src, &view, &tokens);
        Self {
            src,
            view,
            tokens,
            i: 0,
            diags: Vec::new(),
            lines: None,
            git: GitBuilder::new(
                options.main_branch_name.clone(),
                options.main_branch_order,
                written,
            ),
            max_commits: options.max_commits,
            limited: false,
            mentions: HashMap::new(),
            ordinals: HashMap::new(),
            direction: Direction::LR,
            title: String::new(),
            acc_title: String::new(),
            acc_descr: String::new(),
        }
    }

    // ---- tokens -----------------------------------------------------------------------------

    fn kind_at(&self, j: usize) -> u16 {
        self.tokens.kind.get(j).copied().unwrap_or(kind::EOF)
    }

    fn kind(&self) -> u16 {
        self.kind_at(self.i)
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

    /// Consumes a token of `k` and returns its index, or fails.
    fn expect(&mut self, k: u16, hint: &str) -> Rule<usize> {
        if self.kind() != k {
            return self.fail(&[k], Some(hint.to_owned()));
        }
        self.i += 1;
        Ok(self.i - 1)
    }

    /// `base`, then `base@2`, `base@3`, …
    fn mention(&mut self, base: String) -> String {
        match self.mentions.get_mut(&base) {
            Some(n) => {
                *n += 1;
                format!("{base}@{n}")
            }
            None => {
                self.mentions.insert(base.clone(), 1);
                base
            }
        }
    }

    /// `base#k`: the k-th id handed out for `base`.
    fn ordinal(&mut self, base: String) -> String {
        let n = self.ordinals.entry(base.clone()).or_insert(0);
        *n += 1;
        format!("{base}#{n}")
    }

    /// Whether the builder may make another commit or branch; reports `NODE_LIMIT` once when
    /// not. Commits and branches count together.
    fn room(&mut self, at: (usize, usize)) -> bool {
        if self.git.len() + self.git.branch_count() - 1 < self.max_commits {
            return true;
        }
        if !self.limited {
            self.limited = true;
            let max = self.max_commits;
            self.diags.push((
                "NODE_LIMIT",
                Severity::Error,
                format!(
                    "The git graph has more than {max} commits and branches, the limit. The \
                     limit is set by the page or app that renders the diagram."
                ),
                at,
            ));
        }
        false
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
        self.diags.push((code, Severity::Error, message, range));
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

    fn is_blank_at(&self, i: usize) -> bool {
        matches!(self.src.get(i), Some(&c) if c == 9 || c == 32)
    }

    /// Reports what was found where one of `want` was expected, then stops the statement.
    fn fail<T>(&mut self, want: &[u16], hint: Option<String>) -> Rule<T> {
        let (mut s, e) = self.range(self.i);
        // `title` and the accessibility tokens take the blanks before them.
        while s < e && self.is_blank_at(s) {
            s += 1;
        }
        if self.kind() == kind::ERROR {
            self.bad_characters((s, e));
            return Err(Stop);
        }
        let why = hint.or_else(|| self.explain());
        let message = format!(
            "Expected {}, got {}{}.",
            format_expected(&names(want)),
            self.found(),
            why.map(|w| format!("; {w}")).unwrap_or_default()
        );
        self.error("UNEXPECTED", message, (s, e));
        Err(Stop)
    }

    /// Text no token rule matched: an unclosed string, or stray characters.
    fn bad_characters(&mut self, at: (usize, usize)) {
        let text = self.raw(self.i);
        let line = self.line_of(at.0);
        if let Some(q) = text.chars().next().filter(|&c| c == '"' || c == '\'') {
            self.error(
                "UNCLOSED_STRING",
                format!(
                    "Unclosed text: the `{q}` at line {line} has no closing `{q}`. Add `{q}` \
                     after the text."
                ),
                at,
            );
            return;
        }
        let (head, cut) = first_24(&text);
        let shown = if cut { format!("{head}…") } else { head };
        let first = text.chars().next();
        let why = if text.starts_with(';') {
            format!("; `;` does not end a statement in a git graph: {ONE_PER_LINE}")
        } else if first.is_some_and(|c| {
            !(c.is_ascii_alphanumeric()
                || c == '_'
                || naiad_core::parser_kit::is_space(c as u32)
                || c == '"'
                || c == '\'')
        }) {
            "; a branch name is letters, digits, `_`, `-`, `.` and `/`: quote any other name, \
             e.g. `\"my branch\"`"
                .to_owned()
        } else {
            String::new()
        };
        self.error(
            "UNEXPECTED_CHARACTER",
            format!("Unexpected character `{shown}`{why}."),
            at,
        );
    }

    fn explain(&self) -> Option<String> {
        let k = self.kind();
        if k == t::GIT_GRAPH || k == t::GIT_GRAPH_COLON {
            return Some("a git graph has one `gitGraph`, at its start".into());
        }
        if DIRECTIONS.contains(&k) {
            return Some("the direction goes on the `gitGraph` line, as `gitGraph TB:`".into());
        }
        if STATEMENT.contains(&k) || TEXT.contains(&k) {
            return Some(ONE_PER_LINE.into());
        }
        if k != t::REFERENCE {
            return None;
        }
        let word = self.raw(self.i);
        if word == "accTitle" {
            return Some("write the accessible title as `accTitle: …`".into());
        }
        if word == "accDescr" {
            return Some(
                "write the accessible description as `accDescr: …`, or as `accDescr { … }` \
                 closed by `}`"
                    .into(),
            );
        }
        if let Some(keyword) = KEYWORDS.iter().find(|w| js_lower(w) == js_lower(&word)) {
            return Some(format!("keywords are case-sensitive: write `{keyword}`"));
        }
        if let Some(glued) = KEYWORDS.iter().find(|w| word.starts_with(**w)) {
            return Some(format!("put a blank after `{glued}`"));
        }
        None
    }

    /// Skips to the next line break after an error.
    fn recover(&mut self) {
        while !matches!(self.kind(), kind::NEWLINE | kind::EOF) {
            self.i += 1;
        }
    }

    /// Runs one statement rule; on failure, recovers.
    fn statement(&mut self, rule: impl FnOnce(&mut Self) -> Rule) {
        if rule(self).is_err() {
            self.recover();
        }
    }

    // ---- rules ------------------------------------------------------------------------------

    /// `NEWLINE* ("gitGraph" | "gitGraph" ":" | "gitGraph:" | "gitGraph" Direction ":")`
    fn header(&mut self) -> Rule {
        while self.kind() == kind::NEWLINE {
            self.i += 1;
        }
        let k = self.kind();
        if k != t::GIT_GRAPH && k != t::GIT_GRAPH_COLON {
            let glued = k == t::REFERENCE && self.raw(self.i).starts_with("gitGraph");
            let hint = if glued {
                "`gitGraph` is followed by a blank, a `:` or the end of the line"
            } else {
                "a git graph starts with `gitGraph`"
            };
            return self.fail(&[t::GIT_GRAPH], Some(hint.into()));
        }
        self.i += 1;
        if k == t::GIT_GRAPH {
            let next = self.kind();
            if next == t::COLON {
                self.i += 1;
            } else if DIRECTIONS.contains(&next) {
                let direction = match next {
                    t::TB => Direction::TB,
                    t::BT => Direction::BT,
                    _ => Direction::LR,
                };
                self.i += 1;
                self.expect(
                    t::COLON,
                    "a direction takes a `:` after it, as `gitGraph TB:`",
                )?;
                self.direction = direction;
            }
        }
        Ok(())
    }

    /// `(NEWLINE | TitleAndAccessibilities | Statement)* EOF`
    fn document(&mut self) {
        loop {
            let k = self.kind();
            match k {
                kind::EOF => return,
                kind::NEWLINE => {
                    self.i += 1;
                    continue;
                }
                _ => {}
            }
            self.statement(|p| match k {
                t::COMMIT => p.commit(),
                t::BRANCH => p.branch(),
                t::MERGE => p.merge(),
                t::CHECKOUT | t::SWITCH => p.checkout(k),
                t::CHERRY_PICK => p.cherry_pick(),
                _ if TEXT.contains(&k) => p.text(k),
                _ => {
                    let mut want = STATEMENT.to_vec();
                    want.extend(TEXT);
                    p.fail(&want, None)
                }
            });
        }
    }

    /// `EOL: NEWLINE+ | EOF` (the loop takes the line breaks after the first).
    fn eol(&mut self, statement: u16, options: &[u16]) -> Rule {
        let k = self.kind();
        if k == kind::EOF {
            return Ok(());
        }
        if k != kind::NEWLINE {
            let of = options_of(statement);
            let hint = if STATEMENT.contains(&k) || TEXT.contains(&k) {
                Some(ONE_PER_LINE.to_owned())
            } else if k == t::REFERENCE && !options.is_empty() && {
                let raw = self.raw(self.i);
                !raw.is_empty() && raw.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            } {
                Some(format!("{}, each written as `name:`", of.unwrap_or("")))
            } else if !options.is_empty() {
                of.map(str::to_owned)
            } else {
                None
            };
            let mut want = options.to_vec();
            want.extend(LINE_END);
            return self.fail(&want, hint);
        }
        self.i += 1;
        Ok(())
    }

    /// The end of the last token read, for statement ranges.
    fn last_end(&self) -> usize {
        self.i.checked_sub(1).map_or(0, |j| self.range(j).1)
    }

    /// `STRING`, converted.
    fn string(&mut self, after: &str) -> Rule<Spanned> {
        let j = self.expect(
            t::STRING,
            &format!("{after} takes a quoted text, as `{after}\"text\"`"),
        )?;
        Ok(Spanned {
            value: string_value(&self.raw(j)),
            range: self.range(j),
        })
    }

    /// `REFERENCE | STRING`: a branch name.
    fn name(&mut self, keyword: &str) -> Rule<Spanned> {
        let k = self.kind();
        if k == t::REFERENCE || k == t::STRING {
            let j = self.i;
            self.i += 1;
            let raw = self.raw(j);
            let value = if k == t::STRING {
                string_value(&raw)
            } else {
                raw
            };
            return Ok(Spanned {
                value,
                range: self.range(j),
            });
        }
        let hint = if k == t::TITLE {
            Some(format!(
                "a name that starts with `title` must be quoted, as `{keyword} \"titled\"`"
            ))
        } else if k == t::INT {
            Some(format!(
                "a name that starts with a number must be quoted, as `{keyword} \"123\"`"
            ))
        } else if STATEMENT.contains(&k) || DIRECTIONS.contains(&k) || TYPES.contains(&k) {
            let raw = self.raw(self.i);
            Some(format!(
                "quote a name that is a keyword, as `{keyword} \"{}\"`",
                js_trim(&raw)
            ))
        } else if k == kind::NEWLINE || k == kind::EOF {
            Some(format!("write the branch name after `{keyword}`"))
        } else {
            None
        };
        self.fail(&NAME, hint)
    }

    /// `"type:" (NORMAL | REVERSE | HIGHLIGHT)` after `type:`.
    fn commit_type(&mut self) -> Rule<CommitType> {
        let k = self.kind();
        if !TYPES.contains(&k) {
            return self.fail(&TYPES, None);
        }
        self.i += 1;
        Ok(match k {
            t::REVERSE => CommitType::Reverse,
            t::HIGHLIGHT => CommitType::Highlight,
            _ => CommitType::Normal,
        })
    }

    /// `Commit: "commit" ("id:" STRING | "msg:"? STRING | "tag:" STRING | "type:" type)* EOL`
    fn commit(&mut self) -> Rule {
        let keyword = self.range(self.i);
        self.i += 1;
        let mut id: Option<Spanned> = None;
        let mut message: Option<Spanned> = None;
        let mut commit_type = None;
        let mut tags = Vec::new();
        loop {
            match self.kind() {
                t::ID => {
                    self.i += 1;
                    id = Some(self.string("id:")?);
                }
                t::MSG => {
                    self.i += 1;
                    message = Some(self.string("msg:")?);
                }
                t::STRING => message = Some(self.string("msg:")?),
                t::TAG => {
                    self.i += 1;
                    tags.push(self.string("tag:")?.value);
                }
                t::TYPE => {
                    self.i += 1;
                    commit_type = Some(self.commit_type()?);
                }
                _ => break,
            }
        }
        self.eol(t::COMMIT, &COMMIT_OPTIONS)?;
        let ast = match id.as_ref().filter(|i| !i.value.is_empty()) {
            Some(i) => self.mention(format!("c:{}", esc(&i.value))),
            None => self.ordinal("c".into()),
        };
        if !self.room(keyword) {
            return Ok(());
        }
        let input = CommitInput {
            id,
            message: message.map(|m| m.value).unwrap_or_default(),
            kind: commit_type,
            tags,
            ast,
        };
        self.git.commit(input, &mut self.diags);
        Ok(())
    }

    /// `Branch: "branch" (REFERENCE | STRING) ("order:" INT)? EOL`
    fn branch(&mut self) -> Rule {
        let keyword = self.range(self.i);
        self.i += 1;
        let name = self.name("branch")?;
        let mut order = None;
        if self.kind() == t::ORDER {
            self.i += 1;
            let j = self.expect(t::INT, "`order:` takes a whole number, as `order: 2`")?;
            order = Some(naiad_core::jsnum::parse_number(&self.raw(j)));
        }
        let options: &[u16] = if order.is_none() { &[t::ORDER] } else { &[] };
        self.eol(t::BRANCH, options)?;
        let ast = self.mention(format!("b:{}", esc(&name.value)));
        if !self.room(keyword) {
            return Ok(());
        }
        self.git
            .branch(name, order.unwrap_or(0.0), ast, &mut self.diags);
        Ok(())
    }

    /// `Merge: "merge" (REFERENCE | STRING) ("id:" STRING | "tag:" STRING | "type:" type)* EOL`
    fn merge(&mut self) -> Rule {
        let keyword = self.range(self.i);
        self.i += 1;
        let branch = self.name("merge")?;
        let mut id = None;
        let mut commit_type = None;
        let mut tags = Vec::new();
        loop {
            match self.kind() {
                t::ID => {
                    self.i += 1;
                    id = Some(self.string("id:")?);
                }
                t::TAG => {
                    self.i += 1;
                    tags.push(self.string("tag:")?.value);
                }
                t::TYPE => {
                    self.i += 1;
                    commit_type = Some(self.commit_type()?);
                }
                _ => break,
            }
        }
        self.eol(t::MERGE, &MERGE_OPTIONS)?;
        let ast = self.ordinal(format!("m:{}", esc(&branch.value)));
        if !self.room(keyword) {
            return Ok(());
        }
        let input = MergeInput {
            branch,
            id,
            kind: commit_type,
            tags,
            ast,
        };
        self.git.merge(input, &mut self.diags);
        Ok(())
    }

    /// `Checkout: ("checkout" | "switch") (REFERENCE | STRING) EOL`
    fn checkout(&mut self, k: u16) -> Rule {
        self.i += 1;
        let word = if k == t::SWITCH { "switch" } else { "checkout" };
        let branch = self.name(word)?;
        self.eol(k, &[])?;
        self.ordinal(format!("co:{}", esc(&branch.value)));
        self.git.checkout(branch, &mut self.diags);
        Ok(())
    }

    /// `CherryPicking: "cherry-pick" ("id:" STRING | "tag:" STRING | "parent:" STRING)* EOL`
    fn cherry_pick(&mut self) -> Rule {
        let keyword = self.range(self.i);
        self.i += 1;
        let mut id: Option<Spanned> = None;
        let mut parent = None;
        let mut tags = Vec::new();
        loop {
            match self.kind() {
                t::ID => {
                    self.i += 1;
                    id = Some(self.string("id:")?);
                }
                t::PARENT => {
                    self.i += 1;
                    parent = Some(self.string("parent:")?);
                }
                t::TAG => {
                    self.i += 1;
                    tags.push(self.string("tag:")?.value);
                }
                _ => break,
            }
        }
        // A missing `id:` is reported after the statement and the blanks on its line.
        let mut gap = self.last_end();
        while self.is_blank_at(gap) {
            gap += 1;
        }
        self.eol(t::CHERRY_PICK, &PICK_OPTIONS)?;
        let source = id.as_ref().map_or("", |i| i.value.as_str());
        let ast = self.ordinal(format!("cp:{}", esc(source)));
        if !self.room(keyword) {
            return Ok(());
        }
        let input = PickInput {
            id,
            parent,
            tags: (!tags.is_empty()).then_some(tags),
            ast,
            missing: (gap, gap),
        };
        self.git.cherry_pick(input, &mut self.diags);
        Ok(())
    }

    /// `(ACC_DESCR | ACC_TITLE | TITLE) EOL`
    fn text(&mut self, k: u16) -> Rule {
        let j = self.i;
        self.i += 1;
        let image = self.raw(j);
        self.eol(k, &[])?;
        match k {
            t::TITLE => self.title = title_value(&image),
            t::ACC_TITLE => self.acc_title = acc_title_value(&image),
            _ => self.acc_descr = acc_descr_value(&image),
        }
        Ok(())
    }
}

/// The options each statement takes, for hints.
fn options_of(statement: u16) -> Option<&'static str> {
    Some(match statement {
        t::COMMIT => "`commit` takes `id:`, `msg:` (or a quoted message), `tag:` and `type:`",
        t::MERGE => "`merge <branch>` takes `id:`, `tag:` and `type:`",
        t::CHERRY_PICK => "`cherry-pick` takes `id:`, `parent:` and `tag:`",
        t::BRANCH => "`branch <name>` takes `order:`",
        _ => return None,
    })
}

/// JavaScript's `toLowerCase` for the comparison of a word with a keyword.
fn js_lower(s: &str) -> String {
    s.to_lowercase()
}
