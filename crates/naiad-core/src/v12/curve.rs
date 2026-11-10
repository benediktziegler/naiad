// Ported from d3-shape 3.2.1 (`src/curve/basis.js`, `bump.js`, `cardinal.js`, `catmullRom.js`,
// `linear.js`, `monotone.js`, `natural.js`, `step.js`), the curves Mermaid 12's `insertEdge`
// (`src/rendering-util/rendering-elements/edges.js`) draws edges with, and that file's
// `generateRoundedPath`, `applyMarkerOffsetsToPoints`, `extractCornerPoints` and `fixCorners`, and
// `src/utils/lineWithOffset.ts` (`getLineFunctionsWithOffset`).
// d3: Copyright 2010-2026 Mike Bostock. ISC License (see THIRD_PARTY_NOTICES).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Edge curves: d3's `line` through a few points with one of d3's curves, as path commands.

/// A path command.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Seg {
    /// `M x,y`.
    M(f64, f64),
    /// `L x,y`.
    L(f64, f64),
    /// `C x1,y1,x2,y2,x,y`.
    C([f64; 6]),
    /// `Q x1,y1 x,y` (only rounded edges).
    Q([f64; 4]),
    /// `Z`.
    Z,
}

/// The curves `insertEdge` knows, by `flowchart.curve`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Curve {
    /// `basis`, and any name v12 does not know (its default).
    Basis,
    /// `linear`.
    Linear,
    /// `cardinal` (tension 0).
    Cardinal,
    /// `bumpX`.
    BumpX,
    /// `bumpY`.
    BumpY,
    /// `catmullRom` (alpha 0.5).
    CatmullRom,
    /// `monotoneX`.
    MonotoneX,
    /// `monotoneY`.
    MonotoneY,
    /// `natural`.
    Natural,
    /// `step`.
    Step,
    /// `stepAfter`.
    StepAfter,
    /// `stepBefore`.
    StepBefore,
    /// `rounded`: straight lines with corners rounded by 5, without `fixCorners`.
    Rounded,
}

impl Curve {
    /// The curve `insertEdge` picks for a `flowchart.curve` value.
    pub fn from_name(name: Option<&str>) -> Self {
        match name {
            Some("linear") => Self::Linear,
            Some("cardinal") => Self::Cardinal,
            Some("bumpX") => Self::BumpX,
            Some("bumpY") => Self::BumpY,
            Some("catmullRom") => Self::CatmullRom,
            Some("monotoneX") => Self::MonotoneX,
            Some("monotoneY") => Self::MonotoneY,
            Some("natural") => Self::Natural,
            Some("step") => Self::Step,
            Some("stepAfter") => Self::StepAfter,
            Some("stepBefore") => Self::StepBefore,
            Some("rounded") => Self::Rounded,
            _ => Self::Basis,
        }
    }
}

/// d3-path's context: collects the commands.
#[derive(Default)]
struct Ctx {
    out: Vec<Seg>,
    /// Swap x and y (monotoneY's `ReflectContext`).
    reflect: bool,
}

impl Ctx {
    fn move_to(&mut self, x: f64, y: f64) {
        let (x, y) = if self.reflect { (y, x) } else { (x, y) };
        self.out.push(Seg::M(x, y));
    }
    fn line_to(&mut self, x: f64, y: f64) {
        let (x, y) = if self.reflect { (y, x) } else { (x, y) };
        self.out.push(Seg::L(x, y));
    }
    fn curve_to(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, x: f64, y: f64) {
        self.out.push(Seg::C(if self.reflect {
            [y1, x1, y2, x2, y, x]
        } else {
            [x1, y1, x2, y2, x, y]
        }));
    }
    /// The first point: `moveTo` (a line generator's `_line` is never 1).
    fn start(&mut self, x: f64, y: f64) {
        self.move_to(x, y);
    }
}

