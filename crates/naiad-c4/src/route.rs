// Ported from @mermaid-js/diagram-c4 13.0.0, `src/layout/route.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// Upstream ports it from Pele's `src/diagrams/c4/route.ts` (https://github.com/obsidianmd/pele),
// Copyright (c) 2026 kepano. MIT License.

//! The C4 relation router: a straight line where it crosses no other shape; past a shape, an
//! orthogonal elbow through a free lane in the gap between columns or rows, or a detour lane
//! round the shapes in the way; ports spread along a side, reverse pairs shifted apart,
//! self-loops on the right side. Boxes are named by their index into one list, so identity
//! is an index comparison.

use std::collections::HashMap;

use naiad_core::jsnum::hypot;

use crate::channels::{Port, Taken, channel_path};
use crate::shapes::{
    Form, Outline, Sides, hit, hit_rect, inside_along, js_max, js_min, m, port_box, sides_of, sign,
};

/// Whether a polyline (x, y pairs) crosses the rectangle.
pub fn crosses(points: &[f64], b: &Outline) -> bool {
    crosses_sides(points, &sides_of(b))
}

/// Whether a polyline (x, y pairs) crosses the rectangle given by its sides.
fn crosses_sides(points: &[f64], s: &Sides) -> bool {
    let mut i = 2;
    while i < points.len() {
        let px = points[i - 2];
        let py = points[i - 1];
        if hit_rect(s, (px, py), (points[i] - px, points[i + 1] - py)) <= 1.0 {
            return true;
        }
        i += 2;
    }
    false
}

/// The polyline a relation's label should keep off.
pub fn line_of(points: &[f64], controls: Option<&[f64]>) -> Vec<f64> {
    match controls {
        Some(c) if c.len() >= 4 => {
            let mut v = vec![points[0], points[1]];
            v.extend_from_slice(c);
            v.extend_from_slice(&[points[2], points[3]]);
            v
        }
        _ => points.to_vec(),
    }
}

fn contains(outer: &Outline, inner: &Outline) -> bool {
    outer.x <= inner.x
        && outer.y <= inner.y
        && outer.x + outer.width >= inner.x + inner.width
        && outer.y + outer.height >= inner.y + inner.height
}

fn cx(b: &Outline) -> f64 {
    b.x + b.width / 2.0
}

fn cy(b: &Outline) -> f64 {
    b.y + b.height / 2.0
}

/// `Math.min(t, 1)`.
fn min1(t: f64) -> f64 {
    js_min(t, 1.0)
}

fn len_or_one(dx: f64, dy: f64) -> f64 {
    let l = hypot(dx, dy);
    if l == 0.0 || l.is_nan() { 1.0 } else { l }
}

/// Where on the outer box's nearest side a short line to the inner box starts.
fn nearest_side(outer: &Outline, inner: &Outline) -> (f64, f64) {
    let left = inner.x - outer.x;
    let right = outer.x + outer.width - inner.x - inner.width;
    let top = inner.y - outer.y;
    let bottom = outer.y + outer.height - inner.y - inner.height;
    let least = js_min(js_min(left, right), js_min(top, bottom));
    if least == left || least == right {
        let x = if least == left {
            outer.x
        } else {
            outer.x + outer.width
        };
        return (x, cy(inner));
    }
    let y = if least == bottom {
        outer.y + outer.height
    } else {
        outer.y
    };
    (cx(inner), y)
}

/// The unit normal of a line, to the left of its way in the drawing; a point reads as level.
fn unit_normal([px, py, qx, qy]: [f64; 4]) -> (f64, f64) {
    let len = len_or_one(qx - px, qy - py);
    (-(qy - py) / len, (qx - px) / len)
}

/// One box holds the other: a short line from the nearest side of the outer box, moved along
/// that side by `shift` (the outer box is `a` when `down`).
fn nested_line(outer: &Outline, inner: &Outline, down: bool, shift: f64) -> [f64; 4] {
    let (ox, oy) = nearest_side(outer, inner);
    let n = unit_normal([ox, oy, cx(inner), cy(inner)]);
    let sh = if down { shift } else { -shift };
    let (sx, sy) = (ox + n.0 * sh, oy + n.1 * sh);
    let (ix, iy) = (cx(inner) + n.0 * sh, cy(inner) + n.1 * sh);
    let t = min1(hit(inner, (sx, sy), (ix, iy)));
    let mx = sx + (ix - sx) * t;
    let my = sy + (iy - sy) * t;
    if down {
        [sx, sy, mx, my]
    } else {
        [mx, my, sx, sy]
    }
}

/// The line between the middles of a and b before any shift. Shapes that share a column or a
/// row are joined by an upright or level line through the shared span. Each shape offers its
/// [`port_box`]: a person beside another shape is joined at its body (D679).
fn base_line(outline_a: &Outline, outline_b: &Outline) -> [f64; 4] {
    let (a, b) = (&port_box(outline_a), &port_box(outline_b));
    let x0 = js_max(a.x, b.x);
    let x1 = js_min(a.x + a.width, b.x + b.width);
    let y0 = js_max(a.y, b.y);
    let y1 = js_min(a.y + a.height, b.y + b.height);
    if x0 < x1 {
        return [(x0 + x1) / 2.0, cy(a), (x0 + x1) / 2.0, cy(b)];
    }
    if y0 < y1 {
        return [cx(a), (y0 + y1) / 2.0, cx(b), (y0 + y1) / 2.0];
    }
    [cx(a), cy(a), cx(b), cy(b)]
}

