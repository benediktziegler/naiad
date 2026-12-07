// Ported from @mermaid-js/diagram-block 13.0.0-beta.5, `src/layout/edge-label.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Where an edge label's tag goes (#1362). The tag is centred on the centres' midpoint, where
//! v12 put the label (D441). Where the tag there would sit on a block's border, or wholly
//! inside a block it does not belong to, it slides along its edge to the nearest spot where it
//! is clear of both and leaves both arrowheads in view. Where no such spot exists, it stays at
//! the midpoint, as before.

use std::collections::HashSet;

use naiad_core::jsnum::hypot;
use naiad_core::shared::arrowheads::{Heads, Reach, marker_reach, marker_trim};

use crate::layout::{Placed, PlacedEdge, Rect};
use crate::model::BlockEdge;
use crate::shapes::{Point, clip_outline};

/// The clearance a slid tag keeps from every border, px.
const LABEL_CLEARANCE: f64 = 2.0;
/// The step between the points tried round a tag's rim and along its edge, px.
const LABEL_RIM_STEP: f64 = 1.0;
/// Every this many spots along the edge is tried first.
const LABEL_SLIDE_STRIDE: f64 = 4.0;

/// Whether `p` is inside `b`'s outline: every block shape is star-shaped about its centre, so
/// the centre itself is inside.
fn inside(b: &Placed, p: Point) -> bool {
    let Some(outline) = &b.outline else {
        return false;
    };
    let dx = p.x - b.centre.x;
    let dy = p.y - b.centre.y;
    if dx == 0.0 && dy == 0.0 {
        return true;
    }
    let exit = clip_outline(outline, dx, dy);
    hypot(dx, dy) < hypot(exit.x, exit.y)
}

fn meets(a: &Rect, b: &Rect) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

/// Whether `a` lies within `b`.
fn within(a: &Rect, b: &Rect) -> bool {
    a.x >= b.x && a.y >= b.y && a.x + a.width <= b.x + b.width && a.y + a.height <= b.y + b.height
}

/// The points around `r`'s rim, at most `step` apart.
fn rim(r: &Rect, step: f64) -> Vec<Point> {
    let nx = (r.width / step).ceil().max(1.0) as usize;
    let ny = (r.height / step).ceil().max(1.0) as usize;
    let mut out = Vec::with_capacity(2 * (nx + ny));
    for i in 0..=nx {
        let x = r.x + (r.width * i as f64) / nx as f64;
        out.push(Point { x, y: r.y });
        out.push(Point {
            x,
            y: r.y + r.height,
        });
    }
    for j in 1..ny {
        let y = r.y + (r.height * j as f64) / ny as f64;
        out.push(Point { x: r.x, y });
        out.push(Point {
            x: r.x + r.width,
            y,
        });
    }
    out
}

#[derive(PartialEq, Eq)]
enum Against {
    Cross,
    In,
    Out,
}

/// Where `r` is against `b`'s outline: `Cross` when part of its rim is inside and part
/// outside, or the whole block is under it; `In` when all of its rim is inside; `Out`
/// otherwise.
fn against(b: &Placed, r: &Rect) -> Against {
    if b.outline.is_none() || !meets(r, &b.bbox) {
        return Against::Out;
    }
    if within(&b.bbox, r) {
        return Against::Cross;
    }
    let mut seen = None;
    for p in rim(r, LABEL_RIM_STEP) {
        let now = inside(b, p);
        match seen {
            None => seen = Some(now),
            Some(s) if s != now => return Against::Cross,
            _ => {}
        }
    }
    if seen == Some(true) {
        Against::In
    } else {
        Against::Out
    }
}

/// `r` grown by `g` on every side.
fn grown(r: &Rect, g: f64) -> Rect {
    Rect {
        x: r.x - g,
        y: r.y - g,
        width: r.width + 2.0 * g,
        height: r.height + 2.0 * g,
    }
}

/// The blocks and the ones a tag may sit inside.
struct Field<'a> {
    blocks: &'a [Placed],
    homes: HashSet<usize>,
}

/// Whether the tag at `r`, kept `g` from every border, crosses none and is inside no block
/// but its homes.
fn clear(r: &Rect, g: f64, field: &Field<'_>) -> bool {
    let room = grown(r, g);
    !field.blocks.iter().enumerate().any(|(i, b)| {
        let at = against(b, &room);
        at == Against::Cross || (at == Against::In && !field.homes.contains(&i))
    })
}