/// d3's `line` through `points` with `curve` (not [`Curve::Rounded`], see [`rounded`]).
/// A single point ends with `Z`, as every d3 curve does.
pub fn segments(points: &[(f64, f64)], curve: Curve) -> Vec<Seg> {
    let mut c = Ctx::default();
    if points.is_empty() {
        return c.out;
    }
    match curve {
        Curve::Linear | Curve::Rounded => linear(&mut c, points),
        Curve::Basis => basis(&mut c, points),
        Curve::Cardinal => cardinal(&mut c, points),
        Curve::CatmullRom => catmull_rom(&mut c, points, 0.5),
        Curve::BumpX => bump(&mut c, points, true),
        Curve::BumpY => bump(&mut c, points, false),
        Curve::MonotoneX => monotone(&mut c, points),
        Curve::MonotoneY => {
            c.reflect = true;
            let swapped: Vec<(f64, f64)> = points.iter().map(|&(x, y)| (y, x)).collect();
            monotone(&mut c, &swapped);
            c.reflect = false;
        }
        Curve::Natural => natural(&mut c, points),
        Curve::Step => step(&mut c, points, 0.5),
        Curve::StepBefore => step(&mut c, points, 0.0),
        Curve::StepAfter => step(&mut c, points, 1.0),
    }
    c.out
}

/// Every curve closes a path of one point (`_point === 1` at `lineEnd`).
fn close_single(c: &mut Ctx, n: usize) {
    if n == 1 {
        c.out.push(Seg::Z);
    }
}

fn linear(c: &mut Ctx, points: &[(f64, f64)]) {
    for (i, &(x, y)) in points.iter().enumerate() {
        if i == 0 {
            c.start(x, y);
        } else {
            c.line_to(x, y);
        }
    }
    close_single(c, points.len());
}

fn basis(c: &mut Ctx, points: &[(f64, f64)]) {
    let curve = |c: &mut Ctx, x0: f64, y0: f64, x1: f64, y1: f64, x: f64, y: f64| {
        c.curve_to(
            (2.0 * x0 + x1) / 3.0,
            (2.0 * y0 + y1) / 3.0,
            (x0 + 2.0 * x1) / 3.0,
            (y0 + 2.0 * y1) / 3.0,
            (x0 + 4.0 * x1 + x) / 6.0,
            (y0 + 4.0 * y1 + y) / 6.0,
        );
    };
    let (mut x0, mut y0, mut x1, mut y1) = (f64::NAN, f64::NAN, f64::NAN, f64::NAN);
    for (i, &(x, y)) in points.iter().enumerate() {
        match i {
            0 => c.start(x, y),
            1 => {}
            2 => {
                c.line_to((5.0 * x0 + x1) / 6.0, (5.0 * y0 + y1) / 6.0);
                curve(c, x0, y0, x1, y1, x, y);
            }
            _ => curve(c, x0, y0, x1, y1, x, y),
        }
        (x0, y0, x1, y1) = (x1, y1, x, y);
    }
    if points.len() >= 3 {
        curve(c, x0, y0, x1, y1, x1, y1);
    }
    if points.len() >= 2 {
        c.line_to(x1, y1);
    }
    close_single(c, points.len());
}

fn cardinal(c: &mut Ctx, points: &[(f64, f64)]) {
    // Tension 0.
    let k = 1.0 / 6.0;
    let mut p = [f64::NAN; 6]; // x0, x1, x2, y0, y1, y2
    let emit = |c: &mut Ctx, p: &[f64; 6], x: f64, y: f64| {
        c.curve_to(
            p[1] + k * (p[2] - p[0]),
            p[4] + k * (p[5] - p[3]),
            p[2] + k * (p[1] - x),
            p[5] + k * (p[4] - y),
            p[2],
            p[5],
        );
    };
    for (i, &(x, y)) in points.iter().enumerate() {
        match i {
            0 => c.start(x, y),
            1 => {
                p[1] = x;
                p[4] = y;
            }
            _ => emit(c, &p, x, y),
        }
        p = [p[1], p[2], x, p[4], p[5], y];
    }
    match points.len() {
        2 => c.line_to(p[2], p[5]),
        n if n >= 3 => emit(c, &p, p[1], p[4]),
        _ => {}
    }
    close_single(c, points.len());
}

