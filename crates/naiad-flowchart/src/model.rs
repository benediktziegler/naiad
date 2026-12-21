// Ported from @mermaid-js/diagram-flowchart 13.0.0, `src/parser/model.ts`, which
// upstream ported from Pele's `src/diagrams/flowchart/db.ts` @ 3a2f075 and checked against
// v12.2's `flowDb.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// Pele: Copyright (c) 2026 kepano. MIT License (see THIRD_PARTY_NOTICES).

//! The flowchart model, and the builder the parser drives. The builder reproduces what v12's
//! `FlowDB` did with each parsed statement. Text is kept as written: sanitising happens when the
//! SVG is written.

use naiad_core::jsnum::json_string;
use naiad_core::preprocess::js_trim;
use std::collections::HashMap;

use naiad_core::Severity;
use naiad_core::yaml::{YamlMap, YamlValue, get};
use serde::Serialize;

use crate::names::is_valid_shape;

/// How a label's text is to be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LabelType {
    /// Plain text (an unquoted label).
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
}

/// A node.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Vertex {
    /// Its id.
    pub id: String,
    /// The semantic AST id of its first mention (`data-ast`).
    pub ast: String,
    /// Its label.
    pub text: String,
    /// How the label is read.
    pub label_type: Option<LabelType>,
    /// `style` declarations.
    pub styles: Vec<String>,
    /// Class names.
    pub classes: Vec<String>,
    /// `[|field:value|…]` properties.
    pub props: Vec<(String, String)>,
    /// Its shape (`square`, `round`, a `@{ shape }` name, …).
    #[serde(rename = "type")]
    pub shape: Option<String>,
    /// `click … href` URL, as written.
    pub link: Option<String>,
    /// The link target.
    pub link_target: Option<String>,
    /// `@{ icon }`.
    pub icon: Option<String>,
    /// `@{ form }`.
    pub form: Option<String>,
    /// `@{ pos }`.
    pub pos: Option<String>,
    /// `@{ img }`.
    pub img: Option<String>,
    /// `@{ constraint }`.
    pub constraint: Option<String>,
    /// `@{ w }`.
    pub asset_width: Option<f64>,
    /// `@{ h }`.
    pub asset_height: Option<f64>,
    /// Its shape data, merged over every `@{ … }` (upstream's `metadata`).
    #[serde(serialize_with = "naiad_core::yaml::serialize_map")]
    pub metadata: Option<YamlMap>,
}

/// Upstream's `readPin` (`@mermaid-js/shared/layout/pin`): a node's shape data pins it when
/// both `x` and `y` are integers of at most 1e9 either way (D784, as D2 checks `top` and
/// `left`). Only a layout like TALA reads pins, so the built-in engines only report a value that
/// is no pin, a half pin included.
fn pin_problem(doc: &YamlMap) -> Option<&'static str> {
    let integer = |v: Option<&YamlValue>| matches!(v, Some(YamlValue::Number(n)) if n.fract() == 0.0 && n.abs() <= 1e9);
    let (x, y) = (get(doc, "x"), get(doc, "y"));
    if x.is_none() && y.is_none() || integer(x) && integer(y) {
        return None;
    }
    Some("x and y must both be integers from -1e9 to 1e9")
}

impl Vertex {
    /// How the label is read.
    pub fn label_type(&self) -> LabelType {
        self.label_type.unwrap_or(LabelType::Text)
    }
}

/// An edge.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Edge {
    /// Its id (`L_A_B_0`, or the one written as `id@`).
    pub id: String,
    /// The semantic AST id.
    pub ast: String,
    /// Whether the id was written.
    pub is_user_defined_id: bool,
    /// The node it leaves.
    pub start: String,
    /// The node it arrives at.
    pub end: String,
    /// v12's arrow type (`arrow_point`, `double_arrow_circle`, `arrow_open`, …).
    #[serde(rename = "type")]
    pub arrow: String,
    /// `normal`, `thick`, `dotted`, `invisible` or `INVALID`.
    pub stroke: String,
    /// Its label.
    pub text: String,
    /// How the label is read.
    pub label_type: LabelType,
    /// Class names.
    pub classes: Vec<String>,
    /// How many ranks it spans at least (from its dashes), at most 10.
    pub length: Option<f64>,
    /// Its curve.
    pub interpolate: Option<String>,
    /// `linkStyle` declarations.
    pub style: Option<Vec<String>>,
    /// `@{ animate }`.
    pub animate: Option<bool>,
    /// `@{ animation }`.
    pub animation: Option<String>,
    /// `@{ step }`.
    pub step: Option<f64>,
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

