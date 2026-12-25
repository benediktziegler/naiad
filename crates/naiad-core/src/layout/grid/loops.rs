// Ported from @mermaid-js/layout-grid 13.0.0, `src/loops.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The shapes a self-loop can take: about a side of its box, or a mast that carries its label
//! above or below the box.

use super::scene::Rect;
use crate::jsnum::{max, min};
use crate::layout::{Point, Side, Size};

/// Between a loop's two ports (v12's `SELF_LOOP_PORT_GAP`).
const PORT_GAP: f64 = 18.0;
/// How far a loop runs before it may turn (v12's `SELF_LOOP_APPROACH`).
const APPROACH: f64 = 14.0;
/// Between the far runs of loops on one side (v12's `SELF_LOOP_TRACK_GAP`).
const TRACK: f64 = 18.0;
/// How much further apart each further loop's ports are, per end.
const STEP: f64 = 4.0;
/// How far a loop's ports keep from the corners (v12's `SELF_LOOP_CORNER_CLEARANCE`).
const CORNER: f64 = 4.0;
/// Where a loop too wide for its side turns outwards (v12's `TERMINAL_APPROACH_PX`).
const SHOULDER: f64 = 20.0;
/// Between a label and the box (v12's `GRID_LABEL_CLEARANCE`), and what a label needs beyond its
/// length.
const CLEAR: f64 = 6.0;
const MARGIN: f64 = 2.0;

/// A loop: its corners, where its label goes, and what it covers.
#[derive(Debug, Clone)]
pub(super) struct Loop {
    pub points: Vec<Point>,
    pub label: Point,
    pub bounds: Vec<Rect>,
}

/// The box around `points`.
fn around(points: &[Point]) -> Rect {
    let mut r = Rect {
        x0: f64::INFINITY,
        y0: f64::INFINITY,
        x1: f64::NEG_INFINITY,
        y1: f64::NEG_INFINITY,
    };
    for p in points {
        r.x0 = min(r.x0, p.x);
        r.y0 = min(r.y0, p.y);
        r.x1 = max(r.x1, p.x);
        r.y1 = max(r.y1, p.y);
    }
    r
}

/// The `index`-th loop on `side` of box `b`, made to carry a label of size `label` when it is
/// given one. It is about the middle of the side, or about `at` (x on top and bottom, y on left
/// and right); `tight` halves how far out it runs, for a side with a box close by.
pub(super) fn loop_on(
    b: Rect,
    side: Side,
    index: usize,
    label: Option<Size>,
    at: Option<f64>,
    tight: bool,
) -> Loop {
    let upright = matches!(side, Side::Left | Side::Right);
    let (lo, hi) = if upright { (b.y0, b.y1) } else { (b.x0, b.x1) };
    let mid = at.unwrap_or((lo + hi) / 2.0);
    // A label's length along the far run, and its depth across it.
    let size = label.unwrap_or_default();
    let (along, across) = if upright {
        (size.height, size.width)
    } else {
        (size.width, size.height)
    };
    let half = min(
        min(PORT_GAP / 2.0 + index as f64 * STEP, mid - lo),
        hi - mid,
    );
    let mut wide = half;
    let mut depth = (APPROACH + (index as f64 + 1.0) * TRACK) / if tight { 2.0 } else { 1.0 };
    if label.is_some() {
        wide = max(half, (along + 2.0 * CLEAR + MARGIN) / 2.0);
        depth = max(depth, across / 2.0 + CLEAR);
    }
    // `(along the side, out of it)` for each point.
    let local = if wide <= half || min(mid - wide - lo, hi - mid - wide) >= CORNER {
        vec![
            (mid - wide, 0.0),
            (mid - wide, depth),
            (mid + wide, depth),
            (mid + wide, 0.0),
        ]
    } else {
        depth = max(depth, SHOULDER + across / 2.0 + CLEAR);
        vec![
            (mid - half, 0.0),
            (mid - half, SHOULDER),
            (mid - wide, SHOULDER),
            (mid - wide, depth),
            (mid + wide, depth),
            (mid + wide, SHOULDER),
            (mid + half, SHOULDER),
            (mid + half, 0.0),
        ]
    };
    let (edge, sign) = match side {
        Side::Left => (b.x0, -1.0),
        Side::Right => (b.x1, 1.0),
        Side::Top => (b.y0, -1.0),
        Side::Bottom => (b.y1, 1.0),
    };
    let world = |(u, out): (f64, f64)| {
        let v = edge + sign * out;
        if upright {
            Point { x: v, y: u }
        } else {
            Point { x: u, y: v }
        }
    };
    let reach = max(wide, along / 2.0);
    Loop {
        points: local.into_iter().map(world).collect(),
        label: world((mid, depth)),
        bounds: vec![around(&[
            world((mid - reach, 0.0)),
            world((mid + reach, 0.0)),
            world((mid, depth + across / 2.0)),
        ])],
    }
}

/// Where a mast stands and leads.
#[derive(Debug, Clone, Copy)]
pub(super) struct Mast {
    /// The middle of the free stretch of the side, and its length.
    pub at: f64,
    pub room: f64,
    /// Where the label's run is, nearest the box.
    pub level: f64,
    pub up: bool,
    /// Whether the label's run leads away from the box rather than back over it.
    pub away: bool,
}

/// A loop on the left or right `side` of box `b` that carries a label of size `label` on a run
/// of its own, above or below the box: two runs out of the side, along it to `m.level`, and
/// there a level run as long as the label, with the label on it, and back.
pub(super) fn mast_on(b: Rect, side: Side, label: Size, m: Mast) -> Loop {
    let d = if m.up { -1.0 } else { 1.0 };
    let half = min(PORT_GAP / 2.0, m.room / 4.0);
    // The port the mast leads away from first has the run nearer to the box.
    let (inner, outer) = (m.at + d * half, m.at - d * half);
    let (o1, o2) = (APPROACH, APPROACH + 2.0 * half);
    let far = m.level + d * (label.height / 2.0 + CLEAR);
    let length = label.width + 2.0 * CLEAR + MARGIN;
    // The label's run starts at the run it does not have to cross.
    let (from, end) = if m.away {
        (o1, o2 + length)
    } else {
        (o2, o1 - length)
    };
    let (first, last) = if m.away {
        (inner, outer)
    } else {
        (outer, inner)
    };
    let local = [
        (first, 0.0),
        (first, from),
        (far, from),
        (far, end),
        (m.level, end),
        (m.level, o1 + o2 - from),
        (last, o1 + o2 - from),
        (last, 0.0),
    ];
    let (edge, sign) = if side == Side::Left {
        (b.x0, -1.0)
    } else {
        (b.x1, 1.0)
    };
    let world = |(u, out): (f64, f64)| Point {
        x: edge + sign * out,
        y: u,
    };
    Loop {
        points: local.into_iter().map(world).collect(),
        label: world((far, (from + end) / 2.0)),
        bounds: vec![
            around(&[world((outer, 0.0)), world((m.level, o2))]),
            around(&[
                world((m.level, from)),
                world((far + (d * label.height) / 2.0, end)),
            ]),
        ],
    }
}
