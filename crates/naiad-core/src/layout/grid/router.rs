// Ported from @mermaid-js/layout-grid 13.0.0, `src/router.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `grid` engine's router (D877): every edge gets a route at right angles that runs through
//! no node, through no group that holds neither of its ends and through no group title: a search
//! over one sparse lattice of lines through the free space.
//!
//! Edges are routed one after another, in an order that does not depend on the order they are
//! given in: edges whose ends face each other first, then by length. Later routes pay to share
//! the ports and lines of earlier ones. The search budget counts expanded states: an edge whose
//! search runs out of it gets a direct route, which may cross a box, and so does every edge when
//! the lattice would be too large (`GRID_ROUTE_BUDGET_EXHAUSTED`). Where there is no route at
//! all, the layout fails with `GRID_ROUTE_NOT_FOUND`.

use std::collections::HashMap;

use super::edges::{direct, to_route};
use super::lattice::{Lattice, build_lattice};
use super::lines::{CORNER, Demand, SLOT, distinct, lattice_lines};
use super::loops::{Loop, Mast, loop_on, mast_on};
use super::ports::{End, Taken};
use super::scene::{PlacedBoxes, Rect, Scene, build_scene, sort_numbers};
use super::search::{Found, Query, Workspace, search};
use crate::jsnum::{cmp, max, min, sort_by};
use crate::layout::swimlane::phases::utf16_cmp;
use crate::layout::{
    EdgeSides, LayoutEdge, LayoutError, LayoutGraph, Point, RoutePoint, Side, Size,
};
use crate::{Diagnostic, Range};

/// What bounds the router's work.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// The most crossings the lattice of lines may have.
    pub vertices: usize,
    /// The most states one search may expand,
    pub search: usize,
    /// or, once it has found a route,
    pub enough: usize,
    /// and the most all searches of the diagram may.
    pub total: usize,
}

impl Default for Limits {
    /// Upstream's `LIMITS`.
    fn default() -> Self {
        Self {
            vertices: 300_000,
            search: 100_000,
            enough: 2_000,
            total: 2_000_000,
        }
    }
}

/// The most edges for which every search may turn anywhere (v12 has the same count of 64 plans).
const MANY: usize = 64;
/// The most crossings a lattice of every line may have; a larger diagram gets coarse lines.
const FINE: usize = 50_000;
/// How far beside a box's row or column a route of a large diagram may turn.
const BAND: f64 = 64.0;

/// Who placed the boxes.
#[derive(Debug, Clone, Copy)]
pub(super) enum Placing<'a> {
    /// The grid, which leaves room for routes: without one, the layout fails.
    Grid,
    /// The author (naiad's `pinned` layout): an edge without a route is drawn straight. With the
    /// points each edge is to run through, by edge index.
    Pinned(&'a [Vec<Point>]),
}

/// An edge as routed, and where its labels are.
#[derive(Debug, Clone)]
pub(super) struct Routed {
    pub points: Vec<RoutePoint>,
    pub ports: (Side, Side),
    pub label: Option<Point>,
    pub start_label: Option<Point>,
    pub end_label: Option<Point>,
}

impl Routed {
    fn new(points: &[Point], ports: (Side, Side)) -> Self {
        Self {
            points: to_route(points),
            ports,
            label: None,
            start_label: None,
            end_label: None,
        }
    }
}

/// An edge to route: its boxes and the lane it keeps off the middle of its bundle.
#[derive(Debug, Clone)]
struct Plan {
    s: usize,
    t: usize,
    lane: f64,
    path: Vec<u32>,
    /// The sides and the points the author gave the route (`pinned` only).
    sides: EdgeSides,
    via: Vec<Point>,
}

impl Plan {
    fn pair(&self) -> (usize, usize) {
        (self.s.min(self.t), self.s.max(self.t))
    }
}

/// What [`Routing::withdraw`] took back.
struct Withdrawn {
    path: Vec<u32>,
    taken: [Taken; 2],
    edge: Option<Routed>,
}