/// The straight line from a to b, shifted sideways by `shift` while it still meets both.
fn apart_line(a: &Outline, b: &Outline, shift: f64) -> [f64; 4] {
    let [mut px, mut py, mut qx, mut qy] = base_line(a, b);
    let len = len_or_one(qx - px, qy - py);
    let nx = (-(qy - py) / len) * shift;
    let ny = ((qx - px) / len) * shift;
    let mut ta = hit(a, (qx + nx, qy + ny), (px + nx, py + ny));
    let mut tb = hit(b, (px + nx, py + ny), (qx + nx, qy + ny));
    if ta <= 1.0 && tb <= 1.0 {
        px += nx;
        py += ny;
        qx += nx;
        qy += ny;
    } else {
        [px, py, qx, qy] = [cx(a), cy(a), cx(b), cy(b)];
        ta = min1(hit(a, (qx, qy), (px, py)));
        tb = min1(hit(b, (px, py), (qx, qy)));
    }
    [
        qx + (px - qx) * ta,
        qy + (py - qy) * ta,
        px + (qx - px) * tb,
        py + (qy - py) * tb,
    ]
}

/// The straight line from a to b: x, y of its start, then of its end.
fn connect(a: &Outline, b: &Outline, shift: f64) -> [f64; 4] {
    let down = contains(a, b);
    if down || contains(b, a) {
        return if down {
            nested_line(a, b, true, shift)
        } else {
            nested_line(b, a, false, shift)
        };
    }
    apart_line(a, b, shift)
}

/// How far the straight line between a and b can move to either side and still meet both
/// outlines, less `PORT_INSET`: the room the relations between them share.
pub fn pair_room(a: &Outline, b: &Outline) -> f64 {
    let down = contains(a, b);
    if down || contains(b, a) {
        let (outer, inner) = if down { (a, b) } else { (b, a) };
        let middle = (cx(inner), cy(inner));
        let (ox, oy) = nearest_side(outer, inner);
        let n = unit_normal([ox, oy, middle.0, middle.1]);
        let (u, v) = inside_along(inner, middle, n);
        return js_max(0.0, js_min(u, v) - m::PORT_INSET);
    }
    let line = base_line(a, b);
    let n = unit_normal(line);
    let (u, v) = inside_along(&port_box(a), (line[0], line[1]), n);
    let (w, x) = inside_along(&port_box(b), (line[2], line[3]), n);
    let reach = js_min(js_min(u, v), js_min(w, x));
    js_max(0.0, reach - m::PORT_INSET)
}

/// The sides of a box a line leaves or reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left = 0,
    Right = 1,
    Top = 2,
    Bottom = 3,
}

/// The router's work counter: comparisons made, against its budget.
#[derive(Debug, Clone)]
pub struct Work {
    budget: f64,
    spent: f64,
}

impl Work {
    pub fn new(budget: f64) -> Self {
        Self { budget, spent: 0.0 }
    }

    pub fn charge(&mut self, n: f64) {
        self.spent += n;
    }

    pub fn done(&self) -> bool {
        self.spent >= self.budget
    }
}

/// What the routes drawn so far take up.
pub struct Lanes {
    pub work: Work,
    pub(crate) upright: Vec<f64>,
    pub(crate) level: Vec<f64>,
    frames: [Vec<f64>; 2],
    taken: HashMap<usize, Vec<(Side, f64)>>,
}

impl Lanes {
    pub fn new(work: Work) -> Self {
        Self {
            work,
            upright: Vec::new(),
            level: Vec::new(),
            frames: [Vec::new(), Vec::new()],
            taken: HashMap::new(),
        }
    }

    fn near(work: &mut Work, list: &[f64], gap: f64, at: f64, lo: f64, hi: f64) -> bool {
        work.charge(list.len() as f64 / 3.0);
        let mut i = 0;
        while i < list.len() {
            if (list[i] - at).abs() < gap && list[i + 1] < hi && list[i + 2] > lo {
                return true;
            }
            i += 3;
        }
        false
    }

    pub fn free(&mut self, upright: bool, at: f64, a0: f64, a1: f64) -> bool {
        let lo = js_min(a0, a1);
        let hi = js_max(a0, a1);
        let list = if upright { &self.upright } else { &self.level };
        if Self::near(&mut self.work, list, m::NEAR, at, lo, hi) {
            return false;
        }
        let frames = &self.frames[if upright { 0 } else { 1 }];
        !Self::near(&mut self.work, frames, m::FRAME_NEAR, at, lo, hi)
    }

    /// Whether no upright or level stretch of a path takes another route's lane.
    pub fn free_path(&mut self, points: &[f64]) -> bool {
        let mut i = 2;
        while i < points.len() {
            let (px, py, qx, qy) = (points[i - 2], points[i - 1], points[i], points[i + 1]);
            let clear = if px == qx {
                self.free(true, px, py, qy)
            } else {
                py != qy || self.free(false, py, px, qx)
            };
            if !clear {
                return false;
            }
            i += 2;
        }
        true
    }

    /// How far the lanes are filled, and the claims on the two ends of the next route.
    pub fn mark(&self, ends: [usize; 2]) -> Mark {
        Mark {
            upright: self.upright.len(),
            level: self.level.len(),
            claims: ends.map(|b| (b, self.taken.get(&b).map_or(0, Vec::len))),
        }
    }

    /// A copy of the lanes as they stood at `mark`, to try another way for the same relation.
    /// One route claims places on its two ends alone, so the other claim lists are shared.
    pub fn fork(&mut self, mark: &Mark) -> Lanes {
        self.work
            .charge((mark.upright + mark.level) as f64 / 3.0 + self.taken.len() as f64);
        let mut taken = self.taken.clone();
        for &(b, length) in &mark.claims {
            let kept = self
                .taken
                .get(&b)
                .map_or_else(Vec::new, |v| v.iter().take(length).copied().collect());
            taken.insert(b, kept);
        }
        Lanes {
            work: self.work.clone(),
            upright: self.upright.iter().take(mark.upright).copied().collect(),
            level: self.level.iter().take(mark.level).copied().collect(),
            frames: self.frames.clone(),
            taken,
        }
    }

