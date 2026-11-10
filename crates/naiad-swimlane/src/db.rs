// Ported from mermaid 12.3.0, `src/diagrams/flowchart/flowDb.ts`, with `getEdgeId` from
// `src/utils.ts` and `isStepEdge` and `getStepDuration` from
// `src/rendering-util/rendering-elements/edgeStep.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! v12's flowchart DB, which swimlane diagrams share: what the grammar's actions record, and
//! `getData`, what the renderer is handed. Where v12 throws, the DB returns an error.

use std::collections::{HashMap, HashSet};

use naiad_core::preprocess::js_trim;
use naiad_core::yaml::{YamlMap, YamlValue, get, parse_yaml};

use crate::config::SwimlaneConfig;
use crate::model::{
    DroppedMember, EdgeData, LabelType, NodeData, Other, SwimlaneData, SwimlaneModel,
};
use crate::url::format_url;

/// The most edges v12 accepts (its `maxEdges`, a secure config option).
pub const EDGE_LIMIT: usize = 500;

/// The most vertices naiad reads (v12 has no limit).
pub const NODE_LIMIT: usize = 10_000;

/// The most subgraphs naiad reads (v12 has no limit).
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

/// The keys `@{ … }` may not set (`INTERNAL_METADATA_KEYS`).
const INTERNAL_KEYS: [&str; 3] = ["laneRole", "laneIndex", "drawnExtent"];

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
    /// The length (`undefined` for an invalid link).
    pub length: Option<f64>,
    /// The label.
    pub text: Option<TextObj>,
    /// The id written before it (`id@`).
    pub id: Option<String>,
}

/// A member of a subgraph's statement list: a node id (or any other string a statement
/// leaves there) or a `direction` statement.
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
    dir: Option<String>,
    link: Option<String>,
    link_target: Option<String>,
    icon: Option<YamlValue>,
    form: Option<YamlValue>,
    pos: Option<YamlValue>,
    img: Option<YamlValue>,
    constraint: Option<YamlValue>,
    asset_width: Option<f64>,
    asset_height: Option<f64>,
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
    step: Option<f64>,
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

/// v12's flowchart DB.
pub struct Db<'c> {
    config: &'c SwimlaneConfig,
    vertex_counter: usize,
    vertices: Vec<Vertex>,
    vertex_index: HashMap<String, usize>,
    edges: Vec<Edge>,
    default_interpolate: Option<YamlValue>,
    default_style: Option<Vec<String>>,
    classes: Vec<(String, ClassDef)>,
    sub_graphs: Vec<SubGraph>,
    /// The subgraph each id names (an index into `sub_graphs`).
    sub_graph_lookup: HashMap<String, usize>,
    dropped: Vec<DroppedMember>,
    tooltips: HashMap<String, String>,
    sub_count: usize,
    direction: Option<String>,
    /// The accessible title.
    pub acc_title: String,
    /// The accessible description.
    pub acc_descr: String,
}

