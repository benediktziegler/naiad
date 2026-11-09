// Ported from mermaid 12.3.0's label pipeline (`src/rendering-util/createText.ts`:
// `replaceIconSubstring`, `addHtmlSpan`; `src/diagrams/common/common.ts`: `sanitizeText`), from
// DOMPurify 3 (`src/purify.ts`: `_sanitizeElements`, `_isUnsafeNode`, `_checkValidNamespace`,
// `_sanitizeDisallowedNode`), which mermaid sanitizes with, and from the WHATWG HTML
// standard's tokenizer, tree construction (the "in body" rules, the adoption agency, the
// reconstruction of active formatting elements) and fragment serialization, as jsdom runs
// them.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// DOMPurify: (c) Cure53 and other contributors. Apache License 2.0 (see THIRD_PARTY_NOTICES).

//! The HTML of a Mermaid 12 label: DOMPurify's cleaning ([`purify`]), the icons Mermaid puts
//! in ([`replace_icons`]), and the label a browser shows for the HTML ([`to_label`]), in
//! naiad's label syntax (`<b>`, `<i>`, `<br>`).
//!
//! The HTML is read as a browser reads it, for what labels can hold: the tokenizer (raw text
//! and RCDATA elements, comments, all of HTML's character references), the head of a
//! document, and the "in body" insertion mode with implied end tags, the adoption agency and
//! the reconstruction of formatting elements. Tables, `<select>` and foreign content beyond
//! DOMPurify's namespace checks are read as ordinary elements, attributes are dropped, and
//! elements nest at most [`MAX_DEPTH`] deep (deeper start tags are ignored). Checked against
//! jsdom and DOMPurify on `conformance/experimental/marked/labels.json`.

use crate::html_tables::{
    ALL_MATHML, ALL_SVG, FORBID_CONTENTS, HTML_ALLOWED, MATHML_ALLOWED, REFERENCES, SVG_ALLOWED,
};

/// The deepest elements nest; start tags past it are ignored (naiad's limit).
pub const MAX_DEPTH: usize = 256;

/// The most active formatting elements kept (naiad's limit; Noah's Ark keeps three of a kind).
const MAX_ACTIVE: usize = 64;

fn has(list: &[&str], name: &str) -> bool {
    list.binary_search(&name).is_ok()
}

fn is_html_space(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\u{c}' | ' ')
}

/// A namespace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ns {
    Html,
    Svg,
    MathMl,
}

/// A node of the tree: a text, or an element with its children.
#[derive(Debug, Clone)]
struct Node {
    /// The element's lowercase name; empty for text and the root.
    name: String,
    ns: Ns,
    /// The element's attributes, as Noah's Ark compares them.
    attrs: String,
    text: String,
    is_text: bool,
    /// A comment (DOMPurify's checks see them before it removes them).
    is_comment: bool,
    kids: Vec<usize>,
    parent: usize,
    open: bool,
}

/// A token.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Text(String),
    Start {
        name: String,
        attrs: String,
        self_closing: bool,
    },
    End(String),
    Comment,
    Eof,
}

/// How the tokenizer reads text.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Mode {
    Data,
    /// Text with character references up to the element's end tag (`title`, `textarea`).
    Rcdata(String),
    /// Text up to the element's end tag (`style`, `script`, `xmp`, …).
    Rawtext(String),
    /// Text to the end.
    Plaintext,
}

/// The character reference at the start of `s` (which starts with `&`), as the tokenizer
/// reads it in text: its characters and length.
fn reference(s: &str) -> Option<(String, usize)> {
    let b = s.as_bytes();
    if b.get(1) == Some(&b'#') {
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
        let digits = s[start..start + len].trim_start_matches('0');
        let code = if digits.len() > 8 {
            u32::MAX
        } else {
            u32::from_str_radix(digits, if hex { 16 } else { 10 }).unwrap_or(0)
        };
        let end = start + len + usize::from(b.get(start + len) == Some(&b';'));
        let c = match code {
            0 => '\u{fffd}',
            0x80..=0x9f => windows_1252(code),
            _ => char::from_u32(code).unwrap_or('\u{fffd}'),
        };
        return Some((c.to_string(), end));
    }
    let run = b[1..]
        .iter()
        .take(40)
        .take_while(|c| c.is_ascii_alphanumeric())
        .count();
    for len in (1..=run).rev() {
        let name = &s[1..=len];
        if b.get(1 + len) == Some(&b';')
            && let Ok(k) = REFERENCES.binary_search_by(|(n, _)| n.cmp(&&s[1..len + 2]))
        {
            return Some((REFERENCES[k].1.to_owned(), len + 2));
        }
        if let Ok(k) = REFERENCES.binary_search_by(|(n, _)| n.cmp(&name)) {
            return Some((REFERENCES[k].1.to_owned(), len + 1));
        }
    }
    None
}

/// The HTML parser reads numeric references to C1 controls as Windows-1252.
fn windows_1252(code: u32) -> char {
    const TABLE: [char; 32] = [
        '\u{20ac}', '\u{81}', '\u{201a}', '\u{192}', '\u{201e}', '\u{2026}', '\u{2020}',
        '\u{2021}', '\u{2c6}', '\u{2030}', '\u{160}', '\u{2039}', '\u{152}', '\u{8d}', '\u{17d}',
        '\u{8f}', '\u{90}', '\u{2018}', '\u{2019}', '\u{201c}', '\u{201d}', '\u{2022}', '\u{2013}',
        '\u{2014}', '\u{2dc}', '\u{2122}', '\u{161}', '\u{203a}', '\u{153}', '\u{9d}', '\u{17e}',
        '\u{178}',
    ];
    TABLE[(code - 0x80) as usize]
}

/// The HTML tokenizer, over text whose line breaks are already `\n`.
struct Tokenizer<'a> {
    s: &'a str,
    at: usize,
    mode: Mode,
}

impl<'a> Tokenizer<'a> {
    fn new(s: &'a str) -> Self {
        Self {
            s,
            at: 0,
            mode: Mode::Data,
        }
    }

