// Ported from @mermaid-js/core 13.0.0-beta.6, `src/text/link-label.ts`: the inline `<a>` and
// Markdown `[text](url)` links a label reads. Image labels (`imageLabels`, off by default) are
// not ported.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Inline links of a label: `<a href>…</a>` and `[text](url "title")`, read by linear scanners
//! and checked with [`check_url`] and [`check_link_target`]. A link's text is laid out as
//! text carrying the [`Link`]; the render draws the link.

use std::collections::HashMap;
use std::rc::Rc;

use super::label::{decode_entities, decode_xml_entities};
use crate::Diagnostic;
use crate::Range;
use crate::preprocess::{is_space, js_trim};
use crate::svg::{SecurityLevel, check_link_target, check_url};

/// The most parentheses a bare destination may nest (upstream's `MAX_PARENS`).
const MAX_PARENS: i32 = 32;

/// `ASCII_DROPPED`, the text output warning's code.
const ASCII_DROPPED: &str = "ASCII_DROPPED";

/// A resolved link: where it goes and how it opens (upstream's `LabelLink`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// The URL, checked and with its control characters and entity codes removed.
    pub href: String,
    /// `_self`, `_blank`, `_parent` or `_top`.
    pub target: String,
    /// The title, when it is not empty.
    pub title: Option<String>,
}

/// A label's link state while it is laid out (upstream's `linkContext`): whether an `<a>` is
/// open and its link. The warnings the links give are kept here until the layout gives them to
/// the render, once each.
#[derive(Debug)]
pub(super) struct LinkCtx {
    /// The render's security level (`strict` unless the render sets another).
    level: SecurityLevel,
    /// The integrator's link schemes, when set.
    schemes: Option<Vec<String>>,
    /// Text output: links are dropped with `ASCII_DROPPED`.
    ascii: bool,
    /// Whether an `<a>` is open, its text not yet closed.
    pub(super) open: bool,
    /// The open `<a>`'s link, when it resolved.
    pub(super) link: Option<Rc<Link>>,
    /// Warnings given, in order.
    pub(super) warnings: Vec<Diagnostic>,
    /// Whether a link resolved.
    pub(super) used: bool,
}

impl LinkCtx {
    /// The link state of one label, in SVG output or, with `ascii`, text output.
    pub(super) fn new(ascii: bool, level: SecurityLevel, schemes: Option<Vec<String>>) -> Self {
        LinkCtx {
            level,
            schemes,
            ascii,
            open: false,
            link: None,
            warnings: Vec::new(),
            used: false,
        }
    }
}

/// What a line's scanners remember (upstream's `marks`): the last `>` and `)`, and the Markdown
/// links by the index of their `[`. Each is read once per line.
#[derive(Debug, Default)]
pub(super) struct Marks {
    last_gt: Option<Option<usize>>,
    last_paren: Option<Option<usize>>,
    links: Option<HashMap<usize, Found>>,
}

impl Marks {
    fn last_gt(&mut self, s: &str) -> Option<usize> {
        *self.last_gt.get_or_insert_with(|| s.rfind('>'))
    }

    fn last_paren(&mut self, s: &str) -> Option<usize> {
        *self.last_paren.get_or_insert_with(|| s.rfind(')'))
    }
}

/// A Markdown link found at its `[`: its label as written, its destination and title, and the
/// index after its `)`.
#[derive(Debug, Clone)]
pub(super) struct Found {
    pub label: String,
    pub dest: String,
    pub title: Option<String>,
    pub end: usize,
}

/// The Markdown escapes: ASCII punctuation, which a `\` escapes.
pub(super) fn is_escapable(c: char) -> bool {
    c.is_ascii_punctuation()
}

/// The character a `\` escapes at `i` of `s`, when there is one.
fn escaped_at(s: &str, i: usize) -> Option<char> {
    let b = s.as_bytes();
    if b.get(i) != Some(&b'\\') {
        return None;
    }
    let next = *b.get(i + 1)?;
    (next.is_ascii_punctuation()).then_some(char::from(next))
}

/// The index after the characters from `i` that satisfy `pred`.
fn scan_while(s: &str, mut i: usize, pred: impl Fn(char) -> bool) -> usize {
    for c in s[i..].chars() {
        if !pred(c) {
            break;
        }
        i += c.len_utf8();
    }
    i
}

