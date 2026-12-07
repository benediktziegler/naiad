// Ported from @mermaid-js/diagram-agentflow 13.0.0-alpha.1, `src/parser/model.ts`, which
// upstream wrote from a copy of v13 flowchart's builder, itself ported from Pele's
// `src/diagrams/flowchart/db.ts` @ 3a2f075.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// Pele: Copyright (c) 2026 kepano. MIT License (see THIRD_PARTY_NOTICES).

//! The agentflow model, and the builder the parser drives. The builder does what v12's
//! `AgentFlowDB` did with each parsed statement, and reports at parse what v12 reported from
//! `getData()`: shapes drawn as the default, and the containment that would close a cycle.

use std::collections::{HashMap, HashSet};

use naiad_core::Severity;
use naiad_core::jsnum::json_string;
use naiad_core::preprocess::js_trim;
use naiad_core::yaml::{YamlMap, YamlValue, get};
use serde::Serialize;
use serde::ser::SerializeMap;

use crate::containment::{FlowOpenings, Opening, collapsed_into, containment};
use crate::shapes::{RESERVED_ID, drawn_shape, is_valid_shape, resolve_shape, vertex_kind};

/// How a label's text is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LabelType {
    /// Plain text.
    #[default]
    Text,
    /// A `"…"` string.
    String,
    /// A `` "`…`" `` markdown string.
    Markdown,
}

impl LabelType {
    /// `markdown`, `string` or `text`; anything else reads as markdown (v12).
    pub fn of(s: Option<&str>) -> Self {
        match s {
            Some("string") => LabelType::String,
            Some("text") => LabelType::Text,
            _ => LabelType::Markdown,
        }
    }

    fn name(self) -> &'static str {
        match self {
            LabelType::Text => "text",
            LabelType::String => "string",
            LabelType::Markdown => "markdown",
        }
    }
}

fn serialize_pairs<S: serde::Serializer>(
    pairs: &[(String, String)],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let mut m = serializer.serialize_map(Some(pairs.len()))?;
    for (k, v) in pairs {
        m.serialize_entry(k, v)?;
    }
    m.end()
}

fn serialize_meta<S: serde::Serializer>(
    meta: &Option<YamlMap>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    naiad_core::yaml::serialize_map(meta, serializer)
}

/// A node or connector.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Vertex {
    /// Its id.
    pub id: String,
    /// The semantic AST id of its first mention.
    pub ast: String,
    /// Its label.
    pub text: String,
    /// How the label is read.
    pub label_type: LabelType,
    /// `task`, `tool`, `input`, `decision`, `refdoc`, `action` or `connector`.
    pub kind: String,
    /// The drawn shape (`rounded`, `fr-rect`, `lean-r`, `diam`, `lin-doc`, `hex`).
    pub shape: String,
    /// Whether it is a `connector`.
    pub connector: bool,
    /// `style` declarations.
    pub styles: Vec<String>,
    /// Class names.
    pub classes: Vec<String>,
    /// `[|field:value|…]` properties.
    #[serde(serialize_with = "serialize_pairs")]
    pub props: Vec<(String, String)>,
    /// Its v12 type (a bracket shape or a `@{ shape }` name).
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub ty: Option<String>,
    /// `@{ … }` data.
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_meta"
    )]
    pub metadata: Option<YamlMap>,
    /// `click … href` URL.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// The link target.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link_target: Option<String>,
    /// The flow that holds it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// The collapsed flow that hides it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collapsed_into: Option<String>,
}

/// An edge.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Edge {
    /// Its id.
    pub id: String,
    /// The semantic AST id.
    pub ast: String,
    /// Whether the id was written.
    pub is_user_defined_id: bool,
    /// The node it leaves.
    pub start: String,
    /// The node it arrives at.
    pub end: String,
    /// `arrow_point`, `arrow_cross`, `arrow_open` or `INVALID`.
    #[serde(rename = "type")]
    pub arrow: String,
    /// `normal`, `dotted` or `INVALID`.
    pub stroke: String,
    /// Its label.
    pub text: String,
    /// How the label is read.
    pub label_type: LabelType,
    /// Class names.
    pub classes: Vec<String>,
    /// How many ranks it spans at least, at most 10.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub length: Option<f64>,
    /// `sequence`, `failure` or `reference`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub semantic: Option<String>,
    /// Its curve.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interpolate: Option<String>,
    /// `linkStyle` declarations.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<Vec<String>>,
    /// `@{ … }` data.
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_meta"
    )]
    pub metadata: Option<YamlMap>,
    /// `@{ animate }`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub animate: Option<bool>,
    /// `@{ animation }`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub animation: Option<String>,
}

/// A `flow`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Flow {
    /// Its id.
    pub id: String,
    /// The semantic AST id.
    pub ast: String,
    /// Its title.
    pub title: String,
    /// How the title is read.
    pub label_type: LabelType,
    /// Its members.
    pub nodes: Vec<String>,
    /// Class names.
    pub classes: Vec<String>,
    /// `style` declarations.
    pub styles: Vec<String>,
    /// `view: collapsed`.
    pub collapsed: bool,
    /// Its own direction.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    /// `@{ … }` data.
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_meta"
    )]
    pub metadata: Option<YamlMap>,
    /// The flow that holds it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// The collapsed flow that hides it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collapsed_into: Option<String>,
}

/// A `classDef`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassDef {
    /// Its name.
    pub id: String,
    /// Declarations.
    pub styles: Vec<String>,
    /// The declarations that set a colour, for text.
    pub text_styles: Vec<String>,
}

/// A `click … href` link.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Link {
    /// The node id.
    pub id: String,
    /// The URL, trimmed.
    pub url: String,
    /// The target.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
}

/// A `click … callback` or `call`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Callback {
    /// The node id.
    pub id: String,
    /// The function name.
    pub name: String,
    /// Its arguments, as written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub args: Option<String>,
    /// Where (UTF-16 offsets).
    #[serde(skip)]
    pub range: (usize, usize),
}

