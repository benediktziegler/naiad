// Ported from @mermaid-js/diagram-eventmodeling 13.0.0-alpha.4, `src/layout/under.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Relations drawn under their row (D659, amends D521): a same-lane relation that skips boxes
//! of its lane, and the self loop. Planned before the lanes are stacked, in depths below each
//! lane's top, so the lanes that hold them can grow while every box keeps v12's top.
//!
//! - A relation that skips boxes leaves its source's bottom, drops to a channel `UNDER_DROP`
//!   below the lowest box bottom it spans, runs across and rises into its target's bottom.
//! - Relations whose spans overlap take channels `UNDER_STEP` apart, shorter spans higher; two
//!   that only meet at a box can share one.
//! - The ends on one box spread evenly between the ⅓ and ⅔ anchors (those whose other box is to
//!   the left first, then those to the right), so a deeper channel's legs stay outside a
//!   shallower one's run.
//! - A self loop hangs `SELF_LOOP_DEPTH` under its box's bottom edge; a relation that runs under
//!   a looped box takes a channel `UNDER_STEP` below it.

use std::collections::{HashMap, HashSet};

use naiad_core::jsnum;

use crate::layout::metrics as m;
use crate::structure::StructRelation;

/// A sized box: its lane, left edge, width and height.
#[derive(Debug, Clone, Copy)]
pub struct Sized {
    pub lane: usize,
    pub x: f64,
    pub width: f64,
    pub height: f64,
}

/// A route under a row: the x of its legs and its channel's depth below the lane's top.
#[derive(Debug, Clone, Copy)]
pub struct Under {
    pub from: f64,
    pub to: f64,
    pub depth: f64,
}

/// The planned routes, by relation index, and each lane's deepest route.
pub struct Plan {
    pub routes: HashMap<usize, Under>,
    pub depth: Vec<f64>,
}

struct Arc {
    index: usize,
    lane: usize,
    a: usize,
    b: usize,
    forward: bool,
    depth: f64,
    left: f64,
    right: f64,
}

/// A box's bottom below its lane's top: boxes sit `LANE_PADDING` below it (v12).
fn bottom_of(b: &Sized) -> f64 {
    m::LANE_PADDING + b.height
}

pub fn plan_under(relations: &[StructRelation], boxes: &[Sized], lane_count: usize) -> Plan {
    let mut rows: Vec<Vec<usize>> = vec![Vec::new(); lane_count];
    let mut place = Vec::with_capacity(boxes.len());
    for (k, b) in boxes.iter().enumerate() {
        place.push(rows[b.lane].len());
        rows[b.lane].push(k);
    }
    let mut depth = vec![0.0f64; lane_count];
    let mut looped = HashSet::new();
    for r in relations {
        if r.source != r.target {
            continue;
        }
        let Some(b) = boxes.get(r.source) else {
            continue;
        };
        looped.insert(r.source);
        depth[b.lane] = jsnum::max(depth[b.lane], bottom_of(b) + m::SELF_LOOP_DEPTH);
    }
    let mut arcs = arcs_of(relations, boxes, &place);
    let mut taken: Vec<Vec<f64>> = rows.iter().map(|r| vec![0.0; r.len()]).collect();
    for arc in &mut arcs {
        arc.depth = channel(arc, &rows[arc.lane], &mut taken[arc.lane], boxes, &looped);
        depth[arc.lane] = jsnum::max(depth[arc.lane], arc.depth);
    }
    spread_legs(&mut arcs, &rows, boxes);
    let routes = arcs
        .iter()
        .map(|arc| {
            (
                arc.index,
                Under {
                    from: if arc.forward { arc.left } else { arc.right },
                    to: if arc.forward { arc.right } else { arc.left },
                    depth: arc.depth,
                },
            )
        })
        .collect();
    Plan { routes, depth }
}

fn arcs_of(relations: &[StructRelation], boxes: &[Sized], place: &[usize]) -> Vec<Arc> {
    let mut arcs = Vec::new();
    for (index, r) in relations.iter().enumerate() {
        let (Some(s), Some(t)) = (boxes.get(r.source), boxes.get(r.target)) else {
            continue;
        };
        if s.lane != t.lane {
            continue;
        }
        let from = place[r.source];
        let to = place[r.target];
        let (a, b) = (from.min(to), from.max(to));
        if b - a > 1 {
            arcs.push(Arc {
                index,
                lane: s.lane,
                a,
                b,
                forward: from < to,
                depth: 0.0,
                left: 0.0,
                right: 0.0,
            });
        }
    }
    // Stable, as JS's sort.
    arcs.sort_by(|p, q| (p.b - p.a).cmp(&(q.b - q.a)).then(p.a.cmp(&q.a)));
    arcs
}

#[allow(clippy::needless_range_loop)]
fn channel(
    arc: &Arc,
    row: &[usize],
    gaps: &mut [f64],
    boxes: &[Sized],
    looped: &HashSet<usize>,
) -> f64 {
    let mut y = 0.0f64;
    for p in arc.a..=arc.b {
        let k = row[p];
        let bottom = bottom_of(&boxes[k]);
        y = jsnum::max(y, bottom + m::UNDER_DROP);
        // A self loop hangs under its box's bottom, so any channel under that box runs below it.
        if looped.contains(&k) {
            y = jsnum::max(y, bottom + m::SELF_LOOP_DEPTH + m::UNDER_STEP);
        }
    }
    for &g in &gaps[arc.a..arc.b] {
        if g > 0.0 {
            y = jsnum::max(y, g + m::UNDER_STEP);
        }
    }
    for g in &mut gaps[arc.a..arc.b] {
        *g = jsnum::max(*g, y);
    }
    y
}

fn spread_legs(arcs: &mut [Arc], rows: &[Vec<usize>], boxes: &[Sized]) {
    // Box index → its ends (arc, right), in first-seen order of boxes.
    let mut order: Vec<usize> = Vec::new();
    let mut ends: HashMap<usize, Vec<(usize, bool)>> = HashMap::new();
    let mut add = |k: usize, end: (usize, bool)| {
        ends.entry(k)
            .or_insert_with(|| {
                order.push(k);
                Vec::new()
            })
            .push(end);
    };
    for (i, arc) in arcs.iter().enumerate() {
        let row = &rows[arc.lane];
        add(row[arc.a], (i, true));
        add(row[arc.b], (i, false));
    }
    for k in order {
        let mut list = ends.remove(&k).unwrap_or_default();
        let rank = |&(i, right): &(usize, bool)| {
            if right { -arcs[i].depth } else { arcs[i].depth }
        };
        list.sort_by(|p, q| {
            (p.1 as u8).cmp(&(q.1 as u8)).then_with(|| {
                rank(p)
                    .partial_cmp(&rank(q))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
        });
        let b = &boxes[k];
        let lo = b.width / 3.0;
        let room = b.width * 2.0 / 3.0 - lo;
        let n = list.len() as f64;
        for (j, &(i, right)) in list.iter().enumerate() {
            let x = b.x + lo + (room * (j as f64 + 1.0)) / (n + 1.0);
            if right {
                arcs[i].left = x;
            } else {
                arcs[i].right = x;
            }
        }
    }
}
