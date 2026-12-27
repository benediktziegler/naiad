// Ported from @mermaid-js/layout-grid 13.0.0, `src/lines.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The lines routes may run on, and where each is open: through the boxes edges end at, in the
//! gaps between boxes, around each container's content and beside group titles.

use super::scene::{Kind, Rect, Scene, sort_numbers};
use crate::jsnum::{cmp, max, min, sort_by};
use crate::layout::Point;

/// How far a port keeps from the corners of its box (v12's `ROUTE_CLEARANCE_PX`).
pub(super) const CORNER: f64 = 6.0;
/// The least distance a lane beside a box keeps from the box border, clear of the arrowheads.
const CLEAR: f64 = 22.0;
/// The least length of a route's first and last run before `COST.stub` applies.
pub(super) const STUB: f64 = 18.0;
/// Between two lanes of one gap.
const LANE: f64 = 12.0;
/// Lanes around a container's content.
const OUTER: usize = 2;
/// Between two slots of one side (v12's `LANE_SEPARATION_PX`).
pub(super) const SLOT: f64 = 8.0;
/// Between the ports of unrelated edges on one side (v12's `EDGE_CLEARANCE_PX`).
pub(super) const APART: f64 = 24.0;
/// Lines closer than this to a line that must be there are left out.
const NEAR: f64 = 2.0;

/// What the edges ask of the lines through a box.
#[derive(Debug, Clone, Default)]
pub(super) struct Demand {
    /// How many edge ends the box has.
    pub degree: usize,
    /// Lanes off the middle.
    pub offsets: Vec<f64>,
    pub xs: Vec<f64>,
    pub ys: Vec<f64>,
}

/// A line and where it is open: along `lo` to `hi` outside every box (`solid`), and from each
/// end of that stretch on to the first box (`rays`).
#[derive(Debug, Clone, Copy)]
pub(super) struct Track {
    pub upright: bool,
    pub at: f64,
    pub lo: f64,
    pub hi: f64,
    pub solid: bool,
    pub rays: bool,
}

/// The lines of the lattice, in order, and the tracks that open them.
pub(super) struct Lines {
    pub xs: Vec<f64>,
    pub ys: Vec<f64>,
    pub tracks: Vec<Track>,
}

fn span(r: &Rect, x: bool) -> [f64; 2] {
    if x { [r.x0, r.x1] } else { [r.y0, r.y1] }
}

/// `spans` in order, with those that touch or overlap joined.
pub(super) fn merged(mut spans: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    sort_by(&mut spans, |a, b| cmp(a[0] - b[0]).then(cmp(a[1] - b[1])));
    let mut out: Vec<[f64; 2]> = Vec::with_capacity(spans.len());
    for [lo, hi] in spans {
        match out.last_mut() {
            Some(last) if lo <= last[1] => last[1] = max(last[1], hi),
            _ => out.push([lo, hi]),
        }
    }
    out
}

/// The lanes of the gap from `lo` to `hi`: its middle, and one to either side where the gap
/// leaves the room and the lines are not `coarse`.
fn lanes(lo: f64, hi: f64, coarse: bool, mut out: impl FnMut(f64)) {
    let half = (hi - lo) / 2.0;
    if half <= 0.0 {
        return;
    }
    out(lo + half);
    let off = min(LANE, half - CLEAR);
    if !coarse && off >= SLOT {
        out(lo + half - off);
        out(lo + half + off);
    }
}

/// Outer lanes on one side (`dir` is -1 below `edge`, 1 above it), starting `CLEAR` out and
/// inside `limit` if set; a single lane at the bound in a tight container.
fn outer_lanes(edge: f64, dir: f64, limit: Option<f64>, count: usize, mut out: impl FnMut(f64)) {
    let bound = limit.map_or(f64::INFINITY, |limit| (limit - edge) * dir - CORNER);
    for k in 0..count {
        let off = CLEAR + k as f64 * LANE;
        if off <= bound {
            out(edge + dir * off);
        } else if k == 0 && bound >= LANE {
            out(edge + dir * bound);
        }
    }
}

