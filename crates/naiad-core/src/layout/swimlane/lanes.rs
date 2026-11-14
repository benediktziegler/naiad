// Ported from mermaid 12.3.0,
// `src/rendering-util/layout-algorithms/swimlanes/lanes.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Which groups are lanes: `buildLaneModel`.
//!
//! v12 also knows pools (groups whose `metadata.laneRole` is `pool`), but the flowchart DB
//! drops `laneRole` from a subgraph's shape data, so a swimlane diagram has none: its lanes
//! are its top-level groups.

use std::collections::{HashMap, HashSet};

use super::LNode;

/// `LaneModel`.
#[derive(Debug, Clone, Default)]
pub struct LaneModel {
    lanes: HashSet<String>,
    lane_of: HashMap<String, Option<String>>,
}

impl LaneModel {
    /// `buildLaneModel`.
    pub fn build(nodes: &[LNode]) -> Self {
        let mut parent: HashMap<&str, Option<&str>> = HashMap::new();
        for n in nodes {
            parent.insert(&n.id, n.parent_id.as_deref());
        }
        let lanes: HashSet<String> = nodes
            .iter()
            .filter(|n| n.is_group && n.parent_id.is_none())
            .map(|n| n.id.clone())
            .collect();
        let mut lane_of = HashMap::new();
        for n in nodes {
            if lane_of.contains_key(&n.id) {
                continue;
            }
            // `walk(id, lanes)`.
            let mut seen: HashSet<&str> = HashSet::from([n.id.as_str()]);
            let mut current = parent.get(n.id.as_str()).copied().flatten();
            let mut found = None;
            while let Some(c) = current {
                if seen.contains(c) {
                    break;
                }
                if lanes.contains(c) {
                    found = Some(c.to_owned());
                    break;
                }
                seen.insert(c);
                current = parent.get(c).copied().flatten();
            }
            lane_of.insert(n.id.clone(), found);
        }
        Self { lanes, lane_of }
    }

    /// `isLane`.
    pub fn is_lane(&self, id: &str) -> bool {
        self.lanes.contains(id)
    }

    /// `laneIdOf`: the lane a node is in, not counting the node itself.
    pub fn lane_id_of(&self, id: &str) -> Option<&str> {
        self.lane_of.get(id).and_then(|l| l.as_deref())
    }

    /// `isPool`: never, see the module's doc.
    pub fn is_pool(&self, _id: &str) -> bool {
        false
    }
}
