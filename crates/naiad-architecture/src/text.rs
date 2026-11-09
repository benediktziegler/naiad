// Ported from mermaid 12.3.0, `src/rendering-util/createText.ts` (the SVG side:
// `createFormattedText`, `updateTextContentAndStyles`), `src/rendering-util/splitText.ts` and
// `src/rendering-util/handle-markdown-text.ts` (`markdownToLines`, `preprocessMarkdown`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The lines of a label as v12's `createText` writes them without HTML labels: the label's
//! markdown split into words, and the words into lines that fit a width.

use naiad_core::ascii::graphemes;
use naiad_core::v12::decode_entities;
use naiad_marked::{Kind, MAX_MARKDOWN, Marked, Token};

/// How a word is styled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WordKind {
    /// Plain.
    Normal,
    /// `**bold**`.
    Strong,
    /// `*italic*`.
    Em,
}

/// A word of a label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word {
    /// The text, as markdown left it (`&amp;`, `&lt;` and `&gt;` still escaped).
    pub content: String,
    /// Its style.
    pub kind: WordKind,
}

/// `decodeHTMLEntities`.
pub(crate) fn decode_html(text: &str) -> String {
    text.replace("&amp;", "\u{0}AMP\u{0}")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("\u{0}AMP\u{0}", "&")
}

/// What a line's `<tspan>` holds: the words, each after the first with a space before it.
pub(crate) fn line_text(line: &[Word]) -> String {
    let mut s = String::new();
    for (i, w) in line.iter().enumerate() {
        if i > 0 {
            s.push(' ');
        }
        s.push_str(&decode_html(&w.content));
    }
    s
}

/// White space runs as one space, as the measuring step reads a text's content.
pub(crate) fn collapse(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for c in text.chars() {
        if matches!(c, ' ' | '\t' | '\n' | '\r') {
            if !space {
                out.push(' ');
            }
            space = true;
        } else {
            out.push(c);
            space = false;
        }
    }
    out
}

/// `preprocessMarkdown`: `<br/>` as line breaks, runs of line breaks as one, then `dedent`.
fn preprocess(markdown: &str) -> String {
    let text = markdown.replace("<br/>", "\n");
    let mut collapsed = String::with_capacity(text.len());
    let mut newlines = 0;
    for c in text.chars() {
        if c == '\n' {
            newlines += 1;
            continue;
        }
        if newlines > 0 {
            collapsed.push('\n');
            newlines = 0;
        }
        collapsed.push(c);
    }
    if newlines > 0 {
        collapsed.push('\n');
    }
    dedent(&collapsed)
}

/// ts-dedent 2.2.0's `dedent` on a plain string: the last line break and the blanks after it
/// dropped, the smallest indentation (tabs and spaces) of the lines after a line break removed
/// from each of them, and a line break at the start dropped.
fn dedent(text: &str) -> String {
    // `.replace(/\r?\n([\t ]*)$/, "")`
    let trimmed = text.trim_end_matches(['\t', ' ']);
    let text = match trimmed.strip_suffix('\n') {
        Some(t) => t.strip_suffix('\r').unwrap_or(t),
        None => text,
    };
    // `/\n([\t ]+|(?!\s).)/g`: a line's indentation, or 0 before a non-blank character.
    let mut min: Option<usize> = None;
    for (i, _) in text.match_indices('\n') {
        let rest = &text[i + 1..];
        let indent = rest.len() - rest.trim_start_matches(['\t', ' ']).len();
        let counted = match rest.chars().next() {
            _ if indent > 0 => Some(indent),
            Some(c) if !naiad_core::preprocess::is_space(c) => Some(0),
            _ => None,
        };
        if let Some(n) = counted {
            min = Some(min.map_or(n, |m| m.min(n)));
        }
    }
    let mut out = String::with_capacity(text.len());
    match min {
        Some(n) if n > 0 => {
            // `.replace(new RegExp("\n[\t ]{" + n + "}", "g"), "\n")`
            let mut rest = text;
            while let Some(i) = rest.find('\n') {
                out.push_str(&rest[..=i]);
                rest = &rest[i + 1..];
                let indent = rest.len() - rest.trim_start_matches(['\t', ' ']).len();
                if indent >= n {
                    rest = &rest[n..];
                }
            }
            out.push_str(rest);
        }
        _ => out.push_str(text),
    }
    // `.replace(/^\r?\n/, "")`
    let start = if out.starts_with("\r\n") {
        2
    } else {
        usize::from(out.starts_with('\n'))
    };
    out.split_off(start)
}