/// A problem v12 reported from `getData()`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    /// The code.
    pub id: String,
    /// Always `warning`.
    pub severity: String,
    /// The message.
    pub message: String,
    /// The node it is about.
    pub node_id: String,
}

/// The plain-data result of an agentflow parse.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AgentflowModel {
    /// `TB`, `BT`, `LR` or `RL` (or whatever was written).
    pub direction: String,
    /// Nodes and connectors, in the order they were first mentioned (flows' own ids left out).
    pub vertices: Vec<Vertex>,
    /// Edges.
    pub edges: Vec<Edge>,
    /// Flows, in the order they closed.
    pub flows: Vec<Flow>,
    /// Connector ids.
    pub connectors: Vec<String>,
    /// Ids written in `global` blocks.
    pub globals: Vec<String>,
    /// Class definitions.
    pub classes: Vec<ClassDef>,
    /// Tooltips by node id.
    pub tooltips: Vec<(String, String)>,
    /// Links.
    pub links: Vec<Link>,
    /// Callbacks.
    pub callbacks: Vec<Callback>,
    /// `accTitle`.
    pub acc_title: String,
    /// `accDescr`.
    pub acc_descr: String,
    /// What v12's `getData()` reported.
    pub findings: Vec<Finding>,
    /// The front matter title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// `linkStyle default interpolate`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_interpolate: Option<String>,
    /// `linkStyle default` declarations.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_style: Option<Vec<String>>,
}

/// A diagnostic with a UTF-16 range.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Diag {
    pub severity: Severity,
    pub code: String,
    pub message: String,
    pub start: usize,
    pub end: usize,
}

/// A label as the parser read it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LabelRun {
    pub text: String,
    pub kind: &'static str,
    pub start: usize,
    pub end: usize,
}

/// What a link's arrow spells.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct LinkInfo {
    pub arrow: String,
    pub stroke: String,
    pub length: Option<f64>,
    pub semantic: Option<&'static str>,
    pub text: Option<(String, &'static str)>,
    pub id: Option<String>,
}

fn unquote(text: &str) -> &str {
    if text.len() >= 2 && text.starts_with('"') && text.ends_with('"') {
        &text[1..text.len() - 1]
    } else if text == "\"" {
        ""
    } else {
        text
    }
}

/// v12 `computeEdgeSemantic`.
fn semantic_of(ty: &str, stroke: &str) -> Option<&'static str> {
    match (ty, stroke) {
        ("arrow_point", "normal") => Some("sequence"),
        ("arrow_cross", "normal") => Some("failure"),
        ("arrow_open", "dotted") => Some("reference"),
        _ => None,
    }
}

/// v12 agentflow's `destructLink`: `--+[x>]` and `-.+-`, or `-- text --+[x>]`.
pub(crate) fn destruct_link(end: &str, start: Option<&str>) -> LinkInfo {
    let s = js_trim(end);
    let last = s.chars().next_back();
    let mut line = match last {
        Some(c) => &s[..s.len() - c.len_utf8()],
        None => "",
    };
    let ty = match last {
        Some('x') => "arrow_cross",
        Some('>') => "arrow_point",
        _ => {
            line = s;
            "arrow_open"
        }
    };
    let mut stroke = "normal";
    let mut length = line.encode_utf16().count() as f64 - 1.0;
    let dots = line.matches('.').count();
    if dots > 0 {
        stroke = "dotted";
        length = dots as f64;
    }
    if let Some(start) = start
        && js_trim(start).contains('.') != (stroke == "dotted")
    {
        return LinkInfo {
            arrow: "INVALID".into(),
            stroke: "INVALID".into(),
            ..LinkInfo::default()
        };
    }
    LinkInfo {
        arrow: ty.into(),
        stroke: stroke.into(),
        length: Some(length),
        semantic: semantic_of(ty, stroke),
        ..LinkInfo::default()
    }
}

/// JSON text of a YAML value, as `JSON.stringify` writes it.
pub(crate) fn json(v: &YamlValue) -> String {
    match v {
        YamlValue::Null => "null".into(),
        YamlValue::Bool(b) => b.to_string(),
        YamlValue::Number(n) if n.is_finite() => naiad_core::jsnum::to_string(*n),
        YamlValue::Number(_) => "null".into(),
        YamlValue::String(s) => json_string(s),
        YamlValue::Seq(items) => {
            format!("[{}]", items.iter().map(json).collect::<Vec<_>>().join(","))
        }
        YamlValue::Map(m) => format!(
            "{{{}}}",
            m.iter()
                .map(|(k, v)| format!("{}:{}", json_string(k), json(v)))
                .collect::<Vec<_>>()
                .join(",")
        ),
    }
}

/// A YAML value as JavaScript's `toString` writes it, as v12's sanitiser used it.
fn v12_text(v: &YamlValue) -> String {
    match v {
        YamlValue::Seq(items) => items
            .iter()
            .map(|v| match v {
                YamlValue::Null => String::new(),
                v => v12_text(v),
            })
            .collect::<Vec<_>>()
            .join(","),
        YamlValue::Map(_) => "[object Object]".into(),
        YamlValue::String(s) => s.clone(),
        v => json(v),
    }
}

/// `{ ...a, ...b }`.
fn merge(into: &mut Option<YamlMap>, doc: &YamlMap) {
    let meta = into.get_or_insert_with(Vec::new);
    for (k, v) in doc {
        match meta.iter_mut().find(|(mk, _)| mk == k) {
            Some(slot) => slot.1 = v.clone(),
            None => meta.push((k.clone(), v.clone())),
        }
    }
}

/// What a vertex mention adds to it.
#[derive(Debug, Default)]
pub(crate) struct Parts {
    pub label: Option<LabelRun>,
    pub ty: Option<String>,
    pub shape_at: Option<(usize, usize)>,
    pub styles: Option<Vec<String>>,
    pub props: Option<(String, String)>,
    /// `Some(None)`: a block that did not parse.
    pub data: Option<Option<YamlMap>>,
    pub mention: Option<String>,
}

