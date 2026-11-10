// Ported from mermaid 12.3.0, `src/preprocess.ts` (`cleanupText`, `cleanupComments`),
// `src/diagram-api/regexes.ts` (`removeDirectives`), `src/utils.ts` (`encodeEntities`,
// `decodeEntities`) and `src/diagrams/common/common.ts`
// (`sanitizeText`, `sanitizeMore`, `breakToPlaceholder`, `placeholderToBreak`), and the
// effect (not the code) of DOMPurify on the text `sanitizeText` hands it.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! What Mermaid 12 does to a diagram's text, for the experimental diagrams naiad ports from
//! Mermaid 12 (Mermaid 13 does not have them yet): the source as its preprocessing leaves it
//! for the parser, with a map back to byte offsets in the original source, and
//! `sanitizeText`.

use crate::preprocess::{Preprocessed, is_space};

pub mod curve;
pub mod d3;
pub mod dagre;
pub mod format;
pub mod html;
pub mod jison;
pub mod langium;

/// The cleaned text and, for each of its bytes, the offset of that byte in the source.
#[derive(Debug, Clone, Default)]
pub struct Cleaned {
    /// The text the diagram's lexer reads.
    pub text: String,
    /// `origin[i]` is the source offset of `text`'s byte `i`; one extra entry for the end.
    pub origin: Vec<usize>,
}

impl Cleaned {
    /// The source offset of cleaned offset `i`.
    pub fn at(&self, i: usize) -> usize {
        self.origin[i.min(self.origin.len() - 1)]
    }

    /// The source range of cleaned bytes `start..end`. Offsets past the cleaned text (the line
    /// break Mermaid 12 appends to it) map to the end of the last kept character, so the range
    /// never ends past the source (found by fuzzing).
    pub fn range(&self, start: usize, end: usize) -> crate::Range {
        let last = self.at(usize::MAX);
        let s = self.at(start);
        let e = if end > start {
            (self.at(end - 1) + 1).min(last)
        } else {
            s
        };
        crate::Range::new(s, e.max(s))
    }

