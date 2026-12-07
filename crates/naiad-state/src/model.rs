// Ported from @mermaid-js/diagram-state 13.0.0-beta.5, `src/parser/model.ts` and
// `src/parser/regions.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The state model and its builder: v12's `docTranslator`, `extract` and `dataFetcher` run on
//! the parsed statements.

use std::collections::HashMap;

use naiad_core::preprocess::js_trim;
use serde::Serialize;

/// A parsed state diagram.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StateModel {
    /// The top-level direction.
    pub direction: String,
    /// The drawn states, composites included, in first-mention order.
    pub states: Vec<State>,
    /// The concurrency regions.
    pub regions: Vec<Region>,
    /// The transitions.
    pub transitions: Vec<Transition>,
    /// The notes.
    pub notes: Vec<Note>,
    /// The `classDef`s.
    pub classes: Vec<StyleClass>,
    /// The `click` links.
    pub links: Vec<Link>,
    /// The accessible title.
    pub acc_title: String,
    /// The accessible description.
    pub acc_descr: String,
    /// The front-matter title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// A state.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    /// Its id.
    pub id: String,
    /// Its AST id.
    pub ast: String,
    /// `plain`, `start`, `end`, `fork`, `join`, `choice` or `composite`.
    pub kind: String,
    /// Its description lines (none when it is labelled with its id).
    pub descriptions: Vec<String>,
    /// The indexes of the description lines written as markdown strings (#1368), which keep
    /// their backticks here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub markdown: Option<Vec<usize>>,
    /// Its CSS classes.
    pub classes: Vec<String>,
    /// Its own style declarations.
    pub styles: Vec<String>,
    /// The composite or region it is in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// A composite's own direction.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
}

/// A concurrency region of a composite.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Region {
    /// `<composite>:region<k>`.
    pub id: String,
    /// Its AST id.
    pub ast: String,
    /// The composite.
    pub parent: String,
    /// Its own direction.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
}

/// A transition.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Transition {
    /// `edge<n>`.
    pub id: String,
    /// Its AST id.
    pub ast: String,
    /// The source state.
    pub from: String,
    /// The target state.
    pub to: String,
    /// Its label.
    pub label: String,
}

/// A note on a state.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Note {
    /// Its AST id.
    pub ast: String,
    /// The state.
    pub target: String,
    /// `left` or `right`.
    pub side: String,
    /// Its text.
    pub text: String,
}

/// A `classDef`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StyleClass {
    /// Its name.
    pub id: String,
    /// Its declarations.
    pub styles: Vec<String>,
    /// v12's text declarations.
    pub text_styles: Vec<String>,
}

/// A `click` link.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Link {
    /// Its AST id.
    pub ast: String,
    /// The state.
    pub id: String,
    /// The URL.
    pub url: String,
    /// The tooltip.
    pub tooltip: String,
}

// ---- statements --------------------------------------------------------------------------

/// A description as v12 kept it: one string, or `[description, id part]`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Desc {
    Str(String),
    List(Vec<String>),
}

impl Desc {
    fn truthy(&self) -> bool {
        match self {
            Desc::Str(s) => !s.is_empty(),
            Desc::List(_) => true,
        }
    }

    fn lines(&self) -> Vec<String> {
        match self {
            Desc::Str(s) => vec![s.clone()],
            Desc::List(l) => l.clone(),
        }
    }
}

/// A note attached to a state mention.
#[derive(Debug, Clone)]
pub(crate) struct NoteItem {
    pub position: String,
    pub text: String,
    pub ast: String,
}

/// A state mention, as the grammar's actions built it.
#[derive(Debug, Clone)]
pub(crate) struct StateItem {
    pub id: String,
    /// `default`, `fork`, `join`, `choice`, `divider`; `None` for a note's target.
    pub kind: Option<&'static str>,
    pub description: Option<Desc>,
    pub doc: Option<Vec<Item>>,
    pub ast: String,
    pub range: (usize, usize),
    pub classes: Option<Vec<String>>,
    pub note: Option<NoteItem>,
    pub start: Option<bool>,
    pub tail: Option<(String, usize)>,
    pub region: Option<usize>,
    /// Its description was written as a markdown string, `"`…`"` (#1368).
    pub markdown: bool,
}