/// The index after the white space (JavaScript's `\s`) from `i`.
fn skip_ws(s: &str, i: usize) -> usize {
    scan_while(s, i, is_space)
}

/// The index after the blanks and tabs from `i`.
fn skip_spaces(s: &str, i: usize) -> usize {
    let b = s.as_bytes();
    let mut i = i;
    while matches!(b.get(i), Some(b' ' | b'\t')) {
        i += 1;
    }
    i
}

/// `"`…`"`-style text from `from` (its delimiter) to `end`: the text with escapes read, and the
/// index after `end`. A line end, or `forbid`, ends the text unread.
fn scan_delimited(s: &str, from: usize, end: u8, forbid: Option<u8>) -> Option<(String, usize)> {
    let b = s.as_bytes();
    let mut out = String::new();
    let mut i = from + 1;
    while i < b.len() {
        let ch = b[i];
        if ch == end {
            return Some((out, i + 1));
        }
        if Some(ch) == forbid || ch == b'\n' || ch == b'\r' {
            return None;
        }
        if let Some(e) = escaped_at(s, i) {
            out.push(e);
            i += 2;
        } else {
            let c = s[i..].chars().next()?;
            out.push(c);
            i += c.len_utf8();
        }
    }
    None
}

/// A bare destination from `from`: up to white space or the `)` that is not nested, with
/// escapes read and its parentheses balanced.
fn scan_bare_dest(s: &str, from: usize) -> Option<(String, usize)> {
    let mut dest = String::new();
    let mut depth = 0;
    let mut i = from;
    while i < s.len() {
        let c = s[i..].chars().next()?;
        if is_space(c) || (c == ')' && depth == 0) {
            break;
        }
        if let Some(e) = escaped_at(s, i) {
            dest.push(e);
            i += 2;
            continue;
        }
        depth += i32::from(c == '(') - i32::from(c == ')');
        if depth > MAX_PARENS {
            return None;
        }
        dest.push(c);
        i += c.len_utf8();
    }
    (depth == 0).then_some((dest, i))
}

/// The destination, optional title and `)` of a Markdown link after its `](`: (destination,
/// title, index after the `)`).
fn md_link_tail(s: &str, from: usize) -> Option<(String, Option<String>, usize)> {
    let start = skip_spaces(s, from);
    let dest = if s.as_bytes().get(start) == Some(&b'<') {
        scan_delimited(s, start, b'>', Some(b'<'))
    } else {
        scan_bare_dest(s, start)
    }?;
    if js_trim(&dest.0).is_empty() {
        return None;
    }
    let p = skip_spaces(s, dest.1);
    let q = s.as_bytes().get(p).copied();
    let mut title = None;
    let mut end = p;
    if p > dest.1 && matches!(q, Some(b'"' | b'\'')) {
        let t = scan_delimited(s, p, q?, None)?;
        title = Some(decode_entities(&t.0));
        end = skip_spaces(s, t.1);
    }
    (s.as_bytes().get(end) == Some(&b')')).then(|| (decode_xml_entities(&dest.0), title, end + 1))
}

/// The index after the `>` of the tag at `at`, when it ends before a `<`, `stop` or the end of
/// the line; `body_start` is where its attributes start.
fn tag_end(
    s: &str,
    at: usize,
    body_start: usize,
    marks: &mut Marks,
    stop: Option<u8>,
) -> Option<usize> {
    let last = marks.last_gt(s)?;
    if at >= last {
        return None;
    }
    let b = s.as_bytes();
    let mut quote = None;
    for (i, &ch) in b.iter().enumerate().skip(body_start) {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
        } else if ch == b'"' || ch == b'\'' {
            quote = Some(ch);
        } else if ch == b'>' {
            return Some(i + 1);
        } else if ch == b'<' || Some(ch) == stop {
            return None;
        }
    }
    None
}

/// Where the tag at `i` (a `<` with an HTML name) ends for [`bracket_map`], or `i` when it does
/// not end one.
fn html_tag_end(s: &str, i: usize, marks: &mut Marks) -> usize {
    // `<[a-zA-Z][\w:-]*(?=[\s/>])`
    let b = s.as_bytes();
    if !b.get(i + 1).is_some_and(u8::is_ascii_alphabetic) {
        return i;
    }
    let name_end = scan_while(s, i + 2, |c| {
        c.is_ascii_alphanumeric() || matches!(c, '_' | ':' | '-')
    });
    if !s[name_end..]
        .chars()
        .next()
        .is_some_and(|c| is_space(c) || c == '/' || c == '>')
    {
        return i;
    }
    match tag_end(s, i, name_end, marks, Some(b']')) {
        Some(end) => end - 1,
        None => i,
    }
}

