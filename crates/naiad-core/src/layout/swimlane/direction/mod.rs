// Ported from mermaid 12.3.0,
// `src/rendering-util/layout-algorithms/swimlanes/postProcessing.ts`, with @mermaid-js/core
// 13.0.0's spike removal and edge-end cropping passes.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! `postProcessSwimlaneLayout`: the direction transform and the clean-up passes after
//! routing. (`validateSwimlanesLayout`, which upstream runs after them, only logs.)

pub mod aligned;
pub mod detour;
pub mod edge_end_crop;
pub mod endpoint;
pub mod geometry;
pub mod label;
pub mod lane_containment;
pub mod lr_transform;
pub mod materialized;
pub mod nudge;
pub mod sibling;
pub mod spike_removal;
pub mod terminal;
pub mod terminal_geometry;
pub mod terminal_leg;

use std::collections::HashMap;

use crate::jsnum;

use super::Layout;

/// `nodeByIdMap`: JavaScript's `Map` from id to node, which keeps an id at its first place
/// but holds the last node with it.
#[derive(Debug, Clone, Default)]
pub struct NodeMap {
    order: Vec<usize>,
    index: HashMap<String, usize>,
}

impl NodeMap {
    /// The map of a node list.
    pub fn new(nodes: &[super::LNode]) -> Self {
        let mut order: Vec<usize> = Vec::new();
        let mut index: HashMap<String, usize> = HashMap::new();
        let mut slot: HashMap<String, usize> = HashMap::new();
        for (i, n) in nodes.iter().enumerate() {
            match slot.get(&n.id) {
                Some(&s) => order[s] = i,
                None => {
                    slot.insert(n.id.clone(), order.len());
                    order.push(i);
                }
            }
            index.insert(n.id.clone(), i);
        }
        Self { order, index }
    }

    /// The node with an id.
    pub fn get(&self, id: &str) -> Option<usize> {
        self.index.get(id).copied()
    }

    /// The nodes in the map's order.
    pub fn values(&self) -> impl Iterator<Item = usize> + '_ {
        self.order.iter().copied()
    }
}

/// `Number.prototype.toFixed(digits)`.
pub fn to_fixed(v: f64, digits: usize) -> String {
    if !v.is_finite() || v.abs() >= 1e21 {
        return jsnum::to_string(v);
    }
    let a = v.abs();
    let body = match scaled(a, digits) {
        Some(n) => {
            let s = n.to_string();
            if digits == 0 {
                s
            } else {
                let s = format!("{s:0>width$}", width = digits + 1);
                let (int, frac) = s.split_at(s.len() - digits);
                format!("{int}.{frac}")
            }
        }
        None => {
            // JavaScript rounds the exact value half up, Rust half to even: they differ on
            // ties only.
            let wide = format!("{a:.*}", digits + 60);
            let cut = wide.len() - 60;
            let tail = &wide[cut..];
            let body = if tail.starts_with('5') && tail[1..].bytes().all(|b| b == b'0') {
                increment_decimal(&wide[..cut])
            } else {
                format!("{a:.digits$}")
            };
            body.trim_end_matches('.').to_owned()
        }
    };
    if v < 0.0 { format!("-{body}") } else { body }
}

/// What `to_fixed(v, digits)` writes, as a value that compares as the text does: the sign
/// and the scaled digits, or the text itself where that does not fit.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum FixedKey {
    /// Whether the text has a minus sign, and its digits as one integer.
    Scaled(bool, u128),
    /// The text.
    Text(String),
}

/// The key of `to_fixed(v, digits)`.
pub fn to_fixed_key(v: f64, digits: usize) -> FixedKey {
    if v.is_finite()
        && v.abs() < 1e21
        && let Some(n) = scaled(v.abs(), digits)
    {
        return FixedKey::Scaled(v < 0.0, n);
    }
    FixedKey::Text(to_fixed(v, digits))
}

