// Ported from mermaid 12.3.0, `src/utils.ts` (`calculateTextDimensions`, `wrapLabel`,
// `breakString`), `src/rendering-util/createText.ts` and `splitText.ts` (SVG labels, without
// markdown), `src/rendering-util/handle-markdown-text.ts` (`nonMarkdownToLines`) and
// `src/diagrams/common/common.ts` (`lineBreakRegex`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Text measuring and wrapping as Mermaid 12 does it for C4 diagrams, with the measurer
//! standing in for the browser (`tools/geometry/c4.mjs` describes the model).

use naiad_core::preprocess::{is_space, js_trim};
use naiad_core::text::{Font, Measurer, Style};

pub use naiad_core::v12::purify;

/// A font as the measurer sees it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextFont {
    /// Size in pixels.
    pub size: f64,
    /// Bold.
    pub bold: bool,
}

/// Measures with one measurer and font family.
pub struct Texts<'a> {
    /// The measurer.
    pub measurer: &'a dyn Measurer,
    /// The font family.
    pub family: &'a str,
}

/// `/<\/?br\s*\/?>/i` at `i`: its length.
pub fn line_break_at(s: &str, i: usize) -> Option<usize> {
    let b = s.as_bytes();
    if b.get(i) != Some(&b'<') {
        return None;
    }
    let mut j = i + 1;
    if b.get(j) == Some(&b'/') {
        j += 1;
    }
    if !b
        .get(j..j + 2)
        .is_some_and(|w| w.eq_ignore_ascii_case(b"br"))
    {
        return None;
    }
    j += 2;
    for c in s[j..].chars() {
        if !is_space(c) {
            break;
        }
        j += c.len_utf8();
    }
    if b.get(j) == Some(&b'/') {
        j += 1;
    }
    (b.get(j) == Some(&b'>')).then(|| j + 1 - i)
}

/// `text.split(common.lineBreakRegex)`.
pub fn split_breaks(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < text.len() {
        if let Some(n) = line_break_at(text, i) {
            out.push(&text[start..i]);
            i += n;
            start = i;
            continue;
        }
        i += text[i..].chars().next().map_or(1, char::len_utf8);
    }
    out.push(&text[start..]);
    out
}

/// `common.hasBreaks`.
pub fn has_breaks(text: &str) -> bool {
    text.char_indices()
        .any(|(i, _)| line_break_at(text, i).is_some())
}

/// `decodeHTMLEntities` of `createText`: `&amp;`, `&lt;` and `&gt;`.
fn decode_html_entities(text: &str) -> String {
    text.replace("&amp;", "\u{0}amp")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("\u{0}amp", "&")
}

/// A line of a label: its words, as `createText` writes them into `<tspan>`s.
pub type Line = Vec<String>;

