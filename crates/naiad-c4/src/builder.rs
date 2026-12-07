// Ported from @mermaid-js/diagram-c4 13.0.0-beta.5, `src/parser/build.ts` and
// `src/parser/slots.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The model, built statement by statement: v12's DB with upstream's changes (named arguments
//! where an alias or label belongs, offsets as numbers, unknown relation ends as diagnostics).
//! Each macro reads its arguments by a slot table.

use std::collections::HashMap;

use naiad_core::Severity;

use crate::model::{Bag, C4_NODE_KINDS, C4Model, ItemType, is_element_kind, parse_int};

/// A diagnostic in UTF-16 offsets.
#[derive(Debug, Clone)]
pub struct Diag {
    pub code: String,
    pub message: String,
    pub severity: Severity,
    pub range: (usize, usize),
}

/// One argument as read: positional (`name` none) or `$name="value"`.
#[derive(Debug, Clone)]
pub struct Arg {
    pub name: Option<String>,
    pub value: String,
    pub range: (usize, usize),
    /// A quoted value that is a markdown string (spec #1368).
    pub markdown: bool,
}

/// One slot of a macro's arguments.
#[derive(Clone, Copy)]
pub struct Slot {
    name: &'static str,
    /// A text slot with v12's empty default.
    blank: bool,
    /// Read and ignored.
    dropped: bool,
}

const fn slot(name: &'static str) -> Slot {
    Slot {
        name,
        blank: false,
        dropped: false,
    }
}

const fn blank(name: &'static str) -> Slot {
    Slot {
        name,
        blank: true,
        dropped: false,
    }
}

/// A macro's slots, and the names v12 set after the arguments.
pub struct Table {
    slots: &'static [Slot],
    set_after: &'static [&'static str],
}

const ELEMENT_LAST: &[&str] = &["typeC4Shape", "parentBoundary", "wrap"];
const BOUNDARY_LAST: &[&str] = &["parentBoundary", "wrap"];
const NODE_LAST: &[&str] = &["parentBoundary", "wrap", "nodeType"];
const RELATION_LAST: &[&str] = &["wrap"];
const NO_NAMES: &[&str] = &[];

/// `Person(alias, label, descr?, sprite?, tags?, link?)` and the systems.
pub const ELEMENT: Table = Table {
    slots: &[
        slot("alias"),
        slot("label"),
        blank("descr"),
        slot("sprite"),
        slot("tags"),
        slot("link"),
    ],
    set_after: ELEMENT_LAST,
};

/// Containers and components: `techn?` before `descr?`.
pub const TECHN_ELEMENT: Table = Table {
    slots: &[
        slot("alias"),
        slot("label"),
        blank("techn"),
        blank("descr"),
        slot("sprite"),
        slot("tags"),
        slot("link"),
    ],
    set_after: ELEMENT_LAST,
};

const BOUNDARY: Table = Table {
    slots: &[
        slot("alias"),
        slot("label"),
        slot("type"),
        slot("tags"),
        slot("link"),
    ],
    set_after: BOUNDARY_LAST,
};

const NODE: Table = Table {
    slots: &[
        slot("alias"),
        slot("label"),
        slot("type"),
        blank("descr"),
        Slot {
            name: "sprite",
            blank: false,
            dropped: true,
        },
        slot("tags"),
        slot("link"),
    ],
    set_after: NODE_LAST,
};

const REL: Table = Table {
    slots: &[
        slot("from"),
        slot("to"),
        slot("label"),
        blank("techn"),
        blank("descr"),
        slot("sprite"),
        slot("tags"),
        slot("link"),
    ],
    set_after: RELATION_LAST,
};

const ELEMENT_STYLE: Table = Table {
    slots: &[
        slot("elementName"),
        slot("bgColor"),
        slot("fontColor"),
        slot("borderColor"),
        slot("shadowing"),
        slot("shape"),
        slot("sprite"),
        slot("techn"),
        slot("legendText"),
        slot("legendSprite"),
    ],
    set_after: NO_NAMES,
};

