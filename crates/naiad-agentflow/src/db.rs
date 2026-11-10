// Ported from mermaid 12.3.0, `src/diagrams/agentflow/agentflowDb.ts`,
// `src/diagrams/agentflow/shapes.ts`, `src/diagrams/agentflow/colorSlots.ts` and
// `src/diagrams/agentflow/diagnostics.ts`, with `getEdgeId` from `src/utils.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! v12's agentflow DB, a fork of the flowchart DB: what the grammar's actions record, and
//! `getData`, what the renderer is handed. Where v12 throws, the DB returns an error.

use std::collections::{HashMap, HashSet};

use naiad_core::preprocess::js_trim;
use naiad_core::yaml::{YamlMap, YamlValue, get, parse_yaml};

use crate::config::AgentflowConfig;
use crate::model::{
    AgentflowData, AgentflowDiagnostic, AgentflowModel, Connector, EdgeData, LabelType, NodeData,
    Other,
};
use crate::url::format_url;

/// The most edges v12 accepts (its `maxEdges`, a secure config option).
pub const EDGE_LIMIT: usize = 500;

/// The most vertices naiad reads (v12 has no limit).
pub const NODE_LIMIT: usize = 10_000;

/// The most flows naiad reads (v12 has no limit).
pub const SUBGRAPH_LIMIT: usize = 2_000;

/// The shapes `@{ shape: … }` accepts (v12's shape registry, with its aliases, and
/// `constructor`, which `shape in shapes` finds on every object).
const SHAPES: &[&str] = &[
    "state",
    "choice",
    "note",
    "composite",
    "rectWithTitle",
    "labelRect",
    "block_arrow",
    "collapsedGroup",
    "iconSquare",
    "iconCircle",
    "icon",
    "iconRounded",
    "imageSquare",
    "anchor",
    "kanbanItem",
    "mindmapCircle",
    "defaultMindmapNode",
    "classBox",
    "erBox",
    "requirementBox",
    "usecaseActor",
    "usecaseActorHollow",
    "usecaseActorAwesome",
    "usecaseActorIcon",
    "usecaseBusiness",
    "usecaseEllipse",
    "usecaseJsonTable",
    "bpmn-start",
    "bpmn-intermediate",
    "bpmn-boundary",
    "bpmn-end",
    "bpmn-gateway",
    "bpmn-activity",
    "bpmn-data",
    "bpmn-data-store",
    "bpmn-annotation",
    "rect",
    "proc",
    "process",
    "rectangle",
    "squareRect",
    "rounded",
    "event",
    "roundedRect",
    "stadium",
    "terminal",
    "pill",
    "fr-rect",
    "subprocess",
    "subproc",
    "framed-rectangle",
    "subroutine",
    "cyl",
    "db",
    "database",
    "cylinder",
    "datastore",
    "data-store",
    "folder",
    "directory",
    "bucket",
    "console",
    "browser",
    "person",
    "circle",
    "circ",
    "bang",
    "cloud",
    "diam",
    "decision",
    "diamond",
    "question",
    "hex",
    "hexagon",
    "prepare",
    "lean-r",
    "lean-right",
    "in-out",
    "lean_right",
    "lean-l",
    "lean-left",
    "out-in",
    "lean_left",
    "trap-b",
    "priority",
    "trapezoid-bottom",
    "trapezoid",
    "trap-t",
    "manual",
    "trapezoid-top",
    "inv-trapezoid",
    "inv_trapezoid",
    "dbl-circ",
    "double-circle",
    "doublecircle",
    "text",
    "notch-rect",
    "card",
    "notched-rectangle",
    "lin-rect",
    "lined-rectangle",
    "lined-process",
    "lin-proc",
    "shaded-process",
    "sm-circ",
    "start",
    "small-circle",
    "stateStart",
    "fr-circ",
    "stop",
    "framed-circle",
    "stateEnd",
    "fork",
    "join",
    "forkJoin",
    "hourglass",
    "collate",
    "brace",
    "comment",
    "brace-l",
    "brace-r",
    "braces",
    "bolt",
    "com-link",
    "lightning-bolt",
    "doc",
    "document",
    "delay",
    "half-rounded-rectangle",
    "h-cyl",
    "das",
    "horizontal-cylinder",
    "lin-cyl",
    "disk",
    "lined-cylinder",
    "curv-trap",
    "curved-trapezoid",
    "display",
    "div-rect",
    "div-proc",
    "divided-rectangle",
    "divided-process",
    "tri",
    "extract",
    "triangle",
    "win-pane",
    "internal-storage",
    "window-pane",
    "f-circ",
    "junction",
    "filled-circle",
    "notch-pent",
    "loop-limit",
    "notched-pentagon",
    "flip-tri",
    "manual-file",
    "flipped-triangle",
    "sl-rect",
    "manual-input",
    "sloped-rectangle",
    "docs",
    "documents",
    "st-doc",
    "stacked-document",
    "st-rect",
    "procs",
    "processes",
    "stacked-rectangle",
    "bow-rect",
    "stored-data",
    "bow-tie-rectangle",
    "cross-circ",
    "summary",
    "crossed-circle",
    "tag-doc",
    "tagged-document",
    "tag-rect",
    "tagged-rectangle",
    "tag-proc",
    "tagged-process",
    "flag",
    "paper-tape",
    "odd",
    "rect_left_inv_arrow",
    "lin-doc",
    "lined-document",
    "constructor",
];
/// `SHAPE_ALIASES`: the agentflow names of flowchart shapes.
fn resolve_shape_alias(shape: &str) -> &str {
    match shape {
        "task" => "roundedRect",
        "tool" => "subroutine",
        "input" | "lean_right" => "lean-right",
        "decision" => "diamond",
        "refdoc" => "lin-doc",
        "action" => "hexagon",
        "round" => "rect",
        s => s,
    }
}

