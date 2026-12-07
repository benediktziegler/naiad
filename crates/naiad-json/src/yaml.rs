// Ported from @mermaid-js/diagram-json 13.0.0-beta.5, `src/parser/yaml.ts` and
// `src/parser/yaml-build.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! YAML diagrams (spec #1626, D868): a `yaml` or `yaml-beta` header, statement lines, then one
//! YAML document, drawn as the JSON diagram draws its value. The header is scanned by hand, the
//! body is sliced at its `---` and `...` markers, read by [`crate::yaml_reader`] and built into
//! the JSON model: an `*alias` becomes an alias value that points at its anchor's value, and a
//! literal block scalar (`|`) a multiline string.

use std::collections::HashMap;

use naiad_core::Severity;

use crate::model::{JsonValue, Member, Span, ValueKind};
use crate::parser::{Diag, JSON_DUPLICATE_KEY, JSON_PARSE};
use crate::path::{ROOT_PATH, index_path, key_path};
use crate::yaml_reader::{
    Node, NodeId, NodeKind, Scalar, ScalarStyle, YamlDocument, line_end, newline_at,
    parse_yaml_document,
};

const YAML_SYNTAX: &str = "YAML_SYNTAX";
const EMPTY_BODY: &str = "Invalid YAML: expected a YAML value, got the end of the text.";
const NO_TAG: &str = "Invalid YAML: tags (`!`) are not supported.";
const NO_COMPLEX_KEY: &str = "Invalid YAML: complex (`?`) mapping keys are not supported.";
const SECOND_DOC: &str = "Invalid YAML: a YAML diagram holds a single document.";
const INLINE_DOC_START: &str =
    "Invalid YAML: start the YAML document on the next line after `---`.";
const INLINE_DOC_END: &str = "Invalid YAML: unexpected content after `...`.";

const SP: u16 = 0x20;
const TAB: u16 = 0x09;

fn error(code: &'static str, message: &str, range: Span) -> Diag {
    Diag {
        code,
        message: message.to_owned(),
        severity: Severity::Error,
        range,
    }
}

fn is_blank(c: u16) -> bool {
    c == SP || c == TAB
}

fn js_space(c: u16) -> bool {
    naiad_core::parser_kit::is_space(u32::from(c))
}

fn percent2(src: &[u16], i: usize) -> bool {
    src.get(i) == Some(&0x25) && src.get(i + 1) == Some(&0x25)
}

fn js_trim(s: &[u16]) -> &[u16] {
    let a = s.iter().position(|&c| !js_space(c)).unwrap_or(s.len());
    let b = s.iter().rposition(|&c| !js_space(c)).map_or(a, |k| k + 1);
    &s[a..b.max(a)]
}

fn starts(s: &[u16], lit: &str) -> bool {
    naiad_core::parser_kit::starts_with(s, 0, lit)
}

// ---- the header ------------------------------------------------------------------------------

/// The header as scanned: its range, where the body starts, and its error, if any.
pub(crate) struct Header {
    pub range: Span,
    pub error: Option<Diag>,
}

fn skip_directives(pos: usize, directive_end: &HashMap<usize, usize>) -> usize {
    let mut cur = pos;
    while let Some(&end) = directive_end.get(&cur) {
        cur = end;
    }
    cur
}

