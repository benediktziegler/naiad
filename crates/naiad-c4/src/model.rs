// Ported from mermaid 12.3.0, `src/diagrams/c4/c4Db.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The parse model: v12's C4 DB. v12 keeps elements, boundaries and relations as JavaScript
//! objects that an attribute written `$key="value"` can add any property to, so naiad keeps
//! them as property bags too, and reads the properties the renderer uses from them.

use std::collections::HashMap;

/// An attribute: text, or a `$key="value"` pair (a JavaScript object, compared by identity).
#[derive(Debug, Clone, PartialEq)]
pub enum Val {
    /// Text.
    Str(String),
    /// `$key="value"`, with a number unique to the object.
    Kv {
        /// The key.
        key: String,
        /// The value.
        value: String,
        /// Identity.
        id: usize,
    },
}

impl Val {
    /// The value as JavaScript turns it into a string.
    pub fn js_string(&self) -> String {
        match self {
            Val::Str(s) => s.clone(),
            Val::Kv { .. } => "[object Object]".to_owned(),
        }
    }

    /// The text, if this is text.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Val::Str(s) => Some(s),
            Val::Kv { .. } => None,
        }
    }

    /// A key for maps: text by value, `$key` objects by identity.
    pub fn key(&self) -> String {
        match self {
            Val::Str(s) => format!("s{s}"),
            Val::Kv { id, .. } => format!("k{id}"),
        }
    }

    /// Whether JavaScript reads it as true: text that is not empty, or an object.
    pub fn truthy(&self) -> bool {
        !matches!(self, Val::Str(s) if s.is_empty())
    }
}

/// A property's value.
#[derive(Debug, Clone, PartialEq)]
pub enum Prop {
    /// `null`.
    Null,
    /// A boolean.
    Bool(bool),
    /// A number (from `parseInt`).
    Num(f64),
    /// An attribute value.
    Val(Val),
    /// `{ text: value }`.
    Text(Val),
}

impl Prop {
    /// The value, if it is an attribute value.
    pub fn val(&self) -> Option<&Val> {
        match self {
            Prop::Val(v) => Some(v),
            _ => None,
        }
    }

    /// The text of a `{ text }` property.
    pub fn text(&self) -> Option<&Val> {
        match self {
            Prop::Text(v) => Some(v),
            _ => None,
        }
    }
}

/// An element, boundary or relation: its own properties, in insertion order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Bag {
    /// The properties.
    pub props: Vec<(String, Prop)>,
}