/// `REMOVED_SHAPES`: shapes agentflow no longer draws (an error, drawn as the default).
const REMOVED_SHAPES: &[&str] = &[
    "doc",
    "stadium",
    "terminal",
    "circle",
    "trapezoid",
    "inv_trapezoid",
    "inv-trapezoid",
    "doublecircle",
    "double-circle",
    "typeDeclaration",
    "procs",
    "lean_left",
    "lean-left",
    "in-out",
    "cylinder",
    "ellipse",
    "odd",
    "tag-rect",
    "tagged-rectangle",
    "delay",
    "half-rounded-rectangle",
    "lin-rect",
    "lined-rectangle",
    "win-pane",
    "window-pane",
    "curv-trap",
    "curved-trapezoid",
];

/// `ALLOWED_SHAPES`: the shapes agentflow draws.
const ALLOWED_SHAPES: &[&str] = &[
    "roundedRect",
    "subroutine",
    "subprocess",
    "subproc",
    "framed-rectangle",
    "lean-right",
    "diamond",
    "lin-doc",
    "lined-document",
    "hexagon",
    "hex",
    "connector",
    "collapsedGroup",
];

/// `DEFAULT_SHAPE`.
const DEFAULT_SHAPE: &str = "roundedRect";

/// `SUBROUTINE_ALIASES`: the shapes of a tool.
const SUBROUTINE_ALIASES: &[&str] = &[
    "subroutine",
    "subprocess",
    "subproc",
    "framed-rectangle",
    "tool",
];

/// `KIND_SLOT`: the vertex kinds, in their palette order.
const KINDS: &[&str] = &[
    "tool",
    "task",
    "decision",
    "input",
    "refdoc",
    "connector",
    "action",
];

/// The length of the palette (`themeVariables.borderColorArray`) of the theme v12 draws
/// agentflow diagrams in (`redux-color`).
const PALETTE_LENGTH: usize = 12;

/// `containerSlot`: a flow's palette slot, after the kinds' slots.
fn container_slot(n: usize) -> usize {
    let count = PALETTE_LENGTH.saturating_sub(KINDS.len()).max(1);
    (KINDS.len() + n % count) % PALETTE_LENGTH
}

/// The keys of the `@{ … }` data that do not carry meaning (`SEMANTIC_METADATA_SKIP_KEYS`,
/// kept for the semantic model, which naiad does not build).
#[allow(dead_code)]
const SEMANTIC_METADATA_SKIP_KEYS: &[&str] = &[
    "shape",
    "view",
    "icon",
    "img",
    "form",
    "pos",
    "w",
    "h",
    "class",
    "style",
    "labelType",
];

/// A label's text and how it is read (the grammar's `{text, type}`).
#[derive(Debug, Clone, PartialEq)]
pub struct TextObj {
    /// The text.
    pub text: String,
    /// `text`, `string` or `markdown`.
    pub kind: LabelType,
}

/// A link as the grammar reads it (`destructLink`'s result, with its text and id).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LinkData {
    /// The arrow type.
    pub kind: String,
    /// The stroke.
    pub stroke: String,
    /// The length.
    pub length: Option<f64>,
    /// The label.
    pub text: Option<TextObj>,
    /// The id written before it (`id@`).
    pub id: Option<String>,
}

/// A member of a flow's statement list: a node id (or any other string a statement leaves
/// there) or a `direction` statement.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    /// A string.
    Str(String),
    /// `direction <dir>`.
    Dir(String),
}

#[derive(Debug, Clone, Default)]
struct Vertex {
    id: String,
    label_type: LabelType,
    dom_id: String,
    styles: Vec<String>,
    classes: Vec<String>,
    text: Option<String>,
    kind: Option<String>,
    link: Option<String>,
    link_target: Option<String>,
    /// Whether `addVertex` set its (always empty) `props`.
    props: bool,
    metadata: Option<YamlMap>,
}

#[derive(Debug, Clone, Default)]
struct Edge {
    start: String,
    end: String,
    kind: Option<String>,
    text: String,
    label_type: LabelType,
    classes: Vec<String>,
    is_user_defined_id: bool,
    interpolate: Option<YamlValue>,
    stroke: Option<String>,
    length: Option<f64>,
    id: String,
    style: Option<Vec<String>>,
    animate: Option<YamlValue>,
    animation: Option<YamlValue>,
    metadata: Option<YamlMap>,
}

#[derive(Debug, Clone)]
struct SubGraph {
    id: String,
    nodes: Vec<String>,
    title: String,
    classes: Vec<String>,
    dir: Option<String>,
    label_type: LabelType,
    metadata: Option<YamlMap>,
}

#[derive(Debug, Clone, Default)]
struct ClassDef {
    styles: Vec<String>,
    text_styles: Vec<String>,
}

/// An error v12 throws, with what it says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbError {
    /// The diagnostic code.
    pub code: &'static str,
    /// The message.
    pub message: String,
}

fn err(code: &'static str, message: impl Into<String>) -> DbError {
    DbError {
        code,
        message: message.into(),
    }
}

/// `common.sanitizeText(text, config)` under the default config (`strict`, HTML labels).
pub fn sanitize(text: &str) -> String {
    naiad_marked::html::purify(text)
}

/// `stripLineTrailingCommas`: a comma ending a line of a block mapping (outside quotes, flow
/// collections, block scalars and comments) dropped, which v12 retries a multi-line
/// `@{ … }` with when it does not read.
fn strip_line_trailing_commas(body: &str) -> String {
    let (mut in_single, mut in_double) = (false, false);
    let mut flow_depth = 0usize;
    let mut block_indent: Option<usize> = None;
    let indent_of =
        |line: &str| line.encode_utf16().count() - js_trim_start(line).encode_utf16().count();
    let mut out: Vec<String> = Vec::new();
    for line in body.split('\n') {
        if let Some(b) = block_indent {
            if js_trim(line).is_empty() || indent_of(line) > b {
                out.push(line.to_owned());
                continue;
            }
            block_indent = None;
        }
        let mut comment = None;
        let mut chars = line.char_indices().peekable();
        let mut prev: Option<char> = None;
        while let Some((i, ch)) = chars.next() {
            if in_double {
                if ch == '\\' {
                    prev = chars.next().map(|(_, c)| c);
                    continue;
                } else if ch == '"' {
                    in_double = false;
                }
            } else if in_single {
                if ch == '\'' {
                    in_single = false;
                }
            } else if ch == '"' {
                in_double = true;
            } else if ch == '\'' {
                in_single = true;
            } else if ch == '#' && (i == 0 || matches!(prev, Some(' ' | '\t'))) {
                comment = Some(i);
                break;
            } else if ch == '[' || ch == '{' {
                flow_depth += 1;
            } else if ch == ']' || ch == '}' {
                flow_depth = flow_depth.saturating_sub(1);
            }
            prev = Some(ch);
        }
        if in_single || in_double || flow_depth > 0 {
            out.push(line.to_owned());
            continue;
        }
        let (code, rest) = line.split_at(comment.unwrap_or(line.len()));
        if block_scalar_header(code) {
            block_indent = Some(indent_of(line));
            out.push(line.to_owned());
            continue;
        }
        // `code.replace(/,([\t ]*)$/, "$1")`
        let kept = code.trim_end_matches([' ', '\t']);
        let line = match kept.strip_suffix(',') {
            Some(head) => format!("{head}{}{rest}", &code[kept.len()..]),
            None => line.to_owned(),
        };
        out.push(line);
    }
    out.join("\n")
}