/// `a * 10^digits` (finite, not negative, below 1e21) rounded half up, computed exactly
/// from the float's binary form; `None` when it does not fit the arithmetic.
fn scaled(a: f64, digits: usize) -> Option<u128> {
    if digits > 17 {
        return None;
    }
    let bits = a.to_bits();
    let exp = ((bits >> 52) & 0x7ff) as i32;
    let frac = bits & ((1u64 << 52) - 1);
    // a = m * 2^e.
    let (m, e) = if exp == 0 {
        (frac, -1074)
    } else {
        (frac | (1u64 << 52), exp - 1075)
    };
    let p = 10u128.pow(digits as u32);
    if e >= 0 {
        // An integer below 1e21: times 10^17 it still fits.
        return Some((u128::from(m) << e) * p);
    }
    // m < 2^53 and 10^17 < 2^57.
    let q = u128::from(m) * p;
    let shift = (-e) as u32;
    if shift >= 128 {
        return Some(0);
    }
    let int = q >> shift;
    let rem = q & ((1u128 << shift) - 1);
    // Half up: the remainder is at least half of 2^shift.
    Some(if rem >= 1u128 << (shift - 1) {
        int + 1
    } else {
        int
    })
}

/// Adds one unit in the last place to a decimal string.
fn increment_decimal(s: &str) -> String {
    let mut bytes: Vec<u8> = s.bytes().collect();
    let mut i = bytes.len();
    loop {
        if i == 0 {
            bytes.insert(0, b'1');
            break;
        }
        i -= 1;
        match bytes[i] {
            b'.' => continue,
            b'9' => bytes[i] = b'0',
            d => {
                bytes[i] = d + 1;
                break;
            }
        }
    }
    String::from_utf8(bytes).unwrap_or_default()
}

