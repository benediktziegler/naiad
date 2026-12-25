//! Lines apart, for naiad's `pinned` layout (not part of Mermaid's grid layout): the router
//! charges a route for running along another one but allows it. Where the author's boxes leave it
//! no better way, this moves one of the two runs aside when there is room.

use super::lines::SLOT;
use super::router::Routing;
use super::scene::{Kind, Rect, rect_at};
use crate::jsnum::{cmp, max, min, sort_by};
use crate::layout::{LayoutGraph, Point, RoutePoint};

/// The most boxes, labels and runs one drawing may be checked against.
const WORK: usize = 20_000_000;
/// How many slots to either side a run may move.
const SLOTS: i32 = 4;
/// What a run beside a moved one keeps of its length, so that an arrowhead still fits.
const LEG: f64 = 16.0;

/// A straight run of a route: from point `i` to the next.
#[derive(Debug, Clone, Copy)]
struct Run {
    edge: usize,
    i: usize,
    level: bool,
    at: f64,
    lo: f64,
    hi: f64,
}

fn run(edge: usize, points: &[RoutePoint], i: usize) -> Run {
    let (a, b) = (points[i], points[i + 1]);
    let level = (a.y - b.y).abs() < 0.01;
    let (at, u, v) = if level {
        (a.y, a.x, b.x)
    } else {
        (a.x, a.y, b.y)
    };
    Run {
        edge,
        i,
        level,
        at,
        lo: min(u, v),
        hi: max(u, v),
    }
}

/// Whether two runs lie closer than a slot along a common stretch.
fn close(a: &Run, b: &Run) -> bool {
    a.level == b.level
        && (a.at - b.at).abs() < SLOT - 0.5
        && min(a.hi, b.hi) - max(a.lo, b.lo) > 1.0
}

/// Whether the run touches `r`.
fn meets(run: &Run, r: &Rect) -> bool {
    let (x0, x1, y0, y1) = if run.level {
        (run.lo, run.hi, run.at, run.at)
    } else {
        (run.at, run.at, run.lo, run.hi)
    };
    x0 < r.x1 && x1 > r.x0 && y0 < r.y1 && y1 > r.y0
}

/// Moves runs that lie on another edge's run aside.
pub(super) fn separate(graph: &LayoutGraph, routing: &mut Routing<'_>) {
    let mut runs: Vec<Run> = Vec::new();
    for (k, e) in routing.edges.iter().enumerate() {
        let Some(e) = e else { continue };
        runs.extend((0..e.points.len().saturating_sub(1)).map(|i| run(k, &e.points, i)));
    }
    // Only runs on one line can lie on each other: they are neighbours once sorted.
    let mut order: Vec<usize> = (0..runs.len()).collect();
    sort_by(&mut order, |&a, &b| {
        let (a, b) = (&runs[a], &runs[b]);
        a.level
            .cmp(&b.level)
            .then(cmp(a.at - b.at))
            .then(cmp(a.lo - b.lo))
    });
    let mut work = WORK;
    let mut stuck: Vec<usize> = Vec::new();
    let mut reach: Option<(usize, f64)> = None;
    for &k in &order {
        let r = &runs[k];
        if let Some((last, hi)) = reach
            && runs[last].level == r.level
            && (runs[last].at - r.at).abs() < 0.5
            && hi - r.lo > 1.0
        {
            if runs[last].edge != r.edge {
                // The later edge gives way, or the one whose run can move at all.
                let (a, b) = if runs[last].edge > r.edge {
                    (last, k)
                } else {
                    (k, last)
                };
                stuck.push(if movable(routing, &runs[a]) { a } else { b });
            }
            if r.hi > hi {
                reach = Some((k, r.hi));
            }
        } else {
            reach = Some((k, r.hi));
        }
    }
    stuck.sort_unstable();
    stuck.dedup();
    for k in stuck {
        if movable(routing, &runs[k]) {
            shift(graph, routing, &mut runs, k, &mut work);
        }
    }
}