/// A subgraph.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Subgraph {
    /// Its id.
    pub id: String,
    /// The semantic AST id.
    pub ast: String,
    /// Its title.
    pub title: String,
    /// How the title is read.
    pub label_type: LabelType,
    /// Its members: node and subgraph ids.
    pub nodes: Vec<String>,
    /// Class names.
    pub classes: Vec<String>,
    /// Its own direction.
    pub dir: Option<String>,
    /// `@{ … }` data.
    #[serde(serialize_with = "naiad_core::yaml::serialize_map")]
    pub metadata: Option<YamlMap>,
    /// Every member it listed, when one of them an earlier subgraph kept (outside this one),
    /// for swimlane's shared-node warning.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub listed: Option<Vec<String>>,
}

/// A `click … href` link.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Link {
    /// The node id.
    pub id: String,
    /// The URL, trimmed.
    pub url: String,
    /// The target.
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
    pub args: Option<String>,
    /// Where (UTF-16 offsets).
    #[serde(skip)]
    pub range: (usize, usize),
}

/// The plain-data result of a flowchart parse.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FlowModel {
    /// `TB`, `BT`, `LR` or `RL` (or whatever was written).
    pub direction: String,
    /// Nodes, in the order they were first mentioned.
    pub vertices: Vec<Vertex>,
    /// Edges.
    pub edges: Vec<Edge>,
    /// Class definitions.
    pub classes: Vec<ClassDef>,
    /// Subgraphs, in the order they closed.
    pub subgraphs: Vec<Subgraph>,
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
    /// The front matter's `title`, drawn over the chart.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// `linkStyle default interpolate`.
    pub default_interpolate: Option<String>,
    /// `linkStyle default` declarations.
    pub default_style: Option<Vec<String>>,
    /// A `swimlane-beta` diagram.
    #[serde(skip)]
    pub swimlane: bool,
}

/// A diagnostic with a UTF-16 range, mapped to bytes when the parse ends.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Diag {
    pub severity: Severity,
    pub code: String,
    pub message: String,
    pub start: usize,
    pub end: usize,
}

/// A label as the parser read it: its text and type (`string`, `markdown` or `text`).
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
    pub text: Option<(String, &'static str)>,
    pub id: Option<String>,
}

fn unquote(text: &str) -> &str {
    if text.len() >= 2 && text.starts_with('"') && text.ends_with('"') {
        &text[1..text.len() - 1]
    } else if text == "\"" {
        // `"`.startsWith('"') && endsWith('"'): substring(1, 0) is empty.
        ""
    } else {
        text
    }
}

fn arrow_type(c: char) -> &'static str {
    match c {
        '<' => "arrow_point",
        'x' => "arrow_cross",
        _ => "arrow_circle",
    }
}

fn destruct_start_link(raw: &str) -> (String, String) {
    let mut s = js_trim(raw);
    let mut ty = "arrow_open".to_owned();
    if let Some(first) = s.chars().next()
        && matches!(first, '<' | 'x' | 'o')
    {
        ty = arrow_type(first).to_owned();
        s = &s[1..];
    }
    let mut stroke = "normal";
    if s.contains('=') {
        stroke = "thick";
    }
    if s.contains('.') {
        stroke = "dotted";
    }
    (ty, stroke.to_owned())
}

