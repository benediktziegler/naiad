// Ported for marked 16.3.0's regular expressions (`src/rules.ts`), as JavaScript runs them.
// marked: Copyright (c) 2018+, MarkedJS; Copyright (c) 2011-2018, Christopher Jeffrey. MIT
// License (see THIRD_PARTY_NOTICES).

//! JavaScript regular expressions, as marked writes them, run with fancy-regex.
//!
//! The translation keeps JavaScript's meaning where the two dialects differ: `.` stops at
//! every JavaScript line terminator, `\s` is JavaScript's white space, `\w`, `\d` and `\b` are
//! ASCII, and escaped punctuation is written as fancy-regex reads it. The CLI runs Mermaid's
//! Monarch grammars (also JavaScript regular expressions) with it too.

use fancy_regex::{Captures, Regex, RegexBuilder};

/// JavaScript's `\s`, as the contents of a character class.
const SPACE: &str = r"\t\n\x0B\x0C\r \u{A0}\u{1680}\u{2000}-\u{200A}\u{2028}\u{2029}\u{202F}\u{205F}\u{3000}\u{FEFF}";

/// JavaScript's `.` (without the `s` flag).
const DOT: &str = r"[^\n\r\u{2028}\u{2029}]";

/// How many backtracking steps one match may take before it counts as no match.
pub const BACKTRACK_LIMIT: usize = 2_000_000;

/// Translates JavaScript regex `source` with `flags` (`g`, `i`, `m` and `u` are read) to
/// fancy-regex syntax.
///
/// `i` (without `u`) folds ASCII letters only, as JavaScript's `toUpperCase` does for the
/// ASCII patterns marked writes; backreferences stay case-sensitive. `m` lets `^` and `$`
/// match at every JavaScript line terminator.
pub fn translate(source: &str, flags: &str) -> String {
    let mut out = String::with_capacity(source.len() * 2);
    let icase = flags.contains('i');
    let multi = flags.contains('m');
    // A rule anchored at the start is wrapped as `^(?:…)`, which fancy-regex runs anchored
    // instead of trying every start position.
    let anchored = source.starts_with('^') && !multi && !flags.contains('g');
    if anchored {
        out.push('^');
    }
    out.push_str("(?:");
    let chars: Vec<char> = source.chars().collect();
    let mut i = 0;
    let mut class = false;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' {
            let Some(&e) = chars.get(i + 1) else {
                out.push_str(r"\\");
                break;
            };
            i += 2;
            match e {
                's' if class => out.push_str(SPACE),
                's' => {
                    out.push('[');
                    out.push_str(SPACE);
                    out.push(']');
                }
                'S' => {
                    out.push_str("[^");
                    out.push_str(SPACE);
                    out.push(']');
                }
                'w' if class => out.push_str("A-Za-z0-9_"),
                'w' => out.push_str("[A-Za-z0-9_]"),
                'W' => out.push_str("[^A-Za-z0-9_]"),
                'd' if class => out.push_str("0-9"),
                'd' => out.push_str("[0-9]"),
                'D' => out.push_str("[^0-9]"),
                'b' if class => out.push_str(r"\x08"),
                // An ASCII word boundary.
                'b' => out.push_str(
                    r"(?:(?<![A-Za-z0-9_])(?=[A-Za-z0-9_])|(?<=[A-Za-z0-9_])(?![A-Za-z0-9_]))",
                ),
                'B' => out.push_str(
                    r"(?:(?<=[A-Za-z0-9_])(?=[A-Za-z0-9_])|(?<![A-Za-z0-9_])(?![A-Za-z0-9_]))",
                ),
                'n' | 't' | 'r' | 'f' | 'v' => {
                    out.push('\\');
                    out.push(e);
                }
                'x' => {
                    out.push_str(r"\x");
                    let hex: String = chars[i..(i + 2).min(chars.len())].iter().collect();
                    out.push_str(&hex);
                    i += hex.chars().count();
                }
                'u' if chars.get(i) == Some(&'{') => {
                    let end = chars[i..]
                        .iter()
                        .position(|&c| c == '}')
                        .map_or(chars.len(), |p| i + p + 1);
                    out.push_str(r"\x");
                    out.extend(&chars[i..end]);
                    i = end;
                }
                'u' => {
                    let hex: String = chars[i..(i + 4).min(chars.len())].iter().collect();
                    out.push_str(r"\x{");
                    out.push_str(&hex);
                    out.push('}');
                    i += hex.chars().count();
                }
                'k' => {
                    // `\k<name>`: the name as written.
                    out.push_str(r"\k");
                    while i < chars.len() {
                        out.push(chars[i]);
                        i += 1;
                        if chars[i - 1] == '>' {
                            break;
                        }
                    }
                }
                'p' | 'P' => {
                    // `\p{…}`: the property as written.
                    out.push('\\');
                    out.push(e);
                    if chars.get(i) == Some(&'{') {
                        while i < chars.len() {
                            out.push(chars[i]);
                            i += 1;
                            if chars[i - 1] == '}' {
                                break;
                            }
                        }
                    }
                }
                e if e.is_ascii_digit() => {
                    out.push('\\');
                    out.push(e);
                }
                e => push_literal(&mut out, e, class),
            }
            continue;
        }
        i += 1;
        if class {
            match c {
                ']' => {
                    class = false;
                    out.push(']');
                }
                // Ranges and `^` read as in JavaScript; `[`, `&&` and `~~` would be Rust
                // syntax.
                '[' | '&' | '~' => {
                    out.push('\\');
                    out.push(c);
                }
                c if icase && c.is_ascii_alphabetic() => {
                    let range = chars.get(i) == Some(&'-')
                        && chars.get(i + 1).is_some_and(char::is_ascii_alphabetic);
                    if range {
                        let d = chars[i + 1];
                        i += 2;
                        out.extend([c, '-', d, swap(c), '-', swap(d)]);
                    } else {
                        out.extend([c, swap(c)]);
                    }
                }
                c => out.push(c),
            }
            continue;
        }
        match c {
            // A group's prefix as written (`(?:`, `(?=`, `(?<=`, `(?<name>`).
            '(' if chars.get(i) == Some(&'?') => {
                out.push_str("(?");
                i += 1;
                if chars.get(i) == Some(&'<') && !matches!(chars.get(i + 1), Some('=' | '!')) {
                    while i < chars.len() {
                        out.push(chars[i]);
                        i += 1;
                        if chars[i - 1] == '>' {
                            break;
                        }
                    }
                } else if chars.get(i) == Some(&'<') {
                    out.extend(&chars[i..i + 2]);
                    i += 2;
                } else if let Some(&k) = chars.get(i) {
                    out.push(k);
                    i += 1;
                }
            }
            '^' if multi => out.push_str(r"(?:\A|(?<=[\n\r\u{2028}\u{2029}]))"),
            '$' if multi => out.push_str(r"(?:\z|(?=[\n\r\u{2028}\u{2029}]))"),
            c if icase && c.is_ascii_alphabetic() => {
                out.push('[');
                out.extend([c, swap(c)]);
                out.push(']');
            }
            '[' => {
                class = true;
                out.push('[');
                if chars.get(i) == Some(&'^') {
                    out.push('^');
                    i += 1;
                }
                // `[]` matches nothing and `[^]` anything in JavaScript.
                if chars.get(i) == Some(&']') {
                    i += 1;
                    class = false;
                    if out.ends_with("[^") {
                        out.truncate(out.len() - 2);
                        out.push_str(r"[\s\S]");
                    } else {
                        out.truncate(out.len() - 1);
                        out.push_str(r"[^\s\S]");
                    }
                }
            }
            '.' => out.push_str(DOT),
            c => out.push(c),
        }
    }
    out.push(')');
    out
}