/// One graph's routing.
pub(super) struct Routing<'a> {
    graph: &'a LayoutGraph,
    pub pinned: bool,
    pub scene: Scene<'a>,
    /// By edge index.
    plans: Vec<Plan>,
    /// The edges that are not self-loops, in the order they are routed.
    pub order: Vec<usize>,
    limits: Limits,
    /// The ports taken on each box.
    taken: Vec<Vec<Taken>>,
    loops: HashMap<(usize, Side), usize>,
    /// The edges the budget left with a direct route.
    direct: Vec<usize>,
    /// The edges whose sides or points no route could keep to.
    astray: Vec<usize>,
    /// Where each self-loop was made to carry its label, by edge index.
    pub loop_labels: Vec<Option<Point>>,
    /// By edge index.
    pub edges: Vec<Option<Routed>>,
    pub lattice: Option<(Lattice, Workspace)>,
}

fn centre(r: Rect) -> Point {
    Point {
        x: (r.x0 + r.x1) / 2.0,
        y: (r.y0 + r.y1) / 2.0,
    }
}

/// The middle of the stretch two spans share, when they share one.
fn shared(a0: f64, a1: f64, b0: f64, b1: f64) -> Option<f64> {
    let lo = max(a0, b0);
    let hi = min(a1, b1);
    (lo < hi).then_some((lo + hi) / 2.0)
}

/// The middles of what the boxes of `p` share on each axis.
fn shares(scene: &Scene<'_>, p: &Plan) -> (Option<f64>, Option<f64>) {
    let a = scene.boxes[p.s].rect;
    let b = scene.boxes[p.t].rect;
    (
        shared(a.x0, a.x1, b.x0, b.x1),
        shared(a.y0, a.y1, b.y0, b.y1),
    )
}

/// Where `p` wants its ports: the middle of what its boxes share on an axis. A group and a box
/// in it share both; neither then says where the edge should run.
fn wants(scene: &Scene<'_>, p: &Plan) -> (Option<f64>, Option<f64>) {
    match shares(scene, p) {
        (Some(_), Some(_)) => (None, None),
        w => w,
    }
}

/// Each edge's plan, with parallel and reverse edges given lanes `SLOT` apart about the middle.
fn plans_of(graph: &LayoutGraph, scene: &Scene<'_>) -> Vec<Plan> {
    let mut plans: Vec<Plan> = graph
        .edges
        .iter()
        .map(|e| Plan {
            s: scene.at[e.source.as_str()],
            t: scene.at[e.target.as_str()],
            lane: 0.0,
            path: Vec::new(),
            sides: EdgeSides::default(),
            via: Vec::new(),
        })
        .collect();
    let mut bundles: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    for (k, p) in plans.iter().enumerate().filter(|(_, p)| p.s != p.t) {
        bundles.entry(p.pair()).or_default().push(k);
    }
    for mut bundle in bundles.into_values() {
        // One way first, then the other, each by id.
        bundle.sort_by(|&a, &b| {
            let back = |k: usize| plans[k].s > plans[k].t;
            back(a)
                .cmp(&back(b))
                .then_with(|| utf16_cmp(&graph.edges[a].id, &graph.edges[b].id))
        });
        let middle = (bundle.len() as f64 - 1.0) / 2.0;
        for (i, k) in bundle.into_iter().enumerate() {
            plans[k].lane = (i as f64 - middle) * SLOT;
        }
    }
    plans
}

/// The plans that are not self-loops, in the order they are routed.
fn ordered(graph: &LayoutGraph, scene: &Scene<'_>, plans: &[Plan]) -> Vec<usize> {
    let mut keyed: Vec<(usize, bool, f64)> = plans
        .iter()
        .enumerate()
        .filter(|(_, p)| p.s != p.t)
        .map(|(k, p)| {
            let (x, y) = shares(scene, p);
            let a = centre(scene.boxes[p.s].rect);
            let b = centre(scene.boxes[p.t].rect);
            let length = (a.x - b.x).abs() + (a.y - b.y).abs();
            (k, x.is_some() || y.is_some(), length)
        })
        .collect();
    sort_by(&mut keyed, |a, b| {
        let (e, o) = (&graph.edges[a.0], &graph.edges[b.0]);
        b.1.cmp(&a.1)
            .then(cmp(a.2 - b.2))
            .then_with(|| utf16_cmp(&e.source, &o.source))
            .then_with(|| utf16_cmp(&e.target, &o.target))
            .then_with(|| utf16_cmp(&e.id, &o.id))
    });
    keyed.into_iter().map(|(k, ..)| k).collect()
}