    /// Pushes a character that stands for the one source character at `from`, so every one of
    /// its bytes maps there and ranges never end inside a source character.
    fn push_for(&mut self, c: char, from: usize) {
        self.origin.extend(std::iter::repeat_n(from, c.len_utf8()));
        self.text.push(c);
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
    let kept = drop_comment_lines(&body_chars(src, pre));
    let start = kept
        .iter()
        .position(|(c, _)| !is_space(*c))
        .unwrap_or(kept.len());
    to_cleaned(src, &kept, start)
}

/// The text v12 parses for a diagram whose DB sets `preserveCommentsWhenParsing`
/// (agentflow): as [`clean`], with the `%%` comment lines and the white space before the
/// diagram kept (v12's `withComments`).
pub fn clean_keeping_comments(src: &str, pre: &Preprocessed) -> Cleaned {
    to_cleaned(src, &body_chars(src, pre), 0)
}

/// `kept[start..]`, ending where `kept` ends.
fn to_cleaned(src: &str, kept: &[(char, usize)], start: usize) -> Cleaned {
    let mut out = Cleaned::default();
    for &(c, at) in &kept[start..] {
        out.push(c, at);
    }
    out.origin
        .push(kept.last().map_or(src.len(), |&(c, at)| at + c.len_utf8()));
    out
}

/// The body's characters with their source offsets: directives removed, CR and CRLF read as
/// a line break, tag attributes quoted as `cleanupText` quotes them.
fn body_chars(src: &str, pre: &Preprocessed) -> Vec<(char, usize)> {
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
    kept
}

/// `encodeEntities`, which v12 runs on the cleaned text before Langium diagrams parse it: on a
/// line matching `style.*:\S*#.*;`, then on one matching `classDef.*:\S*#.*;`, the line's last
/// `;` is dropped; then every `#\w+;` becomes `ﬂ°name¶ß` (`ﬂ°°n¶ß` for a number). Placeholder
/// characters map to the source offset of the `#` and the `;` they stand for.
pub fn encode_entities(cleaned: &Cleaned) -> Cleaned {
    let mut chars: Vec<(char, usize)> = cleaned
        .text
        .char_indices()
        .map(|(i, c)| (c, cleaned.at(i)))
        .collect();
    for keyword in ["style", "classDef"] {
        drop_style_semicolons(&mut chars, keyword);
    }
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut out = Cleaned::default();
    let mut i = 0;
    while i < chars.len() {
        let (c, at) = chars[i];
        if c == '#' {
            let mut j = i + 1;
            while j < chars.len() && word(chars[j].0) {
                j += 1;
            }
            if j > i + 1 && chars.get(j).is_some_and(|&(c, _)| c == ';') {
                let inner = &chars[i + 1..j];
                let start = usize::from(inner[0].0 == '+');
                let numeric =
                    inner.len() > start && inner[start..].iter().all(|(c, _)| c.is_ascii_digit());
                out.push_for('\u{fb02}', at);
                out.push_for('°', at);
                if numeric {
                    out.push_for('°', at);
                }
                for &(c, a) in inner {
                    out.push(c, a);
                }
                out.push_for('¶', chars[j].1);
                out.push_for('ß', chars[j].1);
                i = j + 1;
                continue;
            }
        }
        out.push(c, at);
        i += 1;
    }
    out.origin.push(cleaned.at(usize::MAX));
    out
}

/// `txt.replace(/<keyword>.*:\S*#.*;/g, s => s.slice(0, -1))`: on each line with such a match
/// the last `;` goes.
fn drop_style_semicolons(chars: &mut Vec<(char, usize)>, keyword: &str) {
    let key: Vec<char> = keyword.chars().collect();
    // `.` stops at these.
    let line_end = |c: char| matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}');
    let mut drop = Vec::new();
    let mut start = 0;
    while start < chars.len() {
        let mut end = start;
        while end < chars.len() && !line_end(chars[end].0) {
            end += 1;
        }
        let line: Vec<char> = chars[start..end].iter().map(|&(c, _)| c).collect();
        // The first keyword leaves the most room for the rest.
        if let Some(p) = (0..line.len()).find(|&p| line[p..].starts_with(&key))
            && let Some(last) = line.iter().rposition(|&c| c == ';')
        {
            // `:\S*#` with the `#` before the last `;`. `hash` is the first `#` from the
            // current position on before any white space, scanning backwards (linear).
            let mut hash = None;
            let mut found = false;
            for q in (p + key.len()..line.len()).rev() {
                if line[q] == ':' && hash.is_some_and(|r| r < last) {
                    found = true;
                    break;
                }
                if is_space(line[q]) {
                    hash = None;
                } else if line[q] == '#' {
                    hash = Some(q);
                }
            }
            if found {
                drop.push(start + last);
            }
        }
        start = end + 1;
    }
    let mut drop = drop.into_iter().peekable();
    let mut k = 0;
    chars.retain(|_| {
        let keep = drop.peek() != Some(&k);
        if !keep {
            drop.next();
        }
        k += 1;
        keep
    });
}

/// `decodeEntities`, which v12 runs on the finished SVG: `ﬂ°°` → `&#`, `ﬂ°` → `&`, `¶ß` → `;`.
pub fn decode_entities(text: &str) -> String {
    text.replace("\u{fb02}°°", "&#")
        .replace("\u{fb02}°", "&")
        .replace("¶ß", ";")
}

/// What HTML reads from `&#digits` or `&name` without a `;` at the start of `rest`, and the
/// bytes of `rest` it used.
fn unterminated_reference(prefix: &str, rest: &str) -> (String, usize) {
    if prefix == "&#" {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 {
            let code: u32 = rest[..digits].parse().unwrap_or(u32::MAX);
            let ch = char::from_u32(code)
                .filter(|_| code > 0)
                .unwrap_or('\u{fffd}');
            return (ch.to_string(), digits);
        }
        return (prefix.to_owned(), 0);
    }
    const LEGACY: [(&str, char); 7] = [
        ("amp", '&'),
        ("lt", '<'),
        ("gt", '>'),
        ("quot", '"'),
        ("nbsp", '\u{a0}'),
        ("copy", '©'),
        ("reg", '®'),
    ];
    match LEGACY.iter().find(|(name, _)| rest.starts_with(name)) {
        Some((name, ch)) => (ch.to_string(), name.len()),
        None => (prefix.to_owned(), 0),
    }
}