/// The words of a markdown text token's lines, from `markdownToLines`' `processNode`.
fn push_text(lines: &mut Vec<Vec<Word>>, text: &str, kind: WordKind) {
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            lines.push(Vec::new());
        }
        for w in line.split(' ').filter(|w| !w.is_empty()) {
            push_word(lines, w.replace("&#39;", "'"), kind);
        }
    }
}

fn push_word(lines: &mut [Vec<Word>], content: String, kind: WordKind) {
    if let Some(line) = lines.last_mut() {
        line.push(Word { content, kind });
    }
}

/// `processNode`: text, emphasis and inline HTML give words; other tokens are dropped.
fn process(lines: &mut Vec<Vec<Word>>, token: &Token, kind: WordKind) {
    match token.kind {
        Kind::Text => push_text(lines, &token.text, kind),
        Kind::Strong | Kind::Em => {
            let kind = if token.kind == Kind::Strong {
                WordKind::Strong
            } else {
                WordKind::Em
            };
            for t in &token.tokens {
                process(lines, t, kind);
            }
        }
        Kind::Html => push_word(lines, token.text.clone(), WordKind::Normal),
        _ => {}
    }
}

/// `markdownToLines`: the label's lines of styled words, read with marked's lexer.
///
/// When the label is longer than [`MAX_MARKDOWN`] or `marked`'s work budget runs out, naiad
/// splits the text at spaces and line breaks without reading its markdown.
pub fn markdown_to_lines(markdown: &str, marked: &mut Marked) -> Vec<Vec<Word>> {
    let text = preprocess(markdown);
    let tokens = if text.len() > MAX_MARKDOWN {
        None
    } else {
        marked.lex(&text)
    };
    let mut lines = vec![Vec::new()];
    let Some(tokens) = tokens else {
        push_text(&mut lines, &text, WordKind::Normal);
        return lines;
    };
    for t in &tokens {
        match t.kind {
            Kind::Paragraph => {
                for c in &t.tokens {
                    process(&mut lines, c, WordKind::Normal);
                }
            }
            Kind::Html => push_word(&mut lines, t.text.clone(), WordKind::Normal),
            _ => push_word(&mut lines, t.raw.clone(), WordKind::Normal),
        }
    }
    lines
}

/// naiad's own limit (v12 has none): the most characters wrapping measures for one label.
/// Wrapping re-measures a line for every word it adds, so long labels cost the square of their
/// length; past the limit the rest of the label goes on one line, unmeasured.
pub const WRAP_WORK_LIMIT: usize = 2_000_000;

/// How much measuring a label has left.
struct Budget(std::cell::Cell<usize>);

impl Budget {
    fn spend(&self, n: usize) {
        self.0.set(self.0.get().saturating_sub(n.max(1)));
    }

    fn exhausted(&self) -> bool {
        self.0.get() == 0
    }
}

/// `splitWordToFitWidth`: the longest start of the word that fits (at least one character),
/// and the rest.
fn split_word(fits: &mut dyn FnMut(&[Word]) -> bool, word: &Word, budget: &Budget) -> (Word, Word) {
    budget.spend(word.content.len());
    let chars: Vec<&str> = graphemes(&word.content).iter().map(|g| g.text).collect();
    let mut used = 0;
    while used < chars.len() && !budget.exhausted() {
        let candidate = Word {
            content: chars[..=used].concat(),
            kind: word.kind,
        };
        if !fits(std::slice::from_ref(&candidate)) {
            break;
        }
        used += 1;
    }
    if used == 0 && !chars.is_empty() {
        used = 1;
    }
    (
        Word {
            content: chars[..used].concat(),
            kind: word.kind,
        },
        Word {
            content: chars[used..].concat(),
            kind: word.kind,
        },
    )
}

/// `splitLineToFitWidth`.
fn split_line(
    words: &[Word],
    fits: &mut dyn FnMut(&[Word]) -> bool,
    budget: &Budget,
) -> Vec<Vec<Word>> {
    let mut words: std::collections::VecDeque<Word> = words.iter().cloned().collect();
    let mut lines: Vec<Vec<Word>> = Vec::new();
    let mut line: Vec<Word> = Vec::new();
    loop {
        if budget.exhausted() {
            line.extend(words);
            if !line.is_empty() {
                lines.push(line);
            }
            return lines;
        }
        if words.is_empty() {
            if !line.is_empty() {
                lines.push(line);
            }
            return lines;
        }
        let mut joiner = false;
        if words[0].content == " " {
            joiner = true;
            words.pop_front();
        }
        let next = words.pop_front().unwrap_or(Word {
            content: " ".to_owned(),
            kind: WordKind::Normal,
        });
        let mut with_next = line.clone();
        if joiner {
            with_next.push(Word {
                content: " ".to_owned(),
                kind: WordKind::Normal,
            });
        }
        with_next.push(next.clone());
        if fits(&with_next) {
            line = with_next;
            continue;
        }
        if !line.is_empty() {
            lines.push(std::mem::take(&mut line));
            words.push_front(next);
        } else if !next.content.is_empty() {
            let (head, rest) = split_word(fits, &next, budget);
            lines.push(vec![head]);
            if !rest.content.is_empty() {
                words.push_front(rest);
            }
        }
    }
}