/// An entry of a flow's member list, as v12's grammar collected it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Item {
    Str(String),
    Names(Vec<String>),
    Dir(String),
}

pub(crate) struct BuilderOptions {
    pub max_edges: f64,
    pub max_nodes: f64,
    pub inherit_dir: bool,
}

#[derive(Debug, Clone)]
struct Mark {
    at: (usize, usize),
}

#[derive(Debug, Default)]
struct Marks {
    data: Vec<Mark>,
    view: Option<Mark>,
    shape: Option<Mark>,
}

struct Replaced {
    at: (usize, usize),
    id: String,
    first: (usize, usize),
}

/// Collects one parse's model, in v12 AgentFlowDB order.
pub(crate) struct AgentflowBuilder {
    options: BuilderOptions,
    pub direction: String,
    vertices: Vec<Vertex>,
    vertex_at: HashMap<String, usize>,
    pub edges: Vec<Edge>,
    classes: Vec<ClassDef>,
    class_at: HashMap<String, usize>,
    flows: Vec<Flow>,
    flow_at: HashMap<String, usize>,
    tooltips: Vec<(String, String)>,
    tooltip_at: HashMap<String, usize>,
    links: Vec<Link>,
    pub callbacks: Vec<Callback>,
    default_interpolate: Option<String>,
    default_style: Option<Vec<String>>,
    acc_title: String,
    acc_descr: String,
    openings: FlowOpenings,
    edge_at: HashMap<String, usize>,
    connector_ids: Vec<String>,
    global_nodes: Vec<String>,
    global_set: HashSet<String>,
    pair_count: HashMap<(String, String), usize>,
    members: HashSet<String>,
    marks: Vec<Option<(String, Marks)>>,
    mark_at: HashMap<String, usize>,
    first_at: HashMap<String, (usize, usize)>,
    sub_count: usize,
    nodes_hit: bool,
    edges_hit: bool,
    reserved_at: Vec<Mark>,
    replaced: Vec<Replaced>,
    findings: Vec<Finding>,
    pub diags: Vec<Diag>,
}

/// Upstream's `readPin`: a node's shape data pins it when both `x` and `y` are integers of at
/// most 1e9 either way. Only a layout like TALA reads pins, so the built-in engines only report
/// a value that is no pin, a half pin included.
fn pin_problem(doc: &YamlMap) -> Option<&'static str> {
    let integer = |v: Option<&YamlValue>| matches!(v, Some(YamlValue::Number(n)) if n.fract() == 0.0 && n.abs() <= 1e9);
    let (x, y) = (get(doc, "x"), get(doc, "y"));
    if x.is_none() && y.is_none() || integer(x) && integer(y) {
        return None;
    }
    Some("x and y must both be integers from -1e9 to 1e9")
}

impl AgentflowBuilder {
    pub fn new(options: BuilderOptions) -> Self {
        Self {
            options,
            direction: "TB".into(),
            vertices: Vec::new(),
            vertex_at: HashMap::new(),
            edges: Vec::new(),
            classes: Vec::new(),
            class_at: HashMap::new(),
            flows: Vec::new(),
            flow_at: HashMap::new(),
            tooltips: Vec::new(),
            tooltip_at: HashMap::new(),
            links: Vec::new(),
            callbacks: Vec::new(),
            default_interpolate: None,
            default_style: None,
            acc_title: String::new(),
            acc_descr: String::new(),
            openings: FlowOpenings::default(),
            edge_at: HashMap::new(),
            connector_ids: Vec::new(),
            global_nodes: Vec::new(),
            global_set: HashSet::new(),
            pair_count: HashMap::new(),
            members: HashSet::new(),
            marks: Vec::new(),
            mark_at: HashMap::new(),
            first_at: HashMap::new(),
            sub_count: 0,
            nodes_hit: false,
            edges_hit: false,
            reserved_at: Vec::new(),
            replaced: Vec::new(),
            findings: Vec::new(),
            diags: Vec::new(),
        }
    }

    pub fn error(&mut self, code: &str, message: String, at: (usize, usize)) {
        self.diags.push(Diag {
            severity: Severity::Error,
            code: code.into(),
            message,
            start: at.0,
            end: at.1,
        });
    }

    pub fn warn(&mut self, code: &str, message: String, at: (usize, usize)) {
        self.diags.push(Diag {
            severity: Severity::Warning,
            code: code.into(),
            message,
            start: at.0,
            end: at.1,
        });
    }

    /// The vertex `id`'s AST id.
    pub fn vertex_ast(&self, id: &str) -> Option<&str> {
        self.vertex_at
            .get(id)
            .map(|&i| self.vertices[i].ast.as_str())
    }

    /// Gives vertex `id` the AST id `ast`.
    pub fn set_vertex_ast(&mut self, id: &str, ast: String) {
        if let Some(&i) = self.vertex_at.get(id) {
            self.vertices[i].ast = ast;
        }
    }

    pub fn is_connector(&self, id: &str) -> bool {
        self.vertex_at
            .get(id)
            .is_some_and(|&i| self.vertices[i].connector)
    }

    fn marks_of(&mut self, id: &str) -> &mut Marks {
        let i = match self.mark_at.get(id) {
            Some(&i) => i,
            None => {
                self.marks.push(Some((id.to_owned(), Marks::default())));
                self.mark_at.insert(id.to_owned(), self.marks.len() - 1);
                self.marks.len() - 1
            }
        };
        &mut self.marks[i].as_mut().expect("live mark").1
    }

