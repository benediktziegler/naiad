// Ported from monaco-editor 0.52.2, `src/vs/editor/standalone/common/monarch/monarchLexer.ts`
// and `monarchCompile.ts` (the parts the grammars below use).
// Monaco: Copyright (c) Microsoft Corporation. MIT License (see THIRD_PARTY_NOTICES).
// The grammars (`grammars.json`) are @mermaid-js/language-service-monaco 13.0.0-alpha.3's
// `dist/generated/*.monarch.js`, written by `conformance/tools/monarch.mjs`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Syntax highlighting: Mermaid's Monarch grammars, run as Monaco runs them.
//!
//! Mermaid ships a Monarch grammar (Monaco's declarative highlighter) for every v13 diagram
//! type but swimlane (which flowchart draws). A grammar is a set of states, each a list of rules: a regular expression, a token
//! and an optional state change (`next` pushes a state or pops with `@pop`, `switchTo`
//! replaces the current one). A line is matched from the state the previous line ended in,
//! rule by rule at each position, with its end of line; the first rule that matches at the
//! position wins. A rule written `^…` is tried only at the start of the line. A position no
//! rule matches is one plain character. A line the lexer gives up on (no progress, a stack
//! too deep) is plain and keeps the state, as Monaco's `safeTokenize` does.

use std::collections::BTreeMap;

use fancy_regex::{Regex, RegexBuilder};
use naiad_marked::js;
use serde::Deserialize;

/// The grammars, as `conformance/tools/monarch.mjs` writes them.
const GRAMMARS: &str = include_str!("grammars.json");

/// Monaco's `maxStack`.
const MAX_STACK: usize = 100;
/// Lines this long (UTF-16 units) are not highlighted (Monaco's
/// `editor.maxTokenizationLineLength`).
const MAX_LINE: usize = 20_000;
/// Backtracking steps one match may take before it counts as none.
const BACKTRACK_LIMIT: usize = 100_000;

/// What a run of text is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Token {
    /// Nothing to highlight (Monarch's empty token).
    Plain,
    /// Front matter and directives.
    Annotation,
    /// A comment.
    Comment,
    /// A keyword.
    Keyword,
    /// A string.
    String,
    /// Punctuation.
    Delimiter,
    /// A name: an id, a front matter key.
    Variable,
    /// A constant.
    Constant,
    /// An operator: an arrow, a link.
    Operator,
    /// A number.
    Number,
    /// A function: a callback, a click action.
    Function,
}

impl Token {
    const ALL: [Token; 11] = [
        Token::Plain,
        Token::Annotation,
        Token::Comment,
        Token::Keyword,
        Token::String,
        Token::Delimiter,
        Token::Variable,
        Token::Constant,
        Token::Operator,
        Token::Number,
        Token::Function,
    ];

    /// The Monarch token name.
    pub fn name(self) -> &'static str {
        match self {
            Token::Plain => "",
            Token::Annotation => "annotation",
            Token::Comment => "comment",
            Token::Keyword => "keyword",
            Token::String => "string",
            Token::Delimiter => "delimiter",
            Token::Variable => "variable",
            Token::Constant => "constant",
            Token::Operator => "operator",
            Token::Number => "number",
            Token::Function => "function",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        Token::ALL.into_iter().find(|t| t.name() == name)
    }
}

/// A rule as the data file has it: regex, token, `next`, `switchTo`.
type RawRule = (String, String, Option<String>, Option<String>);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawGrammar {
    ignore_case: bool,
    start: String,
    tokenizer: BTreeMap<String, Vec<RawRule>>,
}

/// A state change.
#[derive(Clone, Copy, Debug)]
enum Next {
    Stay,
    Push(usize),
    Pop,
    Switch(usize),
}

#[derive(Debug)]
struct Rule {
    /// `None` when it does not compile (a test checks that every rule does).
    regex: Option<Regex>,
    at_line_start: bool,
    token: Token,
    next: Next,
}