/// The text a browser shows for a v12 label after `decodeEntities`: each `ﬂ°name¶ß` or
/// `ﬂ°°n¶ß` placeholder becomes the character its reference `&name;` or `&#n;` names (the
/// common named references; others stay as written), and stray placeholder characters become
/// `&`, `&#` and `;`. Text the user wrote stays as it is, as d3 escapes it.
pub fn display_entities(text: &str) -> String {
    const OPEN: &str = "\u{fb02}°";
    const CLOSE: &str = "¶ß";
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find(OPEN) {
        out.push_str(&rest[..i].replace(CLOSE, ";"));
        let after = &rest[i + OPEN.len()..];
        let (prefix, body_start) = match after.strip_prefix('°') {
            Some(b) => ("&#", b),
            None => ("&", after),
        };
        let body_end = body_start
            .find(CLOSE)
            .filter(|&e| !body_start[..e].contains(OPEN));
        match body_end {
            Some(e) => {
                let reference = format!("{prefix}{};", &body_start[..e]);
                match crate::text::entity_at(&reference, 0) {
                    Some((t, len)) if len == reference.len() => out.push_str(&t),
                    _ => out.push_str(&reference),
                }
                rest = &body_start[e + CLOSE.len()..];
            }
            None => {
                // A placeholder cut by a label's truncation: HTML still reads a numeric
                // reference, and the legacy named ones, without their `;`.
                let (text, used) = unterminated_reference(prefix, body_start);
                out.push_str(&text);
                rest = &body_start[used..];
            }
        }
    }
    out.push_str(&rest.replace(CLOSE, ";"));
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
    // The white space after a line start that is not a comment: every line start inside it
    // reaches the same text, so it is not one either (keeps blank lines linear).
    let mut plain_until = 0;
    while i < text.len() {
        if line_start && i >= plain_until {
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
            plain_until = j;
        }
        let c = text[i];
        out.push(c);
        line_start = c.0 == '\n';
        i += 1;
    }
    out
}

/// `common.sanitizeText(text, config)` with a diagram's own config section, which has no
/// `securityLevel` and no `flowchart.htmlLabels`: line breaks (`<br>`, `<br/>`, …) survive as
/// `<br>`, `<`, `>` and `=` are escaped (`&lt;`, `&gt;`, `&equals;`), then DOMPurify reads the
/// result. Without a `<br>` DOMPurify returns it as it is; with one it parses the text as HTML
/// and writes it back, which decodes character references and escapes `&`, `<`, `>` and
/// no-break spaces again. naiad decodes the numeric references DOMPurify sees there (with
/// or without `;`, C1 controls read as Windows-1252), the named ones `amp`, `lt`, `gt`,
/// `quot`, `apos`, `nbsp` and `equals` with a `;`, and `amp`, `lt`, `gt`, `quot` and `nbsp`
/// without one. Other named references stay as they are (a known gap).
pub fn sanitize_text(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    // breakToPlaceholder, the escapes, then placeholderToBreak, as three passes: a `#br#`
    // can span a placeholder and the text next to it.
    let mut held = String::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        if let Some(n) = break_at(text, i) {
            held.push_str("#br#");
            i += n;
            continue;
        }
        let c = text[i..].chars().next().expect("in range");
        match c {
            '<' => held.push_str("&lt;"),
            '>' => held.push_str("&gt;"),
            '=' => held.push_str("&equals;"),
            _ => held.push(c),
        }
        i += c.len_utf8();
    }
    let out = held.replace("#br#", "<br/>");
    if out.contains('<') {
        reserialize(&out)
    } else {
        out
    }
}

/// `DOMPurify.sanitize(text)` with its default config, as Mermaid 12's `sanitizeText` runs it
/// under the default `securityLevel` (`strict`) and HTML labels: text without a `<` comes
/// back as it is; otherwise the HTML parser reads it and writes it back, so line breaks
/// (`<br>`, `<br/>`, `<BR >`, …) become `<br>`, character references are decoded and `&`,
/// `<`, `>` and no-break spaces escaped again. Other tags are escaped too, where DOMPurify
/// keeps the safe ones (a known gap).
pub fn purify(text: &str) -> String {
    if !text.contains('<') {
        return text.to_owned();
    }
    let mut held = String::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        if let Some(n) = break_at(text, i) {
            held.push_str("<br/>");
            i += n;
            continue;
        }
        let c = text[i..].chars().next().expect("in range");
        held.push(c);
        i += c.len_utf8();
    }
    reserialize(&held)
}

/// `/<br\s*\/?>/i` at `i`: its length.
pub fn break_at(s: &str, i: usize) -> Option<usize> {
    let rest = &s[i..];
    if rest.len() < 4 || !rest.as_bytes()[..3].eq_ignore_ascii_case(b"<br") {
        return None;
    }
    let mut j = 3;
    for c in rest[3..].chars() {
        if !is_space(c) {
            break;
        }
        j += c.len_utf8();
    }
    if rest[j..].starts_with('/') {
        j += 1;
    }
    rest[j..].starts_with('>').then_some(j + 1)
}