    /// v12 `addVertex`: route `parts` to a flow, connector or edge, else to the vertex `id`.
    pub fn add_vertex(&mut self, id: &str, ast: &str, at: (usize, usize), parts: Parts) {
        if js_trim(id).is_empty() {
            return;
        }
        let mut authored: Option<YamlValue> = None;
        let doc: Option<YamlMap> = match &parts.data {
            Some(Some(data)) => {
                let mut d = data.clone();
                authored = get(&d, "shape").cloned();
                if let Some(YamlValue::String(s)) = &authored {
                    let r = resolve_shape(s);
                    if r != s
                        && let Some(slot) = d.iter_mut().find(|(k, _)| k == "shape")
                    {
                        slot.1 = YamlValue::String(r.to_owned());
                    }
                }
                Some(d)
            }
            _ => None,
        };
        let mark = Mark { at };
        if self.routed(id, doc.as_ref(), &mark) {
            return;
        }
        let vi = match self.vertex_at.get(id) {
            Some(&i) => i,
            None => {
                if self.vertices.len() as f64 >= self.options.max_nodes {
                    if !self.nodes_hit {
                        self.nodes_hit = true;
                        let max = naiad_core::jsnum::to_string(self.options.max_nodes);
                        self.error(
                            "NODE_LIMIT",
                            format!("Node limit exceeded: the diagram has more than {max} nodes. The limit is set by the page or app that renders the diagram."),
                            at,
                        );
                    }
                    return;
                }
                self.vertices.push(Vertex {
                    id: id.to_owned(),
                    ast: ast.to_owned(),
                    text: id.to_owned(),
                    label_type: LabelType::Text,
                    kind: "task".into(),
                    shape: "rounded".into(),
                    connector: false,
                    styles: Vec::new(),
                    classes: Vec::new(),
                    props: Vec::new(),
                    ty: None,
                    metadata: None,
                    link: None,
                    link_target: None,
                    parent: None,
                    collapsed_into: None,
                });
                self.vertex_at
                    .insert(id.to_owned(), self.vertices.len() - 1);
                self.first_at.insert(id.to_owned(), at);
                self.vertices.len() - 1
            }
        };
        {
            let vertex = &mut self.vertices[vi];
            if let Some(label) = &parts.label {
                vertex.label_type = LabelType::of(Some(label.kind));
                vertex.text = unquote(js_trim(&label.text)).to_owned();
            }
            if let Some(styles) = &parts.styles {
                vertex.styles.extend(styles.iter().cloned());
            }
            if let Some((k, v)) = &parts.props {
                match vertex.props.iter_mut().find(|(pk, _)| pk == k) {
                    Some(slot) => slot.1 = v.clone(),
                    None => vertex.props.push((k.clone(), v.clone())),
                }
            }
        }
        if let Some(ty) = &parts.ty {
            self.vertices[vi].ty = Some(ty.clone());
            let shape_mark = Mark {
                at: parts.shape_at.unwrap_or(at),
            };
            self.marks_of(id).shape = Some(shape_mark);
        }
        let Some(doc) = doc else { return };
        merge(&mut self.vertices[vi].metadata, &doc);
        let marks = self.marks_of(id);
        marks.data.push(mark.clone());
        if get(&doc, "view").is_some() {
            marks.view = Some(mark.clone());
        }
        if let Some(shape) = get(&doc, "shape").filter(|s| s.truthy()).cloned() {
            self.data_shape(vi, authored.as_ref(), &shape, &mark);
        }
        if get(&doc, "label").is_some_and(YamlValue::truthy) {
            self.data_label(vi, &doc, at);
        }
        self.data_pin(vi, &doc, at);
    }

    /// `x` and `y` of one `@{ … }` block: a half pin is reported. Only a layout like TALA reads
    /// pins, so the built-in engines only report a value that is no pin.
    fn data_pin(&mut self, vi: usize, doc: &YamlMap, at: (usize, usize)) {
        let Some(problem) = pin_problem(doc) else {
            return;
        };
        let id = self.vertices[vi].id.clone();
        self.warn(
            "PIN_INVALID",
            format!(
                "Node {}: {problem}; this block does not pin it.",
                json_string(&id)
            ),
            at,
        );
    }

    fn data_label(&mut self, vi: usize, doc: &YamlMap, at: (usize, usize)) {
        let label = get(doc, "label").cloned().unwrap_or(YamlValue::Null);
        let ty = get(doc, "labelType").cloned();
        let id = self.vertices[vi].id.clone();
        // A label is text unless it is a markdown string or has a `labelType` (`shapeDataLabel`).
        let written = v12_text(&label);
        let markdown = ty.is_none().then(|| {
            js_trim(&written)
                .strip_prefix('`')
                .and_then(|t| t.strip_suffix('`'))
                .filter(|t| !t.contains('`'))
                .map(str::to_owned)
        });
        let text = match markdown.flatten() {
            Some(md) => md,
            None => written.clone(),
        };
        self.vertices[vi].text = text.clone();
        if !matches!(label, YamlValue::String(_)) {
            self.warn(
                "NODE_DATA_COERCED",
                format!(
                    "Node {}: label {} is read as {} (as in v12); write it as a quoted string.",
                    json_string(&id),
                    json(&label),
                    json_string(&written)
                ),
                at,
            );
        }
        let lt = match &ty {
            Some(YamlValue::String(s)) => LabelType::of(Some(s)),
            Some(_) => LabelType::Markdown,
            None if text != written => LabelType::Markdown,
            None => LabelType::Text,
        };
        self.vertices[vi].label_type = lt;
        if let Some(t) = &ty
            && !matches!(t, YamlValue::String(s) if s == lt.name())
        {
            self.warn(
                "NODE_DATA_COERCED",
                format!(
                    "Node {}: labelType {} is read as `markdown` (as in v12); write it as `text`, `string` or `markdown`.",
                    json_string(&id),
                    json(t)
                ),
                at,
            );
        }
    }

    /// Whether a `connector connectors` or `flow connectors` takes the reserved id.
    pub fn reserved_claimed(&self) -> bool {
        self.flow_at.contains_key(RESERVED_ID) || self.is_connector(RESERVED_ID)
    }

