// Ported from @mermaid-js/diagram-class 13.0.0-alpha.2, `src/parser/member.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Class members as v12's `ClassMember` read them: visibility, name, parameters, return type
//! and classifier, and the display text its renderer drew. v12 used a backtracking regex for
//! methods; this is a linear scan with the same result.

use naiad_core::preprocess::js_trim;
use serde::Serialize;

/// A class member: an attribute or a method.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassMember {
    /// `attribute` or `method`.
    pub kind: &'static str,
    /// `+`, `-`, `#`, `~` or empty.
    pub visibility: String,
    /// The name.
    pub name: String,
    /// A method's parameters.
    pub parameters: String,
    /// A method's return type.
    pub return_type: String,
    /// `$` (static), `*` (abstract) or empty.
    pub classifier: String,
    /// `m:<class>#<k>`.
    pub ast: String,
}

/// What one member line reads as.
pub enum Read {
    /// `<<name>>`.
    Annotation(String),
    /// A method or attribute (its `ast` empty).
    Member(ClassMember),
    /// A `)` with no method before it.
    Invalid,
}

fn is_visibility(c: char) -> bool {
    matches!(c, '#' | '+' | '~' | '-')
}

fn is_classifier(c: char) -> bool {
    matches!(c, '$' | '*')
}

fn is_line_end(c: u16) -> bool {
    matches!(c, 10 | 13 | 0x2028 | 0x2029)
}

/// v12 kept one leading blank of a name and trimmed the rest.
fn tidy_name(name: &str) -> String {
    if name.starts_with(' ') {
        format!(" {}", js_trim(name))
    } else {
        js_trim(name).to_owned()
    }
}

fn s(u: &[u16]) -> String {
    String::from_utf16_lossy(u)
}

fn last_index(u: &[u16], c: u8, from: usize) -> Option<usize> {
    (0..=from.min(u.len().saturating_sub(1)))
        .rev()
        .find(|&i| u[i] == u16::from(c))
}

/// A method as v12's `/([#+~-])?(.+)\((.*)\)([\s$*])?(.*)([$*])?/` matched it.
fn method(text: &str) -> Option<ClassMember> {
    let u: Vec<u16> = text.encode_utf16().collect();
    let mut a = 0;
    while a <= u.len() {
        let mut b = a;
        while b < u.len() && !is_line_end(u[b]) {
            b += 1;
        }
        let close = if b > a {
            last_index(&u, b')', b - 1)
        } else {
            None
        };
        let open = match close {
            Some(c) if c > a => last_index(&u, b'(', c - 1),
            _ => None,
        };
        if let (Some(close), Some(open)) = (close, open)
            && close >= a
            && open > a
        {
            let first = char::from_u32(u32::from(u[a])).unwrap_or('\0');
            let vis = if is_visibility(first) && open >= a + 2 {
                first.to_string()
            } else {
                String::new()
            };
            let mut r = close + 1;
            let mut mark = String::new();
            if let Some(&next) = u.get(r) {
                let nc = char::from_u32(u32::from(next)).unwrap_or('\0');
                if naiad_core::preprocess::is_space(nc) || is_classifier(nc) {
                    mark = js_trim(&nc.to_string()).to_owned();
                    r += 1;
                }
            }
            let mut e = r;
            while e < u.len() && !is_line_end(u[e]) {
                e += 1;
            }
            let mut return_type = js_trim(&s(&u[r..e])).to_owned();
            let mut classifier = if mark == "$" || mark == "*" {
                mark
            } else {
                String::new()
            };
            if classifier.is_empty()
                && let Some(last) = return_type.chars().last()
                && is_classifier(last)
            {
                classifier = last.to_string();
                return_type.pop();
            }
            let name_from = if vis.is_empty() { a } else { a + 1 };
            return Some(ClassMember {
                kind: "method",
                visibility: vis,
                name: tidy_name(&s(&u[name_from..open])),
                parameters: js_trim(&s(&u[open + 1..close])).to_owned(),
                return_type,
                classifier,
                ast: String::new(),
            });
        }
        a = b + 1;
    }
    None
}

fn attribute(text: &str) -> ClassMember {
    let first = text.chars().next();
    let last = text.chars().last();
    let visibility = first.filter(|&c| is_visibility(c));
    let classifier = last.filter(|&c| is_classifier(c));
    let from = visibility.map_or(0, char::len_utf8);
    let to = text.len() - classifier.map_or(0, char::len_utf8);
    // `text.slice(1, length - 1)` of a one-character text is empty.
    let name = if from <= to { &text[from..to] } else { "" };
    ClassMember {
        kind: "attribute",
        visibility: visibility.map(String::from).unwrap_or_default(),
        name: tidy_name(name),
        parameters: String::new(),
        return_type: String::new(),
        classifier: classifier.map(String::from).unwrap_or_default(),
        ast: String::new(),
    }
}

