// Ported from @mermaid-js/diagram-wardley 13.0.0-beta.5, `src/parser/normalise.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Builds the model from the statements as v12's `populateDb` did: anchors, then components,
//! notes, pipelines, links, trends, annotations and (de)accelerators, recording v12's thrown
//! errors as error diagnostics and the warnings about what is not drawn (one per kind, at its
//! first place in the text).

use std::collections::{HashMap, HashSet};

use naiad_core::Severity;
use naiad_core::jsnum::to_string as js_string;

use crate::convert::to_percent;
use crate::model::{
    Accelerator, Annotation, Drawn, Evolution, Flow, Link, Node, NodeClass, Note, Pipeline, Placed,
    Size, Trend, WardleyModel,
};
use crate::parser::{Child, Found, Num, Parsed, Span, Statement, ast_name, child_id};

/// A coordinate in (1, 2), read as a percentage although it looks like a fraction.
pub const WARDLEY_COORDINATE_AMBIGUOUS: &str = "WARDLEY_COORDINATE_AMBIGUOUS";
/// An `evolve` naming no node; v12 skipped it.
pub const WARDLEY_UNKNOWN_TARGET: &str = "WARDLEY_UNKNOWN_TARGET";
/// A link that is not drawn: an end names no node, it links a node to itself, or its ends are
/// at the same place.
pub const WARDLEY_LINK_DROPPED: &str = "WARDLEY_LINK_DROPPED";
/// An `evolve` naming a pipeline component by its name; v12 skipped it (D745).
pub const WARDLEY_EVOLVE_PIPELINE_COMPONENT: &str = "WARDLEY_EVOLVE_PIPELINE_COMPONENT";
/// A second `pipeline` for a parent, which replaces the first one's components.
pub const WARDLEY_PIPELINE_REPLACED: &str = "WARDLEY_PIPELINE_REPLACED";

/// v12's builder node table: nodes by id in first-insertion order, a later add merging into
/// the earlier one.
#[derive(Default)]
struct Nodes {
    list: Vec<Node>,
    by_id: HashMap<String, usize>,
    /// Label → the first node id with that label, built on the first resolve after an add.
    by_label: Option<HashMap<String, usize>>,
}

/// What an add sets.
struct Add {
    id: String,
    label: String,
    drawn: Drawn,
    x: f64,
    y: f64,
    class: NodeClass,
    label_offset: Option<(f64, f64)>,
    inertia: bool,
    strategy: Option<String>,
}

impl Nodes {
    /// v12 `addNode`: the new node's keys win, except that the class and label offsets fall
    /// back to the existing node's; the node keeps its place.
    fn add(&mut self, a: Add) {
        let (ox, oy) = (a.label_offset.map(|o| o.0), a.label_offset.map(|o| o.1));
        match self.by_id.get(&a.id) {
            Some(&k) => {
                let n = &mut self.list[k];
                n.label = a.label;
                n.drawn = a.drawn;
                n.x = a.x;
                n.y = a.y;
                n.class = a.class;
                n.label_offset_x = ox.or(n.label_offset_x);
                n.label_offset_y = oy.or(n.label_offset_y);
                n.inertia = a.inertia;
                n.source_strategy = a.strategy;
            }
            None => {
                self.by_id.insert(a.id.clone(), self.list.len());
                self.list.push(Node {
                    ast_id: ast_name("node", &a.id),
                    id: a.id,
                    label: a.label,
                    drawn: a.drawn,
                    x: a.x,
                    y: a.y,
                    class: a.class,
                    label_offset_x: ox,
                    label_offset_y: oy,
                    inertia: a.inertia,
                    source_strategy: a.strategy,
                    in_pipeline: false,
                    is_pipeline_parent: false,
                });
            }
        }
        self.by_label = None;
    }

    fn get(&self, id: &str) -> Option<&Node> {
        self.by_id.get(id).map(|&k| &self.list[k])
    }

    fn get_mut(&mut self, id: &str) -> Option<&mut Node> {
        self.by_id.get(id).map(|&k| &mut self.list[k])
    }

