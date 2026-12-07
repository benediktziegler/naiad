// Ported from @mermaid-js/diagram-c4 13.0.0-beta.5, `src/beta/model.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The plain-data result of a c4-beta parse, and the input of its layout: elements in
//! statement order (a parent before its children), relations in statement order (`a <-- b` is
//! stored as `b → a`), and the `style` statements.

use naiad_core::Diagnostic;
use naiad_core::layout::types::Dir;
use serde_json::{Map, Value, json};

/// One element.
#[derive(Debug, Clone, PartialEq)]
pub struct BetaElement {
    /// The id as written.
    pub id: String,
    /// `person`, `softwareSystem`, `container`, `component`, `group`, `deploymentNode` or
    /// `infrastructureNode`.
    pub kind: &'static str,
    /// The name, `\` escapes resolved.
    pub name: String,
    /// The description, `''` when left out.
    pub description: String,
    /// The technology; empty for a person and a software system.
    pub technology: String,
    /// A deployment node's `instances`.
    pub instances: Option<String>,
    /// The tags, without their `:::`.
    pub tags: Vec<String>,
    /// The fields written as quoted markdown strings (spec #1368), `name` for the label.
    pub markdown: Vec<String>,
    /// The id of the element whose body holds this one.
    pub parent: Option<String>,
    /// An element with children, a `group` and a `deploymentNode` is a boundary.
    pub boundary: bool,
    /// The AST id, `element:<id>`.
    pub ast: String,
}

/// One relation.
#[derive(Debug, Clone, PartialEq)]
pub struct BetaRelation {
    /// The source.
    pub from: String,
    /// The target.
    pub to: String,
    /// Whether the start carries an arrowhead.
    pub start: bool,
    /// Whether the end carries an arrowhead.
    pub end: bool,
    /// The label.
    pub description: String,
    /// The technology.
    pub technology: String,
    /// The step, in a `dynamic` diagram.
    pub step: Option<f64>,
    /// The fields written as quoted markdown strings (spec #1368).
    pub markdown: Vec<String>,
    /// The tags.
    pub tags: Vec<String>,
    /// The AST id, `rel:<from>-><to>` and `@2`, `@3` for repeats.
    pub ast: String,
}

/// `style <target> key:value, …`.
#[derive(Debug, Clone, PartialEq)]
pub struct BetaStyle {
    /// A tag or an element kind.
    pub target: String,
    /// The entries kept, as written.
    pub entries: Vec<(String, String)>,
    /// The statement's line, from 1.
    pub line: usize,
    /// The AST id, `style:<n>`.
    pub ast: String,
}

/// A c4-beta diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct C4BetaModel {
    /// What follows `c4-beta`; `context` when it is left out.
    pub kind: &'static str,
    /// The direction.
    pub direction: Dir,
    /// Whether the legend is drawn.
    pub legend: bool,
    /// The last `title` statement's text.
    pub title: Option<String>,
    /// The accessible title.
    pub acc_title: String,
    /// The accessible description.
    pub acc_descr: String,
    /// The elements.
    pub elements: Vec<BetaElement>,
    /// The relations.
    pub relations: Vec<BetaRelation>,
    /// The styles.
    pub styles: Vec<BetaStyle>,
    /// The parse's warnings.
    pub warnings: Vec<Diagnostic>,
}

fn dir_name(d: Dir) -> &'static str {
    match d {
        Dir::TB => "TB",
        Dir::BT => "BT",
        Dir::LR => "LR",
        Dir::RL => "RL",
    }
}

fn head(arrow: bool) -> &'static str {
    if arrow { "arrow" } else { "none" }
}

impl C4BetaModel {
    /// The model as upstream's JSON, without the warnings.
    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("kind".into(), self.kind.into());
        m.insert("direction".into(), dir_name(self.direction).into());
        m.insert("legend".into(), self.legend.into());
        if let Some(t) = &self.title {
            m.insert("title".into(), t.clone().into());
        }
        m.insert("accTitle".into(), self.acc_title.clone().into());
        m.insert("accDescr".into(), self.acc_descr.clone().into());
        let elements: Vec<Value> = self
            .elements
            .iter()
            .map(|e| {
                let mut o = Map::new();
                o.insert("id".into(), e.id.clone().into());
                o.insert("kind".into(), e.kind.into());
                o.insert("name".into(), e.name.clone().into());
                o.insert("description".into(), e.description.clone().into());
                o.insert("technology".into(), e.technology.clone().into());
                if let Some(i) = &e.instances {
                    o.insert("instances".into(), i.clone().into());
                }
                if !e.markdown.is_empty() {
                    o.insert("markdown".into(), e.markdown.clone().into());
                }
                o.insert("tags".into(), e.tags.clone().into());
                if let Some(p) = &e.parent {
                    o.insert("parent".into(), p.clone().into());
                }
                o.insert("boundary".into(), e.boundary.into());
                o.insert("ast".into(), e.ast.clone().into());
                Value::Object(o)
            })
            .collect();
        m.insert("elements".into(), elements.into());
        let relations: Vec<Value> = self
            .relations
            .iter()
            .map(|r| {
                let mut o = Map::new();
                o.insert("from".into(), r.from.clone().into());
                o.insert("to".into(), r.to.clone().into());
                o.insert("start".into(), head(r.start).into());
                o.insert("end".into(), head(r.end).into());
                o.insert("description".into(), r.description.clone().into());
                o.insert("technology".into(), r.technology.clone().into());
                if let Some(s) = r.step {
                    o.insert("step".into(), json!(s));
                }
                if !r.markdown.is_empty() {
                    o.insert("markdown".into(), r.markdown.clone().into());
                }
                o.insert("tags".into(), r.tags.clone().into());
                o.insert("ast".into(), r.ast.clone().into());
                Value::Object(o)
            })
            .collect();
        m.insert("relations".into(), relations.into());
        let styles: Vec<Value> = self
            .styles
            .iter()
            .map(|s| {
                json!({
                    "target": s.target,
                    "entries": s.entries.iter().map(|(k, v)| json!({"key": k, "value": v})).collect::<Vec<_>>(),
                    "line": s.line,
                    "ast": s.ast,
                })
            })
            .collect();
        m.insert("styles".into(), styles.into());
        Value::Object(m)
    }
}