/// `String.prototype.trimStart`.
fn js_trim_start(s: &str) -> &str {
    s.trim_start_matches(naiad_core::preprocess::is_space)
}

/// `/:\s*[>|][\d+-]*\s*$/`.
fn block_scalar_header(code: &str) -> bool {
    let t = code.trim_end_matches(naiad_core::preprocess::is_space);
    let t = t.trim_end_matches(|c: char| c.is_ascii_digit() || c == '+' || c == '-');
    let Some(t) = t.strip_suffix(['>', '|']) else {
        return false;
    };
    t.trim_end_matches(naiad_core::preprocess::is_space)
        .ends_with(':')
}

/// Reads `@{ … }` data as `load(text, { schema: JSON_SCHEMA }) ?? {}` does.
fn read_yaml(text: &str) -> Result<YamlValue, DbError> {
    let read = parse_yaml(text);
    if let Some(d) = read
        .diagnostics
        .iter()
        .find(|d| d.severity == naiad_core::Severity::Error)
    {
        return Err(err("SHAPE_DATA", d.message.clone()));
    }
    Ok(match read.value {
        YamlValue::Null => YamlValue::Map(Vec::new()),
        v => v,
    })
}

/// `{ ...into, ...value }`.
fn spread(into: &mut Option<YamlMap>, value: &YamlValue) {
    let meta = into.get_or_insert_with(Vec::new);
    for (k, v) in object_keys(value) {
        match meta.iter_mut().find(|(m, _)| *m == k) {
            Some(slot) => slot.1 = v,
            None => meta.push((k, v)),
        }
    }
}

/// `JSON.stringify(value)`, near enough for a message.
fn json(v: &YamlValue) -> String {
    serde_json::to_string(v).unwrap_or_default()
}

/// v12's agentflow DB.
pub struct Db<'c> {
    config: &'c AgentflowConfig,
    vertex_counter: usize,
    vertices: Vec<Vertex>,
    vertex_index: HashMap<String, usize>,
    edges: Vec<Edge>,
    default_interpolate: Option<YamlValue>,
    default_style: Option<Vec<String>>,
    classes: Vec<(String, ClassDef)>,
    sub_graphs: Vec<SubGraph>,
    /// The flow each id names (an index into `sub_graphs`).
    sub_graph_lookup: HashMap<String, usize>,
    global_nodes: HashSet<String>,
    /// The connectors' ids, in declaration order.
    connectors: Vec<String>,
    tooltips: HashMap<String, String>,
    sub_count: usize,
    direction: Option<String>,
    diagnostics: Vec<(AgentflowDiagnostic, Option<String>)>,
    /// The accessible title.
    pub acc_title: String,
    /// The accessible description.
    pub acc_descr: String,
}

impl<'c> Db<'c> {
    /// An empty DB.
    pub fn new(config: &'c AgentflowConfig) -> Self {
        Self {
            config,
            vertex_counter: 0,
            vertices: Vec::new(),
            vertex_index: HashMap::new(),
            edges: Vec::new(),
            default_interpolate: None,
            default_style: None,
            classes: Vec::new(),
            sub_graphs: Vec::new(),
            sub_graph_lookup: HashMap::new(),
            global_nodes: HashSet::new(),
            connectors: Vec::new(),
            tooltips: HashMap::new(),
            sub_count: 0,
            direction: None,
            diagnostics: Vec::new(),
            acc_title: String::new(),
            acc_descr: String::new(),
        }
    }

    fn class_mut(&mut self, id: &str) -> &mut ClassDef {
        let i = match self.classes.iter().position(|(k, _)| k == id) {
            Some(i) => i,
            None => {
                self.classes.push((id.to_owned(), ClassDef::default()));
                self.classes.len() - 1
            }
        };
        &mut self.classes[i].1
    }

    fn edge_index(&self, id: &str) -> Option<usize> {
        self.edges.iter().position(|e| e.id == id)
    }

    /// The `@{ … }` data of a vertex statement, read as v12 reads it, with its shape alias
    /// resolved.
    fn read_metadata(m: &str) -> Result<(YamlValue, Option<String>), DbError> {
        let multiline = m.contains('\n');
        let yaml = if multiline {
            format!("{m}\n")
        } else {
            format!("{{\n{m}\n}}")
        };
        let mut doc = match read_yaml(&yaml) {
            Ok(v) => v,
            Err(e) => {
                let stripped = if multiline {
                    strip_line_trailing_commas(m)
                } else {
                    m.to_owned()
                };
                if stripped == m {
                    return Err(e);
                }
                read_yaml(&format!("{stripped}\n")).map_err(|_| e)?
            }
        };
        let mut authored = None;
        if let YamlValue::Map(map) = &mut doc
            && let Some((_, YamlValue::String(s))) = map.iter_mut().find(|(k, _)| k == "shape")
        {
            let resolved = resolve_shape_alias(s).to_owned();
            authored = Some(std::mem::replace(s, resolved));
        }
        Ok((doc, authored))
    }

