// Ported from @mermaid-js/core 13.0.0-alpha.4, `src/text/v12-label.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! A v12 Markdown label read the way v12 drew it, for [`layout_label_with`](super::layout_label_with).

use std::collections::HashMap;

use super::label::{LabelOptions, Markup};
use crate::preprocess::is_space;

/// `/^\s*[-*+] /`.
fn is_list_item(text: &str) -> bool {
    let rest = text.trim_start_matches(is_space);
    let mut c = rest.chars();
    matches!(c.next(), Some('-' | '*' | '+')) && c.next() == Some(' ')
}

/// `text.replace(/\n\s*\n/g, '\n')`.
fn without_blank_lines(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        if let Some(after) = rest.strip_prefix('\n') {
            // The whitespace run after the newline, then its last newline.
            let run = after
                .char_indices()
                .find(|&(_, c)| !is_space(c))
                .map_or(after.len(), |(k, _)| k);
            if let Some(last) = after[..run].rfind('\n') {
                out.push('\n');
                i += 1 + last + 1;
                continue;
            }
        }
        let c = rest.chars().next().unwrap_or(' ');
        out.push(c);
        i += c.len_utf8();
    }
    out
}

/// `text` without the blanks and `<br>`s at its end.
fn without_end_breaks(text: &str) -> &str {
    let mut end = text.len();
    loop {
        // UTF-16 units at most a space: all ASCII.
        while end > 0 && text.as_bytes()[end - 1] <= b' ' {
            end -= 1;
        }
        if end == 0 || text.as_bytes()[end - 1] != b'>' {
            break;
        }
        let Some(open) = text[..end - 1].rfind('<') else {
            break;
        };
        if !is_br(&text[open..end]) {
            break;
        }
        end = open;
    }
    &text[..end]
}

/// `/^<br\s*\/?>$/i`.
fn is_br(tag: &str) -> bool {
    let Some(rest) = tag
        .get(..3)
        .filter(|h| h.eq_ignore_ascii_case("<br"))
        .map(|_| &tag[3..])
    else {
        return false;
    };
    let rest = rest.trim_start_matches(is_space);
    rest == ">" || rest == "/>"
}

fn word(c: u8) -> bool {
    c.is_ascii_alphanumeric()
}

/// The span `s` with `$$…$$` kept and its emphasis markers as character references.
fn span_as_text(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut at = 0;
    let mut i = 0;
    while i < b.len() {
        if b[i..].starts_with(b"$$")
            && let Some(close) = s[i + 2..].find("$$")
        {
            i += 2 + close + 2;
            continue;
        }
        let reference = match b[i] {
            b'*' => Some("&#42;"),
            b'_' if !(i > 0 && word(b[i - 1])) || !(i + 1 < b.len() && word(b[i + 1])) => {
                Some("&#95;")
            }
            _ => None,
        };
        if let Some(r) = reference {
            out.push_str(&s[at..i]);
            out.push_str(r);
            at = i + 1;
        }
        i += 1;
    }
    out.push_str(&s[at..]);
    out
}

/// `text` with the `*` and `_` inside each code span as character references: a run of
/// backticks closed by the next run of the same length.
fn spans_as_text(text: &str) -> String {
    if !text.contains('`') {
        return text.to_owned();
    }
    let b = text.as_bytes();
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'`' {
            let s = i;
            while i < b.len() && b[i] == b'`' {
                i += 1;
            }
            runs.push((s, i - s));
        } else {
            i += 1;
        }
    }
    let mut next = vec![usize::MAX; runs.len()];
    let mut last: HashMap<usize, usize> = HashMap::new();
    for k in (0..runs.len()).rev() {
        next[k] = last.get(&runs[k].1).copied().unwrap_or(usize::MAX);
        last.insert(runs[k].1, k);
    }
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    let mut k = 0;
    while k < runs.len() {
        let j = next[k];
        if j == usize::MAX {
            k += 1;
            continue;
        }
        let end = runs[j].0 + runs[j].1;
        out.push_str(&text[at..runs[k].0]);
        out.push_str(&span_as_text(&text[runs[k].0..end]));
        at = end;
        k = j + 1;
    }
    out.push_str(&text[at..]);
    out
}

/// A v12 Markdown label: the text, with the blank lines between written lines and the breaks
/// at its end dropped, and the options for its mode. `Emphasis`, with the markers inside a code
/// span as character references, or `Plain` for a label that starts with a list marker. A
/// written `\n` is text in both.
pub fn v12_label(text: &str) -> (String, LabelOptions<'static>) {
    let list = is_list_item(text);
    let joined;
    let text = if text.contains('\n') {
        joined = without_blank_lines(text);
        &joined
    } else {
        text
    };
    let kept = without_end_breaks(text);
    let shown = if list {
        kept.to_owned()
    } else {
        spans_as_text(kept)
    };
    (
        shown,
        LabelOptions {
            markup: if list {
                Markup::Plain
            } else {
                Markup::Emphasis
            },
            no_backslash_break: true,
            ..LabelOptions::default()
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_v12_labels() {
        assert_eq!(v12_label("a\n\n \nb<br/> ").0, "a\nb");
        assert_eq!(v12_label("`a*b_c _d`").0, "`a&#42;b_c &#95;d`");
        assert_eq!(v12_label("- *x*").0, "- *x*");
        assert!(matches!(v12_label("- x").1.markup, Markup::Plain));
    }
}