impl StateItem {
    pub(crate) fn new(
        id: String,
        kind: Option<&'static str>,
        ast: String,
        range: (usize, usize),
    ) -> Self {
        Self {
            id,
            kind,
            description: None,
            doc: None,
            ast,
            range,
            classes: None,
            note: None,
            start: None,
            tail: None,
            region: None,
            markdown: false,
        }
    }

    fn divider(&self) -> bool {
        self.kind == Some("divider")
    }
}

/// One statement.
#[derive(Debug, Clone)]
pub(crate) enum Item {
    State(StateItem),
    Relation {
        state1: Box<StateItem>,
        state2: Box<StateItem>,
        ast: String,
        description: Option<String>,
    },
    ClassDef {
        id: String,
        classes: String,
    },
    Style {
        id: String,
        style_class: String,
    },
    ApplyClass {
        id: String,
        style_class: String,
    },
    Click {
        id: String,
        url: String,
        tooltip: String,
        ast: String,
    },
    Dir(&'static str),
    Noop,
}

/// The children of composite `name` split into regions at `--`, when the last region is not
/// empty: each `--` takes the AST id and ordinal of the region it closes; the tail is the last
/// region's.
pub(crate) fn split_regions(
    name: &str,
    items: &mut [Item],
    counts: &mut HashMap<String, usize>,
) -> Option<(String, usize)> {
    let divider = |i: &Item| matches!(i, Item::State(s) if s.divider());
    let last = items.iter().rposition(divider)?;
    if last == items.len() - 1 {
        return None;
    }
    let key = naiad_core::parser_kit::esc_name(name);
    let mut k = counts.get(name).copied().unwrap_or(0);
    for item in items.iter_mut() {
        if let Item::State(s) = item
            && s.divider()
        {
            k += 1;
            s.ast = format!("r:{key}#{k}");
            s.region = Some(k);
        }
    }
    k += 1;
    counts.insert(name.to_owned(), k);
    Some((format!("r:{key}#{k}"), k))
}

// ---- builder -----------------------------------------------------------------------------

/// A diagnostic the builder reports: error or warning, code, message, UTF-16 range.
pub(crate) struct BuildNote {
    pub error: bool,
    pub code: &'static str,
    pub message: String,
    pub range: (usize, usize),
}

#[derive(Default)]
struct Entry {
    classes: Vec<String>,
    styles: Vec<String>,
}

struct Record {
    id: String,
    ast: String,
    range: (usize, usize),
    shape: Option<String>,
    description: Desc,
    is_group: bool,
    region: bool,
    classes: Vec<String>,
    styles: Vec<String>,
    parent: Option<String>,
    dir: Option<String>,
    /// The indexes among `description` of the lines written as markdown strings.
    markdown: Option<Vec<usize>>,
}

const START: &str = "[*]";
const GROUP: &str = "roundedWithTitle";
const WITH_DESC: &str = "rectWithTitle";
const RECT: &str = "rect";

fn region_id(composite: &str, k: usize) -> String {
    format!("{composite}:region{k}")
}

/// v12's `getDir`: the last `direction` among the statements.
fn dir_of(doc: &[Item]) -> Option<&'static str> {
    doc.iter()
        .filter_map(|i| match i {
            Item::Dir(d) => Some(*d),
            _ => None,
        })
        .next_back()
}

fn unquote(s: &str) -> String {
    s.trim_matches('"').to_owned()
}

/// Builds the [`StateModel`] from the top-level statements.
#[derive(Default)]
pub(crate) struct StateBuilder {
    table: HashMap<String, Entry>,
    classes: Vec<StyleClass>,
    links: Vec<Link>,
    order: Vec<String>,
    records: HashMap<String, Record>,
    regions: Vec<Region>,
    transitions: Vec<Transition>,
    notes: Vec<Note>,
    edge_count: usize,
    /// States made so far that the model draws, for the `maxNodes` cap.
    states: usize,
    max_nodes: f64,
    max_edges: f64,
    empty_region_warned: bool,
    pub acc_title: String,
    pub acc_descr: String,
    pub notes_out: Vec<BuildNote>,
}