/// DOMPurify's parse and serialization of escaped text with `<br/>` elements.
fn reserialize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        let rest = &s[i..];
        if rest.starts_with("<br/>") {
            out.push_str("<br>");
            i += 5;
            continue;
        }
        let (text, n) = if rest.starts_with('&') {
            reference(rest).unwrap_or_else(|| ("&".to_owned(), 1))
        } else {
            let c = rest.chars().next().expect("in range");
            (c.to_string(), c.len_utf8())
        };
        for c in text.chars() {
            match c {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '\u{a0}' => out.push_str("&nbsp;"),
                // The HTML parser drops NUL from text and reads CR as a line feed.
                '\0' => {}
                '\r' => out.push('\n'),
                c => out.push(c),
            }
        }
        i += n;
    }
    out
}

/// The character reference at the start of `s` (which starts with `&`) as an HTML parser
/// reads it in text: the characters it stands for and its length in bytes. Numeric ones with
/// or without `;`, the common named ones (`amp`, `lt`, `gt`, `quot`, `apos`, `nbsp`, `equals`)
/// with it, and the legacy ones (`amp`, `lt`, `gt`, `quot`, `nbsp`) without it.
pub fn char_reference(s: &str) -> Option<(String, usize)> {
    reference(s)
}

/// [`char_reference`]: numeric ones with or without `;`, the named ones in `NAMED` with it,
/// and the legacy ones in `LEGACY` (a subset of HTML's) without it.
fn reference(s: &str) -> Option<(String, usize)> {
    const NAMED: &[(&str, &str)] = &[
        ("amp", "&"),
        ("lt", "<"),
        ("gt", ">"),
        ("quot", "\""),
        ("apos", "'"),
        ("nbsp", "\u{a0}"),
        ("equals", "="),
    ];
    const LEGACY: &[(&str, &str)] = &[
        ("nbsp", "\u{a0}"),
        ("quot", "\""),
        ("QUOT", "\""),
        ("amp", "&"),
        ("AMP", "&"),
        ("lt", "<"),
        ("LT", "<"),
        ("gt", ">"),
        ("GT", ">"),
    ];
    let b = s.as_bytes();
    if b.get(1) != Some(&b'#') {
        // Names are alphanumeric, so the scan stops early and stays linear.
        let len = b[1..]
            .iter()
            .take_while(|c| c.is_ascii_alphanumeric())
            .count();
        let name = &s[1..=len];
        if b.get(1 + len) == Some(&b';')
            && let Some((_, text)) = NAMED.iter().find(|(n, _)| *n == name)
        {
            return Some(((*text).to_owned(), len + 2));
        }
        // Legacy names also work without `;`, as a prefix of a longer run.
        let (n, text) = LEGACY.iter().find(|(n, _)| name.starts_with(n))?;
        let semi = n.len() == len && b.get(1 + len) == Some(&b';');
        return Some(((*text).to_owned(), n.len() + 1 + usize::from(semi)));
    }
    let hex = matches!(b.get(2), Some(b'x' | b'X'));
    let start = if hex { 3 } else { 2 };
    let len = b[start..]
        .iter()
        .take_while(|c| {
            if hex {
                c.is_ascii_hexdigit()
            } else {
                c.is_ascii_digit()
            }
        })
        .count();
    if len == 0 {
        return None;
    }
    let digits = &s[start..start + len];
    let code = u32::from_str_radix(digits.trim_start_matches('0'), if hex { 16 } else { 10 })
        .ok()
        .or(digits.bytes().all(|b| b == b'0').then_some(0))
        .unwrap_or(u32::MAX);
    let end = start + len + usize::from(b.get(start + len) == Some(&b';'));
    let ch = windows_1252(code)
        .or_else(|| char::from_u32(code).filter(|_| code > 0))
        .unwrap_or('\u{fffd}');
    Some((ch.to_string(), end))
}

/// The HTML parser reads numeric references to C1 controls as Windows-1252.
fn windows_1252(code: u32) -> Option<char> {
    const TABLE: [char; 32] = [
        '\u{20ac}', '\u{81}', '\u{201a}', '\u{192}', '\u{201e}', '\u{2026}', '\u{2020}',
        '\u{2021}', '\u{2c6}', '\u{2030}', '\u{160}', '\u{2039}', '\u{152}', '\u{8d}', '\u{17d}',
        '\u{8f}', '\u{90}', '\u{2018}', '\u{2019}', '\u{201c}', '\u{201d}', '\u{2022}', '\u{2013}',
        '\u{2014}', '\u{2dc}', '\u{2122}', '\u{161}', '\u{203a}', '\u{153}', '\u{9d}', '\u{17e}',
        '\u{178}',
    ];
    (0x80..0xa0)
        .contains(&code)
        .then(|| TABLE[(code - 0x80) as usize])
}

