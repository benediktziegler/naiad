// Ported from @mermaid-js/diagram-c4 13.0.0-beta.5, `src/model.ts` and `src/parser/slots.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The C4 model: elements, boundaries and relations as v12's DB kept them, each a bag of named
//! text fields, plus the row counts `UpdateLayoutConfig` set.

use std::collections::HashMap;

use naiad_core::Diagnostic;

/// One element, boundary or relation, as v12's DB kept it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Bag {
    /// The AST id of the statement that made it.
    pub ast: String,
    /// The alias (elements and boundaries; a relation's is unused).
    pub alias: String,
    /// The element kind (`person`, `external_system_db`, …) or relation kind (`rel`, …).
    /// Empty on a boundary.
    pub kind: String,
    /// The boundary holding it (`-1`: the top level). Relations have none.
    pub parent: i64,
    /// A relation's start alias.
    pub from: String,
    /// A relation's end alias.
    pub to: String,
    /// A deployment node's kind (`node`, `nodeL`, `nodeR`).
    pub node_kind: Option<String>,
    /// A boundary's last `direction` in its braces; none when it inherits its parent's.
    pub direction: Option<String>,
    /// A relation's `offsetX`.
    pub offset_x: Option<f64>,
    /// A relation's `offsetY`.
    pub offset_y: Option<f64>,
    /// The text fields (`label`, `descr`, `techn`, `type`, `bgColor`, …), in the order set.
    pub fields: Vec<(String, String)>,
    /// The other `$name`s, in the order first set.
    pub extra: Vec<(String, String)>,
    /// The fields set from a quoted markdown string (spec #1368), in the order marked.
    pub markdown: Vec<String>,
    pub(crate) extra_index: HashMap<String, usize>,
}

impl Bag {
    /// A text field, if set.
    pub fn field(&self, name: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    /// Field `field` was just set, from a markdown string when `markdown`: listed in
    /// `markdown` then, else no longer (spec #1368).
    pub fn mark(&mut self, field: &str, markdown: bool) {
        self.markdown.retain(|f| f != field);
        if markdown {
            self.markdown.push(field.to_owned());
        }
    }

    /// Whether field `field` holds a markdown string.
    pub fn is_markdown(&self, field: &str) -> bool {
        self.markdown.iter().any(|f| f == field)
    }

    /// The label (empty when none).
    pub fn label(&self) -> &str {
        self.field("label").unwrap_or("")
    }

    /// Sets a text field.
    pub(crate) fn set_field(&mut self, name: &str, value: String) {
        match self.fields.iter_mut().find(|(k, _)| k == name) {
            Some(slot) => slot.1 = value,
            None => self.fields.push((name.to_owned(), value)),
        }
    }

    /// The bag as upstream's model JSON: `kind` says which keys an element, boundary or
    /// relation has.
    pub fn to_json(&self, item: ItemType) -> serde_json::Value {
        let mut m = serde_json::Map::new();
        m.insert("ast".into(), self.ast.clone().into());
        match item {
            ItemType::Relation => {
                m.insert("kind".into(), self.kind.clone().into());
                m.insert("from".into(), self.from.clone().into());
                m.insert("to".into(), self.to.clone().into());
            }
            ItemType::Element => {
                m.insert("alias".into(), self.alias.clone().into());
                m.insert("kind".into(), self.kind.clone().into());
                m.insert("parent".into(), self.parent.into());
            }
            ItemType::Boundary => {
                m.insert("alias".into(), self.alias.clone().into());
                m.insert("parent".into(), self.parent.into());
            }
        }
        for (k, v) in &self.fields {
            m.insert(k.clone(), v.clone().into());
        }
        if let Some(n) = &self.node_kind {
            m.insert("nodeKind".into(), n.clone().into());
        }
        if let Some(d) = &self.direction {
            m.insert("direction".into(), d.clone().into());
        }
        for (k, v) in [("offsetX", self.offset_x), ("offsetY", self.offset_y)] {
            if let Some(v) = v {
                m.insert(k.into(), num(v));
            }
        }
        if !self.markdown.is_empty() {
            m.insert("markdown".into(), self.markdown.clone().into());
        }
        m.insert(
            "extra".into(),
            self.extra
                .iter()
                .map(|(n, v)| serde_json::json!({"name": n, "value": v}))
                .collect::<Vec<_>>()
                .into(),
        );
        m.into()
    }
}

/// Whether a quoted text, without its quotes, is a markdown string: wholly in backticks, none
/// inside (spec #1368). Only a quoted value is tested: bare backticks are text as written.
pub fn is_markdown_string(value: &str) -> bool {
    value.len() >= 2
        && value.starts_with('`')
        && value.ends_with('`')
        && !value[1..value.len() - 1].contains('`')
}

/// A number as JSON gives it (`NaN` is `null`, integers have no fraction).
fn num(v: f64) -> serde_json::Value {
    if v.fract() == 0.0 && v.abs() < 9e15 {
        (v as i64).into()
    } else {
        serde_json::Number::from_f64(v).map_or(serde_json::Value::Null, Into::into)
    }
}

/// What a bag is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemType {
    /// An element (person, system, container, component).
    Element,
    /// A boundary or deployment node.
    Boundary,
    /// A relation.
    Relation,
}