impl Bag {
    /// A property.
    pub fn get(&self, key: &str) -> Option<&Prop> {
        self.props.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    /// `bag[key] = value`. Assigning a primitive to `__proto__` does nothing in JavaScript.
    pub fn set(&mut self, key: &str, value: Prop) {
        if key == "__proto__" {
            return;
        }
        match self.props.iter_mut().find(|(k, _)| k == key) {
            Some((_, v)) => *v = value,
            None => self.props.push((key.to_owned(), value)),
        }
    }

    /// `bag[key] ??= value`.
    fn set_default(&mut self, key: &str, value: Prop) {
        if matches!(self.get(key), None | Some(Prop::Null)) {
            self.set(key, value);
        }
    }

    /// An attribute-valued property (`alias`, `parentBoundary`, …).
    pub fn val(&self, key: &str) -> Option<&Val> {
        self.get(key).and_then(Prop::val)
    }

    /// The text of a `{ text }` property, when it is text.
    pub fn text(&self, key: &str) -> Option<&Val> {
        self.get(key).and_then(Prop::text)
    }

    /// The text of a `{ text }` property as a string (`""` when missing).
    pub fn text_str(&self, key: &str) -> String {
        self.text(key).map(Val::js_string).unwrap_or_default()
    }

    /// A text property's value as JavaScript reads `bag[key]` in a condition.
    pub fn truthy(&self, key: &str) -> bool {
        match self.get(key) {
            None | Some(Prop::Null) => false,
            Some(Prop::Bool(b)) => *b,
            Some(Prop::Num(n)) => *n != 0.0 && !n.is_nan(),
            Some(Prop::Val(v)) => v.truthy(),
            Some(Prop::Text(_)) => true,
        }
    }

    /// A string-valued property (`bgColor`, `sprite`, …), when it is text.
    pub fn string(&self, key: &str) -> Option<&str> {
        self.val(key).and_then(Val::as_str)
    }
}

/// The C4 diagram as v12's DB holds it after parsing.
#[derive(Debug, Clone, PartialEq)]
pub struct C4Model {
    /// `C4Context`, `C4Container`, `C4Component`, `C4Dynamic` or `C4Deployment`.
    pub c4_type: Option<String>,
    /// The title.
    pub title: String,
    /// The accessible title.
    pub acc_title: String,
    /// The accessible description.
    pub acc_descr: String,
    /// Elements per row (`UpdateLayoutConfig`, 4).
    pub shape_in_row: f64,
    /// Boundaries per row (`UpdateLayoutConfig`, 2).
    pub boundary_in_row: f64,
    /// Persons, systems, containers and components, in order of first appearance.
    pub shapes: Vec<Bag>,
    /// Boundaries and deployment nodes, the global boundary first.
    pub boundaries: Vec<Bag>,
    /// Relations.
    pub rels: Vec<Bag>,
}

/// The text fields of v12's `TEXT_FIELDS`, which a `$key` attribute sets as `{ text }`.
fn text_field(key: &str) -> bool {
    matches!(key, "label" | "descr" | "techn" | "type")
}

/// An attribute as the grammar hands it to the DB: absent (`undefined`) or a value.
pub type Arg = Option<Val>;

/// The DB while parsing.
#[derive(Debug)]
pub struct Db {
    /// What has been read.
    pub model: C4Model,
    boundary_stack: Vec<Option<Val>>,
    current: Option<Val>,
    parent: Option<Val>,
    wrap: Option<bool>,
    /// Counts `$key` objects, for their identity.
    pub kv_count: usize,
    /// Where the first element, boundary and relation with each alias (or ends) is, while
    /// no `$alias`, `$from` or `$to` attribute has changed one (then lookups scan, as v12's).
    shape_index: HashMap<String, usize>,
    boundary_index: HashMap<String, usize>,
    rel_index: HashMap<(String, String), usize>,
    scan: bool,
}

impl Db {
    /// A cleared DB; `wrap` is the root config's `wrap`, which every element records.
    pub fn new(wrap: Option<bool>) -> Self {
        let mut global = Bag::default();
        global.set("alias", Prop::Val(Val::Str("global".into())));
        global.set("label", Prop::Text(Val::Str("global".into())));
        global.set("type", Prop::Text(Val::Str("global".into())));
        global.set("tags", Prop::Null);
        global.set("link", Prop::Null);
        global.set("parentBoundary", Prop::Val(Val::Str(String::new())));
        Self {
            model: C4Model {
                c4_type: None,
                title: String::new(),
                acc_title: String::new(),
                acc_descr: String::new(),
                shape_in_row: 4.0,
                boundary_in_row: 2.0,
                shapes: Vec::new(),
                boundaries: vec![global],
                rels: Vec::new(),
            },
            boundary_stack: vec![Some(Val::Str(String::new()))],
            current: Some(Val::Str("global".into())),
            parent: Some(Val::Str(String::new())),
            wrap,
            kv_count: 0,
            shape_index: HashMap::new(),
            boundary_index: std::iter::once(("sglobal".to_owned(), 0)).collect(),
            rel_index: HashMap::new(),
            scan: false,
        }
    }

    fn wrap_prop(&self) -> Option<Prop> {
        self.wrap.map(Prop::Bool)
    }

    fn set_wrap(&self, bag: &mut Bag) {
        match self.wrap_prop() {
            Some(p) => bag.set("wrap", p),
            None => bag.props.retain(|(k, _)| k != "wrap"),
        }
    }

    fn set_parent(&self, bag: &mut Bag) {
        match &self.current {
            Some(v) => bag.set("parentBoundary", Prop::Val(v.clone())),
            None => bag.props.retain(|(k, _)| k != "parentBoundary"),
        }
    }

