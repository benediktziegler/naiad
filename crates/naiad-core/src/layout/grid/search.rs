// Ported from @mermaid-js/layout-grid 13.0.0, `src/search.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The search for one route over the lattice: A* whose states are a crossing and the direction
//! the route runs there, with what a route pays for turns, crossings and shared lines.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use super::lattice::{Lattice, NONE};
use super::lines::STUB;
use super::ports::Port;
use super::router::Limits;
use super::scene::Rect;
use crate::jsnum::max;

// What a route pays for, in px of length.
/// A turn.
const TURN: f64 = 30.0;
/// A turn less than `STUB` from the port the route left or reaches.
const SHORT: f64 = 120.0;
/// A turn on a line another route runs on.
const TOUCH: f64 = 20.0;
/// Crossing another route.
const CROSS: f64 = 20.0;
/// Running along an arc another route runs along: this much, and `SHARE_PX` per px.
const SHARE: f64 = 150.0;
const SHARE_PX: f64 = 3.0;
/// Running through an arc of another edge's label.
const LABEL: f64 = 400.0;

const CLOSED: u8 = 1;
/// The route has not turned yet.
const FIRST: u8 = 2;
const GOAL: u8 = 4;
/// A port of the source: the route leaves it straight.
const START: u8 = 8;

const NO_STATE: u32 = u32::MAX;

/// The search's arrays, kept from one route to the next; an entry counts only when its `epoch`
/// is `now`.
pub(super) struct Workspace {
    cost: Vec<f64>,
    parent: Vec<u32>,
    epoch: Vec<u32>,
    run: Vec<f32>,
    flags: Vec<u8>,
    goal: Vec<u32>,
    goal_cost: Vec<f64>,
    now: u32,
    /// The groups a route may run through, by 1 + box index.
    open: Vec<u32>,
}

impl Workspace {
    pub fn new(l: &Lattice, boxes: usize) -> Self {
        let states = l.count() * 4;
        Self {
            cost: vec![0.0; states],
            parent: vec![0; states],
            epoch: vec![0; states],
            run: vec![0.0; states],
            flags: vec![0; states],
            goal: vec![0; states],
            goal_cost: vec![0.0; states],
            now: 0,
            open: vec![0; boxes + 1],
        }
    }
}

/// What to search for.
pub(super) struct Query<'a> {
    pub from: &'a [Port],
    pub to: &'a [Port],
    /// The box to reach, and whether the route starts inside it.
    pub goal: Rect,
    pub inside: bool,
    /// 1 + the edge's index, whose own label is free to run through.
    pub own: u32,
    /// The groups the route may run through.
    pub open: &'a [usize],
    /// Where the route may turn; `None`: anywhere.
    pub turns: Option<&'a [Rect]>,
}

/// What a search came to.
pub(super) enum Found {
    /// The cheapest route's crossings, one per arc.
    Route(Vec<u32>),
    /// There is no route at all.
    None,
    /// The budget ran out before the search knew.
    Budget,
}

/// A queued state: by estimated cost, then by distance left, then first in first out.
struct Entry {
    f: f64,
    h: f64,
    n: u32,
    state: u32,
}

impl Ord for Entry {
    fn cmp(&self, o: &Self) -> Ordering {
        // `BinaryHeap` pops the greatest.
        let by = |a: f64, b: f64| b.partial_cmp(&a).unwrap_or(Ordering::Equal);
        by(self.f, o.f).then(by(self.h, o.h)).then(o.n.cmp(&self.n))
    }
}

impl PartialOrd for Entry {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

impl PartialEq for Entry {
    fn eq(&self, o: &Self) -> bool {
        self.cmp(o) == Ordering::Equal
    }
}

impl Eq for Entry {}

struct Run<'a> {
    l: &'a Lattice,
    ws: &'a mut Workspace,
    q: &'a Query<'a>,
    heap: BinaryHeap<Entry>,
    pushed: u32,
    best: Option<u32>,
}

/// A state's crossing and direction.
fn parts(state: u32) -> (usize, usize) {
    ((state >> 2) as usize, (state & 3) as usize)
}