    /// Takes on what a fork of these lanes ended up with (its work is counted by the caller).
    pub fn adopt(&mut self, fork: Lanes) {
        self.upright = fork.upright;
        self.level = fork.level;
        self.taken = fork.taken;
    }

    pub fn crossings(&mut self, points: &[f64]) -> usize {
        let mut count = 0;
        let mut i = 2;
        while i < points.len() {
            let upright = points[i] == points[i - 2];
            let at = if upright { points[i] } else { points[i + 1] };
            let (p, q) = if upright {
                (points[i - 1], points[i + 1])
            } else {
                (points[i - 2], points[i])
            };
            let lo = js_min(p, q);
            let hi = js_max(p, q);
            let list = if upright { &self.level } else { &self.upright };
            self.work.charge(list.len() as f64 / 3.0);
            let mut j = 0;
            while j < list.len() {
                if list[j] > lo && list[j] < hi && list[j + 1] < at && list[j + 2] > at {
                    count += 1;
                }
                j += 3;
            }
            i += 2;
        }
        count
    }

    pub fn frame(&mut self, b: &Outline) {
        let (x, y, w, h) = (b.x, b.y, b.width, b.height);
        self.frames[0].extend_from_slice(&[x, y, y + h, x + w, y, y + h]);
        self.frames[1].extend_from_slice(&[y, x, x + w, y + h, x, x + w]);
    }

    pub fn take(&mut self, points: &[f64]) {
        let mut i = 2;
        while i < points.len() {
            if points[i] == points[i - 2] {
                self.upright.extend_from_slice(&[
                    points[i],
                    js_min(points[i - 1], points[i + 1]),
                    js_max(points[i - 1], points[i + 1]),
                ]);
            } else if points[i + 1] == points[i - 1] {
                self.level.extend_from_slice(&[
                    points[i + 1],
                    js_min(points[i - 2], points[i]),
                    js_max(points[i - 2], points[i]),
                ]);
            }
            i += 2;
        }
    }

    /// Where on one side of a shape a line can leave or arrive, between lo and hi.
    fn ports(&self, b: usize, side: Side, want: f64, lo: f64, hi: f64) -> Vec<f64> {
        let used: &[(Side, f64)] = self.taken.get(&b).map_or(&[], |v| v.as_slice());
        let mut out = Vec::new();
        for k in 0..m::PORT_TRIES {
            if out.len() >= m::PORT_CANDIDATES {
                break;
            }
            let s = if k & 1 == 1 { 1.0 } else { -1.0 };
            let at = want + s * (k as f64 / 2.0).ceil() * m::PORT_STEP;
            if at < lo || at > hi {
                continue;
            }
            let clear = !used
                .iter()
                .any(|&(sd, u)| sd == side && (u - at).abs() < m::PORT_STEP);
            if clear {
                out.push(at);
            }
        }
        if out.is_empty() { vec![want] } else { out }
    }

    fn claim(&mut self, b: usize, side: Side, at: f64) {
        self.taken.entry(b).or_default().push((side, at));
    }
}

/// The lanes' fill and the claims on two ends, as they stood before a route (see `Lanes::mark`).
pub struct Mark {
    upright: usize,
    level: usize,
    claims: [(usize, usize); 2],
}

/// A routed relation.
#[derive(Debug, Clone, PartialEq)]
pub struct Route {
    pub kind: &'static str,
    pub points: Vec<f64>,
    pub controls: Option<Vec<f64>>,
    pub sdx: f64,
    pub sdy: f64,
    pub edx: f64,
    pub edy: f64,
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub nx: f64,
    pub ny: f64,
    pub lean: f64,
    pub room: f64,
}

/// Whether a polyline crosses none of `others` but the ends `a` and `b`.
fn clear_of(
    points: &[f64],
    boxes: &[Outline],
    others: &[usize],
    a: usize,
    b: usize,
    work: &mut Work,
) -> bool {
    work.charge(others.len() as f64);
    for &o in others {
        if o != a && o != b && crosses(points, &boxes[o]) {
            return false;
        }
    }
    true
}

/// The route for a line with corners through `points`; `along` is the stretch its label sits
/// on.
fn bent(points: Vec<f64>, along: usize, nx: f64, lean: f64, room: f64) -> Route {
    let n = points.len();
    Route {
        kind: "bent",
        sdx: -sign(points[2] - points[0]),
        sdy: -sign(points[3] - points[1]),
        edx: sign(points[n - 2] - points[n - 4]),
        edy: sign(points[n - 1] - points[n - 3]),
        x0: points[along],
        y0: points[along + 1],
        x1: points[along + 2],
        y1: points[along + 3],
        nx,
        ny: 0.0,
        lean,
        room,
        controls: None,
        points,
    }
}

/// Lanes across the gap from lo to hi, the middle first.
fn across(lo: f64, hi: f64) -> Vec<f64> {
    let mut out = Vec::new();
    let mid = (lo + hi) / 2.0;
    let step = js_max(m::LANE_STEP, (hi - lo) / m::LANE_SPLIT);
    for k in 0..m::ACROSS_TRIES {
        let s = if k & 1 == 1 { 1.0 } else { -1.0 };
        let at = mid + s * (k as f64 / 2.0).ceil() * step;
        if at >= lo + m::NEAR && at <= hi - m::NEAR {
            out.push(at);
        }
    }
    out
}

