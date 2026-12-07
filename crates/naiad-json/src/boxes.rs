// Ported from @mermaid-js/diagram-json 13.0.0-beta.5, `src/layout/boxes.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! From the model to what is drawn (D793): boxes of rows. A box is an object or an array; a
//! row is a key (or an index) and a value. A non-empty nested value is a summary in its row,
//! with a port. An object, and an array of scalars or of mixed items, is a box of its own
//! (#1522, #1523). An array whose items are all non-empty objects or arrays has no box: its row
//! fans out to one box per item (#1523).
//!
//! A folded box (#1527, D796) and everything under it are left out: the row that led to it
//! keeps its summary and is marked `folded` once none of its boxes is left. A box folds when a
//! `path@{ view: collapsed }` names its value (or an array that fans out to it), or when it is
//! deeper than `json.collapseDepth`. The document's box is never folded.
//!
//! A YAML alias (D870) to a non-empty collection is a `*name` row joined to its anchor's box
//! (or to the boxes an array fans out to), as drawn after folding; an alias to a scalar or an
//! empty collection draws that value with a `(*name)` marker. A literal block scalar is drawn
//! on its lines.

use std::collections::{HashMap, HashSet};

use crate::model::{JsonModel, JsonValue, ValueKind};
use crate::path::ROOT_PATH;
use crate::text::escape_unit;

/// How a row's value is drawn.
#[allow(missing_docs)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CellKind {
    String,
    Number,
    Boolean,
    Null,
    /// `{n keys}` or `[n items]`.
    Summary,
    /// `{ }` or `[ ]`.
    Empty,
    /// A YAML `*alias` to a collection.
    Alias,
}

impl CellKind {
    /// Its name in class names: `json-string`, …
    pub fn name(self) -> &'static str {
        match self {
            CellKind::String => "string",
            CellKind::Number => "number",
            CellKind::Boolean => "boolean",
            CellKind::Null => "null",
            CellKind::Summary => "summary",
            CellKind::Empty => "empty",
            CellKind::Alias => "alias",
        }
    }
}

/// A row of a box.
#[allow(missing_docs)]
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub path: String,
    pub ast: String,
    /// The key, or the index in an array's box.
    pub key: Option<String>,
    /// The key is an index.
    pub index: bool,
    /// The value as drawn.
    pub text: String,
    /// A multi-line value's lines (its text is them joined with line breaks).
    pub lines: Option<Vec<String>>,
    pub kind: CellKind,
    /// A YAML alias's row.
    pub alias: bool,
    /// The boxes a YAML alias row is joined to.
    pub aliases: Option<Vec<String>>,
    /// The text a colour swatch is read from, when it is not `text`.
    pub swatch_text: Option<String>,
    /// The AST ids of the boxes the row leads to.
    pub children: Option<Vec<String>>,
    /// Its boxes are all folded.
    pub folded: bool,
}

/// A box: an object, an array or the document's scalar.
#[allow(missing_docs)]
#[derive(Debug, Clone, PartialEq)]
pub struct JsonBox {
    /// A folded item of an array that fans out: its header and the folded marker (D834).
    pub stub: bool,
    pub path: String,
    pub ast: String,
    pub depth: usize,
    pub header: Option<String>,
    pub rows: Vec<Row>,
}

/// Whether a line of text cannot hold the unit `c`: a control character, DEL, or half a
/// surrogate pair.
fn escaped(c: u16) -> bool {
    c <= 0x1f || c == 0x7f || (0xd800..=0xdfff).contains(&c)
}

/// A string as drawn: its text, with each character a line of text cannot hold (a tab, a line
/// break, another control character, half a surrogate pair) written as its JSON escape.
pub fn drawn(text: &[u16]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        let c = text[i];
        let pair = (0xd800..0xdc00).contains(&c)
            && text
                .get(i + 1)
                .is_some_and(|d| (0xdc00..0xe000).contains(d));
        if pair {
            out.extend(char::decode_utf16([c, text[i + 1]]).map(|r| r.unwrap_or('\u{fffd}')));
            i += 2;
            continue;
        }
        if escaped(c) {
            if c == 0x7f {
                out.push_str("\\u007f");
            } else {
                escape_unit(&mut out, c);
            }
        } else {
            out.push(char::from_u32(u32::from(c)).unwrap_or('\u{fffd}'));
        }
        i += 1;
    }
    out
}

