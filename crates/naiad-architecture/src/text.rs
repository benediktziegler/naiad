// Ported from mermaid 12.3.0, `src/rendering-util/createText.ts` (the SVG side:
// `createFormattedText`, `updateTextContentAndStyles`), `src/rendering-util/splitText.ts` and
// `src/rendering-util/handle-markdown-text.ts` (`markdownToLines`, `preprocessMarkdown`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The lines of a label as v12's `createText` writes them without HTML labels: the label's
//! markdown split into words, and the words into lines that fit a width.

use naiad_core::ascii::graphemes;
use naiad_core::v12::decode_entities;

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

/// `preprocessMarkdown`: `<br/>` as line breaks, blank lines dropped, common indentation
/// removed.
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
    collapsed
}

/// `markdownToLines` for text without markdown: each line's words, split at spaces.
///
/// naiad does not port marked yet, so emphasis and other markdown stay as written.
pub fn markdown_to_lines(markdown: &str) -> Vec<Vec<Word>> {
    let text = preprocess(markdown);
    let text = text.trim_matches('\n');
    if text.is_empty() {
        return vec![Vec::new()];
    }
    text.split('\n')
        .map(|line| {
            line.split(' ')
                .filter(|w| !w.is_empty())
                .map(|w| Word {
                    content: w.replace("&#39;", "'"),
                    kind: WordKind::Normal,
                })
                .collect()
        })
        .collect()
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

/// The lines `createText` writes for a label in `width`, measuring a line's text with
/// `measure`.
pub fn wrap(text: &str, width: f64, measure: &dyn Fn(&str) -> f64) -> Vec<Vec<Word>> {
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
    for line in markdown_to_lines(&text) {
        if fits(&line) {
            out.push(line);
        } else {
            out.extend(split_line(&line, &mut fits, &budget));
        }
    }
    out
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
}