/// Scans the header at `start` (where the diagram starts), skipping directives inside it.
pub(crate) fn scan_header(
    src: &[u16],
    start: usize,
    directive_end: &HashMap<usize, usize>,
) -> Header {
    // `readHeaderWord`
    let mut pos = start;
    let mut end = start;
    let mut word: Vec<u16> = Vec::new();
    while pos < src.len() {
        let next = skip_directives(pos, directive_end);
        if next != pos {
            pos = next;
            continue;
        }
        let c = src[pos];
        if is_blank(c) || newline_at(src, pos) > 0 || percent2(src, pos) {
            break;
        }
        word.push(c);
        pos += 1;
        end = pos;
    }
    // `skipHeaderBlanks`
    let mut tail = pos;
    while tail < src.len() {
        let next = skip_directives(tail, directive_end);
        if next != tail {
            tail = next;
            continue;
        }
        if !is_blank(src[tail]) {
            break;
        }
        tail += 1;
    }
    let has_trailing = tail < src.len() && newline_at(src, tail) == 0 && !percent2(src, tail);
    let eol = if percent2(src, tail) || has_trailing {
        line_end(src, tail)
    } else {
        tail
    };
    let header_word = starts(&word, "yaml")
        && (word.len() == 4
            || (word.len() == 9 && naiad_core::parser_kit::starts_with(&word, 4, "-beta")));
    let error = if !header_word {
        Some(error(
            YAML_SYNTAX,
            "Invalid YAML: expected `yaml` or `yaml-beta`.",
            (start, end),
        ))
    } else if has_trailing {
        Some(error(
            YAML_SYNTAX,
            "Invalid YAML: the header stands alone on its line; start the YAML document on the \
             next line.",
            (tail, eol),
        ))
    } else {
        None
    };
    Header {
        range: (start, end),
        error,
    }
}

// ---- the body slice --------------------------------------------------------------------------

struct Line {
    start: usize,
    end: usize,
    text: Vec<u16>,
}

fn collect_lines(src: &[u16], from: usize) -> Vec<Line> {
    let mut out = Vec::new();
    let mut pos = from;
    while pos < src.len() {
        let end = line_end(src, pos);
        out.push(Line {
            start: pos,
            end,
            text: src[pos..end].to_vec(),
        });
        let nl = newline_at(src, end);
        if nl == 0 {
            break;
        }
        pos = end + nl;
    }
    out
}

fn next_content_line(lines: &[Line], from: usize) -> Option<usize> {
    (from..lines.len()).find(|&i| {
        let t = js_trim(&lines[i].text);
        !t.is_empty() && t[0] != u16::from(b'#')
    })
}

fn leading_spaces(text: &[u16]) -> usize {
    text.iter().take_while(|&&c| c == SP).count()
}

fn first_non_space(text: &[u16]) -> usize {
    text.iter().take_while(|&&c| is_blank(c)).count()
}

fn unindent(text: &[u16], indent: usize) -> &[u16] {
    // The indent is spaces only.
    if indent > 0 && leading_spaces(text) >= indent {
        &text[indent..]
    } else {
        text
    }
}

/// `^---(?:\s|$)` (`dots`: `^\.\.\.(?:\s|$)`).
fn marker(text: &[u16], dots: bool) -> bool {
    starts(text, if dots { "..." } else { "---" }) && text.get(3).is_none_or(|&c| js_space(c))
}

/// `^---(?:\s+(?:#.*)?)?$` (`dots`: with `...`).
fn standalone(text: &[u16], dots: bool) -> bool {
    if !starts(text, if dots { "..." } else { "---" }) {
        return false;
    }
    let rest = &text[3..];
    let k = rest.iter().take_while(|&&c| js_space(c)).count();
    if k == rest.len() {
        return true;
    }
    k > 0
        && rest[k] == u16::from(b'#')
        && !rest[k..]
            .iter()
            .any(|&c| matches!(c, 0x0a | 0x0d | 0x2028 | 0x2029))
}

fn inline_marker_error(line: &Line, at: usize, message: &str) -> Diag {
    let after = at + 3 + first_non_space(&line.text[(at + 3 - line.start).min(line.text.len())..]);
    error(YAML_SYNTAX, message, (after, line.end))
}

fn after_doc_end_error(lines: &[Line], from: usize) -> Option<Diag> {
    let after = next_content_line(lines, from)?;
    let next_at = lines[after].start + first_non_space(&lines[after].text);
    Some(error(YAML_SYNTAX, SECOND_DOC, (next_at, lines[after].end)))
}

enum Step {
    Empty,
    Stop { end: usize, error: Option<Diag> },
    Error(Diag),
}

fn check_doc_end_line(
    lines: &[Line],
    i: usize,
    content: usize,
    indent: usize,
    text: &[u16],
) -> Step {
    let line = &lines[i];
    if !standalone(text, true) {
        let at = line.start + indent;
        return Step::Stop {
            end: line.start,
            error: Some(inline_marker_error(line, at, INLINE_DOC_END)),
        };
    }
    let after = after_doc_end_error(lines, i + 1);
    if i == content && after.is_none() {
        return Step::Empty;
    }
    Step::Stop {
        end: line.start,
        error: after,
    }
}