fn catmull_rom(c: &mut Ctx, points: &[(f64, f64)], alpha: f64) {
    const EPSILON: f64 = 1e-12;
    struct S {
        x: [f64; 3],
        y: [f64; 3],
        l01_a: f64,
        l12_a: f64,
        l23_a: f64,
        l01_2a: f64,
        l12_2a: f64,
        l23_2a: f64,
        point: u8,
    }
    fn emit(c: &mut Ctx, s: &S, x: f64, y: f64) {
        let (mut x1, mut y1, mut x2, mut y2) = (s.x[1], s.y[1], s.x[2], s.y[2]);
        if s.l01_a > EPSILON {
            let a = 2.0 * s.l01_2a + 3.0 * s.l01_a * s.l12_a + s.l12_2a;
            let n = 3.0 * s.l01_a * (s.l01_a + s.l12_a);
            x1 = (x1 * a - s.x[0] * s.l12_2a + s.x[2] * s.l01_2a) / n;
            y1 = (y1 * a - s.y[0] * s.l12_2a + s.y[2] * s.l01_2a) / n;
        }
        if s.l23_a > EPSILON {
            let b = 2.0 * s.l23_2a + 3.0 * s.l23_a * s.l12_a + s.l12_2a;
            let m = 3.0 * s.l23_a * (s.l23_a + s.l12_a);
            x2 = (x2 * b + s.x[1] * s.l23_2a - x * s.l12_2a) / m;
            y2 = (y2 * b + s.y[1] * s.l23_2a - y * s.l12_2a) / m;
        }
        c.curve_to(x1, y1, x2, y2, s.x[2], s.y[2]);
    }
    fn point(c: &mut Ctx, s: &mut S, x: f64, y: f64, alpha: f64) {
        if s.point > 0 {
            let x23 = s.x[2] - x;
            let y23 = s.y[2] - y;
            s.l23_2a = (x23 * x23 + y23 * y23).powf(alpha);
            s.l23_a = s.l23_2a.sqrt();
        }
        match s.point {
            0 => {
                s.point = 1;
                c.start(x, y);
            }
            1 => s.point = 2,
            _ => {
                s.point = 3;
                emit(c, s, x, y);
            }
        }
        s.l01_a = s.l12_a;
        s.l12_a = s.l23_a;
        s.l01_2a = s.l12_2a;
        s.l12_2a = s.l23_2a;
        s.x = [s.x[1], s.x[2], x];
        s.y = [s.y[1], s.y[2], y];
    }
    let mut s = S {
        x: [f64::NAN; 3],
        y: [f64::NAN; 3],
        l01_a: 0.0,
        l12_a: 0.0,
        l23_a: 0.0,
        l01_2a: 0.0,
        l12_2a: 0.0,
        l23_2a: 0.0,
        point: 0,
    };
    for &(x, y) in points {
        point(c, &mut s, x, y, alpha);
    }
    match s.point {
        2 => c.line_to(s.x[2], s.y[2]),
        3 => {
            let (x, y) = (s.x[2], s.y[2]);
            point(c, &mut s, x, y, alpha);
        }
        _ => {}
    }
    close_single(c, points.len());
}

fn bump(c: &mut Ctx, points: &[(f64, f64)], horizontal: bool) {
    let (mut x0, mut y0) = (f64::NAN, f64::NAN);
    for (i, &(x, y)) in points.iter().enumerate() {
        if i == 0 {
            c.start(x, y);
        } else if horizontal {
            x0 = (x0 + x) / 2.0;
            c.curve_to(x0, y0, x0, y, x, y);
        } else {
            y0 = (y0 + y) / 2.0;
            c.curve_to(x0, y0, x, y0, x, y);
        }
        (x0, y0) = (x, y);
    }
    close_single(c, points.len());
}

