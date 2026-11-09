// Ported from mermaid 12.3.0, `src/preprocess.ts` (`cleanupText`, `cleanupComments`) and
// `src/diagram-api/regexes.ts` (`removeDirectives`): the text v12 hands to the gantt parser.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The source as Mermaid 12's preprocessing leaves it for the gantt parser, with a map back to
//! byte offsets in the original source.

use naiad_core::preprocess::{Preprocessed, is_space};

/// The cleaned text and, for each of its bytes, the offset of that byte in the source.
#[derive(Debug, Clone, Default)]
pub struct Cleaned {
    /// The text the gantt lexer reads.
    pub text: String,
    /// `origin[i]` is the source offset of `text`'s byte `i`; one extra entry for the end.
    pub origin: Vec<usize>,
}

impl Cleaned {
    /// The source offset of cleaned offset `i`.
    pub fn at(&self, i: usize) -> usize {
        self.origin[i.min(self.origin.len() - 1)]
    }

    fn push(&mut self, c: char, from: usize) {
        for k in 0..c.len_utf8() {
            self.origin.push(from + k);
        }
        self.text.push(c);
    }
}

/// `cleanupText` (line breaks, quoted tag attributes), the front matter and directives removed,
/// then `cleanupComments`.
pub fn clean(src: &str, pre: &Preprocessed) -> Cleaned {
    // Characters of the body that survive: not in a directive, CR of CRLF dropped.
    let mut kept: Vec<(char, usize)> = Vec::new();
    let mut i = pre.body_start;
    let bytes = src.as_bytes();
    let mut directives: Vec<_> = pre
        .directives
        .iter()
        .map(|d| d.range)
        .filter(|r| r.end > r.start)
        .collect();
    directives.sort_by_key(|r| r.start);
    let mut next = 0;
    while i < src.len() {
        while directives.get(next).is_some_and(|r| r.start < i) {
            next += 1;
        }
        if let Some(r) = directives.get(next).filter(|r| r.start == i) {
            i = r.end;
            next += 1;
            continue;
        }
        let c = src[i..].chars().next().expect("in range");
        if c == '\r' {
            kept.push(('\n', i));
            i += if bytes.get(i + 1) == Some(&b'\n') {
                2
            } else {
                1
            };
            continue;
        }
        kept.push((c, i));
        i += c.len_utf8();
    }
    quote_attributes(&mut kept);
    let kept = drop_comment_lines(&kept);
    let start = kept
        .iter()
        .position(|(c, _)| !is_space(*c))
        .unwrap_or(kept.len());
    let mut out = Cleaned::default();
    for &(c, at) in &kept[start..] {
        out.push(c, at);
    }
    out.origin
        .push(kept.last().map_or(src.len(), |&(c, at)| at + c.len_utf8()));
    out
}

/// `<(\w+)([^>]*)>` with `="…"` in the attributes turned into `='…'`.
fn quote_attributes(text: &mut [(char, usize)]) {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut i = 0;
    while i < text.len() {
        if text[i].0 != '<' || !text.get(i + 1).is_some_and(|&(c, _)| word(c)) {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < text.len() && word(text[j].0) {
            j += 1;
        }
        // No `>` later means none for any later `<` either.
        let Some(close) = text[j..].iter().position(|&(c, _)| c == '>') else {
            break;
        };
        let end = j + close;
        let mut k = j;
        while k + 1 < end {
            if text[k].0 == '=' && text[k + 1].0 == '"' {
                // Without a closing quote no later `="` closes either.
                let Some(q) = text[k + 2..end].iter().position(|&(c, _)| c == '"') else {
                    break;
                };
                text[k + 1].0 = '\'';
                text[k + 2 + q].0 = '\'';
                k += 3 + q;
                continue;
            }
            k += 1;
        }
        i = end + 1;
    }
}

/// `text.replace(/^\s*%%(?!{)[^\n]+\n?/gm, '')`.
fn drop_comment_lines(text: &[(char, usize)]) -> Vec<(char, usize)> {
    let mut out = Vec::with_capacity(text.len());
    let mut i = 0;
    let mut line_start = true;
    while i < text.len() {
        if line_start {
            let mut j = i;
            while j < text.len() && is_space(text[j].0) {
                j += 1;
            }
            let is_comment = j + 2 < text.len()
                && text[j].0 == '%'
                && text[j + 1].0 == '%'
                && text[j + 2].0 != '{'
                && text[j + 2].0 != '\n';
            if is_comment {
                let mut k = j + 2;
                while k < text.len() && text[k].0 != '\n' {
                    k += 1;
                }
                if k < text.len() {
                    k += 1;
                }
                i = k;
                line_start = true;
                continue;
            }
        }
        let c = text[i];
        out.push(c);
        line_start = c.0 == '\n';
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use naiad_core::preprocess::preprocess;

    fn cleaned(src: &str) -> String {
        clean(src, &preprocess(src)).text
    }

    #[test]
    fn drops_what_v12_drops() {
        assert_eq!(
            cleaned("%% c\ngantt\n  %% d\n  title x %% e"),
            "gantt\n  title x %% e"
        );
        assert_eq!(
            cleaned("---\ntitle: t\n---\n%%{init: {}}%%\ngantt"),
            "gantt"
        );
        assert_eq!(
            cleaned("gantt\r\n  A :a, <b x=\"1\">"),
            "gantt\n  A :a, <b x='1'>"
        );
        let c = clean("  gantt", &preprocess("  gantt"));
        assert_eq!(c.at(0), 2);
        assert_eq!(c.at(5), 7);
    }
}
