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
//! Not ported: YAML aliases and multi-line strings (the second PR).

use std::collections::HashSet;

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
    pub kind: CellKind,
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

/// A value as its row draws it.
fn cell(value: &JsonValue) -> (String, CellKind) {
    match &value.kind {
        ValueKind::String(s) => (drawn(s), CellKind::String),
        ValueKind::Number(t) => (t.clone(), CellKind::Number),
        ValueKind::Boolean(b) => (b.to_string(), CellKind::Boolean),
        ValueKind::Null => ("null".into(), CellKind::Null),
        ValueKind::Object(m) if m.is_empty() => ("{ }".into(), CellKind::Empty),
        ValueKind::Object(m) => (format!("{{{}}}", count(m.len(), "key")), CellKind::Summary),
        ValueKind::Array(i) if i.is_empty() => ("[ ]".into(), CellKind::Empty),
        ValueKind::Array(i) => (format!("[{}]", count(i.len(), "item")), CellKind::Summary),
    }
}

fn row(value: &JsonValue, key: Option<String>, index: bool) -> Row {
    let (text, kind) = cell(value);
    Row {
        path: value.path.clone(),
        ast: value.ast.clone(),
        key,
        index,
        text,
        kind,
        children: None,
        folded: false,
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
fn rows<'v>(b: &Todo<'v>, f: &Folds) -> (Vec<Row>, Vec<Todo<'v>>) {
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
                joined(row(&m.value, Some(key), false), &m.value, all)
            })
            .collect(),
        ValueKind::Array(items) => items
            .iter()
            .enumerate()
            .map(|(i, item)| {
                let header = format!("{}[{i}]", b.name);
                let all = boxes_of(item, b.depth + 1, &i.to_string(), &header);
                joined(row(item, Some(i.to_string()), true), item, all)
            })
            .collect(),
        _ => vec![row(b.value, None, false)],
    };
    (out, next)
}

/// The boxes of the document in document order, the root first, each box before its children;
/// the folded ones left out. `collapse_depth` is `json.collapseDepth`.
pub fn json_boxes(model: &JsonModel, collapse_depth: Option<f64>) -> Vec<JsonBox> {
    let Some(root) = &model.root else {
        return Vec::new();
    };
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
            rows(&b, &f)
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
    out
}