    /// Reads a tag from `self.at` (at `<` or `</`, the name starting at `name_at`) to its `>`:
    /// its lowercase name, its attributes and whether it closes itself. `None` (with the input
    /// used up) when the input ends inside it.
    fn tag(&mut self, name_at: usize) -> Option<(String, String, bool)> {
        let s = self.s;
        let b = s.as_bytes();
        let mut i = name_at;
        while i < b.len() && !matches!(b[i], b'\t' | b'\n' | 0x0c | b' ' | b'/' | b'>') {
            i += 1;
        }
        let name: String = s[name_at..i]
            .chars()
            .map(|c| {
                if c == '\0' {
                    '\u{fffd}'
                } else {
                    c.to_ascii_lowercase()
                }
            })
            .collect();
        let mut attrs: Vec<(String, String)> = Vec::new();
        let mut self_closing = false;
        loop {
            while i < b.len() && matches!(b[i], b'\t' | b'\n' | 0x0c | b' ') {
                i += 1;
            }
            match b.get(i) {
                None => {
                    self.at = b.len();
                    return None;
                }
                Some(b'>') => {
                    self.at = i + 1;
                    break;
                }
                Some(b'/') => {
                    i += 1;
                    self_closing = b.get(i) == Some(&b'>');
                    continue;
                }
                _ => {}
            }
            self_closing = false;
            // An attribute: its name (a first `=` belongs to it), then maybe `=` and a value.
            let start = i;
            i += 1;
            while i < b.len() && !matches!(b[i], b'\t' | b'\n' | 0x0c | b' ' | b'/' | b'>' | b'=') {
                i += 1;
            }
            let attr = s[start..i].to_ascii_lowercase();
            while i < b.len() && matches!(b[i], b'\t' | b'\n' | 0x0c | b' ') {
                i += 1;
            }
            let mut value = String::new();
            if b.get(i) == Some(&b'=') {
                i += 1;
                while i < b.len() && matches!(b[i], b'\t' | b'\n' | 0x0c | b' ') {
                    i += 1;
                }
                match b.get(i) {
                    Some(&q @ (b'"' | b'\'')) => {
                        let end = s[i + 1..].find(q as char).map(|e| i + 1 + e);
                        let Some(end) = end else {
                            self.at = b.len();
                            return None;
                        };
                        value = s[i + 1..end].to_owned();
                        i = end + 1;
                    }
                    _ => {
                        let start = i;
                        while i < b.len() && !matches!(b[i], b'\t' | b'\n' | 0x0c | b' ' | b'>') {
                            i += 1;
                        }
                        value = s[start..i].to_owned();
                    }
                }
            }
            if !attrs.iter().any(|(n, _)| *n == attr) {
                attrs.push((attr, value));
            }
        }
        attrs.sort();
        let attrs = attrs.iter().map(|(n, v)| format!("{n}={v}\u{0}")).collect();
        Some((name, attrs, self_closing))
    }

    /// Reads text up to the next `<` (or the end), decoding references when `refs`.
    fn text(&mut self, refs: bool, nul: Option<char>) -> String {
        let rest = &self.s[self.at..];
        let end = rest.find('<').unwrap_or(rest.len());
        let raw = &rest[..end];
        self.at += end;
        let mut out = String::with_capacity(raw.len());
        let mut i = 0;
        while i < raw.len() {
            let r = &raw[i..];
            if refs
                && r.starts_with('&')
                && let Some((t, n)) = reference(r)
            {
                out.push_str(&t);
                i += n;
                continue;
            }
            let c = r.chars().next().expect("in range");
            match (c, nul) {
                ('\0', Some(n)) => out.push(n),
                ('\0', None) => {}
                (c, _) => out.push(c),
            }
            i += c.len_utf8();
        }
        out
    }

    /// The end tag of the raw text element `name` at `self.at`, if there is one.
    fn raw_end(&self, name: &str) -> bool {
        let b = self.s.as_bytes();
        let i = self.at;
        b.get(i + 1) == Some(&b'/')
            && b.len() >= i + 2 + name.len()
            && b[i + 2..i + 2 + name.len()].eq_ignore_ascii_case(name.as_bytes())
            && matches!(
                b.get(i + 2 + name.len()),
                Some(b'\t' | b'\n' | 0x0c | b' ' | b'/' | b'>')
            )
    }

    /// Where a script's text ends: its `</script>`, outside the escaped `<!--<script>…`
    /// sections the script data states skip, or the end of the input.
    fn script_end(&self) -> usize {
        let b = self.s.as_bytes();
        let tag_at = |i: usize, close: bool| {
            let n = i + 1 + usize::from(close);
            (!close || b.get(i + 1) == Some(&b'/'))
                && b.len() >= n + 6
                && b[n..n + 6].eq_ignore_ascii_case(b"script")
                && matches!(
                    b.get(n + 6),
                    Some(b'\t' | b'\n' | 0x0c | b' ' | b'/' | b'>')
                )
        };
        // 0: script data, 1: escaped, 2: double escaped.
        let mut state = 0;
        let mut i = self.at;
        while i < b.len() {
            if b[i] == b'<' {
                if state != 2 && tag_at(i, true) {
                    return i;
                }
                if state == 2 && tag_at(i, true) {
                    state = 1;
                    i += 8;
                    continue;
                }
                if state == 0 && b[i..].starts_with(b"<!--") && b.get(i + 4) != Some(&b'>') {
                    state = 1;
                    i += 4;
                    continue;
                }
                if state == 1 && tag_at(i, false) {
                    state = 2;
                    i += 7;
                    continue;
                }
            } else if state != 0 && b[i..].starts_with(b"-->") {
                state = 0;
                i += 3;
                continue;
            }
            i += 1;
        }
        b.len()
    }