    /// `addVertex`.
    ///
    /// # Errors
    ///
    /// Shape data that does not read, or names no shape, as v12 throws; too many vertices.
    #[allow(clippy::too_many_lines)]
    pub fn add_vertex(
        &mut self,
        id: &str,
        text: Option<&TextObj>,
        kind: Option<&str>,
        style: Option<&[String]>,
        metadata: Option<&str>,
    ) -> Result<(), DbError> {
        if js_trim(id).is_empty() {
            return Ok(());
        }
        // The data, and its shape as written, before its alias is resolved.
        let (doc, authored) = match metadata {
            Some(m) => {
                let (d, a) = Self::read_metadata(m)?;
                (Some(d), a)
            }
            None => (None, None),
        };
        let truthy_doc = doc.as_ref().filter(|d| d.truthy());
        if let Some(&sg) = self.sub_graph_lookup.get(id)
            && let Some(d) = truthy_doc
        {
            spread(&mut self.sub_graphs[sg].metadata, d);
            return Ok(());
        }
        if let Some(d) = truthy_doc
            && self.connectors.iter().any(|c| c == id)
            && let Some(&v) = self.vertex_index.get(id)
        {
            spread(&mut self.vertices[v].metadata, d);
            return Ok(());
        }
        if id == "connectors" {
            return Ok(());
        }
        let field = |key: &str| {
            doc.as_ref()
                .and_then(YamlValue::as_map)
                .and_then(|m| get(m, key))
        };
        if let Some(e) = self.edge_index(id) {
            if let Some(v) = field("animate") {
                self.edges[e].animate = Some(v.clone());
            }
            if let Some(v) = field("animation") {
                self.edges[e].animation = Some(v.clone());
            }
            if let Some(v) = field("curve") {
                self.edges[e].interpolate = Some(v.clone());
            }
            if let Some(d) = truthy_doc {
                spread(&mut self.edges[e].metadata, d);
            }
            return Ok(());
        }
        let v = match self.vertex_index.get(id) {
            Some(&v) => v,
            None => {
                if self.vertices.len() >= NODE_LIMIT {
                    return Err(err(
                        "NODE_LIMIT",
                        format!("An agentflow diagram has at most {NODE_LIMIT} nodes."),
                    ));
                }
                self.vertices.push(Vertex {
                    id: id.to_owned(),
                    dom_id: format!("agentflow-{id}-{}", self.vertex_counter),
                    ..Vertex::default()
                });
                self.vertex_index
                    .insert(id.to_owned(), self.vertices.len() - 1);
                self.vertices.len() - 1
            }
        };
        self.vertex_counter += 1;
        let vertex = &mut self.vertices[v];
        if let Some(t) = text {
            let mut txt = sanitize(js_trim(&t.text));
            vertex.label_type = t.kind;
            if txt.starts_with('"') && txt.ends_with('"') {
                txt = js_substring(&txt, 1, txt.encode_utf16().count().saturating_sub(1));
            }
            vertex.text = Some(txt);
        } else if vertex.text.is_none() {
            vertex.text = Some(id.to_owned());
        }
        if let Some(k) = kind {
            vertex.kind = Some(k.to_owned());
        }
        if let Some(s) = style {
            vertex.styles.extend(s.iter().cloned());
        }
        vertex.props = true;
        let Some(doc) = truthy_doc else {
            return Ok(());
        };
        spread(&mut vertex.metadata, doc);
        if let Some(shape) = field("shape").filter(|s| s.truthy()) {
            let YamlValue::String(resolved) = shape else {
                return Err(err(
                    "SHAPE_UNKNOWN",
                    format!("No such shape: {}.", json(shape)),
                ));
            };
            let written = authored.as_deref().unwrap_or(resolved);
            if written.to_lowercase() != written || written.contains('_') {
                return Err(err(
                    "SHAPE_UNKNOWN",
                    format!("No such shape: {written}. Shape names should be lowercase."),
                ));
            }
            if !SHAPES.contains(&resolved.as_str()) {
                return Err(err("SHAPE_UNKNOWN", format!("No such shape: {resolved}.")));
            }
            vertex.kind = Some(resolved.clone());
        }
        if let Some(l) = field("label").filter(|l| l.truthy()) {
            vertex.text = Some(sanitize(&l.to_js_string()));
            vertex.label_type = LabelType::sanitized(field("labelType"));
        }
        Ok(())
    }

    /// `addSingleLink`.
    fn add_single_link(
        &mut self,
        start: &str,
        end: &str,
        link: &LinkData,
        id: Option<&str>,
    ) -> Result<(), DbError> {
        let mut edge = Edge {
            start: start.to_owned(),
            end: end.to_owned(),
            interpolate: self.default_interpolate.clone(),
            ..Edge::default()
        };
        if let Some(t) = &link.text {
            edge.text = sanitize(js_trim(&t.text));
            if edge.text.starts_with('"') && edge.text.ends_with('"') {
                let n = edge.text.encode_utf16().count();
                edge.text = js_substring(&edge.text, 1, n.saturating_sub(1));
            }
            edge.label_type = t.kind;
        }
        edge.kind = Some(link.kind.clone());
        edge.stroke = Some(link.stroke.clone());
        edge.length = link.length.map(|l| if l > 10.0 { 10.0 } else { l });
        match id.filter(|id| !id.is_empty() && !self.edges.iter().any(|e| e.id == *id)) {
            Some(id) => {
                edge.id = id.to_owned();
                edge.is_user_defined_id = true;
            }
            None => {
                let existing = self
                    .edges
                    .iter()
                    .filter(|e| e.start == edge.start && e.end == edge.end)
                    .count();
                let counter = if existing == 0 { 0 } else { existing + 1 };
                edge.id = format!("L_{}_{}_{counter}", edge.start, edge.end);
            }
        }
        if self.edges.len() >= EDGE_LIMIT {
            return Err(err(
                "EDGE_LIMIT",
                format!(
                    "Edge limit exceeded. {} edges found, but the limit is {EDGE_LIMIT}.",
                    self.edges.len()
                ),
            ));
        }
        self.edges.push(edge);
        Ok(())
    }