    fn has(&self, id: &str) -> bool {
        self.by_id.contains_key(id)
    }

    /// v12 `resolveNodeId`: the id if a node has it, else the first node with that label, else
    /// the name.
    fn resolve(&mut self, name: &str) -> String {
        if self.by_id.contains_key(name) {
            return name.to_owned();
        }
        let list = &self.list;
        let index = self.by_label.get_or_insert_with(|| {
            let mut index = HashMap::new();
            for (k, n) in list.iter().enumerate() {
                index.entry(n.label.clone()).or_insert(k);
            }
            index
        });
        index
            .get(name)
            .map_or_else(|| name.to_owned(), |&k| self.list[k].id.clone())
    }
}

/// v12 `getFlowFromPort`.
fn port_flow(port: Option<&str>) -> Option<Flow> {
    match port? {
        "+<>" => Some(Flow::Bidirectional),
        "+<" => Some(Flow::Backward),
        "+>" => Some(Flow::Forward),
        _ => None,
    }
}

/// v12 `extractFlowFromArrow`: the label of a `+'…'` arrow, and its flow from the `<>`, `<`
/// or `>` anywhere in the arrow.
pub(crate) fn arrow_flow(arrow: Option<&str>) -> (Option<Flow>, Option<String>) {
    let Some(arrow) = arrow.filter(|a| a.starts_with('+')) else {
        return (None, None);
    };
    let label = if arrow[1..].starts_with('\'') {
        arrow[2..].find('\'').map(|q| arrow[2..2 + q].to_owned())
    } else {
        None
    };
    let flow = if arrow.contains("<>") {
        Some(Flow::Bidirectional)
    } else if arrow.contains('<') {
        Some(Flow::Backward)
    } else if arrow.contains('>') {
        Some(Flow::Forward)
    } else {
        None
    };
    (flow, label)
}

/// A place where a warning applies.
struct Place {
    message: String,
    range: Span,
}

struct Populate<'a> {
    diagnostics: &'a mut Vec<Found>,
    nodes: Nodes,
    /// A pipeline component's name → its first pipeline's parent, for the D745 warning.
    child_of: HashMap<String, String>,
    /// The places of each warning, by code in the order first raised.
    raised: Vec<(&'static str, Vec<Place>)>,
}

/// A pipeline while it is built.
struct Building {
    node_id: String,
    component_ids: Vec<String>,
    ast_id: String,
}

/// A link with what its warning names.
struct Read {
    link: Link,
    range: Span,
    from: String,
    to: String,
    /// The link as its warning quotes it.
    quoted: String,
}