/// One member line, trimmed as v12 did: an annotation, a method or an attribute; `None` for a
/// blank line.
pub fn read_member(line: &str) -> Option<Read> {
    let text = js_trim(line);
    let units = text.encode_utf16().count();
    if text.starts_with("<<") && text.ends_with(">>") {
        let u: Vec<u16> = text.encode_utf16().collect();
        // `substring(2, length - 2)` swaps its bounds when they cross.
        let (a, b) = if units >= 4 {
            (2, units - 2)
        } else {
            (units - 2, 2)
        };
        return Some(Read::Annotation(s(&u[a.min(b)..a.max(b)])));
    }
    if text.find(')').is_some_and(|i| i > 0) {
        return Some(method(text).map_or(Read::Invalid, Read::Member));
    }
    (!text.is_empty()).then(|| Read::Member(attribute(text)))
}

fn tildes(s: &str) -> usize {
    s.matches('~').count()
}

/// v12 `processSet`: the `~`s paired from both ends inwards become `<` … `>`.
fn process_set(input: &str) -> String {
    let count = tildes(input);
    if count <= 1 {
        return input.to_owned();
    }
    let mut text = input;
    let mut lead = false;
    if !count.is_multiple_of(2) && text.starts_with('~') {
        text = &text[1..];
        lead = true;
    }
    let mut chars: Vec<char> = text.chars().collect();
    let at: Vec<usize> = chars
        .iter()
        .enumerate()
        .filter(|(_, c)| **c == '~')
        .map(|(i, _)| i)
        .collect();
    let mut k = 0;
    while k + 1 + k < at.len() {
        chars[at[k]] = '<';
        chars[at[at.len() - 1 - k]] = '>';
        k += 1;
    }
    let body: String = chars.into_iter().collect();
    if lead { format!("~{body}") } else { body }
}

/// v12 `parseGenericTypes`: `List~int~` → `List<int>`, `Map~K, V~` → `Map<K, V>`.
pub fn parse_generic_types(input: &str) -> String {
    let mut sets: Vec<String> = Vec::new();
    let parts: Vec<&str> = input.split(',').collect();
    for (i, p) in parts.iter().enumerate() {
        sets.push((*p).to_owned());
        if i + 1 < parts.len() {
            sets.push(",".into());
        }
    }
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < sets.len() {
        let mut set = sets[i].clone();
        if set == "," && i > 0 && i + 1 < sets.len() {
            let prev = &sets[i - 1];
            let next = &sets[i + 1];
            if tildes(prev) == 1 && tildes(next) == 1 {
                set = format!("{prev},{next}");
                i += 1;
                out.pop();
            }
        }
        out.push(process_set(&set));
        i += 1;
    }
    out.concat()
}

/// The text v12's renderer drew for a member (`getDisplayDetails`).
pub fn member_display(m: &ClassMember) -> String {
    let mut text = format!("{}{}", m.visibility, parse_generic_types(&m.name));
    if m.kind == "method" {
        text.push_str(&format!(
            "({})",
            parse_generic_types(js_trim(&m.parameters))
        ));
        if !m.return_type.is_empty() {
            text.push_str(" : ");
            text.push_str(&parse_generic_types(&m.return_type));
        }
    }
    js_trim(&text).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(line: &str) -> ClassMember {
        match read_member(line) {
            Some(Read::Member(m)) => m,
            _ => panic!("not a member: {line}"),
        }
    }

    #[test]
    fn members() {
        let m = member("+getName(int id) List~String~$");
        assert_eq!(
            (
                m.visibility.as_str(),
                m.name.as_str(),
                m.parameters.as_str()
            ),
            ("+", "getName", "int id")
        );
        assert_eq!(
            (m.return_type.as_str(), m.classifier.as_str()),
            ("List~String~", "$")
        );
        assert_eq!(member_display(&m), "+getName(int id) : List<String>");
        let a = member("-int count*");
        assert_eq!((a.name.as_str(), a.classifier.as_str()), ("int count", "*"));
        assert!(matches!(read_member("x)"), Some(Read::Invalid)));
        assert!(matches!(read_member(")x"), Some(Read::Member(_))));
        assert!(
            matches!(read_member("<<interface>>"), Some(Read::Annotation(s)) if s == "interface")
        );
        assert_eq!(parse_generic_types("Map~K, V~"), "Map<K, V>");
    }
}
