// Ported from @mermaid-js/diagram-er 13.0.0-beta.5, `src/parser/model.ts` and `src/model.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The ER model and v12's `ErDB` as a builder for it.

use naiad_core::jsnum;
use std::collections::{HashMap, HashSet};

use serde::Serialize;

/// A parsed ER diagram.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErModel {
    /// `TB`, `BT`, `LR` or `RL`.
    pub direction: String,
    /// Entities in first-mention order (subgraph ids left out).
    pub entities: Vec<Entity>,
    /// Relationships in source order.
    pub relationships: Vec<Relationship>,
    /// Subgraphs in close order.
    pub subgraphs: Vec<Subgraph>,
    /// `classDef`s in first-definition order.
    pub classes: Vec<StyleClass>,
    /// The accessible title.
    pub acc_title: String,
    /// The accessible description.
    pub acc_descr: String,
    /// The front-matter title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Whether any `style`, `classDef` or `class` statement was read (text output warns).
    #[serde(skip)]
    pub has_style: bool,
    /// Whether any `accTitle` or `accDescr` statement was read, even an empty one.
    #[serde(skip)]
    pub has_acc: bool,
}

/// An entity.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entity {
    /// AST id, such as `n:CUSTOMER`.
    pub id: String,
    /// The name.
    pub name: String,
    /// The alias (`A[Alias]`), or empty.
    pub alias: String,
    /// Attributes in source order.
    pub attributes: Vec<Attribute>,
    /// Class names applied.
    pub classes: Vec<String>,
    /// Own style declarations.
    pub styles: Vec<String>,
    /// The name was written as a markdown string, `"`…`"` (#1368).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub name_markdown: bool,
    /// The alias was written as a markdown string.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub alias_markdown: bool,
}

/// One attribute row.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Attribute {
    /// AST id, such as `a:CUSTOMER.name`.
    pub id: String,
    /// The type as written.
    #[serde(rename = "type")]
    pub ty: String,
    /// The name.
    pub name: String,
    /// Keys such as `PK`.
    pub keys: Vec<String>,
    /// The comment, or empty.
    pub comment: String,
    /// The comment was written as a markdown string.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub comment_markdown: bool,
}

/// One end of a relationship.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct End {
    /// The entity or subgraph name.
    pub name: String,
    /// Whether the name was a closed subgraph's when the relationship was read.
    pub subgraph: bool,
    /// `onlyOne`, `zeroOrOne`, `oneOrMore`, `zeroOrMore` or `mdParent`.
    pub cardinality: String,
}

/// A relationship.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Relationship {
    /// AST id, such as `e:A>B`.
    pub id: String,
    /// The first end.
    pub from: End,
    /// The second end.
    pub to: End,
    /// A solid (`--`) rather than dashed (`..`) line.
    pub identifying: bool,
    /// The label.
    pub label: String,
    /// The label was written as a markdown string.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub label_markdown: bool,
}

/// A subgraph.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Subgraph {
    /// AST id, such as `s:S`.
    pub id: String,
    /// The id as written.
    pub name: String,
    /// The title.
    pub title: String,
    /// Entity and subgraph names placed in it.
    pub members: Vec<String>,
    /// Class names applied.
    pub classes: Vec<String>,
    /// Own style declarations.
    pub styles: Vec<String>,
    /// Its own `direction`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direction: Option<String>,
    /// The title was written as a markdown string.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub title_markdown: bool,
}

/// Which of an entity's name and alias were written as markdown strings.
#[derive(Debug, Clone, Copy, Default)]
pub struct Marks {
    /// The name.
    pub name: bool,
    /// The alias.
    pub alias: bool,
}

/// Whether `token`, as written, is a markdown string, `"`…`"` (#1368): v12 dropped the quotes
/// and kept the backticks, so the model holds the label as v12 did and marks it; the layout
/// reads the text between the backticks as markdown.
pub fn is_markdown_string(token: &str) -> bool {
    token
        .strip_prefix("\"`")
        .and_then(|t| t.strip_suffix("`\""))
        .is_some_and(|t| !t.contains('`'))
}