/// What the edges ask of the lines through their boxes, by box.
fn demands_of(scene: &Scene<'_>, plans: &[Plan]) -> Vec<Demand> {
    let mut demands = vec![Demand::default(); scene.boxes.len()];
    for p in plans {
        let (x, y) = if p.s == p.t {
            (None, None)
        } else {
            wants(scene, p)
        };
        for i in [p.s, p.t] {
            let d = &mut demands[i];
            d.degree += 1;
            if p.lane != 0.0 {
                d.offsets.push(p.lane);
            }
            d.xs.extend(x.map(|x| x + p.lane));
            d.ys.extend(y.map(|y| y + p.lane));
        }
    }
    for d in &mut demands {
        distinct(&mut d.offsets);
        distinct(&mut d.xs);
        distinct(&mut d.ys);
    }
    demands
}

fn not_found(e: &LayoutEdge, why: &str) -> LayoutError {
    LayoutError::semantic(
        "GRID_ROUTE_NOT_FOUND",
        format!(
            "No route for edge \"{}\" from \"{}\" to \"{}\": {why}. Give the boxes more room with grid.rowGap, grid.columnGap or grid.cellGap, or place them in other cells.",
            e.id, e.source, e.target
        ),
    )
}

/// The crossings of `path`, the ones a straight run passes left out.
fn turns_of(l: &Lattice, path: &[u32]) -> Vec<Point> {
    let last = path.len() - 1;
    path.iter()
        .enumerate()
        .filter(|&(k, &v)| {
            k == 0 || k == last || l.is_level(path[k - 1], v) != l.is_level(v, path[k + 1])
        })
        .map(|(_, &v)| Point {
            x: l.x[v as usize],
            y: l.y[v as usize],
        })
        .collect()
}

/// The direction of the arc from crossing `a` to its neighbour `b`.
fn heading(l: &Lattice, a: u32, b: u32) -> usize {
    let (i, j) = (a as usize, b as usize);
    match l.is_level(a, b) {
        true if l.x[j] > l.x[i] => 0,
        true => 2,
        false if l.y[j] > l.y[i] => 1,
        false => 3,
    }
}

/// Where a route of a large diagram tries to turn before it may turn anywhere: first within
/// `BAND` of its two boxes and where the row of one meets the column of the other; then anywhere
/// in the rows and columns of its two boxes.
fn turn_zones(scene: &Scene<'_>, p: &Plan) -> [[Rect; 4]; 2] {
    let near = |i: usize| {
        let r = scene.boxes[i].rect;
        Rect {
            x0: r.x0 - BAND,
            y0: r.y0 - BAND,
            x1: r.x1 + BAND,
            y1: r.y1 + BAND,
        }
    };
    let (a, b) = (near(p.s), near(p.t));
    let cross = |column: Rect, row: Rect| Rect {
        x0: column.x0,
        x1: column.x1,
        y0: row.y0,
        y1: row.y1,
    };
    let all = Rect {
        x0: f64::NEG_INFINITY,
        y0: f64::NEG_INFINITY,
        x1: f64::INFINITY,
        y1: f64::INFINITY,
    };
    [
        [a, b, cross(a, b), cross(b, a)],
        [cross(all, a), cross(a, all), cross(all, b), cross(b, all)],
    ]
}

/// Whether a loop that covers `a` comes closer to the box `b` than a route may.
fn overlap(a: Rect, b: Rect) -> bool {
    a.x0 < b.x1 + CORNER && b.x0 - CORNER < a.x1 && a.y0 < b.y1 + CORNER && b.y0 - CORNER < a.y1
}

/// Whether `a` is inside `b`.
fn within(a: Rect, b: Rect) -> bool {
    a.x0 >= b.x0 && a.x1 <= b.x1 && a.y0 >= b.y0 && a.y1 <= b.y1
}