/// The least a route that runs in direction `dir` at crossing `v` still costs to the goal box:
/// the distance to the box, and a turn for each turn it cannot do without. It needs none where
/// its run ends on the box, one where a turn brings it onto such a run, and else two.
fn left(l: &Lattice, q: &Query<'_>, v: usize, dir: usize) -> f64 {
    if q.inside {
        return 0.0;
    }
    let g = q.goal;
    let (x, y) = (l.x[v], l.y[v]);
    let dx = max(max(g.x0 - x, 0.0), x - g.x1);
    let dy = max(max(g.y0 - y, 0.0), y - g.y1);
    // Along the run and across it: how far the box is, and whether the run points away from it.
    let (at, lo, hi, across) = if dir & 1 == 0 {
        (x, g.x0, g.x1, dy)
    } else {
        (y, g.y0, g.y1, dx)
    };
    let behind = if dir < 2 { at > hi } else { at < lo };
    let turns = if behind {
        2.0
    } else if across == 0.0 {
        0.0
    } else {
        1.0
    };
    dx + dy + turns * TURN
}

impl Run<'_> {
    fn queue(&mut self, f: f64, h: f64, state: u32) {
        self.heap.push(Entry {
            f,
            h,
            n: self.pushed,
            state,
        });
        self.pushed += 1;
    }

    /// What the move along `arc` to crossing `to` costs beyond its length and its turn.
    fn traffic(&self, level: bool, arc: usize, to: usize, length: f64) -> f64 {
        let l = self.l;
        let (used, label, crossing) = if level {
            (l.used_h[arc], l.label_h[arc], l.upright_at[to])
        } else {
            (l.used_v[arc], l.label_v[arc], l.level_at[to])
        };
        let mut cost = 0.0;
        if used > 0 {
            cost += SHARE + SHARE_PX * length;
        }
        if label != 0 && label != self.q.own {
            cost += LABEL;
        }
        if crossing > 0 {
            cost += CROSS;
        }
        cost
    }

    /// Whether the route may turn at crossing `v` out of a run in direction `dir`: a line
    /// crosses the run there, and the query lets the route turn there.
    fn may_turn(&self, v: usize, dir: usize) -> bool {
        let next = self.l.next[v];
        if next[(dir + 1) & 3] == NONE && next[(dir + 3) & 3] == NONE {
            return false;
        }
        let (x, y) = (self.l.x[v], self.l.y[v]);
        self.q.turns.is_none_or(|turns| {
            turns
                .iter()
                .any(|t| x >= t.x0 && x <= t.x1 && y >= t.y0 && y <= t.y1)
        })
    }

    /// Writes a cheaper way to `target` and queues it.
    fn reach(&mut self, target: u32, from: u32, cost: f64, run: f64, flags: u8) {
        let now = self.ws.now;
        let t = target as usize;
        if self.ws.epoch[t] == now && (self.ws.flags[t] & CLOSED != 0 || self.ws.cost[t] <= cost) {
            return;
        }
        self.ws.epoch[t] = now;
        self.ws.cost[t] = cost;
        self.ws.parent[t] = from;
        self.ws.run[t] = run as f32;
        self.ws.flags[t] = flags;
        let goal = flags & GOAL != 0;
        if goal && self.best.is_none_or(|b| cost < self.ws.cost[b as usize]) {
            self.best = Some(target);
        }
        let h = if goal {
            0.0
        } else {
            let (v, dir) = parts(target);
            left(self.l, self.q, v, dir)
        };
        self.queue(cost + h, h, target);
    }

    /// What a turn at `state` costs.
    fn turn_cost(&self, state: u32) -> f64 {
        let (at, _) = parts(state);
        let s = state as usize;
        let mut cost = TURN;
        if self.ws.flags[s] & FIRST != 0 && f64::from(self.ws.run[s]) < STUB {
            cost += SHORT;
        }
        if self.l.level_at[at] > 0 || self.l.upright_at[at] > 0 {
            cost += TOUCH;
        }
        cost
    }

    /// Follows the run out of `state` in direction `dir` to the next crossing where the route
    /// can end or turn, and reaches that. Crossings a run can only pass are not states of their
    /// own.
    fn follow(&mut self, state: u32, dir: usize) {
        let l = self.l;
        let (mut at, heading) = parts(state);
        let s = state as usize;
        let level = dir & 1 == 0;
        let mut cost = self.ws.cost[s];
        let mut run = 0.0;
        let mut flags = 0;
        if dir == heading {
            run = f64::from(self.ws.run[s]);
            flags = self.ws.flags[s] & FIRST;
        } else {
            cost += self.turn_cost(state);
        }
        loop {
            let next = l.next[at][dir];
            if next == NONE {
                return;
            }
            let to = next as usize;
            let arc = if dir < 2 { at } else { to };
            // A group that is shut to this edge ends the run.
            let owner = if level { l.box_h[arc] } else { l.box_v[arc] };
            if owner != 0 && self.ws.open[owner as usize] != self.ws.now {
                return;
            }
            let length = if level {
                (l.x[to] - l.x[at]).abs()
            } else {
                (l.y[to] - l.y[at]).abs()
            };
            at = to;
            cost += length + self.traffic(level, arc, at, length);
            run += length;
            let target = next * 4 + dir as u32;
            if self.ws.goal[target as usize] == self.ws.now {
                let goal = self.ws.goal_cost[target as usize];
                let short = if run < STUB { SHORT } else { 0.0 };
                self.reach(target, state, cost + goal + short, run, GOAL);
                return;
            }
            if self.may_turn(at, dir) {
                self.reach(target, state, cost, run, flags);
                return;
            }
        }
    }

    /// Relaxes the three or fewer runs out of `state`.
    fn expand(&mut self, state: u32) {
        let (_, dir) = parts(state);
        let start = self.ws.flags[state as usize] & START != 0;
        for next in 0..4 {
            if next == dir ^ 2 || (start && next != dir) {
                continue;
            }
            self.follow(state, next);
        }
    }

    /// The crossings from the port the route left to `state`, one per arc.
    fn trace(&self, state: u32) -> Vec<u32> {
        let mut out = vec![state >> 2];
        let mut s = state;
        loop {
            let parent = self.ws.parent[s as usize];
            if parent == NO_STATE {
                break;
            }
            let to = parent >> 2;
            let back = (s & 3) as usize ^ 2;
            let mut v = s >> 2;
            while v != to {
                v = self.l.next[v as usize][back];
                if v == NONE {
                    break;
                }
                out.push(v);
            }
            s = parent;
        }
        out.reverse();
        out
    }

    /// Queues the ports the route may leave from.
    fn seed(&mut self) {
        for p in self.q.from {
            let state = p.at * 4 + p.dir as u32;
            let s = state as usize;
            if self.ws.epoch[s] == self.ws.now && self.ws.cost[s] <= p.cost {
                continue;
            }
            self.ws.epoch[s] = self.ws.now;
            self.ws.cost[s] = p.cost;
            self.ws.parent[s] = NO_STATE;
            self.ws.run[s] = 0.0;
            self.ws.flags[s] = FIRST | START;
            let h = left(self.l, self.q, p.at as usize, p.dir);
            self.queue(p.cost + h, h, state);
        }
    }
}