const REL_STYLE: Table = Table {
    slots: &[
        slot("from"),
        slot("to"),
        slot("textColor"),
        slot("lineColor"),
        slot("offsetX"),
        slot("offsetY"),
    ],
    set_after: NO_NAMES,
};

/// The fields a named argument sets on an element or a boundary.
const ELEMENT_FIELDS: &[&str] = &[
    "label",
    "descr",
    "techn",
    "type",
    "sprite",
    "tags",
    "link",
    "bgColor",
    "fontColor",
    "borderColor",
    "shadowing",
    "shape",
    "legendText",
    "legendSprite",
];

/// The text fields a named argument sets on a relation.
const RELATION_FIELDS: &[&str] = &[
    "label",
    "descr",
    "techn",
    "sprite",
    "tags",
    "link",
    "textColor",
    "lineColor",
];

const OFFSETS: &[&str] = &["offsetX", "offsetY"];

fn structural(item: ItemType) -> &'static [&'static str] {
    match item {
        ItemType::Element => &["alias", "parentBoundary", "typeC4Shape", "wrap"],
        ItemType::Boundary => &["alias", "parentBoundary", "nodeType", "wrap"],
        ItemType::Relation => &["type", "from", "to", "wrap"],
    }
}

#[derive(PartialEq, Eq)]
enum Route {
    Offset,
    Again,
    Structure,
    Field,
    Extra,
}

fn name_route(item: ItemType, name: &str, set_after: &[&str]) -> Route {
    if item == ItemType::Relation && OFFSETS.contains(&name) {
        return Route::Offset;
    }
    if structural(item).contains(&name) {
        return if set_after.contains(&name) {
            Route::Again
        } else {
            Route::Structure
        };
    }
    let fields = if item == ItemType::Relation {
        RELATION_FIELDS
    } else {
        ELEMENT_FIELDS
    };
    if fields.contains(&name) {
        Route::Field
    } else {
        Route::Extra
    }
}

/// A boundary macro: its type, the type spliced in as the third argument, its node kind.
#[derive(Clone, Copy)]
pub struct BoundaryMacro {
    pub type_: &'static str,
    pub splice: Option<&'static str>,
    pub node_kind: Option<&'static str>,
}

/// An item being set: its type and index.
#[derive(Clone, Copy)]
struct Item {
    ty: ItemType,
    index: usize,
}

/// One parse's model, built statement by statement.
pub struct Builder {
    pub diags: Vec<Diag>,
    ids: HashMap<String, usize>,
    styles: usize,
    pub elements: Vec<Bag>,
    pub boundaries: Vec<Bag>,
    pub relations: Vec<Bag>,
    shape_in_row: Option<f64>,
    boundary_in_row: Option<f64>,
    relation_at: Vec<(usize, usize)>,
    element_index: HashMap<String, usize>,
    boundary_index: HashMap<String, usize>,
    /// The relations between each pair of ends, by statement order (a pair can have several).
    relation_index: HashMap<String, HashMap<String, Vec<usize>>>,
    top_direction: Option<String>,
    held: Vec<i64>,
}

/// `%`, `>`, `@` and `#` percent-encoded.
fn esc(name: &str) -> String {
    if !name.contains(['%', '>', '@', '#']) {
        return name.to_owned();
    }
    let mut out = String::with_capacity(name.len() + 4);
    for c in name.chars() {
        if matches!(c, '%' | '>' | '@' | '#') {
            out.push_str(&format!("%{:X}", c as u32));
        } else {
            out.push(c);
        }
    }
    out
}

impl Builder {
    pub fn new() -> Self {
        Self {
            diags: Vec::new(),
            ids: HashMap::new(),
            styles: 0,
            elements: Vec::new(),
            boundaries: Vec::new(),
            relations: Vec::new(),
            shape_in_row: None,
            boundary_in_row: None,
            relation_at: Vec::new(),
            element_index: HashMap::new(),
            boundary_index: HashMap::new(),
            relation_index: HashMap::new(),
            top_direction: None,
            held: Vec::new(),
        }
    }