fn check_marker(lines: &[Line], i: usize, content: usize, indent: usize) -> Option<Step> {
    let line = &lines[i];
    let text = unindent(&line.text, indent);
    let at = line.start + indent;
    if marker(text, false) {
        return Some(Step::Error(error(YAML_SYNTAX, SECOND_DOC, (at, at + 3))));
    }
    marker(text, true).then(|| check_doc_end_line(lines, i, content, indent, text))
}

fn check_body_line(
    lines: &[Line],
    i: usize,
    content: usize,
    indent: usize,
    marker_indent: usize,
) -> Option<Step> {
    let line = &lines[i];
    let trimmed = js_trim(&line.text);
    if trimmed.is_empty() || trimmed[0] == u16::from(b'#') {
        return None;
    }
    if indent > 0 && leading_spaces(&line.text) < indent {
        if marker_indent < indent
            && leading_spaces(&line.text) >= marker_indent
            && let Some(step) = check_marker(lines, i, content, marker_indent)
        {
            return Some(step);
        }
        let at = line.start + first_non_space(&line.text);
        return Some(Step::Error(error(
            YAML_SYNTAX,
            "Invalid YAML: bad indentation of a mapping entry.",
            (at, at + 1),
        )));
    }
    check_marker(lines, i, content, indent)
}

/// The body's end and its first marker error, or `None` when it is empty.
fn scan_body_markers(
    lines: &[Line],
    content: usize,
    indent: usize,
    marker_indent: usize,
    src_len: usize,
) -> Option<(usize, Option<Diag>)> {
    let mut err: Option<Diag> = None;
    for i in content..lines.len() {
        let Some(step) = check_body_line(lines, i, content, indent, marker_indent) else {
            continue;
        };
        match step {
            Step::Empty => return None,
            Step::Stop { end, error } => {
                if err.is_none() {
                    err = error;
                }
                return Some((end, err));
            }
            Step::Error(e) => {
                if err.is_none() {
                    err = Some(e);
                }
            }
        }
    }
    Some((src_len, err))
}

/// The YAML document's slice of the source.
struct Slice {
    lines: Vec<Line>,
    content: usize,
    start: usize,
    end: usize,
    /// The common indent (spaces) of the document's lines.
    indent: usize,
    error: Option<Diag>,
}

fn prepare_body(src: &[u16], body_start: usize) -> Option<Slice> {
    let lines = collect_lines(src, body_start);
    let first = next_content_line(&lines, 0)?;
    let marker_indent = leading_spaces(&lines[first].text);
    let first_line = &lines[first];
    let first_text = unindent(&first_line.text, marker_indent);
    let first_at = first_line.start + marker_indent;
    // `inspectFirstLine`
    let mut content = first;
    let mut first_error = None;
    if standalone(first_text, false) {
        content = next_content_line(&lines, first + 1)?;
    } else if marker(first_text, false) {
        first_error = Some(inline_marker_error(first_line, first_at, INLINE_DOC_START));
    } else if standalone(first_text, true) {
        first_error = Some(after_doc_end_error(&lines, first + 1)?);
    } else if marker(first_text, true) {
        first_error = Some(inline_marker_error(first_line, first_at, INLINE_DOC_END));
    }
    if let Some(error) = first_error {
        let start = lines[first].start;
        return Some(Slice {
            lines,
            content: first,
            start,
            end: start,
            indent: marker_indent,
            error: Some(error),
        });
    }
    let indent = leading_spaces(&lines[content].text);
    let (end, error) = scan_body_markers(&lines, content, indent, marker_indent, src.len())?;
    let start = lines[content].start;
    Some(Slice {
        lines,
        content,
        start,
        end,
        indent,
        error,
    })
}

// ---- picking the error -----------------------------------------------------------------------

fn is_complex_question(src: &[u16], range: Span) -> bool {
    let raw = &src[range.0..range.1.min(src.len())];
    if raw.first() != Some(&u16::from(b'?')) {
        return false;
    }
    if raw.len() == 1 {
        src.get(range.1) != Some(&u16::from(b':'))
    } else {
        js_space(raw[1])
    }
}

