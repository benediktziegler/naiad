// Ported from @mermaid-js/core 13.0.0-alpha.1, `src/preprocess/{preprocess,frontmatter,
// directives,diagram-start}.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Preprocessing: find the front matter and the `%%{…}%%` directives without rewriting the
//! source. Every range is a byte offset into the original text.
//!
//! Not ported yet: directive arguments, `displayMode`, and applying `config` from either to
//! the render.

use crate::error::{Diagnostic, Range};
use crate::yaml::{YamlMap, YamlValue, get, parse_yaml_range};

/// The front matter block.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FrontMatter {
    /// The whole block, fences included.
    pub range: Range,
    /// The YAML between the fences.
    pub yaml_range: Range,
    /// `title:`, when set and truthy, as JavaScript's `String()` writes it.
    pub title: Option<String>,
    /// `config:`, when it is a mapping. naiad does not apply it yet.
    pub config: Option<YamlMap>,
}

/// A `%%{name: args}%%` directive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Directive {
    /// The word after `%%{`.
    pub name: String,
    /// The directive, `%%{` to `}%%`.
    pub range: Range,
}

/// What [`preprocess`] found.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Preprocessed {
    /// Where the diagram text starts: after the front matter, or 0.
    pub body_start: usize,
    /// The front matter, if any.
    pub front_matter: Option<FrontMatter>,
    /// Directives after the front matter, in source order.
    pub directives: Vec<Directive>,
    /// Problems found.
    pub diagnostics: Vec<Diagnostic>,
}

