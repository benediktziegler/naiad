// Ported from mermaid 12.3.0,
// `src/rendering-util/layout-algorithms/swimlanes/phase4.coordinates.ts`, with
// @mermaid-js/core 13.0.0's changes (room beside self-loops and nested group titles).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Sugiyama phase 4: coordinates, with room for edge labels.

use std::collections::{HashMap, HashSet};

use crate::jsnum;

use super::direction::lr_transform::flow_axis_stretch;
use super::helpers::{Coordinates, Graph, nested_title_room};
use super::phases::TopLanes;
use super::self_loops::self_loop_room_across;
use super::{EDGE_LABEL_CLEARANCE, LNode, Layout};

/// `CoordOptions`.
#[derive(Debug, Clone, PartialEq)]
pub struct CoordOptions {
    /// The gap between ranks.
    pub layer_gap: f64,
    /// The gap between siblings in a lane.
    pub node_gap: f64,
    /// The gap between neighbouring lanes' nodes across the flow; twice `node_gap` when unset.
    pub lane_gap: Option<f64>,
    /// The direction.
    pub direction: String,
    /// The lane order (resolved).
    pub lane_order: Vec<String>,
}

struct RowLabel {
    label: String,
    rank: usize,
    lane: Option<String>,
    before: bool,
}

struct GapLabel {
    label: String,
    start: String,
    end: String,
    gap: usize,
    crosses: bool,
}

/// `rowSiblingGap`: the gap between neighbouring siblings `ids[i]` and `ids[i + 1]` in one lane
/// row, widening for self-loops.
fn row_sibling_gap(
    ids: &[&String],
    i: usize,
    node_gap: f64,
    room: &HashMap<&str, f64>,
    before: &HashSet<&str>,
    after: &HashSet<&str>,
) -> f64 {
    let (left, right) = (ids[i].as_str(), ids[i + 1].as_str());
    let need = |id: &str| room.get(id).copied().unwrap_or(0.0);
    let left_need = if i > 0 || before.contains(left) {
        need(left)
    } else {
        0.0
    };
    let right_need = if i + 2 < ids.len() || after.contains(right) {
        need(right)
    } else {
        0.0
    };
    jsnum::max(jsnum::max(node_gap, left_need), right_need)
}

/// `rowNodesWidth`: the width of `ids` in one lane row, with the gaps between them.
fn row_nodes_width(
    ids: &[&String],
    width: impl Fn(&str) -> f64,
    gap: impl Fn(usize) -> f64,
) -> f64 {
    let mut total = 0.0;
    for i in 0..ids.len() {
        total += width(ids[i]);
        if i + 1 < ids.len() {
            total += gap(i);
        }
    }
    total
}

/// The groups around a node, innermost first, up to its lane (left out): `groupsOf` in
/// `titleRoomBetween`.
fn groups_of(nodes: &[LNode], node_at: &HashMap<String, usize>, id: &str) -> Vec<usize> {
    let parent = |i: usize| {
        nodes[i]
            .parent_id
            .as_deref()
            .and_then(|p| node_at.get(p))
            .copied()
    };
    let mut out: Vec<usize> = Vec::new();
    let mut cur = node_at.get(id).copied().and_then(parent);
    while let Some(c) = cur {
        if nodes[c].parent_id.is_none() || out.contains(&c) {
            break;
        }
        out.push(c);
        cur = parent(c);
    }
    out
}

/// `titleRoomBetween`: for LR and RL, where a row is turned upright, the title room between
/// `ids[i]` and the node below it, for the groups that open between the two.
fn title_room_between(
    nodes: &[LNode],
    node_at: &HashMap<String, usize>,
    ids: &[&String],
    i: usize,
) -> f64 {
    let (Some(a), Some(b)) = (ids.get(i), ids.get(i + 1)) else {
        return 0.0;
    };
    let above = groups_of(nodes, node_at, a);
    groups_of(nodes, node_at, b)
        .into_iter()
        .filter(|n| !above.contains(n))
        .fold(0.0, |sum, n| sum + nested_title_room(&nodes[n]))
}

