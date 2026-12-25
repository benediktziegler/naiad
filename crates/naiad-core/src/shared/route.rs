// Ported from @mermaid-js/shared 13.0.0-beta.5, `src/svg/route.ts`, which upstream bases on
// Pele (https://github.com/obsidianmd/pele) @ 3a2f075.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// Pele: Copyright (c) 2026 kepano. MIT License (see THIRD_PARTY_NOTICES).

//! Edge paths through a route: S-curves, steps and rounded corners, trimmed for the markers, and
//! the curve names of v12's `curve` options.

use crate::Diagnostic;
use crate::layout::{Axis, EdgeRouting, LayoutModelEdge, RoutePoint};
use crate::svg::PathBuilder;

/// How far a curve into a marker runs straight first, at most.
pub const LEAD: f64 = 6.0;
// How far from the marker room at the end of a leg `stepBefore` and `stepAfter` put their step
// (less where the leg is short).
const STEP_INSET: f64 = 12.0;
// The radius of the arc at a corner of a rounded route (v12's `rounded` curve) unless the layout
// asks for another, less where a leg is too short for it.
const RADIUS: f64 = 5.0;
// How far the handles of a wide turn reach along its two legs.
const HANDLE: f64 = 0.62;

/// The d3 curve names of v12's `flowchart.curve` enum with no step: drawn as S-curves.
const D3_CURVES: [&str; 8] = [
    "basis",
    "bumpX",
    "bumpY",
    "cardinal",
    "catmullRom",
    "monotoneX",
    "monotoneY",
    "natural",
];

/// The curve kinds edges are drawn with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Curve {
    Linear,
    Step,
    StepBefore,
    StepAfter,
    Rounded,
    Curved,
}

impl Curve {
    /// One of the three step curves, which turn at right angles.
    pub fn stepped(self) -> bool {
        matches!(self, Curve::Step | Curve::StepBefore | Curve::StepAfter)
    }
}

/// The curve an unknown name is drawn with: `flowchart.curve`'s default, which class and
/// requirement also take when it is unset.
pub const DEFAULT_CURVE: Curve = Curve::Rounded;

/// The curve kind for a v12 `curve` name. A d3 curve factory name (`basis`, `cardinal`, …) is
/// drawn `curved`, as is an unset name. Any other name is drawn with [`DEFAULT_CURVE`] and
/// reported to `warn` as `CURVE_UNKNOWN` (D602, D681). Use [`CurveReporter`] to warn once per
/// name.
pub fn curve_kind(curve: Option<&str>, warn: Option<&mut dyn FnMut(Diagnostic)>) -> Curve {
    let Some(name) = curve else {
        return Curve::Curved;
    };
    match name {
        "linear" => Curve::Linear,
        "rounded" => Curve::Rounded,
        "step" => Curve::Step,
        "stepBefore" => Curve::StepBefore,
        "stepAfter" => Curve::StepAfter,
        _ if D3_CURVES.contains(&name) => Curve::Curved,
        _ => {
            if let Some(warn) = warn {
                warn(Diagnostic::warning(
                    "CURVE_UNKNOWN",
                    format!(
                        "Unknown curve \"{name}\": edges are drawn with the default curve (curve: rounded)"
                    ),
                    crate::Range::default(),
                ));
            }
            DEFAULT_CURVE
        }
    }
}

/// [`curve_kind`] for one render: each unknown name is reported once, however many edges use it.
#[derive(Debug, Default)]
pub struct CurveReporter {
    seen: Vec<String>,
    /// The warnings, in order.
    pub warnings: Vec<Diagnostic>,
}

impl CurveReporter {
    /// A reporter that has seen no names.
    pub fn new() -> Self {
        Self::default()
    }

    /// The curve kind for `curve`, warning the first time an unknown name is seen.
    pub fn curve(&mut self, curve: Option<&str>) -> Curve {
        let mut got = None;
        let kind = curve_kind(curve, Some(&mut |w| got = Some(w)));
        if let (Some(w), Some(name)) = (got, curve)
            && !self.seen.iter().any(|s| s == name)
        {
            self.seen.push(name.to_owned());
            self.warnings.push(w);
        }
        kind
    }
}