/// What a plain loop's two ports need of a side: v12's 18 between them and 4 off each end.
const LOOP_ROOM: f64 = 26.0;
/// The most levels a mast is tried at, each way.
const LEVELS: usize = 6;

/// A loop to try: its side, its shape, and whether it carries the label.
type Try = (Side, Loop, bool);

impl<'a> Routing<'a> {
    /// Starts the routing of `graph`, whose boxes are `placed`; `depth` is each group's nesting
    /// depth.
    pub fn start(
        graph: &'a LayoutGraph,
        placed: &PlacedBoxes,
        depth: &[usize],
        limits: Limits,
        placing: Placing<'_>,
    ) -> Self {
        let scene = build_scene(graph, placed, depth);
        let mut plans = plans_of(graph, &scene);
        if let Placing::Pinned(vias) = placing {
            for ((p, e), via) in plans.iter_mut().zip(&graph.edges).zip(vias) {
                p.sides = e.sides;
                p.via.clone_from(via);
            }
        }
        let through: Vec<Point> = plans.iter().flat_map(|p| p.via.iter().copied()).collect();
        let order = ordered(graph, &scene, &plans);
        let lattice = (!order.is_empty())
            .then(|| {
                // Every line where the lattice stays small; else the coarse lines.
                let demands = demands_of(&scene, &plans);
                let build = |coarse, most| {
                    build_lattice(
                        &scene,
                        &lattice_lines(&scene, &demands, &through, coarse),
                        most,
                    )
                };
                build(false, FINE.min(limits.vertices)).or_else(|| build(true, limits.vertices))
            })
            .flatten()
            .map(|l| {
                let ws = Workspace::new(&l, scene.boxes.len());
                (l, ws)
            });
        Routing {
            graph,
            pinned: matches!(placing, Placing::Pinned(_)),
            order,
            limits,
            taken: vec![Vec::new(); scene.boxes.len()],
            loops: HashMap::new(),
            direct: Vec::new(),
            astray: Vec::new(),
            loop_labels: vec![None; plans.len()],
            edges: vec![None; plans.len()],
            lattice,
            plans,
            scene,
        }
    }

    /// The crossings of the route of edge `k`; empty when it has a direct one.
    pub fn path(&self, k: usize) -> &[u32] {
        &self.plans[k].path
    }