/// A compiled grammar.
#[derive(Debug)]
pub struct Grammar {
    states: Vec<Vec<Rule>>,
    start: usize,
}

/// The state between lines: the stack of states, the current one last.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct State(Vec<usize>);

/// Why a line is given up on.
struct GaveUp;

/// `body` with a lookbehind it starts with settled.
///
/// Monaco matches a rule on the rest of the line, so a lookbehind at the start of a rule sees
/// nothing before it: it holds exactly when its own pattern matches the empty text. Some
/// grammars (requirement's `(?<=(?:^|\n)[^\S\n]*)direction…`) have lookbehinds of varying
/// length, which fancy-regex cannot run; they are replaced by what they amount to there,
/// nothing when they hold and a pattern that never matches when they do not.
fn settle_lookbehind<'a>(body: &'a str, flags: &str) -> std::borrow::Cow<'a, str> {
    let negative = if body.starts_with("(?<=") {
        false
    } else if body.starts_with("(?<!") {
        true
    } else {
        return body.into();
    };
    let Some(close) = group_end(body) else {
        return body.into();
    };
    let inner = &body[4..close];
    let Ok(re) = Regex::new(&js::translate(&format!("^(?:{inner})"), flags)) else {
        return body.into();
    };
    let Ok(holds) = re.is_match("") else {
        return body.into();
    };
    let rest = &body[close + 1..];
    if holds != negative {
        rest.into()
    } else {
        format!("(?!){rest}").into()
    }
}

/// The byte offset of the `)` closing the group `source` starts with.
fn group_end(source: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut class = false;
    let mut chars = source.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' => {
                chars.next();
            }
            _ if class => class = c != ']',
            '[' => class = true,
            '(' => depth += 1,
            ')' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

impl Grammar {
    /// The grammar of diagram type `id` (`naiad::DIAGRAMS`' ids), if Mermaid has one.
    pub fn of(id: &str) -> Option<Self> {
        let mut all: BTreeMap<String, RawGrammar> = serde_json::from_str(GRAMMARS).ok()?;
        all.remove(id).map(Grammar::compile)
    }

    fn compile(raw: RawGrammar) -> Self {
        let names: Vec<&String> = raw.tokenizer.keys().collect();
        let index = |name: &str| {
            let name = name.strip_prefix('@').unwrap_or(name);
            names.iter().position(|n| *n == name)
        };
        let flags = if raw.ignore_case { "i" } else { "" };
        let states = raw
            .tokenizer
            .values()
            .map(|rules| {
                rules
                    .iter()
                    .map(|(regex, token, next, switch)| {
                        let at_line_start = regex.starts_with('^');
                        let body = if at_line_start {
                            &regex[1..]
                        } else {
                            &regex[..]
                        };
                        let body = settle_lookbehind(body, flags);
                        let pattern = js::translate(&format!("^(?:{body})"), flags);
                        let next = match (switch, next.as_deref()) {
                            (Some(s), _) => index(s).map_or(Next::Stay, Next::Switch),
                            (None, Some("@pop")) => Next::Pop,
                            (None, Some(n)) => index(n).map_or(Next::Stay, Next::Push),
                            (None, None) => Next::Stay,
                        };
                        Rule {
                            regex: RegexBuilder::new(&pattern)
                                .backtrack_limit(BACKTRACK_LIMIT)
                                .build()
                                .ok(),
                            at_line_start,
                            token: Token::from_name(token).unwrap_or(Token::Plain),
                            next,
                        }
                    })
                    .collect()
            })
            .collect();
        Grammar {
            states,
            start: index(&raw.start).unwrap_or(0),
        }
    }

    /// The state before the first line.
    pub fn initial(&self) -> State {
        State(vec![self.start])
    }