    fn routed(&mut self, id: &str, doc: Option<&YamlMap>, mark: &Mark) -> bool {
        if let Some(&fi) = self.flow_at.get(id)
            && let Some(doc) = doc
        {
            let flow = &mut self.flows[fi];
            merge(&mut flow.metadata, doc);
            flow.collapsed = flow
                .metadata
                .as_ref()
                .and_then(|m| get(m, "view"))
                .is_some_and(|v| matches!(v, YamlValue::String(s) if s == "collapsed"));
            return true;
        }
        if let Some(&vi) = self.vertex_at.get(id)
            && self.vertices[vi].connector
            && let Some(doc) = doc
        {
            merge(&mut self.vertices[vi].metadata, doc);
            return true;
        }
        if id == RESERVED_ID {
            self.reserved_at.push(mark.clone());
            return true;
        }
        let Some(&ei) = self.edge_at.get(id) else {
            return false;
        };
        if let Some(doc) = doc {
            self.edge_data(ei, doc, mark.at);
        }
        true
    }

    fn data_shape(
        &mut self,
        vi: usize,
        authored: Option<&YamlValue>,
        shape: &YamlValue,
        mark: &Mark,
    ) {
        let at = mark.at;
        let authored = match authored {
            Some(YamlValue::String(s)) => s.clone(),
            other => {
                let text = other.map_or_else(|| "undefined".into(), json);
                self.error("UNKNOWN_SHAPE", format!("No such shape: {text}."), at);
                return;
            }
        };
        if authored != authored.to_lowercase() || authored.contains('_') {
            self.error(
                "UNKNOWN_SHAPE",
                format!("No such shape: {authored}. Shape names should be lowercase."),
                at,
            );
            return;
        }
        let resolved = shape.to_js_string();
        if !is_valid_shape(&resolved) {
            let bare = authored
                .trim_end_matches(|c: char| naiad_core::preprocess::is_space(c) || c == ',');
            let comma = if bare != authored && is_valid_shape(resolve_shape(bare)) {
                format!(
                    " The comma is part of the name: remove it (`shape: {bare}`), or quote the name (`shape: \"{bare}\",`)."
                )
            } else {
                String::new()
            };
            self.error(
                "UNKNOWN_SHAPE",
                format!("No such shape: {resolved}.{comma}"),
                at,
            );
            return;
        }
        self.vertices[vi].ty = Some(resolved);
        let id = self.vertices[vi].id.clone();
        self.marks_of(&id).shape = Some(mark.clone());
    }

    fn edge_data(&mut self, ei: usize, doc: &YamlMap, at: (usize, usize)) {
        merge(&mut self.edges[ei].metadata, doc);
        let id = self.edges[ei].id.clone();
        let mut drops = Vec::new();
        if let Some(animate) = get(doc, "animate") {
            match animate {
                YamlValue::Bool(b) => self.edges[ei].animate = Some(*b),
                YamlValue::String(s) if s == "true" || s == "false" => {
                    self.edges[ei].animate = Some(s == "true");
                }
                v => drops.push(("animate", "true or false", v.clone())),
            }
        }
        if let Some(animation) = get(doc, "animation") {
            match animation {
                YamlValue::String(s) if s == "fast" || s == "slow" => {
                    self.edges[ei].animation = Some(s.clone());
                }
                v => drops.push(("animation", "fast or slow", v.clone())),
            }
        }
        if let Some(curve) = get(doc, "curve") {
            match curve {
                YamlValue::String(s) => self.edges[ei].interpolate = Some(s.clone()),
                v => drops.push(("curve", "a curve name", v.clone())),
            }
        }
        for (key, want, v) in drops {
            self.warn(
                "EDGE_DATA_DROPPED",
                format!(
                    "Edge {}: {key} must be {want}; {} was ignored.",
                    json_string(&id),
                    json(&v)
                ),
                at,
            );
        }
    }

    fn add_single_link(
        &mut self,
        start: &str,
        end: &str,
        info: &LinkInfo,
        id: Option<&str>,
        ast: String,
    ) {
        let mut edge = Edge {
            id: String::new(),
            ast,
            is_user_defined_id: false,
            start: start.to_owned(),
            end: end.to_owned(),
            arrow: info.arrow.clone(),
            stroke: info.stroke.clone(),
            text: String::new(),
            label_type: LabelType::Text,
            classes: Vec::new(),
            length: info.length.map(|l| if l > 10.0 { 10.0 } else { l }),
            semantic: info.semantic.map(str::to_owned),
            interpolate: self.default_interpolate.clone(),
            style: None,
            metadata: None,
            animate: None,
            animation: None,
        };
        if let Some((text, kind)) = &info.text {
            edge.text = unquote(js_trim(text)).to_owned();
            edge.label_type = LabelType::of(Some(kind));
        }
        let key = (start.to_owned(), end.to_owned());
        let count = self.pair_count.get(&key).copied().unwrap_or(0);
        match id {
            Some(id) if !id.is_empty() && !self.edge_at.contains_key(id) => {
                edge.id = id.to_owned();
                edge.is_user_defined_id = true;
            }
            _ => {
                edge.id = format!("L_{start}_{end}_{}", if count == 0 { 0 } else { count + 1 });
            }
        }
        let eid = edge.id.clone();
        self.edges.push(edge);
        self.pair_count.insert(key, count + 1);
        if !self.edge_at.contains_key(&eid) {
            self.edge_at.insert(eid, self.edges.len() - 1);
        }
    }

    /// v12 `addLink`: every start to every end; the user id goes to the last-start/first-end
    /// pair.
    pub fn add_link(
        &mut self,
        starts: &[String],
        ends: &[String],
        info: &LinkInfo,
        mut ast_for: impl FnMut(&str, &str) -> String,
        at: (usize, usize),
    ) {
        if self.edges_hit {
            return;
        }
        let max = self.options.max_edges;
        let wanted = self.edges.len() + starts.len() * ends.len();
        if wanted as f64 > max {
            let max = naiad_core::jsnum::to_string(max);
            self.edges_hit = true;
            self.error(
                "EDGE_LIMIT",
                format!("Edge limit exceeded: the diagram asks for {wanted} edges, but the limit is {max}. The limit is set by the page or app that renders the diagram."),
                at,
            );
            return;
        }
        let id = info.id.as_ref().map(|s| s.replacen('@', "", 1));
        let last_start = starts.last().cloned();
        let first_end = ends.first().cloned();
        for start in starts {
            for end in ends {
                let own = (Some(start) == last_start.as_ref() && Some(end) == first_end.as_ref())
                    .then_some(id.as_deref())
                    .flatten();
                let ast = ast_for(start, end);
                self.add_single_link(start, end, info, own, ast);
            }
        }
    }

