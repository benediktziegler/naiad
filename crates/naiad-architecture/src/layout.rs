// Ported from mermaid 12.3.0, `src/diagrams/architecture/architectureRenderer.ts`
// (`layoutArchitecture`, `getAlignments`, `getRelativeConstraints`, the positions `drawEdges`,
// `drawGroups` and `positionNodes` read) and `src/utils/seededRandom.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Where Mermaid 12 places the services, junctions, groups and edges: cytoscape with the
//! fcose layout, run twice (the second time with the bends of the edges set from the first).

use std::collections::{HashMap, HashSet, VecDeque};

use naiad_core::text::{Font, Measurer, Style};
use naiad_core::{Diagnostic, Range, jsnum};
use naiad_fcose as fcose;

use crate::config::ArchitectureConfig;
use crate::cyto::{self, Bounds, Cy, Kind};
use crate::model::{
    Alignment, ArchitectureModel, DataStructures, Dir, NodeKind, OrderedMap, QUEUE_LIMIT,
    data_structures, group_key, is_xy,
};

/// A service or junction, placed.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedNode {
    /// Its id.
    pub id: String,
    /// Where Mermaid translates it to: the layout's centre of the node, used as its top-left
    /// corner (`NaN` where the layout failed to place it).
    pub x: f64,
    /// See [`PlacedNode::x`].
    pub y: f64,
}

/// A group, placed.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedGroup {
    /// Its id.
    pub id: String,
    /// Its bounds, as cytoscape gives them (Mermaid draws the rectangle shifted by half an
    /// icon, as it draws the nodes).
    pub bounds: Bounds,
}

/// An edge, placed.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedEdge {
    /// Where it starts, moved for groups and junctions as Mermaid draws it.
    pub start: (f64, f64),
    /// Its midpoint (the bend of an edge that turns).
    pub mid: (f64, f64),
    /// Where it ends.
    pub end: (f64, f64),
}

/// The positions of everything.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ArchitectureLayout {
    /// The services, then the junctions, in the model's order.
    pub nodes: Vec<PlacedNode>,
    /// The groups, in the model's order.
    pub groups: Vec<PlacedGroup>,
    /// The edges, in the model's order.
    pub edges: Vec<PlacedEdge>,
}

/// Mermaid's message when contradicting constraints break the layout.
const CONTRADICTION: &str = "Architecture layout failed: a declared `align row|column` directive \
    likely contradicts the edge directions, or two declared alignments overlap on a shared node. \
    Check that the order of members in each `align` chain is consistent with the edges between \
    them, and that no node appears in two `align` directives along the same axis.";

fn limit() -> Diagnostic {
    Diagnostic::error(
        "LAYOUT_LIMIT",
        "The diagram's edges take too long to place: Mermaid 12 would not finish laying it out.",
        Range::default(),
    )
}

/// naiad's own limit: the most group pairs and copied ids `getAlignments` may go through
/// (it compares every pair of groups on a row or column, and aligned pairs repeat their ids).
pub const ALIGNMENT_WORK_LIMIT: usize = 5_000_000;

/// Lists of node ids.
type Groups = Vec<Vec<String>>;