    /// The tokens of `line` (without its end of line), as byte offsets where each starts,
    /// with `state` moved to the end of the line.
    pub fn line(&self, line: &str, state: &mut State) -> Vec<(usize, Token)> {
        if js::utf16_len(line) >= MAX_LINE {
            return vec![(0, Token::Plain)];
        }
        let mut stack = state.0.clone();
        match self.run(line, &mut stack) {
            Ok(tokens) => {
                state.0 = stack;
                tokens
            }
            Err(GaveUp) => vec![(0, Token::Plain)],
        }
    }

    fn run(&self, line: &str, stack: &mut Vec<usize>) -> Result<Vec<(usize, Token)>, GaveUp> {
        let text = format!("{line}\n");
        let mut tokens: Vec<(usize, Token)> = Vec::new();
        let mut pos = 0;
        while pos < text.len() {
            let pos0 = pos;
            let depth0 = stack.len();
            let state = *stack.last().ok_or(GaveUp)?;
            let rest = &text[pos..];
            let found = self.states.get(state).and_then(|rules| {
                rules.iter().find_map(|rule| {
                    if rule.at_line_start && pos != 0 {
                        return None;
                    }
                    let m = rule.regex.as_ref()?.find(rest).ok()??;
                    Some((m.end(), rule))
                })
            });
            let (len, token) = match found {
                Some((len, rule)) => {
                    match rule.next {
                        Next::Stay => {}
                        Next::Switch(s) => *stack.last_mut().ok_or(GaveUp)? = s,
                        Next::Push(s) => {
                            if stack.len() >= MAX_STACK {
                                return Err(GaveUp);
                            }
                            stack.push(s);
                        }
                        Next::Pop => {
                            if stack.len() <= 1 {
                                return Err(GaveUp);
                            }
                            stack.pop();
                        }
                    }
                    (len, rule.token)
                }
                // No rule matches: one plain character.
                None => (rest.chars().next().map_or(0, char::len_utf8), Token::Plain),
            };
            pos += len;
            if len == 0 {
                if stack.len() != depth0 || stack.last() != Some(&state) {
                    continue;
                }
                return Err(GaveUp);
            }
            if pos0 < line.len() && tokens.last().is_none_or(|&(_, t)| t != token) {
                tokens.push((pos0, token));
            }
        }
        Ok(tokens)
    }
}

/// The ids of the diagram types with a grammar.
pub fn ids() -> Vec<String> {
    serde_json::from_str::<BTreeMap<String, serde::de::IgnoredAny>>(GRAMMARS)
        .map(|m| m.into_keys().collect())
        .unwrap_or_default()
}

/// One highlighted run of a document: where it starts and ends (bytes) and what it is. A
/// run never spans lines.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Run {
    /// Its first byte.
    pub start: usize,
    /// The byte after it.
    pub end: usize,
    /// What it is; never [`Token::Plain`].
    pub token: Token,
}

/// The highlighted runs of `src`, a diagram, in order.
pub fn runs(grammar: &Grammar, src: &str) -> Vec<Run> {
    let mut out = Vec::new();
    let mut state = grammar.initial();
    let mut start = 0;
    for full in src.split_inclusive('\n') {
        let line = full.strip_suffix('\n').unwrap_or(full);
        let line = line.strip_suffix('\r').unwrap_or(line);
        let tokens = grammar.line(line, &mut state);
        for (i, &(at, token)) in tokens.iter().enumerate() {
            let end = tokens.get(i + 1).map_or(line.len(), |&(next, _)| next);
            if token != Token::Plain && end > at {
                out.push(Run {
                    start: start + at,
                    end: start + end,
                    token,
                });
            }
        }
        start += full.len();
    }
    out
}

/// The compiled grammars, each compiled when first asked for.
#[derive(Default)]
pub struct Grammars {
    compiled: BTreeMap<String, Option<Grammar>>,
}