    fn next(&mut self) -> Token {
        let s = self.s;
        let b = s.as_bytes();
        loop {
            if self.at >= b.len() {
                return Token::Eof;
            }
            match self.mode.clone() {
                Mode::Plaintext => {
                    let t: String = s[self.at..].replace('\0', "\u{fffd}");
                    self.at = b.len();
                    return Token::Text(t);
                }
                Mode::Rawtext(name) if name == "script" => {
                    let end = self.script_end();
                    if end > self.at {
                        let t = s[self.at..end].replace('\0', "\u{fffd}");
                        self.at = end;
                        return Token::Text(t);
                    }
                    if end >= b.len() {
                        return Token::Eof;
                    }
                    self.mode = Mode::Data;
                    let at = self.at + 2;
                    return match self.tag(at) {
                        Some((n, _, _)) => Token::End(n),
                        None => Token::Eof,
                    };
                }
                Mode::Rcdata(name) | Mode::Rawtext(name) => {
                    let refs = matches!(self.mode, Mode::Rcdata(_));
                    if b[self.at] == b'<' {
                        if self.raw_end(&name) {
                            self.mode = Mode::Data;
                            let at = self.at + 2;
                            return match self.tag(at) {
                                Some((n, _, _)) => Token::End(n),
                                None => Token::Eof,
                            };
                        }
                        self.at += 1;
                        let mut t = String::from("<");
                        t.push_str(&self.text(refs, Some('\u{fffd}')));
                        return Token::Text(t);
                    }
                    return Token::Text(self.text(refs, Some('\u{fffd}')));
                }
                Mode::Data => {}
            }
            if b[self.at] != b'<' {
                return Token::Text(self.text(true, None));
            }
            let rest = &s[self.at..];
            if let Some(body) = rest.strip_prefix("<!--") {
                // `<!-->` and `<!--->` are empty comments; others end at `-->` or `--!>`.
                let end = if body.starts_with('>') {
                    Some(1)
                } else if body.starts_with("->") {
                    Some(2)
                } else {
                    let a = body.find("-->").map(|e| e + 3);
                    let c = body.find("--!>").map(|e| e + 4);
                    match (a, c) {
                        (Some(a), Some(c)) => Some(if a - 3 <= c - 4 { a } else { c }),
                        (a, c) => a.or(c),
                    }
                };
                self.at = end.map_or(b.len(), |e| self.at + 4 + e);
                return Token::Comment;
            }
            let next = b.get(self.at + 1).copied();
            match next {
                Some(b'!' | b'?') => {
                    // A bogus comment, to the next `>`.
                    self.at = rest.find('>').map_or(b.len(), |e| self.at + e + 1);
                    return Token::Comment;
                }
                Some(b'/') => match b.get(self.at + 2) {
                    Some(c) if c.is_ascii_alphabetic() => {
                        let at = self.at + 2;
                        return match self.tag(at) {
                            Some((n, _, _)) => Token::End(n),
                            None => Token::Eof,
                        };
                    }
                    Some(b'>') => {
                        self.at += 3;
                        continue;
                    }
                    None => {
                        self.at = b.len();
                        return Token::Text("</".to_owned());
                    }
                    Some(_) => {
                        self.at = rest.find('>').map_or(b.len(), |e| self.at + e + 1);
                        return Token::Comment;
                    }
                },
                Some(c) if c.is_ascii_alphabetic() => {
                    let at = self.at + 1;
                    return match self.tag(at) {
                        Some((name, attrs, self_closing)) => Token::Start {
                            name,
                            attrs,
                            self_closing,
                        },
                        None => Token::Eof,
                    };
                }
                _ => {
                    self.at += 1;
                    let mut t = String::from("<");
                    t.push_str(&self.text(true, None));
                    return Token::Text(t);
                }
            }
        }
    }
}

const SPECIAL: &[&str] = &[
    "address",
    "applet",
    "area",
    "article",
    "aside",
    "base",
    "basefont",
    "bgsound",
    "blockquote",
    "body",
    "br",
    "button",
    "caption",
    "center",
    "col",
    "colgroup",
    "dd",
    "details",
    "dialog",
    "dir",
    "div",
    "dl",
    "dt",
    "embed",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "frame",
    "frameset",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "header",
    "hgroup",
    "hr",
    "html",
    "iframe",
    "img",
    "input",
    "keygen",
    "li",
    "link",
    "listing",
    "main",
    "marquee",
    "menu",
    "meta",
    "nav",
    "noembed",
    "noframes",
    "noscript",
    "object",
    "ol",
    "p",
    "param",
    "plaintext",
    "pre",
    "script",
    "search",
    "section",
    "select",
    "source",
    "style",
    "summary",
    "table",
    "tbody",
    "td",
    "template",
    "textarea",
    "tfoot",
    "th",
    "thead",
    "title",
    "tr",
    "track",
    "ul",
    "wbr",
    "xmp",
];
const FORMATTING: &[&str] = &[
    "a", "b", "big", "code", "em", "font", "i", "nobr", "s", "small", "strike", "strong", "tt", "u",
];
const SCOPE: &[&str] = &[
    "applet", "caption", "html", "marquee", "object", "table", "td", "template", "th",
];
const CLOSES_P: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "center",
    "details",
    "dialog",
    "dir",
    "div",
    "dl",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "header",
    "hgroup",
    "main",
    "menu",
    "nav",
    "ol",
    "p",
    "search",
    "section",
    "summary",
    "ul",
];
const BLOCK_END: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "button",
    "center",
    "details",
    "dialog",
    "dir",
    "div",
    "dl",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "header",
    "hgroup",
    "listing",
    "main",
    "menu",
    "nav",
    "ol",
    "pre",
    "search",
    "section",
    "summary",
    "ul",
];
const HEADINGS: &[&str] = &["h1", "h2", "h3", "h4", "h5", "h6"];
const IMPLIED: &[&str] = &[
    "dd", "dt", "li", "optgroup", "option", "p", "rb", "rp", "rt", "rtc",
];
const VOID: &[&str] = &[
    "area", "base", "basefont", "bgsound", "br", "col", "embed", "frame", "hr", "img", "input",
    "keygen", "link", "meta", "param", "source", "track", "wbr",
];
const RAW_SERIALIZED: &[&str] = &[
    "iframe",
    "noembed",
    "noframes",
    "plaintext",
    "script",
    "style",
    "xmp",
];
/// HTML tags that end foreign content.
const BREAKOUT: &[&str] = &[
    "b",
    "big",
    "blockquote",
    "body",
    "br",
    "center",
    "code",
    "dd",
    "div",
    "dl",
    "dt",
    "em",
    "embed",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "hr",
    "i",
    "img",
    "li",
    "listing",
    "menu",
    "meta",
    "nobr",
    "ol",
    "p",
    "pre",
    "ruby",
    "s",
    "small",
    "span",
    "strike",
    "strong",
    "sub",
    "sup",
    "table",
    "tt",
    "u",
    "ul",
    "var",
];
const MATHML_TEXT_POINTS: &[&str] = &["mi", "mn", "mo", "ms", "mtext"];

/// A tree being built, and the tree builder's state.
struct Tree {
    nodes: Vec<Node>,
    stack: Vec<usize>,
    active: Vec<usize>,
    skip_newline: bool,
}

impl Tree {
    fn new() -> Self {
        let root = Node {
            name: String::new(),
            ns: Ns::Html,
            attrs: String::new(),
            text: String::new(),
            is_text: false,
            is_comment: false,
            kids: Vec::new(),
            parent: 0,
            open: true,
        };
        Self {
            nodes: vec![root],
            stack: vec![0],
            active: Vec::new(),
            skip_newline: false,
        }
    }

    fn current(&self) -> usize {
        *self.stack.last().expect("the root")
    }

    fn name(&self, n: usize) -> &str {
        &self.nodes[n].name
    }

