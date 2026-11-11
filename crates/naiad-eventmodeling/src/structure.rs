// Ported from @mermaid-js/diagram-eventmodeling 13.0.0-alpha.1, `src/structure.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The lanes, boxes and relations of an event model, as v12's DB placed them: three bands
//! (trigger, state, stream), each with its default lane and one lane per namespace (the first
//! part of a two-part name), and relations explicit (`->>`) or inferred from the frame order.

use std::collections::{HashMap, HashSet};

use crate::model::{EventModel, Frame};
use crate::parser::first_frame_at;

/// The band a frame's kind goes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Band {
    /// `ui` and `pcr`.
    Trigger,
    /// `cmd` and `rmo`.
    State,
    /// `evt`.
    Stream,
}

impl Band {
    /// Upstream's name for the band.
    pub fn name(self) -> &'static str {
        match self {
            Band::Trigger => "trigger",
            Band::State => "state",
            Band::Stream => "stream",
        }
    }

    /// The index of its default lane, its label, and a namespace lane's prefix.
    fn spec(self) -> (usize, &'static str, &'static str) {
        match self {
            Band::Trigger => (0, "UI/Automation", "UI/A: "),
            Band::State => (100, "Command/Read Model", "C/RM: "),
            Band::Stream => (200, "Events", "Stream: "),
        }
    }

    fn of(kind: &str) -> Band {
        match kind {
            "ui" | "pcr" => Band::Trigger,
            "cmd" | "rmo" => Band::State,
            _ => Band::Stream,
        }
    }
}

/// A lane.
#[derive(Debug, Clone, PartialEq)]
pub struct Lane {
    /// v12's swimlane index (0, 100, 200, or a namespace lane's after them).
    pub index: usize,
    /// Its label.
    pub label: String,
    /// Its band.
    pub band: Band,
    /// Its namespace, for a namespace lane.
    pub namespace: Option<String>,
}

/// A frame's box.
#[derive(Debug, Clone, PartialEq)]
pub struct StructBox {
    /// The frame's index.
    pub frame: usize,
    /// The lane's index in [`Structure::lanes`].
    pub lane: usize,
    /// The name without its namespace.
    pub name: String,
    /// The data shown.
    pub data: Option<String>,
}

/// A relation between two frames.
#[derive(Debug, Clone, PartialEq)]
pub struct StructRelation {
    /// Frame indices.
    pub source: usize,
    /// Frame indices.
    pub target: usize,
    /// Inferred from the frame order, not written.
    pub inferred: bool,
    /// The `data-id`.
    pub id: String,
    /// The `->>`'s AST id.
    pub ast_id: Option<String>,
}

/// The lanes, boxes and relations.
#[derive(Debug, Clone, PartialEq)]
pub struct Structure {
    /// In index order.
    pub lanes: Vec<Lane>,
    /// In frame order.
    pub boxes: Vec<StructBox>,
    /// In v12's order.
    pub relations: Vec<StructRelation>,
}

/// The lanes, boxes and relations of `model`.
pub fn event_model_structure(model: &EventModel) -> Structure {
    let frames = &model.frames;
    let mut lanes: Vec<Lane> = Vec::new();
    let mut by_key: HashMap<(Band, Option<String>), usize> = HashMap::new();
    let mut next: HashMap<Band, usize> = HashMap::new();
    let mut lane_of: Vec<usize> = Vec::with_capacity(frames.len());
    let mut first_data: HashMap<&str, &str> = HashMap::new();
    for d in &model.data_blocks {
        first_data.entry(&d.name).or_insert(&d.data.text);
    }
    let mut boxes = Vec::with_capacity(frames.len());
    for (frame, f) in frames.iter().enumerate() {
        let band = Band::of(f.kind);
        let parts: Vec<&str> = f.name.split('.').collect();
        let namespace = (parts.len() == 2).then(|| parts[0].to_owned());
        let key = (band, namespace.clone());
        let lane = match by_key.get(&key) {
            Some(&l) => l,
            None => {
                let (first, label, prefix) = band.spec();
                let lane = match &namespace {
                    None => Lane {
                        index: first,
                        label: label.to_owned(),
                        band,
                        namespace: None,
                    },
                    Some(ns) => {
                        let index = *next.get(&band).unwrap_or(&(first + 1));
                        next.insert(band, index + 1);
                        Lane {
                            index,
                            label: format!("{prefix}{ns}"),
                            band,
                            namespace: Some(ns.clone()),
                        }
                    }
                };
                lanes.push(lane);
                by_key.insert(key, lanes.len() - 1);
                lanes.len() - 1
            }
        };
        lane_of.push(lane);
        boxes.push(StructBox {
            frame,
            lane,
            name: if parts.len() == 2 {
                parts[1].to_owned()
            } else {
                f.name.clone()
            },
            data: content(f, &first_data),
        });
    }
    // Sorted by index (stable, as JavaScript's sort); boxes point at the sorted order.
    let mut order: Vec<usize> = (0..lanes.len()).collect();
    order.sort_by_key(|&k| lanes[k].index);
    let mut at = vec![0; lanes.len()];
    for (k, &l) in order.iter().enumerate() {
        at[l] = k;
    }
    let sorted: Vec<Lane> = order.iter().map(|&l| lanes[l].clone()).collect();
    for b in &mut boxes {
        b.lane = at[b.lane];
    }
    Structure {
        lanes: sorted,
        boxes,
        relations: relations(frames, &lane_of),
    }
}