    pub fn error(&mut self, code: &str, message: String, range: (usize, usize)) {
        self.diags.push(Diag {
            code: code.into(),
            message,
            severity: Severity::Error,
            range,
        });
    }

    pub fn warning(&mut self, code: &str, message: String, range: (usize, usize)) {
        self.diags.push(Diag {
            code: code.into(),
            message,
            severity: Severity::Warning,
            range,
        });
    }

    pub fn has_errors(&self) -> bool {
        self.diags.iter().any(|d| d.severity == Severity::Error)
    }

    fn next_id(&mut self, base: String) -> String {
        let n = self.ids.entry(base.clone()).or_insert(0);
        *n += 1;
        if *n == 1 {
            base
        } else {
            format!("{base}@{}", *n)
        }
    }

    /// A style statement's AST id.
    pub fn style_id(&mut self) -> String {
        self.styles += 1;
        format!("style:{}", self.styles)
    }

    fn bag(&mut self, item: Item) -> &mut Bag {
        match item.ty {
            ItemType::Element => &mut self.elements[item.index],
            ItemType::Boundary => &mut self.boundaries[item.index],
            ItemType::Relation => &mut self.relations[item.index],
        }
    }

    // ---- fields -------------------------------------------------------------------------

    /// Sets named value `name`: structure, a known field, else `extra`.
    fn set(
        &mut self,
        item: Item,
        name: &str,
        (value, markdown): (&str, bool),
        at: (usize, usize),
        last: &[&str],
    ) {
        if name == "__proto__" {
            self.warning(
                "C4_NAME_RESERVED",
                "`$__proto__` sets no field; it is kept as an unknown name (mermaid@12 failed on it)."
                    .into(),
                at,
            );
        }
        match name_route(item.ty, name, last) {
            Route::Again => {}
            Route::Structure => self.structure(item, name, value, at, last),
            Route::Field => {
                let bag = self.bag(item);
                bag.set_field(name, value.to_owned());
                bag.mark(name, markdown);
            }
            Route::Offset | Route::Extra => {
                let bag = self.bag(item);
                match bag.extra_index.get(name) {
                    Some(&i) => bag.extra[i] = (name.to_owned(), value.to_owned()),
                    None => {
                        bag.extra_index.insert(name.to_owned(), bag.extra.len());
                        bag.extra.push((name.to_owned(), value.to_owned()));
                    }
                }
            }
        }
    }

    /// A name for the structure, as v12 took it; where v12's value would break the model, the
    /// structure is kept with a warning.
    fn structure(
        &mut self,
        item: Item,
        name: &str,
        value: &str,
        at: (usize, usize),
        last: &[&str],
    ) {
        if name == "wrap" {
            self.kept(
                name,
                value,
                at,
                "changes nothing",
                "wrapping follows the `c4.wrap` config",
            );
        } else if item.ty == ItemType::Relation {
            if name == "type" {
                self.bag(item).kind = value.to_owned();
            } else {
                let r = &self.relations[item.index];
                let from = if name == "from" {
                    value.to_owned()
                } else {
                    r.from.clone()
                };
                let to = if name == "to" {
                    value.to_owned()
                } else {
                    r.to.clone()
                };
                self.relation_ends(item.index, from, to);
            }
        } else if name == "alias" {
            self.rename(item, value, at, name, last);
        } else if name == "parentBoundary" {
            let parent = match self.boundary_index.get(value) {
                Some(&i) => Some(i as i64),
                None => (value == "global").then_some(-1),
            };
            match parent {
                None => self.kept(
                    name,
                    value,
                    at,
                    "changes nothing",
                    &format!("no boundary has the alias `{value}`"),
                ),
                Some(p) => self.set_parent(item, p),
            }
        } else if item.ty == ItemType::Element {
            if is_element_kind(value) {
                self.bag(item).kind = value.to_owned();
            } else {
                self.kept(
                    name,
                    value,
                    at,
                    "changes nothing",
                    &format!("`{value}` is not an element kind"),
                );
            }
        } else if C4_NODE_KINDS.contains(&value) {
            self.bag(item).node_kind = Some(value.to_owned());
        } else {
            self.kept(
                name,
                value,
                at,
                "changes nothing",
                &format!("`{value}` is not a deployment node kind (`node`, `nodeL`, `nodeR`)"),
            );
        }
    }

