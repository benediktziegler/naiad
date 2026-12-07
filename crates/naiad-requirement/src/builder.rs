// Ported from @mermaid-js/diagram-requirement 13.0.0-alpha.1, `src/parser/builder.ts`,
// `src/parser/ids.ts`, `src/parser/boxes.ts`, `src/codes.ts` and `src/limits.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! v12's DB actions, with upstream's warnings for what v12 dropped silently: styling lost to
//! the order of the text, duplicate and shared names, and relations to unknown names.

use std::collections::{HashMap, HashSet};

use naiad_core::limits::limit_breach;

use crate::model::{
    BoxFields, MarkdownField, Relation, ReqBox, RequirementClass, RequirementModel,
};

/// Styling lost to v12's order: a `style`, `class` or `:::` that names a box before it is
/// defined (or one never defined), and a `classDef default` that reaches only the boxes
/// defined before it.
pub const REQUIREMENT_STYLE_DROPPED: &str = "REQUIREMENT_STYLE_DROPPED";
/// Relations whose source or target names no requirement or element.
pub const REQUIREMENT_UNKNOWN_NODE: &str = "REQUIREMENT_UNKNOWN_NODE";
/// A requirement or element defined twice: the first definition is kept.
pub const REQUIREMENT_DUPLICATE: &str = "REQUIREMENT_DUPLICATE";
/// A requirement and an element of one name: relations and styling reach the requirement.
pub const REQUIREMENT_SHARED_NAME: &str = "REQUIREMENT_SHARED_NAME";
/// Style copies one parse may make before the rest are left out (Pele's limit).
pub const MAX_STYLE_COPIES: usize = 1_000_000;

/// The lost names a message names; the rest are counted.
const LOST_NAMES_SHOWN: usize = 5;

/// A range in UTF-16 units.
pub type Span = (usize, usize);

/// Where a DB call comes from: its statement (by number), AST id and range.
#[derive(Clone, Debug)]
pub struct At {
    pub statement: usize,
    pub ast: String,
    pub range: Span,
}

/// A warning in UTF-16 units.
pub struct Warning {
    pub code: &'static str,
    pub message: String,
    pub range: Span,
}

/// `"a"`, `"a" and "b"`, `"a", "b" and "c"`.
fn quoted_list(names: &[&str]) -> String {
    let q: Vec<String> = names.iter().map(|n| format!("\"{n}\"")).collect();
    match q.split_last() {
        None => String::new(),
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
    }
}

/// A name with `%`, `>`, `@` and `#` percent-encoded (core's AST id escape).
fn escape_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        match c {
            '%' | '>' | '@' | '#' => out.push_str(&format!("%{:X}", c as u32)),
            _ => out.push(c),
        }
    }
    out
}

/// Hands out the named AST ids of one parse.
#[derive(Default)]
pub struct NameIds {
    seen: HashMap<String, usize>,
}

impl NameIds {
    fn bump(&mut self, id: String) -> String {
        let n = self.seen.entry(id.clone()).or_insert(0);
        *n += 1;
        if *n == 1 { id } else { format!("{id}@{n}") }
    }

    /// `<prefix>:<name>`, then `@2`, `@3`, …
    pub fn named(&mut self, prefix: &str, name: &str) -> String {
        self.bump(format!("{prefix}:{}", escape_name(name)))
    }

    /// `relation:<src>-><dst>`, then `@2`, `@3`, …
    pub fn relation(&mut self, src: &str, dst: &str) -> String {
        self.bump(format!(
            "relation:{}->{}",
            escape_name(src),
            escape_name(dst)
        ))
    }
}

/// A box: whether it is an element, and its index in that list.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct BoxRef(bool, usize);

struct Lost {
    statement: usize,
    range: Span,
    what: &'static str,
    names: Vec<String>,
    rest: usize,
}

struct Duplicate {
    range: Span,
    first: Span,
    element: bool,
    name: String,
}

struct Shared {
    range: Span,
    other: Span,
    name: String,
}

struct PendingRelation {
    kind: String,
    src: String,
    dst: String,
    at: At,
}

