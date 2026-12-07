// Ported from @mermaid-js/core 13.0.0-beta.5, `src/text/label-source.ts` and
// `src/text/markdown-warning.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! How a label is read as written: a markdown string or plain text, with its written `\n`
//! breaks, and the warning for markdown in a plain label.

use super::label::Markup;
use crate::preprocess::{is_space, js_trim};

/// A label as written, read: the text to lay out and how to read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelSource {
    /// The text, with written `\n` breaks as `<br>`, blank lines dropped and its end breaks
    /// trimmed.
    pub text: String,
    /// `Markdown` for a markdown string, else `Plain`.
    pub markup: Markup,
}

/// The `MARKDOWN_NOT_READ` warning's code.
pub const MARKDOWN_NOT_READ: &str = "MARKDOWN_NOT_READ";
/// The `MARKDOWN_NOT_READ` warning's message.
pub const MARKDOWN_NOT_READ_MESSAGE: &str =
    "Markdown is read only in \"`…`\" or with markdownAlwaysOn: true.";

/// `/^<br\s*\/?>$/i`.
fn is_br(s: &str) -> bool {
    let Some(rest) = s
        .get(..3)
        .filter(|h| h.eq_ignore_ascii_case("<br"))
        .map(|_| &s[3..])
    else {
        return false;
    };
    let rest = rest.trim_start_matches(is_space);
    rest == ">" || rest == "/>"
}

/// `text` without the blanks and `<br>`s at its end (`withoutEndBreaks`).
pub fn without_end_breaks(text: &str) -> &str {
    let mut end = text.len();
    loop {
        // Each pass steps back over blanks (any character up to U+0020) and one `<br>`.
        while let Some(c) = text[..end].chars().next_back() {
            if c > ' ' {
                break;
            }
            end -= c.len_utf8();
        }
        let Some(open) = text[..end].rfind('<') else {
            return &text[..end];
        };
        if !is_br(&text[open..end]) {
            return &text[..end];
        }
        end = open;
    }
}

/// `/^"`([^`]*)`"$/` on `s`: the text between the quoted backticks.
fn quoted_markdown(s: &str) -> Option<&str> {
    let inner = s.strip_prefix("\"`")?.strip_suffix("`\"")?;
    (!inner.contains('`')).then_some(inner)
}

/// `/\$\$[\s\S]*?\$\$|\\n/gi` replaced: a written `\n` (either case) becomes `<br>`, math
/// stays as written.
fn written_breaks(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    let mut from = 0;
    let b = s.as_bytes();
    while i < b.len() {
        if b[i..].starts_with(b"$$")
            && let Some(k) = s[i + 2..].find("$$")
        {
            i += 2 + k + 2;
            continue;
        }
        if b[i] == b'\\' && matches!(b.get(i + 1), Some(b'n' | b'N')) {
            out.push_str(&s[from..i]);
            out.push_str("<br>");
            i += 2;
            from = i;
            continue;
        }
        i += 1;
    }
    out.push_str(&s[from..]);
    out
}

/// `/\n\s*\n/g` replaced with `\n`: blank lines between written lines go.
fn blank_lines(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut from = 0;
    let mut i = 0;
    while let Some(k) = s[i..].find('\n') {
        let at = i + k;
        // The white space run after the `\n`, and the last `\n` in it.
        let run_end = s[at + 1..]
            .char_indices()
            .find(|(_, c)| !is_space(*c))
            .map_or(s.len(), |(j, _)| at + 1 + j);
        match s[at + 1..run_end].rfind('\n') {
            Some(j) => {
                let last = at + 1 + j;
                out.push_str(&s[from..at]);
                out.push('\n');
                from = last + 1;
                i = last + 1;
            }
            None => i = at + 1,
        }
    }
    out.push_str(&s[from..]);
    out
}