/// The cheapest route for `q`, within `limits`.
pub(super) fn search(l: &Lattice, ws: &mut Workspace, q: &Query<'_>, limits: &mut Limits) -> Found {
    ws.now += 1;
    for &g in q.open {
        ws.open[g + 1] = ws.now;
    }
    for p in q.to {
        let state = p.at as usize * 4 + p.dir;
        ws.goal[state] = ws.now;
        ws.goal_cost[state] = p.cost;
    }
    let mut r = Run {
        l,
        ws,
        q,
        heap: BinaryHeap::new(),
        pushed: 0,
        best: None,
    };
    r.seed();
    let mut expanded = 0;
    while let Some(Entry { state, .. }) = r.heap.pop() {
        let flags = r.ws.flags[state as usize];
        if flags & CLOSED != 0 {
            continue;
        }
        if flags & GOAL != 0 {
            return Found::Route(r.trace(state));
        }
        expanded += 1;
        // A route that is there is taken once the search has done `enough`: it may not be the
        // cheapest.
        if let Some(best) = r.best
            && (expanded > limits.enough || limits.total == 0)
        {
            return Found::Route(r.trace(best));
        }
        if expanded > limits.search || limits.total == 0 {
            return Found::Budget;
        }
        limits.total -= 1;
        r.ws.flags[state as usize] = flags | CLOSED;
        r.expand(state);
    }
    Found::None
}
