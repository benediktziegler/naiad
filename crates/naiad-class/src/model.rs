// Ported from @mermaid-js/diagram-class 13.0.0-beta.5, `src/parser/model.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The class model and v12's `ClassDB`, driven by the parser.

use std::collections::{HashMap, HashSet};

use naiad_core::preprocess::js_trim;
use serde::Serialize;

use crate::member::{ClassMember, Read, read_member};

const CLASS_ID_PREFIX: &str = "classId-";

/// A class.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassNode {
    /// The id (the name without its generic type).
    pub id: String,
    /// `n:<id>`.
    pub ast: String,
    /// The label (the id unless `["label"]` set one).
    pub label: String,
    /// The generic type written after the name (`A~T~` → `T`), or empty.
    #[serde(rename = "type")]
    pub kind: String,
    /// CSS classes: `default` first.
    pub classes: Vec<String>,
    /// Inline styles.
    pub styles: Vec<String>,
    /// Annotations (`<<interface>>` → `interface`).
    pub annotations: Vec<String>,
    /// Attribute members.
    pub attributes: Vec<ClassMember>,
    /// Method members.
    pub methods: Vec<ClassMember>,
    /// Tooltip.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
    /// Link URL.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// Link target.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link_target: Option<String>,
    /// Whether a callback is bound.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub have_callback: Option<bool>,
    /// The namespace it is in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// The label was written as a markdown string, `"`…`"` (#1368).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub markdown: bool,
}

/// One end of a relationship.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RelationEnd {
    /// Class (or interface) id.
    pub id: String,
    /// `none`, `aggregation`, `extension`, `composition`, `dependency` or `lollipop`.
    #[serde(rename = "type")]
    pub kind: &'static str,
    /// Multiplicity.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub multiplicity: Option<String>,
}

/// A relationship.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Relation {
    /// `e:<from>><to>`.
    pub ast: String,
    /// Source end.
    pub start: RelationEnd,
    /// Target end.
    pub end: RelationEnd,
    /// `solid` or `dotted`.
    pub line: &'static str,
    /// The label.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// A namespace.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Namespace {
    /// Qualified id (`outer.inner`).
    pub id: String,
    /// Label.
    pub label: String,
    /// Written by the user (not only made as an ancestor).
    pub explicit: bool,
    /// Class ids.
    pub classes: Vec<String>,
    /// Note ids.
    pub notes: Vec<String>,
    /// Child namespace ids.
    pub children: Vec<String>,
    /// AST id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ast: Option<String>,
    /// Parent namespace id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// The label was written as a markdown string.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub markdown: bool,
}

/// A note.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Note {
    /// `note<k>`.
    pub id: String,
    /// `note:<k>`.
    pub ast: String,
    /// Text.
    pub text: String,
    /// The class it is for, as written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
    /// The namespace it is in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// The text was written as a markdown string.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub markdown: bool,
}

/// A lollipop interface.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Interface {
    /// `interface<k>`.
    pub id: String,
    /// AST id.
    pub ast: String,
    /// Label.
    pub label: String,
    /// The class it belongs to.
    pub class_id: String,
}

/// A `classDef`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StyleClass {
    /// Name.
    pub id: String,
    /// Styles.
    pub styles: Vec<String>,
    /// Text styles.
    pub text_styles: Vec<String>,
}

/// A callback binding.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Callback {
    /// Class id.
    pub id: String,
    /// Function name.
    pub name: String,
    /// Arguments.
    pub args: Vec<String>,
    /// UTF-16 range of the statement.
    #[serde(skip)]
    pub range: (usize, usize),
}

/// The result of a class parse.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassModel {
    /// `TB`, `BT`, `LR` or `RL`.
    pub direction: String,
    /// `accTitle`.
    pub acc_title: String,
    /// `accDescr`.
    pub acc_descr: String,
    /// The front-matter title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Classes, in creation order.
    pub classes: Vec<ClassNode>,
    /// Relationships.
    pub relations: Vec<Relation>,
    /// Namespaces.
    pub namespaces: Vec<Namespace>,
    /// Notes.
    pub notes: Vec<Note>,
    /// Interfaces.
    pub interfaces: Vec<Interface>,
    /// `classDef`s.
    pub style_classes: Vec<StyleClass>,
    /// Callbacks.
    pub callbacks: Vec<Callback>,
}

/// v12 `splitClassNameAndType`: `A~T~` → `A` and `T`.
pub fn split_class_name(raw: &str) -> (String, String) {
    match raw.find('~') {
        None | Some(0) => (raw.to_owned(), String::new()),
        Some(_) => {
            let mut parts = raw.split('~');
            (
                parts.next().unwrap_or("").to_owned(),
                parts.next().unwrap_or("").to_owned(),
            )
        }
    }
}

