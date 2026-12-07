// Ported from @mermaid-js/diagram-wardley 13.0.0-beta.5, `src/model.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The Wardley map model, as v12's builder held it: nodes in first-insertion order, the links,
//! trends, pipelines, notes, annotations and (de)accelerators. Coordinates are percentages
//! (0–100) of the axes: `x` the evolution, `y` the visibility.

use serde_json::{Map, Value, json};

/// A text as the label rule reads it where it is drawn (#1368): its text, and whether it is a
/// quoted markdown string (then without its backticks).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Drawn {
    /// The text.
    pub text: String,
    /// A quoted markdown string.
    pub markdown: bool,
}

impl Drawn {
    /// Plain text.
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            markdown: false,
        }
    }

    fn to_json(&self) -> Value {
        if self.markdown {
            json!({"text": self.text, "markdown": true})
        } else {
            json!({"text": self.text})
        }
    }
}

/// What a node is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeClass {
    /// An `anchor`: a user need, drawn as its bold label.
    Anchor,
    /// A `component`.
    Component,
    /// A component inside a `pipeline { … }`.
    PipelineComponent,
}

impl NodeClass {
    /// Its name in the model and in the SVG classes.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Anchor => "anchor",
            Self::Component => "component",
            Self::PipelineComponent => "pipeline-component",
        }
    }
}

/// An anchor or a component.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// Its id: the name, or `<parent>_<name>` in a pipeline.
    pub id: String,
    /// The name as drawn.
    pub label: String,
    /// Its label as the label rule reads it.
    pub drawn: Drawn,
    /// The evolution, in percent.
    pub x: f64,
    /// The visibility, in percent.
    pub y: f64,
    /// What it is.
    pub class: NodeClass,
    /// `label [x, y]`: where its label goes, in px from the node.
    pub label_offset_x: Option<f64>,
    /// `label [x, y]`'s y.
    pub label_offset_y: Option<f64>,
    /// `inertia`.
    pub inertia: bool,
    /// `(build)`, `(buy)`, `(outsource)` or `(market)`.
    pub source_strategy: Option<String>,
    /// A component of a pipeline.
    pub in_pipeline: bool,
    /// The parent of a pipeline.
    pub is_pipeline_parent: bool,
    /// The AST id, `node:<id>`.
    pub ast_id: String,
}

/// Which way a link flows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    /// `+>`: an arrowhead at the target.
    Forward,
    /// `+<`: at the source.
    Backward,
    /// `+<>`: at both ends.
    Bidirectional,
}

impl Flow {
    fn as_str(self) -> &'static str {
        match self {
            Self::Forward => "forward",
            Self::Backward => "backward",
            Self::Bidirectional => "bidirectional",
        }
    }
}

/// A link between two nodes.
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    /// The source node's id (or the name, when it names none).
    pub source: String,
    /// The target's.
    pub target: String,
    /// `-.->`.
    pub dashed: bool,
    /// The `; label` or `+'label'>`.
    pub label: Option<String>,
    /// Its label as the label rule reads it, when it has one.
    pub drawn: Option<Drawn>,
    /// Its flow.
    pub flow: Option<Flow>,
    /// The AST id.
    pub ast_id: String,
}

/// An `evolve`.
#[derive(Debug, Clone, PartialEq)]
pub struct Trend {
    /// The node.
    pub node_id: String,
    /// Where it evolves to, in percent.
    pub target_x: f64,
    /// The node's visibility.
    pub target_y: f64,
    /// The AST id.
    pub ast_id: String,
}

/// A `pipeline`.
#[derive(Debug, Clone, PartialEq)]
pub struct Pipeline {
    /// The parent node.
    pub node_id: String,
    /// Its components' node ids.
    pub component_ids: Vec<String>,
    /// The AST id (the last block's).
    pub ast_id: String,
}

/// A `note`.
#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    /// The text.
    pub text: String,
    /// Its text as the label rule reads it.
    pub drawn: Drawn,
    /// The evolution.
    pub x: f64,
    /// The visibility.
    pub y: f64,
    /// The AST id.
    pub ast_id: String,
}

/// An `annotation`.
#[derive(Debug, Clone, PartialEq)]
pub struct Annotation {
    /// Its number.
    pub number: f64,
    /// The evolution.
    pub x: f64,
    /// The visibility.
    pub y: f64,
    /// The text.
    pub text: String,
    /// Its text as the label rule reads it.
    pub drawn: Drawn,
    /// The AST id.
    pub ast_id: String,
}

/// A point with an AST id: the `annotations` box.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    /// The evolution.
    pub x: f64,
    /// The visibility.
    pub y: f64,
    /// The AST id.
    pub ast_id: String,
}

/// An `accelerator` or a `deaccelerator`.
#[derive(Debug, Clone, PartialEq)]
pub struct Accelerator {
    /// Its name.
    pub name: String,
    /// Its name as the label rule reads it.
    pub drawn: Drawn,
    /// The evolution.
    pub x: f64,
    /// The visibility.
    pub y: f64,
    /// The AST id.
    pub ast_id: String,
}

/// The `evolution` stages.
#[derive(Debug, Clone, PartialEq)]
pub struct Evolution {
    /// The stage names (`A / B` for a dual name).
    pub stages: Vec<String>,
    /// The stage labels as the label rule reads them.
    pub drawn: Vec<Drawn>,
    /// The `@` boundaries given.
    pub boundaries: Vec<f64>,
    /// The AST id.
    pub ast_id: String,
}