/// An ASCII letter in the other case.
fn swap(c: char) -> char {
    if c.is_ascii_lowercase() {
        c.to_ascii_uppercase()
    } else {
        c.to_ascii_lowercase()
    }
}

/// A literal character: escaped when it is special to fancy-regex.
fn push_literal(out: &mut String, c: char, class: bool) {
    let special = if class {
        matches!(c, '\\' | '[' | ']' | '^' | '-' | '&' | '~')
    } else {
        matches!(
            c,
            '\\' | '.'
                | '+'
                | '*'
                | '?'
                | '('
                | ')'
                | '|'
                | '['
                | ']'
                | '{'
                | '}'
                | '^'
                | '$'
                | '#'
        )
    };
    if special {
        out.push('\\');
    }
    out.push(c);
}

/// A compiled rule.
#[derive(Debug)]
pub struct Re {
    re: Regex,
}

/// A match: its captures (byte ranges into the haystack).
pub struct Match<'h> {
    caps: Captures<'h, str>,
}

impl<'h> Match<'h> {
    /// Group `i`'s text, if it took part.
    pub fn get(&self, i: usize) -> Option<&'h str> {
        self.caps.get(i).map(|m| m.as_str())
    }

    /// Group `i`'s text, or `""`.
    pub fn str(&self, i: usize) -> &'h str {
        self.get(i).unwrap_or("")
    }

    /// The whole match.
    pub fn all(&self) -> &'h str {
        self.str(0)
    }

    /// Where the match starts (bytes).
    pub fn start(&self) -> usize {
        self.caps.get(0).map_or(0, |m| m.start())
    }

    /// Where the match ends (bytes).
    pub fn end(&self) -> usize {
        self.caps.get(0).map_or(0, |m| m.end())
    }
}

