// Ported from @mermaid-js/plugin-icons 13.0.0-alpha.3, `src/body.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! An icon body (SVG markup from an icon pack) as allow-listed nodes: shapes, text and their
//! checked attributes. Anything else is dropped, and the icon reported simplified when that
//! changes how it draws.

use super::attrs::{Report, read_attrs};
use crate::preprocess::is_space;
use crate::svg::{Attrs, Child, Fragment};
use crate::text::xml_entity_at;

const SHAPES: &[&str] = &[
    "g", "path", "rect", "circle", "ellipse", "line", "polyline", "polygon", "text",
];
/// Elements that draw nothing, dropped without a report.
const SILENT: &[&str] = &["title", "desc", "metadata"];
/// Deeper elements are dropped, so a hostile body cannot nest without bound.
const MAX_DEPTH: usize = 32;
/// Past this many open elements the rest of the body is dropped, so scanning stays linear.
const MAX_OPEN: usize = 256;

fn is_text_tag(tag: &str) -> bool {
    tag == "text" || tag == "tspan"
}

/// Characters XML does not allow.
fn is_invalid(c: char) -> bool {
    matches!(c, '\u{0}'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{7f}' | '\u{fffe}' | '\u{ffff}')
}

fn strip_invalid(s: &str) -> String {
    s.chars().filter(|&c| !is_invalid(c)).collect()
}

/// Character references decoded as in label text; unknown ones stay.
fn decode(text: &str) -> String {
    let mut out = String::new();
    let mut from = 0;
    let mut search = 0;
    while let Some(at) = text[search..].find('&').map(|i| i + search) {
        match xml_entity_at(text, at) {
            Some((decoded, len)) => {
                out.push_str(&text[from..at]);
                out.push_str(&decoded);
                from = at + len;
                search = from;
            }
            None => search = at + 1,
        }
    }
    out.push_str(&text[from..]);
    strip_invalid(&out)
}

/// `[A-Za-z_][\w:.-]*` at `i`: its length.
fn name_len(s: &str, i: usize) -> usize {
    let b = s.as_bytes();
    if !b
        .get(i)
        .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_')
    {
        return 0;
    }
    let mut j = i + 1;
    while b
        .get(j)
        .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b':' | b'.' | b'-'))
    {
        j += 1;
    }
    j - i
}

fn skip_space(s: &str, i: usize) -> usize {
    s.len() - s[i..].trim_start_matches(is_space).len()
}

struct Frame {
    tag: String,
    keep: bool,
    attrs: Attrs,
    children: Vec<Child>,
}

struct Scan<'a> {
    src: &'a str,
    pos: usize,
    simplified: bool,
    stack: Vec<Frame>,
}

/// An element's raw attributes, first of each name, and whether it closes itself.
struct RawTag {
    attrs: Vec<(String, String)>,
    self_closing: bool,
}