/// A `size [w, h]`.
#[derive(Debug, Clone, PartialEq)]
pub struct Size {
    /// The width.
    pub width: f64,
    /// The height.
    pub height: f64,
    /// The AST id.
    pub ast_id: String,
}

/// A parsed Wardley map.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WardleyModel {
    /// The nodes, in first-insertion order.
    pub nodes: Vec<Node>,
    /// The links.
    pub links: Vec<Link>,
    /// The trends, one per node.
    pub trends: Vec<Trend>,
    /// The pipelines, one per parent.
    pub pipelines: Vec<Pipeline>,
    /// The notes.
    pub notes: Vec<Note>,
    /// The annotations.
    pub annotations: Vec<Annotation>,
    /// The `annotations` box.
    pub annotations_box: Option<Placed>,
    /// The accelerators.
    pub accelerators: Vec<Accelerator>,
    /// The deaccelerators.
    pub deaccelerators: Vec<Accelerator>,
    /// The stages.
    pub evolution: Option<Evolution>,
    /// The `size`.
    pub size: Option<Size>,
    /// The accessible title.
    pub acc_title: String,
    /// The accessible description.
    pub acc_descr: String,
    /// The title (the text's, else the front matter's).
    pub title: Option<String>,
    /// The title as the label rule reads it.
    pub drawn_title: Option<Drawn>,
    /// The AST id of the `title` statement.
    pub title_ast_id: Option<String>,
    /// The codes of the parse's warnings.
    pub warnings: Vec<String>,
}

fn with(mut o: Map<String, Value>, key: &str, v: Option<Value>) -> Map<String, Value> {
    if let Some(v) = v {
        o.insert(key.into(), v);
    }
    o
}

impl WardleyModel {
    /// The model as upstream's JSON (without its warnings), for the parse fixtures.
    pub fn to_json(&self) -> Value {
        let nodes: Vec<Value> = self
            .nodes
            .iter()
            .map(|n| {
                let o = json!({
                    "id": n.id, "label": n.label, "drawn": n.drawn.to_json(), "x": n.x, "y": n.y,
                    "className": n.class.as_str(), "inertia": n.inertia,
                    "inPipeline": n.in_pipeline, "isPipelineParent": n.is_pipeline_parent,
                    "astId": n.ast_id,
                });
                let Value::Object(o) = o else { unreachable!() };
                let o = with(o, "labelOffsetX", n.label_offset_x.map(Value::from));
                let o = with(o, "labelOffsetY", n.label_offset_y.map(Value::from));
                Value::Object(with(
                    o,
                    "sourceStrategy",
                    n.source_strategy.clone().map(Value::from),
                ))
            })
            .collect();
        let links: Vec<Value> = self
            .links
            .iter()
            .map(|l| {
                let o = json!({"source": l.source, "target": l.target, "dashed": l.dashed, "astId": l.ast_id});
                let Value::Object(o) = o else { unreachable!() };
                let o = with(o, "label", l.label.clone().map(Value::from));
                let o = with(o, "drawn", l.drawn.as_ref().map(Drawn::to_json));
                Value::Object(with(o, "flow", l.flow.map(|f| f.as_str().into())))
            })
            .collect();
        let placed = |x: f64, y: f64, id: &str| json!({"x": x, "y": y, "astId": id});
        let accel = |a: &Accelerator| json!({"name": a.name, "drawn": a.drawn.to_json(), "x": a.x, "y": a.y, "astId": a.ast_id});
        let mut o = json!({
            "nodes": nodes,
            "links": links,
            "trends": self.trends.iter().map(|t| json!({"nodeId": t.node_id, "targetX": t.target_x, "targetY": t.target_y, "astId": t.ast_id})).collect::<Vec<_>>(),
            "pipelines": self.pipelines.iter().map(|p| json!({"nodeId": p.node_id, "componentIds": p.component_ids, "astId": p.ast_id})).collect::<Vec<_>>(),
            "notes": self.notes.iter().map(|n| json!({"text": n.text, "drawn": n.drawn.to_json(), "x": n.x, "y": n.y, "astId": n.ast_id})).collect::<Vec<_>>(),
            "annotations": self.annotations.iter().map(|a| json!({"number": a.number, "x": a.x, "y": a.y, "text": a.text, "drawn": a.drawn.to_json(), "astId": a.ast_id})).collect::<Vec<_>>(),
            "accelerators": self.accelerators.iter().map(accel).collect::<Vec<_>>(),
            "deaccelerators": self.deaccelerators.iter().map(accel).collect::<Vec<_>>(),
            "accTitle": self.acc_title,
            "accDescr": self.acc_descr,
        });
        let m = o.as_object_mut().expect("object");
        if let Some(b) = &self.annotations_box {
            m.insert("annotationsBox".into(), placed(b.x, b.y, &b.ast_id));
        }
        if let Some(e) = &self.evolution {
            m.insert(
                "evolution".into(),
                json!({"stages": e.stages, "drawn": e.drawn.iter().map(Drawn::to_json).collect::<Vec<_>>(), "boundaries": e.boundaries, "astId": e.ast_id}),
            );
        }
        if let Some(s) = &self.size {
            m.insert(
                "size".into(),
                json!({"width": s.width, "height": s.height, "astId": s.ast_id}),
            );
        }
        if let Some(t) = &self.title {
            m.insert("title".into(), t.clone().into());
        }
        if let Some(t) = &self.drawn_title {
            m.insert("drawnTitle".into(), t.to_json());
        }
        if let Some(t) = &self.title_ast_id {
            m.insert("titleAstId".into(), t.clone().into());
        }
        o
    }
}