/// Ports along a side of a box, clear of its corners.
fn ports_on(lanes: &Lanes, boxes: &[Outline], b: usize, side: Side, want: f64) -> Vec<f64> {
    // Upright sides on the port box (a person's body, D679); a `want` outside the side moves
    // to its nearest end.
    let upright = side == Side::Left || side == Side::Right;
    let port = if upright {
        port_box(&boxes[b])
    } else {
        boxes[b]
    };
    let (lo, hi) = if upright {
        (port.y + m::PORT_INSET, port.y + port.height - m::PORT_INSET)
    } else {
        (port.x + m::PORT_INSET, port.x + port.width - m::PORT_INSET)
    };
    lanes.ports(b, side, js_min(hi, js_max(lo, want)), lo, hi)
}

struct Best {
    points: Vec<f64>,
    cost: f64,
    upright: bool,
    sides: [Side; 2],
}

/// The length of a path of upright and level stretches.
fn manhattan(points: &[f64]) -> f64 {
    let mut length = 0.0;
    let mut i = 2;
    while i < points.len() {
        length += (points[i] - points[i - 2]).abs() + (points[i + 1] - points[i - 1]).abs();
        i += 2;
    }
    length
}

/// Whether a path of upright and level stretches keeps `m::NEAR` from every one of `list`.
fn keeps_apart(points: &[f64], boxes: &[Outline], list: &[usize], work: &mut Work) -> bool {
    work.charge(list.len() as f64);
    list.iter().all(|&o| {
        let Sides { x0, y0, x1, y1 } = sides_of(&boxes[o]);
        let mut i = 2;
        while i < points.len() {
            let (px, py, qx, qy) = (points[i - 2], points[i - 1], points[i], points[i + 1]);
            let dx = js_max(js_max(x0 - js_max(px, qx), 0.0), js_min(px, qx) - x1);
            let dy = js_max(js_max(y0 - js_max(py, qy), 0.0), js_min(py, qy) - y1);
            if hypot(dx, dy) < m::NEAR {
                return false;
            }
            i += 2;
        }
        true
    })
}

/// The state of one elbow search: the best path so far, and whether the lanes must keep
/// `m::NEAR` from the other elements (the first pass; see `elbow`).
struct Elbow<'a> {
    boxes: &'a [Outline],
    others: &'a [usize],
    ai: usize,
    bi: usize,
    best: Option<Best>,
    version: usize,
    apart: bool,
    rest: Vec<usize>,
}

impl Elbow<'_> {
    fn consider(&mut self, lanes: &mut Lanes, points: Vec<f64>, upright: bool, sides: [Side; 2]) {
        // A spent budget ends the search: the line goes straight.
        if lanes.work.done() {
            return;
        }
        if !clear_of(
            &points,
            self.boxes,
            self.others,
            self.ai,
            self.bi,
            &mut lanes.work,
        ) {
            return;
        }
        if !lanes.free_path(&points)
            || (self.apart && !keeps_apart(&points, self.boxes, &self.rest, &mut lanes.work))
        {
            return;
        }
        let cost = lanes.crossings(&points) as f64 * m::ELBOW_CROSSING_COST + manhattan(&points);
        if self.best.as_ref().is_none_or(|b| cost < b.cost) {
            self.best = Some(Best {
                points,
                cost,
                upright,
                sides,
            });
            self.version += 1;
        }
    }

    /// Each pair of ports in turn, with each lane across the gap: the first pair with a clear
    /// lane wins.
    fn search(
        &mut self,
        lanes: &mut Lanes,
        ports: (&[f64], &[f64]),
        across: &[f64],
        shape: (bool, [Side; 2]),
        make: impl Fn(f64, f64, f64) -> Vec<f64>,
    ) {
        for &p0 in ports.0 {
            for &p1 in ports.1 {
                let before = self.version;
                for &lane in across {
                    let points = make(p0, p1, lane);
                    self.consider(lanes, points, shape.0, shape.1);
                    if self.version != before {
                        return;
                    }
                }
            }
        }
    }

    fn side_to_side(&mut self, lanes: &mut Lanes, a: &Outline, b: &Outline) {
        let (ax, ay, bx, by) = (cx(a), cy(a), cx(b), cy(b));
        let right = bx > ax;
        let down = sign(by - ay);
        let sides = if right {
            [Side::Right, Side::Left]
        } else {
            [Side::Left, Side::Right]
        };
        let ports0 = ports_on(
            lanes,
            self.boxes,
            self.ai,
            sides[0],
            ay + (down * a.height) / 4.0,
        );
        let ports1 = ports_on(
            lanes,
            self.boxes,
            self.bi,
            sides[1],
            by - (down * b.height) / 4.0,
        );
        let lanes_across = across(
            if right { a.x + a.width } else { b.x + b.width },
            if right { b.x } else { a.x },
        );
        self.search(
            lanes,
            (&ports0, &ports1),
            &lanes_across,
            (true, sides),
            |y0, y1, lane| {
                let x0 = lane + (ax - lane) * min1(hit(a, (lane, y0), (ax, y0)));
                let x1 = lane + (bx - lane) * min1(hit(b, (lane, y1), (bx, y1)));
                vec![x0, y0, lane, y0, lane, y1, x1, y1]
            },
        );
    }

    fn top_to_bottom(&mut self, lanes: &mut Lanes, a: &Outline, b: &Outline) {
        let (ax, ay, bx, by) = (cx(a), cy(a), cx(b), cy(b));
        let below = by > ay;
        let sideways = sign(bx - ax);
        let sides = if below {
            [Side::Bottom, Side::Top]
        } else {
            [Side::Top, Side::Bottom]
        };
        let ports0 = ports_on(
            lanes,
            self.boxes,
            self.ai,
            sides[0],
            ax + (sideways * a.width) / 4.0,
        );
        let ports1 = ports_on(
            lanes,
            self.boxes,
            self.bi,
            sides[1],
            bx - (sideways * b.width) / 4.0,
        );
        let lanes_across = across(
            if below {
                a.y + a.height
            } else {
                b.y + b.height
            },
            if below { b.y } else { a.y },
        );
        self.search(
            lanes,
            (&ports0, &ports1),
            &lanes_across,
            (false, sides),
            |x0, x1, lane| {
                let y0 = lane + (ay - lane) * min1(hit(a, (x0, lane), (x0, ay)));
                let y1 = lane + (by - lane) * min1(hit(b, (x1, lane), (x1, by)));
                vec![x0, y0, x0, lane, x1, lane, x1, y1]
            },
        );
    }

    fn sweep(&mut self, lanes: &mut Lanes, a: &Outline, b: &Outline) {
        if a.x + a.width <= b.x || b.x + b.width <= a.x {
            self.side_to_side(lanes, a, b);
        }
        if a.y + a.height <= b.y || b.y + b.height <= a.y {
            self.top_to_bottom(lanes, a, b);
        }
    }
}