/// A parsed C4 diagram.
#[derive(Debug, Clone, Default)]
pub struct C4Model {
    /// The header as written (`C4Context`, …), if read.
    pub c4_type: Option<String>,
    /// The elements, in statement order.
    pub elements: Vec<Bag>,
    /// The boundaries and deployment nodes, in statement order.
    pub boundaries: Vec<Bag>,
    /// The relations, in statement order.
    pub relations: Vec<Bag>,
    /// `UpdateLayoutConfig`'s `c4ShapeInRow`.
    pub shape_in_row: Option<f64>,
    /// `UpdateLayoutConfig`'s `c4BoundaryInRow`.
    pub boundary_in_row: Option<f64>,
    /// The title (in the text, else the front matter's).
    pub title: Option<String>,
    /// The last top-level `direction`; none when there is none (TB).
    pub direction: Option<String>,
    /// The accessible title.
    pub acc_title: String,
    /// The accessible description.
    pub acc_descr: String,
    /// The parse warnings.
    pub warnings: Vec<Diagnostic>,
}

impl C4Model {
    /// The model as upstream's JSON, without the warnings.
    pub fn to_json(&self) -> serde_json::Value {
        let mut m = serde_json::Map::new();
        if let Some(t) = &self.c4_type {
            m.insert("c4Type".into(), t.clone().into());
        }
        let list = |v: &[Bag], t: ItemType| -> serde_json::Value {
            v.iter().map(|b| b.to_json(t)).collect::<Vec<_>>().into()
        };
        m.insert("elements".into(), list(&self.elements, ItemType::Element));
        m.insert(
            "boundaries".into(),
            list(&self.boundaries, ItemType::Boundary),
        );
        m.insert(
            "relations".into(),
            list(&self.relations, ItemType::Relation),
        );
        if let Some(v) = self.shape_in_row {
            m.insert("shapeInRow".into(), num(v));
        }
        if let Some(v) = self.boundary_in_row {
            m.insert("boundaryInRow".into(), num(v));
        }
        if let Some(t) = &self.title {
            m.insert("title".into(), t.clone().into());
        }
        if let Some(d) = &self.direction {
            m.insert("direction".into(), d.clone().into());
        }
        m.insert("accTitle".into(), self.acc_title.clone().into());
        m.insert("accDescr".into(), self.acc_descr.clone().into());
        m.into()
    }

    /// The alias of boundary `index` (an item's `parent`), or `global` at the top level.
    pub fn parent_alias(&self, index: i64) -> &str {
        if index < 0 {
            return "global";
        }
        self.boundaries
            .get(index as usize)
            .map_or("global", |b| b.alias.as_str())
    }
}

/// The ten base element kinds, each with an `external_` twin.
pub const C4_BASE_KINDS: [&str; 10] = [
    "person",
    "system",
    "system_db",
    "system_queue",
    "container",
    "container_db",
    "container_queue",
    "component",
    "component_db",
    "component_queue",
];

/// Whether `kind` is one of the twenty element kinds.
pub fn is_element_kind(kind: &str) -> bool {
    C4_BASE_KINDS.contains(&base_kind(kind))
}

/// A deployment node's kinds.
pub const C4_NODE_KINDS: [&str; 3] = ["node", "nodeL", "nodeR"];

/// A relation's kinds.
pub const C4_RELATION_KINDS: [&str; 7] =
    ["rel", "birel", "rel_u", "rel_d", "rel_l", "rel_r", "rel_b"];

/// Whether an element kind is an external one.
pub fn is_external(kind: &str) -> bool {
    kind.starts_with("external_")
}

/// An element kind without its `external_`.
pub fn base_kind(kind: &str) -> &str {
    kind.strip_prefix("external_").unwrap_or(kind)
}

/// An element kind's family, and its store when it is a database or a queue.
pub fn kind_parts(kind: &str) -> (&str, Option<&str>) {
    let mut parts = base_kind(kind).split('_');
    let family = parts.next().unwrap_or("");
    let store = parts.next().filter(|s| !s.is_empty());
    (family, store)
}

/// JavaScript's `parseInt(s)` (radix 10, or 16 after `0x`).
pub fn parse_int(s: &str) -> f64 {
    let t = naiad_core::preprocess::js_trim(s);
    let (neg, t) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let (radix, t) = if t.len() >= 2 && (t.starts_with("0x") || t.starts_with("0X")) {
        (16, &t[2..])
    } else {
        (10, t)
    };
    let digits: &str = &t[..t
        .bytes()
        .take_while(|b| (*b as char).is_digit(radix))
        .count()];
    if digits.is_empty() {
        return f64::NAN;
    }
    let v = if radix == 10 {
        digits.parse::<f64>().unwrap_or(f64::NAN)
    } else {
        digits.chars().fold(0.0, |acc, c| {
            acc * 16.0 + f64::from(c.to_digit(16).unwrap_or(0))
        })
    };
    if neg { -v } else { v }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ints_as_javascript_does() {
        assert_eq!(parse_int(" 12px"), 12.0);
        assert_eq!(parse_int("-0x1F"), -31.0);
        assert!(parse_int("x").is_nan());
        assert_eq!(parse_int("3.9"), 3.0);
    }

    #[test]
    fn splits_kinds() {
        assert_eq!(kind_parts("external_system_db"), ("system", Some("db")));
        assert_eq!(kind_parts("person"), ("person", None));
        assert!(is_element_kind("external_component_queue"));
        assert!(!is_element_kind("node"));
    }
}
