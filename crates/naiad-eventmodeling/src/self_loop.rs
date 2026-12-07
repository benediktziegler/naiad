// Ported from @mermaid-js/diagram-eventmodeling 13.0.0-beta.5, `src/layout/self-loop.ts`, with
// the Liang–Barsky clip of `@mermaid-js/shared/src/layout/segment-clip.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Self-loop placement and cross-lane departure points (D659, D743, #1457).
//!
//! Relations leaving one side of a box leave from distinct points, ordered by where they meet
//! their targets. When a box has a self loop under its bottom edge, the loop hangs under the
//! bottom-right corner by default (D659) with bottom departures left of it. If any departure
//! would cross that loop, the loop moves to the bottom-left corner (mirrored, arrowhead on the
//! outer leg) — or to the centre of the bottom edge when an incoming upward relation crowds the
//! bottom-left corner and no `under` route uses the middle — while bottom departures leave from
//! v12's ⅔ rightward. Because every relation runs from an earlier box to a later one, both moved
//! positions stay strictly left of every downward departure and its target.

use std::collections::{HashMap, HashSet};

use naiad_core::jsnum;

use crate::layout::{
    BoxLayout, LaneLayout, Point, Rect, TARGET_ANCHOR, departure, departure_before_loop,
    metrics as m, share,
};
use crate::structure::StructRelation;

/// The part of the segment from `p` by `d` that lies in the closed box, as `(enter, leave)`;
/// `None` when it misses the box (Liang–Barsky).
pub fn clip_segment(
    p: Point,
    d: Point,
    (x0, y0, x1, y1): (f64, f64, f64, f64),
) -> Option<(f64, f64)> {
    let mut enter = 0.0f64;
    let mut leave = 1.0f64;
    for (d, room) in [
        (-d.x, p.x - x0),
        (d.x, x1 - p.x),
        (-d.y, p.y - y0),
        (d.y, y1 - p.y),
    ] {
        if d == 0.0 {
            if room < 0.0 {
                return None;
            }
        } else if d < 0.0 {
            enter = jsnum::max(enter, room / d);
        } else {
            leave = jsnum::min(leave, room / d);
        }
    }
    (enter <= leave).then_some((enter, leave))
}

/// Whether the segment from `p` to `q` meets the closed box `r` (its outline included).
pub fn segment_meets(p: Point, q: Point, r: Rect) -> bool {
    clip_segment(
        p,
        Point {
            x: q.x - p.x,
            y: q.y - p.y,
        },
        (r.x, r.y, r.x + r.width, r.y + r.height),
    )
    .is_some()
}

/// Whether a relation between lanes runs up; `None` for one within a lane.
pub fn upward(r: &StructRelation, boxes: &[BoxLayout], lanes: &[LaneLayout]) -> Option<bool> {
    let s = &boxes[r.source];
    let t = &boxes[r.target];
    if s.lane == t.lane {
        return None;
    }
    let lane_y = |l: usize| lanes.get(l).map_or(0.0, |l: &LaneLayout| l.rect.y);
    Some(lane_y(s.lane) > lane_y(t.lane))
}

/// One cross-lane relation leaving a side of its box.
#[derive(Debug, Clone, Copy)]
struct Outgoing {
    k: usize,
    target_x: f64,
    target_y: f64,
}

/// One placed departure: the relation and where it leaves.
#[derive(Debug, Clone, Copy)]
struct Placed {
    k: usize,
    from_x: f64,
    target_x: f64,
    target_y: f64,
}

/// An incoming upward relation into a looped box.
#[derive(Debug, Clone, Copy)]
struct Arrival {
    from_x: f64,
    from_y: f64,
}

/// The departure points of the cross-lane relations, and the `(from, to)` legs of every self
/// loop, keeping bottom-side departures from crossing their box's loop (#1457).
pub struct Departures {
    /// Where each cross-lane relation leaves its source.
    pub departures: HashMap<usize, f64>,
    /// The legs of each looped box's loop, by box index.
    pub loops: HashMap<usize, (f64, f64)>,
}