    /// `addLink`.
    ///
    /// # Errors
    ///
    /// More than [`EDGE_LIMIT`] edges.
    pub fn add_link(
        &mut self,
        starts: &[String],
        ends: &[String],
        link: &LinkData,
    ) -> Result<(), DbError> {
        let id = link.id.as_ref().map(|id| id.replacen('@', "", 1));
        for start in starts {
            for end in ends {
                // v12 compares values, so a repeated id counts as the last start.
                let last_start = *start == starts[starts.len() - 1];
                let first_end = *end == ends[0];
                if last_start && first_end {
                    self.add_single_link(start, end, link, id.as_deref())?;
                } else {
                    self.add_single_link(start, end, link, None)?;
                }
            }
        }
        Ok(())
    }

    /// The edge `pos` names (`this.edges[pos]`), when it is an index in range.
    fn edge_at(&self, pos: &str) -> Option<usize> {
        let n: usize = pos.parse().ok()?;
        (n.to_string() == pos && n < self.edges.len()).then_some(n)
    }

    /// `updateLinkInterpolate`.
    ///
    /// # Errors
    ///
    /// An index without an edge (v12 throws a `TypeError`).
    pub fn update_link_interpolate(
        &mut self,
        positions: &[String],
        interpolate: &str,
    ) -> Result<(), DbError> {
        for pos in positions {
            if pos == "default" {
                self.default_interpolate = Some(YamlValue::String(interpolate.to_owned()));
            } else {
                let e = self.edge_at(pos).ok_or_else(|| no_edge(pos))?;
                self.edges[e].interpolate = Some(YamlValue::String(interpolate.to_owned()));
            }
        }
        Ok(())
    }

    /// `updateLink`.
    ///
    /// # Errors
    ///
    /// An index without an edge (v12 throws a `TypeError`).
    pub fn update_link(&mut self, positions: &[String], style: &[String]) -> Result<(), DbError> {
        // Every edge gets the same array, which the first one may extend.
        let mut shared = style.to_vec();
        let mut set = Vec::new();
        for pos in positions {
            if pos == "default" {
                self.default_style = Some(shared.clone());
            } else {
                let e = self.edge_at(pos).ok_or_else(|| no_edge(pos))?;
                if !shared.is_empty() && !shared.iter().any(|s| s.starts_with("fill")) {
                    shared.push("fill:none".to_owned());
                }
                set.push(e);
            }
        }
        for e in set {
            self.edges[e].style = Some(shared.clone());
        }
        Ok(())
    }

    /// `addClass`.
    pub fn add_class(&mut self, ids: &str, style: &[String]) {
        let joined = style.join(",");
        let styles: Vec<String> = joined
            .replace("\\,", "\u{a7}\u{a7}\u{a7}")
            .replace(',', ";")
            .replace("\u{a7}\u{a7}\u{a7}", ",")
            .split(';')
            .map(str::to_owned)
            .collect();
        for id in ids.split(',') {
            let class = self.class_mut(id);
            for s in &styles {
                if s.contains("color") {
                    class.text_styles.push(s.replacen("fill", "bgFill", 1));
                }
                class.styles.push(s.clone());
            }
        }
    }