/// v12's requirement DB.
pub struct RequirementBuilder {
    requirements: Vec<ReqBox>,
    elements: Vec<ReqBox>,
    /// Each box's definition range.
    ranges: HashMap<BoxRef, Span>,
    req_by_name: HashMap<String, usize>,
    el_by_name: HashMap<String, usize>,
    relations: Vec<PendingRelation>,
    classes: Vec<RequirementClass>,
    class_index: HashMap<String, usize>,
    boxes: usize,
    /// The boxes that have each class, in the order they got it.
    by_class: HashMap<String, (Vec<BoxRef>, HashSet<BoxRef>)>,
    first_of: HashMap<String, Span>,
    direction: String,
    acc_title: String,
    acc_descr: String,
    max_copies: usize,
    copies: usize,
    current: Span,
    overflow: Option<(usize, usize)>,
    lost: Vec<Lost>,
    /// `classDef default` statements: (statement, range, boxes then).
    defaults: Vec<(usize, Span, usize)>,
    /// Box names and ranges in definition order.
    order: Vec<(String, Span)>,
    duplicates: Vec<Duplicate>,
    shared: Vec<Shared>,
    /// The integrator's caps on boxes (`maxNodes`) and relationships (`maxEdges`).
    pub max_nodes: f64,
    pub max_edges: f64,
    /// The `NODE_LIMIT` and `EDGE_LIMIT` errors, as they were found.
    pub limits: Vec<(&'static str, String, Span)>,
}

impl RequirementBuilder {
    pub fn new(max_copies: usize) -> Self {
        Self {
            requirements: Vec::new(),
            elements: Vec::new(),
            ranges: HashMap::new(),
            req_by_name: HashMap::new(),
            el_by_name: HashMap::new(),
            relations: Vec::new(),
            classes: Vec::new(),
            class_index: HashMap::new(),
            boxes: 0,
            by_class: HashMap::new(),
            first_of: HashMap::new(),
            direction: "TB".into(),
            acc_title: String::new(),
            acc_descr: String::new(),
            max_copies,
            copies: 0,
            current: (0, 0),
            overflow: None,
            lost: Vec::new(),
            defaults: Vec::new(),
            order: Vec::new(),
            duplicates: Vec::new(),
            shared: Vec::new(),
            max_nodes: f64::INFINITY,
            max_edges: f64::INFINITY,
            limits: Vec::new(),
        }
    }

    // ---- v12's calls ----------------------------------------------------------------------

    /// v12 `addRequirement` / `addElement`: the first definition of a name wins.
    pub fn add_box(
        &mut self,
        name: &str,
        at: &At,
        fields: BoxFields,
        markdown: Vec<MarkdownField>,
    ) {
        let element = matches!(fields, BoxFields::Element { .. });
        let (own, other) = if element {
            (&self.el_by_name, &self.req_by_name)
        } else {
            (&self.req_by_name, &self.el_by_name)
        };
        if let Some(&i) = own.get(name) {
            let first = self.ranges[&BoxRef(element, i)];
            self.duplicates.push(Duplicate {
                range: at.range,
                first,
                element,
                name: name.to_owned(),
            });
            return;
        }
        if let Some(&i) = other.get(name) {
            let other = self.ranges[&BoxRef(!element, i)];
            self.shared.push(Shared {
                range: at.range,
                other,
                name: name.to_owned(),
            });
        }
        let list = if element {
            &mut self.elements
        } else {
            &mut self.requirements
        };
        let index = list.len();
        list.push(ReqBox {
            ast: at.ast.clone(),
            name: name.to_owned(),
            classes: vec!["default".into()],
            styles: Vec::new(),
            slot: 0,
            fields,
            markdown,
        });
        if element {
            self.el_by_name.insert(name.to_owned(), index);
        } else {
            self.req_by_name.insert(name.to_owned(), index);
        }
        let r = BoxRef(element, index);
        self.ranges.insert(r, at.range);
        self.boxes += 1;
        // One check per box made; a repeated definition makes none.
        let what = "requirements and elements";
        if let Some(m) = limit_breach(self.boxes, self.max_nodes, what) {
            self.limits.push(("NODE_LIMIT", m, at.range));
        }
        self.order.push((name.to_owned(), at.range));
        self.first_of.entry(name.to_owned()).or_insert(at.range);
        self.has(r, "default");
    }

    /// v12 `addRelationship`: kept whatever its ends name.
    pub fn add_relationship(&mut self, kind: &str, src: &str, dst: &str, at: At) {
        let range = at.range;
        self.relations.push(PendingRelation {
            kind: kind.to_owned(),
            src: src.to_owned(),
            dst: dst.to_owned(),
            at,
        });
        let count = self.relations.len();
        if let Some(m) = limit_breach(count, self.max_edges, "relationships") {
            self.limits.push(("EDGE_LIMIT", m, range));
        }
    }