/// The room a rank gap keeps free for nested group titles, and the groups whose titles open
/// there.
#[derive(Debug, Default)]
struct TitleGap {
    room: f64,
    groups: HashSet<String>,
}

/// The state of `nestedTitleGaps`: the children of each node, the rank of each node, and the
/// memos of the gap each group opens at and the room it needs there.
struct TitleGaps<'a> {
    nodes: &'a [LNode],
    kids: HashMap<&'a str, Vec<usize>>,
    rank_of: &'a HashMap<String, usize>,
    bt: bool,
    gap_cache: HashMap<&'a str, Option<i64>>,
    room_cache: HashMap<&'a str, f64>,
    visiting: HashSet<&'a str>,
}

impl<'a> TitleGaps<'a> {
    /// `gapOf`: the rank gap a node's title opens at, from its members; none if it has none.
    fn gap_of(&mut self, id: &'a str) -> Option<i64> {
        if let Some(&cached) = self.gap_cache.get(id) {
            return cached;
        }
        if self.visiting.contains(id) {
            return None;
        }
        self.visiting.insert(id);
        let nodes = self.nodes;
        let kids = self.kids.get(id).cloned().unwrap_or_default();
        let mut best: Option<i64> = None;
        for k in kids {
            let n = &nodes[k];
            let g = if n.is_group {
                self.gap_of(n.id.as_str())
            } else {
                self.rank_of.get(n.id.as_str()).map(|&r| r as i64)
            };
            let Some(g) = g else {
                continue;
            };
            let gap = if n.is_group || self.bt { g } else { g - 1 };
            best = match best {
                Some(b) if (self.bt && gap > b) || (!self.bt && gap < b) => Some(gap),
                None => Some(gap),
                other => other,
            };
        }
        self.visiting.remove(id);
        self.gap_cache.insert(id, best);
        best
    }

    /// `roomAt`: the room a group and the groups nested in it that open at `gap` need.
    fn room_at(&mut self, group: usize, gap: i64) -> f64 {
        let nodes = self.nodes;
        let g = &nodes[group];
        let gid = g.id.as_str();
        if let Some(&cached) = self.room_cache.get(gid) {
            return cached;
        }
        if self.visiting.contains(gid) {
            return 0.0;
        }
        self.visiting.insert(gid);
        let kids = self.kids.get(gid).cloned().unwrap_or_default();
        let mut inner = 0.0;
        for c in kids {
            let child = &nodes[c];
            if child.is_group && self.gap_of(child.id.as_str()) == Some(gap) {
                inner = jsnum::max(inner, self.room_at(c, gap));
            }
        }
        self.visiting.remove(gid);
        let total = nested_title_room(g) + inner;
        self.room_cache.insert(gid, total);
        total
    }
}

/// `nestedTitleGaps`: the room each rank gap needs for nested group titles, keyed by the gap
/// after rank `i`. A title sits before its group's first rank, or past its last in BT, which is
/// mirrored later. Groups nested in one another that open at the same gap stack their titles
/// there.
fn nested_title_gaps(
    nodes: &[LNode],
    rank_of: &HashMap<String, usize>,
    bt: bool,
) -> HashMap<i64, TitleGap> {
    let mut kids: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, n) in nodes.iter().enumerate() {
        if let Some(p) = n.parent_id.as_deref() {
            kids.entry(p).or_default().push(i);
        }
    }
    let mut state = TitleGaps {
        nodes,
        kids,
        rank_of,
        bt,
        gap_cache: HashMap::new(),
        room_cache: HashMap::new(),
        visiting: HashSet::new(),
    };
    let mut gaps: HashMap<i64, TitleGap> = HashMap::new();
    for (gi, group) in nodes.iter().enumerate() {
        if !group.is_group || group.parent_id.is_none() {
            continue;
        }
        let Some(gap) = state.gap_of(group.id.as_str()) else {
            continue;
        };
        let room = state.room_at(gi, gap);
        let at = gaps.entry(gap).or_default();
        at.room = jsnum::max(at.room, room);
        at.groups.insert(group.id.clone());
    }
    gaps
}