impl Re {
    /// Compiles `source` with `flags`.
    ///
    /// # Panics
    ///
    /// When the translation does not compile (the rules are fixed; a test compiles them).
    pub fn new(source: &str, flags: &str) -> Self {
        let pattern = translate(source, flags);
        let re = RegexBuilder::new(&pattern)
            .backtrack_limit(BACKTRACK_LIMIT)
            .build()
            .unwrap_or_else(|e| panic!("marked rule {source:?} as {pattern:?}: {e}"));
        Self { re }
    }

    /// The first match in `h` at or after byte `from`; a match that runs out of steps counts
    /// as none, and sets `exhausted`.
    pub fn exec_at<'h>(&self, h: &'h str, from: usize, exhausted: &mut bool) -> Option<Match<'h>> {
        match self.re.captures_from_pos(h, from) {
            Ok(Some(caps)) => Some(Match { caps }),
            Ok(None) => None,
            Err(_) => {
                *exhausted = true;
                None
            }
        }
    }

    /// Whether `h` has a match.
    pub fn test(&self, h: &str, exhausted: &mut bool) -> bool {
        self.re.is_match(h).unwrap_or_else(|_| {
            *exhausted = true;
            false
        })
    }

    /// JavaScript's `h.replace(re, rep)` for a global rule, `$1` style references read.
    pub fn replace_all(&self, h: &str, rep: &str, exhausted: &mut bool) -> String {
        let mut out = String::with_capacity(h.len());
        let mut last = 0;
        let mut at = 0;
        while at <= h.len() {
            let Some(m) = self.exec_at(h, at, exhausted) else {
                break;
            };
            let (s, e) = (m.start(), m.end());
            out.push_str(&h[last..s]);
            expand(&m, rep, &mut out);
            last = e;
            at = if e == s {
                // An empty match: step over one character.
                e + h[e..].chars().next().map_or(1, char::len_utf8)
            } else {
                e
            };
        }
        if last <= h.len() {
            out.push_str(&h[last..]);
        }
        out
    }

    /// JavaScript's `h.replace(re, rep)` for a rule without `g`: the first match only.
    pub fn replace_first(&self, h: &str, rep: &str, exhausted: &mut bool) -> String {
        match self.exec_at(h, 0, exhausted) {
            Some(m) => {
                let mut out = String::with_capacity(h.len());
                out.push_str(&h[..m.start()]);
                expand(&m, rep, &mut out);
                out.push_str(&h[m.end()..]);
                out
            }
            None => h.to_owned(),
        }
    }
}

/// Writes `rep` with `$n` replaced by group `n`.
fn expand(m: &Match<'_>, rep: &str, out: &mut String) {
    let b = rep.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'$' && i + 1 < b.len() && b[i + 1].is_ascii_digit() {
            out.push_str(m.str(usize::from(b[i + 1] - b'0')));
            i += 2;
            continue;
        }
        let c = rep[i..].chars().next().expect("in range");
        out.push(c);
        i += c.len_utf8();
    }
}

/// The length of `s` in UTF-16 units, as JavaScript counts it.
pub fn utf16_len(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// The byte offset in `s` after its first `units` UTF-16 units (the end of the character a
/// split surrogate pair belongs to).
pub fn byte_at_utf16(s: &str, units: usize) -> usize {
    let mut n = 0;
    for (i, c) in s.char_indices() {
        if n >= units {
            return i;
        }
        n += c.len_utf16();
    }
    s.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates() {
        let mut x = false;
        assert_eq!(
            translate(r"^a.\/[\s\-]", ""),
            format!("^(?:^a{DOT}/[{SPACE}\\-])")
        );
        assert_eq!(translate(r"\#a[b-c]$", "i"), r"(?:\#[aA][b-cB-C]$)");
        assert_eq!(
            translate(r"^(?<x>a)\k<x>", "m"),
            r"(?:(?:\A|(?<=[\n\r\u{2028}\u{2029}]))(?<x>a)\k<x>)"
        );
        assert!(Re::new("^<a ", "i").test("<A ", &mut x));
        assert!(!Re::new("^<script", "i").test("<ſcript", &mut x));
        assert_eq!(translate(r"[^\[\]&~]", ""), r"(?:[^\[\]\&\~])");
        let re = Re::new(r"\b_", "");
        assert!(re.exec_at("a _", 0, &mut x).is_some());
        assert!(re.exec_at("a_", 0, &mut x).is_none());
        assert_eq!(
            Re::new(r"\s+", "g").replace_all("a \t b", " ", &mut x),
            "a b"
        );
        assert_eq!(Re::new(r"x*", "g").replace_all("ab", "-", &mut x), "-a-b-");
        assert!(!x);
        assert_eq!(utf16_len("a😀"), 3);
        assert_eq!(byte_at_utf16("a😀b", 3), 5);
    }
}