fn elbow(
    ai: usize,
    bi: usize,
    boxes: &[Outline],
    others: &[usize],
    lanes: &mut Lanes,
) -> Option<Route> {
    let a = &boxes[ai];
    let b = &boxes[bi];
    // The elements a stub or the lane keeps off; `across` keeps the lane off the two ends.
    let rest: Vec<usize> = others
        .iter()
        .copied()
        .filter(|&o| o != ai && o != bi)
        .collect();
    let mut el = Elbow {
        boxes,
        others,
        ai,
        bi,
        best: None,
        version: 0,
        apart: true,
        rest,
    };
    // The elbows that keep `m::NEAR` from the elements first, else any clear one (#1177).
    el.sweep(lanes, a, b);
    if el.best.is_none() {
        el.apart = false;
        el.sweep(lanes, a, b);
    }
    let best = el.best?;
    let points = best.points;
    lanes.take(&points);
    lanes.claim(
        ai,
        best.sides[0],
        if best.upright { points[1] } else { points[0] },
    );
    lanes.claim(
        bi,
        best.sides[1],
        if best.upright { points[7] } else { points[6] },
    );
    let room = if best.upright { m::NARROW } else { m::WIDE };
    Some(bent(points, 2, 0.0, 0.0, room))
}

/// A self-loop's place among the loops on its shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoopPlace {
    pub nth: usize,
    pub count: usize,
}

const ONE_LOOP: LoopPlace = LoopPlace { nth: 0, count: 1 };

/// Where on `a`'s right side its self-loops end: the middle, and how far from it either way.
fn loop_stretch(a: &Outline, count: usize) -> (f64, f64) {
    if count == 1 {
        return (cy(a), js_max(0.0, a.height / 2.0 - m::LOOP_SPREAD_INSET));
    }
    let at = (a.x + a.width - m::SHAPE_RADIUS, cy(a));
    let (up, down) = inside_along(a, at, (0.0, 1.0));
    (
        cy(a) + (down - up) / 2.0,
        js_max(0.0, (up + down) / 2.0 - m::LOOP_SPREAD_INSET),
    )
}

/// A self-loop on the right side of `a`, its ends on the outline; several share the side.
fn self_loop(a: &Outline, place: LoopPlace) -> Route {
    let LoopPlace { nth, count } = place;
    let (middle, half) = loop_stretch(a, count);
    let spread = js_min(half / (2.0 * count as f64 - 1.0), m::LOOP_SPREAD);
    let x = a.x + a.width;
    let y = middle + (4.0 * nth as f64 - 2.0 * (count as f64 - 1.0)) * spread;
    let far = x + m::LOOP;
    let end_at = |yy: f64| far + (cx(a) - far) * min1(hit(a, (far, yy), (cx(a), yy)));
    let sx = end_at(y - spread);
    let ex = end_at(y + spread);
    let len = len_or_one(m::LOOP, spread);
    let ux = m::LOOP / len;
    let uy = spread / len;
    Route {
        kind: "loop",
        points: vec![sx, y - spread, ex, y + spread],
        controls: Some(vec![far, y - spread * 2.0, far, y + spread * 2.0]),
        sdx: -ux,
        sdy: uy,
        edx: -ux,
        edy: -uy,
        x0: far + m::LOOP_LABEL_GAP,
        y0: y,
        x1: far + m::LOOP_LABEL_GAP,
        y1: y,
        nx: 1.0,
        ny: 0.0,
        lean: 0.0,
        room: m::LOOP_ROOM,
    }
}

/// The shapes a route steers clear of: `others` (none skips the check, over the budget) and the
/// boundary `headers`.
#[derive(Clone, Copy)]
pub struct Avoid<'a> {
    pub others: Option<&'a [usize]>,
    pub headers: &'a [usize],
}

/// Routes a relation from box `a` to box `b`. `shift` moves the line sideways, off the others
/// between the same two shapes. `place` places a self-loop among the others on its shape.
/// `others` are the shapes to steer clear of; none skips that check. `headers` are the boundary
/// headers a line keeps off where it can (tags only, #997; see `steers_clear`).
pub fn route(
    ai: usize,
    bi: usize,
    boxes: &[Outline],
    shift: f64,
    place: Option<LoopPlace>,
    avoid: Avoid<'_>,
    lanes: &mut Lanes,
) -> Route {
    let Avoid { others, headers } = avoid;
    if ai == bi {
        return self_loop(&boxes[ai], place.unwrap_or(ONE_LOOP));
    }
    let mark = lanes.mark([ai, bi]);
    let plain = route_along(ai, bi, boxes, shift, others, lanes);
    let Some(others) = others else {
        return plain;
    };
    if lanes.work.done() || clear_of(&plain.points, boxes, headers, ai, bi, &mut lanes.work) {
        return plain;
    }
    // Steer round the headers in a fork of the lanes as they stood before the plain route, and
    // keep that only where it is clear.
    let mut trial = lanes.fork(&mark);
    let both: Vec<usize> = others.iter().chain(headers).copied().collect();
    let steered = route_along(ai, bi, boxes, shift, Some(&both), &mut trial);
    lanes.work = trial.work.clone();
    if !steers_clear(&steered, ai, bi, boxes, others, headers, &mut lanes.work) {
        return plain;
    }
    lanes.adopt(trial);
    steered
}