/// `labelOffTitles`: how far a label in a gap with titles stands off the gap's middle, to leave
/// their room free: it lies inside the titled group, next to its members, or outside it, next to
/// the other rank.
fn label_off_titles(
    titles: Option<&TitleGap>,
    nodes: &[LNode],
    node_at: &HashMap<String, usize>,
    label_id: &str,
    bt: bool,
) -> f64 {
    let Some(t) = titles else {
        return 0.0;
    };
    let mut around: HashSet<&str> = HashSet::new();
    let mut g = node_at
        .get(label_id)
        .and_then(|&i| nodes[i].parent_id.as_deref());
    while let Some(gid) = g {
        if around.contains(gid) {
            break;
        }
        around.insert(gid);
        g = node_at
            .get(gid)
            .and_then(|&i| nodes[i].parent_id.as_deref());
    }
    let inside = t.groups.iter().any(|id| around.contains(id.as_str()));
    let room = if inside == bt { -t.room } else { t.room };
    room / 2.0
}

/// How JavaScript writes a lane in a template string: its id, or `null`.
fn key(l: Option<&str>) -> String {
    l.unwrap_or("null").to_owned()
}

/// `assignCoordinates`.
pub fn assign(
    layout: &Layout,
    layers: &[Vec<String>],
    g: &Graph,
    lanes: &TopLanes,
    opts: &CoordOptions,
) -> Coordinates {
    let layer_gap = opts.layer_gap;
    let node_gap = opts.node_gap;
    let lane_gap = opts.lane_gap.unwrap_or(node_gap * 2.0);
    let horizontal = opts.direction == "LR" || opts.direction == "RL";
    let mut x: HashMap<String, f64> = HashMap::new();
    let mut y: HashMap<String, f64> = HashMap::new();

    let mut labels: HashMap<&str, usize> = HashMap::new();
    for (i, n) in layout.nodes.iter().enumerate() {
        if n.is_edge_label {
            labels.insert(&n.id, i);
        }
    }
    let size = |id: &str| -> (f64, f64) {
        if let Some(&i) = labels.get(id) {
            let n = &layout.nodes[i];
            return (n.width.unwrap_or(0.0), n.height.unwrap_or(0.0));
        }
        g.by_id.get(id).map_or((0.0, 0.0), |n| (n.width, n.height))
    };
    let width = |id: &str| size(id).0;
    let height = |id: &str| size(id).1;
    let mut label_lane: HashMap<String, Option<String>> = HashMap::new();

    let mut used: Vec<Option<String>> = Vec::new();
    for layer in layers {
        for id in layer {
            let l = lanes.of(id).map(str::to_owned);
            if !used.contains(&l) {
                used.push(l);
            }
        }
    }
    let has_null = used.contains(&None);
    let lanes_used: Vec<String> = opts
        .lane_order
        .iter()
        .filter(|l| used.contains(&Some((*l).clone())))
        .cloned()
        .collect();
    let mut columns: Vec<Option<String>> = Vec::new();
    if has_null {
        columns.push(None);
    }
    columns.extend(lanes_used.iter().cloned().map(Some));

    let mut rank_of: HashMap<&str, usize> = HashMap::new();
    for (li, layer) in layers.iter().enumerate() {
        for id in layer {
            rank_of.insert(id, li);
        }
    }
    let mut row_labels: Vec<RowLabel> = Vec::new();
    let mut gap_labels: Vec<GapLabel> = Vec::new();
    let mut unranked: Vec<(String, String)> = Vec::new();
    for e in &layout.edges {
        let Some(label) = e
            .label_node_id
            .as_ref()
            .filter(|l| labels.contains_key(l.as_str()))
        else {
            continue;
        };
        // Self-loops are placed with their labels after routing (`selfLoops.ts`).
        if e.start == e.end {
            continue;
        }
        let (rs, rt) = (rank_of.get(e.start.as_str()), rank_of.get(e.end.as_str()));
        let (Some(&rs), Some(&rt)) = (rs, rt) else {
            let near = if rs.is_none() { &e.end } else { &e.start };
            let Some(&near_rank) = rank_of.get(near.as_str()) else {
                // Neither end has a rank: the label has nothing to sit between or beside.
                unranked.push((label.clone(), near.clone()));
                continue;
            };
            // v13: an end without a rank (a group) leaves the label nothing to sit between,
            // so it sits in the ranked end's row, beyond that lane's nodes on the side the
            // other end lies.
            let other = if near == &e.start { &e.end } else { &e.start };
            let lane = lanes.of(near).map(str::to_owned);
            let order = |id: &str| -> i64 {
                opts.lane_order
                    .iter()
                    .position(|l| l == id)
                    .map_or(-1, |p| p as i64)
            };
            label_lane.insert(label.clone(), lane.clone());
            let before =
                order(lanes.of(other).unwrap_or(other)) < order(lane.as_deref().unwrap_or(""));
            row_labels.push(RowLabel {
                label: label.clone(),
                rank: near_rank,
                lane,
                before,
            });
            continue;
        };
        label_lane.insert(label.clone(), lanes.of(&e.end).map(str::to_owned));
        if rs == rt {
            let column = |id: &str| {
                let l = lanes.of(id).map(str::to_owned);
                columns
                    .iter()
                    .position(|c| *c == l)
                    .map_or(-1, |p| p as i64)
            };
            row_labels.push(RowLabel {
                label: label.clone(),
                rank: rt,
                lane: lanes.of(&e.end).map(str::to_owned),
                before: column(&e.start) < column(&e.end),
            });
            continue;
        }
        let (lo, hi) = (rs.min(rt), rs.max(rt));
        gap_labels.push(GapLabel {
            label: label.clone(),
            start: e.start.clone(),
            end: e.end.clone(),
            gap: lo + (hi - lo - 1) / 2,
            crosses: lanes.of(&e.start) != lanes.of(&e.end),
        });
    }
    let top_lane_of = |id: &str| -> Option<String> {
        match label_lane.get(id) {
            Some(l) => l.clone(),
            None => lanes.of(id).map(str::to_owned),
        }
    };

    let mut layer_heights: Vec<f64> = layers
        .iter()
        .map(|l| l.iter().fold(0.0, |m: f64, v| jsnum::max(m, height(v))))
        .collect();
    for r in &row_labels {
        layer_heights[r.rank] = jsnum::max(layer_heights[r.rank], height(&r.label));
    }
    let mut extra: Vec<f64> = vec![0.0; layers.len()];
    if horizontal {
        for i in 0..layers.len().saturating_sub(1) {
            let this_w = layers[i]
                .iter()
                .fold(0.0, |m: f64, v| jsnum::max(m, width(v)));
            let next_w = layers[i + 1]
                .iter()
                .fold(0.0, |m: f64, v| jsnum::max(m, width(v)));
            let normal = layer_heights[i] / 2.0 + layer_heights[i + 1] / 2.0;
            let required = (this_w + next_w) / 2.0;
            extra[i] = (required - normal - layer_gap).max(0.0);
        }
    }
    let stretch = if horizontal {
        flow_axis_stretch(&layout.nodes)
    } else {
        1.0
    };
    let mut need: Vec<f64> = vec![0.0; layers.len()];
    for l in &gap_labels {
        let extent = if horizontal {
            width(&l.label)
        } else {
            height(&l.label)
        };
        let n = (extent + 2.0 * EDGE_LABEL_CLEARANCE) / stretch;
        if l.gap < need.len() {
            need[l.gap] = jsnum::max(need[l.gap], n);
        }
    }
    for (g, n) in need.iter().enumerate() {
        extra[g] += n;
    }

    let label_index = layout.index();
    let room = self_loop_room_across(
        layout
            .edges
            .iter()
            .filter(|e| !e.is_layout_only && e.start == e.end)
            .map(|e| {
                let label = e
                    .label_node_id
                    .as_ref()
                    .and_then(|l| label_index.get(l))
                    .map(|&i| {
                        let n = &layout.nodes[i];
                        (n.width.unwrap_or(0.0), n.height.unwrap_or(0.0))
                    });
                (e.start.as_str(), label)
            }),
        horizontal,
    );
    let mut cross_before: HashSet<&str> = HashSet::new();
    let mut cross_after: HashSet<&str> = HashSet::new();
    if !room.is_empty() {
        let col_of = |id: &str| {
            let l = lanes.of(id).map(str::to_owned);
            columns
                .iter()
                .position(|c| *c == l)
                .map_or(-1, |p| p as i64)
        };
        for e in &layout.edges {
            if e.is_layout_only || e.start == e.end {
                continue;
            }
            let (cs, ct) = (col_of(&e.start), col_of(&e.end));
            if cs < 0 || ct < 0 || cs == ct {
                continue;
            }
            if ct < cs {
                cross_before.insert(&e.start);
                cross_after.insert(&e.end);
            } else {
                cross_after.insert(&e.start);
                cross_before.insert(&e.end);
            }
        }
    }
    let gap_for = |ids: &[&String], i: usize| {
        let base = if room.is_empty() {
            node_gap
        } else {
            row_sibling_gap(ids, i, node_gap, &room, &cross_before, &cross_after)
        };
        // v13: a row turned upright keeps the title room of the groups that open between two.
        base + if horizontal {
            title_room_between(&layout.nodes, &label_index, ids, i)
        } else {
            0.0
        }
    };
    let mut lane_width: HashMap<String, f64> = HashMap::new();
    for l in &lanes_used {
        lane_width.insert(l.clone(), 0.0);
    }
    if has_null {
        lane_width.insert("null".into(), 0.0);
    }
    for layer in layers {
        let mut per_lane: Vec<(String, Vec<&String>)> = Vec::new();
        let mut nulls: Vec<&String> = Vec::new();
        for id in layer {
            match top_lane_of(id) {
                None => nulls.push(id),
                Some(l) => match per_lane.iter_mut().find(|p| p.0 == l) {
                    Some(p) => p.1.push(id),
                    None => per_lane.push((l, vec![id])),
                },
            }
        }
        for (l, ids) in per_lane {
            let total = row_nodes_width(&ids, width, |i| gap_for(&ids, i));
            let w = lane_width.entry(l).or_insert(0.0);
            *w = jsnum::max(*w, total);
        }
        if has_null && !nulls.is_empty() {
            let total = row_nodes_width(&nulls, width, |i| gap_for(&nulls, i));
            let w = lane_width.entry("null".into()).or_insert(0.0);
            *w = jsnum::max(*w, total);
        }
    }
    let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
    for (i, l) in gap_labels.iter().enumerate() {
        let k = format!("{}:{}", l.gap, key(top_lane_of(&l.label).as_deref()));
        match groups.iter_mut().find(|g| g.0 == k) {
            Some(g) => g.1.push(i),
            None => groups.push((k, vec![i])),
        }
    }
    for (_, group) in &groups {
        if let Some(l) = top_lane_of(&gap_labels[group[0]].label) {
            let span = group
                .iter()
                .enumerate()
                .map(|(i, &gi)| width(&gap_labels[gi].label) + if i > 0 { node_gap } else { 0.0 })
                .sum::<f64>();
            let w = lane_width.entry(l).or_insert(0.0);
            *w = jsnum::max(*w, span);
        }
    }
    let span_key = |rank: usize, lane: Option<&str>, before: bool| {
        format!(
            "{rank}:{}:{}",
            key(lane),
            if before { "before" } else { "after" }
        )
    };
    let mut row_spans: HashMap<String, f64> = HashMap::new();
    for r in &row_labels {
        *row_spans
            .entry(span_key(r.rank, r.lane.as_deref(), r.before))
            .or_insert(0.0) += node_gap + width(&r.label);
    }
    for r in &row_labels {
        let row_ids: Vec<&String> = layers[r.rank]
            .iter()
            .filter(|id| top_lane_of(id) == r.lane)
            .collect();
        let nodes_width = row_nodes_width(&row_ids, width, |i| gap_for(&row_ids, i));
        let span = |b| {
            row_spans
                .get(&span_key(r.rank, r.lane.as_deref(), b))
                .copied()
                .unwrap_or(0.0)
        };
        let side = jsnum::max(span(true), span(false));
        let w = lane_width.entry(key(r.lane.as_deref())).or_insert(0.0);
        *w = jsnum::max(*w, nodes_width + 2.0 * side);
    }

    let mut center_x: Vec<(Option<String>, f64)> = Vec::new();
    {
        let widths: Vec<f64> = columns
            .iter()
            .map(|c| lane_width.get(&key(c.as_deref())).copied().unwrap_or(0.0))
            .collect();
        let total = widths.iter().sum::<f64>() + lane_gap * (columns.len().max(1) - 1) as f64;
        let mut cursor = -total / 2.0;
        for (i, c) in columns.iter().enumerate() {
            let w = widths[i];
            center_x.push((c.clone(), cursor + w / 2.0));
            cursor += w;
            if i + 1 < columns.len() {
                cursor += lane_gap;
            }
        }
    }
    let cx_of = |l: &Option<String>| center_x.iter().find(|c| c.0 == *l).map_or(0.0, |c| c.1);

    // A nested group's title sits above its members: open the rank gap on that side for it.
    let rank_of: HashMap<String, usize> = layers
        .iter()
        .enumerate()
        .flat_map(|(li, layer)| layer.iter().map(move |id| (id.clone(), li)))
        .collect();
    let title_gaps = if horizontal {
        HashMap::new()
    } else {
        nested_title_gaps(&layout.nodes, &rank_of, opts.direction == "BT")
    };
    for (gap, t) in &title_gaps {
        // On top of a label's room: the label of an edge into the group lies inside it.
        if *gap >= 0 && (*gap as usize) + 1 < layers.len() {
            extra[*gap as usize] += t.room;
        }
    }
    let mut gap_center: Vec<f64> = vec![0.0; layers.len()];
    let mut y_offset = 0.0;
    for (li, layer) in layers.iter().enumerate() {
        let lh = layer_heights[li];
        let mut by_lane: Vec<(Option<String>, Vec<&String>)> = Vec::new();
        for id in layer {
            let l = top_lane_of(id);
            match by_lane.iter_mut().find(|b| b.0 == l) {
                Some(b) => b.1.push(id),
                None => by_lane.push((l, vec![id])),
            }
        }
        for c in &columns {
            let Some((_, nodes)) = by_lane.iter().find(|b| b.0 == *c) else {
                continue;
            };
            let cx = cx_of(c);
            if nodes.len() == 1 {
                x.insert(nodes[0].clone(), cx);
                y.insert(nodes[0].clone(), y_offset + lh / 2.0);
            } else {
                let widths: Vec<f64> = nodes.iter().map(|id| width(id)).collect();
                let gap = |i: usize| gap_for(nodes, i);
                let total = row_nodes_width(nodes, width, gap);
                let mut start = cx - total / 2.0;
                for (i, id) in nodes.iter().enumerate() {
                    x.insert((*id).clone(), start + widths[i] / 2.0);
                    y.insert((*id).clone(), y_offset + lh / 2.0);
                    start += widths[i] + if i + 1 < nodes.len() { gap(i) } else { 0.0 };
                }
            }
        }
        let gap = layer_gap + extra[li];
        gap_center[li] = y_offset + lh + gap / 2.0;
        y_offset += lh + gap;
    }

    let mut row_edge: HashMap<String, f64> = HashMap::new();
    for r in &row_labels {
        let k = span_key(r.rank, r.lane.as_deref(), r.before);
        if !row_edge.contains_key(&k) {
            let edges: Vec<f64> = layers[r.rank]
                .iter()
                .filter(|id| top_lane_of(id) == r.lane)
                .map(|id| {
                    let xv = x.get(id.as_str()).copied().unwrap_or(f64::NAN);
                    if r.before {
                        xv - width(id) / 2.0
                    } else {
                        xv + width(id) / 2.0
                    }
                })
                .collect();
            let v = if r.before {
                edges.iter().fold(f64::INFINITY, |m, &v| jsnum::min(m, v))
            } else {
                edges
                    .iter()
                    .fold(f64::NEG_INFINITY, |m, &v| jsnum::max(m, v))
            };
            row_edge.insert(k.clone(), v);
        }
        let w = width(&r.label);
        let sign = if r.before { -1.0 } else { 1.0 };
        let at = row_edge[&k] + sign * (node_gap + w / 2.0);
        x.insert(r.label.clone(), at);
        let first = layers[r.rank].iter().find(|id| top_lane_of(id) == r.lane);
        let yv = first
            .and_then(|id| y.get(id.as_str()).copied())
            .unwrap_or(f64::NAN);
        y.insert(r.label.clone(), yv);
        row_edge.insert(k, at + sign * (w / 2.0));
    }

    for (_, group) in &groups {
        let wanted: Vec<f64> = group
            .iter()
            .map(|&gi| {
                let l = &gap_labels[gi];
                if l.crosses {
                    x.get(&l.end).copied().unwrap_or(f64::NAN)
                } else {
                    (x.get(&l.start).copied().unwrap_or(0.0)
                        + x.get(&l.end).copied().unwrap_or(0.0))
                        / 2.0
                }
            })
            .collect();
        let mut order: Vec<usize> = (0..group.len()).collect();
        jsnum::sort_by(&mut order, |&a, &b| {
            let d = wanted[a] - wanted[b];
            if d != 0.0 && !d.is_nan() {
                jsnum::cmp(d)
            } else {
                a.cmp(&b)
            }
        });
        let mut placed = vec![0.0; group.len()];
        let mut right = f64::NEG_INFINITY;
        for &i in &order {
            let w = width(&gap_labels[group[i]].label);
            placed[i] = jsnum::max(wanted[i], right + node_gap + w / 2.0);
            right = placed[i] + w / 2.0;
        }
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
        let shift = mean(&wanted) - mean(&placed);
        for (i, &gi) in group.iter().enumerate() {
            let l = &gap_labels[gi];
            x.insert(l.label.clone(), placed[i] + shift);
            let off = label_off_titles(
                title_gaps.get(&(l.gap as i64)),
                &layout.nodes,
                &label_index,
                &l.label,
                opts.direction == "BT",
            );
            y.insert(l.label.clone(), gap_center[l.gap] + off);
        }
    }

    for (label, near) in &unranked {
        x.insert(label.clone(), x.get(near).copied().unwrap_or(0.0));
        y.insert(label.clone(), y.get(near).copied().unwrap_or(0.0));
    }

    // Dummy chains of each original edge go midway between its ends.
    let mut by_ref: Vec<(usize, Vec<usize>)> = Vec::new();
    for (i, e) in g.edges.iter().enumerate() {
        let rid = e.r;
        match by_ref
            .iter_mut()
            .find(|b| layout.edges[b.0].id == layout.edges[rid].id)
        {
            Some(b) => b.1.push(i),
            None => by_ref.push((rid, vec![i])),
        }
    }
    for (rid, chain) in &by_ref {
        let r = &layout.edges[*rid];
        let (src, dst) = (&r.start, &r.end);
        let mid = jsnum::round(
            (x.get(src).copied().unwrap_or(0.0) + x.get(dst).copied().unwrap_or(0.0)) / 2.0,
        );
        let mut involved: Vec<&String> = Vec::new();
        for &ci in chain {
            let e = &g.edges[ci];
            for v in [&e.src, &e.dst] {
                if !involved.contains(&v) {
                    involved.push(v);
                }
            }
        }
        for v in involved {
            if v == src || v == dst {
                continue;
            }
            if g.by_id.get(v).is_some_and(|n| n.is_dummy) {
                x.insert(v.clone(), mid);
            }
        }
    }
    (x, y)
}