/// `getAlignments`, with `LAYOUT_LIMIT` past [`ALIGNMENT_WORK_LIMIT`].
fn alignments(
    model: &ArchitectureModel,
    ds: &DataStructures,
) -> Result<(Groups, Groups), Diagnostic> {
    let parents: HashMap<&str, &str> = model
        .nodes
        .iter()
        .filter_map(|n| n.parent.as_deref().map(|p| (n.id.as_str(), p)))
        .collect();
    let group_of = |id: &str| parents.get(id).copied().unwrap_or("default").to_owned();
    let mut work = 0usize;
    let mut flatten = |map: &OrderedMap<i64, OrderedMap<String, Vec<String>>>,
                       dir: Alignment|
     -> Result<Vec<Vec<String>>, Diagnostic> {
        let mut flat: OrderedMap<String, Vec<String>> = OrderedMap::new();
        for (numeric, groups) in map.iter() {
            let key = numeric.to_string();
            let arr: Vec<&(String, Vec<String>)> = groups.iter().collect();
            if arr.len() == 1 {
                flat.set(key, arr[0].1.clone());
                continue;
            }
            let mut cnt = 0;
            for i in 0..arr.len().saturating_sub(1) {
                for j in i + 1..arr.len() {
                    let (a_group, a_ids) = arr[i];
                    let (b_group, b_ids) = arr[j];
                    work += 1 + a_ids.len() + b_ids.len();
                    if work > ALIGNMENT_WORK_LIMIT {
                        return Err(limit());
                    }
                    let aligned = ds.group_alignments.get(&group_key(a_group, b_group));
                    if aligned == Some(&dir) || a_group == "default" || b_group == "default" {
                        if let Some(list) = flat.get_mut(&key) {
                            list.extend(a_ids.iter().cloned());
                            list.extend(b_ids.iter().cloned());
                        } else {
                            let mut list = a_ids.clone();
                            list.extend(b_ids.iter().cloned());
                            flat.set(key.clone(), list);
                        }
                    } else {
                        flat.set(format!("{key}-{cnt}"), a_ids.clone());
                        cnt += 1;
                        flat.set(format!("{key}-{cnt}"), b_ids.clone());
                        cnt += 1;
                    }
                }
            }
        }
        Ok(flat
            .iter()
            .map(|(_, v)| v.clone())
            .filter(|v| v.len() > 1)
            .collect::<Vec<_>>())
    };
    let mut horizontal = Vec::new();
    let mut vertical = Vec::new();
    for map in &ds.spatial_maps {
        let mut rows: OrderedMap<i64, OrderedMap<String, Vec<String>>> = OrderedMap::new();
        let mut cols: OrderedMap<i64, OrderedMap<String, Vec<String>>> = OrderedMap::new();
        for (id, (x, y)) in map.iter() {
            let group = group_of(id);
            for (m, k) in [(&mut rows, *y), (&mut cols, *x)] {
                if !m.has(&k) {
                    m.set(k, OrderedMap::new());
                }
                let alignment = m.get_mut(&k).expect("set above");
                if !alignment.has(&group) {
                    alignment.set(group.clone(), Vec::new());
                }
                alignment
                    .get_mut(&group)
                    .expect("set above")
                    .push(id.clone());
            }
        }
        horizontal.extend(flatten(&rows, Alignment::Horizontal)?);
        vertical.extend(flatten(&cols, Alignment::Vertical)?);
    }
    let declared: HashSet<&str> = model
        .hints
        .iter()
        .flat_map(|h| h.members.iter().map(String::as_str))
        .collect();
    let keep = |g: &Vec<String>| !g.iter().any(|id| declared.contains(id.as_str()));
    horizontal.retain(keep);
    vertical.retain(keep);
    for hint in &model.hints {
        if hint.members.len() < 2 {
            continue;
        }
        if hint.row {
            horizontal.push(hint.members.clone());
        } else {
            vertical.push(hint.members.clone());
        }
    }
    Ok((horizontal, vertical))
}