fn id_of(raw: &str) -> String {
    split_class_name(raw).0
}

/// v12 `setClickFunc`'s argument list.
pub fn callback_args(args: Option<&str>, id: &str) -> Vec<String> {
    let Some(args) = args else {
        return vec![id.to_owned()];
    };
    let quotes = args.matches('"').count();
    let mut out = Vec::new();
    let mut from = 0;
    let mut seen = 0;
    for (i, c) in args.char_indices() {
        if c == '"' {
            seen += 1;
        } else if c == ',' && (quotes - seen) % 2 == 0 {
            out.push(&args[from..i]);
            from = i + 1;
        }
    }
    out.push(&args[from..]);
    out.into_iter()
        .map(|a| {
            let item = js_trim(a);
            if item.starts_with('"') && item.ends_with('"') {
                // `substr(1, length - 2)`: a lone `"` gives `''`.
                if item.len() >= 2 {
                    item[1..item.len() - 1].to_owned()
                } else {
                    String::new()
                }
            } else {
                item.to_owned()
            }
        })
        .collect()
}

fn esc_member(cls: &str) -> String {
    let mut out = String::new();
    for c in cls.chars() {
        if matches!(c, '%' | '>' | '@' | '#') {
            out.push_str(&format!("%{:X}", c as u32));
        } else {
            out.push(c);
        }
    }
    out
}

fn starts_with_digit(s: &str) -> bool {
    s.as_bytes().first().is_some_and(u8::is_ascii_digit)
}

/// A diagnostic the builder raises, with a UTF-16 range.
#[derive(Debug, Clone)]
pub struct BuildError {
    /// Code.
    pub code: &'static str,
    /// Message.
    pub message: String,
    /// UTF-16 range.
    pub range: (usize, usize),
}

/// A relationship as the parser passes it to [`ClassBuilder::add_relation`].
pub struct NewRelation {
    pub from: String,
    pub to: String,
    pub from_ast: String,
    pub to_ast: String,
    pub ast: String,
    pub start_type: &'static str,
    pub end_type: &'static str,
    pub line: &'static str,
    pub start_label: Option<String>,
    pub end_label: Option<String>,
    pub label: Option<String>,
}

/// v12's `ClassDB`.
#[derive(Debug, Default)]
pub struct ClassBuilder {
    classes: Vec<ClassNode>,
    class_index: HashMap<String, usize>,
    relations: Vec<Relation>,
    namespaces: Vec<Namespace>,
    namespace_index: HashMap<String, usize>,
    namespace_stack: Vec<String>,
    notes: Vec<Note>,
    placed: HashMap<String, HashSet<String>>,
    interfaces: Vec<Interface>,
    style_classes: Vec<StyleClass>,
    callbacks: Vec<Callback>,
    member_count: HashMap<String, usize>,
    direction: Option<String>,
    acc_title: String,
    acc_descr: String,
    /// Errors raised, in order.
    pub errors: Vec<BuildError>,
}

impl ClassBuilder {
    /// Whether class `id` exists.
    pub fn has(&self, id: &str) -> bool {
        self.class_index.contains_key(id)
    }

    fn get_mut(&mut self, id: &str) -> Option<&mut ClassNode> {
        self.class_index.get(id).map(|&i| &mut self.classes[i])
    }

    /// `addClass`: the first declaration wins. Returns whether it created the class.
    pub fn add_class(&mut self, raw: &str, ast: &str) -> bool {
        let (id, kind) = split_class_name(raw);
        if self.class_index.contains_key(&id) {
            return false;
        }
        self.class_index.insert(id.clone(), self.classes.len());
        self.classes.push(ClassNode {
            id: id.clone(),
            ast: ast.to_owned(),
            label: id,
            kind,
            classes: vec!["default".into()],
            styles: vec![],
            annotations: vec![],
            attributes: vec![],
            methods: vec![],
            tooltip: None,
            link: None,
            link_target: None,
            have_callback: None,
            parent: None,
            markdown: false,
        });
        true
    }

    /// `setClassLabel`.
    pub fn set_class_label(&mut self, raw: &str, label: &str) {
        if let Some(n) = self.get_mut(&id_of(raw)) {
            n.label = label.to_owned();
            n.markdown = markdown_string(label);
        }
    }