impl Texts<'_> {
    fn font(&self, f: TextFont) -> Font {
        Font {
            family: self.family.to_owned(),
            size: f.size,
            weight: if f.bold { 700 } else { 400 },
        }
    }

    /// The advance width of `text`.
    pub fn width(&self, text: &str, f: TextFont) -> f64 {
        self.measurer.width(text, &self.font(f), Style::NONE)
    }

    /// Ascent plus descent.
    pub fn height(&self, f: TextFont) -> f64 {
        let m = self.measurer.metrics(&self.font(f));
        m.ascent + m.descent
    }

    /// Ascent and descent.
    pub fn ascent_descent(&self, f: TextFont) -> (f64, f64) {
        let m = self.measurer.metrics(&self.font(f));
        (m.ascent, m.descent)
    }

    /// `calculateTextDimensions`: the widest line and the sum of the line heights, each
    /// rounded.
    pub fn dims(&self, text: &str, f: TextFont) -> (f64, f64) {
        if text.is_empty() {
            return (0.0, 0.0);
        }
        let mut width: f64 = 0.0;
        let mut height = 0.0;
        for line in split_breaks(text) {
            let w = if line.is_empty() {
                self.width("\u{200b}", f)
            } else {
                self.width(line, f)
            };
            width = naiad_core::jsnum::round(width.max(w));
            height += naiad_core::jsnum::round(self.height(f));
        }
        (width, height)
    }

    /// `calculateTextWidth`.
    pub fn text_width(&self, text: &str, f: TextFont) -> f64 {
        self.dims(text, f).0
    }

    /// `wrapLabel(label, maxWidth, config)`, lines joined with `<br/>`.
    pub fn wrap_label(&self, label: &str, max_width: f64, f: TextFont) -> String {
        if label.is_empty() || has_breaks(label) {
            return label.to_owned();
        }
        let words: Vec<&str> = label.split(' ').filter(|w| !w.is_empty()).collect();
        let mut completed: Vec<String> = Vec::new();
        let mut next = String::new();
        for (index, word) in words.iter().enumerate() {
            let word_len = self.text_width(&format!("{word} "), f);
            let next_len = self.text_width(&next, f);
            if word_len > max_width {
                let (hyphenated, remaining) = self.break_string(word, max_width, f);
                completed.push(std::mem::take(&mut next));
                completed.extend(hyphenated);
                next = remaining;
            } else if next_len + word_len >= max_width {
                completed.push(std::mem::take(&mut next));
                next = (*word).to_owned();
            } else if next.is_empty() {
                next = (*word).to_owned();
            } else {
                next = format!("{next} {word}");
            }
            if index + 1 == words.len() {
                completed.push(next.clone());
            }
        }
        completed
            .into_iter()
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join("<br/>")
    }

    /// `breakString(word, maxWidth, "-", config)`: lines that each end where the text gets at
    /// least `max_width` wide, and the rest. The widths grow with the text, so the end is
    /// found by bisection.
    fn break_string(&self, word: &str, max_width: f64, f: TextFont) -> (Vec<String>, String) {
        let chars: Vec<(usize, char)> = word.char_indices().collect();
        let mut lines = Vec::new();
        let mut from = 0;
        loop {
            // The first index k >= from with width(chars[from..=k]) >= max_width.
            let end_of = |k: usize| chars.get(k + 1).map_or(word.len(), |&(i, _)| i);
            let wide = |k: usize| self.text_width(&word[chars[from].0..end_of(k)], f) >= max_width;
            if from >= chars.len() || !wide(chars.len() - 1) {
                let rest = if from < chars.len() {
                    word[chars[from].0..].to_owned()
                } else {
                    String::new()
                };
                return (lines, rest);
            }
            let (mut lo, mut hi) = (from, chars.len() - 1);
            while lo < hi {
                let mid = lo + (hi - lo) / 2;
                if wide(mid) {
                    hi = mid;
                } else {
                    lo = mid + 1;
                }
            }
            let line = &word[chars[from].0..end_of(lo)];
            if lo + 1 == chars.len() {
                lines.push(line.to_owned());
            } else {
                lines.push(format!("{line}-"));
            }
            from = lo + 1;
        }
    }

    /// The width of a line as `createText` measures it: each word's `<tspan>` (the words
    /// after the first with a space before them), summed.
    pub fn line_width(&self, words: &[String], f: TextFont) -> f64 {
        words
            .iter()
            .enumerate()
            .map(|(i, w)| {
                if i == 0 {
                    self.width(w, f)
                } else {
                    self.width(&format!(" {w}"), f)
                }
            })
            .sum()
    }

    /// `createText` with SVG labels and no markdown: the text's lines (at line breaks,
    /// `\n` and the two characters `\n`), each split into lines that fit `width`
    /// (`f64::INFINITY` for no wrapping), measured in font `f`.
    pub fn label_lines(&self, text: &str, width: f64, f: TextFont) -> Vec<Line> {
        let structured =
            non_markdown_lines(&naiad_core::v12::decode_entities(&normalize_breaks(text)));
        let mut out = Vec::new();
        for line in structured {
            let fits = |l: &[String]| self.line_width(l, f) <= width;
            if fits(&line) {
                out.push(line);
            } else {
                out.extend(self.split_line(line, &fits));
            }
        }
        out
    }

    /// `splitLineToFitWidth`.
    fn split_line(&self, words: Line, fits: &dyn Fn(&[String]) -> bool) -> Vec<Line> {
        let mut words: std::collections::VecDeque<String> = words.into();
        let mut lines: Vec<Line> = Vec::new();
        let mut current: Line = Vec::new();
        loop {
            let Some(next) = words.pop_front() else {
                if !current.is_empty() {
                    lines.push(current);
                }
                return lines;
            };
            let mut with_next = current.clone();
            with_next.push(next.clone());
            if fits(&with_next) {
                current = with_next;
                continue;
            }
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
                words.push_front(next);
            } else if !next.is_empty() {
                let (head, rest) = split_word(&next, &|w: &str| fits(&[w.to_owned()]));
                lines.push(vec![head]);
                if !rest.is_empty() {
                    words.push_front(rest);
                }
            }
        }
    }
}

