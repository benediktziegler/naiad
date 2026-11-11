// Ported from mermaid 12.3.0, `src/utils.ts` (`calculateTextDimensions`, `wrapLabel`,
// `breakString`) and `src/diagrams/common/common.ts` (`lineBreakRegex`, `hasBreaks`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Text measuring and wrapping as Mermaid 12 does it for event models. v12 measures each line
//! in an SVG `<text>`; the fixture generator (`conformance/experimental/tools/render-case.mjs`)
//! measures that with the table measurer at 16 px in its font, whatever font v12 asks for, and
//! a line is 16 px high. naiad measures the same way.

use naiad_core::text::{Font, Measurer, Style};

/// The font the generator measures with.
pub const FONT: &str = "\"Recursive Variable\", arial, sans-serif";

/// The font size and line height.
pub const FONT_SIZE: f64 = 16.0;

/// `/<\/?br\s*\/?>/i` at `i`: its length.
fn line_break_at(s: &str, i: usize) -> Option<usize> {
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
        if !naiad_core::preprocess::is_space(c) {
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
fn has_breaks(text: &str) -> bool {
    text.bytes()
        .enumerate()
        .any(|(i, b)| b == b'<' && line_break_at(text, i).is_some())
}

/// Measures as the generator does.
pub struct Texts<'a> {
    /// The measurer.
    pub measurer: &'a dyn Measurer,
}

impl Texts<'_> {
    /// The advance width of `text`.
    pub fn width(&self, text: &str) -> f64 {
        let font = Font {
            family: FONT.to_owned(),
            size: FONT_SIZE,
            weight: 400,
        };
        self.measurer.width(text, &font, Style::NONE)
    }

    /// `calculateTextDimensions`: the widest line (rounded) and 16 px per line.
    pub fn dims(&self, text: &str) -> (f64, f64) {
        if text.is_empty() {
            return (0.0, 0.0);
        }
        let mut width: f64 = 0.0;
        let mut height = 0.0;
        for line in split_breaks(text) {
            let w = if line.is_empty() {
                self.width("\u{200b}")
            } else {
                self.width(line)
            };
            width = naiad_core::jsnum::round(width.max(w));
            height += FONT_SIZE;
        }
        (width, height)
    }

    /// `calculateTextWidth`.
    fn text_width(&self, text: &str) -> f64 {
        self.dims(text).0
    }

    /// `wrapLabel(label, maxWidth, config)`, lines joined with `<br/>`.
    pub fn wrap_label(&self, label: &str, max_width: f64) -> String {
        if label.is_empty() || has_breaks(label) {
            return label.to_owned();
        }
        let words: Vec<&str> = label.split(' ').filter(|w| !w.is_empty()).collect();
        let mut completed: Vec<String> = Vec::new();
        let mut next = String::new();
        for (index, word) in words.iter().enumerate() {
            let word_len = self.text_width(&format!("{word} "));
            let next_len = self.text_width(&next);
            if word_len > max_width {
                let (hyphenated, remaining) = self.break_string(word, max_width);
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
    /// least `max_width` wide, and the rest. The widths grow with the text, so each end is
    /// found by galloping, then bisection, which keeps long words fast.
    fn break_string(&self, word: &str, max_width: f64) -> (Vec<String>, String) {
        let chars: Vec<(usize, char)> = word.char_indices().collect();
        let end_of = |k: usize| chars.get(k + 1).map_or(word.len(), |&(i, _)| i);
        let mut lines = Vec::new();
        let mut from = 0;
        while from < chars.len() {
            let wide = |k: usize| self.text_width(&word[chars[from].0..end_of(k)]) >= max_width;
            // The first index k >= from with a wide line: gallop to bracket it.
            let mut lo = from;
            let mut step = 1;
            let hi = loop {
                let k = (from + step - 1).min(chars.len() - 1);
                if wide(k) {
                    break Some(k);
                }
                if k == chars.len() - 1 {
                    break None;
                }
                lo = k + 1;
                step *= 2;
            };
            let Some(mut hi) = hi else {
                return (lines, word[chars[from].0..].to_owned());
            };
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
        (lines, String::new())
    }
}

/// JavaScript's `s.indexOf(needle)` in UTF-16 units, `-1` when absent.
pub fn index_of(units: &[u16], needle: &str) -> i64 {
    let n: Vec<u16> = needle.encode_utf16().collect();
    units
        .windows(n.len())
        .position(|w| w == n.as_slice())
        .map_or(-1, |p| p as i64)
}

/// JavaScript's `s.lastIndexOf(needle)` for a one-unit needle, `-1` when absent.
pub fn last_index_of(units: &[u16], needle: u16) -> i64 {
    units
        .iter()
        .rposition(|&u| u == needle)
        .map_or(-1, |p| p as i64)
}

/// JavaScript's `s.substring(start, end)` on UTF-16 units: each bound clamped to the string,
/// swapped when the start is past the end.
pub fn substring(units: &[u16], start: i64, end: Option<i64>) -> Vec<u16> {
    let len = units.len() as i64;
    let a = start.clamp(0, len);
    let b = end.unwrap_or(len).clamp(0, len);
    let (a, b) = if a > b { (b, a) } else { (a, b) };
    units[a as usize..b as usize].to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;
    use naiad_core::text::TableMeasurer;

    #[test]
    fn substring_reads_as_javascript() {
        let u: Vec<u16> = "{ab}".encode_utf16().collect();
        assert_eq!(String::from_utf16_lossy(&substring(&u, 1, None)), "ab}");
        assert_eq!(String::from_utf16_lossy(&substring(&u, 0, Some(-2))), "");
        assert_eq!(String::from_utf16_lossy(&substring(&u, 3, Some(1))), "ab");
        assert_eq!(index_of(&u, "{\n"), -1);
        assert_eq!(last_index_of(&u, u16::from(b'}')), 3);
    }

    #[test]
    fn long_words_break_into_lines() {
        let t = Texts {
            measurer: &TableMeasurer,
        };
        let word = "x".repeat(5_000);
        let wrapped = t.wrap_label(&word, 430.0);
        let lines: Vec<&str> = wrapped.split("<br/>").collect();
        assert!(lines.len() > 10);
        assert_eq!(lines.concat().replace('-', ""), word);
    }
}
