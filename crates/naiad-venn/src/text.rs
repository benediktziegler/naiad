// Ported from @mermaid-js/diagram-venn 13.0.0-alpha.2, `src/parser/text.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Value conversion for the venn parser: v12's `normalizeText`, the title's quotes, AST id
//! escaping, and how messages write ids and lists.

use naiad_core::preprocess::js_trim;

/// Whether `c` is percent-encoded in an AST id: the separators of venn ids (`%>@#+`) and the
/// characters XML 1.0 cannot hold.
fn escaped(c: char) -> bool {
    matches!(
        c,
        '%' | '>' | '@' | '#' | '+' | '\u{0}'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}'
            | '\u{7f}' | '\u{fffe}' | '\u{ffff}'
    )
}

/// An id as it goes into an AST id.
pub fn esc(name: &str) -> String {
    if !name.chars().any(escaped) {
        return name.to_owned();
    }
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if escaped(c) {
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

/// Whether `trimmed` is wrapped in one pair of `"`.
fn quoted(trimmed: &str) -> bool {
    trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"')
}

/// v12's `normalizeText`: trimmed, then one pair of surrounding `"` removed.
pub fn normalize_text(text: &str) -> String {
    let trimmed = js_trim(text);
    if quoted(trimmed) {
        trimmed[1..trimmed.len() - 1].to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// One pair of surrounding quotes removed; any other title as v12 kept it.
pub fn title_text(text: &str) -> String {
    let trimmed = js_trim(text);
    if quoted(trimmed) {
        trimmed[1..trimmed.len() - 1].to_owned()
    } else {
        text.to_owned()
    }
}

/// v12's id rule (`IDENTIFIER`).
fn bare_id(name: &str) -> bool {
    let mut cs = name.chars();
    cs.next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && cs.all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// The keyword rules that come before `IDENTIFIER` in `venn.jison` and take a bare id's start.
fn keyword_first(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower == "title" {
        return true;
    }
    ["set", "union", "text", "style", "venn-beta"]
        .iter()
        .any(|k| {
            lower.starts_with(k)
                && !lower[k.len()..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
        })
}

/// Whether `name` lexes as one id when written bare (v12's lexer).
pub fn is_bare_id(name: &str) -> bool {
    bare_id(name) && !keyword_first(name)
}

/// An id as a message writes it in a statement: bare when it lexes as an id, else quoted.
pub fn id_text(name: &str) -> String {
    if is_bare_id(name) {
        name.to_owned()
    } else {
        format!("\"{name}\"")
    }
}

/// `a`, `a and b`, `a, b and c`.
pub fn list_of(parts: &[String]) -> String {
    match parts {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_and_quotes() {
        assert_eq!(esc("a+b%c"), "a%2Bb%25c");
        assert_eq!(esc("x\u{1}\u{fffe}"), "x%01%FFFE");
        assert_eq!(normalize_text("  \"a b\" "), "a b");
        assert_eq!(title_text(" plain "), " plain ");
        assert!(is_bare_id("Sets"));
        assert!(!is_bare_id("set-x"));
        assert!(!is_bare_id("Title"));
        assert!(is_bare_id("titles"));
        assert_eq!(id_text("a b"), "\"a b\"");
        assert_eq!(list_of(&["a".into(), "b".into(), "c".into()]), "a, b and c");
    }
}