fn monotone(c: &mut Ctx, points: &[(f64, f64)]) {
    fn sign(x: f64) -> f64 {
        if x < 0.0 { -1.0 } else { 1.0 }
    }
    // `h0 || h1 < 0 && -0`: `h0` unless it is 0 or NaN.
    fn or_zero(h: f64, other: f64) -> f64 {
        if h != 0.0 && !h.is_nan() {
            h
        } else if other < 0.0 {
            -0.0
        } else {
            0.0
        }
    }
    struct S {
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        t0: f64,
        point: u8,
    }
    let slope3 = |s: &S, x2: f64, y2: f64| {
        let h0 = s.x1 - s.x0;
        let h1 = x2 - s.x1;
        let s0 = (s.y1 - s.y0) / or_zero(h0, h1);
        let s1 = (y2 - s.y1) / or_zero(h1, h0);
        let p = (s0 * h1 + s1 * h0) / (h0 + h1);
        let v = (sign(s0) + sign(s1)) * s0.abs().min(s1.abs()).min(0.5 * p.abs());
        // `Math.min` with a NaN is NaN, and `|| 0` makes NaN and -0 into 0.
        let v = if s0.is_nan() || s1.is_nan() || p.is_nan() {
            f64::NAN
        } else {
            v
        };
        if v == 0.0 || v.is_nan() { 0.0 } else { v }
    };
    let slope2 = |s: &S, t: f64| {
        let h = s.x1 - s.x0;
        if h != 0.0 && !h.is_nan() {
            (3.0 * (s.y1 - s.y0) / h - t) / 2.0
        } else {
            t
        }
    };
    let emit = |c: &mut Ctx, s: &S, t0: f64, t1: f64| {
        let dx = (s.x1 - s.x0) / 3.0;
        c.curve_to(
            s.x0 + dx,
            s.y0 + dx * t0,
            s.x1 - dx,
            s.y1 - dx * t1,
            s.x1,
            s.y1,
        );
    };
    let mut s = S {
        x0: f64::NAN,
        y0: f64::NAN,
        x1: f64::NAN,
        y1: f64::NAN,
        t0: f64::NAN,
        point: 0,
    };
    for &(x, y) in points {
        let mut t1 = f64::NAN;
        // Coincident points are ignored.
        if x == s.x1 && y == s.y1 {
            continue;
        }
        match s.point {
            0 => {
                s.point = 1;
                c.start(x, y);
            }
            1 => s.point = 2,
            2 => {
                s.point = 3;
                t1 = slope3(&s, x, y);
                emit(c, &s, slope2(&s, t1), t1);
            }
            _ => {
                t1 = slope3(&s, x, y);
                emit(c, &s, s.t0, t1);
            }
        }
        (s.x0, s.x1, s.y0, s.y1, s.t0) = (s.x1, x, s.y1, y, t1);
    }
    match s.point {
        2 => c.line_to(s.x1, s.y1),
        3 => {
            let t1 = slope2(&s, s.t0);
            emit(c, &s, s.t0, t1);
        }
        _ => {}
    }
    if s.point == 1 {
        c.out.push(Seg::Z);
    }
}

fn natural(c: &mut Ctx, points: &[(f64, f64)]) {
    let n = points.len();
    let x: Vec<f64> = points.iter().map(|p| p.0).collect();
    let y: Vec<f64> = points.iter().map(|p| p.1).collect();
    c.start(x[0], y[0]);
    if n == 2 {
        c.line_to(x[1], y[1]);
    } else if n > 2 {
        let (pa, pb) = control_points(&x);
        let (qa, qb) = control_points(&y);
        for i in 0..n - 1 {
            c.curve_to(pa[i], qa[i], pb[i], qb[i], x[i + 1], y[i + 1]);
        }
    }
    close_single(c, n);
}