/// Whether `r` overlaps the box an arrowhead is drawn in: `reach` from `end` along the unit
/// `u` (pointing into the line), and its side each way across it. Tested on the four axes of
/// the two boxes.
fn over_head(r: &Rect, end: Point, u: Point, reach: Reach) -> bool {
    if reach.back.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
        return false;
    }
    let along = reach.back / 2.0;
    let c = Point {
        x: end.x + u.x * along,
        y: end.y + u.y * along,
    };
    let hw = r.width / 2.0;
    let hh = r.height / 2.0;
    let dx = r.x + hw - c.x;
    let dy = r.y + hh - c.y;
    let ax = u.x.abs();
    let ay = u.y.abs();
    dx.abs() < hw + ax * along + ay * reach.side
        && dy.abs() < hh + ay * along + ax * reach.side
        && (dx * u.x + dy * u.y).abs() < along + hw * ax + hh * ay
        && (dy * u.x - dx * u.y).abs() < reach.side + hw * ay + hh * ax
}

/// JavaScript `Math.round`.
fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// The spot nearest `home` among `hi` and `lo`, `lo + 1`, … below `hi` where `ok` holds; ties
/// go to `hi`, then to the lower spot. Every `LABEL_SLIDE_STRIDE`th spot is tried first; spot
/// by spot is tried only where a spot as near as the first that held can be. A clear stretch
/// narrower than the stride, with tried spots that do not hold on both sides, is not found.
fn nearest_spot(lo: f64, hi: f64, home: f64, mut ok: impl FnMut(f64) -> bool) -> Option<f64> {
    let mut spots = vec![hi];
    let mut k = lo;
    while k < hi {
        spots.push(k);
        k += LABEL_RIM_STEP;
    }
    let away = |k: f64| (k - home).abs();
    // Stable, as JavaScript's sort.
    spots.sort_by(|a, b| {
        (away(*a) - away(*b))
            .partial_cmp(&0.0)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let stride = LABEL_SLIDE_STRIDE;
    let step = LABEL_RIM_STEP;
    let first = spots
        .iter()
        .copied()
        .find(|&k| (k == hi || js_round((k - lo) / step) % stride == 0.0) && ok(k))?;
    // A clear spot nearer than `first` and not in a stretch narrower than the stride is less
    // than a stride nearer: the stretch reaches a tried spot no nearer than `first`.
    let d = away(first);
    spots
        .iter()
        .copied()
        .find(|&k| away(k) > d - stride * step && (k == first || ok(k)))
}

/// An edge's straight track: its ends, the room its heads take and the boxes they are drawn in.
#[derive(Clone, Copy)]
struct Track {
    s: Point,
    t: Point,
    head_start: f64,
    head_end: f64,
    reach_start: Reach,
    reach_end: Reach,
}

/// The tag at `room` slid along `track` to the spot nearest where it is that keeps `g` from
/// every border, is inside no block but its homes, and is over neither head; `None` when there
/// is none. On `side` 0 its centre stays on the line; on -1 or 1 it is moved across the line,
/// to that side of it, until it keeps `g` from it.
fn slide(room: &Rect, track: &Track, g: f64, field: &Field<'_>, side: f64) -> Option<Rect> {
    let Track { s, t, .. } = *track;
    let len = hypot(t.x - s.x, t.y - s.y);
    if len.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
        return None;
    }
    let u = Point {
        x: (t.x - s.x) / len,
        y: (t.y - s.y) / len,
    };
    let ax = u.x.abs();
    let ay = u.y.abs();
    // How far the grown tag on the line reaches along it each side of its centre; beside the
    // line it covers neither tip, so its centre may go anywhere along it.
    let half = if side == 0.0 {
        let across = if ax > 0.0 {
            (room.width / 2.0 + g) / ax
        } else {
            f64::INFINITY
        };
        let down = if ay > 0.0 {
            (room.height / 2.0 + g) / ay
        } else {
            f64::INFINITY
        };
        naiad_core::jsnum::min(across, down)
    } else {
        0.0
    };
    let lo = if side == 0.0 {
        half + track.head_start
    } else {
        0.0
    };
    let hi = if side == 0.0 {
        len - half - track.head_end
    } else {
        len
    };
    if lo > hi {
        return None;
    }
    let home = (room.x + room.width / 2.0 - s.x) * u.x + (room.y + room.height / 2.0 - s.y) * u.y;
    // How far the centre moves across the line: the grown tag's reach across it.
    let off = side * ((room.width / 2.0 + g) * ay + (room.height / 2.0 + g) * ax);
    let at = |k: f64| Rect {
        x: s.x + u.x * k - u.y * off - room.width / 2.0,
        y: s.y + u.y * k + u.x * off - room.height / 2.0,
        ..*room
    };
    let back = Point { x: -u.x, y: -u.y };
    let ok = |r: &Rect| {
        !over_head(&grown(r, g), s, u, track.reach_start)
            && !over_head(&grown(r, g), t, back, track.reach_end)
            && clear(r, g, field)
    };
    let k = nearest_spot(lo, hi, home, |spot| ok(&at(spot)))?;
    Some(at(k))
}

/// The squared distance between the centres of `a` and `b`.
fn apart(a: &Rect, b: &Rect) -> f64 {
    (a.x + a.width / 2.0 - b.x - b.width / 2.0).powi(2)
        + (a.y + a.height / 2.0 - b.y - b.height / 2.0).powi(2)
}

/// The tag slid beside its line, on the side where it moves least (the first on a tie).
fn beside(room: &Rect, track: &Track, field: &Field<'_>) -> Option<Rect> {
    let g = LABEL_CLEARANCE;
    let one = slide(room, track, g, field, -1.0);
    let other = slide(room, track, g, field, 1.0);
    match (one, other) {
        (Some(one), Some(other)) => Some(if apart(&other, room) < apart(&one, room) {
            other
        } else {
            one
        }),
        (one, other) => one.or(other),
    }
}

/// The tag `room` (centred on the edge) as placed: where it is when it crosses no block border
/// and is inside no block but its homes. Else slid along the edge to the nearest spot that is
/// and is over neither arrowhead, keeping the clearance from the borders where the edge has
/// room for it; else beside the line; else slid as far only as leaves the heads' tips in view
/// (it may then cover a corner of a head); else where it is.
fn clear_tag(room: &Rect, track: &Track, field: &Field<'_>) -> Rect {
    if clear(room, 0.0, field) {
        return *room;
    }
    let g = LABEL_CLEARANCE;
    let tips = Track {
        reach_start: Reach::default(),
        reach_end: Reach::default(),
        ..*track
    };
    slide(room, track, g, field, 0.0)
        .or_else(|| slide(room, track, 0.0, field, 0.0))
        .or_else(|| beside(room, track, field))
        .or_else(|| slide(room, &tips, g, field, 0.0))
        .or_else(|| slide(room, &tips, 0.0, field, 0.0))
        .unwrap_or(*room)
}

/// `i` and the blocks that hold it, innermost first.
fn lineage(blocks: &[Placed], i: Option<usize>) -> Vec<usize> {
    let mut out = Vec::new();
    let mut at = i;
    while let Some(k) = at.filter(|&k| k < blocks.len()) {
        out.push(k);
        at = blocks[k].parent;
    }
    out
}

/// The blocks `e`'s tag may sit inside: its ends and the composites that hold both.
fn homes_of(e: &BlockEdge, blocks: &[Placed]) -> HashSet<usize> {
    let from = lineage(blocks, blocks.iter().position(|b| b.id == e.start));
    let to = lineage(blocks, blocks.iter().position(|b| b.id == e.end));
    let mut homes: HashSet<usize> = from.iter().copied().filter(|b| to.contains(b)).collect();
    for b in [from.first(), to.first()].into_iter().flatten() {
        homes.insert(*b);
    }
    homes
}

/// Every straight edge's tag placed by [`clear_tag`]; loops and edges without one as they are.
pub fn clear_tags(edges: &mut [PlacedEdge], model: &[BlockEdge], blocks: &[Placed], heads: &Heads) {
    for e in edges.iter_mut() {
        if e.is_loop {
            continue;
        }
        let Some(label) = e.label.as_mut() else {
            continue;
        };
        let edge = &model[e.edge];
        let (Some(&s), Some(&t)) = (e.points.first(), e.points.last()) else {
            continue;
        };
        let track = Track {
            s,
            t,
            head_start: marker_trim(&edge.arrow_type_start, heads),
            head_end: marker_trim(&edge.arrow_type_end, heads),
            reach_start: marker_reach(&edge.arrow_type_start, heads),
            reach_end: marker_reach(&edge.arrow_type_end, heads),
        };
        let field = Field {
            blocks,
            homes: homes_of(edge, blocks),
        };
        label.rect = clear_tag(&label.rect, &track, &field);
    }
}