/// Where the bracket scan of [`bracket_map`] goes on from `ch` at `i`: past an escape, a code
/// span or an HTML tag, else `i`.
fn skip_in_bracket(s: &str, i: usize, ch: u8, marks: &mut Marks) -> usize {
    match ch {
        b'\\' => i + 1,
        b'`' => match s[i + 1..].find('`').map(|e| e + i + 1) {
            Some(end) if end > i + 1 => end,
            _ => i,
        },
        b'<' => html_tag_end(s, i, marks),
        _ => i,
    }
}

/// Every Markdown link on the line, by the index of its `[` (upstream's `bracketMap`).
fn bracket_map(s: &str, marks: &mut Marks) -> HashMap<usize, Found> {
    let mut stack: Vec<usize> = Vec::new();
    let mut links = HashMap::new();
    let last_paren = marks.last_paren(s);
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let ch = b[i];
        if ch == b'[' {
            stack.push(i);
        } else if ch == b']' && !stack.is_empty() {
            let open = stack.pop().unwrap_or(0);
            let tail = if last_paren.is_some_and(|p| i < p) && b.get(i + 1) == Some(&b'(') {
                md_link_tail(s, i + 2)
            } else {
                None
            };
            if let Some((dest, title, end)) = tail {
                links.insert(
                    open,
                    Found {
                        label: s[open + 1..i].to_owned(),
                        dest,
                        title,
                        end,
                    },
                );
                i = end - 1;
            }
        } else {
            i = skip_in_bracket(s, i, ch, marks);
        }
        i += 1;
    }
    links
}

/// The Markdown link that starts with its `[` at `at`, or `None` (upstream's `mdLinkAt`).
pub(super) fn md_link_at(s: &str, at: usize, marks: &mut Marks) -> Option<Found> {
    let last = marks.last_paren(s)?;
    if at >= last {
        return None;
    }
    if marks.links.is_none() {
        let map = bracket_map(s, marks);
        marks.links = Some(map);
    }
    marks.links.as_ref().and_then(|m| m.get(&at)).cloned()
}

/// Checks a link's URL and target, giving `ctx` the warnings (upstream's `resolveLink`). In text
/// output a link is dropped with a warning.
fn resolve_link(
    href: Option<&str>,
    target: Option<&str>,
    title: Option<&str>,
    ctx: &mut LinkCtx,
) -> Option<Rc<Link>> {
    let raw = js_trim(href?);
    if raw.is_empty() {
        return None;
    }
    if ctx.ascii {
        ctx.warnings.push(Diagnostic::warning(
            ASCII_DROPPED,
            "Text output has no links (<a>): shown as plain text.",
            Range::default(),
        ));
        return None;
    }
    let safe = check_url(raw, ctx.level, ctx.schemes.as_deref(), &mut ctx.warnings)?;
    let target = check_link_target(target.map(js_trim), &mut ctx.warnings)
        .unwrap_or_else(|| "_blank".to_owned());
    ctx.used = true;
    Some(Rc::new(Link {
        href: safe,
        target,
        title: title.filter(|t| !t.is_empty()).map(str::to_owned),
    }))
}

/// A Markdown link at `i`, a `[`, for the label's text: its label as written, the link it
/// resolves to (`None` when it does not), and the index after it. Nothing is read in an open
/// `<a>` or without link state (upstream's `readMdLink`).
pub(super) fn read_md_link(
    s: &str,
    i: usize,
    marks: &mut Marks,
    ctx: Option<&mut LinkCtx>,
) -> Option<(String, Option<Rc<Link>>, usize)> {
    let ctx = ctx?;
    if ctx.open {
        return None;
    }
    let found = md_link_at(s, i, marks)?;
    if found.label.is_empty() {
        return None;
    }
    let link = resolve_link(Some(&found.dest), None, found.title.as_deref(), ctx);
    Some((found.label, link, found.end))
}