/// Lanes along the x axis (`x`) or the y axis for the boxes of one container, open along the
/// container's extent the other way: in each gap between the boxes, and on each side of them
/// all, inside `limit`.
fn gap_lanes(
    rects: &[Rect],
    x: bool,
    limit: Option<[f64; 2]>,
    along: [f64; 2],
    coarse: bool,
    out: &mut Vec<Track>,
) {
    let m = merged(rects.iter().map(|r| span(r, x)).collect());
    let (Some(first), Some(last)) = (m.first(), m.last()) else {
        return;
    };
    let mut add = |at: f64| {
        out.push(Track {
            upright: x,
            at,
            lo: along[0],
            hi: along[1],
            solid: true,
            rays: false,
        });
    };
    for w in m.windows(2) {
        lanes(w[0][1], w[1][0], coarse, &mut add);
    }
    let count = if coarse { 1 } else { OUTER };
    outer_lanes(first[0], -1.0, limit.map(|l| l[0]), count, &mut add);
    outer_lanes(last[1], 1.0, limit.map(|l| l[1]), count, &mut add);
}

/// Lanes in the gaps between boxes that share a band on the other axis: between the items
/// stacked in one cell, and through an empty cell, where [`gap_lanes`] has none.
fn band_lanes(rects: &[Rect], x: bool, coarse: bool, out: &mut Vec<Track>) {
    let mut sorted = rects.to_vec();
    sort_by(&mut sorted, |a, b| cmp(span(a, !x)[0] - span(b, !x)[0]));
    let mut flush = |band: &mut Vec<[f64; 2]>, lo: f64, hi: f64| {
        for w in merged(std::mem::take(band)).windows(2) {
            lanes(w[0][1], w[1][0], coarse, |at| {
                out.push(Track {
                    upright: x,
                    at,
                    lo,
                    hi,
                    solid: true,
                    rays: true,
                });
            });
        }
    };
    let mut band = Vec::new();
    let mut start = 0.0;
    let mut end = f64::NEG_INFINITY;
    for r in &sorted {
        let [lo, hi] = span(r, !x);
        if lo > end {
            flush(&mut band, start, end);
            start = lo;
        }
        band.push(span(r, x));
        end = max(end, hi);
    }
    flush(&mut band, start, end);
}

/// Where the lines through a box with `demand` cross its side from `lo` to `hi`, besides `more`.
fn slots([lo, hi]: [f64; 2], demand: &Demand, more: &[f64], coarse: bool) -> Vec<f64> {
    let mid = (lo + hi) / 2.0;
    let room = (hi - lo) / 2.0 - CORNER;
    let mut out = vec![mid];
    out.extend_from_slice(more);
    // A second edge on the side keeps `APART` from the first where the side has the room, and a
    // slot where it does not; a box with many edges gets a further pair of slots.
    if !coarse && demand.degree > 1 && room >= SLOT {
        let o = if room >= APART { APART } else { SLOT };
        out.extend([mid - o, mid + o]);
        if demand.degree > 3 && room >= 2.0 * o {
            out.extend([mid - 2.0 * o, mid + 2.0 * o]);
        }
    }
    out.extend(
        demand
            .offsets
            .iter()
            .filter(|o| o.abs() <= room)
            .map(|o| mid + o),
    );
    out
}

/// `must` and `may` in order, without repeats; a `may` line next to another line is dropped.
fn ordered(must: Vec<f64>, may: Vec<f64>) -> Vec<f64> {
    let mut all: Vec<(f64, bool)> = must
        .into_iter()
        .map(|v| (v, true))
        .chain(may.into_iter().map(|v| (v, false)))
        .collect();
    sort_by(&mut all, |a, b| cmp(a.0 - b.0).then(b.1.cmp(&a.1)));
    let mut out: Vec<(f64, bool)> = Vec::new();
    for (v, needed) in all {
        if let Some(&(last, kept)) = out.last() {
            if needed {
                if last == v {
                    continue;
                }
                if !kept && v - last < NEAR {
                    out.pop();
                }
            } else if v - last < NEAR {
                continue;
            }
        }
        out.push((v, needed));
    }
    out.into_iter().map(|(v, _)| v).collect()
}