    fn kept(&mut self, name: &str, value: &str, at: (usize, usize), what: &str, why: &str) {
        self.warning(
            "C4_STRUCTURE_KEPT",
            format!("`${name}=\"{value}\"` {what}: {why}."),
            at,
        );
    }

    /// `$alias`: the item takes the new alias, and statements after it find it by that one.
    fn rename(&mut self, item: Item, alias: &str, at: (usize, usize), name: &str, last: &[&str]) {
        let old = self.bag(item).alias.clone();
        let index = if item.ty == ItemType::Element {
            &mut self.element_index
        } else {
            &mut self.boundary_index
        };
        if index.get(&old) == Some(&item.index) {
            index.remove(&old);
        }
        match index.get(alias) {
            Some(&other) if other <= item.index => {}
            _ => {
                index.insert(alias.to_owned(), item.index);
            }
        }
        self.bag(item).alias = alias.to_owned();
        if item.ty == ItemType::Boundary
            && (!last.is_empty() || self.held.get(item.index).copied().unwrap_or(0) > 0)
        {
            self.kept(
                name,
                alias,
                at,
                "renames the boundary, and its statements stay in it",
                "mermaid@12 left them outside the diagram",
            );
        }
    }

    fn set_parent(&mut self, item: Item, parent: i64) {
        let old = self.bag(item).parent;
        if old >= 0 {
            let o = old as usize;
            if self.held.len() <= o {
                self.held.resize(o + 1, i64::MIN);
            }
            let h = if self.held[o] == i64::MIN {
                1
            } else {
                self.held[o]
            };
            self.held[o] = h - 1;
        }
        if parent >= 0 {
            let p = parent as usize;
            if self.held.len() <= p {
                self.held.resize(p + 1, i64::MIN);
            }
            let h = if self.held[p] == i64::MIN {
                0
            } else {
                self.held[p]
            };
            self.held[p] = h + 1;
        }
        self.bag(item).parent = parent;
    }

    /// The relations between `from` and `to` written so far, in statement order.
    fn between(&mut self, from: &str, to: &str) -> &mut Vec<usize> {
        self.relation_index
            .entry(from.to_owned())
            .or_default()
            .entry(to.to_owned())
            .or_default()
    }

    /// A relation's ends, re-indexed: it is found by the new pair from now on.
    fn relation_ends(&mut self, i: usize, from: String, to: String) {
        let (rf, rt) = (self.relations[i].from.clone(), self.relations[i].to.clone());
        let old = self.between(&rf, &rt);
        if let Some(was) = old.iter().position(|&o| o == i) {
            old.remove(was);
        }
        let next = self.between(&from, &to);
        let at = next.iter().position(|&o| o > i).unwrap_or(next.len());
        next.insert(at, i);
        self.relations[i].from = from;
        self.relations[i].to = to;
    }

    /// A named argument: on a relation an offset is a number; any other name sets its field.
    fn named(&mut self, item: Item, arg: &Arg, last: &[&str]) {
        let name = arg.name.as_deref().unwrap_or("");
        if item.ty == ItemType::Relation && name_route(item.ty, name, last) == Route::Offset {
            self.offset(item, name, &arg.value, arg.range);
        } else {
            self.set(item, name, (&arg.value, arg.markdown), arg.range, last);
        }
    }

