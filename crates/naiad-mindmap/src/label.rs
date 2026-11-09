// Ported from mermaid 12.3.0, `src/rendering-util/handle-markdown-text.ts`
// (`preprocessMarkdown`, `markdownToLines`, over marked's lexer from `naiad_marked`), `src/rendering-util/splitText.ts`
// (`splitLineToFitWidth`, `splitWordToFitWidth`) and `src/rendering-util/createText.ts`
// (`createFormattedText`, `updateTextContentAndStyles`: SVG text labels), with ts-dedent's
// `dedent`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// ts-dedent: Copyright (c) 2018 Tamino Martinius. MIT License (see THIRD_PARTY_NOTICES).

//! Node labels: markdown words wrapped into rows of SVG text, and the text's box.

use naiad_core::ascii::graphemes;
use naiad_core::text::{Font, Measurer, Style};
use naiad_marked::{self as marked, MAX_MARKDOWN, Marked, Token};

use crate::geometry::BBox;

/// `createFormattedText`'s line height, in em.
pub const LINE_HEIGHT: f64 = 1.1;

/// How a word is set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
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
    /// Its text.
    pub text: String,
    /// How it is set.
    pub kind: Kind,
}

/// ts-dedent's `dedent` on one string.
fn dedent(s: &str) -> String {
    // A trailing line break and the blanks after it go.
    let mut s = s.to_owned();
    if let Some(i) = s.rfind('\n') {
        let tail = &s[i + 1..];
        if tail.bytes().all(|b| b == b' ' || b == b'\t') {
            let cut = if i > 0 && s.as_bytes()[i - 1] == b'\r' {
                i - 1
            } else {
                i
            };
            s.truncate(cut);
        }
    }
    // The indentation of each line after a line break: its run of blanks, or 0 when a
    // character other than white space starts it.
    let b = s.as_bytes();
    let mut indents = Vec::new();
    for (i, &c) in b.iter().enumerate() {
        if c != b'\n' {
            continue;
        }
        let run = b[i + 1..]
            .iter()
            .take_while(|&&c| c == b' ' || c == b'\t')
            .count();
        if run > 0 {
            indents.push(run);
        } else if let Some(next) = s[i + 1..].chars().next()
            && !naiad_core::preprocess::is_space(next)
        {
            indents.push(0);
        }
    }
    if let Some(&min) = indents.iter().min()
        && min > 0
    {
        let mut out = String::with_capacity(s.len());
        let mut rest = s.as_str();
        while let Some(i) = rest.find('\n') {
            out.push_str(&rest[..=i]);
            rest = &rest[i + 1..];
            let run = rest
                .bytes()
                .take_while(|&c| c == b' ' || c == b'\t')
                .count();
            if run >= min {
                rest = &rest[min..];
            }
        }
        out.push_str(rest);
        s = out;
    }
    if let Some(r) = s.strip_prefix("\r\n").or_else(|| s.strip_prefix('\n')) {
        s = r.to_owned();
    }
    s
}

/// `preprocessMarkdown`.
fn preprocess(md: &str) -> String {
    let s = md.replace("<br/>", "\n");
    let mut collapsed = String::with_capacity(s.len());
    let mut breaks = 0;
    for c in s.chars() {
        if c == '\n' {
            breaks += 1;
            continue;
        }
        if breaks > 0 {
            collapsed.push('\n');
            breaks = 0;
        }
        collapsed.push(c);
    }
    if breaks > 0 {
        collapsed.push('\n');
    }
    dedent(&collapsed)
}

/// `processNode`: the words of an inline token, set as `kind` (the innermost `strong` or
/// `em` around them).
fn process(token: &Token, kind: Kind, lines: &mut Vec<Vec<Word>>) {
    match token.kind {
        marked::Kind::Text => words(&token.text, kind, lines),
        marked::Kind::Strong | marked::Kind::Em => {
            let inner = if token.kind == marked::Kind::Strong {
                Kind::Strong
            } else {
                Kind::Em
            };
            for t in &token.tokens {
                process(t, inner, lines);
            }
        }
        marked::Kind::Html => push(lines, &token.text),
        _ => {}
    }
}

/// A text token's words, a line break starting a new line.
fn words(text: &str, kind: Kind, lines: &mut Vec<Vec<Word>>) {
    for (n, line) in text.split('\n').enumerate() {
        if n > 0 {
            lines.push(Vec::new());
        }
        let current = lines.last_mut().expect("never empty");
        for word in line.split(' ') {
            let word = word.replace("&#39;", "'");
            if !word.is_empty() {
                current.push(Word { text: word, kind });
            }
        }
    }
}