    /// One end of edge `k`: its source when `leaving`.
    fn end(&self, k: usize, leaving: bool) -> End<'_> {
        let p = &self.plans[k];
        let (own, other) = if leaving { (p.s, p.t) } else { (p.t, p.s) };
        let rect = self.scene.boxes[own].rect;
        let mid = centre(rect);
        let (x, y) = wants(&self.scene, p);
        End {
            rect,
            inside: self.scene.around(other).any(|g| g == own),
            want: Point {
                x: x.unwrap_or(mid.x) + p.lane,
                y: y.unwrap_or(mid.y) + p.lane,
            },
            pair: p.pair(),
            taken: &self.taken[own],
            title: self.scene.title(own).map(|t| self.scene.boxes[t].rect),
        }
    }

    /// Takes `path` as the route of edge `k`: its lines, its ports and its place in the drawing.
    fn commit(&mut self, k: usize, path: Vec<u32>, sides: (Side, Side)) {
        let Some((l, _)) = &mut self.lattice else {
            return;
        };
        l.mark(&path, true);
        let along = |side: Side, v: u32| match side {
            Side::Left | Side::Right => l.y[v as usize],
            _ => l.x[v as usize],
        };
        let p = &mut self.plans[k];
        for (i, side, v, source) in [
            (p.s, sides.0, path[0], true),
            (p.t, sides.1, path[path.len() - 1], false),
        ] {
            self.taken[i].push(Taken {
                side,
                at: along(side, v),
                pair: p.pair(),
                owner: (k, source),
            });
        }
        self.edges[k] = Some(Routed::new(&turns_of(l, &path), sides));
        p.path = path;
    }

    /// Gives up the route of edge `k`, which the search found, so that it can be searched for
    /// again.
    fn withdraw(&mut self, k: usize) -> Option<Withdrawn> {
        let (s, t) = (self.plans[k].s, self.plans[k].t);
        let mut release = |i: usize, source: bool| {
            let list = &mut self.taken[i];
            let at = list.iter().position(|t| t.owner == (k, source))?;
            Some(list.remove(at))
        };
        let taken = [release(s, true)?, release(t, false)?];
        let path = std::mem::take(&mut self.plans[k].path);
        if let Some((l, _)) = &mut self.lattice {
            l.mark(&path, false);
        }
        Some(Withdrawn {
            path,
            taken,
            edge: self.edges[k].take(),
        })
    }

    /// Searches for the route of edge `k` again; it keeps the one it has when the search does
    /// not find one within its budget.
    pub fn reroute(&mut self, k: usize) -> Result<(), LayoutError> {
        let Some(old) = self.withdraw(k) else {
            return Ok(());
        };
        if self.route_plan(k)? {
            return Ok(());
        }
        if let Some((l, _)) = &mut self.lattice {
            l.mark(&old.path, true);
        }
        let p = &mut self.plans[k];
        p.path = old.path;
        let [from, to] = old.taken;
        self.taken[p.s].push(from);
        self.taken[p.t].push(to);
        self.edges[k] = old.edge;
        Ok(())
    }

    /// The layout's name.
    pub fn name(&self) -> &'static str {
        if self.pinned { "pinned" } else { "grid" }
    }

    /// Whether the author gave points for the route of edge `k`.
    pub fn has_via(&self, k: usize) -> bool {
        !self.plans[k].via.is_empty()
    }

    /// The groups around the point `p`.
    fn groups_at(&self, p: Point) -> impl Iterator<Item = usize> + '_ {
        (0..self.scene.titles.len()).filter(move |&g| {
            let r = self.scene.boxes[g].rect;
            p.x > r.x0 && p.x < r.x1 && p.y > r.y0 && p.y < r.y1
        })
    }

    /// Routes edge `k` by the sides and through the points its author gave: a search for each
    /// stretch between two of them. `false` when there is no such route.
    fn route_controlled(&mut self, k: usize) -> bool {
        let Some((mut l, mut ws)) = self.lattice.take() else {
            return false;
        };
        let p = &self.plans[k];
        let ends = (self.end(k, true), self.end(k, false));
        let mut from = ends.0.ports(&l, true);
        if let Some(side) = p.sides.source {
            from.retain(|port| ends.0.side_of(port.dir, true) == side);
        }
        let mut last = ends.1.ports(&l, false);
        if let Some(side) = p.sides.target {
            last.retain(|port| ends.1.side_of(port.dir, false) == side);
        }
        let mut open: Vec<usize> = self
            .scene
            .around(p.s)
            .chain(self.scene.around(p.t))
            .collect();
        open.extend(p.via.iter().flat_map(|&v| self.groups_at(v)));
        let mut limits = self.limits;
        let mut legs: Vec<Vec<u32>> = Vec::new();
        let mut whole = true;
        for stop in p.via.iter().map(Some).chain([None]) {
            // At a point of the author's a route arrives and leaves in any direction but back.
            let at = stop.map(|v| l.crossing_at(*v));
            let to = match at {
                None => std::mem::take(&mut last),
                Some(None) => Vec::new(),
                Some(Some(v)) => l.ports_at(v, |dir| dir ^ 2),
            };
            let q = Query {
                from: &from,
                to: &to,
                goal: stop.map_or(ends.1.rect, |v| Rect {
                    x0: v.x,
                    y0: v.y,
                    x1: v.x,
                    y1: v.y,
                }),
                inside: stop.is_none() && (ends.1.inside || !p.via.is_empty()),
                own: k as u32 + 1,
                open: &open,
                turns: None,
            };
            let Found::Route(leg) = search(&l, &mut ws, &q, &mut limits) else {
                whole = false;
                break;
            };
            if leg.len() < 2 {
                whole = false;
                break;
            }
            let came = heading(&l, leg[leg.len() - 2], leg[leg.len() - 1]);
            if let Some(Some(v)) = at {
                from = l.ports_at(v, |dir| dir);
                from.retain(|port| port.dir != came ^ 2);
            }
            // The next stretch pays to run back along this one.
            l.mark(&leg, true);
            legs.push(leg);
        }
        for leg in &legs {
            l.mark(leg, false);
        }
        let found = whole.then(|| {
            let mut path: Vec<u32> = Vec::new();
            for leg in legs {
                path.extend(&leg[usize::from(!path.is_empty())..]);
            }
            let end = path.len() - 1;
            let sides = (
                ends.0.side_of(heading(&l, path[0], path[1]), true),
                ends.1.side_of(heading(&l, path[end - 1], path[end]), false),
            );
            (path, sides)
        });
        self.limits = limits;
        self.lattice = Some((l, ws));
        let Some((path, sides)) = found else {
            return false;
        };
        self.commit(k, path, sides);
        true
    }

    /// Routes edge `k`: `false` when the search did not find a route within its budget.
    fn route_plan(&mut self, k: usize) -> Result<bool, LayoutError> {
        let p = &self.plans[k];
        if !p.via.is_empty() || p.sides != EdgeSides::default() {
            if self.route_controlled(k) {
                return Ok(true);
            }
            if !self.astray.contains(&k) {
                self.astray.push(k);
            }
        }
        let Some((l, mut ws)) = self.lattice.take() else {
            return Ok(false);
        };
        let p = &self.plans[k];
        let ends = (self.end(k, true), self.end(k, false));
        let (from, to) = (ends.0.ports(&l, true), ends.1.ports(&l, false));
        let open: Vec<usize> = self
            .scene
            .around(p.s)
            .chain(self.scene.around(p.t))
            .collect();
        // In a large diagram a route first tries to turn only where a short route would, which
        // bounds the search by the diagram's width and height instead of its area.
        let zones = (self.order.len() > MANY).then(|| turn_zones(&self.scene, p));
        let tries = zones
            .iter()
            .flatten()
            .map(|z| Some(z.as_slice()))
            .chain([None]);
        let mut limits = self.limits;
        let mut found = Found::None;
        for turns in tries {
            let q = Query {
                from: &from,
                to: &to,
                goal: ends.1.rect,
                inside: ends.1.inside,
                own: k as u32 + 1,
                open: &open,
                turns,
            };
            found = search(&l, &mut ws, &q, &mut limits);
            if !matches!(found, Found::None) {
                break;
            }
        }
        let route = match found {
            Found::Route(path) if path.len() > 1 => {
                let last = path.len() - 1;
                let sides = (
                    ends.0.side_of(heading(&l, path[0], path[1]), true),
                    ends.1
                        .side_of(heading(&l, path[last - 1], path[last]), false),
                );
                Ok(Some((path, sides)))
            }
            Found::None if !self.pinned => Err(not_found(
                &self.graph.edges[k],
                "other boxes shut one of its ends in on every side",
            )),
            _ => Ok(None),
        };
        self.limits = limits;
        self.lattice = Some((l, ws));
        let Some((path, sides)) = route? else {
            return Ok(false);
        };
        self.commit(k, path, sides);
        Ok(true)
    }

    /// How many of the ports on `side` of box `i` are taken.
    fn ports_on(&self, i: usize, side: Side) -> impl Iterator<Item = f64> + '_ {
        self.taken[i]
            .iter()
            .filter(move |t| t.side == side)
            .map(|t| t.at)
    }

    fn loops_on(&self, i: usize, side: Side) -> usize {
        self.loops.get(&(i, side)).copied().unwrap_or(0)
    }

    /// The side each self-loop of box `i` is tried on: the least used first, never a group's
    /// title side.
    fn loop_sides(&self, i: usize) -> Vec<Side> {
        let r = self.scene.boxes[i].rect;
        let shut = self.scene.title(i).map(|t| {
            let title = self.scene.boxes[t].rect;
            if title.y0 - r.y0 > r.y1 - title.y1 {
                Side::Bottom
            } else {
                Side::Top
            }
        });
        // v12's order; the sort is stable, so it breaks ties.
        let mut sides = vec![Side::Left, Side::Right, Side::Top, Side::Bottom];
        sides.retain(|&s| Some(s) != shut);
        sides.sort_by_key(|&s| self.ports_on(i, s).count() + self.loops_on(i, s));
        sides
    }

    /// The middle of the widest stretch of `side` of box `i` that no port is on, and its length.
    fn free_stretch(&self, i: usize, side: Side) -> (f64, f64) {
        let b = self.scene.boxes[i].rect;
        let (lo, hi) = match side {
            Side::Left | Side::Right => (b.y0, b.y1),
            _ => (b.x0, b.x1),
        };
        let mut ports: Vec<f64> = self.ports_on(i, side).collect();
        sort_numbers(&mut ports);
        let mut best = ((lo + hi) / 2.0, 0.0);
        let mut from = lo;
        for to in ports.into_iter().chain([hi]) {
            if to - from > best.1 {
                best = ((to + from) / 2.0, to - from);
            }
            from = to;
        }
        best
    }

    /// The masts to try for a labelled self-loop of box `i`: on its left and right sides, up and
    /// down, at the levels just clear of its box and of each of `walls` beyond it, the nearest
    /// first, inside the group around the box.
    fn masts(&self, i: usize, label: Size, walls: &[Rect], sides: &[Side], out: &mut Vec<Try>) {
        let b = self.scene.boxes[i].rect;
        let parent = self.scene.boxes[i].parent.map(|p| self.scene.boxes[p].rect);
        let levels = |up: bool| {
            let mut beyond: Vec<f64> = [b]
                .iter()
                .chain(walls)
                .map(|w| if up { w.y0 } else { w.y1 })
                .filter(|&v| if up { v <= b.y0 } else { v >= b.y1 })
                .collect();
            sort_numbers(&mut beyond);
            if up {
                beyond.reverse();
            }
            beyond.dedup();
            beyond.truncate(LEVELS);
            let off = (CORNER + 1.0) * if up { -1.0 } else { 1.0 };
            beyond.into_iter().map(move |v| (v + off, up))
        };
        // Up before down, and at each level away from the box before back over it.
        let places: Vec<(f64, bool)> = levels(true).chain(levels(false)).collect();
        for &side in sides
            .iter()
            .filter(|s| matches!(s, Side::Left | Side::Right))
        {
            let (at, room) = self.free_stretch(i, side);
            for &(level, up) in &places {
                for away in [true, false] {
                    let mast = Mast {
                        at,
                        room,
                        level,
                        up,
                        away,
                    };
                    let shape = mast_on(b, side, label, mast);
                    if parent.is_none_or(|p| shape.bounds.iter().all(|&r| within(r, p))) {
                        out.push((side, shape, true));
                    }
                }
            }
        }
    }

    /// The loops to try for a self-loop of box `i`, the best first. With a label: a loop that
    /// carries it, on each side, about the widest stretch between the ports where the side has
    /// ports, then a mast. Then a plain loop on the side with the most room between the ports,
    /// tighter when a box is close; its label is placed like any other.
    fn loop_tries(&self, i: usize, label: Option<Size>, walls: &[Rect]) -> Vec<Try> {
        let b = self.scene.boxes[i].rect;
        let sides = self.loop_sides(i);
        let mut tries = Vec::new();
        if let Some(size) = label {
            for &side in &sides {
                let at = self
                    .ports_on(i, side)
                    .next()
                    .map(|_| self.free_stretch(i, side).0);
                let shape = loop_on(b, side, self.loops_on(i, side), label, at, false);
                tries.push((side, shape, true));
            }
            self.masts(i, size, walls, &sides, &mut tries);
        }
        // The sides whose widest stretch holds the loop's two ports first; the sort is stable.
        let mut roomy = sides;
        roomy.sort_by_key(|&side| {
            let need = LOOP_ROOM + 2.0 * SLOT * self.loops_on(i, side) as f64;
            self.free_stretch(i, side).1 < need
        });
        for side in roomy {
            let at = Some(self.free_stretch(i, side).0);
            for tight in [false, true] {
                let shape = loop_on(b, side, self.loops_on(i, side), None, at, tight);
                tries.push((side, shape, false));
            }
        }
        tries
    }

    /// Routes the self-loop `k`: the first of its loops that is clear of every other box.
    fn route_loop(&mut self, k: usize) -> Result<(), LayoutError> {
        let i = self.plans[k].s;
        let own = self.scene.title(i);
        let mut shut = vec![true; self.scene.boxes.len()];
        for open in self.scene.around(i).chain([i]).chain(own) {
            shut[open] = false;
        }
        let walls: Vec<Rect> = self
            .scene
            .boxes
            .iter()
            .zip(shut)
            .filter(|(_, shut)| *shut)
            .map(|(b, _)| b.rect)
            .collect();
        let edge = &self.graph.edges[k];
        let mut tries = self.loop_tries(i, edge.label, &walls);
        let p = &self.plans[k];
        let given = [p.sides.source, p.sides.target];
        if given.iter().any(Option::is_some) || !p.via.is_empty() {
            // A loop leaves and reaches one side.
            let keeps = |side: Side| given.iter().flatten().all(|&s| s == side);
            if p.via.is_empty() && tries.iter().any(|t| keeps(t.0)) {
                tries.retain(|t| keeps(t.0));
            } else {
                self.astray.push(k);
            }
        }
        let clear = tries
            .iter()
            .position(|(_, l, _)| {
                !walls
                    .iter()
                    .any(|&w| l.bounds.iter().any(|&b| overlap(w, b)))
            })
            // Boxes the author put close leave no clear loop: the best one all the same.
            .or(self.pinned.then_some(0));
        let Some((side, shape, labelled)) = clear.and_then(|at| tries.into_iter().nth(at)) else {
            return Err(not_found(edge, "no side of the box has room for the loop"));
        };
        *self.loops.entry((i, side)).or_insert(0) += 1;
        if labelled {
            self.loop_labels[k] = Some(shape.label);
        }
        self.edges[k] = Some(Routed::new(&shape.points, (side, side)));
        Ok(())
    }

    /// Routes every edge. Warns once when the budget was spent.
    pub fn route_all(&mut self, warnings: &mut Vec<Diagnostic>) -> Result<(), LayoutError> {
        for k in self.order.clone() {
            if !self.route_plan(k)? {
                self.direct.push(k);
                let p = &self.plans[k];
                let (points, ports) =
                    direct(self.scene.boxes[p.s].rect, self.scene.boxes[p.t].rect);
                self.edges[k] = Some(Routed::new(&points, ports));
            }
        }
        // Loops by id, so that they too come out the same whatever order the edges are given in.
        let mut loops: Vec<usize> = (0..self.plans.len())
            .filter(|&k| self.plans[k].s == self.plans[k].t)
            .collect();
        loops.sort_by(|&a, &b| utf16_cmp(&self.graph.edges[a].id, &self.graph.edges[b].id));
        for k in loops {
            self.route_loop(k)?;
        }
        self.astray.sort_unstable();
        if let Some(&first) = self.astray.first() {
            let more = match self.astray.len() - 1 {
                0 => String::new(),
                n => format!(" and {n} more"),
            };
            warnings.push(Diagnostic::warning(
                "PINNED_PATH_IGNORED",
                format!(
                    "The pinned layout found no way to draw edge \"{}\"{more} by its from, to and via, and ignores them.",
                    self.graph.edges[first].id
                ),
                Range::default(),
            ));
        }
        if let Some(&first) = self.direct.first() {
            let more = self.direct.len() - 1;
            let more = if more > 0 {
                format!(" and {more} more")
            } else {
                String::new()
            };
            let (code, why) = if self.pinned {
                ("PINNED_ROUTE_DIRECT", "found no clear route")
            } else {
                ("GRID_ROUTE_BUDGET_EXHAUSTED", "spent its routing budget")
            };
            warnings.push(Diagnostic::warning(
                code,
                format!(
                    "The {} layout {why}: edge \"{}\"{more} is drawn straight between its boxes and may cross other boxes.",
                    self.name(),
                    self.graph.edges[first].id
                ),
                Range::default(),
            ));
        }
        Ok(())
    }
}