    /// An offset as v12's renderer read it, 0 when it is not a number.
    fn offset(&mut self, item: Item, field: &str, text: &str, at: (usize, usize)) {
        let n = parse_int(text);
        if n.is_nan() {
            self.warning(
                "C4_OFFSET_INVALID",
                format!("`{field}` takes a whole number of pixels; `{text}` counts as 0."),
                at,
            );
        }
        let v = if n.is_nan() { 0.0 } else { n };
        let bag = self.bag(item);
        if field == "offsetX" {
            bag.offset_x = Some(v);
        } else {
            bag.offset_y = Some(v);
        }
    }

    /// A named argument where an alias, a relation end or a label belongs.
    fn moved(&mut self, arg: &Arg, slot: &str) {
        let name = arg.name.as_deref().unwrap_or("");
        self.warning(
            "C4_NAMED_ARGUMENT_MOVED",
            format!(
                "`${name}` is written where the {slot} belongs: it sets `{name}`, and the {slot} is empty."
            ),
            arg.range,
        );
    }

    /// The label slot: positional text, empty when left out, a named argument moved.
    fn label(&mut self, item: Item, arg: Option<&Arg>, last: &[&str]) {
        self.bag(item).set_field("label", String::new());
        self.bag(item).mark("label", false);
        let Some(arg) = arg else { return };
        if arg.name.is_none() {
            self.bag(item).set_field("label", arg.value.clone());
            self.bag(item).mark("label", arg.markdown);
            return;
        }
        self.moved(arg, "label");
        self.named(item, arg, last);
    }

    /// Slots `from` to `to` of `table`, each read into its field.
    fn rest(&mut self, item: Item, args: &[Arg], table: &Table, from: usize, to: Option<usize>) {
        for k in from..to.unwrap_or(table.slots.len()) {
            let s = table.slots[k];
            if s.dropped {
                continue;
            }
            let arg = args.get(k);
            match arg {
                None => {
                    if s.blank && self.bag(item).field(s.name).is_none() {
                        self.bag(item).set_field(s.name, String::new());
                    }
                }
                Some(arg) => {
                    if arg.name.is_none() {
                        self.bag(item).set_field(s.name, arg.value.clone());
                        self.bag(item).mark(s.name, arg.markdown);
                    } else {
                        self.named(item, arg, table.set_after);
                    }
                }
            }
        }
    }

    /// An alias as written, or none for a named argument there (moved).
    fn alias(&mut self, arg: Option<&Arg>, slot: &str) -> Option<String> {
        match arg {
            None => Some(String::new()),
            Some(a) if a.name.is_none() => Some(a.value.clone()),
            Some(a) => {
                self.moved(a, slot);
                None
            }
        }
    }

    // ---- statements ---------------------------------------------------------------------

    /// An element macro. Returns whether the statement made the element (an alias named
    /// again updates the one there is).
    pub fn element(&mut self, kind: &str, table: &Table, args: &[Arg], parent: i64) -> bool {
        let written = self.alias(args.first(), "alias");
        let alias = written.clone().unwrap_or_default();
        let found = written
            .as_ref()
            .and_then(|_| self.element_index.get(&alias).copied());
        let first = found.is_none();
        let i = match found {
            Some(i) => i,
            None => {
                let i = self.elements.len();
                let mut bag = Bag {
                    alias: alias.clone(),
                    kind: kind.to_owned(),
                    parent: -1,
                    ..Bag::default()
                };
                bag.set_field("label", String::new());
                self.elements.push(bag);
                if written.is_some() {
                    self.element_index.insert(alias.clone(), i);
                }
                i
            }
        };
        let item = Item {
            ty: ItemType::Element,
            index: i,
        };
        let ast = self.next_id(format!("element:{}", esc(&alias)));
        if first {
            self.elements[i].ast = ast;
        }
        if written.is_none()
            && let Some(a) = args.first()
        {
            self.named(item, a, table.set_after);
        }
        self.label(item, args.get(1), table.set_after);
        self.rest(item, args, table, 2, None);
        self.elements[i].kind = kind.to_owned();
        self.set_parent(item, parent);
        first
    }