/// `splitWordToFitWidth`: the longest run of graphemes that fits (at least one), and the
/// rest. Widths grow with the text, so the run is found by bisection.
fn split_word(word: &str, fits: &dyn Fn(&str) -> bool) -> (String, String) {
    let ends: Vec<usize> = naiad_core::ascii::graphemes(word)
        .iter()
        .scan(0, |at, g| {
            *at += g.text.len();
            Some(*at)
        })
        .collect();
    // The number of graphemes that fit.
    let (mut lo, mut hi) = (0, ends.len());
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        if fits(&word[..ends[mid - 1]]) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let n = lo.max(1).min(ends.len());
    let cut = ends.get(n.wrapping_sub(1)).copied().unwrap_or(0);
    (word[..cut].to_owned(), word[cut..].to_owned())
}

/// `text.replace(/<br\s*\/?>/g, "<br/>")` (case-sensitive).
fn normalize_breaks(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        if text[i..].starts_with("<br")
            && let Some(n) = line_break_at(text, i)
        {
            out.push_str("<br/>");
            i += n;
            continue;
        }
        let c = text[i..].chars().next().expect("in range");
        out.push(c);
        i += c.len_utf8();
    }
    out
}

/// `nonMarkdownToLines`: lines at `\n`, the two characters `\n` and `<br>` (any case), each
/// trimmed and cut into tags (`<…>`) and runs of other characters but white space, `<` and
/// `>`; the words decoded as the `<tspan>`s show them.
fn non_markdown_lines(text: &str) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut i = 0;
    let b = text.as_bytes();
    let push = |s: &str, lines: &mut Vec<Line>| lines.push(words(js_trim(s)));
    while i < text.len() {
        let n = if b[i] == b'\\' && b.get(i + 1) == Some(&b'n') {
            2
        } else if b[i] == b'\n' {
            1
        } else if b[i] == b'<' {
            // `<br\s*\/?>`, any case, without the `/` before `br`.
            if b.get(i + 1) == Some(&b'/') {
                0
            } else {
                line_break_at(text, i).unwrap_or(0)
            }
        } else {
            0
        };
        if n > 0 {
            push(&text[start..i], &mut lines);
            i += n;
            start = i;
        } else {
            i += text[i..].chars().next().map_or(1, char::len_utf8);
        }
    }
    push(&text[start..], &mut lines);
    lines
}

/// `/<[^>]+>|[^\s<>]+/g` matches, decoded.
fn words(line: &str) -> Line {
    let mut out = Vec::new();
    let mut i = 0;
    while i < line.len() {
        let rest = &line[i..];
        if rest.starts_with('<')
            && let Some(close) = rest[1..].find('>')
            && close > 0
        {
            out.push(decode_html_entities(&rest[..close + 2]));
            i += close + 2;
            continue;
        }
        let run: usize = rest
            .chars()
            .take_while(|&c| !is_space(c) && c != '<' && c != '>')
            .map(char::len_utf8)
            .sum();
        if run > 0 {
            out.push(decode_html_entities(&rest[..run]));
            i += run;
        } else {
            i += rest.chars().next().map_or(1, char::len_utf8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_like_javascript() {
        assert_eq!(split_breaks("a<br/>b</BR>c<br >"), ["a", "b", "c", ""]);
        assert_eq!(
            non_markdown_lines(" a  b \\nc<br>d<b>e</b>"),
            [vec!["a", "b"], vec!["c"], vec!["d", "<b>", "e", "</b>"]]
        );
        assert_eq!(words("x&amp;lt;"), ["x&lt;"]);
    }

    #[test]
    fn splits_words_by_bisection() {
        let fits = |w: &str| w.len() <= 3;
        assert_eq!(split_word("abcdefg", &fits), ("abc".into(), "defg".into()));
        let none = |_: &str| false;
        assert_eq!(split_word("abc", &none), ("a".into(), "bc".into()));
    }
}