/// `getRelativeConstraints`.
fn relative_constraints(
    model: &ArchitectureModel,
    ds: &DataStructures,
    gap: f64,
) -> Result<Vec<fcose::Relative>, Diagnostic> {
    let mut out = Vec::new();
    let mut declared = HashSet::new();
    let pair = |a: &str, b: &str, row: bool| {
        if row {
            fcose::Relative::Horizontal {
                left: a.to_owned(),
                right: b.to_owned(),
                gap,
            }
        } else {
            fcose::Relative::Vertical {
                top: a.to_owned(),
                bottom: b.to_owned(),
                gap,
            }
        }
    };
    for hint in &model.hints {
        for w in hint.members.windows(2) {
            declared.insert((w[0].as_str(), w[1].as_str()));
            declared.insert((w[1].as_str(), w[0].as_str()));
            out.push(pair(&w[0], &w[1], hint.row));
        }
    }
    let mut queued = 0usize;
    for map in &ds.spatial_maps {
        let inverse: HashMap<(i64, i64), &str> =
            map.iter().map(|(id, pos)| (*pos, id.as_str())).collect();
        let mut queue = VecDeque::from([(0i64, 0i64)]);
        let mut visited = HashSet::new();
        while let Some(curr) = queue.pop_front() {
            visited.insert(curr);
            let Some(&curr_id) = inverse.get(&curr) else {
                continue;
            };
            for (dir, (dx, dy)) in [
                (Dir::L, (-1, 0)),
                (Dir::R, (1, 0)),
                (Dir::T, (0, 1)),
                (Dir::B, (0, -1)),
            ] {
                let next = (curr.0 + dx, curr.1 + dy);
                let Some(&next_id) = inverse.get(&next) else {
                    continue;
                };
                if visited.contains(&next) {
                    continue;
                }
                queue.push_back(next);
                queued += 1;
                if queued > QUEUE_LIMIT {
                    return Err(limit());
                }
                if declared.contains(&(curr_id, next_id)) {
                    continue;
                }
                // `{[name(dir)]: next, [name(opposite)]: curr}`.
                out.push(match dir {
                    Dir::L => pair(next_id, curr_id, true),
                    Dir::R => pair(curr_id, next_id, true),
                    Dir::T => pair(next_id, curr_id, false),
                    Dir::B => pair(curr_id, next_id, false),
                });
            }
        }
    }
    Ok(out)
}

/// `withSeededRandom`'s generator (mulberry32).
fn seeded(seed: f64) -> impl FnMut() -> f64 {
    let t = seed.trunc();
    let m = 4_294_967_296.0;
    let mut state = (((t % m) + m) % m) as u32;
    move || {
        state = state.wrapping_add(1_831_565_813);
        let mut t = state;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        f64::from(t ^ (t >> 14)) / m
    }
}

/// `parseInt` of a length in px, as fcose reads a compound's padding.
fn parse_int_px(v: f64) -> f64 {
    let s = jsnum::to_string(v);
    let digits: String = s
        .chars()
        .enumerate()
        .take_while(|(i, c)| c.is_ascii_digit() || (*i == 0 && *c == '-'))
        .map(|(_, c)| c)
        .collect();
    digits.parse::<f64>().unwrap_or(f64::NAN)
}