/// Plans the departure points and the self loops' legs.
pub fn plan_departures(
    relations: &[StructRelation],
    boxes: &[BoxLayout],
    lanes: &[LaneLayout],
    under_boxes: &HashSet<usize>,
) -> Departures {
    let (tops, bottoms, looped) = collect_sides(relations, boxes, lanes);
    let mut departures = free_departures(&tops, &bottoms, &looped, boxes);
    let arrivals = collect_arrivals(relations, boxes, lanes, &looped, &departures);
    let mut loops = HashMap::new();
    // In box order, as upstream's `Set` keeps its insertion order of relations.
    let mut ordered: Vec<usize> = looped.iter().copied().collect();
    ordered.sort_unstable();
    for box_ in ordered {
        let s = boxes[box_].rect;
        let downs = sort_outgoing(bottoms.get(&box_).cloned().unwrap_or_default());
        let empty = Vec::new();
        let chosen = choose_loop(
            s,
            &downs,
            arrivals.get(&box_).unwrap_or(&empty),
            under_boxes.contains(&box_),
        );
        loops.insert(box_, chosen.legs);
        for d in chosen.placed {
            departures.insert(d.k, d.from_x);
        }
    }
    Departures { departures, loops }
}

fn sort_outgoing(mut list: Vec<Outgoing>) -> Vec<Outgoing> {
    list.sort_by(|a, b| {
        a.target_x
            .partial_cmp(&b.target_x)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.k.cmp(&b.k))
    });
    list
}

type Sides = (
    HashMap<usize, Vec<Outgoing>>,
    HashMap<usize, Vec<Outgoing>>,
    HashSet<usize>,
);

/// Groups the cross-lane departures by source box and side, and records the looped boxes.
fn collect_sides(relations: &[StructRelation], boxes: &[BoxLayout], lanes: &[LaneLayout]) -> Sides {
    let mut tops: HashMap<usize, Vec<Outgoing>> = HashMap::new();
    let mut bottoms: HashMap<usize, Vec<Outgoing>> = HashMap::new();
    let mut looped = HashSet::new();
    for (k, r) in relations.iter().enumerate() {
        if r.source == r.target {
            looped.insert(r.source);
            continue;
        }
        let Some(up) = upward(r, boxes, lanes) else {
            continue;
        };
        let t = boxes[r.target].rect;
        let side = if up { &mut tops } else { &mut bottoms };
        side.entry(r.source).or_default().push(Outgoing {
            k,
            target_x: t.x + share(t.width, TARGET_ANCHOR),
            target_y: if up { t.y + t.height } else { t.y },
        });
    }
    (tops, bottoms, looped)
}

/// The departures of every side without a self loop (all tops, and the bottoms of the boxes
/// without one).
fn free_departures(
    tops: &HashMap<usize, Vec<Outgoing>>,
    bottoms: &HashMap<usize, Vec<Outgoing>>,
    looped: &HashSet<usize>,
    boxes: &[BoxLayout],
) -> HashMap<usize, f64> {
    let mut out = HashMap::new();
    let place = |box_: usize, list: &Vec<Outgoing>, out: &mut HashMap<usize, f64>| {
        let s = boxes[box_].rect;
        let ordered = sort_outgoing(list.clone());
        for (i, o) in ordered.iter().enumerate() {
            out.insert(o.k, s.x + departure(s.width, i, ordered.len()));
        }
    };
    let mut keys: Vec<usize> = tops.keys().copied().collect();
    keys.sort_unstable();
    for box_ in keys {
        place(box_, &tops[&box_], &mut out);
    }
    let mut keys: Vec<usize> = bottoms.keys().copied().collect();
    keys.sort_unstable();
    for box_ in keys {
        if !looped.contains(&box_) {
            place(box_, &bottoms[&box_], &mut out);
        }
    }
    out
}