/// The index of the line of sorted `a` that stands for `v`: the nearest, a dropped line's
/// neighbour.
pub(super) fn line_of(a: &[f64], v: f64) -> Option<usize> {
    let i = a.partition_point(|&l| l < v);
    if a.get(i) == Some(&v) {
        return Some(i);
    }
    let before = i.checked_sub(1).filter(|&b| v - a[b] < NEAR);
    let after = Some(i).filter(|&k| k < a.len() && a[k] - v < NEAR);
    match (before, after) {
        (Some(b), Some(k)) if v - a[b] <= a[k] - v => Some(b),
        (b, k) => k.or(b),
    }
}

/// The tracks through the boxes that edges end at (`demands`, by box index).
fn box_tracks(scene: &Scene<'_>, demands: &[Demand], coarse: bool) -> Vec<Track> {
    let mut out = Vec::new();
    for (b, demand) in scene.boxes.iter().zip(demands) {
        if demand.degree == 0 {
            continue;
        }
        // An edge between a group and a box in it runs inside the group.
        let solid = b.kind == Kind::Group;
        for (upright, more) in [(true, &demand.xs), (false, &demand.ys)] {
            let [lo, hi] = span(&b.rect, !upright);
            for at in slots(span(&b.rect, upright), demand, more, coarse) {
                out.push(Track {
                    upright,
                    at,
                    lo,
                    hi,
                    solid,
                    rays: true,
                });
            }
        }
    }
    out
}

/// A lane on each side of every group's title, through the group and on from it, so that a route
/// into the group on its title's side has a line that is clear of the title.
fn title_lanes(scene: &Scene<'_>, out: &mut Vec<Track>) {
    for (group, title) in scene.titles.iter().enumerate() {
        let Some(title) = *title else { continue };
        let g = scene.boxes[group].rect;
        let t = scene.boxes[title].rect;
        for at in [t.x0 - NEAR, t.x1 + NEAR] {
            if at < g.x0 + CORNER || at > g.x1 - CORNER {
                continue;
            }
            out.push(Track {
                upright: true,
                at,
                lo: g.y0,
                hi: g.y1,
                solid: true,
                rays: true,
            });
        }
    }
}

/// The lanes of every container of `scene`.
fn lane_tracks(scene: &Scene<'_>, coarse: bool) -> Vec<Track> {
    let mut out = Vec::new();
    title_lanes(scene, &mut out);
    for (container, items) in &scene.children {
        let rects: Vec<Rect> = items.iter().map(|&i| scene.boxes[i].rect).collect();
        let own = container.map(|c| scene.boxes[c].rect);
        for x in [true, false] {
            let along = own.map_or([f64::NEG_INFINITY, f64::INFINITY], |r| span(&r, !x));
            let limit = own.map(|r| span(&r, x));
            gap_lanes(&rects, x, limit, along, coarse, &mut out);
            band_lanes(&rects, x, coarse, &mut out);
        }
    }
    out
}

/// The lattice lines of `scene` and where they are open; `demands` is by box index. `coarse`
/// lines are fewer, for a diagram whose lattice would be large: one lane in each gap, and
/// through each box only its centre lines and the lines its edges ask for.
///
/// Both lines through each point of `through` (naiad's `pinned` layout; the grid has none) are
/// among them.
pub(super) fn lattice_lines(
    scene: &Scene<'_>,
    demands: &[Demand],
    through: &[Point],
    coarse: bool,
) -> Lines {
    let mut tracks = box_tracks(scene, demands, coarse);
    for p in through {
        for (upright, at, on) in [(true, p.x, p.y), (false, p.y, p.x)] {
            tracks.push(Track {
                upright,
                at,
                lo: on,
                hi: on,
                solid: true,
                rays: true,
            });
        }
    }
    let free = lane_tracks(scene, coarse);
    let at = |tracks: &[Track], upright: bool| {
        tracks
            .iter()
            .filter(|t| t.upright == upright)
            .map(|t| t.at)
            .collect::<Vec<f64>>()
    };
    let xs = ordered(at(&tracks, true), at(&free, true));
    let ys = ordered(at(&tracks, false), at(&free, false));
    tracks.extend(free);
    Lines { xs, ys, tracks }
}

/// Drops repeated offsets.
pub(super) fn distinct(v: &mut Vec<f64>) {
    sort_numbers(v);
    v.dedup();
}
