// Ported from @mermaid-js/diagram-c4 13.0.0-beta.5, `src/layout/gaps.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The gaps between row neighbours that labelled relations join, widened to hold their tags
//! (D679).

use std::collections::HashMap;

use crate::labels::{measure_label, step_for, tag_end_clear, tag_step_of};
use crate::layout::Ctx;
use crate::model::C4Model;
use crate::pairs::{Stack, stack_of};
use crate::shapes::{Form, Outline, js_max, js_min, m, port_box};

/// An element as the gaps see it: its alias and its size and form.
pub(crate) struct GapNode<'a> {
    pub(crate) alias: &'a str,
    pub(crate) w: f64,
    pub(crate) h: f64,
    pub(crate) form: Form,
}

/// A tag on a line between two elements: as wide as it is drawn across a gap, and the step it
/// needs.
#[derive(Clone, Copy)]
struct Tag {
    w: f64,
    step: f64,
}

/// The `gap_after` of every element that labelled relations join to the next element of its
/// group (`rows`: each group's elements, as node indices, in order). The lines between them
/// stand as [`stack_of`] says for the room the two shapes share across: in one column the gap
/// holds the widest tag; staggered it holds the widest tag at each end side by side,
/// `TAG_CLEAR` apart; each with `tag_end_clear` at both ends.
pub(crate) fn widen_for_labels(
    ctx: &Ctx<'_>,
    model: &C4Model,
    rows: &[&[usize]],
    nodes: &[GapNode<'_>],
) -> Vec<(usize, f64)> {
    let between = tags_by_pair(ctx, model, nodes);
    let mut out = Vec::new();
    for row in rows {
        for i in 0..row.len().saturating_sub(1) {
            let (p, q) = (row[i], row[i + 1]);
            let key = if p <= q { (p, q) } else { (q, p) };
            if let Some(tags) = between.get(&key) {
                out.push((p, gap_for(tags, shared_room(&nodes[p], &nodes[q]))));
            }
        }
    }
    out
}

/// The room the lines between two row neighbours spread over, either side of their middle.
fn shared_room(p: &GapNode<'_>, q: &GapNode<'_>) -> f64 {
    let side = |n: &GapNode<'_>| {
        port_box(&Outline {
            x: 0.0,
            y: 0.0,
            width: n.w,
            height: n.h,
            form: n.form,
        })
        .height
    };
    js_max(0.0, js_min(side(p), side(q)) / 2.0 - m::PORT_INSET)
}

/// The gap the tags (in the order their lines are spread) need, their lines spread over `room`;
/// 0 when none is labelled.
fn gap_for(tags: &[Tag], room: f64) -> f64 {
    let widest = |parity: usize| {
        tags.iter()
            .enumerate()
            .filter(|(i, _)| i % 2 == parity)
            .fold(0.0, |w, (_, t)| js_max(w, t.w))
    };
    let both = js_max(widest(0), widest(1));
    if both == 0.0 {
        return 0.0;
    }
    let step = tags
        .iter()
        .fold(f64::NEG_INFINITY, |s, t| js_max(s, t.step));
    let stagger = stack_of(tags.len(), room, step) == Stack::Stagger;
    let across = if stagger {
        widest(0) + widest(1) + m::TAG_CLEAR
    } else {
        both
    };
    across + 2.0 * tag_end_clear()
}

/// The tags on the relations between each two elements, either way, in statement order, by
/// the pair: each as wide as it is drawn on a line across a gap (`NARROW` where every text
/// wraps), 0 without a label, and the step it needs.
fn tags_by_pair(
    ctx: &Ctx<'_>,
    model: &C4Model,
    nodes: &[GapNode<'_>],
) -> HashMap<(usize, usize), Vec<Tag>> {
    // The element each alias names: the first in the model with it.
    let mut first: HashMap<&str, usize> = HashMap::new();
    for (i, n) in nodes.iter().enumerate() {
        first.entry(n.alias).or_insert(i);
    }
    let mut out: HashMap<(usize, usize), Vec<Tag>> = HashMap::new();
    let base = tag_step_of(ctx);
    for (index, rel) in model.relations.iter().enumerate() {
        let (Some(&a), Some(&b)) = (first.get(rel.from.as_str()), first.get(rel.to.as_str()))
        else {
            continue;
        };
        if a == b {
            continue;
        }
        let measured = measure_label(ctx, model, rel, index, m::NARROW);
        let key = if a <= b { (a, b) } else { (b, a) };
        out.entry(key).or_default().push(Tag {
            w: measured.as_ref().map_or(0.0, |m| m.lw),
            step: step_for(base, measured.as_ref()),
        });
    }
    out
}