    /// `setDirection`.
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
        self.direction = Some(d);
    }

    /// `setClass`.
    pub fn set_class(&mut self, ids: &str, class: &str) {
        for id in ids.split(',') {
            if let Some(&v) = self.vertex_index.get(id) {
                self.vertices[v].classes.push(class.to_owned());
            }
            if let Some(e) = self.edge_index(id) {
                self.edges[e].classes.push(class.to_owned());
            }
            if let Some(&sg) = self.sub_graph_lookup.get(id) {
                self.sub_graphs[sg].classes.push(class.to_owned());
            }
        }
    }

    /// `setTooltip`.
    pub fn set_tooltip(&mut self, ids: &str, tooltip: &str) {
        let t = sanitize(tooltip);
        for id in ids.split(',') {
            self.tooltips.insert(id.to_owned(), t.clone());
        }
    }

    /// `setLink`.
    pub fn set_link(&mut self, ids: &str, link: &str, target: Option<&str>) {
        for id in ids.split(',') {
            if let Some(&v) = self.vertex_index.get(id) {
                self.vertices[v].link = format_url(link);
                self.vertices[v].link_target = target.map(str::to_owned);
            }
        }
        self.set_class(ids, "clickable");
    }

    /// `setClickEvent`: callbacks run only at the `loose` security level, so only the class
    /// is added.
    pub fn set_click_event(&mut self, ids: &str) {
        self.set_class(ids, "clickable");
    }

    /// `addSubGraph` for a `flow … end` block.
    ///
    /// # Errors
    ///
    /// Too many flows.
    pub fn add_sub_graph(
        &mut self,
        id: Option<&TextObj>,
        list: &[Item],
        title: Option<&TextObj>,
    ) -> Result<String, DbError> {
        if self.sub_graphs.len() >= SUBGRAPH_LIMIT {
            return Err(err(
                "NODE_LIMIT",
                format!("An agentflow diagram has at most {SUBGRAPH_LIMIT} flows."),
            ));
        }
        let id = id.map(|t| js_trim(&t.text).to_owned());
        // `uniq`: direction statements set the direction; blank and repeated strings drop.
        let mut seen = HashSet::new();
        let mut nodes = Vec::new();
        let mut dir = None;
        for item in list {
            match item {
                Item::Dir(d) => dir = Some(d.clone()),
                Item::Str(s) => {
                    if js_trim(s).is_empty() {
                        continue;
                    }
                    if seen.insert(s.clone()) {
                        nodes.push(s.clone());
                    }
                }
            }
        }
        if dir.is_none() && self.config.inherit_dir {
            dir.clone_from(&self.direction);
        }
        let id = id.unwrap_or_else(|| format!("subGraph{}", self.sub_count));
        let label_type = title.map_or(LabelType::Markdown, |t| t.kind);
        let title = js_trim(&sanitize(title.map_or("", |t| t.text.as_str()))).to_owned();
        self.sub_count += 1;
        let members: Vec<String> = nodes
            .into_iter()
            .filter(|n| *n != id && !self.global_nodes.contains(n))
            // `makeUniq`: members an earlier flow has are dropped.
            .filter(|n| !self.sub_graphs.iter().any(|sg| sg.nodes.contains(n)))
            .collect();
        match self.sub_graphs.iter().position(|sg| sg.id == id) {
            Some(i) => {
                let existing = &mut self.sub_graphs[i];
                for n in members {
                    if !existing.nodes.contains(&n) {
                        existing.nodes.push(n);
                    }
                }
                if !title.is_empty() {
                    existing.title = title;
                }
                if dir.is_some() {
                    existing.dir = dir;
                }
                self.sub_graph_lookup.insert(id.clone(), i);
            }
            None => {
                self.sub_graphs.push(SubGraph {
                    id: id.clone(),
                    nodes: members,
                    title,
                    classes: Vec::new(),
                    dir,
                    label_type,
                    metadata: None,
                });
                self.sub_graph_lookup
                    .insert(id.clone(), self.sub_graphs.len() - 1);
            }
        }
        Ok(id)
    }

    /// `addGlobal`: the ids of a `global … end` block belong to no flow.
    pub fn add_global(&mut self, list: &[Item]) {
        for item in list {
            if let Item::Str(s) = item {
                let id = js_trim(s);
                if !id.is_empty() {
                    self.global_nodes.insert(id.to_owned());
                }
            }
        }
        for sg in &mut self.sub_graphs {
            sg.nodes.retain(|n| !self.global_nodes.contains(n));
        }
    }

    /// `addConnector`: returns the connector's id (empty without one).
    ///
    /// # Errors
    ///
    /// Too many vertices.
    pub fn add_connector(
        &mut self,
        id: Option<&TextObj>,
        title: Option<&TextObj>,
    ) -> Result<String, DbError> {
        let id = id.map_or("", |t| js_trim(&t.text)).to_owned();
        if id.is_empty() {
            return Ok(String::new());
        }
        let title = title.map_or("", |t| js_trim(&t.text));
        let resolved = if title.is_empty() {
            id.clone()
        } else {
            sanitize(title)
        };
        if self.connectors.contains(&id) {
            if !title.is_empty()
                && let Some(&v) = self.vertex_index.get(&id)
            {
                self.vertices[v].text = Some(resolved);
            }
            return Ok(id);
        }
        let connector = Vertex {
            id: id.clone(),
            dom_id: format!("agentflow-{id}-{}", self.vertex_counter),
            text: Some(resolved),
            ..Vertex::default()
        };
        // `vertices.set(id, connector)`: a vertex of that id is replaced where it is.
        match self.vertex_index.get(&id) {
            Some(&v) => self.vertices[v] = connector,
            None => {
                if self.vertices.len() >= NODE_LIMIT {
                    return Err(err(
                        "NODE_LIMIT",
                        format!("An agentflow diagram has at most {NODE_LIMIT} nodes."),
                    ));
                }
                self.vertices.push(connector);
                self.vertex_index
                    .insert(id.clone(), self.vertices.len() - 1);
            }
        }
        self.connectors.push(id.clone());
        self.vertex_counter += 1;
        Ok(id)
    }

    /// Sets the accessible title.
    pub fn set_acc_title(&mut self, t: &str) {
        self.acc_title = t.to_owned();
    }

    /// Sets the accessible description.
    pub fn set_acc_descr(&mut self, t: &str) {
        self.acc_descr = t.to_owned();
    }

    fn compiled_styles<'a>(&self, classes: impl IntoIterator<Item = &'a str>) -> Vec<String> {
        let mut out = Vec::new();
        for c in classes {
            if let Some((_, def)) = self.classes.iter().find(|(k, _)| k == c) {
                out.extend(def.styles.iter().map(|s| js_trim(s).to_owned()));
                out.extend(def.text_styles.iter().map(|s| js_trim(s).to_owned()));
            }
        }
        out
    }

    /// `emitDiagnostic`, without the position (a repeated one is recorded once).
    fn emit(&mut self, id: &str, severity: &str, message: String, node: &str) {
        let d = AgentflowDiagnostic {
            id: id.to_owned(),
            severity: severity.to_owned(),
            message,
        };
        if !self
            .diagnostics
            .iter()
            .any(|(e, n)| *e == d && n.as_deref() == Some(node))
        {
            self.diagnostics.push((d, Some(node.to_owned())));
        }
    }
}

/// `getTypeFromVertex`.
fn type_of(v: &Vertex) -> String {
    match v.kind.as_deref().map(resolve_shape_alias) {
        None | Some("square") => "squareRect".into(),
        Some("round") => "roundedRect".into(),
        Some(k) => k.into(),
    }
}

/// `deriveVertexKind`: what a vertex is, from its shape as written.
fn vertex_kind(v: &Vertex) -> &'static str {
    let kind = v.kind.as_deref();
    if kind.is_some_and(|k| SUBROUTINE_ALIASES.contains(&k)) {
        return "tool";
    }
    match kind.map(resolve_shape_alias) {
        Some("hexagon" | "hex") => "action",
        Some("lean-right" | "lean_right") => "input",
        Some("lin-doc" | "lined-document") => "refdoc",
        Some("diamond") => "decision",
        _ => "task",
    }
}