    /// A boundary or deployment node. Returns its index (the parent of the statements in its
    /// braces), and whether the statement made it.
    pub fn boundary(
        &mut self,
        mac: BoundaryMacro,
        args: &[Arg],
        end: usize,
        parent: i64,
    ) -> (usize, bool) {
        let mut args = args.to_vec();
        if let Some(splice) = mac.splice {
            let at = 2.min(args.len());
            args.insert(
                at,
                Arg {
                    name: None,
                    value: splice.to_owned(),
                    range: (end, end),
                    markdown: false,
                },
            );
        }
        let table = if mac.node_kind.is_none() {
            &BOUNDARY
        } else {
            &NODE
        };
        let last = table.set_after;
        let name = self.alias(args.first(), "alias");
        let alias = name.clone().unwrap_or_default();
        let found = name
            .as_ref()
            .and_then(|_| self.boundary_index.get(&alias).copied());
        let first = found.is_none();
        let i = match found {
            Some(i) => i,
            None => {
                let i = self.boundaries.len();
                let mut bag = Bag {
                    alias: alias.clone(),
                    parent: -1,
                    ..Bag::default()
                };
                bag.set_field("label", String::new());
                self.boundaries.push(bag);
                if name.is_some() {
                    self.boundary_index.insert(alias.clone(), i);
                }
                i
            }
        };
        let item = Item {
            ty: ItemType::Boundary,
            index: i,
        };
        let ast = self.next_id(format!("boundary:{}", esc(&alias)));
        if first {
            self.boundaries[i].ast = ast;
        }
        if name.is_none()
            && let Some(a) = args.first()
        {
            let a = a.clone();
            self.named(item, &a, last);
        }
        self.label(item, args.get(1), last);
        if args.get(2).is_none() {
            self.boundaries[i].set_field("type", mac.type_.to_owned());
            self.boundaries[i].mark("type", false);
        }
        self.rest(item, &args, table, 2, None);
        if let Some(k) = mac.node_kind {
            self.boundaries[i].node_kind = Some(k.to_owned());
        }
        self.set_parent(item, parent);
        (i, first)
    }

    /// A relation; nothing when v12 dropped it (without its three first arguments). Whether
    /// it made one.
    pub fn relation(&mut self, kind: &str, args: &[Arg], at: (usize, usize)) -> bool {
        if args.len() < 3 {
            return false;
        }
        let from_written = self.alias(args.first(), "start of the relation");
        let to_written = self.alias(args.get(1), "end of the relation");
        let from = from_written.clone().unwrap_or_default();
        let to = to_written.clone().unwrap_or_default();
        let known = from_written.is_some() && to_written.is_some();
        // Each statement is a relation of its own.
        let i = self.relations.len();
        let ast = self.next_id(format!("rel:{}->{}", esc(&from), esc(&to)));
        let mut bag = Bag {
            ast,
            kind: kind.to_owned(),
            from: from.clone(),
            to: to.clone(),
            ..Bag::default()
        };
        bag.set_field("label", String::new());
        self.relations.push(bag);
        self.relation_at.push(at);
        if known {
            self.between(&from, &to).push(i);
        }
        let item = Item {
            ty: ItemType::Relation,
            index: i,
        };
        if from_written.is_none() {
            self.named(item, &args[0], REL.set_after);
        }
        if to_written.is_none() {
            self.named(item, &args[1], REL.set_after);
        }
        self.label(item, args.get(2), REL.set_after);
        self.rest(item, args, &REL, 3, None);
        true
    }

    /// `UpdateElementStyle`: on the element with that alias, else the boundary.
    pub fn element_style(&mut self, args: &[Arg]) {
        let Some(target) = args.first() else { return };
        if target.name.is_some() {
            return;
        }
        let item = if let Some(&i) = self.element_index.get(&target.value) {
            Item {
                ty: ItemType::Element,
                index: i,
            }
        } else if let Some(&j) = self.boundary_index.get(&target.value) {
            Item {
                ty: ItemType::Boundary,
                index: j,
            }
        } else {
            return;
        };
        self.rest(item, args, &ELEMENT_STYLE, 1, None);
    }