/// commonDb's `setAccDescription`: `\n` followed by white space becomes `\n`.
pub fn drop_continuation_indents(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\n' && chars.peek().is_some_and(|&n| is_space(n)) {
            while chars.peek().is_some_and(|&n| is_space(n)) {
                chars.next();
            }
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preprocess::preprocess;

    fn cleaned(src: &str) -> String {
        clean(src, &preprocess(src)).text
    }

    #[test]
    fn comment_lines_take_the_blank_lines_before_them() {
        assert_eq!(cleaned("a\n \n%%x\nb"), "a\nb");
        assert_eq!(cleaned("a\n\n\nb %%x\n"), "a\n\n\nb %%x\n");
        assert_eq!(cleaned("a\n\n\n%%x"), "a\n");
        // Found with the info diagram's limits test: blank lines were quadratic.
        let blank = format!("info{}", " \n".repeat(200_000));
        let start = std::time::Instant::now();
        assert_eq!(cleaned(&blank).len(), blank.len());
        assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
    }

    #[test]
    fn encodes_entities_as_v12_does() {
        let enc = |src: &str| {
            let mut c = Cleaned::default();
            for (i, ch) in src.char_indices() {
                c.push(ch, i);
            }
            c.origin.push(src.len());
            let e = encode_entities(&c);
            assert_eq!(e.origin.len(), e.text.len() + 1);
            e.text
        };
        assert_eq!(enc("classDef a fill:#f96; \nx"), "classDef a fill:#f96 \nx");
        assert_eq!(
            enc("classDef a fill:#f96;color:red;"),
            "classDef a fill:\u{fb02}°f96¶ßcolor:red"
        );
        assert_eq!(enc("classDef a color:red;"), "classDef a color:red;");
        assert_eq!(
            enc("classDef a fill: #f96;"),
            "classDef a fill: \u{fb02}°f96¶ß"
        );
        assert_eq!(
            enc("a #amp; #35; #+1; # ;"),
            "a \u{fb02}°amp¶ß \u{fb02}°°35¶ß #+1; # ;"
        );
        assert_eq!(enc("style:#a;\nstyle:x;"), "style:#a\nstyle:x;");
        assert_eq!(
            decode_entities("\u{fb02}°°35¶ß \u{fb02}°amp¶ß"),
            "&#35; &amp;"
        );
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

    #[test]
    fn sanitizes_as_v12() {
        assert_eq!(sanitize_text(""), "");
        assert_eq!(sanitize_text("a<b>c=d"), "a&lt;b&gt;c&equals;d");
        assert_eq!(sanitize_text("a &amp; b"), "a &amp; b");
        assert_eq!(sanitize_text("m<br/>n"), "m<br>n");
        assert_eq!(sanitize_text("a<BR >b#br#c"), "a<br>b<br>c");
        assert_eq!(sanitize_text("c<br>&lt;d &x"), "c<br>&lt;d &amp;x");
        assert_eq!(sanitize_text("x=<br>&#65;&equals;"), "x=<br>A=");
        // The placeholder pass: `#br<br>` becomes `#br#br#`, whose first `#br#` breaks.
        assert_eq!(sanitize_text("#br<br>x"), "<br>br#x");
        // References without `;`, legacy names, C1 controls and invalid code points.
        assert_eq!(sanitize_text("a<br>&#65 b &#x41x"), "a<br>A b Ax");
        assert_eq!(
            sanitize_text("c<br>&lt x &ampy; &LT;"),
            "c<br>&lt; x &amp;y; &lt;"
        );
        assert_eq!(
            sanitize_text("&#150<br>&#0 &#x110000"),
            "\u{2013}<br>\u{fffd} \u{fffd}"
        );
        assert_eq!(
            sanitize_text("q<br>&amp &quot;&nbspz"),
            "q<br>&amp; \"&nbsp;z"
        );
    }

    #[test]
    fn many_ampersands_stay_linear() {
        let text = format!("<br>{}", "&".repeat(200_000));
        assert_eq!(sanitize_text(&text).len(), 4 + 5 * 200_000);
    }
}