/// `postProcessSwimlaneLayout`.
pub fn post_process(layout: &mut Layout, direction: &str) {
    let has_content = layout.nodes.iter().any(|n| !n.is_group);
    if (direction == "LR" || direction == "RL")
        && has_content
        && !lr_transform::apply_lr(layout, direction)
    {
        return;
    }
    if direction == "BT" && has_content && !lr_transform::apply_bt(layout) {
        return;
    }
    for e in &mut layout.edges {
        if e.is_layout_only {
            continue;
        }
        let Some(p) = e.points.as_deref().filter(|p| p.len() >= 2) else {
            continue;
        };
        e.points = Some(geometry::simplify(geometry::orthogonalize(p)));
    }
    let Layout { nodes, edges, .. } = layout;
    detour::simplify_detoured_edges(edges, nodes);
    sibling::straighten_collinear_sibling_detours(edges, nodes);
    sibling::port_swap_to_l_shape(edges, nodes);
    let map = NodeMap::new(nodes);
    label::anchor_labels_to_polyline(edges, nodes, &map);
    endpoint::clip_edge_endpoints(edges, nodes, &map);
    terminal::collapse_short_terminal_stub(edges, nodes, &map);
    nudge::nudge_shared_interior_subpaths(edges, nodes, &map);
    materialized::separate_shared_rendered_terminal_lanes(edges, nodes, &map);
    materialized::collapse_redundant_rectangular_doglegs(edges, nodes, &map);
    materialized::lift_obstacle_hugging_same_side_rails(edges, nodes, &map);
    materialized::swap_destination_terminal_tails(edges, nodes, &map);
    let finalize = |edges: &mut Vec<super::LEdge>, nodes: &mut Vec<super::LNode>| {
        materialized::resolve_rendered_orthogonal_crossings(edges, nodes, &map);
        materialized::separate_shared_rendered_terminal_lanes(edges, nodes, &map);
        materialized::reassign_crossing_external_rail_channels(edges, nodes, &map);
        materialized::shortcut_redundant_orthogonal_jogs(edges, nodes, &map);
        label::anchor_labels_to_polyline(edges, nodes, &map);
        endpoint::prepare_edge_endpoints(edges, nodes, &map);
        materialized::lift_obstacle_hugging_same_side_rails(edges, nodes, &map);
        // v13 (#634): labels are anchored by now; move rails that run along another edge's
        // label.
        materialized::lift_rails_off_foreign_edge_labels(edges, nodes, &map);
        label::anchor_labels_to_polyline(edges, nodes, &map);
        endpoint::prepare_edge_endpoints(edges, nodes, &map);
    };
    finalize(edges, nodes);
    nudge::nudge_shared_interior_subpaths(edges, nodes, &map);
    finalize(edges, nodes);
    // `alignTerminalLegsAndRefresh`.
    let straightened = aligned::straighten_aligned_cross_lane_edges(edges, nodes, &map);
    if terminal_leg::align_terminal_legs_to_ports(edges, nodes, &map) || straightened {
        label::anchor_labels_to_polyline(edges, nodes, &map);
        endpoint::prepare_edge_endpoints(edges, nodes, &map);
    }
    // Only now: a spike left between the cleanup rounds shows the next round a crossing to move
    // the edge away from, and cutting it early leaves that edge running through a node.
    if spike_removal::collapse_route_spikes(edges) {
        label::anchor_labels_to_polyline(edges, nodes, &map);
        endpoint::prepare_edge_endpoints(edges, nodes, &map);
    }
    for _ in 0..2 {
        materialized::lift_top_lane_title_bands_above_rails(edges, nodes, &map, direction);
        materialized::shift_left_lane_title_bands_left_of_rails(edges, nodes, &map, direction);
    }
    let originals = edge_end_crop::crop_edge_ends_to_shapes(edges, nodes, &map);
    if !originals.is_empty() {
        let cut: Vec<usize> = originals.iter().map(|(k, _)| *k).collect();
        endpoint::prepare_edge_endpoints_at(edges, &cut, nodes, &map);
        edge_end_crop::revert_unsafe_crops(edges, &originals, nodes, &map);
        label::anchor_labels_to_polyline(edges, nodes, &map);
        edge_end_crop::restore_labelled_detours(edges, &originals, nodes, &map);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_fixed_matches_javascript() {
        assert_eq!(to_fixed(0.25, 1), "0.3");
        assert_eq!(to_fixed(-0.25, 1), "-0.3");
        assert_eq!(to_fixed(0.05, 1), "0.1");
        assert_eq!(to_fixed(-0.0, 1), "0.0");
        assert_eq!(to_fixed(-0.04, 1), "-0.0");
        assert_eq!(to_fixed(9.95, 1), "9.9");
        assert_eq!(to_fixed(9.75, 1), "9.8");
        assert_eq!(to_fixed(99.5, 0), "100");
        assert_eq!(to_fixed(1.0005, 3), "1.000");
        assert_eq!(to_fixed(2.5, 0), "3");
        assert_eq!(to_fixed(12.0, 3), "12.000");
        assert_eq!(to_fixed(1.0625, 3), "1.063");
        assert_eq!(to_fixed(5e-324, 3), "0.000");
    }

    /// The exact value's digits, rounded half up by hand.
    fn slow(v: f64, digits: usize) -> String {
        let a = v.abs();
        let wide = format!("{a:.*}", digits + 1100);
        let cut = wide.len() - 1100;
        let tail = &wide[cut..];
        let up = tail.as_bytes()[0] >= b'5';
        let body = if up {
            increment_decimal(&wide[..cut])
        } else {
            wide[..cut].to_owned()
        };
        let body = body.trim_end_matches('.').to_owned();
        if v < 0.0 { format!("-{body}") } else { body }
    }

    #[test]
    fn fixed_keys_compare_as_the_text() {
        let vs = [
            0.0,
            -0.0,
            -0.0004,
            0.0004,
            1.0005,
            1.0004999,
            1.001,
            -1.001,
            2e21,
            f64::NAN,
            1.2345,
        ];
        for a in vs {
            for b in vs {
                assert_eq!(
                    to_fixed_key(a, 3) == to_fixed_key(b, 3),
                    to_fixed(a, 3) == to_fixed(b, 3),
                    "{a} {b}"
                );
            }
        }
    }

    #[test]
    fn to_fixed_matches_exact_rounding() {
        let mut x: u64 = 0x9e37_79b9_7f4a_7c15;
        for i in 0..20_000u64 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let digits = (i % 7) as usize * 3 % 19;
            // Ties (multiples of 1/16, 1/1024) and arbitrary values.
            let v = match i % 4 {
                0 => (x % 100_000) as f64 / 16.0,
                1 => (x % 1_000_000) as f64 / 1024.0 - 400.0,
                2 => (x >> 1) as f64 * 1e-3,
                _ => f64::from_bits(x % 0x4100_0000_0000_0000),
            };
            assert_eq!(to_fixed(v, digits), slow(v, digits), "{v:e} {digits}");
        }
    }
}