    /// `addRelation`, with v12's lollipop handling.
    pub fn add_relation(&mut self, r: NewRelation) {
        let mut from = r.from.clone();
        let mut to = r.to.clone();
        if r.start_type == "lollipop" && r.end_type == "none" {
            self.add_class(&to, &r.to_ast);
            from = self.add_interface(&from, &to, &r.from_ast);
        } else if r.end_type == "lollipop" && r.start_type == "none" {
            self.add_class(&from, &r.from_ast);
            to = self.add_interface(&to, &from, &r.to_ast);
        } else {
            self.add_class(&from, &r.from_ast);
            self.add_class(&to, &r.to_ast);
        }
        self.relations.push(Relation {
            ast: r.ast,
            start: RelationEnd {
                id: id_of(&from),
                kind: r.start_type,
                multiplicity: r.start_label.map(|l| js_trim(&l).to_owned()),
            },
            end: RelationEnd {
                id: id_of(&to),
                kind: r.end_type,
                multiplicity: r.end_label.map(|l| js_trim(&l).to_owned()),
            },
            line: r.line,
            label: r.label,
        });
    }

    fn add_interface(&mut self, label: &str, class_id: &str, ast: &str) -> String {
        let id = format!("interface{}", self.interfaces.len());
        self.interfaces.push(Interface {
            id: id.clone(),
            ast: ast.to_owned(),
            label: label.to_owned(),
            class_id: class_id.to_owned(),
        });
        id
    }

    /// `addAnnotation`; v12 threw when the class did not exist.
    pub fn add_annotation(&mut self, raw: &str, annotation: &str, range: (usize, usize)) {
        let id = id_of(raw);
        match self.get_mut(&id) {
            Some(n) => n.annotations.push(annotation.to_owned()),
            None => self.errors.push(BuildError {
                code: "UNKNOWN_CLASS",
                message: format!(
                    "Unknown class `{id}`: declare it (for example `class {id}`) before giving it an annotation."
                ),
                range,
            }),
        }
    }

    /// `addMember`: one member line of the class (created if new). Returns the member's AST id
    /// when it adds one.
    pub fn add_member(
        &mut self,
        raw: &str,
        line: &str,
        range: (usize, usize),
        ast: &str,
    ) -> Option<String> {
        self.add_class(raw, ast);
        let id = id_of(raw);
        self.class_index.get(&id)?;
        let read = read_member(line)?;
        match read {
            Read::Annotation(a) => {
                self.get_mut(&id)?.annotations.push(a);
                None
            }
            Read::Invalid => {
                self.errors.push(BuildError {
                    code: "INVALID_METHOD",
                    message: "Invalid method: a method needs a name before its `(`, e.g. `+getName() String`.".into(),
                    range,
                });
                None
            }
            Read::Member(mut m) => {
                let k = self.member_count.entry(id.clone()).or_default();
                *k += 1;
                m.ast = format!("m:{}#{k}", esc_member(&id));
                let ast = m.ast.clone();
                let node = self.get_mut(&id)?;
                if m.kind == "method" {
                    node.methods.push(m);
                } else {
                    node.attributes.push(m);
                }
                Some(ast)
            }
        }
    }

    /// The number of classes.
    pub fn class_count(&self) -> usize {
        self.classes.len()
    }

    /// The number of relationships.
    pub fn relation_count(&self) -> usize {
        self.relations.len()
    }

    /// `addNote`: returns the note id.
    pub fn add_note(&mut self, text: &str, ast: &str, class: Option<String>) -> String {
        let id = format!("note{}", self.notes.len());
        self.notes.push(Note {
            id: id.clone(),
            ast: ast.to_owned(),
            text: text.to_owned(),
            class,
            parent: None,
            markdown: markdown_string(text),
        });
        id
    }

    /// `setCssClass`: ids are comma-separated.
    pub fn set_css_class(&mut self, ids: &str, cls: &str) {
        for part in ids.split(',') {
            let lookup = if starts_with_digit(part) {
                format!("{CLASS_ID_PREFIX}{part}")
            } else {
                part.to_owned()
            };
            if let Some(n) = self.get_mut(&id_of(&lookup)) {
                n.classes.push(cls.to_owned());
            }
        }
    }

    /// `defineClass`.
    pub fn define_class(&mut self, ids: &[String], styles: &[String]) {
        for id in ids {
            let i = match self.style_classes.iter().position(|s| &s.id == id) {
                Some(i) => i,
                None => {
                    self.style_classes.push(StyleClass {
                        id: id.clone(),
                        styles: vec![],
                        text_styles: vec![],
                    });
                    self.style_classes.len() - 1
                }
            };
            let sc = &mut self.style_classes[i];
            for s in styles {
                if s.contains("color") {
                    sc.text_styles.push(s.replacen("fill", "bgFill", 1));
                }
                sc.styles.push(s.clone());
            }
            for node in &mut self.classes {
                if node.classes.join(" ").contains(id.as_str()) {
                    for s in styles {
                        node.styles.extend(s.split(',').map(str::to_owned));
                    }
                }
            }
        }
    }