/// The curve resolver for one render (D733): called with a type's own curve names, strongest
/// first (a per-edge curve, then `<type>.curve`, …), it draws the first that is set, else
/// `global` (the top-level `curve` key), else `fallback`, the type's default. A name goes
/// through a [`CurveReporter`]: an unknown one is drawn with [`DEFAULT_CURVE`] and warns
/// `CURVE_UNKNOWN` once per render (D602, D681).
#[derive(Debug)]
pub struct CurveResolver {
    global: Option<String>,
    fallback: Curve,
    /// The names reported so far, and the warnings to hand on.
    pub reporter: CurveReporter,
}

impl CurveResolver {
    /// A resolver drawing `global` (the root `curve`), else `fallback`, where a type sets none.
    pub fn new(global: Option<&str>, fallback: Curve) -> Self {
        Self {
            global: global.map(str::to_owned),
            fallback,
            reporter: CurveReporter::new(),
        }
    }

    /// The curve of the first of `own` that is set, else the global one, else the fallback.
    pub fn curve(&mut self, own: &[Option<&str>]) -> Curve {
        let name = own.iter().find_map(|c| *c).or(self.global.as_deref());
        match name {
            None => self.fallback,
            Some(name) => {
                let name = name.to_owned();
                self.reporter.curve(Some(&name))
            }
        }
    }
}

/// How the layout engine routes edges drawn with this curve: right angles but for two.
pub fn curve_routing(kind: Curve) -> EdgeRouting {
    match kind {
        Curve::Linear => EdgeRouting::Straight,
        Curve::Curved => EdgeRouting::Curved,
        _ => EdgeRouting::Stepped,
    }
}

// The S-curve handle factor of the layered engine's `ease`.
fn ease(across: f64, along: f64) -> f64 {
    let a = if across.abs() == 0.0 || across.is_nan() {
        1.0
    } else {
        across.abs()
    };
    0.25f64.max(0.5f64.min(4.0 * along.abs() / a))
}

/// `Math.sign`.
fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        v
    }
}

/// `Math.sign(v) || 1`.
fn sign_or_one(v: f64) -> f64 {
    let s = sign(v);
    if s == 0.0 || s.is_nan() { 1.0 } else { s }
}

// Where a step curve turns between two coordinates: near the start, near the end or halfway.
// `start_trim` and `end_trim` are the marker room at each end, which the step stays clear of.
fn step_corner(kind: Curve, from: f64, to: f64, start_trim: f64, end_trim: f64) -> f64 {
    let s = sign(to - from);
    // The step stays clear of the marker room, and (on a short leg) within a quarter of what is
    // left.
    let inset = STEP_INSET.min(0f64.max((to - from).abs() - start_trim - end_trim) / 4.0);
    match kind {
        Curve::StepBefore => from + s * (start_trim + inset),
        Curve::StepAfter => to - s * (end_trim + inset),
        _ => (from + to) / 2.0,
    }
}

/// A route that goes along, across and along again, with the across leg moved to where
/// `stepBefore` or `stepAfter` turns. Any other route stays as the engine routed it.
fn moved_step(kind: Curve, route: &mut [RoutePoint], start_trim: f64, end_trim: f64) {
    if kind == Curve::Step || route.len() != 4 {
        return;
    }
    let (a, b, c, d) = (route[0], route[1], route[2], route[3]);
    let eq = |u: f64, v: f64| (u - v).abs() < 0.01;
    // The across leg moves only where it already lies between the ends, clear of the marker room
    // at each: a U-shaped route would otherwise enter its last node from the wrong side.
    let between = |at: f64, from: f64, to: f64| {
        let s = sign(to - from);
        s != 0.0 && s * (at - (from + s * start_trim)) > 0.0 && s * (to - s * end_trim - at) > 0.0
    };
    if eq(a.x, b.x) && eq(b.y, c.y) && eq(c.x, d.x) {
        if !between(b.y, a.y, d.y) {
            return;
        }
        let y = step_corner(kind, a.y, d.y, start_trim, end_trim);
        route[1].y = y;
        route[2].y = y;
    } else if eq(a.y, b.y) && eq(b.x, c.x) && eq(c.y, d.y) {
        if !between(b.x, a.x, d.x) {
            return;
        }
        let x = step_corner(kind, a.x, d.x, start_trim, end_trim);
        route[1].x = x;
        route[2].x = x;
    }
}

fn near(ax: f64, ay: f64, bx: f64, by: f64) -> bool {
    (ax - bx).abs() < 0.01 && (ay - by).abs() < 0.01
}