/// White space as JavaScript's `\s` sees it.
pub fn is_space(c: char) -> bool {
    matches!(c, '\t'..='\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
}

/// JavaScript `String.prototype.trim`.
pub fn js_trim(s: &str) -> &str {
    s.trim_matches(is_space)
}

fn is_hspace(c: char) -> bool {
    c != '\n' && c != '\r' && is_space(c)
}

/// Length of the line break at `at`: 2 for CRLF, 1 for LF or CR, else 0.
pub fn newline_at(src: &str, at: usize) -> usize {
    match src.as_bytes().get(at) {
        Some(b'\n') => 1,
        Some(b'\r') if src.as_bytes().get(at + 1) == Some(&b'\n') => 2,
        Some(b'\r') => 1,
        _ => 0,
    }
}

/// The offset of the next line break at or after `at`, or the end.
pub fn line_end(src: &str, at: usize) -> usize {
    src[at..].find(['\n', '\r']).map_or(src.len(), |i| at + i)
}

fn hspace(src: &str, at: usize) -> usize {
    src[at..]
        .char_indices()
        .find(|(_, c)| !is_hspace(*c))
        .map_or(src.len(), |(i, _)| at + i)
}

fn is_fence(src: &str, start: usize, end: usize, indent: &str) -> bool {
    let Some(rest) = src[start..].strip_prefix(indent) else {
        return false;
    };
    rest.starts_with("---") && hspace(src, start + indent.len() + 3) == end
}

/// Preprocess one diagram source. Linear in its length; never fails.
pub fn preprocess(src: &str) -> Preprocessed {
    let mut diagnostics = Vec::new();
    let (body_start, front_matter) = scan_front_matter(src, &mut diagnostics);
    let directives = scan_directives(src, body_start, &mut diagnostics);
    Preprocessed {
        body_start,
        front_matter,
        directives,
        diagnostics,
    }
}

fn scan_front_matter(src: &str, diagnostics: &mut Vec<Diagnostic>) -> (usize, Option<FrontMatter>) {
    // The opening fence is on the first non-blank line.
    let mut line_start = 0;
    loop {
        let first = hspace(src, line_start);
        let nl = newline_at(src, first);
        if nl == 0 {
            break;
        }
        line_start = first + nl;
    }
    let dash = hspace(src, line_start);
    let open_end = line_end(src, dash);
    let indent = &src[line_start..dash];
    if !is_fence(src, line_start, open_end, indent) {
        return (0, None);
    }
    let yaml_start = open_end + newline_at(src, open_end);
    let mut at = yaml_start;
    while at < src.len() {
        let end = line_end(src, at);
        if is_fence(src, at, end, indent) {
            let body_start = end + newline_at(src, end);
            let mut yaml_end = at;
            if yaml_end > yaml_start && src.as_bytes()[yaml_end - 1] == b'\n' {
                yaml_end -= 1;
            }
            if yaml_end > yaml_start && src.as_bytes()[yaml_end - 1] == b'\r' {
                yaml_end -= 1;
            }
            let fm = interpret(
                src,
                Range::new(line_start, body_start),
                Range::new(yaml_start, yaml_end),
                indent,
                diagnostics,
            );
            return (body_start, Some(fm));
        }
        if end >= src.len() {
            break;
        }
        at = end + newline_at(src, end);
    }
    let more = if indent.is_empty() {
        ""
    } else {
        "the same indent and "
    };
    diagnostics.push(Diagnostic::error(
        "UNCLOSED_FRONT_MATTER",
        format!("The front matter is never closed. Add a line with {more}`---` after it."),
        Range::new(src.len(), src.len()),
    ));
    (src.len(), None)
}

/// Reads the front matter's YAML: its diagnostics, `title` and `config`.
fn interpret(
    src: &str,
    range: Range,
    yaml_range: Range,
    indent: &str,
    diagnostics: &mut Vec<Diagnostic>,
) -> FrontMatter {
    let yaml = parse_yaml_range(src, yaml_range.start, yaml_range.end, indent);
    diagnostics.extend(yaml.diagnostics);
    let mut fm = FrontMatter {
        range,
        yaml_range,
        title: None,
        config: None,
    };
    let map = match &yaml.value {
        YamlValue::Null => return fm,
        YamlValue::Map(map) => map,
        _ => {
            diagnostics.push(Diagnostic::warning(
                "FRONT_MATTER_NOT_A_MAPPING",
                "The front matter should be a YAML mapping such as `title: …`; it was ignored.",
                yaml_range,
            ));
            return fm;
        }
    };
    // v12 keeps `title` only when truthy, as a string.
    if let Some(title) = get(map, "title").filter(|t| t.truthy()) {
        fm.title = Some(js_string(title));
    }
    match get(map, "config") {
        None | Some(YamlValue::Null) => {}
        Some(YamlValue::Map(config)) => fm.config = Some(config.clone()),
        Some(_) => diagnostics.push(Diagnostic::warning(
            "FRONT_MATTER_CONFIG",
            "The front matter `config` should be a mapping of config keys; it was ignored.",
            yaml_range,
        )),
    }
    fm
}

/// JavaScript's `String(value)` for a YAML value.
fn js_string(value: &YamlValue) -> String {
    match value {
        YamlValue::Null => "null".into(),
        YamlValue::Bool(b) => b.to_string(),
        YamlValue::Number(n) => crate::jsnum::to_string(*n),
        YamlValue::String(s) => s.clone(),
        // `Array.prototype.join`: `null` items are empty.
        YamlValue::Seq(items) => items
            .iter()
            .map(|v| match v {
                YamlValue::Null => String::new(),
                v => js_string(v),
            })
            .collect::<Vec<_>>()
            .join(","),
        YamlValue::Map(_) => "[object Object]".into(),
    }
}

fn is_json_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r')
}

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