fn complex_key_error(start: usize) -> Diag {
    error(YAML_SYNTAX, NO_COMPLEX_KEY, (start, start + 1))
}

fn find_ast_complex_key(doc: &YamlDocument, node: NodeId, src: &[u16]) -> Option<Diag> {
    let n: &Node = &doc.nodes[node];
    match &n.kind {
        NodeKind::Alias { .. } => None,
        NodeKind::Scalar { style, .. } => (*style == ScalarStyle::Plain
            && is_complex_question(src, n.range))
        .then(|| complex_key_error(n.range.0)),
        NodeKind::Seq { items } => items
            .iter()
            .find_map(|&item| find_ast_complex_key(doc, item, src)),
        NodeKind::Map { pairs } => pairs.iter().find_map(|pair| {
            if is_complex_question(src, pair.key_range) {
                return Some(complex_key_error(pair.key_range.0));
            }
            pair.value.and_then(|v| find_ast_complex_key(doc, v, src))
        }),
    }
}

fn quoted_escape_step(text: &[u16], i: usize, q: u16) -> usize {
    if q == u16::from(b'"') && text[i] == u16::from(b'\\') {
        return 2;
    }
    if q == u16::from(b'\'') && text[i] == q && text.get(i + 1) == Some(&q) {
        return 2;
    }
    0
}

fn colon_after_quoted_key(text: &[u16], from: usize) -> Option<usize> {
    let q = text[from];
    let mut i = from + 1;
    while i < text.len() {
        let step = quoted_escape_step(text, i, q);
        if step > 0 {
            i += step;
            continue;
        }
        let c = text[i];
        i += 1;
        if c == q {
            break;
        }
    }
    while i < text.len() && is_blank(text[i]) {
        i += 1;
    }
    (text.get(i) == Some(&u16::from(b':'))).then_some(i)
}

fn colon_after_plain_key(text: &[u16], from: usize) -> Option<usize> {
    let mut i = from;
    while i < text.len() {
        let c = text[i];
        if c == u16::from(b':') && (i + 1 >= text.len() || is_blank(text[i + 1])) {
            return Some(i);
        }
        if c == u16::from(b'#') && (i == from || is_blank(text[i - 1])) {
            return None;
        }
        i += 1;
    }
    None
}

fn value_start_after_colon(text: &[u16], from: usize) -> Option<usize> {
    let colon = if matches!(text.get(from), Some(0x22 | 0x27)) {
        colon_after_quoted_key(text, from)
    } else {
        colon_after_plain_key(text, from)
    }?;
    let mut i = colon + 1;
    if i < text.len() && !is_blank(text[i]) {
        return None;
    }
    while i < text.len() && is_blank(text[i]) {
        i += 1;
    }
    (i < text.len()).then_some(i)
}

fn indicator_on_line(line: &Line, indent: usize) -> Option<Diag> {
    let text = unindent(&line.text, indent);
    let base = line.start + (line.text.len() - text.len());
    let mut k = first_non_space(text);
    while text.get(k) == Some(&u16::from(b'-')) && (k + 1 == text.len() || is_blank(text[k + 1])) {
        k += 1;
        while k < text.len() && is_blank(text[k]) {
            k += 1;
        }
    }
    let check = |at: usize| -> Option<Diag> {
        let c = text.get(at).copied();
        if c == Some(u16::from(b'?'))
            && (at + 1 == text.len() || is_blank(text[at + 1]) || text[at + 1] == u16::from(b'#'))
        {
            return Some(error(
                YAML_SYNTAX,
                NO_COMPLEX_KEY,
                (base + at, base + at + 1),
            ));
        }
        if c == Some(u16::from(b'!')) {
            return Some(error(YAML_SYNTAX, NO_TAG, (base + at, base + at + 1)));
        }
        None
    };
    if let Some(d) = check(k) {
        return Some(d);
    }
    value_start_after_colon(text, k).and_then(check)
}

enum Candidate {
    Skip,
    Stop,
    Hit(Diag),
}