    fn edge_index(&mut self, pos: &str, at: (usize, usize)) -> Option<usize> {
        let canonical = pos == "0"
            || (!pos.is_empty()
                && !pos.starts_with('0')
                && pos.bytes().all(|b| b.is_ascii_digit()));
        let found = if canonical {
            pos.parse::<usize>().ok().filter(|&i| i < self.edges.len())
        } else {
            None
        };
        if found.is_none() {
            let max = self.edges.len() as i64 - 1;
            self.error(
                "LINK_STYLE_INDEX",
                format!("The index {pos} for linkStyle is out of bounds. Valid indices for linkStyle are between 0 and {max}. (Help: Ensure that the index is within the range of existing edges.)"),
                at,
            );
        }
        found
    }

    /// v12 `updateLinkInterpolate`; false (after reporting) for a missing edge.
    pub fn update_link_interpolate(
        &mut self,
        positions: &[String],
        interpolate: &str,
        at: (usize, usize),
    ) -> bool {
        for pos in positions {
            if pos == "default" {
                self.default_interpolate = Some(interpolate.to_owned());
            } else {
                let Some(ei) = self.edge_index(pos, at) else {
                    return false;
                };
                self.edges[ei].interpolate = Some(interpolate.to_owned());
            }
        }
        true
    }

    /// v12 `updateLink`; false (after reporting) for a missing edge. The style list is one
    /// array shared by every edge it is given to, as in v12.
    pub fn update_link(
        &mut self,
        positions: &[String],
        mut style: Vec<String>,
        at: (usize, usize),
    ) -> bool {
        let mut targets: Vec<usize> = Vec::new();
        let mut default = false;
        let mut ok = true;
        for pos in positions {
            if pos == "default" {
                default = true;
                continue;
            }
            let Some(ei) = self.edge_index(pos, at) else {
                ok = false;
                break;
            };
            targets.push(ei);
            if !style.is_empty() && !style.iter().any(|s| s.starts_with("fill")) {
                style.push("fill:none".into());
            }
        }
        for ei in targets {
            self.edges[ei].style = Some(style.clone());
        }
        if default {
            self.default_style = Some(style);
        }
        ok
    }

    pub fn add_class(&mut self, ids: &str, styles: &[String]) {
        let joined = styles
            .join(",")
            .replace("\\,", "§§§")
            .replace(',', ";")
            .replace("§§§", ",");
        let style: Vec<&str> = joined.split(';').collect();
        for id in ids.split(',') {
            let ci = match self.class_at.get(id) {
                Some(&i) => i,
                None => {
                    self.classes.push(ClassDef {
                        id: id.to_owned(),
                        styles: Vec::new(),
                        text_styles: Vec::new(),
                    });
                    self.class_at.insert(id.to_owned(), self.classes.len() - 1);
                    self.classes.len() - 1
                }
            };
            let def = &mut self.classes[ci];
            for s in &style {
                if s.contains("color") {
                    def.text_styles.push(s.replacen("fill", "bgFill", 1));
                }
                def.styles.push((*s).to_owned());
            }
        }
    }

    pub fn set_direction(&mut self, dir: &str) {
        let mut d = js_trim(dir).to_owned();
        if d.contains('<') {
            d = "RL".into();
        }
        if d.contains('^') {
            d = "BT".into();
        }
        if d.contains('>') {
            d = "LR".into();
        }
        if d.contains('v') {
            d = "TB".into();
        }
        if d == "TD" {
            d = "TB".into();
        }
        self.direction = d;
    }

    pub fn set_class(&mut self, ids: &str, class: &str) {
        for id in ids.split(',') {
            if let Some(&i) = self.vertex_at.get(id) {
                self.vertices[i].classes.push(class.to_owned());
            }
            if let Some(&i) = self.edge_at.get(id) {
                self.edges[i].classes.push(class.to_owned());
            }
            if let Some(&i) = self.flow_at.get(id) {
                self.flows[i].classes.push(class.to_owned());
            }
        }
    }

    pub fn set_tooltip(&mut self, ids: &str, tooltip: &str) {
        for id in ids.split(',') {
            match self.tooltip_at.get(id) {
                Some(&i) => self.tooltips[i].1 = tooltip.to_owned(),
                None => {
                    self.tooltips.push((id.to_owned(), tooltip.to_owned()));
                    self.tooltip_at
                        .insert(id.to_owned(), self.tooltips.len() - 1);
                }
            }
        }
    }

    pub fn set_link(&mut self, ids: &str, url: &str, target: Option<&str>) {
        let trimmed = js_trim(url).to_owned();
        for id in ids.split(',') {
            self.links.push(Link {
                id: id.to_owned(),
                url: trimmed.clone(),
                target: target.map(str::to_owned),
            });
            if let Some(&i) = self.vertex_at.get(id) {
                let v = &mut self.vertices[i];
                v.link = Some(trimmed.clone());
                v.link_target = target.map(str::to_owned);
            }
        }
        self.set_class(ids, "clickable");
    }

    pub fn set_click_event(
        &mut self,
        ids: &str,
        name: &str,
        at: (usize, usize),
        args: Option<&str>,
    ) {
        for id in ids.split(',') {
            self.callbacks.push(Callback {
                id: id.to_owned(),
                name: name.to_owned(),
                args: args.map(str::to_owned),
                range: at,
            });
        }
        self.set_class(ids, "clickable");
    }

    pub fn set_acc_title(&mut self, text: &str) {
        self.acc_title = text
            .trim_start_matches(naiad_core::preprocess::is_space)
            .to_owned();
    }