/// The route round `blocks` (or straight, when none are given) for the line from `ai` to `bi`.
fn route_along(
    ai: usize,
    bi: usize,
    boxes: &[Outline],
    shift: f64,
    blocks: Option<&[usize]>,
    lanes: &mut Lanes,
) -> Route {
    let (a, b) = (&boxes[ai], &boxes[bi]);
    let line = connect(a, b, shift);
    if let Some(blocks) = blocks
        && let Some(r) = around(ai, bi, boxes, blocks, lanes, line, shift)
    {
        return r;
    }
    straight(line, shift, lanes)
}

/// Whether a line steered round headers is worth taking: it crosses no header and no element, and
/// where it bends it keeps `m::NEAR` from every element but its ends (#1177). A straight one has
/// kept that already (`past_headers`).
fn steers_clear(
    r: &Route,
    ai: usize,
    bi: usize,
    boxes: &[Outline],
    others: &[usize],
    headers: &[usize],
    work: &mut Work,
) -> bool {
    if !clear_of(&r.points, boxes, headers, ai, bi, work)
        || !clear_of(&r.points, boxes, others, ai, bi, work)
    {
        return false;
    }
    let rest: Vec<usize> = others
        .iter()
        .copied()
        .filter(|&o| o != ai && o != bi)
        .collect();
    r.kind == "line" || keeps_apart(&r.points, boxes, &rest, work)
}

/// The sides of `b`, moved out by `by`.
fn grown(b: &Outline, by: f64) -> Sides {
    let Sides { x0, y0, x1, y1 } = sides_of(b);
    Sides {
        x0: x0 - by,
        y0: y0 - by,
        x1: x1 + by,
        y1: y1 + by,
    }
}

/// The straight line from a to b moved sideways past the headers in its way (#997), where they
/// alone block it and it is not already one of a pair: the nearest to the middle, within the room
/// the two shapes share, that keeps `m::NEAR` from every other box and off the lanes taken.
fn past_headers(
    ai: usize,
    bi: usize,
    boxes: &[Outline],
    others: &[usize],
    lanes: &mut Lanes,
    shift: f64,
    in_the_way: &dyn Fn(usize) -> bool,
) -> Option<[f64; 4]> {
    if shift != 0.0
        || others
            .iter()
            .any(|&o| boxes[o].form != Form::Header && in_the_way(o))
    {
        return None;
    }
    let (a, b) = (&boxes[ai], &boxes[bi]);
    let room = pair_room(a, b);
    let rest: Vec<usize> = others
        .iter()
        .copied()
        .filter(|&o| o != ai && o != bi)
        .collect();
    let mut k = 1;
    while !lanes.work.done() && (k as f64 / 2.0).ceil() * m::LANE_STEP <= room {
        let step = (k as f64 / 2.0).ceil() * m::LANE_STEP;
        let line = connect(a, b, if k & 1 == 1 { step } else { -step });
        lanes.work.charge(rest.len() as f64);
        if rest
            .iter()
            .all(|&o| !crosses_sides(&line, &grown(&boxes[o], m::NEAR)))
            && lanes.free_path(&line)
        {
            return Some(line);
        }
        k += 1;
    }
    None
}

/// The way round the shapes in the way of the straight line from a to b: a detour for an
/// upright or level line, else an elbow, else a path through the channels between the shapes.
/// None when nothing is in the way, when one holds the other, when no path is clear, or once the
/// budget is spent.
fn around(
    ai: usize,
    bi: usize,
    boxes: &[Outline],
    others: &[usize],
    lanes: &mut Lanes,
    line: [f64; 4],
    shift: f64,
) -> Option<Route> {
    let [sx, sy, ex, ey] = line;
    let a = &boxes[ai];
    let b = &boxes[bi];
    let in_the_way = |o: usize| {
        o != ai && o != bi && hit_rect(&sides_of(&boxes[o]), (sx, sy), (ex - sx, ey - sy)) <= 1.0
    };
    lanes.work.charge(others.len() as f64);
    if contains(a, b) || contains(b, a) || !others.iter().any(|&o| in_the_way(o)) {
        return None;
    }
    if let Some(past) = past_headers(ai, bi, boxes, others, lanes, shift, &in_the_way) {
        return Some(straight(past, 0.0, lanes));
    }
    let upright = sx == ex;
    if upright || sy == ey {
        return Some(detour(ai, bi, boxes, others, lanes, upright, line));
    }
    elbow(ai, bi, boxes, others, lanes).or_else(|| channel(ai, bi, boxes, others, lanes))
}

/// The straight line as a route, its label pushed to the side of `shift`.
fn straight(line: [f64; 4], shift: f64, lanes: &mut Lanes) -> Route {
    let [sx, sy, ex, ey] = line;
    let len = len_or_one(ex - sx, ey - sy);
    let dx = (ex - sx) / len;
    let dy = (ey - sy) / len;
    if sx == ex || sy == ey {
        lanes.take(&[sx, sy, ex, ey]);
    }
    Route {
        kind: "line",
        points: vec![sx, sy, ex, ey],
        controls: None,
        sdx: -dx,
        sdy: -dy,
        edx: dx,
        edy: dy,
        x0: sx,
        y0: sy,
        x1: ex,
        y1: ey,
        nx: sign(shift) * -dy,
        ny: sign(shift) * dx,
        lean: 0.0,
        room: if dx.abs() > dy.abs() {
            m::NARROW
        } else {
            m::WIDE
        },
    }
}