/// natural's `controlPoints` (at least 3 values).
fn control_points(x: &[f64]) -> (Vec<f64>, Vec<f64>) {
    let n = x.len() - 1;
    let mut a = vec![0.0; n];
    let mut b = vec![0.0; n];
    let mut r = vec![0.0; n];
    (a[0], b[0], r[0]) = (0.0, 2.0, x[0] + 2.0 * x[1]);
    for i in 1..n - 1 {
        (a[i], b[i], r[i]) = (1.0, 4.0, 4.0 * x[i] + 2.0 * x[i + 1]);
    }
    (a[n - 1], b[n - 1], r[n - 1]) = (2.0, 7.0, 8.0 * x[n - 1] + x[n]);
    for i in 1..n {
        let m = a[i] / b[i - 1];
        b[i] -= m;
        r[i] -= m * r[i - 1];
    }
    a[n - 1] = r[n - 1] / b[n - 1];
    for i in (0..n - 1).rev() {
        a[i] = (r[i] - a[i + 1]) / b[i];
    }
    b[n - 1] = (x[n] + a[n - 1]) / 2.0;
    for i in 0..n - 1 {
        b[i] = 2.0 * x[i + 1] - a[i + 1];
    }
    (a, b)
}

fn step(c: &mut Ctx, points: &[(f64, f64)], t: f64) {
    let (mut x0, mut y0) = (f64::NAN, f64::NAN);
    for (i, &(x, y)) in points.iter().enumerate() {
        if i == 0 {
            c.start(x, y);
        } else if t <= 0.0 {
            c.line_to(x0, y);
            c.line_to(x, y);
        } else {
            let x1 = x0 * (1.0 - t) + x * t;
            c.line_to(x1, y0);
            c.line_to(x1, y);
        }
        (x0, y0) = (x, y);
    }
    if 0.0 < t && t < 1.0 && points.len() >= 2 {
        c.line_to(x0, y0);
    }
    close_single(c, points.len());
}

/// `applyMarkerOffsetsToPoints`: the ends pulled back along the first and last segments by
/// the markers' offsets.
pub fn marker_offsets(
    points: &[(f64, f64)],
    start: Option<f64>,
    end: Option<f64>,
) -> Vec<(f64, f64)> {
    let mut out = points.to_vec();
    let n = points.len();
    if n >= 2
        && let Some(o) = start.filter(|&o| o != 0.0 && !o.is_nan())
    {
        let a = (points[1].1 - points[0].1).atan2(points[1].0 - points[0].0);
        out[0] = (points[0].0 + o * a.cos(), points[0].1 + o * a.sin());
    }
    if n >= 2
        && let Some(o) = end.filter(|&o| o != 0.0 && !o.is_nan())
    {
        let a = (points[n - 1].1 - points[n - 2].1).atan2(points[n - 1].0 - points[n - 2].0);
        out[n - 1] = (points[n - 1].0 - o * a.cos(), points[n - 1].1 - o * a.sin());
    }
    out
}

/// `generateRoundedPath`: lines with each corner cut by up to `radius` and joined by a
/// quadratic curve. Fewer than 2 points draw nothing.
pub fn rounded(points: &[(f64, f64)], radius: f64) -> Vec<Seg> {
    const EPSILON: f64 = 1e-5;
    let mut out = Vec::new();
    let n = points.len();
    if n < 2 {
        return out;
    }
    for i in 0..n {
        let (x, y) = points[i];
        if i == 0 {
            out.push(Seg::M(x, y));
            continue;
        }
        if i == n - 1 {
            out.push(Seg::L(x, y));
            continue;
        }
        let (px, py) = points[i - 1];
        let (nx, ny) = points[i + 1];
        let (dx1, dy1, dx2, dy2) = (x - px, y - py, nx - x, ny - y);
        let len1 = dx1.hypot(dy1);
        let len2 = dx2.hypot(dy2);
        if len1 < EPSILON || len2 < EPSILON {
            out.push(Seg::L(x, y));
            continue;
        }
        let (nx1, ny1, nx2, ny2) = (dx1 / len1, dy1 / len1, dx2 / len2, dy2 / len2);
        let dot = nx1 * nx2 + ny1 * ny2;
        let angle = dot.clamp(-1.0, 1.0).acos();
        if angle < EPSILON || (std::f64::consts::PI - angle).abs() < EPSILON {
            out.push(Seg::L(x, y));
            continue;
        }
        let cut = (radius / (angle / 2.0).sin())
            .min(len1 / 2.0)
            .min(len2 / 2.0);
        out.push(Seg::L(x - nx1 * cut, y - ny1 * cut));
        out.push(Seg::Q([x, y, x + nx2 * cut, y + ny2 * cut]));
    }
    out
}