fn count(n: usize, one: &str) -> String {
    if n == 1 {
        format!("{n} {one}")
    } else {
        format!("{n} {one}s")
    }
}

/// A value as its row draws it: its text, its lines when it has several, and its kind.
fn cell(value: &JsonValue) -> (String, Option<Vec<String>>, CellKind) {
    let (text, kind) = match &value.kind {
        ValueKind::String(s, true) => {
            let raw = match s.last() {
                Some(&0x0a) => &s[..s.len() - 1],
                _ => &s[..],
            };
            let lines: Vec<String> = raw.split(|&c| c == 0x0a).map(drawn).collect();
            return (lines.join("\n"), Some(lines), CellKind::String);
        }
        ValueKind::String(s, false) => (drawn(s), CellKind::String),
        ValueKind::Number(t) => (t.clone(), CellKind::Number),
        ValueKind::Boolean(b) => (b.to_string(), CellKind::Boolean),
        ValueKind::Null => ("null".into(), CellKind::Null),
        ValueKind::Object(m) if m.is_empty() => ("{ }".into(), CellKind::Empty),
        ValueKind::Object(m) => (format!("{{{}}}", count(m.len(), "key")), CellKind::Summary),
        ValueKind::Array(i) if i.is_empty() => ("[ ]".into(), CellKind::Empty),
        ValueKind::Array(i) => (format!("[{}]", count(i.len(), "item")), CellKind::Summary),
        // Never: an alias goes through `alias_cell`.
        ValueKind::Alias { name, .. } => (format!("*{}", drawn(name)), CellKind::Alias),
    };
    (text, None, kind)
}

/// What an alias's row draws.
struct AliasCell {
    text: String,
    lines: Option<Vec<String>>,
    kind: CellKind,
    aliases: Option<Vec<String>>,
    swatch_text: Option<String>,
}

/// All values of the model by AST id (aliases have no children).
fn values_by_ast<'v>(value: &'v JsonValue, out: &mut HashMap<&'v str, &'v JsonValue>) {
    out.insert(value.ast.as_str(), value);
    match &value.kind {
        ValueKind::Object(members) => {
            for m in members {
                values_by_ast(&m.value, out);
            }
        }
        ValueKind::Array(items) => {
            for item in items {
                values_by_ast(item, out);
            }
        }
        _ => {}
    }
}

fn alias_cell(value: &JsonValue, by_ast: &HashMap<&str, &JsonValue>) -> AliasCell {
    let ValueKind::Alias {
        name,
        target,
        scalar,
    } = &value.kind
    else {
        unreachable!("an alias")
    };
    // `*${value.name}`: the name as written.
    let name = String::from_utf16_lossy(name);
    if let Some(scalar) = scalar {
        return marked_cell(scalar, &name);
    }
    let bare = || AliasCell {
        text: format!("*{name}"),
        lines: None,
        kind: CellKind::Alias,
        aliases: None,
        swatch_text: None,
    };
    let Some(target) = by_ast.get(target.as_str()) else {
        return bare();
    };
    if matches!(target.kind, ValueKind::Alias { .. }) {
        return bare();
    }
    if !target.nested() {
        return marked_cell(target, &name);
    }
    AliasCell {
        aliases: Some(vec![target.ast.clone()]),
        ..bare()
    }
}