/// Reads a label as written (`labelSource`). A quoted markdown string (`"`…`"`, with no
/// backtick inside the outer pair), or a label a parser marked as one (`markdown`), is
/// markdown, without its wrapper. Any other label is plain: tags draw and entities decode, and
/// markdown is text. With `markdown_always_on` every label is markdown; a quoted one is still
/// unwrapped.
///
/// In every label a written `\n` breaks the line as `<br>` does, except inside `$$…$$` math.
/// Blank lines between written lines, and the breaks at the end, are dropped.
pub fn label_source(label: &str, markdown: bool, markdown_always_on: bool) -> LabelSource {
    let read =
        label.contains(['`', '\\', '\n']) || label.chars().next_back().is_some_and(|c| c <= '>');
    // A markdown string has backticks, so a label with nothing to read is none.
    let quoted = if markdown || !read {
        None
    } else {
        quoted_markdown(js_trim(label))
    };
    let text = if read {
        without_end_breaks(&blank_lines(&written_breaks(quoted.unwrap_or(label)))).to_owned()
    } else {
        label.to_owned()
    };
    LabelSource {
        text,
        markup: if markdown || quoted.is_some() || markdown_always_on {
            Markup::Markdown
        } else {
            Markup::Plain
        },
    }
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The end of a pair of emphasis marks around text in one line at `i` (the `RE_PAIR`
/// alternative): the opening mark not after a word character, the closing one not before one
/// or a file extension, and neither next to a blank or another mark.
fn pair_at(s: &str, i: usize) -> Option<usize> {
    let ch = s[i..].chars().next()?;
    if ch != '*' && ch != '_' {
        return None;
    }
    if s[..i].chars().next_back().is_some_and(is_word) {
        return None;
    }
    let lens: &[usize] = if s[i + 1..].starts_with(ch) {
        &[2, 1]
    } else {
        &[1]
    };
    for &len in lens {
        let mark = &s[i..i + len];
        let c = i + len;
        let Some(first) = s[c..].chars().next() else {
            continue;
        };
        if is_space(first) || first == '*' || first == '_' {
            continue;
        }
        let mut e = c + first.len_utf8();
        loop {
            if s[e..].starts_with(mark) {
                let before = s[..e]
                    .chars()
                    .next_back()
                    .expect("after the first character");
                let after = &s[e + len..];
                let mut rest = after.chars();
                let next = rest.next();
                let word_after = next.is_some_and(is_word)
                    || (next == Some('.') && rest.next().is_some_and(is_word));
                if !(is_space(before) || before == '*' || before == '_') && !word_after {
                    return Some(e + len);
                }
            }
            match s[e..].chars().next() {
                Some('\n') | None => break,
                Some(c) => e += c.len_utf8(),
            }
        }
    }
    None
}

/// Whether `text` holds a pair of emphasis marks around text outside math and code spans
/// (`hasPair`).
fn has_pair(text: &str) -> bool {
    let mut i = 0;
    while i < text.len() {
        if text[i..].starts_with("$$")
            && let Some(k) = text[i + 2..].find("$$")
        {
            i += 2 + k + 2;
            continue;
        }
        if text[i..].starts_with('`')
            && let Some(k) = text[i + 1..].find('`')
        {
            i += 1 + k + 1;
            continue;
        }
        if pair_at(text, i).is_some() {
            return true;
        }
        i += text[i..].chars().next().map_or(1, char::len_utf8);
    }
    false
}

/// Whether `source` is plain and holds a pair of emphasis marks around text: markdown the
/// render draws as written, which gets the `MARKDOWN_NOT_READ` warning (`markdownOutside`).
pub fn markdown_outside(source: &LabelSource) -> bool {
    source.markup == Markup::Plain && has_pair(&source.text)
}

/// Upstream's `readLabel` (`text/markdown-warning.ts`): [`label_source`] of `label`, giving the
/// render one `MARKDOWN_NOT_READ` through `inline` when it is plain and holds an emphasis pair.
/// Call it for every label, in place of [`label_source`].
pub fn read_label(
    label: &str,
    markdown: bool,
    markdown_always_on: bool,
    inline: &super::Inline,
) -> LabelSource {
    let source = label_source(label, markdown, markdown_always_on);
    if markdown_outside(&source) {
        inline.warn(crate::Diagnostic::warning(
            MARKDOWN_NOT_READ,
            MARKDOWN_NOT_READ_MESSAGE,
            crate::Range::default(),
        ));
    }
    source
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_labels() {
        let s = label_source("a\\nb", false, false);
        assert_eq!(s.text, "a<br>b");
        assert_eq!(s.markup, Markup::Plain);
        let s = label_source("\"`**x**`\"", false, false);
        assert_eq!((s.text.as_str(), s.markup), ("**x**", Markup::Markdown));
        assert_eq!(label_source("a\n \n b<br/> ", false, false).text, "a\n b");
        assert_eq!(label_source("$$\\neq$$", false, false).text, "$$\\neq$$");
        assert!(markdown_outside(&label_source("a **b** c", false, false)));
        assert!(!markdown_outside(&label_source(
            "snake_case_word",
            false,
            false
        )));
        assert!(!markdown_outside(&label_source("`**b**`", false, false)));
    }
}