/// A route's points (stepped routes with their turns added) and the tests on its legs.
struct Legs {
    kind: Curve,
    p: Vec<RoutePoint>,
    last: usize,
    ux: f64,
    uy: f64,
    linear: bool,
}

impl Legs {
    fn new(kind: Curve, mut route: Vec<RoutePoint>, start_trim: f64, end_trim: f64) -> Self {
        let mut r = Legs {
            kind,
            p: Vec::new(),
            last: 0,
            ux: 0.0,
            uy: 0.0,
            linear: kind == Curve::Linear,
        };
        if kind.stepped() {
            moved_step(kind, &mut route, start_trim, end_trim);
            let n = route.len();
            r.p.reserve(n + 4);
            for (i, p) in route.into_iter().enumerate() {
                // Only the first leg has marker room at its start, and the last at its end.
                r.step(
                    p,
                    if i == 1 { start_trim } else { 0.0 },
                    if i + 1 == n { end_trim } else { 0.0 },
                );
                r.p.push(p);
            }
        } else {
            r.p = route;
        }
        r.last = r.p.len().saturating_sub(1);
        r
    }

    /// Adds the turn of a stepped route between the last point and `p`, where they are not in
    /// line.
    fn step(&mut self, p: RoutePoint, start_trim: f64, end_trim: f64) {
        let Some(&RoutePoint { x: px, y: py, .. }) = self.p.last() else {
            return;
        };
        if (p.x - px).abs() < 0.01 || (p.y - py).abs() < 0.01 {
            return;
        }
        // The turn: along then across, or across then along.
        if p.axis != Axis::H {
            let ty = step_corner(self.kind, py, p.y, start_trim, end_trim);
            self.turn(px, ty, px, py, p);
            self.turn(p.x, ty, px, py, p);
            return;
        }
        let tx = step_corner(self.kind, px, p.x, start_trim, end_trim);
        self.turn(tx, py, px, py, p);
        self.turn(tx, p.y, px, py, p);
    }

    fn turn(&mut self, x: f64, y: f64, px: f64, py: f64, p: RoutePoint) {
        if near(x, y, px, py) || near(x, y, p.x, p.y) {
            return;
        }
        self.p.push(RoutePoint { x, y, axis: p.axis });
    }

    /// `x(i)` for a possibly missing index (undefined in JavaScript: NaN).
    fn x(&self, i: isize) -> f64 {
        usize::try_from(i)
            .ok()
            .and_then(|i| self.p.get(i))
            .map_or(f64::NAN, |p| p.x)
    }

    fn y(&self, i: isize) -> f64 {
        usize::try_from(i)
            .ok()
            .and_then(|i| self.p.get(i))
            .map_or(f64::NAN, |p| p.y)
    }

    /// 1 where point i's leg runs across (`axis: 'h'`), else 0 (also past the end).
    fn axis(&self, i: usize) -> u8 {
        u8::from(self.p.get(i).is_some_and(|p| p.axis == Axis::H))
    }

    /// Moves point i to (x, y), keeping its axis.
    fn mv(&mut self, i: usize, x: f64, y: f64) {
        self.p[i].x = x;
        self.p[i].y = y;
    }

    fn aligned(&self, i: isize) -> bool {
        (self.x(i) - self.x(i - 1)).abs() < 0.01 || (self.y(i) - self.y(i - 1)).abs() < 0.01
    }

    fn straight(&self, i: isize) -> bool {
        self.linear || self.kind == Curve::Rounded || self.aligned(i)
    }

    /// Sets (`ux`, `uy`) to the way the line leaves point i towards point j.
    fn unit(&mut self, i: isize, j: isize, axis: u8) {
        if !self.straight(i.max(j)) {
            self.ux = if axis == 0 {
                0.0
            } else {
                sign_or_one(self.x(j) - self.x(i))
            };
            self.uy = if axis == 0 {
                sign_or_one(self.y(j) - self.y(i))
            } else {
                0.0
            };
            return;
        }
        let dx = self.x(j) - self.x(i);
        let dy = self.y(j) - self.y(i);
        let h = crate::jsnum::hypot(dx, dy);
        let len = if h == 0.0 || h.is_nan() { 1.0 } else { h };
        self.ux = dx / len;
        self.uy = dy / len;
    }

    fn length(&self, i: isize) -> f64 {
        (self.x(i) - self.x(i - 1)).abs() + (self.y(i) - self.y(i - 1)).abs()
    }