/// A scalar or empty collection drawn with its `*name` marker (D870).
fn marked_cell(target: &JsonValue, name: &str) -> AliasCell {
    let (text, lines, kind) = cell(target);
    let marker = format!("(*{name})");
    let append = |s: &str| {
        if s.is_empty() {
            marker.clone()
        } else {
            format!("{s} {marker}")
        }
    };
    let lines = lines.map(|mut l| {
        let last = l.pop().unwrap_or_default();
        l.push(append(&last));
        l
    });
    let text = match &lines {
        Some(l) => l.join("\n"),
        None => append(&text),
    };
    let swatch_text = match &target.kind {
        ValueKind::String(s, false) => Some(String::from_utf16_lossy(s)),
        _ => None,
    };
    AliasCell {
        text,
        lines,
        kind,
        aliases: None,
        swatch_text,
    }
}

fn row(
    value: &JsonValue,
    key: Option<String>,
    index: bool,
    by_ast: &HashMap<&str, &JsonValue>,
) -> Row {
    let (text, lines, kind, alias, aliases, swatch_text) =
        if matches!(value.kind, ValueKind::Alias { .. }) {
            let c = alias_cell(value, by_ast);
            (c.text, c.lines, c.kind, true, c.aliases, c.swatch_text)
        } else {
            let (text, lines, kind) = cell(value);
            (text, lines, kind, false, None, None)
        };
    Row {
        path: value.path.clone(),
        ast: value.ast.clone(),
        key,
        index,
        text,
        lines,
        kind,
        alias,
        aliases,
        swatch_text,
        children: None,
        folded: false,
    }
}

/// The boxes an alias joins to, among the boxes drawn: its target's, or the boxes of the items
/// a fan-out target leads to.
fn resolved_targets(
    target: &str,
    drawn: &HashSet<&str>,
    by_ast: &HashMap<&str, &JsonValue>,
) -> Vec<String> {
    if drawn.contains(target) {
        return vec![target.to_owned()];
    }
    match by_ast.get(target) {
        Some(v) if v.fans_out() => match &v.kind {
            ValueKind::Array(items) => items
                .iter()
                .filter(|i| drawn.contains(i.ast.as_str()))
                .map(|i| i.ast.clone())
                .collect(),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// Resolves the alias rows' targets against the boxes drawn (D870).
fn resolve_aliases(boxes: &mut [JsonBox], by_ast: &HashMap<&str, &JsonValue>) {
    let drawn_ids: HashSet<String> = boxes.iter().map(|b| b.ast.clone()).collect();
    let drawn: HashSet<&str> = drawn_ids.iter().map(String::as_str).collect();
    for b in boxes.iter_mut() {
        for r in &mut b.rows {
            let Some(target) = r.aliases.as_ref().and_then(|a| a.first()).cloned() else {
                continue;
            };
            let kept = resolved_targets(&target, &drawn, by_ast);
            r.aliases = (!kept.is_empty()).then_some(kept);
        }
    }
}

/// A box still to add.
#[derive(Clone)]
struct Todo<'v> {
    value: &'v JsonValue,
    depth: usize,
    name: String,
    header: Option<String>,
    open: bool,
    stub: bool,
}

struct Folds {
    folded: HashSet<String>,
    expanded: HashSet<String>,
    depth: Option<f64>,
}

impl Folds {
    /// `box.depth > (f.depth ?? Infinity) && box.open !== true`.
    fn too_deep(&self, b: &Todo<'_>) -> bool {
        self.depth.is_some_and(|d| b.depth as f64 > d) && !b.open
    }

    /// Whether the box `b`, from the row whose value is `value`, folds.
    fn folds(&self, b: &Todo<'_>, value: &JsonValue) -> bool {
        self.folded.contains(&value.ast) || self.folded.contains(&b.value.ast) || self.too_deep(b)
    }

    /// Whether `b`, an item of the fan-out array `value`, is folded on its own: only its own
    /// statement folds it, so it stays as a header-only stub (D834).
    fn stubs(&self, b: &Todo<'_>, value: &JsonValue) -> bool {
        !std::ptr::eq(b.value, value)
            && self.folded.contains(&b.value.ast)
            && !self.folded.contains(&value.ast)
            && !self.too_deep(b)
    }
}

/// The boxes that draw the value of a row: none for a scalar or an empty value, one per item
/// for an array that fans out, else one.
fn boxes_of<'v>(value: &'v JsonValue, depth: usize, name: &str, header: &str) -> Vec<Todo<'v>> {
    if !value.nested() {
        return Vec::new();
    }
    if value.fans_out()
        && let ValueKind::Array(items) = &value.kind
    {
        return items
            .iter()
            .enumerate()
            .map(|(i, item)| Todo {
                value: item,
                depth,
                name: i.to_string(),
                header: Some(format!("{name}[{i}]")),
                open: false,
                stub: false,
            })
            .collect();
    }
    vec![Todo {
        value,
        depth,
        name: name.to_owned(),
        header: Some(header.to_owned()),
        open: false,
        stub: false,
    }]
}