fn scan_directives(src: &str, from: usize, diagnostics: &mut Vec<Diagnostic>) -> Vec<Directive> {
    let b = src.as_bytes();
    let find = |pat: &str, at: usize| src.get(at..).and_then(|s| s.find(pat)).map(|i| at + i);
    let mut out = Vec::new();
    let mut at = find("%%{", from);
    while let Some(open) = at {
        let close = find("}%%", open + 3);
        let content_end = close.unwrap_or_else(|| line_end(src, open));
        let mut i = open + 3;
        while i < content_end && is_json_space(b[i]) {
            i += 1;
        }
        let name_start = i;
        while i < content_end && is_word(b[i]) {
            i += 1;
        }
        if name_start == i {
            at = find("%%{", open + 3);
            continue;
        }
        let name = src[name_start..i].to_owned();
        match close {
            Some(close) => {
                out.push(Directive {
                    name,
                    range: Range::new(open, close + 3),
                });
                at = find("%%{", close + 3);
            }
            None => {
                diagnostics.push(Diagnostic::error(
                    "UNCLOSED_DIRECTIVE",
                    "This directive is never closed. Add `}%%` after it.",
                    Range::new(open, open + 3),
                ));
                out.push(Directive {
                    name,
                    range: Range::new(open, content_end),
                });
                at = find("%%{", content_end);
            }
        }
    }
    out
}

/// Skip white space and `%%` comments. A `%%{` stops the skip only where a directive starts.
fn skip_trivia(src: &str, from: usize, directive_at: &[usize]) -> usize {
    let mut i = from;
    loop {
        i = src[i..]
            .char_indices()
            .find(|(_, c)| !is_space(*c))
            .map_or(src.len(), |(k, _)| i + k);
        let rest = &src[i..];
        if !rest.starts_with("%%") || (rest[2..].starts_with('{') && directive_at.contains(&i)) {
            return i;
        }
        match rest.find('\n') {
            Some(k) => i += k,
            None => return src.len(),
        }
    }
}

/// Offset of the diagram keyword: after front matter, directives, `%%` comments and white
/// space.
pub fn diagram_start(src: &str, pre: &Preprocessed) -> usize {
    let starts: Vec<usize> = pre.directives.iter().map(|d| d.range.start).collect();
    let mut i = skip_trivia(src, pre.body_start, &starts);
    for d in &pre.directives {
        if d.range.end <= i {
            continue;
        }
        if d.range.start > i {
            break;
        }
        i = skip_trivia(src, d.range.end, &starts);
    }
    i
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn front_matter_reads_yaml() {
        let pre = preprocess("---\ntitle: >\n  folded\n  title\nconfig:\n  pie: {}\n---\npie");
        let fm = pre.front_matter.unwrap();
        assert_eq!(fm.title.as_deref(), Some("folded title\n"));
        assert_eq!(fm.config.unwrap()[0].0, "pie");
        let pre = preprocess("---\ntitle: 'Pets' # a comment\n---\npie");
        assert_eq!(pre.front_matter.unwrap().title.as_deref(), Some("Pets"));
        let pre = preprocess("---\ntitle: 12\nconfig: 3\n---\npie");
        assert_eq!(pre.front_matter.unwrap().title.as_deref(), Some("12"));
        assert_eq!(pre.diagnostics[0].code, "FRONT_MATTER_CONFIG");
        let pre = preprocess("---\n- a\n---\npie");
        assert_eq!(pre.diagnostics[0].code, "FRONT_MATTER_NOT_A_MAPPING");
    }

    #[test]
    fn front_matter_title_and_start() {
        let src = "---\ntitle: \"Pets\"\n---\n%%{init: {}}%%\n%% hi\n  pie\n";
        let pre = preprocess(src);
        assert_eq!(
            pre.front_matter.as_ref().unwrap().title.as_deref(),
            Some("Pets")
        );
        assert_eq!(pre.directives.len(), 1);
        assert!(src[diagram_start(src, &pre)..].starts_with("pie"));
    }

    #[test]
    fn unclosed_front_matter_swallows_the_body() {
        let pre = preprocess("---\ntitle: x\npie");
        assert_eq!(pre.body_start, 16);
        assert_eq!(pre.diagnostics[0].code, "UNCLOSED_FRONT_MATTER");
    }
}