    fn get(&mut self, r: BoxRef) -> &mut ReqBox {
        if r.0 {
            &mut self.elements[r.1]
        } else {
            &mut self.requirements[r.1]
        }
    }

    /// v12 `setCssStyle`: stops at the first id that names no box yet.
    pub fn set_css_style(&mut self, ids: &[String], styles: &[String], at: &At) {
        self.current = at.range;
        for (k, id) in ids.iter().enumerate() {
            if self.overflow.is_some() {
                break;
            }
            let Some(node) = self.lookup(id) else {
                self.dropped(at, id, "style", ids.len() - k - 1);
                return;
            };
            for s in styles {
                let parts: Vec<String> = s.split(',').map(str::to_owned).collect();
                self.push_styles(node, parts);
            }
        }
    }

    /// v12 `setClass`: skips an id that names no box yet.
    pub fn set_class(&mut self, ids: &[String], class_names: &[String], at: &At) {
        self.current = at.range;
        for id in ids {
            if self.overflow.is_some() {
                return;
            }
            let Some(node) = self.lookup(id) else {
                self.dropped(at, id, "class", 0);
                continue;
            };
            for name in class_names {
                if !self.push_classes(node, name) {
                    return;
                }
                self.has(node, name);
                let styles = self
                    .class_index
                    .get(name)
                    .map(|&i| self.classes[i].styles.clone());
                if let Some(styles) = styles
                    && !self.push_styles(node, styles)
                {
                    return;
                }
            }
        }
    }

    /// v12 `defineClass`: adds the styles to each class and copies them to every box that has
    /// the class now.
    pub fn define_class(&mut self, ids: &[String], styles: &[String], at: &At) {
        self.current = at.range;
        let split: Vec<String> = styles
            .iter()
            .flat_map(|s| s.split(','))
            .map(str::to_owned)
            .collect();
        let text: Vec<String> = styles
            .iter()
            .filter(|s| s.contains("color"))
            .map(|s| s.replacen("fill", "bgFill", 1))
            .collect();
        for id in ids {
            if self.overflow.is_some() {
                return;
            }
            let c = match self.class_index.get(id) {
                Some(&c) => c,
                None => {
                    self.classes.push(RequirementClass {
                        name: id.clone(),
                        styles: Vec::new(),
                        text_styles: Vec::new(),
                    });
                    self.class_index.insert(id.clone(), self.classes.len() - 1);
                    self.classes.len() - 1
                }
            };
            if !self.count(text.len()) {
                return;
            }
            self.classes[c].text_styles.extend(text.iter().cloned());
            if !self.count(styles.len()) {
                return;
            }
            self.classes[c].styles.extend(styles.iter().cloned());
            let holders: Vec<BoxRef> = self
                .by_class
                .get(id)
                .map(|(v, _)| v.clone())
                .unwrap_or_default();
            for b in holders {
                if !self.push_styles(b, split.clone()) {
                    return;
                }
            }
            if id == "default" && self.defaults.last().map(|d| d.0) != Some(at.statement) {
                self.defaults.push((at.statement, at.range, self.boxes));
            }
        }
    }

    pub fn set_direction(&mut self, dir: &str) {
        dir.clone_into(&mut self.direction);
    }

    /// v12 `setAccTitle`: leading blanks off.
    pub fn set_acc_title(&mut self, text: &str) {
        self.acc_title = text
            .trim_start_matches(naiad_core::preprocess::is_space)
            .to_owned();
    }

    /// v12 `setAccDescription`: blanks after each line break off.
    pub fn set_acc_descr(&mut self, text: &str) {
        let mut out = String::with_capacity(text.len());
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\n'
                && chars
                    .peek()
                    .is_some_and(|&d| naiad_core::preprocess::is_space(d))
            {
                out.push('\n');
                while chars
                    .peek()
                    .is_some_and(|&d| naiad_core::preprocess::is_space(d))
                {
                    chars.next();
                }
                continue;
            }
            out.push(c);
        }
        self.acc_descr = out;
    }

    // ---- the model ------------------------------------------------------------------------