/// A word as it is (`html` and non-paragraph tokens).
fn push(lines: &mut [Vec<Word>], text: &str) {
    if let Some(current) = lines.last_mut() {
        current.push(Word {
            text: text.to_owned(),
            kind: Kind::Normal,
        });
    }
}

/// `markdownToLines`: the label's lines of words, from marked's tokens. A label marked cannot
/// read within naiad's limits (see `naiad_marked`) is one plain paragraph.
pub fn markdown_to_lines(md: &str) -> Vec<Vec<Word>> {
    let pre = preprocess(md);
    let mut lines: Vec<Vec<Word>> = vec![Vec::new()];
    let tokens = (pre.len() <= MAX_MARKDOWN)
        .then(|| Marked::default().lex(&pre))
        .flatten();
    let Some(tokens) = tokens else {
        words(pre.trim_matches('\n'), Kind::Normal, &mut lines);
        return lines;
    };
    for token in &tokens {
        match token.kind {
            marked::Kind::Paragraph => {
                for t in &token.tokens {
                    process(t, Kind::Normal, &mut lines);
                }
            }
            marked::Kind::Html => push(&mut lines, &token.text),
            _ => push(&mut lines, &token.raw),
        }
    }
    lines
}

/// A run of a row: a `text-inner-tspan` (every run after the first starts with a space).
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    /// Its text.
    pub text: String,
    /// Bold.
    pub bold: bool,
    /// Italic.
    pub italic: bool,
}

/// A label set as SVG text.
#[derive(Debug, Clone, PartialEq)]
pub struct TextBlock {
    /// Its rows.
    pub rows: Vec<Vec<Run>>,
    /// The `<text>`'s box (`None` when it has no text).
    pub bbox: Option<BBox>,
}

struct Setter<'a> {
    measurer: &'a dyn Measurer,
    family: &'a str,
    size: f64,
    width: f64,
}

/// `decodeHTMLEntities`: what `updateTextContentAndStyles` writes into a run.
fn decode_html(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let (c, len) = if rest.starts_with("&amp;") {
            ('&', 5)
        } else if rest.starts_with("&lt;") {
            ('<', 4)
        } else if rest.starts_with("&gt;") {
            ('>', 4)
        } else {
            ('&', 1)
        };
        out.push(c);
        rest = &rest[len..];
    }
    out.push_str(rest);
    out
}

impl Setter<'_> {
    fn run_width(&self, text: &str, kind: Kind) -> f64 {
        let text = &decode_html(text);
        let font = Font {
            family: self.family.to_owned(),
            size: self.size,
            weight: if kind == Kind::Strong { 700 } else { 400 },
        };
        self.measurer.width(text, &font, Style::NONE)
    }

    /// `computeWidthOfText`: the row's runs side by side.
    fn line_width(&self, line: &[Word]) -> f64 {
        let mut w = 0.0;
        for (i, word) in line.iter().enumerate() {
            w += if i == 0 {
                self.run_width(&word.text, word.kind)
            } else {
                self.run_width(&format!(" {}", word.text), word.kind)
            };
        }
        w
    }

    fn fits(&self, line: &[Word]) -> bool {
        self.line_width(line) <= self.width
    }

    /// `splitWordToFitWidth` from grapheme `from` of `chars`: the end of the longest run that
    /// fits (at least one grapheme). Widths grow with the run, so the first run that does not
    /// fit is found by galloping, as the grapheme-by-grapheme walk would find it, in time
    /// proportional to the run.
    fn split_word(&self, chars: &[&str], from: usize, kind: Kind) -> usize {
        let fits = |k: usize| self.run_width(&chars[from..k].concat(), kind) <= self.width;
        // The largest k with fits(from + 1..=k) all true.
        let mut lo = from;
        let mut step = 1;
        let mut hi = chars.len() + 1;
        while lo + step < hi {
            if fits(lo + step) {
                lo += step;
                step *= 2;
            } else {
                hi = lo + step;
                break;
            }
        }
        while lo + 1 < hi {
            let mid = lo + (hi - lo) / 2;
            if fits(mid) { lo = mid } else { hi = mid }
        }
        if lo == from && from < chars.len() {
            from + 1
        } else {
            lo
        }
    }

    /// `splitLineToFitWidth`. The row's width is kept as it grows, adding each word's width in
    /// the order `computeWidthOfText` would sum them, and a word that fits no row is cut into
    /// rows in one pass over its graphemes.
    fn split_line(&self, line: &[Word]) -> Vec<Vec<Word>> {
        let mut words: std::collections::VecDeque<Word> = line.iter().cloned().collect();
        let mut lines = Vec::new();
        let mut current: Vec<Word> = Vec::new();
        let mut width = 0.0;
        loop {
            if words.is_empty() {
                if !current.is_empty() {
                    lines.push(current);
                }
                return lines;
            }
            let mut joiner = false;
            if words[0].text == " " {
                joiner = true;
                words.pop_front();
            }
            let next = words.pop_front().unwrap_or(Word {
                text: " ".into(),
                kind: Kind::Normal,
            });
            // The width `computeWidthOfText` gives `current`, then the joiner, then `next`.
            let mut with = width;
            let added = joiner
                .then_some((" ", Kind::Normal))
                .into_iter()
                .chain([(next.text.as_str(), next.kind)]);
            for (count, (text, kind)) in (current.len()..).zip(added) {
                with += if count == 0 {
                    self.run_width(text, kind)
                } else {
                    self.run_width(&format!(" {text}"), kind)
                };
            }
            if with <= self.width {
                if joiner {
                    current.push(Word {
                        text: " ".into(),
                        kind: Kind::Normal,
                    });
                }
                current.push(next);
                width = with;
                continue;
            }
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
                width = 0.0;
                words.push_front(next);
            } else if !next.text.is_empty() {
                // Rows of the word until what is left fits on its own.
                let chars: Vec<&str> = graphemes(&next.text).into_iter().map(|g| g.text).collect();
                let mut from = 0;
                loop {
                    let to = self.split_word(&chars, from, next.kind);
                    if to >= chars.len() && from > 0 {
                        words.push_front(Word {
                            text: chars[from..].concat(),
                            kind: next.kind,
                        });
                        break;
                    }
                    lines.push(vec![Word {
                        text: chars[from..to].concat(),
                        kind: next.kind,
                    }]);
                    from = to;
                    if from >= chars.len() {
                        break;
                    }
                }
            }
        }
    }
}