/// Where on `side` of `box` a line towards `to` would leave: a quarter of the way from the
/// middle.
fn port_toward(lanes: &Lanes, boxes: &[Outline], bi: usize, side: Side, to: &Outline) -> Port {
    let o = &boxes[bi];
    let sideways = side == Side::Left || side == Side::Right;
    let want = if sideways {
        cy(o) + (sign(cy(to) - cy(o)) * o.height) / 4.0
    } else {
        cx(o) + (sign(cx(to) - cx(o)) * o.width) / 4.0
    };
    let at = ports_on(lanes, boxes, bi, side, want)[0];
    let (x, y, dx, dy) = match side {
        Side::Left => (o.x, at, -1.0, 0.0),
        Side::Right => (o.x + o.width, at, 1.0, 0.0),
        Side::Top => (at, o.y, 0.0, -1.0),
        Side::Bottom => (at, o.y + o.height, 0.0, 1.0),
    };
    Port { x, y, dx, dy, at }
}

/// Each stretch of a path but its first and last moved off the lanes other routes took, a lane
/// step at a time either way while the path stays clear of the shapes.
fn settle(
    path: Vec<f64>,
    boxes: &[Outline],
    others: &[usize],
    ai: usize,
    bi: usize,
    lanes: &mut Lanes,
) -> Vec<f64> {
    let mut points = path;
    let mut i = 2;
    while i + 4 < points.len() {
        let upright = points[i] == points[i + 2];
        let c = if upright { 0 } else { 1 };
        let at = points[i + c];
        let (s0, s1) = (points[i + 1 - c], points[i + 3 - c]);
        if !lanes.free(upright, at, s0, s1) {
            for k in 1..=2 * m::LANE_TRIES {
                let sg = if k & 1 == 1 { 1.0 } else { -1.0 };
                let moved = at + sg * (k as f64 / 2.0).ceil() * m::LANE_STEP;
                let mut tried = points.clone();
                tried[i + c] = moved;
                tried[i + 2 + c] = moved;
                if clear_of(&tried, boxes, others, ai, bi, &mut lanes.work)
                    && lanes.free(upright, moved, s0, s1)
                {
                    points = tried;
                    break;
                }
            }
        }
        i += 2;
    }
    points
}

/// The end of the stretch from (px, py) into `box` along `port`'s line, on the box's outline.
fn on_outline(o: &Outline, port: &Port, px: f64, py: f64) -> (f64, f64) {
    let qx = if port.dx != 0.0 { cx(o) } else { px };
    let qy = if port.dx != 0.0 { py } else { cy(o) };
    let t = min1(hit(o, (px, py), (qx, qy)));
    (px + (qx - px) * t, py + (qy - py) * t)
}

/// A path from a to b through the channels between the shapes, for a diagonal line that no
/// elbow clears. None when no path is clear, or once the budget is spent.
fn channel(
    ai: usize,
    bi: usize,
    boxes: &[Outline],
    others: &[usize],
    lanes: &mut Lanes,
) -> Option<Route> {
    const SIDES: [Side; 4] = [Side::Left, Side::Right, Side::Top, Side::Bottom];
    let a = &boxes[ai];
    let b = &boxes[bi];
    let starts: Vec<Port> = SIDES
        .iter()
        .map(|&side| port_toward(lanes, boxes, ai, side, b))
        .collect();
    let ends: Vec<Port> = SIDES
        .iter()
        .map(|&side| port_toward(lanes, boxes, bi, side, a))
        .collect();
    let mut blocks: Vec<&Outline> = others.iter().map(|&o| &boxes[o]).collect();
    for e in [ai, bi] {
        if !others.contains(&e) {
            blocks.push(&boxes[e]);
        }
    }
    let found = {
        let Lanes {
            work,
            upright,
            level,
            ..
        } = lanes;
        let taken = Taken { upright, level };
        channel_path(&starts, &ends, &blocks, &taken, work)?
    };
    let mut points = settle(found.points, boxes, others, ai, bi, lanes);
    let n = points.len();
    // Two ports on one grid node give a path of one corner, which has no inner segment to
    // put the ends on; route it another way rather than read past the path.
    if n < 4 {
        return None;
    }
    let start = starts[found.start];
    let end = ends[found.end];
    (points[0], points[1]) = on_outline(a, &start, points[2], points[3]);
    (points[n - 2], points[n - 1]) = on_outline(b, &end, points[n - 4], points[n - 3]);
    if !clear_of(&points, boxes, others, ai, bi, &mut lanes.work) {
        return None;
    }
    lanes.take(&points);
    lanes.claim(ai, SIDES[found.start], start.at);
    lanes.claim(bi, SIDES[found.end], end.at);
    // The label's stretch: the longest between two bends, or the longest of all on a path of two.
    let mut along = if n > 6 { 2 } else { 0 };
    let length =
        |i: usize| (points[i + 2] - points[i]).abs() + (points[i + 3] - points[i + 1]).abs();
    let reach = if n > 6 { 6 } else { 4 };
    let mut i = along;
    while i + reach <= n {
        if length(i) > length(along) {
            along = i;
        }
        i += 2;
    }
    let room = if points[along] == points[along + 2] {
        m::NARROW
    } else {
        m::WIDE
    };
    Some(bent(points, along, 0.0, 0.0, room))
}