    fn html(&self, n: usize, names: &[&str]) -> bool {
        n != 0 && self.nodes[n].ns == Ns::Html && has(names, self.name(n))
    }

    fn special(&self, n: usize) -> bool {
        let node = &self.nodes[n];
        match node.ns {
            Ns::Html => has(SPECIAL, &node.name),
            Ns::MathMl => has(MATHML_TEXT_POINTS, &node.name) || node.name == "annotation-xml",
            Ns::Svg => matches!(node.name.as_str(), "foreignobject" | "desc" | "title"),
        }
    }

    fn boundary(&self, n: usize, extra: &[&str]) -> bool {
        n == 0
            || self.html(n, SCOPE)
            || self.html(n, extra)
            || (self.nodes[n].ns != Ns::Html && self.special(n))
    }

    /// Whether an HTML element named one of `names` is in scope (`extra` adding boundaries).
    fn in_scope(&self, names: &[&str], extra: &[&str]) -> bool {
        for &n in self.stack.iter().rev() {
            if self.html(n, names) {
                return true;
            }
            if self.boundary(n, extra) {
                return false;
            }
        }
        false
    }

    fn node_in_scope(&self, target: usize) -> bool {
        for &n in self.stack.iter().rev() {
            if n == target {
                return true;
            }
            if self.boundary(n, &[]) {
                return false;
            }
        }
        false
    }

    fn pop(&mut self) {
        if self.stack.len() > 1 {
            let n = self.stack.pop().expect("open");
            self.nodes[n].open = false;
        }
    }

    /// Pops until an HTML element named one of `names` is popped.
    fn pop_until(&mut self, names: &[&str]) {
        while self.stack.len() > 1 {
            let n = self.current();
            self.pop();
            if self.html(n, names) {
                break;
            }
        }
    }

    fn implied_end_tags(&mut self, except: &str) {
        while self.html(self.current(), IMPLIED) && self.name(self.current()) != except {
            self.pop();
        }
    }

    fn close_p(&mut self) {
        if self.in_scope(&["p"], &["button"]) {
            self.implied_end_tags("p");
            self.pop_until(&["p"]);
        }
    }

    fn append(&mut self, parent: usize, n: usize) {
        let old = self.nodes[n].parent;
        if old != usize::MAX && old != n {
            self.nodes[old].kids.retain(|&k| k != n);
        }
        self.nodes[n].parent = parent;
        self.nodes[parent].kids.push(n);
    }

    fn create(&mut self, name: &str, ns: Ns, attrs: &str) -> usize {
        self.nodes.push(Node {
            name: name.to_owned(),
            ns,
            attrs: attrs.to_owned(),
            text: String::new(),
            is_text: false,
            is_comment: false,
            kids: Vec::new(),
            parent: usize::MAX,
            open: false,
        });
        self.nodes.len() - 1
    }

    /// Inserts an element at the current node; pushes it unless `void`. `None` past
    /// [`MAX_DEPTH`].
    fn insert(&mut self, name: &str, ns: Ns, attrs: &str, void: bool) -> Option<usize> {
        if !void && self.stack.len() > MAX_DEPTH {
            return None;
        }
        let n = self.create(name, ns, attrs);
        let parent = self.current();
        self.append(parent, n);
        if !void {
            self.nodes[n].open = true;
            self.stack.push(n);
        }
        Some(n)
    }

    fn insert_text(&mut self, text: &str) {
        let parent = self.current();
        if let Some(&last) = self.nodes[parent].kids.last()
            && self.nodes[last].is_text
        {
            self.nodes[last].text.push_str(text);
            return;
        }
        let n = self.create("", Ns::Html, "");
        self.nodes[n].is_text = true;
        self.nodes[n].text = text.to_owned();
        self.append(parent, n);
    }

    /// Text in a raw text or RCDATA element (the "text" insertion mode).
    fn raw_text(&mut self, text: &str) {
        let mut t = text;
        if std::mem::take(&mut self.skip_newline) {
            t = t.strip_prefix('\n').unwrap_or(t);
        }
        if !t.is_empty() {
            self.insert_text(t);
        }
    }

    fn reconstruct(&mut self) {
        let Some(&last) = self.active.last() else {
            return;
        };
        if self.nodes[last].open {
            return;
        }
        let mut i = self.active.len() - 1;
        while i > 0 && !self.nodes[self.active[i - 1]].open {
            i -= 1;
        }
        for j in i..self.active.len() {
            let old = self.active[j];
            let (name, attrs) = (self.nodes[old].name.clone(), self.nodes[old].attrs.clone());
            match self.insert(&name, Ns::Html, &attrs, false) {
                Some(n) => self.active[j] = n,
                None => {
                    self.active.truncate(j);
                    return;
                }
            }
        }
    }

    fn push_active(&mut self, n: usize) {
        // Noah's Ark: at most three of the same element with the same attributes.
        let same: Vec<usize> = (0..self.active.len())
            .filter(|&k| {
                let a = &self.nodes[self.active[k]];
                a.name == self.nodes[n].name && a.attrs == self.nodes[n].attrs
            })
            .collect();
        if same.len() >= 3 {
            self.active.remove(same[0]);
        }
        if self.active.len() >= MAX_ACTIVE {
            self.active.remove(0);
        }
        self.active.push(n);
    }

    fn any_other_end(&mut self, name: &str) {
        for i in (1..self.stack.len()).rev() {
            let n = self.stack[i];
            if self.nodes[n].ns == Ns::Html && self.name(n) == name {
                self.implied_end_tags(name);
                while self.stack.len() > i {
                    self.pop();
                }
                return;
            }
            if self.special(n) {
                return;
            }
        }
    }

