// What the browser does with Mermaid 12's HTML labels, simplified: DOMPurify's sanitizing
// (`common.sanitizeText` under the default `securityLevel`, `strict`, with HTML labels) and
// the HTML parser that reads the result.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! A small HTML reader for labels: [`purify`] stands in for DOMPurify (text without `<` comes
//! back as it is; otherwise the text is parsed, unsafe elements and attributes are dropped and
//! the rest is written back as a browser serializes it), and [`lines`] reads a label's HTML as
//! the fixture generator's measurer does (`conformance/experimental/tools/geometry/block.mjs`): lines of runs, `<br>`
//! and the edges of `<p>`/`<div>` breaking lines, `<b>`/`<strong>` bold, `<i>`/`<em>` italic,
//! white space collapsed.
//!
//! Known gaps: the HTML parser's error recovery (misnested tags, implied end tags) is not
//! modelled, and DOMPurify's allow-lists are reduced to the elements labels use.

use super::char_reference;
use crate::text::Style;

/// A parsed HTML node.
#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    /// Text, character references decoded.
    Text(String),
    /// An element: its lower-case name, attributes and children.
    Element {
        /// The tag name.
        tag: String,
        /// Attributes, in order.
        attrs: Vec<(String, String)>,
        /// Children.
        children: Vec<Node>,
    },
}

const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track",
    "wbr",
];

/// Elements whose content is raw text up to their end tag.
const RAW: &[&str] = &[
    "script", "style", "textarea", "title", "xmp", "iframe", "noembed", "noframes", "noscript",
];

/// Elements DOMPurify drops with their content.
const FORBID_CONTENTS: &[&str] = &[
    "annotation-xml",
    "audio",
    "colgroup",
    "desc",
    "foreignobject",
    "head",
    "iframe",
    "math",
    "mi",
    "mn",
    "mo",
    "ms",
    "mtext",
    "noembed",
    "noframes",
    "noscript",
    "plaintext",
    "script",
    "style",
    "svg",
    "template",
    "thead",
    "title",
    "video",
    "xmp",
];

/// Elements DOMPurify keeps (the HTML part of its default allow-list).
const ALLOWED: &[&str] = &[
    "a",
    "abbr",
    "acronym",
    "address",
    "area",
    "article",
    "aside",
    "b",
    "bdi",
    "bdo",
    "big",
    "blink",
    "blockquote",
    "br",
    "button",
    "caption",
    "center",
    "cite",
    "code",
    "col",
    "data",
    "dd",
    "del",
    "details",
    "dfn",
    "dialog",
    "dir",
    "div",
    "dl",
    "dt",
    "em",
    "fieldset",
    "figcaption",
    "figure",
    "font",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hgroup",
    "hr",
    "i",
    "img",
    "input",
    "ins",
    "kbd",
    "label",
    "legend",
    "li",
    "main",
    "map",
    "mark",
    "marquee",
    "menu",
    "meter",
    "nav",
    "nobr",
    "ol",
    "optgroup",
    "option",
    "output",
    "p",
    "picture",
    "pre",
    "progress",
    "q",
    "rp",
    "rt",
    "ruby",
    "s",
    "samp",
    "section",
    "select",
    "small",
    "source",
    "spacer",
    "span",
    "strike",
    "strong",
    "sub",
    "summary",
    "sup",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "time",
    "tr",
    "track",
    "tt",
    "u",
    "ul",
    "var",
    "wbr",
];

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{c}')
}

/// Decodes the character references of text.
fn decode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while let Some(j) = s[i..].find('&') {
        out.push_str(&s[i..i + j]);
        let at = i + j;
        match char_reference(&s[at..]) {
            Some((t, n)) => {
                out.push_str(&t);
                i = at + n;
            }
            None => {
                out.push('&');
                i = at + 1;
            }
        }
    }
    out.push_str(&s[i..]);
    out.replace('\0', "")
}

/// A parsed tag: end tag or not, name, attributes and length.
type Tag = (bool, String, Vec<(String, String)>, usize);

/// How deep elements nest (Blink's `kMaximumHTMLParserDOMTreeDepth`).
const MAX_DEPTH: usize = 512;

/// An open element: tag, attributes and children.
type Open = (String, Vec<(String, String)>, Vec<Node>);