    /// The model, the style-copy overflow (limit, count) and the warnings.
    pub fn model(
        mut self,
        title: Option<String>,
        line: &mut dyn FnMut(usize) -> usize,
    ) -> (RequirementModel, Option<(usize, usize)>, Vec<Warning>) {
        let n = self.requirements.len();
        for (k, r) in self.requirements.iter_mut().enumerate() {
            r.slot = k;
        }
        for (k, e) in self.elements.iter_mut().enumerate() {
            e.slot = n + k;
        }
        let pending = std::mem::take(&mut self.relations);
        let mut relations = Vec::with_capacity(pending.len());
        let mut unknown: Vec<(Relation, Span)> = Vec::new();
        for p in pending {
            let from = self.lookup(&p.src).map(|r| self.box_ref(r).ast.clone());
            let to = self.lookup(&p.dst).map(|r| self.box_ref(r).ast.clone());
            let rel = Relation {
                ast: p.at.ast,
                kind: p.kind,
                src: p.src,
                dst: p.dst,
                from,
                to,
            };
            if rel.from.is_none() || rel.to.is_none() {
                unknown.push((rel.clone(), p.at.range));
            }
            relations.push(rel);
        }
        let warnings: Vec<Warning> = [
            self.style_warning(line),
            self.duplicate_warning(line),
            self.shared_warning(line),
            unknown_warning(&unknown),
        ]
        .into_iter()
        .flatten()
        .collect();
        let model = RequirementModel {
            requirements: std::mem::take(&mut self.requirements),
            elements: std::mem::take(&mut self.elements),
            relations,
            classes: std::mem::take(&mut self.classes),
            direction: std::mem::take(&mut self.direction),
            acc_title: std::mem::take(&mut self.acc_title),
            acc_descr: std::mem::take(&mut self.acc_descr),
            title,
            style_copies: None,
            has_style: false,
            has_acc: false,
        };
        (model, self.overflow, warnings)
    }

    // ---- inside ---------------------------------------------------------------------------

    fn box_ref(&self, r: BoxRef) -> &ReqBox {
        if r.0 {
            &self.elements[r.1]
        } else {
            &self.requirements[r.1]
        }
    }

    /// A box of `name`: the requirement, else the element (v12's order).
    fn lookup(&self, name: &str) -> Option<BoxRef> {
        if let Some(&i) = self.req_by_name.get(name) {
            return Some(BoxRef(false, i));
        }
        self.el_by_name.get(name).map(|&i| BoxRef(true, i))
    }

    fn has(&mut self, r: BoxRef, name: &str) {
        let (list, set) = self.by_class.entry(name.to_owned()).or_default();
        if set.insert(r) {
            list.push(r);
        }
    }

    /// Counts `n` copies against the cap; false once past it, with the overflow recorded.
    fn count(&mut self, n: usize) -> bool {
        if self.overflow.is_some() {
            return false;
        }
        if self.copies + n > self.max_copies {
            self.overflow = Some((self.max_copies, self.copies + n));
            return false;
        }
        self.copies += n;
        true
    }

    fn push_styles(&mut self, r: BoxRef, items: Vec<String>) -> bool {
        if !self.count(items.len()) {
            return false;
        }
        self.get(r).styles.extend(items);
        true
    }

    fn push_classes(&mut self, r: BoxRef, name: &str) -> bool {
        if !self.count(1) {
            return false;
        }
        self.get(r).classes.push(name.to_owned());
        true
    }

    /// Records a name a statement lost; one entry per statement.
    fn dropped(&mut self, at: &At, id: &str, what: &'static str, rest: usize) {
        if let Some(last) = self.lost.last_mut()
            && last.statement == at.statement
        {
            last.names.push(id.to_owned());
            last.rest = rest;
            return;
        }
        self.lost.push(Lost {
            statement: at.statement,
            range: at.range,
            what,
            names: vec![id.to_owned()],
            rest,
        });
    }

    fn lost_message(&self, l: &Lost, line: &mut dyn FnMut(usize) -> usize) -> String {
        let mut distinct: Vec<&str> = Vec::new();
        let mut seen = HashSet::new();
        for n in &l.names {
            if seen.insert(n.as_str()) {
                distinct.push(n);
            }
        }
        let shown = &distinct[..distinct.len().min(LOST_NAMES_SHOWN)];
        let more = distinct.len() - shown.len();
        let why: Vec<String> = shown
            .iter()
            .map(|n| match self.first_of.get(*n) {
                Some(b) => format!("\"{n}\" is defined only later, at line {}", line(b.0)),
                None => format!("no requirement or element is named \"{n}\""),
            })
            .collect();
        let names = if more > 0 {
            let q: Vec<String> = shown.iter().map(|n| format!("\"{n}\"")).collect();
            format!("{} and {more} more", q.join(", "))
        } else {
            quoted_list(shown)
        };
        let rest = if more > 0 {
            format!("; and {more} more")
        } else {
            String::new()
        };
        let after = match l.rest {
            0 => String::new(),
            1 => " The name after it gets no style either.".to_owned(),
            n => format!(" The {n} names after it get no style either."),
        };
        let later = distinct.iter().any(|n| self.first_of.contains_key(*n));
        let fix = if later {
            " Move the statement after the definition."
        } else {
            ""
        };
        format!(
            "The {} for {names} is lost: {}{rest}.{after}{fix}",
            l.what,
            why.join("; ")
        )
    }