/// `createFormattedText` for a node label (`width` is where it wraps), and the box of the
/// `<text>` as the fixture tool measures it.
pub fn set_text(
    lines: &[Vec<Word>],
    width: f64,
    measurer: &dyn Measurer,
    family: &str,
    size: f64,
) -> TextBlock {
    let setter = Setter {
        measurer,
        family,
        size,
        width,
    };
    let mut rows: Vec<Vec<Word>> = Vec::new();
    for line in lines {
        if setter.fits(line) {
            rows.push(line.clone());
        } else {
            rows.extend(setter.split_line(line));
        }
    }
    let mut right: f64 = 0.0;
    let mut any = false;
    for r in &rows {
        right = right.max(setter.line_width(r));
        any |= r.iter().any(|w| !w.text.is_empty());
    }
    let font = Font {
        family: family.to_owned(),
        size,
        weight: 400,
    };
    let m = measurer.metrics(&font);
    let baseline = |i: usize| (i as f64 * LINE_HEIGHT - 0.1) * size + LINE_HEIGHT * size;
    let bbox = any.then(|| BBox {
        x0: 0.0,
        y0: baseline(0) - m.ascent,
        x1: right,
        y1: baseline(rows.len().saturating_sub(1)) + m.descent,
    });
    let rows = rows
        .into_iter()
        .map(|r| {
            r.into_iter()
                .enumerate()
                .map(|(i, w)| Run {
                    text: if i == 0 {
                        decode_html(&w.text)
                    } else {
                        format!(" {}", decode_html(&w.text))
                    },
                    bold: w.kind == Kind::Strong,
                    italic: w.kind == Kind::Em,
                })
                .collect()
        })
        .collect();
    TextBlock { rows, bbox }
}

#[cfg(test)]
mod tests {
    use super::*;
    use naiad_core::text::TableMeasurer;

    fn words(md: &str) -> Vec<Vec<(String, Kind)>> {
        markdown_to_lines(md)
            .into_iter()
            .map(|l| l.into_iter().map(|w| (w.text, w.kind)).collect())
            .collect()
    }

    #[test]
    fn reads_markdown() {
        assert_eq!(
            words("a **b c** *d*"),
            [vec![
                ("a".into(), Kind::Normal),
                ("b".into(), Kind::Strong),
                ("c".into(), Kind::Strong),
                ("d".into(), Kind::Em)
            ]]
        );
        assert_eq!(words("a<br/>b").len(), 2);
        assert_eq!(words(""), [vec![]]);
        assert_eq!(dedent("\n  a\n  b\n  "), "a\nb");
    }

    #[test]
    fn wraps() {
        let lines = markdown_to_lines("Supercalifragilisticexpialidocious and more words here");
        let t = set_text(&lines, 60.0, &TableMeasurer, "arial", 14.0);
        assert!(t.rows.len() > 2);
        let b = t.bbox.unwrap();
        assert!(b.x1 <= 60.0 && b.y1 > b.y0);
    }
}