impl<'c> Db<'c> {
    /// An empty DB.
    pub fn new(config: &'c SwimlaneConfig) -> Self {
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
            dropped: Vec::new(),
            tooltips: HashMap::new(),
            sub_count: 0,
            direction: None,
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

    /// `addVertex`.
    ///
    /// # Errors
    ///
    /// Shape data that does not read, or names no shape, as v12 throws.
    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    pub fn add_vertex(
        &mut self,
        id: &str,
        text: Option<&TextObj>,
        kind: Option<&str>,
        style: Option<&[String]>,
        dir: Option<&str>,
        metadata: Option<&str>,
    ) -> Result<(), DbError> {
        if js_trim(id).is_empty() {
            return Ok(());
        }
        let doc = match metadata {
            Some(m) => {
                let yaml = if m.contains('\n') {
                    format!("{m}\n")
                } else {
                    format!("{{\n{m}\n}}")
                };
                let read = parse_yaml(&yaml);
                if let Some(d) = read
                    .diagnostics
                    .iter()
                    .find(|d| d.severity == naiad_core::Severity::Error)
                {
                    return Err(err("SHAPE_DATA", d.message.clone()));
                }
                Some(match read.value {
                    YamlValue::Map(m) => YamlValue::Map(
                        m.into_iter()
                            .filter(|(k, _)| !INTERNAL_KEYS.contains(&k.as_str()))
                            .collect(),
                    ),
                    v => v,
                })
            }
            None => None,
        };
        let field = |key: &str| {
            doc.as_ref()
                .and_then(YamlValue::as_map)
                .and_then(|m| get(m, key))
        };

        if let Some(&sg) = self.sub_graph_lookup.get(id)
            && let Some(d) = doc.as_ref().filter(|d| d.truthy())
        {
            let keys = object_keys(d);
            if !keys.is_empty() {
                let meta = self.sub_graphs[sg].metadata.get_or_insert_with(Vec::new);
                for (k, v) in keys {
                    match meta.iter_mut().find(|(m, _)| *m == k) {
                        Some(slot) => slot.1 = v,
                        None => meta.push((k, v)),
                    }
                }
            }
            return Ok(());
        }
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
            if let Some(YamlValue::Number(n)) = field("step")
                && n.fract() == 0.0
                && *n > 0.0
            {
                self.edges[e].step = Some(*n);
            }
            return Ok(());
        }

        let v = match self.vertex_index.get(id) {
            Some(&v) => v,
            None => {
                if self.vertices.len() >= NODE_LIMIT {
                    return Err(err(
                        "NODE_LIMIT",
                        format!("A swimlane diagram has at most {NODE_LIMIT} nodes."),
                    ));
                }
                self.vertices.push(Vertex {
                    id: id.to_owned(),
                    dom_id: format!("flowchart-{id}-{}", self.vertex_counter),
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
        if let Some(d) = dir {
            vertex.dir = Some(d.to_owned());
        }
        let Some(doc) = doc.as_ref() else {
            return Ok(());
        };
        // `doc.shape` on `null` throws.
        if *doc == YamlValue::Null {
            return Err(err("SHAPE_DATA", "The shape data is null."));
        }
        if let Some(shape) = field("shape").filter(|s| s.truthy()) {
            let YamlValue::String(s) = shape else {
                return Err(err(
                    "SHAPE_UNKNOWN",
                    format!("No such shape: {}.", shape.to_js_string()),
                ));
            };
            if js_lower(s) != *s || s.contains('_') {
                return Err(err(
                    "SHAPE_UNKNOWN",
                    format!("No such shape: {s}. Shape names should be lowercase."),
                ));
            }
            if !SHAPES.contains(&s.as_str()) {
                return Err(err("SHAPE_UNKNOWN", format!("No such shape: {s}.")));
            }
            vertex.kind = Some(s.clone());
        }
        let label = field("label");
        if let Some(l) = label.filter(|l| l.truthy()) {
            vertex.text = Some(l.to_js_string());
            vertex.label_type = LabelType::sanitized(field("labelType"));
        }
        // `!doc.label?.trim()`: a label that is not a string has no `trim`, which throws.
        let blank_label = || -> Result<bool, DbError> {
            match label {
                None | Some(YamlValue::Null) => Ok(true),
                Some(YamlValue::String(s)) => Ok(js_trim(s).is_empty()),
                Some(_) => Err(err("SHAPE_DATA", "The label is not a string.")),
            }
        };
        if let Some(icon) = field("icon").filter(|i| i.truthy()) {
            vertex.icon = Some(icon.clone());
            if blank_label()? && vertex.text.as_deref() == Some(id) {
                vertex.text = Some(String::new());
            }
        }
        if let Some(form) = field("form").filter(|f| f.truthy()) {
            vertex.form = Some(form.clone());
        }
        if let Some(pos) = field("pos").filter(|p| p.truthy()) {
            vertex.pos = Some(pos.clone());
        }
        if let Some(img) = field("img").filter(|i| i.truthy()) {
            vertex.img = Some(img.clone());
            if blank_label()? && vertex.text.as_deref() == Some(id) {
                vertex.text = Some(String::new());
            }
        }
        if let Some(c) = field("constraint").filter(|c| c.truthy()) {
            vertex.constraint = Some(c.clone());
        }
        if let Some(w) = field("w").filter(|w| w.truthy()) {
            vertex.asset_width = Some(w.to_number());
        }
        if let Some(h) = field("h").filter(|h| h.truthy()) {
            vertex.asset_height = Some(h.to_number());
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

    /// `addSubGraph`. `same` is whether the id and the title are the same object (the
    /// `subgraph <text>` form), where an id with white space is no id.
    ///
    /// # Errors
    ///
    /// An anonymous subgraph (v12 reads the text of its missing id and throws), or too many
    /// subgraphs.
    pub fn add_sub_graph(
        &mut self,
        id: Option<&TextObj>,
        list: &[Item],
        title: Option<&TextObj>,
        same: bool,
    ) -> Result<String, DbError> {
        let Some(id_obj) = id else {
            return Err(err(
                "SUBGRAPH_ID",
                "A subgraph needs an id: `subgraph <id>`.",
            ));
        };
        if self.sub_graphs.len() >= SUBGRAPH_LIMIT {
            return Err(err(
                "NODE_LIMIT",
                format!("A swimlane diagram has at most {SUBGRAPH_LIMIT} lanes and subgraphs."),
            ));
        }
        let mut id = Some(js_trim(&id_obj.text).to_owned());
        let title_text = title.map(|t| t.text.clone());
        if same
            && title_text
                .as_deref()
                .is_some_and(|t| t.chars().any(naiad_core::preprocess::is_space))
        {
            id = None;
        }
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
        let label_type = title.map_or(LabelType::Markdown, |t| t.kind);
        let id = id.unwrap_or_else(|| format!("subGraph{}", self.sub_count));
        let title = js_trim(&sanitize(title_text.as_deref().unwrap_or(""))).to_owned();
        self.sub_count += 1;
        // `makeUniq`: members an earlier subgraph has are dropped.
        let unique: Vec<String> = nodes
            .iter()
            .filter(|n| !self.sub_graphs.iter().any(|sg| sg.nodes.contains(n)))
            .cloned()
            .collect();
        self.record_dropped(&id, &nodes, &unique);
        let members: Vec<String> = unique.into_iter().filter(|n| *n != id).collect();
        match self.sub_graphs.iter().position(|sg| sg.id == id) {
            Some(i) => {
                self.sub_graphs[i].nodes.extend(members);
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

    /// `recordDroppedMembers`.
    fn record_dropped(&mut self, id: &str, nodes: &[String], unique: &[String]) {
        let kept: HashSet<&String> = unique.iter().collect();
        for node in nodes {
            if kept.contains(node) || node == id {
                continue;
            }
            let Some(owner) = self.sub_graphs.iter().find(|sg| sg.nodes.contains(node)) else {
                continue;
            };
            if owner.id != id && !self.is_nested_in(&owner.id, nodes) {
                self.dropped.push(DroppedMember {
                    node: node.clone(),
                    kept_by: owner.id.clone(),
                    dropped_from: id.to_owned(),
                });
            }
        }
    }

    /// `isNestedIn`: whether subgraph `id` is under the subgraph with members `ancestor`.
    fn is_nested_in(&self, id: &str, ancestor: &[String]) -> bool {
        let mut visited = HashSet::new();
        let mut current = Some(id.to_owned());
        while let Some(c) = current {
            if !visited.insert(c.clone()) {
                break;
            }
            if ancestor.contains(&c) {
                return true;
            }
            current = self
                .sub_graphs
                .iter()
                .find(|sg| sg.nodes.contains(&c))
                .map(|sg| sg.id.clone());
        }
        false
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

    /// `getTypeFromVertex`.
    fn type_of(v: &Vertex) -> String {
        if v.img.is_some() {
            return "imageSquare".into();
        }
        if v.icon.is_some() {
            return match v.form.as_ref() {
                Some(YamlValue::String(f)) if f == "circle" => "iconCircle",
                Some(YamlValue::String(f)) if f == "square" => "iconSquare",
                Some(YamlValue::String(f)) if f == "rounded" => "iconRounded",
                _ => "icon",
            }
            .into();
        }
        match v.kind.as_deref() {
            None | Some("square") => "squareRect".into(),
            Some("round") => "roundedRect".into(),
            Some(k) => k.into(),
        }
    }

    /// `getData`, with the model's other parts.
    #[allow(clippy::too_many_lines)]
    pub fn into_model(self, title: String) -> SwimlaneModel {
        let subs = &self.sub_graphs;
        let mut parent_db: HashMap<&str, &str> = HashMap::new();
        let mut group_db: HashSet<&str> = HashSet::new();
        let mut sg_parent: HashMap<&str, &str> = HashMap::new();
        for sg in subs {
            for child in &sg.nodes {
                if self.sub_graph_lookup.contains_key(child) {
                    sg_parent.insert(child, &sg.id);
                }
            }
        }
        // Colour slots: declaration order, depth first.
        let mut children: HashMap<&str, Vec<&str>> = HashMap::new();
        for sg in subs {
            if let Some(&p) = sg_parent.get(sg.id.as_str()) {
                children.entry(p).or_default().push(&sg.id);
            }
        }
        let mut declaration: HashMap<&str, usize> = HashMap::new();
        for sg in subs {
            if sg_parent.contains_key(sg.id.as_str()) {
                continue;
            }
            let mut stack = vec![sg.id.as_str()];
            while let Some(id) = stack.pop() {
                if declaration.contains_key(id) {
                    continue;
                }
                let n = declaration.len();
                declaration.insert(id, n);
                if let Some(c) = children.get(id) {
                    stack.extend(c.iter().rev());
                }
            }
        }
        let collapsed_set: HashSet<&str> = subs
            .iter()
            .filter(|sg| {
                sg.metadata
                    .as_ref()
                    .and_then(|m| get(m, "view"))
                    .is_some_and(|v| *v == YamlValue::String("collapsed".into()))
            })
            .map(|sg| sg.id.as_str())
            .collect();
        let collapsed = |id: &str| collapsed_set.contains(id);
        let mut hidden: HashSet<&str> = HashSet::new();
        let mut collapsed_into: HashMap<&str, &str> = HashMap::new();
        for sg in subs {
            let Some(ancestor) = outermost_collapsed(&sg.id, &sg_parent, &collapsed_set) else {
                continue;
            };
            if sg.id != ancestor {
                hidden.insert(&sg.id);
                collapsed_into.insert(&sg.id, ancestor);
            }
            for child in &sg.nodes {
                if child == ancestor {
                    continue;
                }
                hidden.insert(child);
                collapsed_into.insert(child, ancestor);
            }
        }
        for sg in subs.iter().rev() {
            if hidden.contains(sg.id.as_str()) {
                continue;
            }
            if !sg.nodes.is_empty() {
                group_db.insert(&sg.id);
            }
            for id in &sg.nodes {
                parent_db.insert(id, &sg.id);
            }
        }
        let mut nodes: Vec<NodeData> = Vec::new();
        for sg in subs.iter().rev() {
            if hidden.contains(sg.id.as_str()) {
                continue;
            }
            let is_collapsed = collapsed(&sg.id);
            nodes.push(NodeData {
                id: sg.id.clone(),
                label: sg.title.clone(),
                label_type: sg.label_type,
                parent_id: parent_db.get(sg.id.as_str()).map(|s| (*s).to_owned()),
                padding: 8.0,
                css_compiled_styles: self.compiled_styles(sg.classes.iter().map(String::as_str)),
                css_classes: sg.classes.join(" "),
                shape: if is_collapsed {
                    "collapsedGroup"
                } else {
                    "rect"
                }
                .into(),
                dir: sg.dir.clone(),
                is_group: !is_collapsed,
                color_index: declaration.get(sg.id.as_str()).copied(),
                metadata: if is_collapsed {
                    None
                } else {
                    sg.metadata.clone()
                },
                ..NodeData::default()
            });
        }
        let padding = if self.config.padding == 0.0 || self.config.padding.is_nan() {
            8.0
        } else {
            self.config.padding
        };
        for v in &self.vertices {
            if hidden.contains(v.id.as_str()) {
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
                parent_id: parent_db.get(v.id.as_str()).map(|s| (*s).to_owned()),
                padding,
                css_styles: Some(v.styles.clone()),
                css_compiled_styles: self.compiled_styles(
                    ["default", "node"]
                        .into_iter()
                        .chain(v.classes.iter().map(String::as_str)),
                ),
                css_classes: format!("default {}", v.classes.join(" ")),
                dir: v.dir.clone(),
                dom_id: Some(v.dom_id.clone()),
                link: v.link.clone(),
                link_target: v.link_target.clone(),
                tooltip: self.tooltips.get(&v.id).cloned(),
                icon: v.icon.clone(),
                pos: v.pos.clone(),
                img: v.img.clone(),
                asset_width: v.asset_width,
                asset_height: v.asset_height,
                constraint: v.constraint.clone(),
                is_group,
                shape: if is_group {
                    "rect".into()
                } else {
                    Self::type_of(v)
                },
                min_width: (!is_group).then_some(self.config.min_node_width),
                ..NodeData::default()
            });
        }
        let step_count = self.edges.iter().filter_map(|e| e.step).fold(0.0, f64::max);
        let step_duration =
            if self.config.step_duration.is_finite() && self.config.step_duration > 0.0 {
                self.config.step_duration
            } else {
                1.0
            };
        let mut edges = Vec::new();
        for raw in &self.edges {
            let (mut start_arrow, mut end_arrow) = ("none".to_owned(), "arrow_point".to_owned());
            match raw.kind.as_deref() {
                Some(t @ ("arrow_point" | "arrow_circle" | "arrow_cross")) => end_arrow = t.into(),
                Some(t @ ("double_arrow_point" | "double_arrow_circle" | "double_arrow_cross")) => {
                    start_arrow = t.replacen("double_", "", 1);
                    end_arrow.clone_from(&start_arrow);
                }
                _ => {}
            }
            let start = collapsed_into
                .get(raw.start.as_str())
                .copied()
                .unwrap_or(&raw.start);
            let end = collapsed_into
                .get(raw.end.as_str())
                .copied()
                .unwrap_or(&raw.end);
            if start == end
                && (collapsed_into.contains_key(raw.start.as_str())
                    || collapsed_into.contains_key(raw.end.as_str()))
            {
                continue;
            }
            let mut styles = self.default_style.clone().unwrap_or_default();
            if let Some(s) = &raw.style {
                styles.extend(s.iter().cloned());
            }
            let invisible = raw.stroke.as_deref() == Some("invisible");
            let open = invisible || raw.kind.as_deref() == Some("arrow_open");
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
                start: start.to_owned(),
                end: end.to_owned(),
                kind: raw.kind.clone().unwrap_or_else(|| "normal".into()),
                label: raw.text.clone(),
                label_type: raw.label_type,
                labelpos: "c".into(),
                thickness: raw.stroke.clone(),
                minlen: raw.length,
                classes: if invisible {
                    String::new()
                } else {
                    "edge-thickness-normal edge-pattern-solid flowchart-link".into()
                },
                arrow_type_start: if open { "none".into() } else { start_arrow },
                arrow_type_end: if open { "none".into() } else { end_arrow },
                arrowhead_style: "fill: #333".into(),
                css_compiled_styles: self.compiled_styles(raw.classes.iter().map(String::as_str)),
                label_style: styles.clone(),
                style: styles,
                pattern: raw.stroke.clone(),
                animate: raw.animate.clone(),
                animation: raw.animation.clone(),
                step: raw.step,
                step_count: raw.step.map(|_| step_count),
                step_duration: raw.step.map(|_| step_duration),
                show_step_number: raw.step.and(self.config.step_numbers.then_some(true)),
                curve,
            });
        }
        SwimlaneModel {
            data: SwimlaneData {
                nodes,
                edges,
                other: Other {
                    dropped_sub_graph_members: self.dropped.clone(),
                },
            },
            direction: self.direction.clone().unwrap_or_default(),
            acc_title: self.acc_title.clone(),
            acc_descr: self.acc_descr.clone(),
            title,
        }
    }
}

/// `outermostCollapsed`: the outermost collapsed subgraph `id` is in (or is).
fn outermost_collapsed<'a>(
    id: &'a str,
    parent: &HashMap<&'a str, &'a str>,
    collapsed: &HashSet<&str>,
) -> Option<&'a str> {
    let mut result = None;
    let mut seen = HashSet::new();
    let mut current = Some(id);
    while let Some(c) = current {
        if !seen.insert(c) {
            break;
        }
        if collapsed.contains(c) {
            result = Some(c);
        }
        current = parent.get(c).copied();
    }
    result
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

/// `toLowerCase` (Unicode default case mapping, as Rust's).
fn js_lower(s: &str) -> String {
    s.to_lowercase()
}

/// `s.substring(a, b)` in UTF-16 units.
fn js_substring(s: &str, a: usize, b: usize) -> String {
    let units: Vec<u16> = s.encode_utf16().collect();
    let (a, b) = (a.min(units.len()), b.min(units.len()));
    let (a, b) = if a > b { (b, a) } else { (a, b) };
    String::from_utf16_lossy(&units[a..b])
}