/// A tag at the start of `s` (which starts with `<`): end tag or not, name, attributes and
/// length. `None` when `<` starts no tag (it is text then).
fn tag(s: &str) -> Option<Tag> {
    let b = s.as_bytes();
    let (end, start) = if b.get(1) == Some(&b'/') {
        (true, 2)
    } else {
        (false, 1)
    };
    if !b.get(start).is_some_and(u8::is_ascii_alphabetic) {
        return None;
    }
    let mut i = start;
    while i < b.len() && !matches!(b[i], b' ' | b'\t' | b'\n' | b'\r' | 0x0c | b'/' | b'>') {
        i += 1;
    }
    let name = s[start..i].to_ascii_lowercase();
    let mut attrs = Vec::new();
    loop {
        while i < b.len() && matches!(b[i], b' ' | b'\t' | b'\n' | b'\r' | 0x0c | b'/') {
            i += 1;
        }
        if i >= b.len() {
            // The end of the text inside a tag drops the tag.
            return Some((end, name, attrs, usize::MAX));
        }
        if b[i] == b'>' {
            return Some((end, name, attrs, i + 1));
        }
        let a = i;
        while i < b.len()
            && !matches!(
                b[i],
                b' ' | b'\t' | b'\n' | b'\r' | 0x0c | b'/' | b'>' | b'='
            )
        {
            i += 1;
        }
        let key = s[a..i].to_ascii_lowercase();
        while i < b.len() && matches!(b[i], b' ' | b'\t' | b'\n' | b'\r' | 0x0c) {
            i += 1;
        }
        let mut value = String::new();
        if b.get(i) == Some(&b'=') {
            i += 1;
            while i < b.len() && matches!(b[i], b' ' | b'\t' | b'\n' | b'\r' | 0x0c) {
                i += 1;
            }
            match b.get(i) {
                Some(&q @ (b'"' | b'\'')) => {
                    let Some(close) = s[i + 1..].find(q as char) else {
                        // The end of the text inside a quoted value drops the tag.
                        return Some((end, name, attrs, usize::MAX));
                    };
                    value = decode(&s[i + 1..i + 1 + close]);
                    i += close + 2;
                }
                _ => {
                    let v = i;
                    while i < b.len() && !matches!(b[i], b' ' | b'\t' | b'\n' | b'\r' | 0x0c | b'>')
                    {
                        i += 1;
                    }
                    value = decode(&s[v..i]);
                }
            }
        }
        if !key.is_empty() && !attrs.iter().any(|(k, _)| *k == key) {
            attrs.push((key, value));
        }
    }
}

/// Parses `s` as the content of an element.
pub fn parse(s: &str) -> Vec<Node> {
    // The open elements: (tag, attrs, children); the first is the root.
    let mut stack: Vec<Open> = vec![(String::new(), Vec::new(), Vec::new())];
    let push_text = |stack: &mut Vec<Open>, t: String| {
        if t.is_empty() {
            return;
        }
        let kids = &mut stack.last_mut().expect("root").2;
        if let Some(Node::Text(prev)) = kids.last_mut() {
            prev.push_str(&t);
        } else {
            kids.push(Node::Text(t));
        }
    };
    let close = |stack: &mut Vec<Open>| {
        let (tag, attrs, children) = stack.pop().expect("not the root");
        stack.last_mut().expect("root").2.push(Node::Element {
            tag,
            attrs,
            children,
        });
    };
    // Lower case keeps byte offsets: raw text ends are searched in it.
    let lower = s.to_ascii_lowercase();
    let mut i = 0;
    let mut text_start = 0;
    while i < s.len() {
        let Some(j) = s[i..].find('<') else { break };
        let at = i + j;
        let rest = &s[at..];
        if let Some(body) = rest.strip_prefix("<!--") {
            push_text(&mut stack, decode(&s[text_start..at]));
            let n = body.find("-->").map_or(s.len(), |e| at + 4 + e + 3);
            i = n;
            text_start = n;
            continue;
        }
        if rest.starts_with("<!") || rest.starts_with("<?") || rest.starts_with("</>") {
            // A bogus comment up to the next `>`.
            push_text(&mut stack, decode(&s[text_start..at]));
            let n = rest.find('>').map_or(s.len(), |e| at + e + 1);
            i = n;
            text_start = n;
            continue;
        }
        match tag(rest) {
            None => i = at + 1,
            Some((end, name, attrs, len)) => {
                push_text(&mut stack, decode(&s[text_start..at]));
                if len == usize::MAX {
                    return finish(stack);
                }
                let next = at + len;
                if end {
                    if name == "br" {
                        stack.last_mut().expect("root").2.push(Node::Element {
                            tag: name,
                            attrs: Vec::new(),
                            children: Vec::new(),
                        });
                    } else if let Some(k) = stack.iter().rposition(|(t, _, _)| *t == name)
                        && k > 0
                    {
                        while stack.len() > k {
                            close(&mut stack);
                        }
                    }
                    i = next;
                    text_start = next;
                    continue;
                }
                if VOID.contains(&name.as_str()) {
                    stack.last_mut().expect("root").2.push(Node::Element {
                        tag: name,
                        attrs,
                        children: Vec::new(),
                    });
                    i = next;
                    text_start = next;
                    continue;
                }
                if RAW.contains(&name.as_str()) {
                    let closing = format!("</{name}");
                    let (content_end, after) = match lower[next..].find(&closing) {
                        Some(e) => {
                            let gt = s[next + e..]
                                .find('>')
                                .map_or(s.len(), |g| next + e + g + 1);
                            (next + e, gt)
                        }
                        None => (s.len(), s.len()),
                    };
                    stack.last_mut().expect("root").2.push(Node::Element {
                        tag: name,
                        attrs,
                        children: vec![Node::Text(s[next..content_end].to_owned())],
                    });
                    i = after;
                    text_start = after;
                    continue;
                }
                // Blink nests at most 512 elements deep; deeper ones become siblings.
                if stack.len() > MAX_DEPTH {
                    close(&mut stack);
                }
                stack.push((name, attrs, Vec::new()));
                i = next;
                text_start = next;
            }
        }
    }
    push_text(&mut stack, decode(&s[text_start..]));
    finish(stack)
}