    pub fn set_acc_description(&mut self, text: &str) {
        let mut out = String::with_capacity(text.len());
        let mut it = text.chars().peekable();
        while let Some(c) = it.next() {
            out.push(c);
            if c == '\n'
                && it
                    .peek()
                    .is_some_and(|&n| naiad_core::preprocess::is_space(n))
            {
                while it
                    .peek()
                    .is_some_and(|&n| naiad_core::preprocess::is_space(n))
                {
                    it.next();
                }
            }
        }
        self.acc_descr = out;
    }

    /// v12 `addSubGraph` for `flow`: `id_text` is the id as written (none for an anonymous
    /// flow), `title_text` the title. Returns the flow id.
    pub fn add_flow(
        &mut self,
        id_text: Option<&LabelRun>,
        list: &[Item],
        title_text: Option<&LabelRun>,
        opener: (usize, usize),
        ast_for: impl FnOnce(&str) -> String,
    ) -> String {
        let mut seen: HashSet<String> = HashSet::new();
        let mut node_list: Vec<String> = Vec::new();
        let mut dir: Option<String> = None;
        let mut add = |item: &str| {
            if !js_trim(item).is_empty() && seen.insert(item.to_owned()) {
                node_list.push(item.to_owned());
            }
        };
        for entry in list {
            match entry {
                Item::Str(s) => add(s),
                Item::Dir(d) => dir = Some(d.clone()),
                Item::Names(names) => names.iter().for_each(|n| add(n)),
            }
        }
        if dir.is_none() && self.options.inherit_dir {
            dir = Some(self.direction.clone());
        }
        let id = match id_text {
            Some(t) => js_trim(&t.text).to_owned(),
            None => format!("subGraph{}", self.sub_count),
        };
        self.sub_count += 1;
        let nodes: Vec<String> = node_list
            .into_iter()
            .filter(|n| *n != id && !self.global_set.contains(n) && !self.members.contains(n))
            .collect();
        for n in &nodes {
            self.members.insert(n.clone());
        }
        let ast = ast_for(&id);
        self.openings.closed(
            &id,
            Opening {
                at: opener,
                ast: ast.clone(),
            },
            &nodes,
        );
        let title = js_trim(title_text.map_or("", |t| t.text.as_str())).to_owned();
        if let Some(&fi) = self.flow_at.get(&id) {
            let existing = &mut self.flows[fi];
            existing.nodes.extend(nodes);
            if !title.is_empty() {
                existing.title = title;
            }
            if dir.is_some() {
                existing.dir = dir;
            }
            return id;
        }
        self.flows.push(Flow {
            id: id.clone(),
            ast,
            title,
            label_type: LabelType::of(title_text.map(|t| t.kind)),
            nodes,
            classes: Vec::new(),
            styles: Vec::new(),
            collapsed: false,
            dir,
            metadata: None,
            parent: None,
            collapsed_into: None,
        });
        self.flow_at.insert(id.clone(), self.flows.len() - 1);
        id
    }

    /// v12 `addGlobal`: the ids written in the block belong to no flow.
    pub fn add_global(&mut self, list: &[Item]) {
        let add = |s: &str, this: &mut Self| {
            let id = js_trim(s);
            if !id.is_empty() && this.global_set.insert(id.to_owned()) {
                this.global_nodes.push(id.to_owned());
            }
        };
        for item in list {
            match item {
                Item::Str(s) => add(s, self),
                Item::Names(names) => {
                    for n in names {
                        add(n, self);
                    }
                }
                Item::Dir(_) => {}
            }
        }
    }

    /// v12 `addConnector`: a connector record, which replaces a vertex of the same id (in its
    /// place); its title is the id unless one is given. Returns the id.
    pub fn add_connector(
        &mut self,
        name: &str,
        title: &str,
        ast: &str,
        at: (usize, usize),
    ) -> String {
        let id = js_trim(name).to_owned();
        if id.is_empty() {
            return id;
        }
        let t = js_trim(title).to_owned();
        let connector = Vertex {
            id: id.clone(),
            ast: ast.to_owned(),
            text: if t.is_empty() { id.clone() } else { t.clone() },
            label_type: LabelType::Text,
            kind: "connector".into(),
            shape: "rounded".into(),
            connector: true,
            styles: Vec::new(),
            classes: Vec::new(),
            props: Vec::new(),
            ty: None,
            metadata: None,
            link: None,
            link_target: None,
            parent: None,
            collapsed_into: None,
        };
        match self.vertex_at.get(&id) {
            Some(&vi) if self.vertices[vi].connector => {
                if !t.is_empty() {
                    self.vertices[vi].text = t;
                }
                return id;
            }
            Some(&vi) => {
                let first = self.first_at.get(&id).copied().unwrap_or(at);
                self.replaced.push(Replaced {
                    at,
                    id: id.clone(),
                    first,
                });
                if let Some(mi) = self.mark_at.remove(&id) {
                    self.marks[mi] = None;
                }
                self.vertices[vi] = connector;
            }
            None => {
                self.vertices.push(connector);
                self.vertex_at.insert(id.clone(), self.vertices.len() - 1);
            }
        }
        self.first_at.insert(id.clone(), at);
        self.connector_ids.push(id.clone());
        id
    }

    fn once(&mut self, code: &str, list: &[(Mark, String)], message: impl Fn(&str) -> String) {
        let Some((first, m)) = list.first() else {
            return;
        };
        let text = message(m);
        self.warn(code, text, first.at);
    }

