// Ported from @mermaid-js/diagram-c4 13.0.0-alpha.4, `src/layout/pairs.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Where each relation runs among the others between the same two shapes: the sideways shift
//! of its line, a self-loop's place among the loops on its shape, and whether its line is
//! spaced a tag from the next.

use std::collections::HashMap;

use crate::route::{LoopPlace, pair_room};
use crate::shapes::{Outline, js_max, js_min, m};

/// A relation's place among the others between its two shapes.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Place {
    pub shift: f64,
    pub place: Option<LoopPlace>,
    pub spaced: bool,
}

struct Group {
    a: usize,
    b: usize,
    count: usize,
    step: Option<f64>,
}

/// Where each relation (`drawn`, as its two box indices into `boxes`) runs among the others
/// between the same two shapes. A self-loop gets its place among the loops on its shape; any
/// other relation moves sideways, the group spread in steps of `2 * PAIR_SHIFT` about the
/// middle (at least `tag_step` where the lines run across), shrunk to fit the room the two
/// shapes share.
pub fn pair_places(drawn: &[(usize, usize)], boxes: &[Outline], tag_step: f64) -> Vec<Place> {
    let mut groups: Vec<Group> = Vec::new();
    let mut by_ends: HashMap<(usize, usize), usize> = HashMap::new();
    let places: Vec<(usize, usize)> = drawn
        .iter()
        .map(|&(a, b)| {
            let g = match by_ends.get(&(a, b)).or_else(|| by_ends.get(&(b, a))) {
                Some(&g) => g,
                None => {
                    groups.push(Group {
                        a,
                        b,
                        count: 0,
                        step: None,
                    });
                    by_ends.insert((a, b), groups.len() - 1);
                    groups.len() - 1
                }
            };
            let nth = groups[g].count;
            groups[g].count += 1;
            (g, nth)
        })
        .collect();
    drawn
        .iter()
        .zip(places)
        .map(|(&(a, _), (gi, nth))| {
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
            let (ga, gb) = (&boxes[g.a], &boxes[g.b]);
            let wide = across(ga, gb);
            let step = *g.step.get_or_insert_with(|| {
                js_min(
                    js_max(2.0 * m::PAIR_SHIFT, if wide { tag_step } else { 0.0 }),
                    (2.0 * pair_room(ga, gb)) / (g.count as f64 - 1.0),
                )
            });
            let side = ((g.count as f64 - 1.0) / 2.0 - nth as f64) * step;
            let spaced = tag_step > 0.0 && wide && step >= tag_step;
            Place {
                shift: if a == g.a { side } else { -side },
                place: None,
                spaced,
            }
        })
        .collect()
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