fn check_indicator_candidate(
    line: &Line,
    indent: usize,
    is_err_line: bool,
    err_indent: usize,
) -> Candidate {
    let text = unindent(&line.text, indent);
    let trimmed = js_trim(text);
    if trimmed.is_empty() || trimmed[0] == u16::from(b'#') {
        return Candidate::Skip;
    }
    let line_indent = leading_spaces(text);
    if !is_err_line && line_indent > err_indent {
        return Candidate::Skip;
    }
    if let Some(hit) = indicator_on_line(line, indent)
        && (is_err_line || line_indent < err_indent || hit.message == NO_COMPLEX_KEY)
    {
        return Candidate::Hit(hit);
    }
    // `/^-\s/`
    let dash = trimmed.len() > 1 && trimmed[0] == u16::from(b'-') && js_space(trimmed[1]);
    if !is_err_line && (line_indent < err_indent || dash) {
        Candidate::Stop
    } else {
        Candidate::Skip
    }
}

/// A `?` complex key or a `!` tag on or before the error's line, which js-yaml would have
/// reported first.
fn indicator_before_error(slice: &Slice, err: &Diag) -> Option<Diag> {
    if !err.message.contains("bad indentation of a mapping entry")
        && !err.message.contains("tags, anchors")
    {
        return None;
    }
    let err_idx = (slice.content..slice.lines.len())
        .take_while(|&i| slice.lines[i].start <= err.range.0)
        .last()?;
    let err_indent = leading_spaces(unindent(&slice.lines[err_idx].text, slice.indent));
    for i in (slice.content..=err_idx).rev() {
        match check_indicator_candidate(&slice.lines[i], slice.indent, i == err_idx, err_indent) {
            Candidate::Skip => {}
            Candidate::Stop => break,
            Candidate::Hit(d) => return Some(d),
        }
    }
    None
}

fn earliest(candidates: Vec<Option<Diag>>) -> Option<Diag> {
    let mut best: Option<Diag> = None;
    for d in candidates.into_iter().flatten() {
        if best.as_ref().is_none_or(|b| d.range.0 < b.range.0) {
            best = Some(d);
        }
    }
    best
}

fn reader_diag(d: &crate::yaml_reader::YamlDiagnostic) -> Diag {
    Diag {
        code: d.code,
        message: d.message.clone(),
        severity: d.severity,
        range: d.range,
    }
}

fn pick_body_error(src: &[u16], slice: &mut Slice, doc: &YamlDocument) -> Option<Diag> {
    let yaml_err = earliest(
        doc.diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .map(|d| Some(reader_diag(d)))
            .collect(),
    );
    let snapped = yaml_err
        .as_ref()
        .and_then(|e| indicator_before_error(slice, e));
    let ast_question = doc.root.and_then(|r| find_ast_complex_key(doc, r, src));
    earliest(vec![slice.error.take(), snapped.or(yaml_err), ast_question])
}

/// Reads the YAML body from `body_start`: its diagnostics go to `diags`, and its value is
/// returned when the body has no error.
pub(crate) fn parse_yaml_body(
    src: &[u16],
    body_start: usize,
    diags: &mut Vec<Diag>,
) -> Option<JsonValue> {
    let Some(mut slice) = prepare_body(src, body_start) else {
        diags.push(error(JSON_PARSE, EMPTY_BODY, (src.len(), src.len())));
        return None;
    };
    let indent = vec![SP; slice.indent];
    let doc = parse_yaml_document(src, slice.start, slice.end, &indent);
    if let Some(error) = pick_body_error(src, &mut slice, &doc) {
        diags.push(error);
        return None;
    }
    for d in &doc.diagnostics {
        if d.code != "YAML_DUPLICATE_KEY" {
            diags.push(reader_diag(d));
        }
    }
    let Some(root) = doc.root else {
        diags.push(error(JSON_PARSE, EMPTY_BODY, (src.len(), src.len())));
        return None;
    };
    let mut b = Builder {
        src,
        doc: &doc,
        built: HashMap::new(),
        diags,
    };
    let value = b.node(root, ROOT_PATH.into(), ROOT_PATH.into());
    diags.sort_by_key(|d| d.range.0);
    Some(value)
}

// ---- building the model (yaml-build.ts) ------------------------------------------------------