/// Lays the diagram out as Mermaid 12 does.
///
/// # Errors
///
/// What Mermaid 12 fails with: an edge whose id (`lhs-rhs`) another element has, or
/// constraints that contradict each other; and `LAYOUT_LIMIT` where it would not finish.
pub fn layout_architecture(
    model: &ArchitectureModel,
    config: &ArchitectureConfig,
    measurer: &dyn Measurer,
    family: &str,
) -> Result<ArchitectureLayout, Diagnostic> {
    let ds = data_structures(model)?;
    let icon_size = config.icon_size;
    // cytoscape refuses a second element with an id.
    let mut ids: HashSet<&str> = model.groups.iter().map(|g| g.id.as_str()).collect();
    ids.extend(model.nodes.iter().map(|n| n.id.as_str()));
    let edge_ids: Vec<String> = model
        .edges
        .iter()
        .map(|e| format!("{}-{}", e.lhs_id, e.rhs_id))
        .collect();
    for id in &edge_ids {
        if !ids.insert(id) {
            return Err(Diagnostic::error(
                "ARCHITECTURE_DUPLICATE_ID",
                format!("Can not create second element with ID `{id}`"),
                Range::default(),
            ));
        }
    }

    // The cytoscape graph.
    let mut index: HashMap<&str, usize> = HashMap::new();
    let mut nodes = Vec::new();
    for g in &model.groups {
        index.insert(&g.id, nodes.len());
        nodes.push((g.id.clone(), Kind::Group, g.parent.clone(), None));
    }
    for n in &model.nodes {
        index.insert(&n.id, nodes.len());
        match &n.kind {
            NodeKind::Service { title, .. } => {
                nodes.push((n.id.clone(), Kind::Service, n.parent.clone(), title.clone()));
            }
            NodeKind::Junction => {
                nodes.push((n.id.clone(), Kind::Junction, n.parent.clone(), None));
            }
        }
    }
    let cy_nodes: Vec<cyto::Node> = nodes
        .into_iter()
        .map(|(id, kind, parent_id, label)| {
            let (size, padding) = match kind {
                Kind::Group => (30.0, config.padding),
                _ => (icon_size, 0.0),
            };
            cyto::Node {
                parent: parent_id.as_deref().and_then(|p| index.get(p).copied()),
                id,
                parent_id,
                pos: (0.0, 0.0),
                width: size,
                height: size,
                padding,
                label,
                auto: (0.0, 0.0),
            }
        })
        .collect();
    let cy_edges: Vec<cyto::Edge> = model
        .edges
        .iter()
        .map(|e| cyto::Edge {
            source: index[e.lhs_id.as_str()],
            target: index[e.rhs_id.as_str()],
            source_dir: e.lhs_dir,
            target_dir: e.rhs_dir,
            segments: is_xy(e.lhs_dir, e.rhs_dir),
            segment_weight: 0.0,
            segment_distance: 0.5,
            label: e.title.clone(),
        })
        .collect();
    let measure = |text: &str, size: f64| {
        let font = Font {
            family: family.to_owned(),
            size,
            weight: 400,
        };
        measurer.width(text, &font, Style::NONE)
    };
    let mut cy = Cy::new(cy_nodes, cy_edges, &measure, config.font_size);

    // fcose's input.
    let (horizontal, vertical) = alignments(model, &ds)?;
    let gap = config.ideal_edge_length_multiplier * icon_size;
    let relative = relative_constraints(model, &ds, gap)?;
    let some = |v: Vec<Vec<String>>| (!v.is_empty()).then_some(v);
    let constraints = fcose::Constraints {
        alignment: Some(fcose::Alignment {
            vertical: some(vertical),
            horizontal: some(horizontal),
        }),
        relative: (!relative.is_empty()).then_some(relative),
    };
    let same_length = gap;
    let cross_length = 0.5 * icon_size;
    let edges: Vec<fcose::EdgeSpec> = cy
        .edges
        .iter()
        .map(|e| {
            let same = cy.nodes[e.source].parent_id == cy.nodes[e.target].parent_id;
            fcose::EdgeSpec {
                source: e.source,
                target: e.target,
                ideal_length: if same { same_length } else { cross_length },
                elasticity: if same { config.edge_elasticity } else { 1e-3 },
            }
        })
        .collect();
    let options = fcose::Options {
        num_iter: config.num_iter,
        ..fcose::Options::default()
    };

    for pass in 0..2 {
        if pass == 1 {
            // layoutstop: bend the edges that turn at the corner their directions make.
            let points = cy.edge_points();
            for (e, p) in cy.edges.iter_mut().zip(&points) {
                let (s, t) = (cy_pos(&cy.nodes, e.source), cy_pos(&cy.nodes, e.target));
                if s.0 != t.0 && s.1 != t.1 {
                    let point = if e.source_dir.is_y() {
                        (p.start.0, p.end.1)
                    } else {
                        (p.end.0, p.start.1)
                    };
                    let (weight, distance) = segment_weights(p.start, p.end, point);
                    if distance.is_finite() {
                        e.segment_distance = distance;
                    }
                    if weight.is_finite() {
                        e.segment_weight = weight;
                    }
                }
            }
        }
        let points = cy.edge_points();
        let bb = cy.bounds(&points);
        let center = (bb.x1 + bb.w() / 2.0, bb.y1 + bb.h() / 2.0);
        let specs: Vec<fcose::NodeSpec> = (0..cy.nodes.len())
            .map(|i| {
                let n = &cy.nodes[i];
                let compound = cy.is_parent(i);
                fcose::NodeSpec {
                    id: n.id.clone(),
                    parent: n.parent,
                    center: n.pos,
                    size: cy.outer(i),
                    padding: if compound {
                        parse_int_px(n.padding)
                    } else {
                        0.0
                    },
                }
            })
            .collect();
        let mut random = seeded(if config.seed == 0.0 { 1.0 } else { config.seed });
        let mut rects = fcose::cose(&specs, &edges, &constraints, &options, &mut random).map_err(
            |e| match e {
                fcose::Error::InvalidArrayLength => {
                    Diagnostic::error("ARCHITECTURE_LAYOUT", CONTRADICTION, Range::default())
                }
                fcose::Error::TooLarge | fcose::Error::TooMuchWork => Diagnostic::error(
                    "LAYOUT_LIMIT",
                    "The diagram is too large to lay out: naiad stops the layout after a bounded \
                     amount of work.",
                    Range::default(),
                ),
                fcose::Error::UnknownNode(id) => Diagnostic::error(
                    "ARCHITECTURE_LAYOUT",
                    format!("Cannot read properties of undefined (reading '{id}')"),
                    Range::default(),
                ),
            },
        )?;
        fcose::relocate(&mut rects, center);
        for (i, r) in rects.iter().enumerate() {
            if !cy.is_parent(i) {
                cy.nodes[i].pos = (r.center_x(), r.center_y());
            }
        }
        cy.update_compounds();
    }

    // What the renderer reads.
    let points = cy.edge_points();
    let half = icon_size / 2.0;
    let group_shift = config.padding + 4.0;
    let junctions: HashSet<&str> = model
        .nodes
        .iter()
        .filter(|n| matches!(n.kind, NodeKind::Junction))
        .map(|n| n.id.as_str())
        .collect();
    let junction = |id: &str| junctions.contains(id);
    let edges = model
        .edges
        .iter()
        .zip(&points)
        .map(|(e, p)| {
            let (mut start, mut end) = (p.start, p.end);
            for (pt, dir, group, id) in [
                (&mut start, e.lhs_dir, e.lhs_group, &e.lhs_id),
                (&mut end, e.rhs_dir, e.rhs_group, &e.rhs_id),
            ] {
                if group {
                    match dir {
                        Dir::L => pt.0 -= group_shift,
                        Dir::R => pt.0 += group_shift,
                        Dir::T => pt.1 -= group_shift,
                        Dir::B => pt.1 += group_shift + 18.0,
                    }
                } else if junction(id) {
                    match dir {
                        Dir::L => pt.0 += half,
                        Dir::R => pt.0 -= half,
                        Dir::T => pt.1 += half,
                        Dir::B => pt.1 -= half,
                    }
                }
            }
            PlacedEdge {
                start,
                mid: p.mid,
                end,
            }
        })
        .collect();
    let offset = model.groups.len();
    Ok(ArchitectureLayout {
        nodes: model
            .nodes
            .iter()
            .enumerate()
            .map(|(k, n)| {
                let (x, y) = cy.nodes[offset + k].pos;
                PlacedNode {
                    id: n.id.clone(),
                    x,
                    y,
                }
            })
            .collect(),
        groups: model
            .groups
            .iter()
            .enumerate()
            .map(|(k, g)| PlacedGroup {
                id: g.id.clone(),
                bounds: cy.node_bounds(k),
            })
            .collect(),
        edges,
    })
}