/// Whether a run is between two others: the first and the last hold the ports.
fn movable(routing: &Routing<'_>, r: &Run) -> bool {
    let len = routing.edges[r.edge].as_ref().map_or(0, |e| e.points.len());
    // A run through a point of the author's stays there.
    r.i > 0 && r.i + 2 < len && !routing.has_via(r.edge)
}

/// Moves run `k` to the nearest place where it lies on no other run, if there is one and the work
/// lasts.
fn shift(
    graph: &LayoutGraph,
    routing: &mut Routing<'_>,
    runs: &mut [Run],
    k: usize,
    work: &mut usize,
) {
    let old = runs[k];
    let Some(edge) = routing.edges[old.edge].clone() else {
        return;
    };
    let p = &edge.points;
    // The runs of an edge are in a row in `runs`.
    let (before, after) = (runs[k - 1], runs[k + 1]);
    let moved = |to: f64| {
        let mut q = [p[old.i - 1], p[old.i], p[old.i + 1], p[old.i + 2]];
        for point in &mut q[1..3] {
            if old.level {
                point.y = to;
            } else {
                point.x = to;
            }
        }
        q
    };
    let length = |a: RoutePoint, b: RoutePoint| (b.x - a.x) + (b.y - a.y);
    for step in (1..=SLOTS).flat_map(|n| [f64::from(n), f64::from(-n)]) {
        let to = old.at + step * SLOT;
        let q = moved(to);
        // The runs beside it keep their direction and room for an arrowhead.
        let fits = [(before, q[0], q[1]), (after, q[2], q[3])]
            .iter()
            .all(|(r, a, b)| {
                let was = length(p[r.i], p[r.i + 1]);
                let is = length(*a, *b);
                was * is > 0.0 && is.abs() >= min(was.abs(), LEG)
            });
        if !fits {
            continue;
        }
        let new: Vec<Run> = (0..3)
            .map(|i| Run {
                i: old.i - 1 + i,
                ..run(old.edge, &q, i)
            })
            .collect();
        let cost = routing.scene.boxes.len() + runs.len() + graph.edges.len();
        if *work < cost {
            return;
        }
        *work -= cost;
        let was = [before, old, after];
        let walls = routing.scene.boxes.iter().all(|b| {
            let hit = |rs: &[Run]| rs.iter().any(|r| meets(r, &b.rect));
            // A group the route already runs in is no wall.
            !hit(&new) || (b.kind != Kind::Title && hit(&was))
        });
        let lines = runs.iter().filter(|r| r.edge != old.edge).all(|r| {
            !new.iter()
                .any(|n| close(n, r) && !was.iter().any(|w| close(w, r) && w.i != old.i))
        });
        let labels = routing
            .edges
            .iter()
            .zip(&graph.edges)
            .enumerate()
            .all(|(j, (e, g))| {
                let Some(e) = e.as_ref().filter(|_| j != old.edge) else {
                    return true;
                };
                [
                    (e.label, g.label),
                    (e.start_label, g.start_label),
                    (e.end_label, g.end_label),
                ]
                .into_iter()
                .filter_map(|(at, size)| Some(rect_at(at?, size?)))
                .all(|r| !new.iter().any(|n| meets(n, &r)))
            });
        if !(walls && lines && labels) {
            continue;
        }
        if let Some(e) = &mut routing.edges[old.edge] {
            e.points[old.i] = q[1];
            e.points[old.i + 1] = q[2];
            // A label on the run goes with it.
            for at in [&mut e.label, &mut e.start_label, &mut e.end_label]
                .into_iter()
                .flatten()
            {
                carry(at, &old, to);
            }
        }
        for (i, n) in new.into_iter().enumerate() {
            runs[k - 1 + i] = n;
        }
        return;
    }
}

/// Moves a label that lies on `run` to `to`.
fn carry(label: &mut Point, run: &Run, to: f64) {
    let (across, along) = if run.level {
        (&mut label.y, label.x)
    } else {
        (&mut label.x, label.y)
    };
    if (*across - run.at).abs() < 0.5 && along >= run.lo && along <= run.hi {
        *across = to;
    }
}