impl StateBuilder {
    pub(crate) fn with_limits(max_nodes: f64, max_edges: f64) -> Self {
        Self {
            max_nodes,
            max_edges,
            ..Self::default()
        }
    }

    pub(crate) fn set_acc_title(&mut self, text: &str) {
        self.acc_title = text
            .trim_start_matches(naiad_core::preprocess::is_space)
            .to_owned();
    }

    pub(crate) fn set_acc_descr(&mut self, text: &str) {
        // `replace(/\n\s+/g, '\n')`.
        let mut out = String::with_capacity(text.len());
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            out.push(c);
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
            }
        }
        self.acc_descr = out;
    }

    /// Core's `checkLimit`, as a build error.
    fn limit(
        &mut self,
        code: &'static str,
        count: usize,
        max: f64,
        what: &str,
        range: (usize, usize),
    ) {
        if let Some(message) = naiad_core::limits::limit_breach(count, max, what) {
            self.notes_out.push(BuildNote {
                error: true,
                code,
                message,
                range,
            });
        }
    }

    fn warn(&mut self, code: &'static str, message: String, range: (usize, usize)) {
        self.notes_out.push(BuildNote {
            error: false,
            code,
            message,
            range,
        });
    }

    pub(crate) fn build(mut self, root: Vec<Item>) -> (StateModel, Vec<BuildNote>) {
        let mut top = StateItem::new("root".into(), Some("default"), "doc".into(), (0, 0));
        top.doc = Some(root);
        self.translate("root", &mut top, true);
        let doc = top.doc.take().unwrap_or_default();
        self.extract(&doc);
        top.doc = Some(doc);
        self.fetch(&top, None);
        let mut states = Vec::new();
        for id in std::mem::take(&mut self.order) {
            let n = &self.records[&id];
            if n.region {
                continue;
            }
            let lines = n.description.lines();
            if n.is_group && lines.len() > 1 {
                self.notes_out.push(BuildNote {
                    error: true,
                    code: "COMPOSITE_DESCRIPTION",
                    message: format!(
                        "A composite state takes one description, and `{}` has {}: remove the extra ones.",
                        n.id,
                        lines.len()
                    ),
                    range: n.range,
                });
            }
            let kind = if n.is_group {
                "composite"
            } else {
                match n.shape.as_deref() {
                    Some("stateStart") => "start",
                    Some("stateEnd") => "end",
                    Some("fork") => "fork",
                    Some("join") => "join",
                    Some("choice") => "choice",
                    _ => "plain",
                }
            };
            states.push(State {
                id: n.id.clone(),
                ast: n.ast.clone(),
                kind: kind.into(),
                descriptions: if lines.len() == 1 && lines[0] == n.id {
                    Vec::new()
                } else {
                    lines
                },
                classes: n.classes.clone(),
                styles: n.styles.clone(),
                parent: n.parent.clone(),
                dir: if n.is_group { n.dir.clone() } else { None },
                markdown: n.markdown.clone(),
            });
        }
        let doc = top.doc.take().unwrap_or_default();
        let model = StateModel {
            direction: dir_of(&doc).unwrap_or("TB").into(),
            states,
            regions: self.regions,
            transitions: self.transitions,
            notes: self.notes,
            classes: self.classes,
            links: self.links,
            acc_title: self.acc_title,
            acc_descr: self.acc_descr,
            title: None,
        };
        (model, self.notes_out)
    }

    /// Whether the scope `scope` is the state `id` or sits inside it, by the parents filed so
    /// far. v12 files a state under every scope that mentions it, so `Boot --> Running` written
    /// inside `Boot` made `Boot` its own parent, and no layout survives a loop in the tree (#688).
    /// Such a mention moves nothing: the state stays where it was. The parents therefore always
    /// form a tree, which is also why this walk ends.
    fn holds(&self, id: &str, scope: &str) -> bool {
        let mut at = Some(scope);
        while let Some(a) = at {
            if a == id {
                return true;
            }
            at = self.records.get(a).and_then(|r| r.parent.as_deref());
        }
        false
    }

    /// v12 `docTranslator`.
    fn translate_item(&mut self, scope: &str, item: &mut Item) {
        match item {
            Item::Relation { state1, state2, .. } => {
                self.translate(scope, state1, true);
                self.translate(scope, state2, false);
            }
            Item::State(s) => self.translate(scope, s, true),
            _ => {}
        }
    }

    fn translate(&mut self, scope: &str, item: &mut StateItem, first: bool) {
        if item.id == START {
            item.id = format!("{scope}{}", if first { "_start" } else { "_end" });
            item.start = Some(first);
        } else {
            item.id = js_trim(&item.id).to_owned();
        }
        let Some(doc) = item.doc.take() else {
            return;
        };
        let mut regions: Vec<StateItem> = Vec::new();
        let mut current: Vec<Item> = Vec::new();
        for stmt in doc {
            match stmt {
                Item::State(s) if s.divider() => {
                    let mut r = s;
                    r.doc = Some(std::mem::take(&mut current));
                    regions.push(r);
                }
                other => current.push(other),
            }
        }
        let mut doc: Vec<Item>;
        if !regions.is_empty() && !current.is_empty() {
            let last = regions.last().expect("not empty").clone();
            let n = regions.len();
            let mut tail = last;
            tail.doc = Some(current);
            tail.ast = item.tail.as_ref().map_or(tail.ast, |t| t.0.clone());
            tail.region = Some(item.tail.as_ref().map_or(n + 1, |t| t.1));
            regions.push(tail);
            for (k, r) in regions.iter_mut().enumerate() {
                r.id = region_id(&item.id, r.region.unwrap_or(k + 1));
            }
            doc = regions.into_iter().map(Item::State).collect();
        } else if !regions.is_empty() {
            if !self.empty_region_warned {
                self.empty_region_warned = true;
                let range = regions.last().map_or(item.range, |r| r.range);
                self.warn(
                    "EMPTY_REGION",
                    "A `--` separator needs states after it: a composite state whose last region is empty is drawn without regions.".into(),
                    range,
                );
            }
            // The dividers are dropped; what they held stays in order.
            doc = Vec::new();
            for r in regions {
                doc.extend(r.doc.unwrap_or_default());
            }
            doc.extend(current);
        } else {
            doc = current;
        }
        let id = item.id.clone();
        for stmt in &mut doc {
            self.translate_item(&id, stmt);
        }
        item.doc = Some(doc);
    }

    /// v12 `addState`: the table entry of `id` (trimmed).
    fn add_state(&mut self, id: &str, classes: Option<&[String]>) -> String {
        let key = js_trim(id).to_owned();
        self.table.entry(key.clone()).or_default();
        for c in classes.unwrap_or_default() {
            self.set_css_class(&key, js_trim(c));
        }
        key
    }

    /// The entry of `id`, or a new one under its trimmed name.
    fn entry(&mut self, id: &str) -> &mut Entry {
        let key = if self.table.contains_key(id) {
            id.to_owned()
        } else {
            self.add_state(id, None)
        };
        self.table.get_mut(&key).expect("added")
    }

    /// v12 `setCssClass`.
    fn set_css_class(&mut self, ids: &str, cls: &str) {
        for id in ids.split(',') {
            self.entry(id).classes.push(cls.to_owned());
        }
    }

    /// v12 `extract`.
    fn extract(&mut self, root: &[Item]) {
        for item in root {
            match item {
                Item::State(s) => {
                    self.add_state(&s.id, None);
                    self.class_not_applied(s, None);
                    if let Some(doc) = &s.doc
                        && !s.divider()
                    {
                        self.classes_inside(doc, &s.id);
                    }
                }
                Item::Relation { state1, state2, .. } => {
                    self.add_state(&state1.id, state1.classes.as_deref());
                    self.add_state(&state2.id, state2.classes.as_deref());
                }
                Item::ClassDef { id, classes } => self.add_style_class(js_trim(id), classes),
                Item::Style { id, style_class } => {
                    let styles: Vec<String> = style_class
                        .split(',')
                        .map(|x| js_trim(&x.replace(';', "")).to_owned())
                        .collect();
                    for id in js_trim(id).split(',') {
                        self.entry(id).styles = styles.clone();
                    }
                }
                Item::ApplyClass { id, style_class } => {
                    self.set_css_class(js_trim(id), style_class);
                }
                Item::Click {
                    id,
                    url,
                    tooltip,
                    ast,
                } => self.links.push(Link {
                    ast: ast.clone(),
                    id: id.clone(),
                    url: unquote(url),
                    tooltip: unquote(tooltip),
                }),
                Item::Dir(_) | Item::Noop => {}
            }
        }
    }

    fn class_not_applied(&mut self, item: &StateItem, composite: Option<&str>) {
        let Some(cls) = item.classes.as_ref().and_then(|c| c.first()) else {
            return;
        };
        let place = match composite {
            Some(c) => format!("inside composite state `{c}`"),
            None => "on a state written on its own".into(),
        };
        let message = format!(
            "`:::{cls}` {place} sets no class (v12 ignores it too): use it in a top-level transition, or write `class {} {cls}` at the top level.",
            item.id
        );
        self.warn("CLASS_NOT_APPLIED", message, item.range);
    }

    fn classes_inside(&mut self, doc: &[Item], composite: &str) {
        for stmt in doc {
            match stmt {
                Item::Relation { state1, state2, .. } => {
                    self.class_not_applied(state1, Some(composite));
                    self.class_not_applied(state2, Some(composite));
                }
                Item::State(s) => {
                    self.class_not_applied(s, Some(composite));
                    if let Some(d) = &s.doc {
                        let inner = if s.divider() {
                            composite
                        } else {
                            s.id.as_str()
                        };
                        self.classes_inside(d, inner);
                    }
                }
                _ => {}
            }
        }
    }

    /// v12 `addStyleClass`.
    fn add_style_class(&mut self, id: &str, attributes: &str) {
        let at = match self.classes.iter().position(|c| c.id == id) {
            Some(i) => i,
            None => {
                self.classes.push(StyleClass {
                    id: id.to_owned(),
                    styles: Vec::new(),
                    text_styles: Vec::new(),
                });
                self.classes.len() - 1
            }
        };
        if attributes.is_empty() {
            return;
        }
        let c = &mut self.classes[at];
        for attrib in attributes.split(',') {
            let fixed = js_trim(&attrib.replacen(';', "", 1)).to_owned();
            if attrib.contains("color") {
                c.text_styles.push(
                    fixed
                        .replacen("fill", "bgFill", 1)
                        .replacen("color", "fill", 1),
                );
            }
            c.styles.push(fixed);
        }
    }

    /// v12 `dataFetcher` with `setupDoc`.
    fn fetch(&mut self, item: &StateItem, parent: Option<&StateItem>) {
        if item.id != "root" {
            self.node(item, parent);
        }
        for stmt in item.doc.as_deref().unwrap_or_default() {
            match stmt {
                Item::State(s) => self.fetch(s, Some(item)),
                Item::Relation {
                    state1,
                    state2,
                    ast,
                    description,
                } => {
                    self.fetch(state1, Some(item));
                    self.fetch(state2, Some(item));
                    self.transitions.push(Transition {
                        id: format!("edge{}", self.edge_count),
                        ast: ast.clone(),
                        from: state1.id.clone(),
                        to: state2.id.clone(),
                        label: description.clone().unwrap_or_default(),
                    });
                    self.edge_count += 1;
                    let range = (state1.range.0, state2.range.1);
                    let (count, max) = (self.transitions.len(), self.max_edges);
                    self.limit("EDGE_LIMIT", count, max, "transitions", range);
                }
                _ => {}
            }
        }
    }

    fn node(&mut self, item: &StateItem, parent: Option<&StateItem>) {
        let id = item.id.clone();
        let mut drawn = false;
        if !self.records.contains_key(&id) {
            let mut shape = Some(RECT.to_owned());
            match item.start {
                Some(true) => shape = Some("stateStart".into()),
                Some(false) => shape = Some("stateEnd".into()),
                None => {}
            }
            if item.kind != Some("default") {
                shape = item.kind.map(str::to_owned);
            }
            let (classes, styles) = self
                .table
                .get(&id)
                .map(|e| (e.classes.clone(), e.styles.clone()))
                .unwrap_or_default();
            self.records.insert(
                id.clone(),
                Record {
                    id: id.clone(),
                    ast: item.ast.clone(),
                    range: item.range,
                    shape,
                    description: Desc::Str(id.clone()),
                    is_group: false,
                    region: false,
                    classes,
                    styles,
                    parent: None,
                    dir: None,
                    markdown: None,
                },
            );
            if !id.is_empty() && id != "</join></fork>" && id != "</choice>" {
                drawn = true;
                self.order.push(id.clone());
            }
        }
        let rec = self.records.get_mut(&id).expect("inserted");
        describe(rec, item.description.as_ref(), item.markdown);
        if !rec.is_group
            && let Some(doc) = &item.doc
        {
            rec.is_group = true;
            let dir = dir_of(doc).map(str::to_owned);
            if dir.is_some() {
                rec.dir.clone_from(&dir);
            }
            if item.divider()
                && let Some(p) = parent
            {
                rec.shape = Some("divider".into());
                rec.region = true;
                self.regions.push(Region {
                    id: id.clone(),
                    ast: item.ast.clone(),
                    parent: p.id.clone(),
                    dir,
                });
            } else {
                rec.shape = Some(GROUP.into());
                if item.ast.starts_with("s:") {
                    rec.ast.clone_from(&item.ast);
                }
            }
        }
        // One check per state the model draws (D608); a region is not a state.
        if drawn && !self.records[&id].region {
            self.states += 1;
            let (count, max) = (self.states, self.max_nodes);
            self.limit("NODE_LIMIT", count, max, "states", item.range);
        }
        if let Some(p) = parent
            && p.id != "root"
            && !self.holds(&id, &p.id)
        {
            let rec = self.records.get_mut(&id).expect("inserted");
            rec.parent = Some(p.id.clone());
        }
        if let Some(n) = &item.note {
            let side = if n.position == "left of" {
                "left"
            } else {
                "right"
            };
            self.notes.push(Note {
                ast: n.ast.clone(),
                target: id,
                side: side.into(),
                text: n.text.clone(),
            });
            self.edge_count += 1;
        }
    }
}