    /// The adoption agency algorithm, for the end tag (or `a`/`nobr` start tag) `subject`.
    fn adoption(&mut self, subject: &str) {
        let cur = self.current();
        if self.nodes[cur].ns == Ns::Html
            && self.name(cur) == subject
            && !self.active.contains(&cur)
        {
            self.pop();
            return;
        }
        for _ in 0..8 {
            let Some(fi) = self
                .active
                .iter()
                .rposition(|&n| self.nodes[n].name == subject)
            else {
                self.any_other_end(subject);
                return;
            };
            let fe = self.active[fi];
            let Some(si) = self.stack.iter().rposition(|&n| n == fe) else {
                self.active.remove(fi);
                return;
            };
            if !self.node_in_scope(fe) {
                return;
            }
            let Some(fbi) = (si + 1..self.stack.len()).find(|&k| self.special(self.stack[k]))
            else {
                while self.stack.len() > si {
                    self.pop();
                }
                self.active.remove(fi);
                return;
            };
            let fb = self.stack[fbi];
            let common = self.stack[si - 1];
            let mut bookmark = fi;
            let mut node_i = fbi;
            let mut last = fb;
            let mut inner = 0;
            loop {
                inner += 1;
                node_i -= 1;
                let node = self.stack[node_i];
                if node == fe {
                    break;
                }
                let mut pos = self.active.iter().position(|&n| n == node);
                if inner > 3
                    && let Some(p) = pos
                {
                    self.active.remove(p);
                    if p < bookmark {
                        bookmark -= 1;
                    }
                    pos = None;
                }
                let Some(pos) = pos else {
                    self.nodes[node].open = false;
                    self.stack.remove(node_i);
                    continue;
                };
                let (name, attrs) = (
                    self.nodes[node].name.clone(),
                    self.nodes[node].attrs.clone(),
                );
                let new = self.create(&name, Ns::Html, &attrs);
                self.nodes[new].open = true;
                self.nodes[node].open = false;
                self.active[pos] = new;
                self.stack[node_i] = new;
                if last == fb {
                    bookmark = pos + 1;
                }
                self.append(new, last);
                last = new;
            }
            self.append(common, last);
            let (name, attrs) = (self.nodes[fe].name.clone(), self.nodes[fe].attrs.clone());
            let new_fe = self.create(&name, Ns::Html, &attrs);
            let kids = std::mem::take(&mut self.nodes[fb].kids);
            for &k in &kids {
                self.nodes[k].parent = new_fe;
            }
            self.nodes[new_fe].kids = kids;
            self.append(fb, new_fe);
            if let Some(p) = self.active.iter().position(|&n| n == fe) {
                self.active.remove(p);
                if p < bookmark {
                    bookmark -= 1;
                }
            }
            self.active.insert(bookmark.min(self.active.len()), new_fe);
            self.nodes[fe].open = false;
            self.stack.retain(|&n| n != fe);
            let at = self
                .stack
                .iter()
                .position(|&n| n == fb)
                .expect("on the stack");
            self.nodes[new_fe].open = true;
            self.stack.insert(at + 1, new_fe);
        }
    }

    /// Whether the current node is foreign content that HTML tags are not read in.
    fn in_foreign(&self) -> bool {
        let n = self.current();
        let node = &self.nodes[n];
        match node.ns {
            Ns::Html => false,
            Ns::MathMl => !has(MATHML_TEXT_POINTS, &node.name),
            Ns::Svg => !matches!(node.name.as_str(), "foreignobject" | "desc" | "title"),
        }
    }

    /// Processes a token with the "in body" rules; returns the tokenizer mode it sets.
    fn body(&mut self, token: Token) -> Option<Mode> {
        match token {
            Token::Text(t) => {
                let foreign = self.in_foreign();
                let mut t = if foreign {
                    t.replace('\0', "\u{fffd}")
                } else {
                    t.replace('\0', "")
                };
                if std::mem::take(&mut self.skip_newline) && t.starts_with('\n') {
                    t.remove(0);
                }
                if !t.is_empty() {
                    if !foreign {
                        self.reconstruct();
                    }
                    self.insert_text(&t);
                }
                None
            }
            Token::Comment => {
                self.skip_newline = false;
                let n = self.create("", Ns::Html, "");
                self.nodes[n].is_comment = true;
                let parent = self.current();
                self.append(parent, n);
                None
            }
            Token::Eof => None,
            Token::Start {
                name,
                attrs,
                self_closing,
            } => {
                self.skip_newline = false;
                if self.in_foreign() {
                    if has(BREAKOUT, &name) {
                        while self.stack.len() > 1 && self.in_foreign() {
                            self.pop();
                        }
                    } else {
                        let ns = self.nodes[self.current()].ns;
                        let ns = match name.as_str() {
                            "svg" if ns == Ns::MathMl => Ns::Svg,
                            _ => ns,
                        };
                        if self.insert(&name, ns, &attrs, false).is_some() && self_closing {
                            self.pop();
                        }
                        return None;
                    }
                }
                self.start(&name, &attrs, self_closing)
            }
            Token::End(name) => {
                self.skip_newline = false;
                if self.nodes[self.current()].ns != Ns::Html {
                    for i in (1..self.stack.len()).rev() {
                        let n = self.stack[i];
                        if self.nodes[n].ns == Ns::Html {
                            break;
                        }
                        if self.name(n) == name {
                            while self.stack.len() > i {
                                self.pop();
                            }
                            return None;
                        }
                    }
                }
                self.end(&name)
            }
        }
    }