impl Db<'_> {
    /// `getData`, with the model's other parts.
    #[allow(clippy::too_many_lines)]
    pub fn into_model(mut self, title: String) -> AgentflowModel {
        let subs = std::mem::take(&mut self.sub_graphs);
        let collapsed = |sg: &SubGraph| {
            sg.metadata
                .as_ref()
                .and_then(|m| get(m, "view"))
                .is_some_and(|v| *v == YamlValue::String("collapsed".into()))
        };
        // `collectDescendants`: everything under a collapsed flow is hidden in it.
        let mut hidden: HashSet<String> = HashSet::new();
        let mut collapsed_into: HashMap<String, String> = HashMap::new();
        for sg in &subs {
            if !collapsed(sg) || hidden.contains(&sg.id) {
                continue;
            }
            let ancestor = &sg.id;
            let mut seen: HashSet<&str> = HashSet::new();
            let mut stack: Vec<&str> = vec![ancestor];
            while let Some(id) = stack.pop() {
                if !seen.insert(id) {
                    continue;
                }
                let Some(&i) = self.sub_graph_lookup.get(id) else {
                    continue;
                };
                for child in subs[i].nodes.iter().rev() {
                    if child == ancestor || seen.contains(child.as_str()) {
                        continue;
                    }
                    hidden.insert(child.clone());
                    collapsed_into.insert(child.clone(), ancestor.clone());
                    stack.push(child);
                }
            }
        }
        // `parentDB`, without the nesting that would close a loop.
        let mut parent_db: HashMap<String, String> = HashMap::new();
        let mut group_db: HashSet<&str> = HashSet::new();
        for sg in subs.iter().rev() {
            if hidden.contains(&sg.id) {
                continue;
            }
            if !sg.nodes.is_empty() {
                group_db.insert(&sg.id);
            }
            for id in &sg.nodes {
                let mut seen: HashSet<&str> = HashSet::new();
                let mut current = Some(sg.id.as_str());
                let mut cycle = false;
                while let Some(c) = current {
                    if !seen.insert(c) {
                        break;
                    }
                    if c == id {
                        cycle = true;
                        break;
                    }
                    current = parent_db.get(c).map(String::as_str);
                }
                if cycle {
                    self.emit(
                        "CONTAINMENT_VIOLATION",
                        "warning",
                        format!(
                            "Container \"{}\" cannot contain \"{id}\" because \"{id}\" already \
                             contains it. The nesting that would close the loop is dropped.",
                            sg.id
                        ),
                        id,
                    );
                    continue;
                }
                parent_db.insert(id.clone(), sg.id.clone());
            }
        }
        let mut nodes: Vec<NodeData> = Vec::new();
        for sg in subs.iter().rev() {
            if hidden.contains(&sg.id) {
                continue;
            }
            let is_collapsed = collapsed(sg);
            let metadata = if is_collapsed {
                // `{ ...subGraph.metadata, containerType: subGraph.type }`
                let mut m = sg.metadata.clone();
                let kind = YamlValue::String("flow".into());
                spread(
                    &mut m,
                    &YamlValue::Map(vec![("containerType".into(), kind)]),
                );
                m
            } else {
                sg.metadata.clone()
            };
            nodes.push(NodeData {
                id: sg.id.clone(),
                label: sg.title.clone(),
                label_type: sg.label_type,
                parent_id: parent_db.get(&sg.id).cloned(),
                padding: 8.0,
                css_compiled_styles: self.compiled_styles(sg.classes.iter().map(String::as_str)),
                css_classes: sg.classes.join(" "),
                shape: if is_collapsed {
                    "collapsedGroup"
                } else {
                    "flowGroup"
                }
                .into(),
                dir: sg.dir.clone(),
                is_group: !is_collapsed,
                metadata,
                ..NodeData::default()
            });
        }
        let padding = if self.config.padding == 0.0 || self.config.padding.is_nan() {
            8.0
        } else {
            self.config.padding
        };
        for v in &self.vertices {
            if hidden.contains(&v.id) {
                continue;
            }
            if let Some(node) = nodes.iter_mut().find(|n| n.id == v.id) {
                node.css_styles = Some(v.styles.clone());
                node.css_compiled_styles =
                    self.compiled_styles(v.classes.iter().map(String::as_str));
                node.css_classes = v.classes.join(" ");
                continue;
            }
            let is_group = group_db.contains(v.id.as_str());
            nodes.push(NodeData {
                id: v.id.clone(),
                label: v.text.clone().unwrap_or_default(),
                label_type: v.label_type,
                parent_id: parent_db.get(&v.id).cloned(),
                padding,
                css_styles: Some(v.styles.clone()),
                css_compiled_styles: self.compiled_styles(
                    ["default", "node"]
                        .into_iter()
                        .chain(v.classes.iter().map(String::as_str)),
                ),
                css_classes: format!("default {}", v.classes.join(" ")),
                dom_id: Some(v.dom_id.clone()),
                link: v.link.clone(),
                link_target: v.link_target.clone(),
                tooltip: self.tooltips.get(&v.id).cloned(),
                metadata: v.metadata.clone(),
                is_group,
                shape: if is_group { "rect".into() } else { type_of(v) },
                wrapping_width: (!is_group).then_some(self.config.wrapping_width),
                min_width: (!is_group).then_some(self.config.min_node_width),
                ..NodeData::default()
            });
        }
        let mut edges = Vec::new();
        for raw in &self.edges {
            let end_arrow = match raw.kind.as_deref() {
                Some(t @ ("arrow_point" | "arrow_circle" | "arrow_cross" | "arrow_hierarchy")) => {
                    t.to_owned()
                }
                _ => "arrow_point".to_owned(),
            };
            let start = collapsed_into.get(&raw.start).unwrap_or(&raw.start);
            let end = collapsed_into.get(&raw.end).unwrap_or(&raw.end);
            if start == end && raw.start != raw.end {
                continue;
            }
            let mut styles = self.default_style.clone().unwrap_or_default();
            if let Some(s) = &raw.style {
                styles.extend(s.iter().cloned());
            }
            let open = raw.kind.as_deref() == Some("arrow_open");
            let curve = [raw.interpolate.as_ref(), self.default_interpolate.as_ref()]
                .into_iter()
                .flatten()
                .find(|c| c.truthy())
                .cloned()
                .or_else(|| {
                    (!self.config.curve.is_empty())
                        .then(|| YamlValue::String(self.config.curve.clone()))
                });
            edges.push(EdgeData {
                id: raw.id.clone(),
                is_user_defined_id: raw.is_user_defined_id,
                start: start.clone(),
                end: end.clone(),
                kind: raw.kind.clone().unwrap_or_else(|| "normal".into()),
                label: raw.text.clone(),
                label_type: raw.label_type,
                labelpos: "c".into(),
                thickness: raw.stroke.clone(),
                minlen: raw.length,
                classes: "edge-thickness-normal edge-pattern-solid flowchart-link".into(),
                arrow_type_start: "none".into(),
                arrow_type_end: if open { "none".into() } else { end_arrow },
                arrowhead_style: "fill: #333".into(),
                css_compiled_styles: self.compiled_styles(raw.classes.iter().map(String::as_str)),
                label_style: styles.clone(),
                style: styles,
                pattern: raw.stroke.clone(),
                animate: raw.animate.clone(),
                animation: raw.animation.clone(),
                curve,
                metadata: raw.metadata.clone(),
            });
        }
        // `normaliseNodeShapes`.
        for node in &mut nodes {
            if node.is_group {
                continue;
            }
            if node.shape.is_empty() || node.shape == "squareRect" || node.shape == "rect" {
                node.shape = DEFAULT_SHAPE.into();
            }
            let shape = node.shape.clone();
            if REMOVED_SHAPES.contains(&shape.as_str()) {
                let id = node.id.clone();
                self.emit(
                    "SHAPE_REMOVED",
                    "error",
                    format!("shape \"{shape}\" was removed in v0.8.1, using \"{DEFAULT_SHAPE}\""),
                    &id,
                );
                node.shape = DEFAULT_SHAPE.into();
                continue;
            }
            if !ALLOWED_SHAPES.contains(&shape.as_str()) {
                let id = node.id.clone();
                self.emit(
                    "SHAPE_UNSUPPORTED",
                    "warning",
                    format!("shape \"{shape}\" is not supported, using \"{DEFAULT_SHAPE}\""),
                    &id,
                );
                node.shape = DEFAULT_SHAPE.into();
            }
        }
        // `walkContainers`: the flows numbered depth first, in declaration order.
        let mut children: HashMap<&str, Vec<&str>> = HashMap::new();
        for sg in &subs {
            if let Some(p) = parent_db.get(&sg.id) {
                children.entry(p.as_str()).or_default().push(&sg.id);
            }
        }
        let mut order: HashMap<&str, usize> = HashMap::new();
        for sg in &subs {
            if parent_db.contains_key(&sg.id) {
                continue;
            }
            let mut stack = vec![sg.id.as_str()];
            while let Some(id) = stack.pop() {
                if order.contains_key(id) {
                    continue;
                }
                let n = order.len();
                order.insert(id, n);
                if let Some(c) = children.get(id) {
                    stack.extend(c.iter().rev());
                }
            }
        }
        // `assignColorSlots`.
        let mut fallback = order.len();
        for node in &mut nodes {
            if node.is_group || node.shape == "collapsedGroup" {
                let n = order.get(node.id.as_str()).copied().unwrap_or_else(|| {
                    fallback += 1;
                    fallback - 1
                });
                node.color_index = Some(container_slot(n));
                continue;
            }
            let kind = if self.connectors.contains(&node.id) {
                Some("connector")
            } else {
                self.vertex_index
                    .get(&node.id)
                    .map(|&v| vertex_kind(&self.vertices[v]))
            };
            if let Some(kind) = kind {
                let classes = format!("{} af-kind-{kind}", node.css_classes);
                node.css_classes = classes
                    .split(naiad_core::preprocess::is_space)
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ");
            }
        }
        let connectors = self
            .connectors
            .iter()
            .filter_map(|id| self.vertex_index.get(id))
            .map(|&v| {
                let v = &self.vertices[v];
                Connector {
                    id: v.id.clone(),
                    label_type: v.label_type,
                    dom_id: v.dom_id.clone(),
                    styles: v.styles.clone(),
                    classes: v.classes.clone(),
                    is_connector: true,
                    text: v.text.clone(),
                    kind: v.kind.clone(),
                    props: v.props.then(Vec::new),
                    link: v.link.clone(),
                    link_target: v.link_target.clone(),
                    metadata: v.metadata.clone(),
                }
            })
            .collect();
        AgentflowModel {
            data: AgentflowData {
                nodes,
                edges,
                other: Other {},
                connectors,
            },
            direction: self.direction.clone().unwrap_or_default(),
            acc_title: self.acc_title.clone(),
            acc_descr: self.acc_descr.clone(),
            diagnostics: self.diagnostics.into_iter().map(|(d, _)| d).collect(),
            title,
        }
    }
}