impl Grammars {
    /// The grammar for diagram type `id`.
    pub fn get(&mut self, id: &str) -> Option<&Grammar> {
        self.compiled
            .entry(id.to_owned())
            .or_insert_with(|| Grammar::of(id))
            .as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_rule_compiles_and_names_a_known_token_and_state() {
        let all: BTreeMap<String, RawGrammar> = serde_json::from_str(GRAMMARS).unwrap();
        assert_eq!(all.len(), 32);
        for (id, raw) in all {
            for (state, rules) in &raw.tokenizer {
                for (regex, token, next, switch) in rules {
                    assert!(Token::from_name(token).is_some(), "{id} {state}: {token}");
                    for n in [next, switch].into_iter().flatten() {
                        let n = n.strip_prefix('@').unwrap_or(n);
                        assert!(n == "pop" || raw.tokenizer.contains_key(n), "{id}: {n}");
                    }
                    let _ = regex;
                }
            }
            let g = Grammar::of(&id).unwrap();
            for rules in &g.states {
                assert!(rules.iter().all(|r| r.regex.is_some()), "{id}");
            }
        }
    }

    #[test]
    fn highlights_a_pie_chart() {
        let g = Grammar::of("pie").unwrap();
        let src = "pie showData\n  \"Dogs\" : 386 %% many\n";
        let runs: Vec<(&str, &str)> = runs(&g, src)
            .iter()
            .map(|r| (&src[r.start..r.end], r.token.name()))
            .collect();
        assert_eq!(
            runs,
            [
                ("pie", "keyword"),
                ("showData", "keyword"),
                ("\"Dogs\"", "string"),
                (":", "delimiter"),
                ("386", "number"),
                ("%% many", "comment"),
            ]
        );
    }

    #[test]
    fn settles_a_leading_lookbehind_as_monaco_sees_it() {
        assert_eq!(settle_lookbehind(r"(?<=(?:^|\n)[^\S\n]*)a", ""), "a");
        assert_eq!(settle_lookbehind(r"(?<!(?:^|\n)[^\S\n]*)a", ""), "(?!)a");
        assert_eq!(settle_lookbehind(r"(?<=x)a", ""), "(?!)a");
        assert_eq!(settle_lookbehind(r"(?<=[)])a", ""), "(?!)a");
        assert_eq!(settle_lookbehind(r"a(?<=x)", ""), "a(?<=x)");
        assert_eq!(settle_lookbehind(r"(?<=x", ""), "(?<=x");
    }

    #[test]
    fn a_long_line_is_plain() {
        let g = Grammar::of("pie").unwrap();
        let mut state = g.initial();
        let line = "x".repeat(MAX_LINE);
        assert_eq!(g.line(&line, &mut state), [(0, Token::Plain)]);
        assert_eq!(state, g.initial());
    }

    /// Every case `conformance/tools/monarch.mjs` tokenized with Monaco tokenizes the same.
    #[test]
    fn matches_monaco_on_the_conformance_cases() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance");
        let mut cases = 0;
        let mut failures = Vec::new();
        for id in ids() {
            let path = root.join("highlight").join(format!("{id}.json"));
            let Ok(json) = std::fs::read_to_string(&path) else {
                continue;
            };
            let g = Grammar::of(&id).unwrap();
            let expected: BTreeMap<String, Vec<Vec<(usize, String)>>> =
                serde_json::from_str(&json).unwrap();
            for (name, lines) in expected {
                cases += 1;
                let src = std::fs::read_to_string(root.join(&name)).unwrap();
                let mut state = g.initial();
                for (n, (line, want)) in src.split('\n').zip(&lines).enumerate() {
                    let got: Vec<(usize, &str)> = g
                        .line(line, &mut state)
                        .into_iter()
                        .map(|(at, t)| (js::utf16_len(&line[..at]), t.name()))
                        .collect();
                    let want: Vec<(usize, &str)> =
                        want.iter().map(|(at, t)| (*at, t.as_str())).collect();
                    if got != want {
                        failures.push(format!("{name}:{}: {got:?} != {want:?}", n + 1));
                        break;
                    }
                }
            }
        }
        assert!(cases > 1000, "{cases} cases");
        assert!(
            failures.is_empty(),
            "{} of {cases}:\n{}",
            failures.len(),
            failures.join("\n")
        );
    }
}