/// The rows of the box `b`, and the boxes its rows lead to, in row order.
fn rows<'v>(
    b: &Todo<'v>,
    f: &Folds,
    by_ast: &HashMap<&str, &JsonValue>,
) -> (Vec<Row>, Vec<Todo<'v>>) {
    let mut next = Vec::new();
    let mut joined = |mut r: Row, of: &'v JsonValue, all: Vec<Todo<'v>>| {
        let any = !all.is_empty();
        let children: Vec<Todo<'v>> = all
            .into_iter()
            .map(|mut c| {
                if b.open || f.expanded.contains(&of.ast) || f.expanded.contains(&c.value.ast) {
                    c.open = true;
                }
                if f.stubs(&c, of) {
                    c.stub = true;
                }
                c
            })
            .filter(|c| c.stub || !f.folds(c, of))
            .collect();
        if !children.is_empty() {
            r.children = Some(children.iter().map(|c| c.value.ast.clone()).collect());
        } else if any {
            r.folded = true;
        }
        next.extend(children);
        r
    };
    let out = match &b.value.kind {
        ValueKind::Object(members) => members
            .iter()
            .map(|m| {
                let key = drawn(&m.key);
                let all = boxes_of(&m.value, b.depth + 1, &key, &key);
                joined(row(&m.value, Some(key), false, by_ast), &m.value, all)
            })
            .collect(),
        ValueKind::Array(items) => items
            .iter()
            .enumerate()
            .map(|(i, item)| {
                let header = format!("{}[{i}]", b.name);
                let all = boxes_of(item, b.depth + 1, &i.to_string(), &header);
                joined(row(item, Some(i.to_string()), true, by_ast), item, all)
            })
            .collect(),
        _ => vec![row(b.value, None, false, by_ast)],
    };
    (out, next)
}

/// The boxes of the document in document order, the root first, each box before its children;
/// the folded ones left out. `collapse_depth` is `json.collapseDepth`.
pub fn json_boxes(model: &JsonModel, collapse_depth: Option<f64>) -> Vec<JsonBox> {
    let Some(root) = &model.root else {
        return Vec::new();
    };
    let mut by_ast = HashMap::new();
    values_by_ast(root, &mut by_ast);
    let f = Folds {
        folded: model.folded.iter().cloned().collect(),
        expanded: model.expanded.iter().cloned().collect(),
        depth: collapse_depth,
    };
    let mut out = Vec::new();
    let mut todo = vec![Todo {
        value: root,
        depth: 0,
        name: ROOT_PATH.into(),
        header: model.title.clone().filter(|t| !t.is_empty()),
        open: f.expanded.contains(&root.ast),
        stub: false,
    }];
    while let Some(b) = todo.pop() {
        let (rows, next) = if b.stub {
            (Vec::new(), Vec::new())
        } else {
            rows(&b, &f, &by_ast)
        };
        out.push(JsonBox {
            stub: b.stub,
            path: b.value.path.clone(),
            ast: b.value.ast.clone(),
            depth: b.depth,
            header: b.header.clone(),
            rows,
        });
        // Pushed last first, so the first child is the next box.
        todo.extend(next.into_iter().rev());
    }
    resolve_aliases(&mut out, &by_ast);
    out
}