impl Scan<'_> {
    fn run(&mut self) -> Vec<Child> {
        let src = self.src;
        while self.pos < src.len() {
            let lt = src[self.pos..].find('<').map(|i| i + self.pos);
            let end = lt.unwrap_or(src.len());
            if end > self.pos {
                let text = decode(&src[self.pos..end]);
                self.text(&text);
            }
            let Some(lt) = lt else {
                break;
            };
            self.pos = lt;
            if !self.markup() {
                // The body ends inside a tag, comment or CDATA section: the rest is lost.
                self.simplified = true;
                break;
            }
        }
        while self.stack.len() > 1 {
            self.pop();
        }
        std::mem::take(&mut self.stack[0].children)
    }

    fn top(&mut self) -> &mut Frame {
        self.stack.last_mut().expect("the root frame")
    }

    /// Character data: kept only directly inside a kept `text` or `tspan`.
    fn text(&mut self, content: &str) {
        let top = self.top();
        if !top.keep || !is_text_tag(&top.tag) || content.is_empty() {
            return;
        }
        if let Some(Child::Text(last)) = top.children.last_mut() {
            last.push_str(content);
        } else {
            top.children.push(Child::Text(content.to_owned()));
        }
    }

    /// Skips past `close` from `from`; false when the body ends first.
    fn skip_to(&mut self, close: &str, from: usize) -> bool {
        match self.src.get(from..).and_then(|s| s.find(close)) {
            Some(at) => {
                self.pos = from + at + close.len();
                true
            }
            None => false,
        }
    }

    /// One construct starting at `<`. False when the body ends inside it.
    fn markup(&mut self) -> bool {
        let src = self.src;
        let at = self.pos;
        let rest = &src[at..];
        if rest.starts_with("<!--") {
            return self.skip_to("-->", at + 4);
        }
        if rest.starts_with("<![CDATA[") {
            let Some(end) = src[at + 9..].find("]]>").map(|e| e + at + 9) else {
                return false;
            };
            let text = strip_invalid(&src[at + 9..end]);
            self.text(&text);
            self.pos = end + 3;
            return true;
        }
        if rest.starts_with("<!") || rest.starts_with("<?") {
            return self.skip_to(">", at + 2);
        }
        if rest.starts_with("</") {
            return self.closing(at + 2);
        }
        let n = name_len(src, at + 1);
        if n == 0 {
            self.text("<");
            self.pos = at + 1;
            return true;
        }
        let tag = &src[at + 1..at + 1 + n];
        self.opening(tag, at + 1 + n)
    }

    fn closing(&mut self, from: usize) -> bool {
        let n = name_len(self.src, from);
        let name = &self.src[from..from + n];
        if !self.skip_to(">", from) {
            return false;
        }
        let mut i = self.stack.len() - 1;
        while i > 0 && self.stack[i].tag != name {
            i -= 1;
        }
        if i > 0 {
            while self.stack.len() > i {
                self.pop();
            }
        }
        true
    }

    fn opening(&mut self, tag: &str, from: usize) -> bool {
        let Some(raw) = self.attributes(from) else {
            return false;
        };
        if self.stack.len() > MAX_OPEN {
            self.simplified = true;
            return false;
        }
        let depth = self.stack.len();
        let parent = self.top();
        let allowed = parent.keep
            && depth <= MAX_DEPTH
            && if is_text_tag(&parent.tag) {
                tag == "tspan"
            } else {
                SHAPES.contains(&tag)
            };
        let parent_keep = parent.keep;
        let mut report = Report::default();
        let attrs = if allowed {
            read_attrs(&raw.attrs, &mut report)
        } else {
            Attrs::new()
        };
        let keep = allowed && !report.hidden;
        if keep {
            self.simplified |= report.simplified;
        } else if parent_keep && !report.hidden && !SILENT.contains(&tag) {
            self.simplified = true;
        }
        self.stack.push(Frame {
            tag: tag.to_owned(),
            keep,
            attrs,
            children: Vec::new(),
        });
        if raw.self_closing {
            self.pop();
        }
        true
    }

    /// An element's attributes, first of each name; the position ends after the tag.
    fn attributes(&mut self, from: usize) -> Option<RawTag> {
        let src = self.src;
        let b = src.as_bytes();
        let mut attrs: Vec<(String, String)> = Vec::new();
        let mut i = from;
        loop {
            i = skip_space(src, i);
            if i >= src.len() {
                return None;
            }
            if b[i] == b'>' || src[i..].starts_with("/>") {
                let self_closing = b[i] == b'/';
                self.pos = i + if self_closing { 2 } else { 1 };
                return Some(RawTag {
                    attrs,
                    self_closing,
                });
            }
            // `[^\s=/>"']+`
            let name_end = src[i..]
                .find(|c: char| is_space(c) || matches!(c, '=' | '/' | '>' | '"' | '\''))
                .map_or(src.len(), |e| e + i);
            if name_end == i {
                i += src[i..].chars().next().map_or(1, char::len_utf8);
                continue;
            }
            let name = &src[i..name_end];
            i = skip_space(src, name_end);
            let mut value = "";
            if b.get(i) == Some(&b'=') {
                i = skip_space(src, i + 1);
                match b.get(i) {
                    Some(&q @ (b'"' | b'\'')) => {
                        let end = src[i + 1..].find(q as char)? + i + 1;
                        value = &src[i + 1..end];
                        i = end + 1;
                    }
                    _ => {
                        // `[^\s>]+`
                        let end = src[i..]
                            .find(|c: char| is_space(c) || c == '>')
                            .map_or(src.len(), |e| e + i);
                        value = &src[i..end];
                        i = end;
                    }
                }
            }
            if !attrs.iter().any(|(n, _)| n == name) {
                attrs.push((name.to_owned(), decode(value)));
            }
        }
    }

    /// Closes the top element, adding it to its parent when it is kept.
    fn pop(&mut self) {
        let frame = self.stack.pop().expect("an open element");
        if !frame.keep {
            return;
        }
        let tag = if is_text_tag(&frame.tag) {
            if frame.tag == "text" { "text" } else { "tspan" }
        } else {
            SHAPES
                .iter()
                .find(|t| **t == frame.tag)
                .copied()
                .expect("a kept element has an allowed tag")
        };
        self.top().children.push(Child::Node(Fragment {
            tag,
            attrs: frame.attrs,
            children: frame.children,
        }));
    }
}

/// An icon body as allow-listed nodes, and whether converting it changed how it draws.
pub fn convert_body(body: &str) -> (Vec<Child>, bool) {
    let mut scan = Scan {
        src: body,
        pos: 0,
        simplified: false,
        stack: vec![Frame {
            tag: String::new(),
            keep: true,
            attrs: Attrs::new(),
            children: Vec::new(),
        }],
    };
    let nodes = scan.run();
    (nodes, scan.simplified)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_shapes_and_reports_simplified() {
        let (nodes, simplified) =
            convert_body(r#"<g fill="red"><path d="M0 0h1"/><script>x</script></g>"#);
        assert!(simplified);
        assert_eq!(nodes.len(), 1);
        let (nodes, simplified) = convert_body(r#"<title>t</title><circle r="1" cx="2"/>"#);
        assert!(!simplified);
        assert_eq!(nodes.len(), 1);
        let (_, simplified) = convert_body("<path d=\"M0");
        assert!(simplified);
    }
}