    /// `assignAttributes`: `$key` pairs set their key, other values the field.
    fn assign(bag: &mut Bag, attrs: &[(&str, &Arg)]) {
        for (field, value) in attrs {
            match value {
                None => {}
                Some(Val::Kv { key, value, .. }) => {
                    let v = Val::Str(value.clone());
                    bag.set(
                        key,
                        if text_field(key) {
                            Prop::Text(v)
                        } else {
                            Prop::Val(v)
                        },
                    );
                }
                Some(v) => bag.set(field, Prop::Val(v.clone())),
            }
        }
    }

    /// A text field (`techn`, `descr`, `type`): absent keeps (or sets) a default, a `$key`
    /// sets its key, text sets the field.
    fn text_attr(bag: &mut Bag, field: &str, value: &Arg, default: Option<&str>, keep: bool) {
        match value {
            None => {
                if let Some(d) = default {
                    let p = Prop::Text(Val::Str(d.to_owned()));
                    if keep {
                        bag.set_default(field, p);
                    } else {
                        bag.set(field, p);
                    }
                }
            }
            Some(Val::Kv { key, value, .. }) => {
                let v = Val::Str(value.clone());
                bag.set(
                    key,
                    if text_field(key) {
                        Prop::Text(v)
                    } else {
                        Prop::Val(v)
                    },
                );
            }
            Some(v) => bag.set(field, Prop::Text(v.clone())),
        }
    }

    /// Finds the bag with this alias in `list` or adds one.
    fn find_or_add(
        list: &mut Vec<Bag>,
        index: &mut HashMap<String, usize>,
        scan: bool,
        alias: &Val,
    ) -> usize {
        let found = if scan {
            list.iter().position(|b| b.val("alias") == Some(alias))
        } else {
            index.get(&alias.key()).copied()
        };
        if let Some(i) = found {
            return i;
        }
        let mut b = Bag::default();
        b.set("alias", Prop::Val(alias.clone()));
        list.push(b);
        index.entry(alias.key()).or_insert(list.len() - 1);
        list.len() - 1
    }

    /// Notes when a `$key` attribute changed an alias, after which lookups scan.
    fn check_alias(&mut self, bag: &Bag, alias: Option<&Val>) {
        if bag.val("alias") != alias {
            self.scan = true;
        }
    }

    fn shape_at(&self, name: Option<&Val>) -> Option<usize> {
        if self.scan {
            self.model
                .shapes
                .iter()
                .position(|b| b.val("alias") == name)
        } else {
            self.shape_index.get(&name?.key()).copied()
        }
    }

    fn boundary_at(&self, name: Option<&Val>) -> Option<usize> {
        if self.scan {
            self.model
                .boundaries
                .iter()
                .position(|b| b.val("alias") == name)
        } else {
            self.boundary_index.get(&name?.key()).copied()
        }
    }

    fn rel_at(&self, from: Option<&Val>, to: Option<&Val>) -> Option<usize> {
        if self.scan {
            self.model
                .rels
                .iter()
                .position(|r| r.val("from") == from && r.val("to") == to)
        } else {
            self.rel_index.get(&(from?.key(), to?.key())).copied()
        }
    }

    fn label(bag: &mut Bag, label: &Arg) {
        let v = label.clone().unwrap_or(Val::Str(String::new()));
        bag.set("label", Prop::Text(v));
    }

    /// `addPersonOrSystem`.
    pub fn add_person_or_system(&mut self, kind: &str, args: &[Arg]) {
        let arg = |i: usize| args.get(i).cloned().flatten();
        let Some(alias) = args.first().cloned().flatten() else {
            return;
        };
        let i = Self::find_or_add(
            &mut self.model.shapes,
            &mut self.shape_index,
            self.scan,
            &alias,
        );
        let mut bag = std::mem::take(&mut self.model.shapes[i]);
        Self::label(&mut bag, &arg(1));
        Self::text_attr(&mut bag, "descr", &arg(2), Some(""), true);
        Self::assign(
            &mut bag,
            &[("sprite", &arg(3)), ("tags", &arg(4)), ("link", &arg(5))],
        );
        bag.set("typeC4Shape", Prop::Text(Val::Str(kind.to_owned())));
        self.set_parent(&mut bag);
        self.set_wrap(&mut bag);
        self.check_alias(&bag, Some(&alias));
        self.model.shapes[i] = bag;
    }

