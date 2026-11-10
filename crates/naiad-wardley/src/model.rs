// Ported from mermaid 12.3.0, `src/diagrams/wardley/wardleyBuilder.ts` and `wardleyDb.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The parse model of a wardley map, as v12's builder holds it.

use std::collections::{BTreeSet, HashMap};

/// A component's sourcing strategy (`(build)`, `(buy)`, `(outsource)`, `(market)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strategy {
    /// `build`.
    Build,
    /// `buy`.
    Buy,
    /// `outsource`.
    Outsource,
    /// `market`.
    Market,
}

impl Strategy {
    /// The name as written in the source.
    pub fn as_str(self) -> &'static str {
        match self {
            Strategy::Build => "build",
            Strategy::Buy => "buy",
            Strategy::Outsource => "outsource",
            Strategy::Market => "market",
        }
    }

    /// The strategy a `STRATEGY` token names.
    pub fn parse(s: &str) -> Option<Strategy> {
        Some(match s {
            "build" => Strategy::Build,
            "buy" => Strategy::Buy,
            "outsource" => Strategy::Outsource,
            "market" => Strategy::Market,
            _ => return None,
        })
    }
}

/// Which way a link's flow arrows point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    /// An arrow at the target.
    Forward,
    /// An arrow at the source.
    Backward,
    /// Arrows at both ends.
    Bidirectional,
}

impl Flow {
    /// v12's name.
    pub fn as_str(self) -> &'static str {
        match self {
            Flow::Forward => "forward",
            Flow::Backward => "backward",
            Flow::Bidirectional => "bidirectional",
        }
    }
}

/// A node: an anchor, a component or a pipeline component.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// The id: the name, or `<parent>_<name>` for a pipeline component.
    pub id: String,
    /// The label.
    pub label: String,
    /// Evolution, 0 to 100.
    pub x: f64,
    /// Visibility, 0 to 100.
    pub y: f64,
    /// `anchor`, `component` or `pipeline-component`.
    pub class_name: Option<String>,
    /// The label's offset from the node, if the source sets one.
    pub label_offset_x: Option<f64>,
    /// The label's vertical offset, if the source sets one.
    pub label_offset_y: Option<f64>,
    /// Whether it is a component of a pipeline.
    pub in_pipeline: bool,
    /// Whether it heads a pipeline (drawn as a square).
    pub is_pipeline_parent: bool,
    /// Whether it has inertia.
    pub inertia: bool,
    /// Its sourcing strategy.
    pub source_strategy: Option<Strategy>,
}

/// A link between two nodes (or names that are not nodes; those are not drawn).
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    /// The source's id.
    pub source: String,
    /// The target's id.
    pub target: String,
    /// Whether it is dashed (`-.->`).
    pub dashed: bool,
    /// Its label.
    pub label: Option<String>,
    /// Its flow arrows.
    pub flow: Option<Flow>,
}

/// An `evolve` arrow.
#[derive(Debug, Clone, PartialEq)]
pub struct Trend {
    /// The node it starts at.
    pub node_id: String,
    /// The target evolution, 0 to 100.
    pub target_x: f64,
    /// The node's visibility.
    pub target_y: f64,
}

/// A pipeline: its parent and its components' ids.
#[derive(Debug, Clone, PartialEq)]
pub struct Pipeline {
    /// The parent node's id.
    pub node_id: String,
    /// The components' ids, in source order.
    pub component_ids: Vec<String>,
}

/// A numbered annotation.
#[derive(Debug, Clone, PartialEq)]
pub struct Annotation {
    /// Its number.
    pub number: f64,
    /// Where it is drawn, as (evolution, visibility).
    pub coordinates: Vec<(f64, f64)>,
    /// Its text in the annotations box.
    pub text: String,
}

/// A note, an accelerator or a deaccelerator: a text at a position.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    /// The text or name.
    pub text: String,
    /// Evolution, 0 to 100.
    pub x: f64,
    /// Visibility, 0 to 100.
    pub y: f64,
}

/// A wardley map, as v12's builder returns it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WardleyModel {
    /// The title (`title`, or the front matter's).
    pub title: String,
    /// The accessible title.
    pub acc_title: String,
    /// The accessible description.
    pub acc_descr: String,
    /// The nodes, in the order they were first declared.
    pub nodes: Vec<Node>,
    /// The links.
    pub links: Vec<Link>,
    /// The trends, one per node, in the order the node first evolved.
    pub trends: Vec<Trend>,
    /// The pipelines, one per parent.
    pub pipelines: Vec<Pipeline>,
    /// The annotations.
    pub annotations: Vec<Annotation>,
    /// The notes.
    pub notes: Vec<Placed>,
    /// The accelerators.
    pub accelerators: Vec<Placed>,
    /// The deaccelerators.
    pub deaccelerators: Vec<Placed>,
    /// Where the annotations box goes, as (evolution, visibility).
    pub annotations_box: Option<(f64, f64)>,
    /// The evolution stages' names, if the source sets them.
    pub stages: Option<Vec<String>>,
    /// The stages' boundaries (those that have one), with the stages.
    pub stage_boundaries: Option<Vec<f64>>,
    /// The size the source sets (`size [w, h]`).
    pub size: Option<(f64, f64)>,
}