fn no_edge(pos: &str) -> DbError {
    err(
        "LINK_STYLE_INDEX",
        format!("linkStyle {pos} names no link."),
    )
}

/// `Object.keys(value)` with the values, as `{...value}` spreads them.
fn object_keys(v: &YamlValue) -> Vec<(String, YamlValue)> {
    match v {
        YamlValue::Map(m) => m.clone(),
        YamlValue::String(s) => s
            .encode_utf16()
            .enumerate()
            .map(|(i, u)| {
                (
                    i.to_string(),
                    YamlValue::String(String::from_utf16_lossy(&[u])),
                )
            })
            .collect(),
        YamlValue::Seq(items) => items
            .iter()
            .enumerate()
            .map(|(i, v)| (i.to_string(), v.clone()))
            .collect(),
        _ => Vec::new(),
    }
}

/// `s.substring(a, b)` in UTF-16 units.
fn js_substring(s: &str, a: usize, b: usize) -> String {
    let units: Vec<u16> = s.encode_utf16().collect();
    let (a, b) = (a.min(units.len()), b.min(units.len()));
    let (a, b) = if a > b { (b, a) } else { (a, b) };
    String::from_utf16_lossy(&units[a..b])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trailing_commas() {
        assert_eq!(
            strip_line_trailing_commas("\n shape: tool,\n label: \"a, b\", # c,\n"),
            "\n shape: tool\n label: \"a, b\" # c,\n"
        );
        assert_eq!(
            strip_line_trailing_commas("a: [1,\n2],\nb: |\n  x,\nc: 1,"),
            "a: [1,\n2]\nb: |\n  x,\nc: 1"
        );
        assert!(block_scalar_header("note: >-2 "));
        assert!(!block_scalar_header("note: x"));
    }

    #[test]
    fn colour_slots() {
        assert_eq!(container_slot(0), 7);
        assert_eq!(container_slot(4), 11);
        assert_eq!(container_slot(5), 7);
    }
}
