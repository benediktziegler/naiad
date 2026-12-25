// Ported from @mermaid-js/layout-grid 13.0.0, `src/ports.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The ports of a box: where a line of the lattice meets one of its sides, and what each costs.

use super::lattice::{Lattice, NONE};
use super::lines::{APART, CORNER, SLOT};
use super::scene::Rect;
use crate::jsnum::{max, min};
use crate::layout::{Point, Side};

// What a port pays for, in px of route length.
/// Per px from where the edge wants its port.
const OFF: f64 = 0.5;
/// Less than `APART` from a port of another edge, or less than a slot from a parallel edge's.
const NEAR: f64 = 60.0;
/// On a port another edge has taken.
const TAKEN: f64 = 300.0;
/// Under or over a group's title.
const TITLE: f64 = 200.0;

/// The four sides by the direction that leaves each.
const SIDES: [Side; 4] = [Side::Right, Side::Bottom, Side::Left, Side::Top];

/// A port an edge has taken on a box.
#[derive(Debug, Clone, Copy)]
pub(super) struct Taken {
    pub side: Side,
    pub at: f64,
    /// The two boxes of the edge, the lower index first.
    pub pair: (usize, usize),
    /// The edge, and whether this is its source end.
    pub owner: (usize, bool),
}

/// One end of an edge to route.
pub(super) struct End<'a> {
    pub rect: Rect,
    /// Whether the other end is inside this one's box.
    pub inside: bool,
    pub want: Point,
    pub pair: (usize, usize),
    pub taken: &'a [Taken],
    pub title: Option<Rect>,
}

/// Where a route may leave or arrive: a crossing, its direction there, and what it costs.
#[derive(Debug, Clone, Copy)]
pub(super) struct Port {
    pub at: u32,
    pub dir: usize,
    pub cost: f64,
}

impl End<'_> {
    fn crowding(&self, side: Side, at: f64) -> f64 {
        let mut cost = 0.0;
        for t in self.taken.iter().filter(|t| t.side == side) {
            let d = (t.at - at).abs();
            let room = if t.pair == self.pair { SLOT } else { APART };
            if d < 0.5 {
                cost = max(cost, TAKEN);
            } else if d < room - 0.5 {
                cost = max(cost, NEAR);
            }
        }
        cost
    }

    /// Whether a port at `at` on `side` of a group points at its title.
    fn at_title(&self, side: Side, at: f64) -> bool {
        let Some(t) = self.title else { return false };
        if matches!(side, Side::Left | Side::Right) {
            return false;
        }
        let low = t.y0 - self.rect.y0 > self.rect.y1 - t.y1;
        (side == Side::Bottom) == low && at >= t.x0 && at <= t.x1
    }

    /// The side of the box that a route running in direction `dir` there leaves or reaches.
    pub fn side_of(&self, dir: usize, leaving: bool) -> Side {
        SIDES[if leaving != self.inside { dir } else { dir ^ 2 }]
    }

    /// The end's ports: `leaving` for the source, whose ports point away from the box (into it
    /// for an `inside` end), else for the target, whose ports point the way the route arrives.
    pub fn ports(&self, l: &Lattice, leaving: bool) -> Vec<Port> {
        let mut out = Vec::new();
        for (outward, side) in SIDES.into_iter().enumerate() {
            let dir = if leaving != self.inside {
                outward
            } else {
                outward ^ 2
            };
            self.side_ports(l, side, dir, leaving, &mut out);
        }
        out
    }

    /// The ports on one `side`, for a route that runs in direction `dir` there: where a line
    /// meets the side clear of its corners and runs on from it, away from the box when `leaving`.
    fn side_ports(&self, l: &Lattice, side: Side, dir: usize, leaving: bool, out: &mut Vec<Port>) {
        let b = self.rect;
        let level = matches!(side, Side::Top | Side::Bottom);
        // The lines that cross the side, and the stretch of them the side spans.
        let (index, lo, hi) = if level {
            (&l.columns, b.x0, b.x1)
        } else {
            (&l.rows, b.y0, b.y1)
        };
        let edge = match side {
            Side::Left => b.x0,
            Side::Right => b.x1,
            Side::Top => b.y0,
            Side::Bottom => b.y1,
        };
        let clear = min(CORNER, (hi - lo) / 2.0);
        let want = if level { self.want.x } else { self.want.y };
        let first = index.at.partition_point(|&v| v < lo + clear - 1e-9);
        for (k, &at) in index.at.iter().enumerate().skip(first) {
            if at > hi - clear + 1e-9 {
                break;
            }
            let Some(v) = l.crossing_on(!level, k, edge) else {
                continue;
            };
            if l.next[v as usize][if leaving { dir } else { dir ^ 2 }] == NONE {
                continue;
            }
            let title = if self.at_title(side, at) { TITLE } else { 0.0 };
            out.push(Port {
                at: v,
                dir,
                cost: OFF * (at - want).abs() + self.crowding(side, at) + title,
            });
        }
    }
}