/// `extractCornerPoints` and `fixCorners`.
pub fn fix_corners(points: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut corners = Vec::new();
    for i in 1..points.len().saturating_sub(1) {
        let (prev, curr, next) = (points[i - 1], points[i], points[i + 1]);
        if (prev.0 == curr.0
            && curr.1 == next.1
            && (curr.0 - next.0).abs() > 5.0
            && (curr.1 - prev.1).abs() > 5.0)
            || (prev.1 == curr.1
                && curr.0 == next.0
                && (curr.0 - prev.0).abs() > 5.0
                && (curr.1 - next.1).abs() > 5.0)
        {
            corners.push(i);
        }
    }
    let adjacent = |a: (f64, f64), b: (f64, f64), distance: f64| {
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        let length = (dx * dx + dy * dy).sqrt();
        let ratio = distance / length;
        (b.0 - ratio * dx, b.1 - ratio * dy)
    };
    let mut out = Vec::new();
    for i in 0..points.len() {
        if !corners.contains(&i) {
            out.push(points[i]);
            continue;
        }
        let (prev, next, corner) = (points[i - 1], points[i + 1], points[i]);
        let new_prev = adjacent(prev, corner, 5.0);
        let new_next = adjacent(next, corner, 5.0);
        let x_diff = new_next.0 - new_prev.0;
        let y_diff = new_next.1 - new_prev.1;
        out.push(new_prev);
        let a = 2.0f64.sqrt() * 2.0;
        let mut new_corner = corner;
        if (next.0 - prev.0).abs() > 10.0 && (next.1 - prev.1).abs() >= 10.0 {
            let r = 5.0;
            new_corner = if corner.0 == new_prev.0 {
                (
                    if x_diff < 0.0 {
                        new_prev.0 - r + a
                    } else {
                        new_prev.0 + r - a
                    },
                    if y_diff < 0.0 {
                        new_prev.1 - a
                    } else {
                        new_prev.1 + a
                    },
                )
            } else {
                (
                    if x_diff < 0.0 {
                        new_prev.0 - a
                    } else {
                        new_prev.0 + a
                    },
                    if y_diff < 0.0 {
                        new_prev.1 - r + a
                    } else {
                        new_prev.1 + r - a
                    },
                )
            };
        }
        out.push(new_corner);
        out.push(new_next);
    }
    out
}