/// A `classDef`.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StyleClass {
    /// The class name.
    pub name: String,
    /// The declarations.
    pub styles: Vec<String>,
    /// The declarations that carry `color` (`fill` written `bgFill`).
    pub text_styles: Vec<String>,
}

/// What a subgraph body collects: a name, or a `direction`.
#[derive(Debug, Clone)]
pub(crate) enum ItemEntry {
    Name(String),
    Dir(&'static str),
}

/// Percent-encodes what AST ids reserve, plus `.`.
pub(crate) fn attribute_id(entity: &str, name: &str, n: usize) -> String {
    let esc = |s: &str| {
        let mut o = String::with_capacity(s.len());
        for c in s.chars() {
            match c {
                '%' | '>' | '@' | '#' | '.' => o.push_str(&format!("%{:X}", c as u32)),
                _ => o.push(c),
            }
        }
        o
    };
    let id = format!("a:{}.{}", esc(entity), esc(name));
    if n == 1 { id } else { format!("{id}#{n}") }
}

/// A limit the builder hit: (code, message, range).
pub(crate) type LimitHit = (&'static str, String, (usize, usize));

/// v12's `ErDB`, as a builder.
#[derive(Default)]
pub(crate) struct ErBuilder {
    pub max_nodes: f64,
    pub max_edges: f64,
    entities: Vec<Entity>,
    entity_index: HashMap<String, usize>,
    relationships: Vec<Relationship>,
    classes: Vec<StyleClass>,
    class_index: HashMap<String, usize>,
    subgraphs: Vec<Subgraph>,
    subgraph_by_id: HashMap<String, usize>,
    taken: HashSet<String>,
    direction: Option<&'static str>,
    acc_title: String,
    acc_descr: String,
    /// Whether any `style`, `classDef` or `class` statement was read.
    pub has_style: bool,
    /// Whether any `accTitle` or `accDescr` statement was read.
    pub has_acc: bool,
    limited: bool,
    pub limits: Vec<LimitHit>,
}

impl ErBuilder {
    /// A builder with the given entity and relationship limits.
    pub fn new(max_nodes: f64, max_edges: f64) -> Self {
        Self {
            max_nodes,
            max_edges,
            ..Self::default()
        }
    }

    pub fn add_entity(
        &mut self,
        name: &str,
        id: &str,
        range: (usize, usize),
        alias: &str,
        marks: Marks,
    ) {
        if let Some(&i) = self.entity_index.get(name) {
            let e = &mut self.entities[i];
            if e.alias.is_empty() && !alias.is_empty() {
                e.alias = alias.to_owned();
                e.alias_markdown = marks.alias;
            }
            return;
        }
        if (self.entities.len() + 1) as f64 > self.max_nodes {
            let m = format!("more than {} entities", jsnum::to_string(self.max_nodes));
            self.limit("NODE_LIMIT", m, range);
            return;
        }
        self.entity_index
            .insert(name.to_owned(), self.entities.len());
        self.entities.push(Entity {
            id: id.to_owned(),
            name: name.to_owned(),
            alias: alias.to_owned(),
            name_markdown: marks.name,
            alias_markdown: !alias.is_empty() && marks.alias,
            ..Entity::default()
        });
    }

    pub fn add_attributes(&mut self, entity: &str, attributes: Vec<Attribute>) {
        if let Some(&i) = self.entity_index.get(entity) {
            self.entities[i].attributes.extend(attributes);
        }
    }

    pub fn is_subgraph(&self, name: &str) -> bool {
        self.subgraph_by_id.contains_key(name)
    }

    pub fn add_relationship(&mut self, rel: Relationship, range: (usize, usize)) {
        if (self.relationships.len() + 1) as f64 > self.max_edges {
            let m = format!(
                "more than {} relationships",
                jsnum::to_string(self.max_edges)
            );
            self.limit("EDGE_LIMIT", m, range);
            return;
        }
        self.relationships.push(rel);
    }

    pub fn set_class(&mut self, ids: &[String], classes: &[String]) {
        for id in ids {
            if let Some(&i) = self.entity_index.get(id) {
                self.entities[i].classes.extend(classes.iter().cloned());
            }
            if let Some(&i) = self.subgraph_by_id.get(id) {
                self.subgraphs[i].classes.extend(classes.iter().cloned());
            }
        }
    }

    pub fn add_css_styles(&mut self, ids: &[String], styles: &[String]) {
        for id in ids {
            if let Some(&i) = self.entity_index.get(id) {
                self.entities[i].styles.extend(styles.iter().cloned());
            }
            if let Some(&i) = self.subgraph_by_id.get(id) {
                self.subgraphs[i].styles.extend(styles.iter().cloned());
            }
        }
    }

    pub fn add_class(&mut self, ids: &[String], styles: &[String]) {
        for id in ids {
            let i = match self.class_index.get(id) {
                Some(&i) => i,
                None => {
                    self.class_index.insert(id.clone(), self.classes.len());
                    self.classes.push(StyleClass {
                        name: id.clone(),
                        ..StyleClass::default()
                    });
                    self.classes.len() - 1
                }
            };
            let c = &mut self.classes[i];
            for s in styles {
                if s.contains("color") {
                    c.text_styles.push(s.replacen("fill", "bgFill", 1));
                }
                c.styles.push(s.clone());
            }
        }
    }

    pub fn set_direction(&mut self, dir: &'static str) {
        self.direction = Some(dir);
    }

    pub fn set_acc_title(&mut self, text: &str) {
        self.acc_title = text
            .trim_start_matches(|c: char| naiad_core::preprocess::is_space(c))
            .to_owned();
    }

    pub fn set_acc_descr(&mut self, text: &str) {
        // `text.replace(/\n\s+/g, '\n')`.
        let mut out = String::with_capacity(text.len());
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            out.push(c);
            if c == '\n' {
                while chars
                    .next_if(|&n| naiad_core::preprocess::is_space(n))
                    .is_some()
                {}
            }
        }
        self.acc_descr = out;
    }

    /// v12 `addSubGraph`: members from the body's items, deduplicated, each taken once.
    pub fn add_subgraph(
        &mut self,
        id: &str,
        name: &str,
        title: &str,
        items: &[ItemEntry],
        title_markdown: bool,
    ) {
        let mut seen = HashSet::new();
        let mut members = Vec::new();
        let mut direction = None;
        for item in items {
            let item = match item {
                ItemEntry::Dir(d) => {
                    direction = Some((*d).to_owned());
                    continue;
                }
                ItemEntry::Name(n) => n,
            };
            let t = naiad_core::preprocess::js_trim(item);
            if t.is_empty() || seen.contains(t) {
                continue;
            }
            seen.insert(t.to_owned());
            if !self.taken.contains(item) {
                members.push(item.clone());
            }
        }
        for m in &members {
            self.taken.insert(m.clone());
        }
        self.subgraph_by_id
            .insert(name.to_owned(), self.subgraphs.len());
        self.subgraphs.push(Subgraph {
            id: id.to_owned(),
            name: name.to_owned(),
            title: naiad_core::preprocess::js_trim(title).to_owned(),
            members,
            direction,
            title_markdown,
            ..Subgraph::default()
        });
    }

    pub fn build(self) -> ErModel {
        let ids: HashSet<&str> = self.subgraphs.iter().map(|s| s.name.as_str()).collect();
        let known = |m: &str| self.entity_index.contains_key(m) || ids.contains(m);
        let subgraphs = self
            .subgraphs
            .iter()
            .map(|s| Subgraph {
                members: s.members.iter().filter(|m| known(m)).cloned().collect(),
                ..s.clone()
            })
            .collect();
        let entities = self
            .entities
            .iter()
            .filter(|e| !ids.contains(e.name.as_str()))
            .cloned()
            .collect();
        ErModel {
            direction: self.direction.unwrap_or("TB").to_owned(),
            entities,
            relationships: self.relationships,
            subgraphs,
            classes: self.classes,
            acc_title: self.acc_title,
            acc_descr: self.acc_descr,
            title: None,
            has_style: self.has_style,
            has_acc: self.has_acc,
        }
    }

    fn limit(&mut self, code: &'static str, what: String, range: (usize, usize)) {
        if self.limited {
            return;
        }
        self.limited = true;
        self.limits.push((
            code,
            format!(
                "The diagram has {what}, the limit. {}",
                naiad_core::limits::SET_BY
            ),
            range,
        ));
    }
}