struct Builder<'a, 'd> {
    src: &'a [u16],
    doc: &'a YamlDocument,
    /// The AST id each node was built at.
    built: HashMap<NodeId, String>,
    diags: &'d mut Vec<Diag>,
}

impl Builder<'_, '_> {
    fn scalar(&self, id: NodeId, path: String, ast: String) -> JsonValue {
        let node = &self.doc.nodes[id];
        let NodeKind::Scalar { value, style } = &node.kind else {
            unreachable!("a scalar node")
        };
        let range = node.range;
        let kind = match value {
            Scalar::Null => ValueKind::Null,
            Scalar::Bool(b) => ValueKind::Boolean(*b),
            Scalar::Number(n) => {
                let text = js_trim(&self.src[range.0..range.1]);
                let text = if text.is_empty() {
                    naiad_core::jsnum::to_string(*n)
                } else {
                    String::from_utf16_lossy(text)
                };
                ValueKind::Number(text)
            }
            Scalar::String(s) => ValueKind::String(s.clone(), *style == ScalarStyle::Literal),
        };
        JsonValue {
            path,
            ast,
            range,
            kind,
        }
    }

    fn node(&mut self, id: NodeId, path: String, ast: String) -> JsonValue {
        let doc = self.doc;
        let node = &doc.nodes[id];
        match &node.kind {
            NodeKind::Alias { name, target } => self.alias(id, name, *target, path, ast),
            NodeKind::Scalar { .. } => {
                self.built.insert(id, ast.clone());
                self.scalar(id, path, ast)
            }
            NodeKind::Seq { items } => {
                self.built.insert(id, ast.clone());
                let items = items
                    .iter()
                    .enumerate()
                    .map(|(i, &item)| self.node(item, index_path(&path, i), index_path(&ast, i)))
                    .collect();
                JsonValue {
                    path,
                    ast,
                    range: node.range,
                    kind: ValueKind::Array(items),
                }
            }
            NodeKind::Map { pairs } => {
                self.built.insert(id, ast.clone());
                let mut members = Vec::new();
                let mut seen: HashMap<&[u16], usize> = HashMap::new();
                for pair in pairs {
                    let Some(value) = pair.value else { continue };
                    let n = seen.get(pair.key.as_slice()).copied().unwrap_or(0) + 1;
                    seen.insert(&pair.key, n);
                    if n > 1 {
                        self.diags.push(Diag {
                            code: JSON_DUPLICATE_KEY,
                            message: format!(
                                "The key \"{}\" is used more than once; every row is drawn.",
                                String::from_utf16_lossy(&pair.key)
                            ),
                            severity: Severity::Warning,
                            range: pair.key_range,
                        });
                    }
                    let child_path = key_path(&path, &pair.key);
                    let id = key_path(&ast, &pair.key);
                    let child_ast = if n == 1 { id } else { format!("{id}@{n}") };
                    let value = self.node(value, child_path, child_ast);
                    members.push(Member {
                        key: pair.key.clone(),
                        key_range: pair.key_range,
                        value,
                    });
                }
                JsonValue {
                    path,
                    ast,
                    range: node.range,
                    kind: ValueKind::Object(members),
                }
            }
        }
    }

    fn alias(
        &mut self,
        id: NodeId,
        name: &[u16],
        target: NodeId,
        path: String,
        ast: String,
    ) -> JsonValue {
        let range = self.doc.nodes[id].range;
        if matches!(self.doc.nodes[target].kind, NodeKind::Scalar { .. }) {
            let target_ast = self
                .built
                .get(&target)
                .cloned()
                .unwrap_or_else(|| ast.clone());
            let scalar = self.scalar(target, path.clone(), target_ast.clone());
            return JsonValue {
                path,
                ast,
                range,
                kind: ValueKind::Alias {
                    name: name.to_vec(),
                    target: target_ast,
                    scalar: Some(Box::new(scalar)),
                },
            };
        }
        let Some(target_ast) = self.built.get(&target).cloned() else {
            return self.node(target, path, ast);
        };
        JsonValue {
            path,
            ast,
            range,
            kind: ValueKind::Alias {
                name: name.to_vec(),
                target: target_ast,
                scalar: None,
            },
        }
    }
}