    /// Whether the route turns a right angle at point i.
    fn turns(&self, i: isize) -> bool {
        !self.linear
            && i > 0
            && i < self.last as isize
            && self.aligned(i)
            && self.aligned(i + 1)
            && self.length(i) >= 0.01
            && self.length(i + 1) >= 0.01
            && ((self.x(i) - self.x(i - 1)).abs() < 0.01)
                != ((self.x(i + 1) - self.x(i)).abs() < 0.01)
    }

    /// Whether point i lies part of the way along one straight run, where it adds nothing.
    fn mid_run(&self, i: isize) -> bool {
        if i >= self.last as isize || !self.aligned(i) || !self.aligned(i + 1) {
            return false;
        }
        let x = self.x(i);
        let y = self.y(i);
        (x - self.x(i - 1)) * (self.x(i + 1) - x) + (y - self.y(i - 1)) * (self.y(i + 1) - y) > 0.0
    }

    /// How far leg i runs along (ux, uy).
    fn along(&self, i: isize, ux: f64, uy: f64) -> f64 {
        (self.x(i) - self.x(i - 1)).abs() * ux.abs() + (self.y(i) - self.y(i - 1)).abs() * uy.abs()
    }

    /// Inserts a point at (x, y) before point `at`, with the axis of the point there now.
    fn insert(&mut self, at: usize, x: f64, y: f64) {
        let axis = self.p[at].axis;
        self.p.insert(at, RoutePoint { x, y, axis });
        self.last += 1;
    }
}

// A curve into a marker runs straight for a little way first, where there is room.
fn lead(run: f64) -> f64 {
    LEAD.min(run / 4.0)
}

/// A route's path data, trimmed at both ends for markers, with the ends and directions the
/// markers need.
#[derive(Debug, Clone)]
#[allow(missing_docs)]
pub struct RoutePath {
    pub d: String,
    pub sx: f64,
    pub sy: f64,
    pub sdx: f64,
    pub sdy: f64,
    pub ex: f64,
    pub ey: f64,
    pub edx: f64,
    pub edy: f64,
}

/// The path for a route of two or more points, trimmed at both ends to leave room for markers.
/// Between two points not in line the route is one S along the flow (or a step in a stepped
/// route); where the route turns a corner it is rounded.
pub fn route_path(route: &[RoutePoint], kind: Curve, start_trim: f64, end_trim: f64) -> RoutePath {
    draw_route(route.to_vec(), kind, start_trim, end_trim, RADIUS)
}

/// The path of a laid-out edge: [`route_path`] with the curve and corner radius the layout asks
/// for over `kind` (upstream's `drawEdgeRoute`, D878).
pub fn edge_path(edge: &LayoutModelEdge, kind: Curve, start_trim: f64, end_trim: f64) -> RoutePath {
    edge_path_through(edge, edge.points.clone(), kind, start_trim, end_trim)
}

/// [`edge_path`] for a caller that moved the ends of the route: along `points`.
pub fn edge_path_through(
    edge: &LayoutModelEdge,
    points: Vec<RoutePoint>,
    kind: Curve,
    start_trim: f64,
    end_trim: f64,
) -> RoutePath {
    draw_route(
        points,
        edge.curve.unwrap_or(kind),
        start_trim,
        end_trim,
        edge.radius.unwrap_or(RADIUS),
    )
}

/// Works on its own copy of the route.
fn draw_route(
    route: Vec<RoutePoint>,
    kind: Curve,
    start_trim: f64,
    end_trim: f64,
    radius: f64,
) -> RoutePath {
    let mut r = Legs::new(kind, route, start_trim, end_trim);
    let last = r.last;
    let li = last as isize;
    r.unit(0, 1, r.axis(1));
    let (sdx, sdy) = (r.ux, r.uy);
    r.unit(li - 1, li, r.axis(last));
    let (edx, edy) = (r.ux, r.uy);
    let (sx, sy) = (r.x(0), r.y(0));
    let (ex, ey) = (r.x(li), r.y(li));
    r.mv(0, sx + sdx * start_trim, sy + sdy * start_trim);
    r.mv(last, ex - edx * end_trim, ey - edy * end_trim);
    let arrives = if end_trim > 0.0 && (!r.straight(li) || r.turns(li - 1)) {
        lead(r.along(li, edx, edy))
    } else {
        0.0
    };
    let leaves = if start_trim > 0.0 && (!r.straight(1) || r.turns(1)) {
        lead(r.along(1, sdx, sdy))
    } else {
        0.0
    };
    if arrives >= 1.0 {
        r.insert(last, r.x(li) - edx * arrives, r.y(li) - edy * arrives);
    }
    if leaves >= 1.0 {
        r.insert(1, r.x(0) + sdx * leaves, r.y(0) + sdy * leaves);
    }
    RoutePath {
        d: draw(&mut r, kind, radius),
        sx,
        sy,
        sdx: -sdx,
        sdy: -sdy,
        ex,
        ey,
        edx,
        edy,
    }
}

