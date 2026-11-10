// Ported from mermaid 12.3.0,
// `src/rendering-util/layout-algorithms/swimlanes/anchoredNodes.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Nodes pinned to another node's border (`metadata.anchorTo`). Only a subgraph's shape data
//! reaches the layout in a swimlane diagram, so only groups can be anchored; v12's swimlane
//! layout leaves them out of the layering and routing and reserves their room in LR, but never
//! places them (it does not call `pinAnchoredNodes`).

use std::collections::{HashMap, HashSet};

use super::{Anchor, LNode, Side};

const ANCHOR_GAP: f64 = 8.0;

/// `MAX_ANCHOR_GAP`.
pub const MAX_ANCHOR_GAP: f64 = 10_000.0;

/// `readAnchor` of a node's `metadata.anchorTo` (a YAML map).
pub fn read_anchor(id: &str, raw: Option<&naiad_core::yaml::YamlValue>) -> Option<Anchor> {
    use naiad_core::yaml::YamlValue as Y;
    let map = raw?.as_map()?;
    let get = |k: &str| naiad_core::yaml::get(map, k);
    let host_id = match get("hostId") {
        Some(Y::String(s)) if !s.is_empty() && s != id => s.clone(),
        _ => return None,
    };
    let num = |k: &str| match get(k) {
        Some(Y::Number(n)) if n.is_finite() => Some(*n),
        _ => None,
    };
    Some(Anchor {
        host_id,
        side: match get("side") {
            Some(Y::String(s)) => Side::from_name(s),
            _ => None,
        },
        slot: num("slot"),
        gap: num("gap")
            .filter(|g| *g > 0.0)
            .map(|g| g.min(MAX_ANCHOR_GAP)),
    })
}

/// `resolveAnchorHostId`.
pub fn resolve_host(id: &str, by_id: &HashMap<String, usize>, nodes: &[LNode]) -> Option<String> {
    let mut seen: HashSet<String> = HashSet::from([id.to_owned()]);
    let mut host = by_id
        .get(id)
        .and_then(|&i| nodes[i].anchor.as_ref())
        .map(|a| a.host_id.clone());
    while let Some(h) = host {
        if seen.contains(&h) {
            return None;
        }
        let hi = *by_id.get(&h)?;
        match nodes[hi].anchor.as_ref() {
            None => return Some(h),
            Some(a) => {
                let next = a.host_id.clone();
                seen.insert(h);
                host = Some(next);
            }
        }
    }
    None
}

/// `collectAnchoredIds`.
pub fn collect_anchored_ids(nodes: &[LNode]) -> HashSet<String> {
    if nodes.iter().all(|n| n.anchor.is_none()) {
        return HashSet::new();
    }
    let mut by_id = HashMap::new();
    for (i, n) in nodes.iter().enumerate() {
        by_id.insert(n.id.clone(), i);
    }
    nodes
        .iter()
        .filter(|n| n.anchor.is_some() && resolve_host(&n.id, &by_id, nodes).is_some())
        .map(|n| n.id.clone())
        .collect()
}

/// `defaultAnchorSide('final', direction)`.
pub fn default_final_side(direction: &str) -> Side {
    if direction == "LR" || direction == "RL" {
        Side::Bottom
    } else {
        Side::Right
    }
}

struct BucketEntry {
    node: usize,
    anchor: Anchor,
    index: usize,
    side: Side,
    host_id: String,
}

fn compare_bucket_entries(a: &BucketEntry, b: &BucketEntry) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    match (a.anchor.slot, b.anchor.slot) {
        (Some(x), Some(y)) if x != y => naiad_core::jsnum::cmp(x - y),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        _ => a.index.cmp(&b.index),
    }
}

fn packed_offsets(spans: &[f64]) -> Vec<f64> {
    let total: f64 = spans.iter().sum::<f64>() + ANCHOR_GAP * (spans.len().max(1) - 1) as f64;
    let mut offsets = Vec::with_capacity(spans.len());
    let mut cursor = -total / 2.0;
    for s in spans {
        offsets.push(cursor + s / 2.0);
        cursor += s + ANCHOR_GAP;
    }
    offsets
}