fn cy_pos(nodes: &[cyto::Node], i: usize) -> (f64, f64) {
    nodes[i].pos
}

/// `getSegmentWeights`: the weight and distance of the bend at `point` on the way from
/// `source` to `target`.
fn segment_weights(source: (f64, f64), target: (f64, f64), point: (f64, f64)) -> (f64, f64) {
    let (sx, sy) = source;
    let (tx, ty) = target;
    let (px, py) = point;
    let slope = (sy - ty) / (sx - tx);
    let mut d = (py - sy + (sx - px) * (sy - ty) / (sx - tx)) / (1.0 + slope * slope).sqrt();
    let mut w = ((py - sy) * (py - sy) + (px - sx) * (px - sx) - d * d).sqrt();
    let dist = ((tx - sx) * (tx - sx) + (ty - sy) * (ty - sy)).sqrt();
    w /= dist;
    let delta1 = (tx - sx) * (py - sy) - (ty - sy) * (px - sx);
    let delta1 = if delta1 >= 0.0 {
        1.0
    } else if delta1 < 0.0 {
        -1.0
    } else {
        delta1
    };
    let delta2 = (tx - sx) * (px - sx) + (ty - sy) * (py - sy);
    let delta2 = if delta2 >= 0.0 {
        1.0
    } else if delta2 < 0.0 {
        -1.0
    } else {
        delta2
    };
    d = d.abs() * delta1;
    w *= delta2;
    (w, d)
}
