// Ported from @mermaid-js/core 13.0.0, `src/layout/swimlane/direction/lrTransform.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Turning the canonical top-to-bottom layout into LR, RL or BT.

use std::collections::{HashMap, HashSet};

use crate::jsnum;

use crate::layout::swimlane::helpers::{apply_nested_group_bounds, top_lane_title_band_height};
use crate::layout::swimlane::lanes::LaneModel;
use crate::layout::swimlane::{LNode, Layout, Rect};

fn group_depth(layout: &Layout, gi: usize, by_id: &HashMap<String, usize>) -> usize {
    let mut seen: HashSet<&str> = HashSet::from([layout.nodes[gi].id.as_str()]);
    let mut depth = 0;
    let mut parent = layout.nodes[gi].parent_id.as_deref();
    while let Some(p) = parent {
        if seen.contains(p) {
            break;
        }
        let Some(&pi) = by_id.get(p) else {
            break;
        };
        if !layout.nodes[pi].is_group {
            break;
        }
        seen.insert(p);
        depth += 1;
        parent = layout.nodes[pi].parent_id.as_deref();
    }
    depth
}

/// `boundsForChildren`: (min x, max x, min y, max y).
fn bounds_for(children: &[&LNode]) -> Option<(f64, f64, f64, f64)> {
    let (mut a, mut b, mut c, mut d) = (
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
    );
    for ch in children {
        let (Some(x), Some(y)) = (ch.x, ch.y) else {
            continue;
        };
        let (w, h) = (ch.width.unwrap_or(0.0), ch.height.unwrap_or(0.0));
        a = jsnum::min(a, x - w / 2.0);
        b = jsnum::max(b, x + w / 2.0);
        c = jsnum::min(c, y - h / 2.0);
        d = jsnum::max(d, y + h / 2.0);
    }
    (a != f64::INFINITY && c != f64::INFINITY).then_some((a, b, c, d))
}

/// `recomputeNestedGroupBounds`.
pub fn recompute_nested_group_bounds(layout: &mut Layout) {
    let by_id = layout.index();
    let mut groups: Vec<(usize, usize)> = (0..layout.nodes.len())
        .filter(|&i| layout.nodes[i].is_group && layout.nodes[i].parent_id.is_some())
        .map(|i| (i, group_depth(layout, i, &by_id)))
        .collect();
    groups.sort_by_key(|g| std::cmp::Reverse(g.1));
    for (gi, _) in groups {
        let gid = layout.nodes[gi].id.clone();
        let children: Vec<&LNode> = layout
            .nodes
            .iter()
            .filter(|n| n.parent_id.as_deref() == Some(&gid))
            .collect();
        if let Some(b) = bounds_for(&children) {
            apply_nested_group_bounds(&mut layout.nodes[gi], b, false);
        }
    }
}

/// `mirrorAxis`.
pub fn mirror_axis(layout: &mut Layout, along_x: bool) -> bool {
    let (mut min, mut max) = (f64::INFINITY, f64::NEG_INFINITY);
    for n in layout.nodes.iter().filter(|n| !n.is_group) {
        if let Some(v) = if along_x { n.x } else { n.y } {
            min = jsnum::min(min, v);
            max = jsnum::max(max, v);
        }
    }
    if !min.is_finite() || !max.is_finite() {
        return false;
    }
    let mirror = |v: f64| min + max - v;
    for n in &mut layout.nodes {
        if along_x {
            n.x = n.x.map(mirror);
        } else {
            n.y = n.y.map(mirror);
        }
        if let Some(r) = n.group_title_rect {
            n.group_title_rect = Some(if along_x {
                Rect {
                    left: mirror(r.right),
                    right: mirror(r.left),
                    ..r
                }
            } else {
                Rect {
                    top: mirror(r.bottom),
                    bottom: mirror(r.top),
                    ..r
                }
            });
        }
    }
    for e in &mut layout.edges {
        for p in e.points.iter_mut().flatten() {
            if along_x {
                p.x = mirror(p.x);
            } else {
                p.y = mirror(p.y);
            }
        }
    }
    true
}

/// `applyBtDirectionTransform`: a nested group's title stays at its top, and a lane's title
/// band stays on top (D536).
pub fn apply_bt(layout: &mut Layout) -> bool {
    if !layout.nodes.iter().any(|n| !n.is_group) {
        return true;
    }
    if !mirror_axis(layout, false) {
        return false;
    }
    recompute_nested_group_bounds(layout);
    for n in &mut layout.nodes {
        if let (Some(r), Some(y), Some(h)) = (n.group_title_rect, n.y, n.height) {
            let top = y - h / 2.0;
            n.group_title_rect = Some(Rect {
                top,
                bottom: top + (r.bottom - r.top),
                ..r
            });
        }
    }
    true
}

/// `flowAxisStretch`: the diagram's own nodes' average width over their average height, never
/// below 1.
pub fn flow_axis_stretch(nodes: &[LNode]) -> f64 {
    flow_axis_stretch_of(&nodes.iter().collect::<Vec<_>>())
}

fn flow_axis_stretch_of(nodes: &[&LNode]) -> f64 {
    let scaled: Vec<&LNode> = nodes
        .iter()
        .copied()
        .filter(|n| !n.is_group && !n.is_edge_label)
        .collect();
    if scaled.is_empty() {
        return 1.0;
    }
    let tw: f64 = scaled.iter().map(|n| n.width.unwrap_or(0.0)).sum();
    let th: f64 = scaled.iter().map(|n| n.height.unwrap_or(0.0)).sum();
    let (aw, ah) = (tw / scaled.len() as f64, th / scaled.len() as f64);
    if ah > 0.0 {
        jsnum::max(1.0, aw / ah)
    } else {
        1.0
    }
}