/// The side of a box a detour leaves from.
fn detour_side(upright: bool, forward: bool) -> Side {
    match (upright, forward) {
        (true, true) => Side::Right,
        (true, false) => Side::Left,
        (false, true) => Side::Bottom,
        (false, false) => Side::Top,
    }
}

struct Way {
    points: Vec<f64>,
    side: Side,
    p0: f64,
    p1: f64,
    step: usize,
}

/// An upright or level line past shapes: a lane round them on one side.
fn detour(
    ai: usize,
    bi: usize,
    boxes: &[Outline],
    others: &[usize],
    lanes: &mut Lanes,
    upright: bool,
    line: [f64; 4],
) -> Route {
    let [sx, sy, ex, ey] = line;
    let a = &boxes[ai];
    let b = &boxes[bi];
    let in_the_way = |o: usize| {
        o != ai && o != bi && hit_rect(&sides_of(&boxes[o]), (sx, sy), (ex - sx, ey - sy)) <= 1.0
    };
    let lane_on = |forward: bool, work: &mut Work| -> f64 {
        let mut lane = if forward {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
        let mut widen = |o: &Outline| {
            let edge = if upright { o.x } else { o.y };
            lane = if forward {
                js_max(lane, edge + if upright { o.width } else { o.height })
            } else {
                js_min(lane, edge)
            };
        };
        widen(a);
        widen(b);
        work.charge(others.len() as f64);
        for &o in others {
            if in_the_way(o) {
                widen(&boxes[o]);
            }
        }
        lane
    };
    let lo = if upright {
        js_min(a.y, b.y)
    } else {
        js_min(a.x, b.x)
    };
    let hi = if upright {
        js_max(a.y + a.height, b.y + b.height)
    } else {
        js_max(a.x + a.width, b.x + b.width)
    };
    let outside = |forward: bool, lane: f64, work: &mut Work| -> bool {
        work.charge(others.len() as f64);
        for &oi in others {
            if oi == ai || oi == bi {
                continue;
            }
            let o = &boxes[oi];
            let near = if upright {
                o.y < hi && o.y + o.height > lo
            } else {
                o.x < hi && o.x + o.width > lo
            };
            let start = if upright { o.x } else { o.y };
            let end = start + if upright { o.width } else { o.height };
            if near && (if forward { end > lane } else { start < lane }) {
                return false;
            }
        }
        true
    };
    let ax = cx(a);
    let ay = cy(a);
    let bx = cx(b);
    let by = cy(b);
    let towards = if upright {
        sign(by - ay)
    } else {
        sign(bx - ax)
    };
    let along = |forward: bool, lanes: &mut Lanes| -> Way {
        let lane = lane_on(forward, &mut lanes.work);
        let sg = if forward { 1.0 } else { -1.0 };
        let side = detour_side(upright, forward);
        let p0 = if upright {
            ports_on(lanes, boxes, ai, side, ay + (towards * a.height) / 4.0)[0]
        } else {
            ports_on(lanes, boxes, ai, side, ax + (towards * a.width) / 4.0)[0]
        };
        let p1 = if upright {
            ports_on(lanes, boxes, bi, side, by - (towards * b.height) / 4.0)[0]
        } else {
            ports_on(lanes, boxes, bi, side, bx - (towards * b.width) / 4.0)[0]
        };
        let points_at = |at: f64| -> Vec<f64> {
            if upright {
                let x0 = at + (ax - at) * min1(hit(a, (at, p0), (ax, p0)));
                let x1 = at + (bx - at) * min1(hit(b, (at, p1), (bx, p1)));
                return vec![x0, p0, at, p0, at, p1, x1, p1];
            }
            let y0 = at + (ay - at) * min1(hit(a, (p0, at), (p0, ay)));
            let y1 = at + (by - at) * min1(hit(b, (p1, at), (p1, by)));
            vec![p0, y0, p0, at, p1, at, p1, y1]
        };
        let mut points = points_at(lane + sg * m::LANE);
        for k in 0..=m::LANE_TRIES {
            let at = lane + sg * (m::LANE + k as f64 * m::LANE_STEP);
            let tried = points_at(at);
            if !clear_of(&tried, boxes, others, ai, bi, &mut lanes.work) {
                continue;
            }
            points = tried;
            if lanes.free(upright, at, p0, p1) {
                return Way {
                    points,
                    side,
                    p0,
                    p1,
                    step: k,
                };
            }
        }
        Way {
            points,
            side,
            p0,
            p1,
            step: m::LANE_TRIES + 1,
        }
    };
    let natural = if upright { ey > sy } else { ex < sx };
    let l = lane_on(natural, &mut lanes.work);
    let out = outside(natural, l, &mut lanes.work);
    let l = lane_on(!natural, &mut lanes.work);
    let back = outside(!natural, l, &mut lanes.work);
    let first = along(natural, lanes);
    let other = if out == back {
        Some(along(!natural, lanes))
    } else {
        None
    };
    let mut forward = natural;
    if back && !out {
        forward = !natural;
    } else if let Some(other) = &other {
        let c_other =
            lanes.crossings(&other.points) as f64 * m::DETOUR_CROSSING_COST + other.step as f64;
        let c_first =
            lanes.crossings(&first.points) as f64 * m::DETOUR_CROSSING_COST + first.step as f64;
        if c_other < c_first {
            forward = !natural;
        }
    }
    let way = if forward == natural {
        first
    } else {
        match other {
            Some(o) => o,
            None => along(!natural, lanes),
        }
    };
    let sg = if forward { 1.0 } else { -1.0 };
    lanes.take(&way.points);
    lanes.claim(ai, way.side, way.p0);
    lanes.claim(bi, way.side, way.p1);
    if upright {
        bent(way.points, 2, sg, m::LEAN, m::NARROW)
    } else {
        bent(way.points, 2, 0.0, 0.0, m::WIDE)
    }
}