    /// `setTooltip`.
    pub fn set_tooltip(&mut self, ids: &str, tooltip: &str) {
        for part in ids.split(',') {
            if let Some(n) = self.get_mut(&id_of(part)) {
                n.tooltip = Some(tooltip.to_owned());
            }
        }
    }

    /// `setLink`.
    pub fn set_link(&mut self, ids: &str, url: &str, target: Option<&str>) {
        let trimmed = js_trim(url);
        for part in ids.split(',') {
            let lookup = if starts_with_digit(part) {
                format!("{CLASS_ID_PREFIX}{part}")
            } else {
                part.to_owned()
            };
            let Some(n) = self.get_mut(&id_of(&lookup)) else {
                continue;
            };
            n.link = (!trimmed.is_empty()).then(|| trimmed.to_owned());
            n.link_target = Some(target.unwrap_or("_blank").to_owned());
        }
        self.set_css_class(ids, "clickable");
    }

    /// `setClickEvent`.
    pub fn set_click_event(
        &mut self,
        ids: &str,
        name: &str,
        range: (usize, usize),
        args: Option<&str>,
    ) {
        for part in ids.split(',') {
            let id = id_of(part);
            if !self.has(&id) {
                continue;
            }
            self.callbacks.push(Callback {
                id: id.clone(),
                name: name.to_owned(),
                args: callback_args(args, &id),
                range,
            });
            if let Some(n) = self.get_mut(&id) {
                n.have_callback = Some(true);
            }
        }
        self.set_css_class(ids, "clickable");
    }

    /// `setCssStyle`: the id is looked up as written.
    pub fn set_css_style(&mut self, id: &str, styles: &[String]) {
        if let Some(n) = self.get_mut(id) {
            for s in styles {
                n.styles.extend(s.split(',').map(str::to_owned));
            }
        }
    }

    /// `setDirection`.
    pub fn set_direction(&mut self, dir: &str) {
        self.direction = Some(dir.to_owned());
    }

    /// `setAccTitle`.
    pub fn set_acc_title(&mut self, text: &str) {
        self.acc_title = text
            .trim_start_matches(naiad_core::preprocess::is_space)
            .to_owned();
    }