    fn start(&mut self, name: &str, attrs: &str, self_closing: bool) -> Option<Mode> {
        let n = name;
        match n {
            "html" | "body" | "head" | "frameset" | "caption" | "col" | "colgroup" | "frame"
            | "tbody" | "td" | "tfoot" | "th" | "thead" | "tr" => {}
            "base" | "basefont" | "bgsound" | "link" | "meta" | "param" | "source" | "track" => {
                self.insert(n, Ns::Html, attrs, true);
            }
            "title" => {
                self.insert(n, Ns::Html, attrs, false)?;
                return Some(Mode::Rcdata(n.to_owned()));
            }
            "style" | "noframes" | "script" | "iframe" | "noembed" => {
                self.insert(n, Ns::Html, attrs, false)?;
                return Some(Mode::Rawtext(n.to_owned()));
            }
            "template" => {
                self.insert(n, Ns::Html, attrs, false);
            }
            _ if has(CLOSES_P, n) => {
                self.close_p();
                self.insert(n, Ns::Html, attrs, false);
            }
            _ if has(HEADINGS, n) => {
                self.close_p();
                if self.html(self.current(), HEADINGS) {
                    self.pop();
                }
                self.insert(n, Ns::Html, attrs, false);
            }
            "pre" | "listing" => {
                self.close_p();
                self.insert(n, Ns::Html, attrs, false);
                self.skip_newline = true;
            }
            "form" => {
                self.close_p();
                self.insert(n, Ns::Html, attrs, false);
            }
            "li" | "dd" | "dt" => {
                let closes: &[&str] = if n == "li" { &["li"] } else { &["dd", "dt"] };
                for i in (1..self.stack.len()).rev() {
                    let node = self.stack[i];
                    if self.html(node, closes) {
                        let own = self.name(node).to_owned();
                        self.implied_end_tags(&own);
                        self.pop_until(&[own.as_str()]);
                        break;
                    }
                    if self.special(node) && !self.html(node, &["address", "div", "p"]) {
                        break;
                    }
                }
                self.close_p();
                self.insert(n, Ns::Html, attrs, false);
            }
            "plaintext" => {
                self.close_p();
                self.insert(n, Ns::Html, attrs, false);
                return Some(Mode::Plaintext);
            }
            "button" => {
                if self.in_scope(&["button"], &[]) {
                    self.implied_end_tags("");
                    self.pop_until(&["button"]);
                }
                self.reconstruct();
                self.insert(n, Ns::Html, attrs, false);
            }
            "a" | "nobr" => {
                if n == "a" && self.active.iter().any(|&k| self.nodes[k].name == "a") {
                    self.adoption("a");
                    if let Some(k) = self.active.iter().rposition(|&k| self.nodes[k].name == "a") {
                        let a = self.active.remove(k);
                        if self.nodes[a].open {
                            self.nodes[a].open = false;
                            self.stack.retain(|&s| s != a);
                        }
                    }
                }
                self.reconstruct();
                if n == "nobr" && self.in_scope(&["nobr"], &[]) {
                    self.adoption("nobr");
                    self.reconstruct();
                }
                if let Some(e) = self.insert(n, Ns::Html, attrs, false) {
                    self.push_active(e);
                }
            }
            _ if has(FORMATTING, n) => {
                self.reconstruct();
                if let Some(e) = self.insert(n, Ns::Html, attrs, false) {
                    self.push_active(e);
                }
            }
            "area" | "br" | "embed" | "img" | "image" | "keygen" | "wbr" | "input" => {
                self.reconstruct();
                let n = if n == "image" { "img" } else { n };
                self.insert(n, Ns::Html, attrs, true);
            }
            "hr" => {
                self.close_p();
                self.insert(n, Ns::Html, attrs, true);
            }
            "textarea" => {
                self.insert(n, Ns::Html, attrs, false)?;
                self.skip_newline = true;
                return Some(Mode::Rcdata(n.to_owned()));
            }
            "xmp" => {
                self.close_p();
                self.reconstruct();
                self.insert(n, Ns::Html, attrs, false)?;
                return Some(Mode::Rawtext(n.to_owned()));
            }
            "optgroup" | "option" => {
                if self.html(self.current(), &["option"]) {
                    self.pop();
                }
                self.reconstruct();
                self.insert(n, Ns::Html, attrs, false);
            }
            "math" | "svg" => {
                self.reconstruct();
                let ns = if n == "svg" { Ns::Svg } else { Ns::MathMl };
                if self.insert(n, ns, attrs, false).is_some() && self_closing {
                    self.pop();
                }
            }
            _ => {
                self.reconstruct();
                self.insert(n, Ns::Html, attrs, false);
            }
        }
        None
    }

    fn end(&mut self, name: &str) -> Option<Mode> {
        let n = name;
        match n {
            "body" | "html" => {}
            "template" => {
                if self.stack.iter().any(|&s| self.html(s, &["template"])) {
                    self.implied_end_tags("");
                    self.pop_until(&["template"]);
                }
            }
            _ if has(BLOCK_END, n)
                || n == "form"
                || matches!(n, "applet" | "marquee" | "object") =>
            {
                if self.in_scope(&[n], &[]) {
                    self.implied_end_tags("");
                    self.pop_until(&[n]);
                }
            }
            "p" => {
                if !self.in_scope(&["p"], &["button"]) {
                    self.insert("p", Ns::Html, "", false);
                }
                self.implied_end_tags("p");
                self.pop_until(&["p"]);
            }
            "li" => {
                if self.in_scope(&["li"], &["ol", "ul"]) {
                    self.implied_end_tags("li");
                    self.pop_until(&["li"]);
                }
            }
            "dd" | "dt" => {
                if self.in_scope(&[n], &[]) {
                    self.implied_end_tags(n);
                    self.pop_until(&[n]);
                }
            }
            _ if has(HEADINGS, n) => {
                if self.in_scope(HEADINGS, &[]) {
                    self.implied_end_tags("");
                    self.pop_until(HEADINGS);
                }
            }
            _ if has(FORMATTING, n) => self.adoption(n),
            "br" => {
                return self.start("br", "", false);
            }
            _ => self.any_other_end(n),
        }
        None
    }
}

/// Parses `s` as a document's body (`document`, the head's content dropped, `None` for a
/// frameset) or as the content of a `<span>`.
fn parse(s: &str, document: bool) -> Option<Tree> {
    let s = s.replace("\r\n", "\n").replace('\r', "\n");
    let mut tok = Tokenizer::new(&s);
    let mut tree = Tree::new();
    let mut head = document;
    // In a `<noscript>` in the head (scripting is off): end tags but its own and `br` do
    // nothing there.
    let mut noscript = false;
    let mut pending: Option<Token> = None;
    // While in the head: the raw text element or template whose content is dropped.
    let mut dropping: Option<(String, usize)> = None;
    loop {
        let raw = pending.is_none() && tok.mode != Mode::Data;
        let token = pending.take().unwrap_or_else(|| tok.next());
        if token == Token::Eof {
            break;
        }
        if let Some((name, depth)) = &mut dropping {
            match &token {
                Token::End(n) if n == name => {
                    *depth -= 1;
                    if *depth == 0 {
                        dropping = None;
                    }
                }
                Token::Start { name: n, .. } if n == name && n == "template" => *depth += 1,
                Token::Start { name: n, .. } if name == "template" => {
                    tok.mode = match n.as_str() {
                        "title" | "textarea" => Mode::Rcdata(n.clone()),
                        "style" | "script" | "xmp" | "iframe" | "noembed" | "noframes" => {
                            Mode::Rawtext(n.clone())
                        }
                        "plaintext" => Mode::Plaintext,
                        _ => Mode::Data,
                    };
                }
                _ => {}
            }
            continue;
        }
        if raw
            && !head
            && let Token::Text(t) = &token
        {
            tree.raw_text(t);
            continue;
        }
        let token = if head {
            match token {
                Token::Text(t) => {
                    let rest = t.trim_start_matches(is_html_space);
                    if rest.is_empty() {
                        continue;
                    }
                    head = false;
                    Token::Text(rest.to_owned())
                }
                Token::Comment => continue,
                Token::Start { ref name, .. } => match name.as_str() {
                    // Other start tags end a `<noscript>` in the head.
                    _ if noscript
                        && !matches!(
                            name.as_str(),
                            "basefont"
                                | "bgsound"
                                | "link"
                                | "meta"
                                | "noframes"
                                | "style"
                                | "head"
                                | "noscript"
                        ) =>
                    {
                        // Read it again with the head's rules.
                        noscript = false;
                        pending = Some(token.clone());
                        continue;
                    }
                    "noscript" => {
                        noscript = true;
                        continue;
                    }
                    "html" | "head" | "base" | "basefont" | "bgsound" | "link" | "meta" => continue,
                    "body" => {
                        head = false;
                        continue;
                    }
                    "frameset" => return None,
                    "title" => {
                        tok.mode = Mode::Rcdata(name.clone());
                        dropping = Some((name.clone(), 1));
                        continue;
                    }
                    "style" | "noframes" | "script" => {
                        tok.mode = Mode::Rawtext(name.clone());
                        dropping = Some((name.clone(), 1));
                        continue;
                    }
                    "template" => {
                        dropping = Some((name.clone(), 1));
                        continue;
                    }
                    _ => {
                        head = false;
                        token
                    }
                },
                Token::End(ref name) if noscript && name != "br" => {
                    noscript = name != "noscript";
                    continue;
                }
                Token::End(ref name) => match name.as_str() {
                    "br" => {
                        head = false;
                        token
                    }
                    "body" | "html" => {
                        head = false;
                        continue;
                    }
                    _ => continue,
                },
                Token::Eof => break,
            }
        } else {
            token
        };
        if let Some(mode) = tree.body(token) {
            tok.mode = mode;
        }
    }
    Some(tree)
}