const LANE_TITLE_BAND: f64 = 36.0;
// Mermaid 12's band is 36 wide for its 21 px title; a taller (turned) title keeps the 15 to spare.
const LANE_TITLE_SPARE: f64 = 15.0;

/// `leftTitleBandWidth`: Mermaid 12's 36, or the tallest lane title and 15 to spare.
pub fn left_title_band_width<'a>(lanes: impl IntoIterator<Item = &'a LNode>) -> f64 {
    let mut band = LANE_TITLE_BAND;
    for lane in lanes {
        if lane.title_size.is_some() {
            band = jsnum::max(band, top_lane_title_band_height(lane) + LANE_TITLE_SPARE);
        }
    }
    band
}

/// `applyLrDirectionTransform`.
pub fn apply_lr(layout: &mut Layout, direction: &str) -> bool {
    let content: Vec<usize> = (0..layout.nodes.len())
        .filter(|&i| !layout.nodes[i].is_group)
        .collect();
    let model = LaneModel::build(&layout.nodes);
    let lanes: Vec<usize> = (0..layout.nodes.len())
        .filter(|&i| model.is_lane(&layout.nodes[i].id))
        .collect();
    let band = left_title_band_width(lanes.iter().map(|&i| &layout.nodes[i]));
    // `rotateContent`.
    let placed: Vec<usize> = content
        .iter()
        .copied()
        .filter(|&i| layout.nodes[i].x.is_some() && layout.nodes[i].y.is_some())
        .collect();
    let (mut min_x, mut min_y) = (f64::INFINITY, f64::INFINITY);
    for &i in &placed {
        let n = &layout.nodes[i];
        min_x = jsnum::min(min_x, n.x.unwrap_or(0.0));
        min_y = jsnum::min(min_y, n.y.unwrap_or(0.0));
    }
    if !min_x.is_finite() || !min_y.is_finite() {
        return false;
    }
    let stretch = flow_axis_stretch_of(
        &content
            .iter()
            .map(|&i| &layout.nodes[i])
            .collect::<Vec<_>>(),
    );
    for &i in &placed {
        let n = &mut layout.nodes[i];
        let (x0, y0) = (n.x.unwrap_or(0.0), n.y.unwrap_or(0.0));
        n.x = Some((y0 - min_y) * stretch + band);
        n.y = Some(x0 - min_x);
    }
    for e in &mut layout.edges {
        for p in e.points.iter_mut().flatten() {
            let (x0, y0) = (p.x, p.y);
            p.x = (y0 - min_y) * stretch + band;
            p.y = x0 - min_x;
        }
    }
    // RL mirrors the content before the lanes are sized, so the title band stays on the left.
    if direction == "RL" {
        mirror_axis(layout, true);
    }
    recompute_nested_group_bounds(layout);
    if lanes.is_empty() {
        return true;
    }
    let mut children: HashMap<String, Vec<LNode>> = HashMap::new();
    for n in &layout.nodes {
        if model.is_lane(&n.id) {
            continue;
        }
        let Some(lane) = model.lane_id_of(&n.id) else {
            continue;
        };
        children.entry(lane.to_owned()).or_default().push(n.clone());
    }
    let max_pad = lanes
        .iter()
        .map(|&i| layout.nodes[i].padding.unwrap_or(0.0))
        .fold(0.0_f64, |m, p| if p > m { p } else { m });
    // (lane, content top, content bottom, centre y).
    let mut bounds: Vec<(usize, f64, f64, f64)> = Vec::new();
    let (mut gmin, mut gmax) = (f64::INFINITY, f64::NEG_INFINITY);
    for &li in &lanes {
        let kids: Vec<&LNode> = children
            .get(&layout.nodes[li].id)
            .map(|v| v.iter().collect())
            .unwrap_or_default();
        let Some((a, b, c, d)) = bounds_for(&kids) else {
            continue;
        };
        gmin = jsnum::min(gmin, a);
        gmax = jsnum::max(gmax, b);
        bounds.push((li, c, d, (c + d) / 2.0));
    }
    if gmin == f64::INFINITY || gmax == f64::NEG_INFINITY {
        return true;
    }
    let full = jsnum::max(0.0, gmax - gmin);
    let hmargin = jsnum::max(max_pad, 10.0);
    let body_width = full + 2.0 * hmargin;
    let lane_width = band + body_width;
    let body_left = (gmin + gmax) / 2.0 - body_width / 2.0;
    let lane_left = body_left - band;
    let vmargin = jsnum::max(max_pad, band);
    // `placeLanes`.
    let center_x = lane_left + lane_width / 2.0;
    jsnum::sort_by(&mut bounds, |a, b| jsnum::cmp(a.3 - b.3));
    for i in 0..bounds.len() {
        let (li, ctop, cbottom, _) = bounds[i];
        let top = if i == 0 {
            ctop - vmargin
        } else {
            (bounds[i - 1].2 + ctop) / 2.0
        };
        let bottom = if i + 1 == bounds.len() {
            cbottom + vmargin
        } else {
            (cbottom + bounds[i + 1].1) / 2.0
        };
        let lane = &mut layout.nodes[li];
        lane.x = Some(center_x);
        lane.y = Some((top + bottom) / 2.0);
        lane.width = Some(lane_width);
        lane.height = Some(jsnum::max(0.0, bottom - top));
        lane.swimlane_content_top = Some(ctop);
        lane.group_title_rect = Some(Rect {
            left: lane_left,
            right: lane_left + band,
            top,
            bottom,
        });
    }
    true
}