    /// `addContainer` and `addComponent`.
    pub fn add_container(&mut self, kind: &str, args: &[Arg]) {
        let arg = |i: usize| args.get(i).cloned().flatten();
        let Some(alias) = args.first().cloned().flatten() else {
            return;
        };
        let i = Self::find_or_add(
            &mut self.model.shapes,
            &mut self.shape_index,
            self.scan,
            &alias,
        );
        let mut bag = std::mem::take(&mut self.model.shapes[i]);
        Self::label(&mut bag, &arg(1));
        Self::text_attr(&mut bag, "techn", &arg(2), Some(""), true);
        Self::text_attr(&mut bag, "descr", &arg(3), Some(""), true);
        Self::assign(
            &mut bag,
            &[("sprite", &arg(4)), ("tags", &arg(5)), ("link", &arg(6))],
        );
        self.set_wrap(&mut bag);
        bag.set("typeC4Shape", Prop::Text(Val::Str(kind.to_owned())));
        self.set_parent(&mut bag);
        self.check_alias(&bag, Some(&alias));
        self.model.shapes[i] = bag;
    }

    fn enter(&mut self, alias: Val) {
        self.parent.clone_from(&self.current);
        self.current = Some(alias);
        self.boundary_stack.push(self.parent.clone());
    }

    /// `addPersonOrSystemBoundary` and `addContainerBoundary` (`default_type` `system` or
    /// `container`).
    pub fn add_boundary(&mut self, default_type: &str, args: &[Arg]) {
        let arg = |i: usize| args.get(i).cloned().flatten();
        let Some(alias) = args.first().cloned().flatten() else {
            return;
        };
        let i = Self::find_or_add(
            &mut self.model.boundaries,
            &mut self.boundary_index,
            self.scan,
            &alias,
        );
        let mut bag = std::mem::take(&mut self.model.boundaries[i]);
        Self::label(&mut bag, &arg(1));
        Self::text_attr(&mut bag, "type", &arg(2), Some(default_type), false);
        Self::assign(&mut bag, &[("tags", &arg(3)), ("link", &arg(4))]);
        self.set_parent(&mut bag);
        self.set_wrap(&mut bag);
        self.check_alias(&bag, Some(&alias));
        self.model.boundaries[i] = bag;
        self.enter(alias);
    }

    /// `addDeploymentNode`.
    pub fn add_deployment_node(&mut self, node_type: &str, args: &[Arg]) {
        let arg = |i: usize| args.get(i).cloned().flatten();
        let Some(alias) = args.first().cloned().flatten() else {
            return;
        };
        let i = Self::find_or_add(
            &mut self.model.boundaries,
            &mut self.boundary_index,
            self.scan,
            &alias,
        );
        let mut bag = std::mem::take(&mut self.model.boundaries[i]);
        Self::label(&mut bag, &arg(1));
        Self::text_attr(&mut bag, "type", &arg(2), Some("node"), false);
        Self::text_attr(&mut bag, "descr", &arg(3), Some(""), true);
        Self::assign(&mut bag, &[("tags", &arg(5)), ("link", &arg(6))]);
        bag.set("nodeType", Prop::Val(Val::Str(node_type.to_owned())));
        self.set_parent(&mut bag);
        self.set_wrap(&mut bag);
        self.check_alias(&bag, Some(&alias));
        self.model.boundaries[i] = bag;
        self.enter(alias);
    }

    /// `popBoundaryParseStack`.
    pub fn pop_boundary(&mut self) {
        self.current = self.parent.clone();
        self.boundary_stack.pop();
        self.parent = self.boundary_stack.pop().flatten();
        self.boundary_stack.push(self.parent.clone());
    }