    fn drop_warnings(&mut self, line_of: &mut dyn FnMut(usize) -> usize) {
        let mut dropped: Vec<(Mark, String)> = Vec::new();
        let mut ignored: Vec<(Mark, String)> = Vec::new();
        for (id, marks) in self.marks.iter().flatten() {
            if marks.data.is_empty() {
                continue;
            }
            if self.flow_at.contains_key(id) {
                for mark in &marks.data {
                    dropped.push((mark.clone(), format!("The metadata on `{id}` is lost.")));
                }
            } else if let Some(view) = &marks.view
                && !self.is_connector(id)
            {
                ignored.push((
                    view.clone(),
                    format!("`view` on the node `{id}` is ignored."),
                ));
            }
        }
        let chop = |m: &str| m[..m.len() - 1].to_owned();
        dropped.sort_by_key(|(m, _)| m.at.0);
        self.once("AGENTFLOW_METADATA_DROPPED", &dropped, |m| {
            format!("{}: it is written before its `flow`, so it lands on a node that the flow replaces (as in v12). Write it on the `flow` line, or after the flow's `end`.", chop(m))
        });
        self.once("AGENTFLOW_VIEW_IGNORED", &ignored, |m| {
            format!(
                "{}: only a flow can be collapsed (as in v12). Put `view: collapsed` on a flow.",
                chop(m)
            )
        });
        if !self.reserved_claimed() {
            let list: Vec<(Mark, String)> = self
                .reserved_at
                .iter()
                .map(|m| (m.clone(), "The node `connectors` is left out.".into()))
                .collect();
            self.once("AGENTFLOW_RESERVED_ID", &list, |_| {
                "`connectors` is a reserved id: the node is left out of the diagram and its edges have no end there (as in v12). Use another id.".into()
            });
        }
        let replaced: Vec<(Mark, String)> = self
            .replaced
            .iter()
            .map(|r| {
                (
                    Mark { at: r.at },
                    format!(
                        "`connector {}` replaces the node `{}` written at line {}.",
                        r.id,
                        r.id,
                        line_of(r.first.0)
                    ),
                )
            })
            .collect();
        self.once("AGENTFLOW_CONNECTOR_REPLACED", &replaced, |m| {
            format!("{}: the node's label, shape and metadata are dropped (as in v12). Declare the connector before using its id, or use another id.", chop(m))
        });
    }

    /// v12's `getData` rules, run once at the end: globals leave their flows, kinds, the
    /// collapsed flows, each id's parent (cycles cut and reported), and the drawn shapes.
    pub fn finish(&mut self, line_of: &mut dyn FnMut(usize) -> usize) {
        if !self.global_set.is_empty() {
            let globals = &self.global_set;
            for flow in &mut self.flows {
                if flow.nodes.iter().any(|n| globals.contains(n)) {
                    flow.nodes.retain(|n| !globals.contains(n));
                }
            }
        }
        for v in &mut self.vertices {
            if !v.connector {
                v.kind = vertex_kind(v.ty.as_deref()).into();
            }
        }
        let into = collapsed_into(&self.flows, &self.flow_at);
        let mut cycles: Vec<(String, String)> = Vec::new();
        let parent = containment(&self.flows, &into, |flow, id| {
            cycles.push((flow.to_owned(), id.to_owned()));
        });
        for (flow, id) in cycles {
            let message = format!(
                "Container \"{flow}\" cannot contain \"{id}\" because \"{id}\" already contains it. The nesting that would close the loop is dropped."
            );
            let (range, _) = self.openings.cycle(&flow, &id);
            self.warn("CONTAINMENT_VIOLATION", message.clone(), range);
            self.findings.push(Finding {
                id: "CONTAINMENT_VIOLATION".into(),
                severity: "warning".into(),
                message,
                node_id: id,
            });
        }
        for flow in &mut self.flows {
            flow.parent = parent.get(&flow.id).cloned();
            flow.collapsed_into = into.hidden_by(&flow.id);
        }
        let mut shape_warnings = Vec::new();
        for v in &mut self.vertices {
            v.parent = parent.get(&v.id).cloned();
            let c = into.hidden_by(&v.id);
            v.collapsed_into = c.clone();
            let check = drawn_shape(v.ty.as_deref());
            v.shape = check.shape.into();
            let Some(problem) = check.problem else {
                continue;
            };
            if c.is_some() || self.flow_at.contains_key(&v.id) {
                continue;
            }
            let removed = problem == "removed";
            let code = if removed {
                "SHAPE_REMOVED"
            } else {
                "SHAPE_UNSUPPORTED"
            };
            let message = if removed {
                format!(
                    "shape \"{}\" was removed in v0.8.1, using \"roundedRect\"",
                    check.name
                )
            } else {
                format!(
                    "shape \"{}\" is not supported, using \"roundedRect\"",
                    check.name
                )
            };
            let shape = self
                .mark_at
                .get(&v.id)
                .and_then(|&mi| self.marks[mi].as_ref())
                .and_then(|(_, m)| m.shape.as_ref())
                .map(|m| m.at);
            let range = shape
                .or_else(|| self.first_at.get(&v.id).copied())
                .unwrap_or((0, 0));
            shape_warnings.push((code, message, range, v.id.clone()));
        }
        for (code, message, range, id) in shape_warnings {
            self.warn(code, message.clone(), range);
            self.findings.push(Finding {
                id: code.into(),
                severity: "warning".into(),
                message,
                node_id: id,
            });
        }
        self.drop_warnings(line_of);
    }

    pub fn model(self, title: Option<String>) -> AgentflowModel {
        let mut flows = self.flows;
        let mut vertices = Vec::with_capacity(self.vertices.len());
        for v in self.vertices {
            match self.flow_at.get(&v.id) {
                Some(&fi) => {
                    flows[fi].styles = v.styles;
                    flows[fi].classes = v.classes;
                }
                None => vertices.push(v),
            }
        }
        AgentflowModel {
            direction: self.direction,
            vertices,
            edges: self.edges,
            flows,
            connectors: self.connector_ids,
            globals: self.global_nodes,
            classes: self.classes,
            tooltips: self.tooltips,
            links: self.links,
            callbacks: self.callbacks,
            acc_title: self.acc_title,
            acc_descr: self.acc_descr,
            findings: self.findings,
            title: title.filter(|t| !t.is_empty()),
            default_interpolate: self.default_interpolate,
            default_style: self.default_style,
        }
    }
}