/// The pen drawing a route: the path so far and where it has reached.
struct Pen {
    b: PathBuilder,
    at_x: f64,
    at_y: f64,
}

impl Pen {
    fn line_to(&mut self, x: f64, y: f64) {
        if near(x, y, self.at_x, self.at_y) {
            return;
        }
        self.b = std::mem::take(&mut self.b).line_to(x, y);
        self.at_x = x;
        self.at_y = y;
    }

    /// One S along the flow to point i, which is not in line with the point before it.
    fn sweep(&mut self, r: &Legs, i: usize) {
        let (at_x, at_y) = (self.at_x, self.at_y);
        let x = r.x(i as isize);
        let y = r.y(i as isize);
        let down = r.axis(i) == 0;
        let run = if down { y - at_y } else { x - at_x };
        let k = run.abs() * ease(if down { x - at_x } else { y - at_y }, run);
        let ux = if down { 0.0 } else { sign(run) * k };
        let uy = if down { sign(run) * k } else { 0.0 };
        self.b = std::mem::take(&mut self.b).curve_to(at_x + ux, at_y + uy, x - ux, y - uy, x, y);
        self.at_x = x;
        self.at_y = y;
    }

    /// The rounded right-angle turn at point i.
    fn corner(&mut self, r: &mut Legs, i: usize, kind: Curve, radius: f64) {
        let ii = i as isize;
        let x = r.x(ii);
        let y = r.y(ii);
        let mut before = if r.turns(ii - 1) {
            r.length(ii) / 2.0
        } else {
            r.length(ii)
        };
        let mut after = if r.turns(ii + 1) {
            r.length(ii + 1) / 2.0
        } else {
            r.length(ii + 1)
        };
        if kind == Curve::Rounded {
            before = radius.min(before).min(after);
            after = before;
        }
        // A step curve turns at the point itself, as does a rounded corner of radius 0: a right
        // angle.
        if kind.stepped() || before == 0.0 || before.is_nan() {
            self.line_to(x, y);
            return;
        }
        r.unit(ii - 1, ii, r.axis(i));
        let (ux, uy) = (r.ux, r.uy);
        r.unit(ii, ii + 1, r.axis(i + 1));
        let (vx, vy) = (r.ux, r.uy);
        self.line_to(x - ux * before, y - uy * before);
        let at_x = x + vx * after;
        let at_y = y + vy * after;
        self.at_x = at_x;
        self.at_y = at_y;
        let b = std::mem::take(&mut self.b);
        // A right-angle turn, so the arc's radius is its leg; the sweep follows the turn (y down).
        self.b = if kind == Curve::Rounded {
            b.arc_to(
                before,
                before,
                0.0,
                false,
                ux * vy - uy * vx > 0.0,
                at_x,
                at_y,
            )
        } else {
            b.curve_to(
                x - ux * before * (1.0 - HANDLE),
                y - uy * before * (1.0 - HANDLE),
                x + vx * after * (1.0 - HANDLE),
                y + vy * after * (1.0 - HANDLE),
                at_x,
                at_y,
            )
        };
    }
}

/// The path data through a route's points: S-curves between offset points, corners rounded.
fn draw(r: &mut Legs, kind: Curve, radius: f64) -> String {
    let mut pen = Pen {
        b: PathBuilder::new().move_to(r.x(0), r.y(0)),
        at_x: r.x(0),
        at_y: r.y(0),
    };
    for i in 1..=r.last {
        let ii = i as isize;
        if !r.straight(ii) {
            pen.sweep(r, i);
        } else if r.turns(ii) {
            pen.corner(r, i, kind, radius);
        } else if !r.mid_run(ii) {
            pen.line_to(r.x(ii), r.y(ii));
        }
    }
    pen.b.done()
}
