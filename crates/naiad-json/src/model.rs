// Ported from @mermaid-js/diagram-json 13.0.0-beta.5, `src/model.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The JSON model (D793): the document's value as a tree, each value with its path, its AST id
//! and its range, and what the statements say about it. Strings and keys are kept in UTF-16
//! code units, as upstream reads them; ranges are UTF-16 offsets into the source.

use serde_json::{Value, json};

use crate::text::lossy;

/// A range in UTF-16 code units.
pub type Span = (usize, usize);

/// A value of the document.
#[derive(Debug, Clone, PartialEq)]
pub struct JsonValue {
    /// Its path (`fruits[0].name`), as a box header writes it.
    pub path: String,
    /// Its AST id: its path, with `@n` after the `n`-th use of a repeated key.
    pub ast: String,
    /// Where it is written.
    pub range: Span,
    /// What it is.
    pub kind: ValueKind,
}

/// A key of an object and its value.
#[derive(Debug, Clone, PartialEq)]
pub struct Member {
    /// The key, decoded.
    pub key: Vec<u16>,
    /// Where the key is written, quotes included.
    pub key_range: Span,
    /// Its value.
    pub value: JsonValue,
}

/// The kinds of value.
#[derive(Debug, Clone, PartialEq)]
pub enum ValueKind {
    /// A string, decoded; `true` for a YAML literal block scalar (`|`), drawn on its lines.
    String(Vec<u16>, bool),
    /// A number, as written.
    Number(String),
    /// `true` or `false`.
    Boolean(bool),
    /// `null`.
    Null,
    /// An object: its members in source order, a repeated key kept.
    Object(Vec<Member>),
    /// An array.
    Array(Vec<JsonValue>),
    /// A YAML `*alias`: `target` is the AST id of its anchor's value, and `scalar` that value
    /// when it is a scalar.
    Alias {
        /// The anchor's name.
        name: Vec<u16>,
        /// The AST id of the anchor's value.
        target: String,
        /// The anchor's value, when it is a scalar.
        scalar: Option<Box<JsonValue>>,
    },
}

impl JsonValue {
    /// Whether it is a non-empty object or array: a summary row with a port.
    pub fn nested(&self) -> bool {
        match &self.kind {
            ValueKind::Object(m) => !m.is_empty(),
            ValueKind::Array(i) => !i.is_empty(),
            _ => false,
        }
    }

    /// Whether it is an array whose items are all non-empty objects or arrays: its row fans
    /// out to one box per item.
    pub fn fans_out(&self) -> bool {
        matches!(&self.kind, ValueKind::Array(items) if !items.is_empty() && items.iter().all(JsonValue::nested))
    }

    /// The value in the fixtures' shape (`JSON.stringify` of upstream's model).
    pub fn to_json(&self) -> Value {
        let range = json!({"start": self.range.0, "end": self.range.1});
        let mut v = match &self.kind {
            ValueKind::String(s, false) => json!({"type": "string", "value": lossy(s)}),
            ValueKind::String(s, true) => {
                json!({"type": "string", "value": lossy(s), "multiline": true})
            }
            ValueKind::Alias {
                name,
                target,
                scalar,
            } => {
                let mut v = json!({"type": "alias", "name": lossy(name), "target": target});
                if let Some(s) = scalar {
                    v["scalar"] = s.to_json();
                }
                v
            }
            ValueKind::Number(t) => json!({"type": "number", "text": t}),
            ValueKind::Boolean(b) => json!({"type": "boolean", "value": b}),
            ValueKind::Null => json!({"type": "null"}),
            ValueKind::Object(members) => json!({
                "type": "object",
                "members": members.iter().map(|m| json!({
                    "key": lossy(&m.key),
                    "keyRange": {"start": m.key_range.0, "end": m.key_range.1},
                    "value": m.value.to_json(),
                })).collect::<Vec<_>>(),
            }),
            ValueKind::Array(items) => json!({
                "type": "array",
                "items": items.iter().map(JsonValue::to_json).collect::<Vec<_>>(),
            }),
        };
        v["path"] = json!(self.path);
        v["ast"] = json!(self.ast);
        v["range"] = range;
        v
    }
}

/// A `classDef`.
#[derive(Debug, Clone, PartialEq)]
pub struct ClassDef {
    /// The class name.
    pub name: String,
    /// Its declarations, in order, every `classDef` of the name joined.
    pub styles: Vec<String>,
}

/// What `class` and `style` statements give one value.
#[derive(Debug, Clone, PartialEq)]
pub struct Styled {
    /// The value's AST id.
    pub ast: String,
    /// Its classes, in order.
    pub classes: Vec<String>,
    /// Its own declarations, in order.
    pub styles: Vec<String>,
}

/// A parsed JSON diagram.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct JsonModel {
    /// The document's value; none when the parse failed.
    pub root: Option<JsonValue>,
    /// The front matter's title: the root box's header.
    pub title: Option<String>,
    /// `LR` (the default), `RL`, `TB` or `BT`.
    pub direction: String,
    /// The `classDef`s, by first definition.
    pub class_defs: Vec<ClassDef>,
    /// The styled values, by first naming.
    pub styled: Vec<Styled>,
    /// The AST ids of the folded values (#1527).
    pub folded: Vec<String>,
    /// The AST ids of the opened values.
    pub expanded: Vec<String>,
    /// `accTitle`.
    pub acc_title: String,
    /// `accDescr`.
    pub acc_descr: String,
    /// Whether a `classDef`, `class` or `style` statement was read.
    pub has_style_statements: bool,
    /// Whether an `accTitle` or `accDescr` statement was read.
    pub has_acc_statements: bool,
}

impl JsonModel {
    /// The model in the fixtures' shape (upstream's model without its warnings).
    pub fn to_json(&self) -> Value {
        let mut v = json!({
            "direction": self.direction,
            "classDefs": self.class_defs.iter().map(|c| json!({"name": c.name, "styles": c.styles})).collect::<Vec<_>>(),
            "styled": self.styled.iter().map(|s| json!({"ast": s.ast, "classes": s.classes, "styles": s.styles})).collect::<Vec<_>>(),
            "folded": self.folded,
            "expanded": self.expanded,
            "accTitle": self.acc_title,
            "accDescr": self.acc_descr,
        });
        if let Some(root) = &self.root {
            v["root"] = root.to_json();
        }
        if let Some(title) = &self.title {
            v["title"] = json!(title);
        }
        v
    }
}