fn finish(mut stack: Vec<Open>) -> Vec<Node> {
    while stack.len() > 1 {
        let (tag, attrs, children) = stack.pop().expect("len > 1");
        stack.last_mut().expect("root").2.push(Node::Element {
            tag,
            attrs,
            children,
        });
    }
    stack.pop().map(|r| r.2).unwrap_or_default()
}

/// DOMPurify's filtering of parsed nodes.
fn filter(nodes: Vec<Node>) -> Vec<Node> {
    let mut out = Vec::new();
    for n in nodes {
        match n {
            Node::Text(t) => out.push(Node::Text(t)),
            Node::Element {
                tag,
                attrs,
                children,
            } => {
                if FORBID_CONTENTS.contains(&tag.as_str()) {
                    continue;
                }
                let children = filter(children);
                if ALLOWED.contains(&tag.as_str()) {
                    let attrs = attrs
                        .into_iter()
                        .filter(|(k, v)| {
                            !k.starts_with("on")
                                && !v
                                    .chars()
                                    .filter(|c| !c.is_whitespace())
                                    .collect::<String>()
                                    .to_ascii_lowercase()
                                    .starts_with("javascript:")
                        })
                        .collect();
                    out.push(Node::Element {
                        tag,
                        attrs,
                        children,
                    });
                } else {
                    out.extend(children);
                }
            }
        }
    }
    out
}

fn escape_text(t: &str, out: &mut String) {
    for c in t.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\u{a0}' => out.push_str("&nbsp;"),
            c => out.push(c),
        }
    }
}

/// Serializes nodes as a browser's `innerHTML` does.
pub fn serialize(nodes: &[Node], out: &mut String) {
    for n in nodes {
        match n {
            Node::Text(t) => escape_text(t, out),
            Node::Element {
                tag,
                attrs,
                children,
            } => {
                out.push('<');
                out.push_str(tag);
                for (k, v) in attrs {
                    out.push(' ');
                    out.push_str(k);
                    out.push_str("=\"");
                    for c in v.chars() {
                        match c {
                            '&' => out.push_str("&amp;"),
                            '"' => out.push_str("&quot;"),
                            '\u{a0}' => out.push_str("&nbsp;"),
                            c => out.push(c),
                        }
                    }
                    out.push('"');
                }
                out.push('>');
                if VOID.contains(&tag.as_str()) {
                    continue;
                }
                if RAW.contains(&tag.as_str()) {
                    for c in children {
                        if let Node::Text(t) = c {
                            out.push_str(t);
                        }
                    }
                } else {
                    serialize(children, out);
                }
                out.push_str("</");
                out.push_str(tag);
                out.push('>');
            }
        }
    }
}