/// The incoming `up` relations into the looped boxes, using the top departures placed above.
fn collect_arrivals(
    relations: &[StructRelation],
    boxes: &[BoxLayout],
    lanes: &[LaneLayout],
    looped: &HashSet<usize>,
    departures: &HashMap<usize, f64>,
) -> HashMap<usize, Vec<Arrival>> {
    let mut arrivals: HashMap<usize, Vec<Arrival>> = HashMap::new();
    for (k, r) in relations.iter().enumerate() {
        if !looped.contains(&r.target) || upward(r, boxes, lanes) != Some(true) {
            continue;
        }
        let Some(&from_x) = departures.get(&k) else {
            continue;
        };
        arrivals.entry(r.target).or_default().push(Arrival {
            from_x,
            from_y: boxes[r.source].rect.y,
        });
    }
    arrivals
}

/// Which side of its box's bottom edge a self loop hangs from.
enum Side {
    Right,
    Left,
    Center,
}

fn loop_legs(s: Rect, side: &Side) -> (f64, f64) {
    match side {
        Side::Right => {
            let to = s.x + s.width - m::SELF_LOOP_INSET;
            (to - m::SELF_LOOP_WIDTH, to)
        }
        Side::Left => {
            let to = s.x + m::SELF_LOOP_INSET;
            (to + m::SELF_LOOP_WIDTH, to)
        }
        Side::Center => {
            let from = s.x + (s.width - m::SELF_LOOP_WIDTH) / 2.0;
            (from, from + m::SELF_LOOP_WIDTH)
        }
    }
}

fn loop_rect(s: Rect, (from, to): (f64, f64), pad: f64) -> Rect {
    let lo = jsnum::min(from, to) - pad;
    let hi = jsnum::max(from, to) + pad;
    Rect {
        x: lo,
        y: s.y + s.height,
        width: hi - lo,
        height: m::SELF_LOOP_DEPTH,
    }
}

fn clears_downs(s: Rect, legs: (f64, f64), placed: &[Placed]) -> bool {
    let box_ = loop_rect(s, legs, 0.0);
    let bottom = s.y + s.height;
    placed.iter().all(|d| {
        !segment_meets(
            Point {
                x: d.from_x,
                y: bottom,
            },
            Point {
                x: d.target_x,
                y: d.target_y,
            },
            box_,
        )
    })
}

fn clears_ups(s: Rect, legs: (f64, f64), ups: &[Arrival]) -> bool {
    let box_ = loop_rect(s, legs, m::HEAD_WIDTH / 2.0);
    let target = Point {
        x: s.x + share(s.width, TARGET_ANCHOR),
        y: s.y + s.height,
    };
    ups.iter().all(|u| {
        !segment_meets(
            Point {
                x: u.from_x,
                y: u.from_y,
            },
            target,
            box_,
        )
    })
}

struct Chosen {
    legs: (f64, f64),
    placed: Vec<Placed>,
}

fn choose_loop(s: Rect, downs: &[Outgoing], ups: &[Arrival], has_under: bool) -> Chosen {
    let placed_at = |f: &dyn Fn(usize) -> f64| -> Vec<Placed> {
        downs
            .iter()
            .enumerate()
            .map(|(i, d)| Placed {
                k: d.k,
                from_x: f(i),
                target_x: d.target_x,
                target_y: d.target_y,
            })
            .collect()
    };
    let right_legs = loop_legs(s, &Side::Right);
    let right_placed = placed_at(&|i| s.x + departure_before_loop(s.width, i, downs.len()));
    if clears_downs(s, right_legs, &right_placed) {
        return Chosen {
            legs: right_legs,
            placed: right_placed,
        };
    }
    let placed = placed_at(&|i| s.x + departure(s.width, i, downs.len()));
    let left_legs = loop_legs(s, &Side::Left);
    if has_under || clears_ups(s, left_legs, ups) {
        return Chosen {
            legs: left_legs,
            placed,
        };
    }
    let center_legs = loop_legs(s, &Side::Center);
    Chosen {
        legs: if clears_ups(s, center_legs, ups) {
            center_legs
        } else {
            left_legs
        },
        placed,
    }
}
