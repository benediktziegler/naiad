// Ported from mermaid 12.3.0, `src/diagrams/gantt/parser/gantt.jison` (its lexer rules).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The gantt lexer: jison's rules in order, the first that matches wins, every rule ignoring
//! case, with jison's start conditions for accessibility values and `click` statements.

use naiad_core::preprocess::is_space;

/// A token: its kind, its text and its byte span in the cleaned text.
#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    /// The kind.
    pub kind: Kind,
    /// The matched text.
    pub text: String,
    /// Byte offsets in the cleaned text.
    pub span: (usize, usize),
}

/// The token kinds jison's grammar knows, plus the ones it rejects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Kind {
    Gantt,
    DateFormat,
    InclusiveEndDates,
    TopAxis,
    AxisFormat,
    TickInterval,
    Includes,
    Excludes,
    TodayMarker,
    Weekday(&'static str),
    Weekend(&'static str),
    Title,
    AccTitle,
    AccTitleValue,
    AccDescr,
    AccDescrValue,
    AccDescrMultilineValue,
    Section,
    TaskTxt,
    TaskData,
    Click,
    CallbackName,
    CallbackArgs,
    Href,
    Nl,
    Eof,
    /// A token the grammar has no place for (`date`, `:`, `accDescription`, a directive, any
    /// other character).
    Invalid(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Initial,
    AccTitle,
    AccDescr,
    AccDescrMultiline,
    Click,
    Href,
    CallbackName,
    CallbackArgs,
}

fn word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// `keyword` at `s`, ignoring ASCII case.
fn starts_ci(s: &str, keyword: &str) -> bool {
    s.len() >= keyword.len()
        && s.as_bytes()[..keyword.len()].eq_ignore_ascii_case(keyword.as_bytes())
}

/// `keyword\b`.
fn keyword_b(s: &str, keyword: &str) -> Option<usize> {
    (starts_ci(s, keyword) && !s.as_bytes().get(keyword.len()).copied().is_some_and(word))
        .then_some(keyword.len())
}

/// Length of the leading `\s` run.
fn spaces(s: &str) -> usize {
    s.char_indices()
        .find(|&(_, c)| !is_space(c))
        .map_or(s.len(), |(i, _)| i)
}

/// Length of the leading run of characters not in `stop`.
fn until(s: &str, stop: &[char]) -> usize {
    s.find(|c: char| stop.contains(&c)).unwrap_or(s.len())
}

/// `keyword\s[^…]+`: the keyword, one white-space character, then at least one character
/// up to a stop character.
fn keyword_line(s: &str, keyword: &str, stop: &[char]) -> Option<usize> {
    if !starts_ci(s, keyword) {
        return None;
    }
    let rest = &s[keyword.len()..];
    let c = rest.chars().next().filter(|c| is_space(*c))?;
    let n = until(&rest[c.len_utf8()..], stop);
    (n > 0).then_some(keyword.len() + c.len_utf8() + n)
}

/// `weekday\s+name\b`.
fn keyword_pair(s: &str, first: &str, second: &str) -> Option<usize> {
    if !starts_ci(s, first) {
        return None;
    }
    let ws = spaces(&s[first.len()..]);
    if ws == 0 {
        return None;
    }
    let at = first.len() + ws;
    keyword_b(&s[at..], second).map(|n| at + n)
}

/// Lexes the cleaned text into tokens, up to and including the end.
pub fn lex(text: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut states = vec![State::Initial];
    let mut at = 0;
    let mut done = false;
    loop {
        if done {
            out.push(Token {
                kind: Kind::Eof,
                text: String::new(),
                span: (at, at),
            });
            return out;
        }
        if at >= text.len() {
            done = true;
        }
        let rest = &text[at..];
        let state = *states.last().expect("never empty");
        let (len, kind) = next(rest, state, &mut states);
        let token = Token {
            kind: kind.unwrap_or(Kind::Eof),
            text: rest[..len].to_owned(),
            span: (at, at + len),
        };
        at += len;
        if let Some(k) = kind {
            let stop = matches!(k, Kind::Eof | Kind::Invalid("open_directive"));
            out.push(token);
            if stop {
                return out;
            }
        }
    }
}

/// One rule match: the length and the token, `None` for a skipped match.
fn next(s: &str, state: State, states: &mut Vec<State>) -> (usize, Option<Kind>) {
    let b = s.as_bytes();
    match state {
        State::AccTitle | State::AccDescr => {
            states.pop();
            let n = until(s, &['\n']);
            let k = if state == State::AccTitle {
                Kind::AccTitleValue
            } else {
                Kind::AccDescrValue
            };
            return (n, Some(k));
        }
        State::AccDescrMultiline => {
            if s.starts_with('}') {
                states.pop();
                return (1, None);
            }
            return (until(s, &['}']), Some(Kind::AccDescrMultilineValue));
        }
        State::Click => {
            if let Some(c) = s.chars().next().filter(|c| is_space(*c)) {
                states.pop();
                return (c.len_utf8(), None);
            }
            let n = s.find(is_space).unwrap_or(s.len());
            return (n, Some(Kind::Click));
        }
        State::Href => {
            if s.starts_with('"') {
                states.pop();
                return (1, None);
            }
            return (until(s, &['"']), Some(Kind::Href));
        }
        State::CallbackName => {
            if let Some(rest) = s.strip_prefix('(') {
                let ws = spaces(rest);
                if s[1 + ws..].starts_with(')') {
                    states.pop();
                    return (2 + ws, None);
                }
                states.pop();
                states.push(State::CallbackArgs);
                return (1, None);
            }
            return (until(s, &['(']), Some(Kind::CallbackName));
        }
        State::CallbackArgs => {
            if s.starts_with(')') {
                states.pop();
                return (1, None);
            }
            return (until(s, &[')']), Some(Kind::CallbackArgs));
        }
        State::Initial => {}
    }
    // 0: `%%\{`
    if s.starts_with("%%{") {
        return (3, Some(Kind::Invalid("open_directive")));
    }
    // 1, 3, 5: accessibility.
    for (word, kind) in [("accTitle", Kind::AccTitle), ("accDescr", Kind::AccDescr)] {
        if starts_ci(s, word) {
            let mut i = word.len() + spaces(&s[word.len()..]);
            if s[i..].starts_with(':') {
                i += 1;
                i += spaces(&s[i..]);
                states.push(if kind == Kind::AccTitle {
                    State::AccTitle
                } else {
                    State::AccDescr
                });
                return (i, Some(kind));
            }
        }
    }
    if starts_ci(s, "accDescr") {
        let i = 8 + spaces(&s[8..]);
        if s[i..].starts_with('{') {
            let j = i + 1 + spaces(&s[i + 1..]);
            states.push(State::AccDescrMultiline);
            return (j, None);
        }
    }
    // 8: `%%[^\n]*`
    if let Some(rest) = s.strip_prefix("%%") {
        return (2 + until(rest, &['\n']), None);
    }
    // 9: `[^\}]%%*[^\n]*`
    if let Some(c) = s.chars().next()
        && c != '}'
        && s[c.len_utf8()..].starts_with('%')
    {
        let i = c.len_utf8() + 1;
        return (i + until(&s[i..], &['\n']), None);
    }
    // 10: `%%*[^\n]*[\n]*`
    if let Some(rest) = s.strip_prefix('%') {
        let mut i = 1 + until(rest, &['\n']);
        while s[i..].starts_with('\n') {
            i += 1;
        }
        return (i, None);
    }
    // 11: `[\n]+`
    if s.starts_with('\n') {
        return (s.len() - s.trim_start_matches('\n').len(), Some(Kind::Nl));
    }
    // 12: `\s+`
    let ws = spaces(s);
    if ws > 0 {
        return (ws, None);
    }
    // 14: `href[\s]+["]`
    if starts_ci(s, "href") {
        let ws = spaces(&s[4..]);
        if ws > 0 && s[4 + ws..].starts_with('"') {
            states.push(State::Href);
            return (5 + ws, None);
        }
    }
    // 17: `call[\s]+`
    if starts_ci(s, "call") {
        let ws = spaces(&s[4..]);
        if ws > 0 {
            states.push(State::CallbackName);
            return (4 + ws, None);
        }
    }
    // 23: `click[\s]+`
    if starts_ci(s, "click") {
        let ws = spaces(&s[5..]);
        if ws > 0 {
            states.push(State::Click);
            return (5 + ws, None);
        }
    }
    if let Some(n) = keyword_b(s, "gantt") {
        return (n, Some(Kind::Gantt));
    }
    let hash = ['#', '\n', ';'];
    for (word, kind, stop) in [
        ("dateFormat", Kind::DateFormat, &hash[..]),
        ("inclusiveEndDates", Kind::InclusiveEndDates, &[][..]),
        ("topAxis", Kind::TopAxis, &[][..]),
        ("axisFormat", Kind::AxisFormat, &hash[..]),
        ("tickInterval", Kind::TickInterval, &hash[..]),
        ("includes", Kind::Includes, &hash[..]),
        ("excludes", Kind::Excludes, &hash[..]),
        ("todayMarker", Kind::TodayMarker, &['\n', ';'][..]),
    ] {
        let m = if stop.is_empty() {
            keyword_b(s, word)
        } else {
            keyword_line(s, word, stop)
        };
        if let Some(n) = m {
            return (n, Some(kind));
        }
    }
    for day in [
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
    ] {
        if let Some(n) = keyword_pair(s, "weekday", day) {
            return (n, Some(Kind::Weekday(day)));
        }
    }
    for day in ["friday", "saturday"] {
        if let Some(n) = keyword_pair(s, "weekend", day) {
            return (n, Some(Kind::Weekend(day)));
        }
    }
    // 44: `\d\d\d\d-\d\d-\d\d\b`
    if b.len() >= 10
        && b[..4].iter().all(u8::is_ascii_digit)
        && b[4] == b'-'
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[7] == b'-'
        && b[8..10].iter().all(u8::is_ascii_digit)
        && !b.get(10).copied().is_some_and(word)
    {
        return (10, Some(Kind::Invalid("date")));
    }
    if let Some(n) = keyword_line(s, "title", &['\n']) {
        return (n, Some(Kind::Title));
    }
    if let Some(n) = keyword_line(s, "accDescription", &hash) {
        return (n, Some(Kind::Invalid("accDescription")));
    }
    if let Some(n) = keyword_line(s, "section", &['\n']) {
        return (n, Some(Kind::Section));
    }
    // 48: `[^:\n]+`
    let n = until(s, &[':', '\n']);
    if n > 0 {
        return (n, Some(Kind::TaskTxt));
    }
    // 49: `:[^#\n;]+`, 50: `:`
    if let Some(rest) = s.strip_prefix(':') {
        let n = until(rest, &hash);
        return if n > 0 {
            (1 + n, Some(Kind::TaskData))
        } else {
            (1, Some(Kind::Invalid("':'")))
        };
    }
    // 51: `$`
    if s.is_empty() {
        return (0, Some(Kind::Eof));
    }
    (
        s.chars().next().map_or(1, char::len_utf8),
        Some(Kind::Invalid("INVALID")),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(s: &str) -> Vec<Kind> {
        lex(s).into_iter().map(|t| t.kind).collect()
    }

    #[test]
    fn statements() {
        use Kind::*;
        assert_eq!(
            kinds("gantt\n dateFormat YYYY-MM-DD\n A task :a1, 2024-01-01, 3d"),
            [Gantt, Nl, DateFormat, Nl, TaskTxt, TaskData, Eof]
        );
        let t = lex("click a href \"u\"");
        assert_eq!(t[0].kind, Click);
        assert_eq!(t[0].text, "a");
        assert_eq!((t[1].kind, t[1].text.as_str()), (Href, "u"));
        assert_eq!(
            kinds("click a call f(1, 2)"),
            [Click, CallbackName, CallbackArgs, Eof]
        );
        assert_eq!(kinds("accDescr {\n x\n}"), [AccDescrMultilineValue, Eof]);
        assert_eq!(kinds("weekday  Monday"), [Weekday("monday"), Eof]);
    }
}