    /// `setAccDescription`: `\n` and the blanks after it become `\n`.
    pub fn set_acc_description(&mut self, text: &str) {
        let mut out = String::new();
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\n'
                && chars
                    .peek()
                    .is_some_and(|&n| naiad_core::preprocess::is_space(n))
            {
                while chars
                    .peek()
                    .is_some_and(|&n| naiad_core::preprocess::is_space(n))
                {
                    chars.next();
                }
                out.push('\n');
                continue;
            }
            out.push(c);
        }
        self.acc_descr = out;
    }

    /// `addNamespace`: the qualified id, with its dotted ancestors made as needed.
    pub fn add_namespace(&mut self, id: &str, ast: &str, label: Option<&str>) -> String {
        let qualified = match self.namespace_stack.last() {
            Some(top) => format!("{top}.{id}"),
            None => id.to_owned(),
        };
        self.namespace_stack.push(qualified.clone());
        if let Some(&i) = self.namespace_index.get(&qualified) {
            let ns = &mut self.namespaces[i];
            ns.explicit = true;
            if ns.ast.is_none() {
                ns.ast = Some(ast.to_owned());
            }
            if let Some(l) = label.filter(|l| !l.is_empty()) {
                ns.label = l.to_owned();
                ns.markdown = markdown_string(l);
            }
            return qualified;
        }
        let parts: Vec<&str> = qualified.split('.').collect();
        let mut current = String::new();
        for (i, part) in parts.iter().enumerate() {
            let parent = (i > 0).then(|| current.clone());
            current = if i > 0 {
                format!("{current}.{part}")
            } else {
                (*part).to_owned()
            };
            let leaf = i == parts.len() - 1;
            match self.namespace_index.get(&current) {
                None => {
                    self.namespace_index
                        .insert(current.clone(), self.namespaces.len());
                    self.namespaces.push(Namespace {
                        id: current.clone(),
                        label: match label {
                            Some(l) if leaf && !l.is_empty() => l.to_owned(),
                            _ => (*part).to_owned(),
                        },
                        explicit: leaf,
                        classes: vec![],
                        notes: vec![],
                        children: vec![],
                        ast: leaf.then(|| ast.to_owned()),
                        parent: parent.clone(),
                        markdown: leaf
                            && label.is_some_and(|l| !l.is_empty() && markdown_string(l)),
                    });
                }
                Some(&k) => {
                    if leaf {
                        self.namespaces[k].explicit = true;
                    }
                }
            }
            if let Some(p) = parent {
                self.link_parent_child(&p, &current);
            }
        }
        qualified
    }

    fn link_parent_child(&mut self, parent: &str, child: &str) {
        let (Some(&p), Some(&c)) = (
            self.namespace_index.get(parent),
            self.namespace_index.get(child),
        ) else {
            return;
        };
        if !self.namespaces[p].children.iter().any(|x| x == child) {
            self.namespaces[p].children.push(child.to_owned());
        }
        if self.namespaces[c].parent.is_none() {
            self.namespaces[c].parent = Some(parent.to_owned());
        }
    }

    /// `popNamespace`.
    pub fn pop_namespace(&mut self) {
        self.namespace_stack.pop();
    }

    /// `addClassesToNamespace`: places classes (names as written) and notes in namespace `id`.
    pub fn add_classes_to_namespace(&mut self, id: &str, class_names: &[String], notes: &[String]) {
        let Some(&ns) = self.namespace_index.get(id) else {
            return;
        };
        let seen = self.placed.entry(id.to_owned()).or_default();
        for raw in class_names {
            let cid = id_of(raw);
            let Some(&ci) = self.class_index.get(&cid) else {
                continue;
            };
            self.classes[ci].parent = Some(id.to_owned());
            if seen.insert(format!("c{cid}")) {
                self.namespaces[ns].classes.push(cid);
            }
        }
        for nid in notes {
            let Some(note) = self.notes.iter_mut().find(|n| &n.id == nid) else {
                continue;
            };
            note.parent = Some(id.to_owned());
            if seen.insert(format!("n{nid}")) {
                self.namespaces[ns].notes.push(nid.clone());
            }
        }
    }

    /// The model.
    pub fn model(self) -> (ClassModel, Vec<BuildError>) {
        (
            ClassModel {
                direction: self.direction.unwrap_or_else(|| "TB".into()),
                acc_title: self.acc_title,
                acc_descr: self.acc_descr,
                title: None,
                classes: self.classes,
                relations: self.relations,
                namespaces: self.namespaces,
                notes: self.notes,
                interfaces: self.interfaces,
                style_classes: self.style_classes,
                callbacks: self.callbacks,
            },
            self.errors,
        )
    }
}

/// Whether `text`, a quoted string as written between its quotes, is a markdown string: wholly
/// in backticks, with none inside (`"`…`"`, #1368, as core's label handler reads it).
pub fn markdown_string(text: &str) -> bool {
    text.strip_prefix('`')
        .and_then(|t| t.strip_suffix('`'))
        .is_some_and(|t| !t.contains('`'))
}

/// A namespace group to lay out.
#[derive(Debug, Clone)]
pub struct NamespaceGroup {
    /// Namespace id.
    pub id: String,
    /// Label.
    pub label: String,
    /// AST id.
    pub ast: Option<String>,
    /// Parent group id.
    pub parent: Option<String>,
    /// The label is a markdown string (hierarchical namespaces only).
    pub markdown: bool,
}

/// The namespace groups to lay out, as v12's `getData` made them for
/// `class.hierarchicalNamespaces`, and the group of each `parent`.
pub fn namespace_groups(model: &ClassModel, hierarchical: bool) -> Vec<NamespaceGroup> {
    model
        .namespaces
        .iter()
        .filter(|ns| hierarchical || ns.explicit)
        .map(|ns| NamespaceGroup {
            id: ns.id.clone(),
            label: if hierarchical {
                ns.label.clone()
            } else {
                ns.id.clone()
            },
            ast: ns.ast.clone(),
            markdown: hierarchical && ns.markdown,
            parent: if hierarchical {
                ns.parent.clone()
            } else {
                None
            },
        })
        .collect()
}

/// The group a class's or note's `parent` lies in.
pub fn parent_group(
    model: &ClassModel,
    hierarchical: bool,
    parent: Option<&str>,
) -> Option<String> {
    if hierarchical {
        return parent.map(str::to_owned);
    }
    let mut at = parent.map(str::to_owned);
    while let Some(id) = at {
        let ns = model.namespaces.iter().find(|n| n.id == id)?;
        if ns.explicit {
            return Some(id);
        }
        at = ns.parent.clone();
    }
    None
}