/// Escapes text as an HTML serializer does.
fn escape(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\u{a0}' => out.push_str("&nbsp;"),
            c => out.push(c),
        }
    }
}

impl Tree {
    /// Whether `n`'s text holds markup DOMPurify's `ELEMENT_MARKUP_PROBE` (`<[/\w!]`) finds.
    fn probe(text: &str) -> bool {
        text.as_bytes().windows(2).any(|w| {
            w[0] == b'<'
                && (w[1] == b'/' || w[1] == b'!' || w[1] == b'_' || w[1].is_ascii_alphanumeric())
        })
    }

    /// DOMPurify's `_isUnsafeNode` for an element.
    fn unsafe_node(&self, n: usize) -> bool {
        let node = &self.nodes[n];
        let element_kid = node
            .kids
            .iter()
            .any(|&k| !self.nodes[k].is_text && !self.nodes[k].is_comment);
        let literal =
            node.ns == Ns::Html && (has(RAW_SERIALIZED, &node.name) || node.name == "noscript");
        if element_kid {
            return literal;
        }
        // Without element children, the text content is the text children's.
        let text: String = node
            .kids
            .iter()
            .filter(|&&k| self.nodes[k].is_text)
            .map(|&k| self.nodes[k].text.as_str())
            .collect();
        let markup = Self::probe(&text);
        let raw = node.ns == Ns::Html && has(RAW_SERIALIZED, &node.name);
        // `innerHTML`: a comment starts with `<!`; text is escaped but in raw text elements.
        let inner = node.kids.iter().any(|&k| self.nodes[k].is_comment) || (raw && markup);
        (!node.kids.is_empty() && markup && inner) || (literal && markup)
    }

    /// DOMPurify's `_checkValidNamespace`.
    fn valid_namespace(&self, n: usize) -> bool {
        let node = &self.nodes[n];
        let parent = &self.nodes[node.parent];
        let (pns, pname) = if node.parent == 0 {
            (Ns::Html, "body")
        } else {
            (parent.ns, parent.name.as_str())
        };
        let name = node.name.as_str();
        match node.ns {
            Ns::Svg => match pns {
                Ns::Html => name == "svg",
                Ns::MathMl => {
                    name == "svg" && (pname == "annotation-xml" || has(MATHML_TEXT_POINTS, pname))
                }
                Ns::Svg => has(ALL_SVG, name),
            },
            Ns::MathMl => match pns {
                Ns::Html => name == "math",
                Ns::Svg => name == "math" && pname == "annotation-xml",
                Ns::MathMl => has(ALL_MATHML, name),
            },
            Ns::Html => {
                if pns == Ns::Svg && pname != "annotation-xml" {
                    return false;
                }
                if pns == Ns::MathMl && !has(MATHML_TEXT_POINTS, pname) {
                    return false;
                }
                !has(ALL_MATHML, name)
                    && (matches!(name, "title" | "style" | "font" | "a" | "script")
                        || !has(ALL_SVG, name))
            }
        }
    }

    /// DOMPurify's walk over the elements, with mermaid's options: `<style>` is allowed or
    /// forbidden, attributes do not matter.
    fn sanitize(&mut self, style: bool) {
        // Each element's children are checked before their own children, as in DOMPurify's
        // document order walk; a removed element's kept children are checked in its place.
        let mut parents = vec![0];
        while let Some(parent) = parents.pop() {
            let mut todo: std::collections::VecDeque<usize> =
                std::mem::take(&mut self.nodes[parent].kids).into();
            let mut kept = Vec::with_capacity(todo.len());
            while let Some(n) = todo.pop_front() {
                if self.nodes[n].is_text {
                    kept.push(n);
                    continue;
                }
                if self.nodes[n].is_comment || self.unsafe_node(n) {
                    continue;
                }
                let name = self.nodes[n].name.as_str();
                let allowed =
                    has(HTML_ALLOWED, name) || has(SVG_ALLOWED, name) || has(MATHML_ALLOWED, name);
                if (name == "style" && !style) || !allowed {
                    if !has(FORBID_CONTENTS, name) {
                        let kids = std::mem::take(&mut self.nodes[n].kids);
                        for &k in kids.iter().rev() {
                            self.nodes[k].parent = parent;
                            todo.push_front(k);
                        }
                    }
                    continue;
                }
                if !self.valid_namespace(n) {
                    continue;
                }
                kept.push(n);
                parents.push(n);
            }
            self.nodes[parent].kids = kept;
        }
    }

    /// The HTML of the root's content, without attributes.
    fn serialize(&self, out: &mut String) {
        // (node, next child, whether its end tag is written).
        let mut todo: Vec<(usize, usize)> = vec![(0, 0)];
        while let Some((n, i)) = todo.pop() {
            let node = &self.nodes[n];
            let Some(&k) = node.kids.get(i) else {
                if n != 0 {
                    out.push_str("</");
                    out.push_str(&node.name);
                    out.push('>');
                }
                continue;
            };
            todo.push((n, i + 1));
            let kid = &self.nodes[k];
            if kid.is_text {
                if n != 0 && node.ns == Ns::Html && has(RAW_SERIALIZED, &node.name) {
                    out.push_str(&kid.text);
                } else {
                    escape(&kid.text, out);
                }
                continue;
            }
            out.push('<');
            out.push_str(&kid.name);
            out.push('>');
            if !(kid.ns == Ns::Html && has(VOID, &kid.name)) {
                todo.push((k, 0));
            }
        }
    }