/// The `<a …>` tag at `i`: the index after it and its attributes (lower-case names, first
/// occurrence wins), or `None` (the opening of `scanAnchorAt`).
pub(super) fn anchor_open(
    s: &str,
    i: usize,
    marks: &mut Marks,
) -> Option<(usize, HashMap<String, String>)> {
    // `<a(?=[\s>])`
    let rest = s.get(i..)?;
    if !rest.get(..2).is_some_and(|t| t.eq_ignore_ascii_case("<a")) {
        return None;
    }
    if !rest[2..]
        .chars()
        .next()
        .is_some_and(|c| is_space(c) || c == '>')
    {
        return None;
    }
    let next = tag_end(s, i, i + 2, marks, None)?;
    Some((next, parse_tag_attrs(&s[i + 2..next - 1])))
}

/// The `</a>` at `i`: the index after it, or `None`.
pub(super) fn anchor_close(s: &str, i: usize) -> Option<usize> {
    // `<\/a\s*>`, case-insensitive
    let rest = s.get(i..)?;
    let after = rest.strip_prefix("</")?;
    let after = after
        .get(..1)
        .filter(|t| t.eq_ignore_ascii_case("a"))
        .map(|_| &after[1..])?;
    let tail = after.trim_start_matches(is_space);
    tail.starts_with('>')
        .then(|| i + (rest.len() - tail.len()) + 1)
}

/// Resolves an `<a>` tag's attributes into its link state (the open tag of `scanAnchorAt`):
/// `ctx.open` is set and `ctx.link` is the link, if it resolves.
pub(super) fn open_anchor(attrs: &HashMap<String, String>, ctx: &mut LinkCtx) {
    let href = attrs.get("href").map(|h| decode_xml_entities(h));
    let title = attrs.get("title").map(|t| decode_entities(t));
    ctx.open = true;
    ctx.link = resolve_link(
        href.as_deref(),
        attrs.get("target").map(String::as_str),
        title.as_deref(),
        ctx,
    );
}

/// The attributes of an HTML tag's body (`parseTagAttrs`): names are lower-cased, and the first
/// occurrence of a name wins. A name with no value is not in the map.
pub(super) fn parse_tag_attrs(body: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut i = 0;
    while i < body.len() {
        let c = body[i..].chars().next().unwrap_or(' ');
        if !(c.is_ascii_alphabetic() || c == '_' || c == ':') {
            i += c.len_utf8();
            continue;
        }
        let start = i;
        i = scan_while(body, i + 1, |c| {
            c.is_ascii_alphanumeric() || matches!(c, '_' | ':' | '.' | '-')
        });
        let name = body[start..i].to_ascii_lowercase();
        let mut j = skip_ws(body, i);
        if body[j..].starts_with('=') {
            j = skip_ws(body, j + 1);
            let value = match body[j..].chars().next() {
                Some(q @ ('"' | '\'')) => body[j + 1..]
                    .find(q)
                    .map(|e| (&body[j + 1..j + 1 + e], j + 2 + e)),
                _ => {
                    let end = scan_while(body, j, |c| {
                        !(is_space(c) || matches!(c, '"' | '\'' | '<' | '>' | '`'))
                    });
                    (end > j).then(|| (&body[j..end], end))
                }
            };
            if let Some((v, next)) = value {
                out.entry(name).or_insert_with(|| v.to_owned());
                i = next;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_markdown_links() {
        let s = "see [a *b*](https://x.y/z \"t\") and [c](d)";
        let mut m = Marks::default();
        let f = md_link_at(s, 4, &mut m).expect("link");
        assert_eq!(f.label, "a *b*");
        assert_eq!(f.dest, "https://x.y/z");
        assert_eq!(f.title.as_deref(), Some("t"));
        assert!(md_link_at(s, 0, &mut m).is_none());
        assert_eq!(md_link_at(s, 35, &mut m).expect("link").dest, "d");
    }

    #[test]
    fn reads_anchors_and_attributes() {
        let a = parse_tag_attrs(" HREF = 'x&amp;y' target=_blank title");
        assert_eq!(a.get("href").map(String::as_str), Some("x&amp;y"));
        assert_eq!(a.get("target").map(String::as_str), Some("_blank"));
        assert!(!a.contains_key("title"));
        let s = "<a href=\"https://a\">t</a>";
        let mut m = Marks::default();
        let (end, attrs) = anchor_open(s, 0, &mut m).expect("open");
        assert_eq!(&s[end..end + 1], "t");
        assert_eq!(attrs.get("href").map(String::as_str), Some("https://a"));
        assert_eq!(anchor_close(s, 21), Some(s.len()));
        assert_eq!(anchor_close(s, 0), None);
    }
}