    fn style_warning(&self, line: &mut dyn FnMut(usize) -> usize) -> Option<Warning> {
        let mut entries: Vec<(Span, String)> = self
            .lost
            .iter()
            .map(|l| (l.range, self.lost_message(l, line)))
            .collect();
        for &(_, range, boxes) in &self.defaults {
            let Some((name, first)) = self.order.get(boxes) else {
                continue;
            };
            let more = self.order.len() - boxes - 1;
            let tail = if more > 0 {
                format!(" and {more} more get")
            } else {
                " gets".to_owned()
            };
            entries.push((
                range,
                format!(
                    "The default class reaches only the boxes defined before it: \"{name}\" (line {}){tail} none of its styles. Move the `classDef default` after the last definition.",
                    line(first.0)
                ),
            ));
        }
        entries.sort_by_key(|e| e.0.0);
        let (range, message) = entries.first()?.clone();
        let message = if entries.len() == 1 {
            message
        } else {
            format!(
                "{} styling statements are lost to the order of the text (the first at line {}): `style`, `class` and `:::` reach only the boxes defined before them.",
                entries.len(),
                line(range.0)
            )
        };
        Some(Warning {
            code: REQUIREMENT_STYLE_DROPPED,
            message,
            range,
        })
    }

    fn duplicate_warning(&self, line: &mut dyn FnMut(usize) -> usize) -> Option<Warning> {
        let first = self.duplicates.first()?;
        let message = if self.duplicates.len() == 1 {
            format!(
                "The {} \"{}\" is defined again: the definition at line {} is kept, and this one is left out.",
                if first.element {
                    "element"
                } else {
                    "requirement"
                },
                first.name,
                line(first.first.0)
            )
        } else {
            format!(
                "{} requirements or elements are defined again (the first: \"{}\"); the first definition of each is kept, and the later ones are left out.",
                self.duplicates.len(),
                first.name
            )
        };
        Some(Warning {
            code: REQUIREMENT_DUPLICATE,
            message,
            range: first.range,
        })
    }

    fn shared_warning(&self, line: &mut dyn FnMut(usize) -> usize) -> Option<Warning> {
        let first = self.shared.first()?;
        let message = if self.shared.len() == 1 {
            format!(
                "A requirement and an element are both named \"{0}\" (the other at line {1}): both are drawn, and relations, `style` and `class` naming \"{0}\" reach the requirement.",
                first.name,
                line(first.other.0)
            )
        } else {
            format!(
                "{} names are each used by a requirement and an element (the first: \"{}\"): both boxes are drawn, and relations, `style` and `class` reach the requirement.",
                self.shared.len(),
                first.name
            )
        };
        Some(Warning {
            code: REQUIREMENT_SHARED_NAME,
            message,
            range: first.range,
        })
    }
}

fn unknown_warning(bad: &[(Relation, Span)]) -> Option<Warning> {
    let (first, range) = bad.first()?;
    let message = if bad.len() == 1 {
        let mut names: Vec<&str> = Vec::new();
        if first.from.is_none() {
            names.push(&first.src);
        }
        if first.to.is_none() && !names.contains(&first.dst.as_str()) {
            names.push(&first.dst);
        }
        format!(
            "The relation from \"{}\" to \"{}\" names {}, which no requirement or element is called: it is left out of the drawing.",
            first.src,
            first.dst,
            quoted_list(&names)
        )
    } else {
        format!(
            "{} relations name a requirement or element that is not defined (the first: from \"{}\" to \"{}\"); they are left out of the drawing.",
            bad.len(),
            first.src,
            first.dst
        )
    };
    Some(Warning {
        code: REQUIREMENT_UNKNOWN_NODE,
        message,
        range: *range,
    })
}