/// What `addNode` takes.
pub(crate) struct NewNode {
    pub id: String,
    pub label: String,
    pub x: f64,
    pub y: f64,
    pub class_name: &'static str,
    pub label_offset_x: Option<f64>,
    pub label_offset_y: Option<f64>,
    pub inertia: bool,
    pub source_strategy: Option<Strategy>,
}

/// v12's `WardleyBuilder`, with indexes so lookups stay fast.
#[derive(Default)]
pub(crate) struct Builder {
    pub model: WardleyModel,
    by_id: HashMap<String, usize>,
    by_label: HashMap<String, BTreeSet<usize>>,
    trend_at: HashMap<String, usize>,
    pipeline_at: HashMap<String, usize>,
}

impl Builder {
    /// `addNode`: a node declared again keeps its place and its class and label offsets
    /// unless the new declaration sets them; the rest is replaced.
    pub fn add_node(&mut self, n: NewNode) {
        match self.by_id.get(&n.id) {
            Some(&i) => {
                let old = &mut self.model.nodes[i];
                if old.label != n.label {
                    if let Some(set) = self.by_label.get_mut(&old.label) {
                        set.remove(&i);
                    }
                    self.by_label.entry(n.label.clone()).or_default().insert(i);
                }
                old.label = n.label;
                old.x = n.x;
                old.y = n.y;
                old.class_name = Some(n.class_name.to_owned());
                old.label_offset_x = n.label_offset_x.or(old.label_offset_x);
                old.label_offset_y = n.label_offset_y.or(old.label_offset_y);
                old.inertia = n.inertia;
                old.source_strategy = n.source_strategy;
            }
            None => {
                let i = self.model.nodes.len();
                self.by_id.insert(n.id.clone(), i);
                self.by_label.entry(n.label.clone()).or_default().insert(i);
                self.model.nodes.push(Node {
                    id: n.id,
                    label: n.label,
                    x: n.x,
                    y: n.y,
                    class_name: Some(n.class_name.to_owned()),
                    label_offset_x: n.label_offset_x,
                    label_offset_y: n.label_offset_y,
                    in_pipeline: false,
                    is_pipeline_parent: false,
                    inertia: n.inertia,
                    source_strategy: n.source_strategy,
                });
            }
        }
    }

    /// `getNode`.
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.by_id.get(id).map(|&i| &self.model.nodes[i])
    }

    /// `resolveNodeId`: the id itself if a node has it, else the first node labelled so,
    /// else the name.
    pub fn resolve(&self, name: &str) -> String {
        if self.by_id.contains_key(name) {
            return name.to_owned();
        }
        match self.by_label.get(name).and_then(|s| s.first()) {
            Some(&i) => self.model.nodes[i].id.clone(),
            None => name.to_owned(),
        }
    }

    /// `addTrend`: one per node, a later one replacing it in place.
    pub fn add_trend(&mut self, t: Trend) {
        match self.trend_at.get(&t.node_id) {
            Some(&i) => self.model.trends[i] = t,
            None => {
                self.trend_at
                    .insert(t.node_id.clone(), self.model.trends.len());
                self.model.trends.push(t);
            }
        }
    }

    /// `startPipeline`: an empty pipeline (replacing one the node already heads).
    pub fn start_pipeline(&mut self, node_id: &str) {
        let p = Pipeline {
            node_id: node_id.to_owned(),
            component_ids: Vec::new(),
        };
        match self.pipeline_at.get(node_id) {
            Some(&i) => self.model.pipelines[i] = p,
            None => {
                self.pipeline_at
                    .insert(node_id.to_owned(), self.model.pipelines.len());
                self.model.pipelines.push(p);
            }
        }
        if let Some(&i) = self.by_id.get(node_id) {
            self.model.nodes[i].is_pipeline_parent = true;
        }
    }

    /// `addPipelineComponent`.
    pub fn add_pipeline_component(&mut self, parent: &str, id: &str) {
        if let Some(&i) = self.pipeline_at.get(parent) {
            self.model.pipelines[i].component_ids.push(id.to_owned());
        }
        if let Some(&i) = self.by_id.get(id) {
            self.model.nodes[i].in_pipeline = true;
        }
    }
}
