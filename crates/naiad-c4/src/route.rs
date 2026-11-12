// Ported from @mermaid-js/diagram-c4 13.0.0-alpha.1, `src/layout/route.ts`.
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

use crate::shapes::{Outline, hit, hit_rect, js_max, js_min, m, sides_of, sign};

/// Whether a polyline (x, y pairs) crosses the rectangle.
pub fn crosses(points: &[f64], b: &Outline) -> bool {
    let s = sides_of(b);
    let mut i = 2;
    while i < points.len() {
        let px = points[i - 2];
        let py = points[i - 1];
        if hit_rect(&s, (px, py), (points[i] - px, points[i + 1] - py)) <= 1.0 {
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

/// The straight line from a to b: x, y of its start, then of its end.
fn connect(a: &Outline, b: &Outline, shift: f64) -> [f64; 4] {
    let ax = cx(a);
    let ay = cy(a);
    let bx = cx(b);
    let by = cy(b);
    let down = contains(a, b);
    if down || contains(b, a) {
        let (outer, inner) = if down { (a, b) } else { (b, a) };
        let ix = cx(inner);
        let iy = cy(inner);
        let left = inner.x - outer.x;
        let right = outer.x + outer.width - inner.x - inner.width;
        let top = inner.y - outer.y;
        let bottom = outer.y + outer.height - inner.y - inner.height;
        let least = js_min(js_min(left, right), js_min(top, bottom));
        let mut ox = ix;
        let mut oy = if least == bottom {
            outer.y + outer.height
        } else {
            outer.y
        };
        if least == left || least == right {
            ox = if least == left {
                outer.x
            } else {
                outer.x + outer.width
            };
            oy = iy;
        }
        let t = min1(hit(inner, (ox, oy), (ix, iy)));
        let mx = ox + (ix - ox) * t;
        let my = oy + (iy - oy) * t;
        return if down {
            [ox, oy, mx, my]
        } else {
            [mx, my, ox, oy]
        };
    }
    let mut px = ax;
    let mut py = ay;
    let mut qx = bx;
    let mut qy = by;
    let x0 = js_max(a.x, b.x);
    let x1 = js_min(a.x + a.width, b.x + b.width);
    let y0 = js_max(a.y, b.y);
    let y1 = js_min(a.y + a.height, b.y + b.height);
    if x0 < x1 {
        px = (x0 + x1) / 2.0;
        qx = px;
    } else if y0 < y1 {
        py = (y0 + y1) / 2.0;
        qy = py;
    }
    let len = {
        let l = hypot(qx - px, qy - py);
        if l == 0.0 || l.is_nan() { 1.0 } else { l }
    };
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
        px = ax;
        py = ay;
        qx = bx;
        qy = by;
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
    upright: Vec<f64>,
    level: Vec<f64>,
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
    let o = &boxes[b];
    if side == Side::Left || side == Side::Right {
        lanes.ports(
            b,
            side,
            want,
            o.y + m::PORT_INSET,
            o.y + o.height - m::PORT_INSET,
        )
    } else {
        lanes.ports(
            b,
            side,
            want,
            o.x + m::PORT_INSET,
            o.x + o.width - m::PORT_INSET,
        )
    }
}

struct Best {
    points: Vec<f64>,
    cost: f64,
    upright: bool,
    sides: [Side; 2],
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
    let ax = cx(a);
    let ay = cy(a);
    let bx = cx(b);
    let by = cy(b);
    let mut best: Option<Best> = None;
    let mut version = 0usize;
    let consider = |points: Vec<f64>,
                    upright: bool,
                    sides: [Side; 2],
                    lanes: &mut Lanes,
                    best: &mut Option<Best>,
                    version: &mut usize| {
        if lanes.work.done() {
            return;
        }
        if !clear_of(&points, boxes, others, ai, bi, &mut lanes.work) {
            return;
        }
        let mut i = 2;
        while i < points.len() {
            let up = points[i] == points[i - 2];
            let ok = if up {
                lanes.free(up, points[i], points[i - 1], points[i + 1])
            } else {
                lanes.free(up, points[i + 1], points[i - 2], points[i])
            };
            if !ok {
                return;
            }
            i += 2;
        }
        let mut cost = lanes.crossings(&points) as f64 * m::ELBOW_CROSSING_COST;
        let mut i = 2;
        while i < points.len() {
            cost += (points[i] - points[i - 2]).abs() + (points[i + 1] - points[i - 1]).abs();
            i += 2;
        }
        if best.as_ref().is_none_or(|b| cost < b.cost) {
            *best = Some(Best {
                points,
                cost,
                upright,
                sides,
            });
            *version += 1;
        }
    };
    if a.x + a.width <= b.x || b.x + b.width <= a.x {
        let right = bx > ax;
        let down = sign(by - ay);
        let sides = if right {
            [Side::Right, Side::Left]
        } else {
            [Side::Left, Side::Right]
        };
        let ports0 = ports_on(lanes, boxes, ai, sides[0], ay + (down * a.height) / 4.0);
        let ports1 = ports_on(lanes, boxes, bi, sides[1], by - (down * b.height) / 4.0);
        let lanes_across = across(
            if right { a.x + a.width } else { b.x + b.width },
            if right { b.x } else { a.x },
        );
        'search: for &y0 in &ports0 {
            for &y1 in &ports1 {
                let before = version;
                for &lane in &lanes_across {
                    let x0 = lane + (ax - lane) * min1(hit(a, (lane, y0), (ax, y0)));
                    let x1 = lane + (bx - lane) * min1(hit(b, (lane, y1), (bx, y1)));
                    consider(
                        vec![x0, y0, lane, y0, lane, y1, x1, y1],
                        true,
                        sides,
                        lanes,
                        &mut best,
                        &mut version,
                    );
                    if version != before {
                        break 'search;
                    }
                }
            }
        }
    }
    if a.y + a.height <= b.y || b.y + b.height <= a.y {
        let below = by > ay;
        let sideways = sign(bx - ax);
        let sides = if below {
            [Side::Bottom, Side::Top]
        } else {
            [Side::Top, Side::Bottom]
        };
        let ports0 = ports_on(lanes, boxes, ai, sides[0], ax + (sideways * a.width) / 4.0);
        let ports1 = ports_on(lanes, boxes, bi, sides[1], bx - (sideways * b.width) / 4.0);
        let lanes_across = across(
            if below {
                a.y + a.height
            } else {
                b.y + b.height
            },
            if below { b.y } else { a.y },
        );
        'search2: for &x0 in &ports0 {
            for &x1 in &ports1 {
                let before = version;
                for &lane in &lanes_across {
                    let y0 = lane + (ay - lane) * min1(hit(a, (x0, lane), (x0, ay)));
                    let y1 = lane + (by - lane) * min1(hit(b, (x1, lane), (x1, by)));
                    consider(
                        vec![x0, y0, x0, lane, x1, lane, x1, y1],
                        false,
                        sides,
                        lanes,
                        &mut best,
                        &mut version,
                    );
                    if version != before {
                        break 'search2;
                    }
                }
            }
        }
    }
    let best = best?;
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

/// A self-loop on the right side of `a`, its ends on the outline.
fn self_loop(a: &Outline) -> Route {
    let spread = js_max(
        0.0,
        js_min(a.height / 2.0 - m::LOOP_SPREAD_INSET, m::LOOP_SPREAD),
    );
    let x = a.x + a.width;
    let y = cy(a);
    let far = x + m::LOOP;
    let end_at = |yy: f64| far + (cx(a) - far) * min1(hit(a, (far, yy), (cx(a), yy)));
    let sx = end_at(y - spread);
    let ex = end_at(y + spread);
    let len = {
        let l = hypot(m::LOOP, spread);
        if l == 0.0 || l.is_nan() { 1.0 } else { l }
    };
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

/// Routes a relation from box `a` to box `b`. `shift` moves the line sideways when another runs
/// the opposite way. `others` are the shapes to steer clear of; none skips that check.
pub fn route(
    ai: usize,
    bi: usize,
    boxes: &[Outline],
    shift: f64,
    others: Option<&[usize]>,
    lanes: &mut Lanes,
) -> Route {
    let a = &boxes[ai];
    let b = &boxes[bi];
    if ai == bi {
        return self_loop(a);
    }
    let [sx, sy, ex, ey] = connect(a, b, shift);
    let upright = sx == ex;
    let level = sy == ey;
    let in_the_way = |o: usize| {
        o != ai && o != bi && hit_rect(&sides_of(&boxes[o]), (sx, sy), (ex - sx, ey - sy)) <= 1.0
    };
    if let Some(others) = others {
        lanes.work.charge(others.len() as f64);
    }
    let blocked = others.is_some_and(|others| {
        !contains(a, b) && !contains(b, a) && others.iter().any(|&o| in_the_way(o))
    });
    if let Some(others) = others {
        if blocked
            && !upright
            && !level
            && let Some(around) = elbow(ai, bi, boxes, others, lanes)
        {
            return around;
        }
        if blocked && (upright || level) {
            return detour(ai, bi, boxes, others, lanes, upright, [sx, sy, ex, ey]);
        }
    }
    let len = {
        let l = hypot(ex - sx, ey - sy);
        if l == 0.0 || l.is_nan() { 1.0 } else { l }
    };
    let dx = (ex - sx) / len;
    let dy = (ey - sy) / len;
    if upright || level {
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
        nx: if shift != 0.0 { -dy } else { 0.0 },
        ny: if shift != 0.0 { dx } else { 0.0 },
        lean: 0.0,
        room: if dx.abs() > dy.abs() {
            m::NARROW
        } else {
            m::WIDE
        },
    }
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