/// `getLineFunctionsWithOffset` (`src/utils/lineWithOffset.ts`): the coordinates d3's line
/// reads from each point, with the ends' marker offsets (`markerOffsets` of the arrow types).
pub fn offset_points(
    data: &[(f64, f64)],
    start_h: Option<f64>,
    end_h: Option<f64>,
) -> Vec<(f64, f64)> {
    let n = data.len();
    if n == 0 {
        return Vec::new();
    }
    let delta = |a: Option<&(f64, f64)>, b: Option<&(f64, f64)>| match (a, b) {
        (Some(a), Some(b)) => {
            let dx = b.0 - a.0;
            let dy = b.1 - a.1;
            ((dy / dx).atan(), dx, dy)
        }
        _ => (0.0, 0.0, 0.0),
    };
    // A comparison with JavaScript's `undefined` is false.
    let lt = |a: f64, b: Option<f64>| b.is_some_and(|b| a < b);
    let first = data[0];
    let last = data[n - 1];
    let right = first.0.partial_cmp(&last.0) != Some(std::cmp::Ordering::Less);
    let up = first.1.partial_cmp(&last.1) != Some(std::cmp::Ordering::Less);
    data.iter()
        .enumerate()
        .map(|(i, &d)| {
            let (mut ox, mut oy) = (0.0, 0.0);
            if i == 0 && start_h.is_some() {
                let (angle, dx, dy) = delta(data.first(), data.get(1));
                let h = start_h.unwrap_or(0.0);
                ox = h * angle.cos() * if dx >= 0.0 { 1.0 } else { -1.0 };
                oy = h * angle.sin().abs() * if dy >= 0.0 { 1.0 } else { -1.0 };
            } else if i == n - 1 && end_h.is_some() {
                let (angle, dx, dy) =
                    delta(data.get(n - 1), n.checked_sub(2).and_then(|j| data.get(j)));
                let h = end_h.unwrap_or(0.0);
                ox = h * angle.cos() * if dx >= 0.0 { 1.0 } else { -1.0 };
                oy = h * angle.sin().abs() * if dy >= 0.0 { 1.0 } else { -1.0 };
            }
            // x
            let to_end = (d.0 - last.0).abs();
            let y_end = (d.1 - last.1).abs();
            let to_start = (d.0 - first.0).abs();
            let y_start = (d.1 - first.1).abs();
            if lt(to_end, end_h) && to_end > 0.0 && lt(y_end, end_h) {
                let adj = end_h.unwrap_or(0.0) + 1.0 - to_end;
                ox -= if right { -adj } else { adj };
            }
            if lt(to_start, start_h) && to_start > 0.0 && lt(y_start, start_h) {
                let adj = start_h.unwrap_or(0.0) + 1.0 - to_start;
                ox += if right { -adj } else { adj };
            }
            // y
            let to_end = (d.1 - last.1).abs();
            let x_end = (d.0 - last.0).abs();
            let to_start = (d.1 - first.1).abs();
            let x_start = (d.0 - first.0).abs();
            if lt(to_end, end_h) && to_end > 0.0 && lt(x_end, end_h) {
                let adj = end_h.unwrap_or(0.0) + 1.0 - to_end;
                oy -= if up { -adj } else { adj };
            }
            if lt(to_start, start_h) && to_start > 0.0 && lt(x_start, start_h) {
                let adj = start_h.unwrap_or(0.0) + 1.0 - to_start;
                oy += if up { -adj } else { adj };
            }
            (d.0 + ox, d.1 + oy)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_points_close() {
        for c in [
            Curve::Basis,
            Curve::Linear,
            Curve::Natural,
            Curve::MonotoneX,
            Curve::Step,
        ] {
            assert_eq!(
                segments(&[(1.0, 2.0)], c),
                [Seg::M(1.0, 2.0), Seg::Z],
                "{c:?}"
            );
        }
    }

    #[test]
    fn steps() {
        let s = segments(&[(0.0, 0.0), (10.0, 10.0)], Curve::Step);
        assert_eq!(
            s,
            [
                Seg::M(0.0, 0.0),
                Seg::L(5.0, 0.0),
                Seg::L(5.0, 10.0),
                Seg::L(10.0, 10.0)
            ]
        );
        let s = segments(&[(0.0, 0.0), (10.0, 10.0)], Curve::StepAfter);
        assert_eq!(s, [Seg::M(0.0, 0.0), Seg::L(10.0, 0.0), Seg::L(10.0, 10.0)]);
    }

    #[test]
    fn rounded_corner() {
        let s = rounded(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)], 5.0);
        assert_eq!(s[0], Seg::M(0.0, 0.0));
        assert_eq!(s.last(), Some(&Seg::L(10.0, 10.0)));
        assert!(matches!(s[2], Seg::Q(_)));
    }
}