    /// `UpdateRelStyle(from, to, textColor?, lineColor?, offsetX?, offsetY?)`.
    pub fn rel_style(&mut self, args: &[Arg]) {
        let (Some(from), Some(to)) = (args.first(), args.get(1)) else {
            return;
        };
        if from.name.is_some() || to.name.is_some() {
            return;
        }
        // Every relation between the pair written so far, listed before any is styled: a
        // `$from` or `$to` among the arguments moves each out of that list.
        let list = self
            .relation_index
            .get(&from.value)
            .and_then(|m| m.get(&to.value))
            .cloned()
            .unwrap_or_default();
        for i in list {
            let item = Item {
                ty: ItemType::Relation,
                index: i,
            };
            self.rest(item, args, &REL_STYLE, 2, Some(4));
            // A positional offset slot reads a number; a named argument sets the field it
            // names in any slot (D808).
            #[allow(clippy::needless_range_loop)] // `k` indexes the arguments too
            for k in 4..REL_STYLE.slots.len() {
                let Some(arg) = args.get(k) else { continue };
                match arg.name.as_deref() {
                    Some(name) if !OFFSETS.contains(&name) => {
                        self.named(item, arg, REL_STYLE.set_after);
                    }
                    name => {
                        let name = name.unwrap_or(REL_STYLE.slots[k].name).to_owned();
                        self.offset(item, &name, &arg.value, arg.range);
                    }
                }
            }
        }
    }

    /// `UpdateLayoutConfig(c4ShapeInRow?, c4BoundaryInRow?)`.
    pub fn layout(&mut self, args: &[Arg]) {
        let value = |a: Option<&Arg>| match a {
            None => f64::NAN,
            Some(a) if a.name.as_deref() == Some("__proto__") => f64::NAN,
            Some(a) => parse_int(&a.value),
        };
        let shapes = value(args.first());
        let bounds = value(args.get(1));
        if shapes >= 1.0 {
            self.shape_in_row = Some(shapes);
        }
        if bounds >= 1.0 {
            self.boundary_in_row = Some(bounds);
        }
    }

    /// A relation whose end names no element or boundary is an error; `excused` aliases (a
    /// statement that failed may have defined them) are not reported.
    pub fn finish(&mut self, excused: impl Fn(&str) -> bool) {
        for i in 0..self.relations.len() {
            let known = |a: &str| {
                self.element_index.contains_key(a)
                    || self.boundary_index.contains_key(a)
                    || excused(a)
            };
            let r = &self.relations[i];
            if known(&r.from) && known(&r.to) {
                continue;
            }
            let message = format!(
                "C4 rel \"{}\" -> \"{}\" references an unknown shape or boundary",
                r.from, r.to
            );
            let at = self.relation_at.get(i).copied().unwrap_or((0, 0));
            self.error("C4_UNKNOWN_END", message, at);
        }
    }

    /// A `direction` statement: boundary `index`'s (-1: the top level's).
    pub fn direction(&mut self, index: i64, direction: &str) {
        if index == -1 {
            self.top_direction = Some(direction.to_owned());
        } else if let Some(b) = usize::try_from(index)
            .ok()
            .and_then(|i| self.boundaries.get_mut(i))
        {
            b.direction = Some(direction.to_owned());
        }
    }

    /// The model's items, row counts and top-level direction.
    pub fn model(self) -> C4Model {
        C4Model {
            elements: self.elements,
            boundaries: self.boundaries,
            relations: self.relations,
            shape_in_row: self.shape_in_row,
            boundary_in_row: self.boundary_in_row,
            direction: self.top_direction,
            ..C4Model::default()
        }
    }
}