fn has_usable_size(n: &LNode) -> bool {
    [n.width, n.height]
        .iter()
        .all(|s| s.is_none_or(|v| v.is_finite()))
}

/// `bucketByHostAndSide`: the buckets in the order they were first filled.
fn buckets(nodes: &[LNode], side_of: impl Fn(&Anchor) -> Side) -> Vec<Vec<BucketEntry>> {
    let mut by_id = HashMap::new();
    for (i, n) in nodes.iter().enumerate() {
        by_id.insert(n.id.clone(), i);
    }
    let mut keys: HashMap<(Side, String), usize> = HashMap::new();
    let mut out: Vec<Vec<BucketEntry>> = Vec::new();
    for (index, node) in nodes.iter().enumerate() {
        let Some(anchor) = node.anchor.clone() else {
            continue;
        };
        if !has_usable_size(node) {
            continue;
        }
        let Some(host_id) = resolve_host(&node.id, &by_id, nodes) else {
            continue;
        };
        let side = side_of(&anchor);
        let k = *keys.entry((side, host_id.clone())).or_insert_with(|| {
            out.push(Vec::new());
            out.len() - 1
        });
        out[k].push(BucketEntry {
            node: index,
            anchor,
            index,
            side,
            host_id,
        });
    }
    for b in &mut out {
        b.sort_by(compare_bucket_entries);
    }
    out
}

fn centre_along_border(offset: f64, horizontal: bool, clearance: f64, along_half: f64) -> f64 {
    let clear = if !horizontal && clearance > 0.0 {
        -(along_half + ANCHOR_GAP)
    } else {
        0.0
    };
    offset + clear
}

/// `AnchorFootprint`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Footprint {
    /// Room before the host's centre, along its border.
    pub before: f64,
    /// Room after it.
    pub after: f64,
    /// Room outward.
    pub beyond: f64,
}

fn footprint_of(nodes: &[LNode], bucket: &[BucketEntry], side: Side) -> Footprint {
    let horizontal = side.is_horizontal();
    let along = |n: &LNode| {
        if horizontal {
            n.width.unwrap_or(0.0)
        } else {
            n.height.unwrap_or(0.0)
        }
    };
    let reach = |n: &LNode| {
        if horizontal {
            n.height.unwrap_or(0.0)
        } else {
            n.width.unwrap_or(0.0)
        }
    };
    let offsets = packed_offsets(
        &bucket
            .iter()
            .map(|e| along(&nodes[e.node]))
            .collect::<Vec<_>>(),
    );
    let mut f = Footprint::default();
    for (pos, e) in bucket.iter().enumerate() {
        let n = &nodes[e.node];
        let clearance = e.anchor.gap.unwrap_or(0.0);
        let half = along(n) / 2.0;
        let centre = centre_along_border(offsets[pos], horizontal, clearance, half);
        f.before = f.before.max(half - centre);
        f.after = f.after.max(centre + half);
        f.beyond = f.beyond.max(if clearance > 0.0 {
            clearance + reach(n)
        } else {
            0.0
        });
    }
    f
}

/// `anchorFootprints`: per host, per side.
pub fn anchor_footprints(
    nodes: &[LNode],
    direction: &str,
) -> HashMap<String, Vec<(Side, Footprint)>> {
    let fallback = default_final_side(direction);
    let mut out: HashMap<String, Vec<(Side, Footprint)>> = HashMap::new();
    for bucket in buckets(nodes, |a| a.side.unwrap_or(fallback)) {
        if !bucket.iter().any(|e| e.anchor.gap.is_some()) {
            continue;
        }
        let (host, side) = (bucket[0].host_id.clone(), bucket[0].side);
        let f = footprint_of(nodes, &bucket, side);
        let v = out.entry(host).or_default();
        if let Some(slot) = v.iter_mut().find(|(s, _)| *s == side) {
            slot.1 = f;
        } else {
            v.push((side, f));
        }
    }
    out
}