    /// `addRel`.
    pub fn add_rel(&mut self, kind: &str, args: &[Arg]) {
        let arg = |i: usize| args.get(i).cloned().flatten();
        let (Some(from), Some(to), Some(label)) = (arg(0), arg(1), arg(2)) else {
            return;
        };
        let i = match self.rel_at(Some(&from), Some(&to)) {
            Some(i) => i,
            None => {
                self.model.rels.push(Bag::default());
                let i = self.model.rels.len() - 1;
                self.rel_index.entry((from.key(), to.key())).or_insert(i);
                i
            }
        };
        let mut rel = std::mem::take(&mut self.model.rels[i]);
        rel.set("type", Prop::Val(Val::Str(kind.to_owned())));
        rel.set("from", Prop::Val(from.clone()));
        rel.set("to", Prop::Val(to.clone()));
        rel.set("label", Prop::Text(label));
        Self::text_attr(&mut rel, "techn", &arg(3), Some(""), true);
        Self::text_attr(&mut rel, "descr", &arg(4), Some(""), true);
        Self::assign(
            &mut rel,
            &[("sprite", &arg(5)), ("tags", &arg(6)), ("link", &arg(7))],
        );
        self.set_wrap(&mut rel);
        if rel.val("from") != Some(&from) || rel.val("to") != Some(&to) {
            self.scan = true;
        }
        self.model.rels[i] = rel;
    }

    /// `updateElStyle`.
    pub fn update_el_style(&mut self, args: &[Arg]) {
        let arg = |i: usize| args.get(i).cloned().flatten();
        let name = arg(0);
        let bag = match self.shape_at(name.as_ref()) {
            Some(i) => &mut self.model.shapes[i],
            None => match self.boundary_at(name.as_ref()) {
                Some(i) => &mut self.model.boundaries[i],
                None => return,
            },
        };
        let alias = bag.val("alias").cloned();
        for (i, field) in [
            "bgColor",
            "fontColor",
            "borderColor",
            "shadowing",
            "shape",
            "sprite",
            "techn",
            "legendText",
            "legendSprite",
        ]
        .iter()
        .enumerate()
        {
            match arg(i + 1) {
                None => {}
                Some(Val::Kv { key, value, .. }) => bag.set(&key, Prop::Val(Val::Str(value))),
                Some(v) => bag.set(field, Prop::Val(v)),
            }
        }
        if bag.val("alias") != alias.as_ref() {
            self.scan = true;
        }
    }

    /// `updateRelStyle`.
    pub fn update_rel_style(&mut self, args: &[Arg]) {
        let arg = |i: usize| args.get(i).cloned().flatten();
        let (from, to) = (arg(0), arg(1));
        let Some(i) = self.rel_at(from.as_ref(), to.as_ref()) else {
            return;
        };
        let rel = &mut self.model.rels[i];
        for (i, field) in ["textColor", "lineColor", "offsetX", "offsetY"]
            .iter()
            .enumerate()
        {
            let number = i >= 2;
            match arg(i + 2) {
                None => {}
                Some(Val::Kv { key, value, .. }) => rel.set(
                    &key,
                    if number {
                        Prop::Num(parse_int(&value))
                    } else {
                        Prop::Val(Val::Str(value))
                    },
                ),
                Some(v) => rel.set(
                    field,
                    if number {
                        Prop::Num(parse_int(&v.js_string()))
                    } else {
                        Prop::Val(v)
                    },
                ),
            }
        }
        if rel.val("from") != from.as_ref() || rel.val("to") != to.as_ref() {
            self.scan = true;
        }
    }

    /// `updateLayoutConfig`.
    pub fn update_layout_config(&mut self, args: &[Arg]) {
        let read = |a: Option<&Arg>| -> f64 {
            match a {
                Some(Some(Val::Kv { value, .. })) => parse_int(value),
                Some(Some(Val::Str(s))) => parse_int(s),
                // `parseInt(undefined)`.
                _ => f64::NAN,
            }
        };
        let shapes = read(args.first());
        let boundaries = read(args.get(1));
        if shapes >= 1.0 {
            self.model.shape_in_row = shapes;
        }
        if boundaries >= 1.0 {
            self.model.boundary_in_row = boundaries;
        }
    }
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
}