/// Before a mention adds its description to `rec`: when that description was written as a
/// markdown string, the index its first line takes among `rec`'s descriptions, as [`describe`]
/// merges them (a description equal to the id is replaced).
fn mark(rec: &mut Record, markdown: bool) {
    if !markdown {
        return;
    }
    let at = match &rec.description {
        Desc::List(l) => l.len(),
        Desc::Str(s) if !s.is_empty() && *s != rec.id => 1,
        Desc::Str(_) => 0,
    };
    rec.markdown.get_or_insert_with(Vec::new).push(at);
}

/// The description of one mention, as `dataFetcher` adds it to the node.
fn describe(rec: &mut Record, d: Option<&Desc>, markdown: bool) {
    if let Some(d) = d.filter(|d| d.truthy()) {
        mark(rec, markdown);
        let flat = d.lines();
        match std::mem::replace(&mut rec.description, Desc::Str(String::new())) {
            Desc::List(mut l) => {
                rec.shape = Some(WITH_DESC.into());
                l.extend(flat);
                rec.description = Desc::List(l);
            }
            Desc::Str(s) if !s.is_empty() => {
                rec.shape = Some(WITH_DESC.into());
                rec.description = if s == rec.id {
                    Desc::List(flat)
                } else {
                    let mut l = vec![s];
                    l.extend(flat);
                    Desc::List(l)
                };
            }
            Desc::Str(_) => {
                rec.shape = Some(RECT.into());
                rec.description = d.clone();
            }
        }
    }
    if let Desc::List(l) = &rec.description
        && l.len() == 1
        && rec.shape.as_deref() == Some(WITH_DESC)
    {
        rec.shape = Some(if rec.is_group { GROUP } else { RECT }.into());
    }
}