/// DOMPurify's `sanitize` on a label (twice, as `sanitizeText` runs it): text without `<`
/// comes back as it is.
pub fn purify(text: &str) -> String {
    if !text.contains('<') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    serialize(&filter(parse(text)), &mut out);
    out
}

/// A run of label text in one style.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    /// The text.
    pub text: String,
    /// Bold and italic flags.
    pub style: Style,
}

/// The lines of a label's HTML as the generator's measurer reads them: white space collapsed
/// and trimmed at the ends of lines, a trailing break opening no line, and no lines for a
/// label without text or breaks.
pub fn lines(html: &str) -> Vec<Vec<Run>> {
    let nodes = parse(html);
    let mut raw: Vec<Vec<Run>> = vec![Vec::new()];
    let mut breaks = false;
    walk(&nodes, Style::NONE, &mut raw, &mut breaks);
    let mut out: Vec<Vec<Run>> = raw
        .into_iter()
        .map(|runs| {
            let mut res: Vec<Run> = Vec::new();
            let mut space = true;
            for r in runs {
                let mut t = String::new();
                for c in r.text.chars() {
                    if is_space(c) {
                        if !space {
                            t.push(' ');
                        }
                        space = true;
                    } else {
                        t.push(c);
                        space = false;
                    }
                }
                if !t.is_empty() {
                    res.push(Run {
                        text: t,
                        style: r.style,
                    });
                }
            }
            while let Some(last) = res.last_mut() {
                if !last.text.ends_with(' ') {
                    break;
                }
                last.text.pop();
                if last.text.is_empty() {
                    res.pop();
                } else {
                    break;
                }
            }
            res
        })
        .collect();
    if out.len() > 1 && out.last().is_some_and(Vec::is_empty) {
        out.pop();
    }
    if out.len() == 1 && out[0].is_empty() && !breaks {
        out.clear();
    }
    out
}

fn walk(nodes: &[Node], style: Style, lines: &mut Vec<Vec<Run>>, breaks: &mut bool) {
    for n in nodes {
        match n {
            Node::Text(t) => lines.last_mut().expect("one line").push(Run {
                text: t.clone(),
                style,
            }),
            Node::Element { tag, children, .. } => {
                let tag = tag.as_str();
                if tag == "br" {
                    *breaks = true;
                    lines.push(Vec::new());
                    continue;
                }
                if tag == "style" || tag == "script" {
                    continue;
                }
                let mut s = style;
                if tag == "b" || tag == "strong" {
                    s = s | Style::BOLD;
                }
                if tag == "i" || tag == "em" {
                    s = s | Style::ITALIC;
                }
                let block = tag == "p" || tag == "div";
                if block && !lines.last().expect("one line").is_empty() {
                    lines.push(Vec::new());
                }
                walk(children, s, lines, breaks);
                if block && !lines.last().expect("one line").is_empty() {
                    lines.push(Vec::new());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn purifies_as_dompurify() {
        for (src, want) in [
            ("plain & simple", "plain & simple"),
            ("a<br/>b", "a<br>b"),
            ("a <b>x</b> & y", "a <b>x</b> &amp; y"),
            ("<script>x</script>y", "y"),
            ("a<b", "a"),
            ("x&amp;y<br>", "x&amp;y<br>"),
            ("<i style='color:red'>z</i>", "<i style=\"color:red\">z</i>"),
            ("a<br>b&nbsp;c\u{a0}d", "a<br>b&nbsp;c&nbsp;d"),
            ("1 < 2", "1 &lt; 2"),
            ("a <B>x</B>", "a <b>x</b>"),
            ("<b>unclosed", "<b>unclosed</b>"),
            ("x<!-- c -->y", "xy"),
            ("<img src=x onerror=1>t", "<img src=\"x\">t"),
            ("a > b <br/>", "a &gt; b <br>"),
            ("<style>s</style>t", "t"),
        ] {
            assert_eq!(purify(src), want, "{src}");
        }
    }

    #[test]
    fn reads_lines() {
        let l = lines("<p>a  <b>b</b><br />c </p>");
        assert_eq!(l.len(), 2);
        assert_eq!(l[0][0].text, "a ");
        assert_eq!(l[0][1].style, Style::BOLD);
        assert_eq!(l[1][0].text, "c");
        assert!(lines("").is_empty());
        assert_eq!(lines("<p>a<br /></p>").len(), 1);
        assert_eq!(lines("<br>").len(), 1);
    }
}