    /// The fixtures' `labelOf` over the root.
    fn label(&self, out: &mut String) {
        // (node, next child, where its label starts, its paragraphs so far).
        let mut todo: Vec<(usize, usize, usize, usize)> = vec![(0, 0, 0, 0)];
        while let Some((n, i, start, paragraphs)) = todo.pop() {
            let node = &self.nodes[n];
            let Some(&k) = node.kids.get(i) else {
                if matches!(node.name.as_str(), "b" | "strong") {
                    out.push_str("</b>");
                } else if matches!(node.name.as_str(), "i" | "em") {
                    out.push_str("</i>");
                }
                continue;
            };
            let kid = &self.nodes[k];
            if kid.is_text || kid.is_comment {
                todo.push((n, i + 1, start, paragraphs));
                if kid.is_text {
                    escape_label(&kid.text, out);
                }
                continue;
            }
            let mut paragraphs = paragraphs;
            match kid.name.as_str() {
                "br" => out.push_str("<br>"),
                "b" | "strong" => out.push_str("<b>"),
                "i" | "em" => out.push_str("<i>"),
                "p" => {
                    if paragraphs > 0 || out.len() > start {
                        out.push_str("<br>");
                    }
                    paragraphs += 1;
                }
                _ => {}
            }
            todo.push((n, i + 1, start, paragraphs));
            // A template's content is not its children.
            if kid.name != "template" {
                todo.push((k, 0, out.len(), 0));
            } else {
                todo.push((k, usize::MAX, out.len(), 0));
            }
        }
    }
}

/// One `DOMPurify.sanitize` of `text`, `<style>` allowed or not.
fn sanitize_once(text: &str, style: bool) -> String {
    if !text.contains('<') {
        return text.to_owned();
    }
    // DOMPurify puts the leading white space back in front of the body.
    let lead = text.len() - text.trim_start_matches(['\r', '\n', '\t', ' ']).len();
    let Some(mut tree) = parse(text, true) else {
        return String::new();
    };
    tree.sanitize(style);
    let mut out = text[..lead].to_owned();
    tree.serialize(&mut out);
    out
}

/// mermaid's `sanitizeText` at the default security level: `DOMPurify.sanitize` of
/// `DOMPurify.sanitize(text)` with `<style>` forbidden. Text without `<` comes back as it is;
/// other text is parsed and written back without comments, scripts, styles, disallowed
/// elements' tags, or attributes.
pub fn purify(text: &str) -> String {
    sanitize_once(&sanitize_once(text, true), false)
}

/// `replaceIconSubstring` without registered icons: each `fa:fa-name` (and `fab:`, `fak:`,
/// `fal:`, `far:`, `fas:`) becomes an empty `<i>` element.
pub fn replace_icons(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    let mut i = 0;
    while i + 1 < b.len() {
        if b[i] == b'f' && b[i + 1] == b'a' {
            let mut j = i + 2;
            if matches!(b.get(j), Some(b'b' | b'k' | b'l' | b'r' | b's'))
                && b.get(j + 1) == Some(&b':')
            {
                j += 1;
            }
            if text[j..].starts_with(":fa-") {
                let name = b[j + 4..]
                    .iter()
                    .take_while(|c| c.is_ascii_alphanumeric() || **c == b'_' || **c == b'-')
                    .count();
                if name > 0 {
                    let end = j + 4 + name;
                    out.push_str(&text[last..i]);
                    out.push_str("<i class='");
                    out.push_str(&text[i..end].replacen(':', " ", 1));
                    out.push_str("'></i>");
                    last = end;
                    i = end;
                    continue;
                }
            }
        }
        i += 1;
    }
    out.push_str(&text[last..]);
    out
}

/// The label a browser shows for `html` written into a label's `<span>`, in naiad's label
/// syntax: text escaped, `<strong>` and `<b>` as `<b>`, `<em>` and `<i>` as `<i>`, `<br>`
/// kept, a paragraph after other content on a new line, and other elements as their text
/// (`labelOf` in `conformance/experimental/tools/labels.mjs`).
pub fn to_label(html: &str) -> String {
    let mut out = String::new();
    if let Some(tree) = parse(html, false) {
        tree.label(&mut out);
    }
    out
}

/// Escapes text for naiad's label syntax.
fn escape_label(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c => out.push(c),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn purifies() {
        assert_eq!(purify("5 < 6"), "5 &lt; 6");
        assert_eq!(purify("a &amp; b"), "a &amp; b");
        assert_eq!(purify("<b>x</b><script>alert(1)</script>y"), "<b>x</b>y");
        assert_eq!(purify("<script>x</script> parser"), "parser");
        assert_eq!(purify("a <meta> b"), "a  b");
        assert_eq!(purify("<b>a<i>b</b>c</i>"), "<b>a<i>b</i></b><i>c</i>");
        assert_eq!(purify("<b><div>x</b>y"), "<b></b><div><b>x</b>y</div>");
    }

    #[test]
    fn reads_references() {
        assert_eq!(to_label("&notin; &notit; &ampx &#150;"), "∉ ¬it; &amp;x –");
        assert_eq!(
            to_label("&#0;&#x110000;&#xD800;&#65"),
            "\u{fffd}\u{fffd}\u{fffd}A"
        );
    }

    #[test]
    fn reads_labels() {
        assert_eq!(to_label("<p>a</p><p>b</p>"), "a<br>b");
        assert_eq!(
            to_label("<p>Markdown <strong>bold</strong> and <em>it</em></p>"),
            "Markdown <b>bold</b> and <i>it</i>"
        );
        assert_eq!(to_label("<i class='fa fa-book'></i> Read"), "<i></i> Read");
    }

    #[test]
    fn stays_shallow() {
        let deep = "<b>".repeat(100_000) + "x";
        assert!(purify(&deep).len() < 10 * MAX_DEPTH + 100);
        assert_eq!(to_label(&"<span>".repeat(100_000)), "");
    }

    #[test]
    fn replaces_icons() {
        assert_eq!(
            replace_icons("fa:fa-book Read"),
            "<i class='fa fa-book'></i> Read"
        );
        assert_eq!(
            replace_icons("fab:fa-x fa:"),
            "<i class='fab fa-x'></i> fa:"
        );
    }
}