/// `code`: `text` as inline code, fenced past its longest run of backticks.
fn in_code(text: &str) -> String {
    let mut longest = 0;
    let mut run = 0;
    for c in text.chars() {
        if c == '`' {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    let fence = "`".repeat(longest + 1);
    let pad = if text.starts_with('`') || text.ends_with('`') || text.is_empty() {
        " "
    } else {
        ""
    };
    format!("{fence}{pad}{text}{pad}{fence}")
}

/// A name as the label rule reads it, its value trimmed as the stage label trims it.
fn trimmed(name: &Drawn) -> Drawn {
    if name.markdown {
        name.clone()
    } else {
        Drawn::plain(naiad_core::preprocess::js_trim(&name.text))
    }
}

/// A name's drawn text as written: a markdown string with its backticks again.
fn written(label: &Drawn) -> String {
    if label.markdown {
        format!("`{}`", label.text)
    } else {
        label.text.clone()
    }
}

/// A stage label as the label rule reads it: `<name> / <second name>` is a markdown string only
/// when both names are one; otherwise each name is drawn as written.
fn stage_label(s: &crate::parser::Stage) -> Drawn {
    let first = trimmed(&s.name.drawn);
    let Some(second) = &s.second else {
        return first;
    };
    let second = trimmed(&second.drawn);
    if first.markdown && second.markdown {
        return Drawn {
            text: format!("{} / {}", first.text, second.text),
            markdown: true,
        };
    }
    Drawn::plain(format!("{} / {}", written(&first), written(&second)))
}

/// The model of the parsed statements, as v12 populated its builder.
pub(crate) fn normalise(parsed: Parsed, diagnostics: &mut Vec<Found>) -> WardleyModel {
    let mut p = Populate {
        diagnostics,
        nodes: Nodes::default(),
        child_of: HashMap::new(),
        raised: Vec::new(),
    };
    p.run(parsed)
}

impl Populate<'_> {
    fn run(&mut self, parsed: Parsed) -> WardleyModel {
        let all = &parsed.statements;
        let mut size = None;
        let mut evolution = None;
        for s in all {
            match s {
                Statement::Size { id, width, height } => {
                    size = Some(Size {
                        width: width.value,
                        height: height.value,
                        ast_id: id.clone(),
                    });
                }
                Statement::Evolution { id, stages } => {
                    let names = stages
                        .iter()
                        .map(|s| match &s.second {
                            Some(second) => format!(
                                "{} / {}",
                                naiad_core::preprocess::js_trim(&s.name.value),
                                naiad_core::preprocess::js_trim(&second.value)
                            ),
                            None => naiad_core::preprocess::js_trim(&s.name.value).to_owned(),
                        })
                        .collect();
                    evolution = Some(Evolution {
                        stages: names,
                        drawn: stages.iter().map(stage_label).collect(),
                        boundaries: stages
                            .iter()
                            .filter_map(|s| s.boundary.map(|b| b.value))
                            .collect(),
                        ast_id: id.clone(),
                    });
                }
                _ => {}
            }
        }
        for s in all {
            if let Statement::Anchor {
                name,
                visibility,
                evolution,
                ..
            } = s
            {
                let (x, y) = self.at(
                    *visibility,
                    *evolution,
                    &format!("Anchor \"{}\"", name.value),
                );
                self.nodes.add(Add {
                    id: name.value.clone(),
                    label: name.value.clone(),
                    drawn: name.drawn.clone(),
                    x,
                    y,
                    class: NodeClass::Anchor,
                    label_offset: None,
                    inertia: false,
                    strategy: None,
                });
            }
        }
        for s in all {
            if let Statement::Component {
                name,
                visibility,
                evolution,
                label,
                strategy,
                inertia,
                ..
            } = s
            {
                let (x, y) = self.at(
                    *visibility,
                    *evolution,
                    &format!("Component \"{}\"", name.value),
                );
                self.nodes.add(Add {
                    id: name.value.clone(),
                    label: name.value.clone(),
                    drawn: name.drawn.clone(),
                    x,
                    y,
                    class: NodeClass::Component,
                    label_offset: *label,
                    inertia: *inertia,
                    strategy: strategy.clone(),
                });
            }
        }
        let mut notes = Vec::new();
        for s in all {
            if let Statement::Note {
                id,
                text,
                drawn,
                visibility,
                evolution,
            } = s
            {
                let (x, y) = self.at(*visibility, *evolution, &format!("Note \"{text}\""));
                notes.push(Note {
                    text: text.clone(),
                    drawn: drawn.clone(),
                    x,
                    y,
                    ast_id: id.clone(),
                });
            }
        }
        let pipelines = self.pipelines(all);
        self.check(&parsed.orphans);
        let mut read = Vec::new();
        for s in all {
            if let Statement::Link {
                id,
                range,
                from,
                to,
                from_port,
                to_port,
                arrow,
                label,
                drawn_label,
                quoted,
            } = s
            {
                let arrow = arrow.as_deref();
                let dashed = arrow.is_some_and(|a| a.contains("-.->") || a.contains(".-."));
                let (arrow_flow, arrow_label) = arrow_flow(arrow);
                let flow = port_flow(from_port.as_deref())
                    .or_else(|| port_flow(to_port.as_deref()))
                    .or(arrow_flow);
                let label = arrow_label.or_else(|| label.clone());
                let drawn = label
                    .as_ref()
                    .map(|l| Drawn::plain(drawn_label.clone().unwrap_or_else(|| l.clone())));
                let link = Link {
                    source: self.nodes.resolve(&from.value),
                    target: self.nodes.resolve(&to.value),
                    dashed,
                    label,
                    drawn,
                    flow,
                    ast_id: id.clone(),
                };
                let quoted = if arrow.is_some() {
                    format!("{} -> {}", from.value, to.value)
                } else {
                    quoted.clone()
                };
                read.push(Read {
                    link,
                    range: *range,
                    from: from.value.clone(),
                    to: to.value.clone(),
                    quoted,
                });
            }
        }
        let trends = self.trends(all);
        let annotations_box = all.iter().find_map(|s| match s {
            Statement::Annotations {
                id,
                visibility,
                evolution,
            } => Some((id, *visibility, *evolution)),
            _ => None,
        });
        let annotations_box = annotations_box.map(|(id, v, e)| {
            let (x, y) = self.at(v, e, "Annotations box");
            Placed {
                x,
                y,
                ast_id: id.clone(),
            }
        });
        let mut annotations = Vec::new();
        for s in all {
            if let Statement::Annotation {
                id,
                number,
                visibility,
                evolution,
                text,
                drawn,
            } = s
            {
                let (x, y) = self.at(
                    *visibility,
                    *evolution,
                    &format!("Annotation {}", js_string(number.value)),
                );
                annotations.push(Annotation {
                    number: number.value,
                    x,
                    y,
                    text: text.clone(),
                    drawn: drawn.clone(),
                    ast_id: id.clone(),
                });
            }
        }
        let mut accelerators = Vec::new();
        let mut deaccelerators = Vec::new();
        for s in all {
            if let Statement::Accelerator {
                id,
                deaccelerator,
                name,
                visibility,
                evolution,
            } = s
            {
                let context = if *deaccelerator {
                    "Deaccelerator"
                } else {
                    "Accelerator"
                };
                let (x, y) = self.at(
                    *visibility,
                    *evolution,
                    &format!("{context} \"{}\"", name.value),
                );
                let a = Accelerator {
                    name: name.value.clone(),
                    drawn: name.drawn.clone(),
                    x,
                    y,
                    ast_id: id.clone(),
                };
                if *deaccelerator {
                    deaccelerators.push(a);
                } else {
                    accelerators.push(a);
                }
            }
        }
        self.drops(&read, &pipelines);
        self.flush();
        // The last non-empty in-text title, else the front-matter one (D218), else none.
        let (title, drawn_title, title_ast_id) = if !parsed.title.is_empty() {
            (
                Some(parsed.title.clone()),
                Some(
                    parsed
                        .drawn_title
                        .clone()
                        .unwrap_or_else(|| Drawn::plain(parsed.title.clone())),
                ),
                parsed.title_ast_id.clone(),
            )
        } else {
            let fm = parsed.front_matter_title.filter(|t| !t.is_empty());
            (fm.clone(), fm.map(Drawn::plain), None)
        };
        WardleyModel {
            nodes: std::mem::take(&mut self.nodes.list),
            links: read.into_iter().map(|r| r.link).collect(),
            trends,
            pipelines,
            notes,
            annotations,
            annotations_box,
            accelerators,
            deaccelerators,
            evolution,
            size,
            acc_title: parsed.acc_title.clone(),
            acc_descr: parsed.acc_descr.clone(),
            title,
            drawn_title,
            title_ast_id,
            warnings: Vec::new(),
        }
    }

    // ---- values ---------------------------------------------------------------------------

    /// v12 `toPercent`: a fraction up to 1, else a percentage; above 100 an error (kept as
    /// 100).
    fn percent(&mut self, n: Num, context: &str) -> f64 {
        let (percent, fraction, in_range) = to_percent(n.value);
        let value = js_string(n.value);
        if !in_range {
            self.diagnostics.push((
                "WARDLEY_OUT_OF_RANGE",
                Severity::Error,
                format!(
                    "{context} must be between 0-1 (decimal) or 0-100 (percentage). Received: {value}"
                ),
                n.range,
            ));
            return percent;
        }
        if !fraction && n.value < 2.0 {
            self.raise(
                WARDLEY_COORDINATE_AMBIGUOUS,
                format!(
                    "`{value}` is read as {value} %, not as a fraction: only values up to 1 are fractions of the axis (`1.0` is 100 %). Write the fraction you meant, such as `0.5`, or a percentage of 2 or more."
                ),
                n.range,
            );
        }
        percent
    }

    /// v12 `toCoordinates`: `[visibility, evolution]` as `(x: evolution, y: visibility)`.
    fn at(&mut self, visibility: Num, evolution: Num, context: &str) -> (f64, f64) {
        let x = self.percent(evolution, &format!("{context} evolution"));
        let y = self.percent(visibility, &format!("{context} visibility"));
        (x, y)
    }

    // ---- categories -----------------------------------------------------------------------

    fn pipelines(&mut self, all: &[Statement]) -> Vec<Pipeline> {
        let mut by_parent: Vec<Building> = Vec::new();
        let mut index: HashMap<String, (usize, Span)> = HashMap::new();
        for s in all {
            let Statement::Pipeline {
                id,
                parent,
                children,
            } = s
            else {
                continue;
            };
            let name = &parent.value;
            let Some(parent_y) = self.nodes.get(name).map(|n| n.y) else {
                self.diagnostics.push((
                    "WARDLEY_UNKNOWN_PARENT",
                    Severity::Error,
                    format!(
                        "Pipeline \"{name}\" must reference an existing component with coordinates."
                    ),
                    parent.range,
                ));
                // v12 stopped here; the children's values are still checked.
                self.check(children);
                continue;
            };
            let target = match index.get(name) {
                Some(&(k, _)) => {
                    self.raise(
                        WARDLEY_PIPELINE_REPLACED,
                        format!(
                            "A second `pipeline {name}` replaces the first one's components, which stay on the map outside the pipeline. Write one `pipeline {name} {{ … }}` with all its components."
                        ),
                        parent.range,
                    );
                    by_parent[k].component_ids.clear();
                    by_parent[k].ast_id.clone_from(id);
                    k
                }
                None => {
                    index.insert(name.clone(), (by_parent.len(), parent.range));
                    by_parent.push(Building {
                        node_id: name.clone(),
                        component_ids: Vec::new(),
                        ast_id: id.clone(),
                    });
                    by_parent.len() - 1
                }
            };
            if let Some(n) = self.nodes.get_mut(name) {
                n.is_pipeline_parent = true;
            }
            for c in children {
                let cid = child_id(name, &c.name.value);
                self.child_of
                    .entry(c.name.value.clone())
                    .or_insert_with(|| name.clone());
                let x = self.percent(
                    c.evolution,
                    &format!("Pipeline component \"{}\" evolution", c.name.value),
                );
                self.nodes.add(Add {
                    id: cid.clone(),
                    label: c.name.value.clone(),
                    drawn: c.name.drawn.clone(),
                    x,
                    y: parent_y,
                    class: NodeClass::PipelineComponent,
                    label_offset: c.label,
                    inertia: false,
                    strategy: None,
                });
                if let Some(n) = self.nodes.get_mut(&cid) {
                    n.in_pipeline = true;
                }
                by_parent[target].component_ids.push(cid);
            }
        }
        by_parent
            .into_iter()
            .map(|b| Pipeline {
                node_id: b.node_id,
                component_ids: b.component_ids,
                ast_id: b.ast_id,
            })
            .collect()
    }

    /// Range checks of pipeline components that add no node.
    fn check(&mut self, children: &[Child]) {
        for c in children {
            self.percent(
                c.evolution,
                &format!("Pipeline component \"{}\" evolution", c.name.value),
            );
        }
    }

    fn trends(&mut self, all: &[Statement]) -> Vec<Trend> {
        let mut out: Vec<Trend> = Vec::new();
        // Each node's trend, by its index in `out` (upstream's `byNode` map).
        let mut by_node: HashMap<String, usize> = HashMap::new();
        for s in all {
            let Statement::Evolve { id, name, target } = s else {
                continue;
            };
            let name = &name.value;
            let Some(node_y) = self.nodes.get(name).map(|n| n.y) else {
                let range = match s {
                    Statement::Evolve { name, .. } => name.range,
                    _ => (0, 0),
                };
                // D745: a pipeline component's name gets its own warning, as it names a
                // component that exists (v12 found a child by its id only).
                match self.child_of.get(name).cloned() {
                    None => self.raise(
                        WARDLEY_UNKNOWN_TARGET,
                        format!(
                            "`evolve {name}` names no anchor or component, so it draws nothing. Name a component by its name as written."
                        ),
                        range,
                    ),
                    Some(parent) => self.raise(
                        WARDLEY_EVOLVE_PIPELINE_COMPONENT,
                        format!(
                            "`{name}` is a pipeline component of `{parent}`; it can't evolve by its name. Use its id `{}`.",
                            child_id(&parent, name)
                        ),
                        range,
                    ),
                }
                continue;
            };
            let target_x = self.percent(*target, &format!("Evolve target for \"{name}\""));
            let trend = Trend {
                node_id: name.clone(),
                target_x,
                target_y: node_y,
                ast_id: id.clone(),
            };
            match by_node.get(name) {
                Some(&i) => out[i] = trend,
                None => {
                    by_node.insert(name.clone(), out.len());
                    out.push(trend);
                }
            }
        }
        out
    }

    // ---- warnings -------------------------------------------------------------------------

    /// A link not drawn because an end names no node, because it links a node to itself, or
    /// because its ends are at the same place. Parents whose pipeline moves them are left out
    /// of the last: their place is the layout's.
    fn drops(&mut self, links: &[Read], pipelines: &[Pipeline]) {
        let moved: HashSet<&str> = pipelines
            .iter()
            .filter(|p| !p.component_ids.is_empty())
            .map(|p| p.node_id.as_str())
            .collect();
        // Each parent's children, from its first pipeline.
        let mut children: HashMap<&str, HashSet<&str>> = HashMap::new();
        for p in pipelines {
            children
                .entry(p.node_id.as_str())
                .or_insert_with(|| p.component_ids.iter().map(String::as_str).collect());
        }
        let child_of = |b: &str, a: &str| children.get(b).is_some_and(|c| c.contains(a));
        for r in links {
            let (from, to, link) = (&r.from, &r.to, &r.link);
            let mut unknown = Vec::new();
            if !self.nodes.has(&link.source) {
                unknown.push(in_code(from));
            }
            if !self.nodes.has(&link.target) && to != from {
                unknown.push(in_code(to));
            }
            let why = if !unknown.is_empty() {
                let verb = if unknown.len() > 1 { "name" } else { "names" };
                Some(format!(
                    "{} {verb} no anchor or component",
                    unknown.join(" and ")
                ))
            } else if link.source == link.target {
                Some(format!("it links {} to itself", in_code(from)))
            } else {
                let together = match (self.nodes.get(&link.source), self.nodes.get(&link.target)) {
                    (Some(s), Some(t)) => {
                        !moved.contains(&link.source.as_str())
                            && !moved.contains(&link.target.as_str())
                            && !child_of(&link.target, &link.source)
                            && s.x == t.x
                            && s.y == t.y
                    }
                    _ => false,
                };
                together.then(|| {
                    format!(
                        "{} and {} are at the same place",
                        in_code(from),
                        in_code(to)
                    )
                })
            };
            let Some(why) = why else {
                continue;
            };
            self.raise(
                WARDLEY_LINK_DROPPED,
                format!("The link {} is not drawn: {why}.", in_code(&r.quoted)),
                r.range,
            );
        }
    }

    /// Records a place for the warning of `code`.
    fn raise(&mut self, code: &'static str, message: String, range: Span) {
        let place = Place { message, range };
        match self.raised.iter_mut().find(|(c, _)| *c == code) {
            Some((_, list)) => list.push(place),
            None => self.raised.push((code, vec![place])),
        }
    }

    /// One warning per kind, at its first place in the text.
    fn flush(&mut self) {
        for (code, list) in std::mem::take(&mut self.raised) {
            let Some(first) = list.into_iter().min_by_key(|p| p.range.0) else {
                continue;
            };
            self.diagnostics
                .push((code, Severity::Warning, first.message, first.range));
        }
    }
}