/// `splitLineToFitWidth` refuses a line too wide to fit whose words hold a line break (the
/// source of a markdown block such as a list), and v12's render fails.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SplitError;

/// The lines `createText` writes for a label in `width`, measuring a line's text with
/// `measure`.
pub fn wrap(
    text: &str,
    width: f64,
    measure: &dyn Fn(&str) -> f64,
    marked: &mut Marked,
) -> Result<Vec<Vec<Word>>, SplitError> {
    // createText: `<br>` variants as `<br/>`, then v12's entity placeholders decoded.
    let text = normalize_breaks(text);
    let text = decode_entities(&text);
    let budget = Budget(std::cell::Cell::new(WRAP_WORK_LIMIT));
    let mut fits = |line: &[Word]| {
        if budget.exhausted() {
            return true;
        }
        let text = collapse(&line_text(line));
        budget.spend(text.len());
        measure(&text) <= width
    };
    let mut out = Vec::new();
    for line in markdown_to_lines(&text, marked) {
        if fits(&line) {
            out.push(line);
        } else if line.iter().any(|w| w.content.contains('\n')) {
            // splitLineToFitWidth throws.
            return Err(SplitError);
        } else {
            out.extend(split_line(&line, &mut fits, &budget));
        }
    }
    Ok(out)
}

/// `text.replace(/<br\s*\/?>/g, "<br/>")`.
fn normalize_breaks(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find("<br") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 3..];
        let ws = after.len() - after.trim_start().len();
        let tail = &after[ws..];
        let tail = tail.strip_prefix('/').unwrap_or(tail);
        if let Some(t) = tail.strip_prefix('>') {
            out.push_str("<br/>");
            rest = t;
        } else {
            out.push_str("<br");
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrap(text: &str, width: f64, m: &dyn Fn(&str) -> f64) -> Vec<Vec<Word>> {
        super::wrap(
            text,
            width,
            m,
            &mut Marked::new(naiad_marked::DEFAULT_BUDGET),
        )
        .unwrap()
    }

    fn words(lines: &[Vec<Word>]) -> Vec<String> {
        lines.iter().map(|l| line_text(l)).collect()
    }

    #[test]
    fn wraps_at_the_width() {
        let m = |s: &str| s.chars().count() as f64 * 10.0;
        assert_eq!(words(&wrap("a bb ccc", 45.0, &m)), ["a bb", "ccc"]);
        assert_eq!(words(&wrap("abcdefgh", 30.0, &m)), ["abc", "def", "gh"]);
        assert_eq!(words(&wrap("x<br>y<br />z", 100.0, &m)), ["x", "y", "z"]);
        assert_eq!(words(&wrap("", 100.0, &m)), [""]);
    }

    #[test]
    fn long_labels_stop_measuring() {
        let m = |s: &str| s.chars().count() as f64 * 10.0;
        let long = "x".repeat(200_000);
        let start = std::time::Instant::now();
        let lines = wrap(&long, 5.0, &m);
        assert!(start.elapsed().as_secs() < 10);
        assert_eq!(words(&lines).concat(), long);
        let spaced = "ab ".repeat(100_000);
        let lines = wrap(&spaced, 1e9, &m);
        assert!(lines.len() <= 2);
    }

    #[test]
    fn reads_emphasis() {
        let lines = wrap("**Big** *small* `code` [link](x)", 1e9, &|_| 0.0);
        let kinds: Vec<_> = lines[0]
            .iter()
            .map(|w| (w.content.as_str(), w.kind))
            .collect();
        assert_eq!(kinds, [("Big", WordKind::Strong), ("small", WordKind::Em)]);
    }

    #[test]
    fn blocks_with_line_breaks_do_not_split() {
        let m = |s: &str| s.chars().count() as f64 * 10.0;
        let r = super::wrap("1. one<br>2. two", 30.0, &m, &mut Marked::new(1_000_000));
        assert_eq!(r, Err(SplitError));
    }

    #[test]
    fn dedents_like_ts_dedent() {
        assert_eq!(dedent("a\n  b\n    c"), "a\nb\n  c");
        assert_eq!(dedent("\n  a\n  b\n  "), "a\nb");
        assert_eq!(dedent("  a\n\tb"), "  a\nb");
    }
}