fn destruct_end_link(raw: &str) -> LinkInfo {
    let s = js_trim(raw);
    let last = s.chars().next_back();
    let mut line = match last {
        Some(c) => &s[..s.len() - c.len_utf8()],
        None => "",
    };
    let mut ty = "arrow_open".to_owned();
    let twin = match last {
        Some('x') => Some('x'),
        Some('>') => Some('<'),
        Some('o') => Some('o'),
        _ => None,
    };
    if let Some(twin) = twin {
        ty = arrow_type(twin).to_owned();
        if s.starts_with(twin) {
            ty = format!("double_{ty}");
            line = line.get(1..).unwrap_or("");
        }
    }
    let mut stroke = "normal";
    let mut length = line.encode_utf16().count() as f64 - 1.0;
    if line.starts_with('=') {
        stroke = "thick";
    }
    if line.starts_with('~') {
        stroke = "invisible";
    }
    let dots = line.matches('.').count();
    if dots > 0 {
        stroke = "dotted";
        length = dots as f64;
    }
    LinkInfo {
        arrow: ty,
        stroke: stroke.to_owned(),
        length: Some(length),
        ..LinkInfo::default()
    }
}

/// v12 `FlowDB.destructLink`.
pub(crate) fn destruct_link(end: &str, start: Option<&str>) -> LinkInfo {
    let info = destruct_end_link(end);
    let Some(start) = start.filter(|s| !s.is_empty()) else {
        return info;
    };
    let (mut ty, stroke) = destruct_start_link(start);
    let invalid = || LinkInfo {
        arrow: "INVALID".into(),
        stroke: "INVALID".into(),
        ..LinkInfo::default()
    };
    if stroke != info.stroke {
        return invalid();
    }
    if ty == "arrow_open" {
        ty = info.arrow.clone();
    } else {
        if ty != info.arrow {
            return invalid();
        }
        ty = format!("double_{ty}");
    }
    if ty == "double_arrow" {
        ty = "double_arrow_point".into();
    }
    LinkInfo {
        arrow: ty,
        stroke,
        length: info.length,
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

const INTERNAL_METADATA_KEYS: [&str; 3] = ["laneRole", "laneIndex", "drawnExtent"];

/// What a vertex mention adds to it.
#[derive(Debug, Default)]
pub(crate) struct Parts {
    pub label: Option<LabelRun>,
    pub shape: Option<String>,
    pub styles: Option<Vec<String>>,
    pub props: Option<(String, String)>,
    pub data: Option<YamlMap>,
}

/// An entry of a subgraph's member list, as v12's grammar collected it.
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

/// Collects one parse's model, in v12 FlowDB order.
pub(crate) struct FlowBuilder {
    options: BuilderOptions,
    pub direction: String,
    pub vertices: Vec<Vertex>,
    vertex_at: HashMap<String, usize>,
    pub edges: Vec<Edge>,
    classes: Vec<ClassDef>,
    class_at: HashMap<String, usize>,
    pub subgraphs: Vec<Subgraph>,
    subgraph_at: HashMap<String, usize>,
    tooltips: Vec<(String, String)>,
    tooltip_at: HashMap<String, usize>,
    links: Vec<Link>,
    pub callbacks: Vec<Callback>,
    default_interpolate: Option<String>,
    default_style: Option<Vec<String>>,
    acc_title: String,
    acc_descr: String,
    edge_at: HashMap<String, usize>,
    pair_count: HashMap<(String, String), usize>,
    /// Each member's subgraph: the first that lists it.
    members: HashMap<String, String>,
    sub_count: usize,
    nodes_hit: bool,
    edges_hit: bool,
    unknown_styles: Vec<(String, (usize, usize))>,
    pub diags: Vec<Diag>,
}

impl FlowBuilder {
    pub fn new(options: BuilderOptions) -> Self {
        Self {
            options,
            direction: "TB".into(),
            vertices: Vec::new(),
            vertex_at: HashMap::new(),
            edges: Vec::new(),
            classes: Vec::new(),
            class_at: HashMap::new(),
            subgraphs: Vec::new(),
            subgraph_at: HashMap::new(),
            tooltips: Vec::new(),
            tooltip_at: HashMap::new(),
            links: Vec::new(),
            callbacks: Vec::new(),
            default_interpolate: None,
            default_style: None,
            acc_title: String::new(),
            acc_descr: String::new(),
            edge_at: HashMap::new(),
            pair_count: HashMap::new(),
            members: Default::default(),
            sub_count: 0,
            nodes_hit: false,
            edges_hit: false,
            unknown_styles: Vec::new(),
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

    /// Sets the AST id of the vertex `id`, if there is one.
    pub fn set_vertex_ast(&mut self, id: &str, ast: String) {
        if let Some(&i) = self.vertex_at.get(id) {
            self.vertices[i].ast = ast;
        }
    }

    /// Whether there is a vertex `id`.
    pub fn has_vertex(&self, id: &str) -> bool {
        self.vertex_at.contains_key(id)
    }

    pub fn vertex_ast(&self, id: &str) -> Option<&str> {
        self.vertex_at
            .get(id)
            .map(|&i| self.vertices[i].ast.as_str())
    }

    /// v12 `addVertex`: create the vertex `id` if it is new, then apply `parts` to it.
    pub fn add_vertex(&mut self, id: &str, ast: String, at: (usize, usize), parts: Parts) {
        if js_trim(id).is_empty() {
            return;
        }
        let doc = parts.data.map(|mut d| {
            d.retain(|(k, _)| !INTERNAL_METADATA_KEYS.contains(&k.as_str()));
            d
        });
        if let Some(&si) = self.subgraph_at.get(id)
            && let Some(doc) = &doc
        {
            if !doc.is_empty() {
                let meta = self.subgraphs[si].metadata.get_or_insert_with(Vec::new);
                for (k, v) in doc {
                    match meta.iter_mut().find(|(mk, _)| mk == k) {
                        Some(slot) => slot.1 = v.clone(),
                        None => meta.push((k.clone(), v.clone())),
                    }
                }
            }
            return;
        }
        if let Some(&ei) = self.edge_at.get(id) {
            if let Some(doc) = &doc {
                self.edge_data(ei, doc, at);
                if let Some(YamlValue::Number(step)) = get(doc, "step")
                    && step.fract() == 0.0
                    && *step > 0.0
                    && step.abs() <= 9_007_199_254_740_991.0
                {
                    self.edges[ei].step = Some(*step);
                }
            }
            return;
        }
        let vi = match self.vertex_at.get(id) {
            Some(&i) => i,
            None => {
                if parts.label.is_none() && parts.shape.is_none() && parts.styles.is_some() {
                    self.unknown_styles.push((id.to_owned(), at));
                }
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
                    ast,
                    text: id.to_owned(),
                    label_type: Some(LabelType::Text),
                    ..Vertex::default()
                });
                self.vertex_at
                    .insert(id.to_owned(), self.vertices.len() - 1);
                self.vertices.len() - 1
            }
        };
        let mut errors = Vec::new();
        let pin_problem = doc.as_ref().and_then(pin_problem);
        {
            let vertex = &mut self.vertices[vi];
            if let Some(label) = &parts.label {
                vertex.label_type = Some(LabelType::of(Some(label.kind)));
                vertex.text = unquote(js_trim(&label.text)).to_owned();
            }
            if let Some(shape) = parts.shape {
                vertex.shape = Some(shape);
            }
            if let Some(styles) = parts.styles {
                vertex.styles.extend(styles);
            }
            if let Some((k, v)) = parts.props {
                match vertex.props.iter_mut().find(|(pk, _)| *pk == k) {
                    Some(slot) => slot.1 = v,
                    None => vertex.props.push((k, v)),
                }
            }
            let Some(doc) = doc else { return };
            let meta = vertex.metadata.get_or_insert_with(Vec::new);
            for (k, v) in &doc {
                match meta.iter_mut().find(|(mk, _)| mk == k) {
                    Some(slot) => slot.1 = v.clone(),
                    None => meta.push((k.clone(), v.clone())),
                }
            }
            if let Some(shape) = get(&doc, "shape").filter(|s| s.truthy()) {
                match shape {
                    YamlValue::String(s) if *s != s.to_lowercase() || s.contains('_') => errors
                        .push(format!(
                            "No such shape: {s}. Shape names should be lowercase."
                        )),
                    YamlValue::String(s) if !is_valid_shape(s) => {
                        errors.push(format!("No such shape: {s}."));
                    }
                    YamlValue::String(s) => vertex.shape = Some(s.clone()),
                    other => errors.push(format!("No such shape: {}.", other.to_js_string())),
                }
            }
            let doc_label = match get(&doc, "label") {
                Some(YamlValue::String(s)) => Some(s.as_str()),
                _ => None,
            };
            let blank_label = doc_label.is_none_or(|l| js_trim(l).is_empty());
            // A label is text unless it is a markdown string or has a `labelType` (#1368,
            // #1432): `shapeDataLabel`.
            if let Some(label) = get(&doc, "label").filter(|v| v.truthy()) {
                let text = label.to_js_string();
                let (text, kind) = match get(&doc, "labelType") {
                    None => match js_trim(&text)
                        .strip_prefix('`')
                        .and_then(|t| t.strip_suffix('`'))
                        .filter(|t| !t.contains('`'))
                    {
                        Some(md) => (md.to_owned(), LabelType::Markdown),
                        None => (text, LabelType::Text),
                    },
                    Some(YamlValue::String(s)) => (text, LabelType::of(Some(s))),
                    Some(_) => (text, LabelType::Markdown),
                };
                vertex.text = text;
                vertex.label_type = Some(kind);
            }
            if let Some(icon) = get(&doc, "icon").filter(|v| v.truthy()) {
                vertex.icon = Some(icon.to_js_string());
                if blank_label && vertex.text == id {
                    vertex.text = String::new();
                }
            }
            if let Some(form) = get(&doc, "form").filter(|v| v.truthy()) {
                vertex.form = Some(form.to_js_string());
            }
            if let Some(pos) = get(&doc, "pos").filter(|v| v.truthy()) {
                vertex.pos = Some(pos.to_js_string());
            }
            if let Some(img) = get(&doc, "img").filter(|v| v.truthy()) {
                vertex.img = Some(img.to_js_string());
                if blank_label && vertex.text == id {
                    vertex.text = String::new();
                }
            }
            if let Some(c) = get(&doc, "constraint").filter(|v| v.truthy()) {
                vertex.constraint = Some(c.to_js_string());
            }
            if let Some(w) = get(&doc, "w").filter(|v| v.truthy()) {
                let n = w.to_number();
                if n.is_finite() {
                    vertex.asset_width = Some(n);
                }
            }
            if let Some(h) = get(&doc, "h").filter(|v| v.truthy()) {
                let n = h.to_number();
                if n.is_finite() {
                    vertex.asset_height = Some(n);
                }
            }
        }
        for message in errors {
            self.error("UNKNOWN_SHAPE", message, at);
        }
        if let Some(problem) = pin_problem {
            let id = self.vertices[vi].id.clone();
            self.warn(
                "PIN_INVALID",
                format!("Node \"{id}\": {problem}; this block does not pin it."),
                at,
            );
        }
    }

    fn edge_data(&mut self, ei: usize, doc: &YamlMap, at: (usize, usize)) {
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
            interpolate: self.default_interpolate.clone(),
            style: None,
            animate: None,
            animation: None,
            step: None,
        };
        if let Some((text, kind)) = &info.text {
            edge.text = unquote(js_trim(text)).to_owned();
            edge.label_type = LabelType::of(Some(kind));
        }
        let key = (start.to_owned(), end.to_owned());
        let count = self.pair_count.get(&key).copied().unwrap_or(0);
        match id {
            Some(id) if !self.edge_at.contains_key(id) => {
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
        self.edge_at.entry(eid).or_insert(self.edges.len() - 1);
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
        let id = info.id.as_ref().map(|i| i.replacen('@', "", 1));
        let last_start = starts.last();
        let first_end = ends.first();
        for start in starts {
            for end in ends {
                let own = if Some(start) == last_start && Some(end) == first_end {
                    id.as_deref()
                } else {
                    None
                };
                let ast = ast_for(start, end);
                self.add_single_link(start, end, info, own, ast);
            }
        }
    }

    fn edge_index(&mut self, pos: &str, at: (usize, usize)) -> Option<usize> {
        let canonical = pos == "0"
            || (pos
                .as_bytes()
                .first()
                .is_some_and(|c| (b'1'..=b'9').contains(c))
                && pos.bytes().all(|c| c.is_ascii_digit()));
        let index = if canonical {
            pos.parse::<usize>().ok().filter(|&i| i < self.edges.len())
        } else {
            None
        };
        if index.is_none() {
            let n = self.edges.len();
            let message = if n == 0 {
                format!("linkStyle {pos} refers to a link, but there are no links above it.")
            } else {
                let there = if n == 1 {
                    "is 1 link above it, number 0".to_owned()
                } else {
                    format!("are {n} links above it, numbered from 0 to {}", n - 1)
                };
                format!("linkStyle {pos} refers to a link that does not exist: there {there}.")
            };
            self.error("LINK_STYLE_INDEX", message, at);
        }
        index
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
                let Some(i) = self.edge_index(pos, at) else {
                    return false;
                };
                self.edges[i].interpolate = Some(interpolate.to_owned());
            }
        }
        true
    }

    /// v12 `updateLink`; false (after reporting) for a missing edge.
    pub fn update_link(
        &mut self,
        positions: &[String],
        style: &mut Vec<String>,
        at: (usize, usize),
    ) -> bool {
        for pos in positions {
            if pos == "default" {
                self.default_style = Some(style.clone());
                continue;
            }
            let Some(i) = self.edge_index(pos, at) else {
                return false;
            };
            // v12 shares one array between the edges: `fill:none` lands in it once, and every
            // edge styled from it sees the push.
            if !style.is_empty() && !style.iter().any(|s| s.starts_with("fill")) {
                style.push("fill:none".into());
            }
            self.edges[i].style = Some(style.clone());
        }
        true
    }

    pub fn add_class(&mut self, ids: &str, styles: &[String]) {
        let joined = styles.join(",");
        let style: Vec<String> = joined
            .replace("\\,", "§§§")
            .replace(',', ";")
            .replace("§§§", ",")
            .split(';')
            .map(str::to_owned)
            .collect();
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
                def.styles.push(s.clone());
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

    pub fn set_class(&mut self, ids: &str, class_name: &str) {
        for id in ids.split(',') {
            if let Some(&i) = self.vertex_at.get(id) {
                self.vertices[i].classes.push(class_name.to_owned());
            }
            if let Some(&i) = self.edge_at.get(id) {
                self.edges[i].classes.push(class_name.to_owned());
            }
            if let Some(&i) = self.subgraph_at.get(id) {
                self.subgraphs[i].classes.push(class_name.to_owned());
            }
        }
    }

    pub fn set_tooltip(&mut self, ids: &str, tooltip: &str) {
        for id in ids.split(',') {
            match self.tooltip_at.get(id) {
                Some(&k) => self.tooltips[k].1 = tooltip.to_owned(),
                None => {
                    self.tooltip_at.insert(id.to_owned(), self.tooltips.len());
                    self.tooltips.push((id.to_owned(), tooltip.to_owned()));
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
        // `/\n\s+/g` → `\n`.
        let mut out = String::with_capacity(text.len());
        let mut it = text.chars().peekable();
        while let Some(c) = it.next() {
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
            out.push(c);
        }
        self.acc_descr = out;
    }

    /// v12 `addSubGraph`; returns the subgraph id. `same` when the id and the title are one
    /// text (no `[title]` written).
    pub fn add_subgraph(
        &mut self,
        id_text: Option<&LabelRun>,
        title_text: Option<&LabelRun>,
        same: bool,
        list: &[Item],
        ast_for: impl FnOnce(&str) -> String,
    ) -> String {
        let mut id = id_text.map(|t| js_trim(&t.text).to_owned());
        if same && title_text.is_some_and(|t| t.text.chars().any(naiad_core::preprocess::is_space))
        {
            id = None;
        }
        let mut seen = std::collections::HashSet::new();
        let mut node_list = Vec::new();
        let mut dir = None;
        let mut add = |item: &str| {
            if !js_trim(item).is_empty() && seen.insert(item.to_owned()) {
                node_list.push(item.to_owned());
            }
        };
        for entry in list {
            match entry {
                Item::Str(s) => add(s),
                Item::Names(names) => names.iter().for_each(|n| add(n)),
                Item::Dir(d) => dir = Some(d.clone()),
            }
        }
        if dir.is_none() && self.options.inherit_dir {
            dir = Some(self.direction.clone());
        }
        let id = id.unwrap_or_else(|| format!("subGraph{}", self.sub_count));
        self.sub_count += 1;
        let nodes: Vec<String> = node_list
            .iter()
            .filter(|n| !self.members.contains_key(*n) && **n != id)
            .cloned()
            .collect();
        for n in &nodes {
            self.members.insert(n.clone(), id.clone());
        }
        // A member another, earlier subgraph kept, for swimlane's shared-node warning (D536):
        // not this one, nor one nested in it (its keeper's chain reaches this subgraph or its
        // list).
        fn inside<'m>(
            members: &'m HashMap<String, String>,
            id: &str,
            seen: &std::collections::HashSet<String>,
            mut k: Option<&'m String>,
        ) -> bool {
            let mut walked = std::collections::HashSet::new();
            while let Some(c) = k {
                if walked.contains(c) {
                    break;
                }
                if c == id || seen.contains(c) {
                    return true;
                }
                walked.insert(c);
                k = members.get(c);
            }
            false
        }
        let members = &self.members;
        let shared = node_list
            .iter()
            .any(|n| *n != id && !inside(members, &id, &seen, members.get(n)));
        let mut subgraph = Subgraph {
            ast: ast_for(&id),
            id: id.clone(),
            title: js_trim(title_text.map_or("", |t| t.text.as_str())).to_owned(),
            label_type: LabelType::of(title_text.map(|t| t.kind)),
            nodes,
            classes: Vec::new(),
            dir,
            metadata: None,
            listed: None,
        };
        let at = self.subgraph_at.get(&id).copied();
        if shared {
            let target = match at {
                Some(i) => &mut self.subgraphs[i],
                None => &mut subgraph,
            };
            target
                .listed
                .get_or_insert_with(Vec::new)
                .extend(node_list.iter().cloned());
        }
        match at {
            Some(i) => self.subgraphs[i].nodes.extend(subgraph.nodes),
            None => {
                self.subgraphs.push(subgraph);
                self.subgraph_at
                    .insert(id.clone(), self.subgraphs.len() - 1);
            }
        }
        id
    }

    /// Reports what needs the whole document: `STYLE_UNKNOWN_NODE` for ids that are not
    /// subgraphs.
    pub fn finish(&mut self) {
        let unknown = std::mem::take(&mut self.unknown_styles);
        for (id, at) in unknown {
            if self.subgraph_at.contains_key(&id) {
                continue;
            }
            self.warn(
                "STYLE_UNKNOWN_NODE",
                format!("Style applied to unknown node \"{id}\". This may indicate a typo. The node will be created automatically."),
                at,
            );
        }
    }

    pub fn model(self) -> FlowModel {
        FlowModel {
            direction: self.direction,
            vertices: self.vertices,
            edges: self.edges,
            classes: self.classes,
            subgraphs: self.subgraphs,
            tooltips: self.tooltips,
            links: self.links,
            callbacks: self.callbacks,
            acc_title: self.acc_title,
            acc_descr: self.acc_descr,
            title: None,
            default_interpolate: self.default_interpolate,
            default_style: self.default_style,
            swimlane: false,
        }
    }
}
