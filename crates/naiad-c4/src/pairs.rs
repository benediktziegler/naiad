// Ported from @mermaid-js/diagram-c4 13.0.0-beta.5, `src/layout/pairs.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Where each relation runs among the others between the same two shapes: the sideways shift
//! of its line, a self-loop's place among the loops on its shape, and whether its line is
//! spaced a tag from the next.

use std::collections::HashMap;

use crate::route::{LoopPlace, pair_room};
use crate::shapes::{Outline, js_max, js_min, m};

/// Which end of its line a staggered tag keeps to (D679).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stagger {
    Start,
    End,
}

/// A relation's place among the others between its two shapes.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Place {
    pub shift: f64,
    pub place: Option<LoopPlace>,
    /// Its line carries a tag among others between the same two shapes (D679).
    pub tagged: bool,
    /// Its line is spaced from the next, a tag apart or staggered.
    pub spaced: bool,
    /// The end a staggered tag keeps to.
    pub stagger: Option<Stagger>,
}

/// How tags on `count` lines `tag_step` apart fit in `room` either side of their middle: in one
/// column, staggered at the two ends, or squeezed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stack {
    Column,
    Stagger,
    Squeezed,
}

/// How `count` tags `tag_step` apart stand in `room` either side of their middle.
pub fn stack_of(count: usize, room: f64, tag_step: f64) -> Stack {
    let span = js_max(0.0, count as f64 - 1.0) * tag_step;
    if span <= 2.0 * room {
        return Stack::Column;
    }
    if span / 2.0 <= 2.0 * room {
        Stack::Stagger
    } else {
        Stack::Squeezed
    }
}

struct Group {
    a: usize,
    b: usize,
    count: usize,
    tag_step: f64,
    step: Option<f64>,
}

/// Where each relation (`drawn`, as its two box indices into `boxes` and its tag step) runs
/// among the others between the same two shapes. A self-loop gets its place among the loops on
/// its shape; any other relation moves sideways, the group spread in steps of `2 * PAIR_SHIFT`
/// about the middle (at least the group's largest tag step where the lines run across and carry
/// tags), shrunk to fit the room the two shapes share; down to half a tag the tags are
/// staggered along their lines (D679).
pub fn pair_places(drawn: &[(usize, usize, f64)], boxes: &[Outline]) -> Vec<Place> {
    let mut groups: Vec<Group> = Vec::new();
    let mut by_ends: HashMap<(usize, usize), usize> = HashMap::new();
    let places: Vec<(usize, usize)> = drawn
        .iter()
        .map(|&(a, b, tag_step)| {
            let g = match by_ends.get(&(a, b)).or_else(|| by_ends.get(&(b, a))) {
                Some(&g) => g,
                None => {
                    groups.push(Group {
                        a,
                        b,
                        count: 0,
                        tag_step: 0.0,
                        step: None,
                    });
                    by_ends.insert((a, b), groups.len() - 1);
                    groups.len() - 1
                }
            };
            groups[g].tag_step = js_max(groups[g].tag_step, tag_step);
            let nth = groups[g].count;
            groups[g].count += 1;
            (g, nth)
        })
        .collect();
    drawn
        .iter()
        .zip(places)
        .map(|(&(a, ..), (gi, nth))| {
            let g = &mut groups[gi];
            if g.a == g.b {
                return Place {
                    place: Some(LoopPlace {
                        nth,
                        count: g.count,
                    }),
                    ..Place::default()
                };
            }
            if g.count < 2 {
                return Place::default();
            }
            place_in(g, nth, a, boxes)
        })
        .collect()
}

/// The `nth` line between two shapes, drawn from `a`: shifted to its step, and, where the lines
/// carry tags, spaced a tag apart or staggered (D679). An even line's tag keeps to the group's
/// first shape, an odd one's to the other, so neighbouring tags stand at opposite ends.
fn place_in(g: &mut Group, nth: usize, a: usize, boxes: &[Outline]) -> Place {
    let (ga, gb) = (&boxes[g.a], &boxes[g.b]);
    let tagged = g.tag_step > 0.0 && across(ga, gb);
    let tag_step = g.tag_step;
    let count = g.count;
    let step = *g.step.get_or_insert_with(|| {
        js_min(
            js_max(2.0 * m::PAIR_SHIFT, if tagged { tag_step } else { 0.0 }),
            (2.0 * pair_room(ga, gb)) / (count as f64 - 1.0),
        )
    });
    let side = ((count as f64 - 1.0) / 2.0 - nth as f64) * step;
    let shift = if a == g.a { side } else { -side };
    let mut place = Place {
        shift,
        ..Place::default()
    };
    if !tagged {
        return place;
    }
    place.tagged = true;
    if step < tag_step / 2.0 {
        return place;
    }
    place.spaced = true;
    if step >= tag_step {
        return place;
    }
    let at_first = nth.is_multiple_of(2);
    place.stagger = Some(if at_first == (a == g.a) {
        Stagger::Start
    } else {
        Stagger::End
    });
    place
}

/// Whether `outer` holds `inner`.
fn contains(outer: &Outline, inner: &Outline) -> bool {
    outer.x <= inner.x
        && outer.y <= inner.y
        && outer.x + outer.width >= inner.x + inner.width
        && outer.y + outer.height >= inner.y + inner.height
}

/// Whether lines between `a` and `b` run more across than up and down.
fn across(a: &Outline, b: &Outline) -> bool {
    if contains(a, b) || contains(b, a) {
        return false;
    }
    let dx = b.x + b.width / 2.0 - (a.x + a.width / 2.0);
    let dy = b.y + b.height / 2.0 - (a.y + a.height / 2.0);
    dx.abs() > dy.abs()
}