/// The box's data: a defined reference wins over the inline data.
fn content(f: &Frame, first_data: &HashMap<&str, &str>) -> Option<String> {
    if let Some(r) = &f.data_ref
        && let Some(text) = first_data.get(r.as_str())
    {
        return Some((*text).to_owned());
    }
    f.data.as_ref().map(|d| d.text.clone())
}

/// v12's `decidePositionRelation`, frame by frame.
fn relations(frames: &[Frame], lane_of: &[usize]) -> Vec<StructRelation> {
    let mut out: Vec<(usize, usize, bool, Option<String>)> = Vec::new();
    let first_of = first_frame_at(frames);
    let mut run_start: Vec<usize> = Vec::with_capacity(frames.len());
    for (target, f) in frames.iter().enumerate() {
        let start = if target > 0 && lane_of[target - 1] == lane_of[target] {
            run_start[target - 1]
        } else {
            target
        };
        run_start.push(start);
        if !f.sources.is_empty() {
            // Each source counts once, in frame order; the AST id is the first `->>` naming it.
            let mut ast_of: HashMap<&str, String> = HashMap::new();
            for (k, id) in f.sources.iter().enumerate() {
                ast_of.entry(id).or_insert_with(|| {
                    f.source_ast_ids
                        .get(k)
                        .cloned()
                        .unwrap_or_else(|| relation_id(id, &f.id))
                });
            }
            let mut sources: Vec<usize> = ast_of
                .keys()
                .filter_map(|id| first_of.get(*id).copied())
                .filter(|&k| k <= target)
                .collect();
            sources.sort_unstable();
            for source in sources {
                let ast = ast_of
                    .get(frames[source].id.as_str())
                    .cloned()
                    .unwrap_or_default();
                out.push((source, target, false, Some(ast)));
            }
            continue;
        }
        if target == 0 || f.reset {
            continue;
        }
        let before = target - 1;
        let source = if lane_of[before] == lane_of[target] {
            run_start[before].checked_sub(1)
        } else {
            Some(before)
        };
        if let Some(source) = source {
            out.push((source, target, true, None));
        }
    }
    let mut used: HashSet<String> = out.iter().filter_map(|r| r.3.clone()).collect();
    out.into_iter()
        .map(|(source, target, inferred, ast)| match ast {
            Some(a) => StructRelation {
                source,
                target,
                inferred,
                id: a.clone(),
                ast_id: Some(a),
            },
            None => {
                let base = relation_id(&frames[source].id, &frames[target].id);
                let mut id = base.clone();
                let mut n = 2;
                while used.contains(&id) {
                    id = format!("{base}@{n}");
                    n += 1;
                }
                used.insert(id.clone());
                StructRelation {
                    source,
                    target,
                    inferred,
                    id,
                    ast_id: None,
                }
            }
        })
        .collect()
}

/// `relation:<source>-><target>`.
fn relation_id(source: &str, target: &str) -> String {
    format!("relation:{source}->{target}")
}
