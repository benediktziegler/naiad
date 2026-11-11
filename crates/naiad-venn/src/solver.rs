// Ported from @mermaid-js/diagram-venn 13.0.0-alpha.2, `src/solver/` (`solve.ts`, `fmin.ts`,
// `circles.ts`, `normalize.ts`, `regions.ts`, `random.ts`, `index.ts`), which port
// @upsetjs/venn.js 2.0.0 (`src/layout.js`, `src/circleintersection.js`, `src/diagram.js`) and
// the parts of fmin 0.0.4 it bundles (`nelderMead`, `conjugateGradient`, `wolfeLineSearch`,
// `bisect`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// venn.js: Copyright (c) 2013 Ben Frederickson, Copyright (c) 2021 Samuel Gratzl. MIT License.
// fmin: Copyright (c) 2016, Ben Frederickson. BSD-3-Clause License (see THIRD_PARTY_NOTICES).

//! The venn solver: circles whose areas are the set sizes and whose overlaps come as close as
//! they can to the overlap sizes (a greedy start, and from eight areas on a constrained MDS
//! start when it does better, then Nelder–Mead on the loss), turned and packed, scaled into
//! the box, and each area's label point.
//!
//! Solutions are keyed by set id in JavaScript's `Object.keys` order ([`JsMap`]: integer-like
//! keys first, in numeric order, then the others in insertion order); upstream's records have
//! no prototype, so every id is an id like any other. The constrained MDS start draws from a
//! fixed-seed generator ([`Random`], [`SEED`]).
//!
//! The optimizers run a bounded number of iterations, but each one costs as much as the
//! diagram is large; a work budget (naiad's own: upstream has none) stops the layout of a
//! diagram too large to finish quickly ([`LayoutError::TooMuchWork`]).

use std::cell::Cell;
use std::collections::HashMap;
use std::f64::consts::PI;

use naiad_core::jsmath;

const SMALL: f64 = 1e-10;

/// How much work a layout may do (roughly, loss terms and margin terms evaluated).
pub const WORK_LIMIT: u64 = 10_000_000;

/// Why a layout failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayoutError {
    /// venn.js threw: its message.
    Thrown(String),
    /// The work budget ran out.
    TooMuchWork,
}

/// The work budget.
#[derive(Debug, Default)]
pub struct Work {
    used: Cell<u64>,
}

impl Work {
    /// Spends `n` units.
    pub fn spend(&self, n: u64) {
        self.used.set(self.used.get().saturating_add(n));
    }

    /// Whether the budget ran out.
    pub fn exhausted(&self) -> bool {
        self.used.get() > WORK_LIMIT
    }
}

/// The solver's fixed-seed generator in place of `Math.random`: mulberry32.
#[derive(Debug, Clone)]
pub struct Random(u32);

impl Random {
    /// The generator with a seed.
    pub fn new(seed: u32) -> Self {
        Self(seed)
    }

    /// The next number in `[0, 1)`.
    pub fn next_f64(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6d2b_79f5);
        let a = self.0;
        let mut t = (a ^ (a >> 15)).wrapping_mul(1 | a);
        t = (t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t))) ^ t;
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }
}

/// Whether a key is an array index, which JavaScript lists first.
fn array_index(key: &str) -> Option<u32> {
    if key == "0" {
        return Some(0);
    }
    if key.is_empty() || key.len() > 10 || key.starts_with('0') {
        return None;
    }
    if !key.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    key.parse::<u64>()
        .ok()
        .filter(|&n| n < u64::from(u32::MAX))
        .and_then(|n| u32::try_from(n).ok())
}

/// A JavaScript object keyed by strings: its own keys in `Object.keys` order.
#[derive(Debug, Clone)]
pub struct JsMap<T> {
    entries: Vec<(String, T)>,
    index: HashMap<String, usize>,
}

impl<T> Default for JsMap<T> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            index: HashMap::new(),
        }
    }
}

impl<T> JsMap<T> {
    /// `obj[key] = value`.
    pub fn set(&mut self, key: &str, value: T) {
        match self.index.get(key) {
            Some(&i) => self.entries[i].1 = value,
            None => {
                self.index.insert(key.to_owned(), self.entries.len());
                self.entries.push((key.to_owned(), value));
            }
        }
    }

    /// `obj[key]`, for an own key.
    pub fn get(&self, key: &str) -> Option<&T> {
        self.index.get(key).map(|&i| &self.entries[i].1)
    }

    /// `obj[key]`, mutably.
    pub fn get_mut(&mut self, key: &str) -> Option<&mut T> {
        self.index.get(key).map(|&i| &mut self.entries[i].1)
    }

    /// `key in obj` (an own key: the records have no prototype).
    pub fn has(&self, key: &str) -> bool {
        self.index.contains_key(key)
    }

    /// `Object.keys(obj)`.
    pub fn keys(&self) -> Vec<String> {
        let mut ints: Vec<(u32, &str)> = self
            .entries
            .iter()
            .filter_map(|(k, _)| array_index(k).map(|n| (n, k.as_str())))
            .collect();
        ints.sort_unstable_by_key(|&(n, _)| n);
        ints.iter()
            .map(|&(_, k)| k.to_owned())
            .chain(
                self.entries
                    .iter()
                    .filter(|(k, _)| array_index(k).is_none())
                    .map(|(k, _)| k.clone()),
            )
            .collect()
    }

    /// The number of keys.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether there are no keys.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// A circle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Circle {
    /// Centre.
    pub x: f64,
    /// Centre.
    pub y: f64,
    /// Radius.
    pub radius: f64,
}

/// A point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    /// X.
    pub x: f64,
    /// Y.
    pub y: f64,
}

/// An area venn.js lays out: a set (one name) or an intersection, and its size.
#[derive(Debug, Clone, PartialEq)]
pub struct Area {
    /// The set names.
    pub sets: Vec<String>,
    /// The requested size.
    pub size: f64,
}

/// A circle laid out for a set, keyed by set name.
pub type Solution = JsMap<Circle>;

fn distance(a: Point, b: Point) -> f64 {
    ((a.x - b.x) * (a.x - b.x) + (a.y - b.y) * (a.y - b.y)).sqrt()
}

fn at(c: &Circle) -> Point {
    Point { x: c.x, y: c.y }
}

/// `circleArea`: the area of a circular segment.
fn circle_area(r: f64, width: f64) -> f64 {
    r * r * jsmath::acos(1.0 - width / r) - (r - width) * (width * (2.0 * r - width)).sqrt()
}

/// `circleOverlap`: the overlap of two circles `d` apart.
pub fn circle_overlap(r1: f64, r2: f64, d: f64) -> f64 {
    if d >= r1 + r2 {
        return 0.0;
    }
    if d <= (r1 - r2).abs() {
        return PI * r1.min(r2) * r1.min(r2);
    }
    let w1 = r1 - (d * d - r2 * r2 + r1 * r1) / (2.0 * d);
    let w2 = r2 - (d * d - r1 * r1 + r2 * r2) / (2.0 * d);
    circle_area(r1, w1) + circle_area(r2, w2)
}

/// `circleCircleIntersection`.
fn circle_circle_intersection(p1: &Circle, p2: &Circle) -> Vec<Point> {
    let d = distance(at(p1), at(p2));
    let (r1, r2) = (p1.radius, p2.radius);
    if d >= r1 + r2 || d <= (r1 - r2).abs() {
        return Vec::new();
    }
    let a = (r1 * r1 - r2 * r2 + d * d) / (2.0 * d);
    let h = (r1 * r1 - a * a).sqrt();
    let x0 = p1.x + (a * (p2.x - p1.x)) / d;
    let y0 = p1.y + (a * (p2.y - p1.y)) / d;
    let rx = -(p2.y - p1.y) * (h / d);
    let ry = -(p2.x - p1.x) * (h / d);
    vec![
        Point {
            x: x0 + rx,
            y: y0 - ry,
        },
        Point {
            x: x0 - rx,
            y: y0 + ry,
        },
    ]
}

/// `getCenter`.
fn center(points: &[Point]) -> Point {
    let mut c = Point { x: 0.0, y: 0.0 };
    for p in points {
        c.x += p.x;
        c.y += p.y;
    }
    let n = points.len() as f64;
    Point {
        x: c.x / n,
        y: c.y / n,
    }
}

/// An arc of an intersection's outline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Arc {
    /// The circle it runs along.
    pub circle: Circle,
    /// Its width (the segment's height).
    pub width: f64,
    /// Where it ends.
    pub p1: Point,
    /// Where it starts.
    pub p2: Point,
    /// SVG's large-arc flag.
    pub large: bool,
}

#[derive(Debug, Clone, Copy)]
struct Corner {
    p: Point,
    parents: [usize; 2],
    angle: f64,
}

/// `intersectionArea`: the area all `circles` share, and the arcs that outline it.
pub fn intersection_area(circles: &[Circle], work: &Work) -> (f64, Vec<Arc>) {
    let n = circles.len() as u64;
    work.spend(n * n + 1);
    // Out of budget: the layout fails anyway, so skip the work.
    if work.exhausted() {
        return (0.0, Vec::new());
    }
    let mut points = Vec::new();
    for i in 0..circles.len() {
        for j in i + 1..circles.len() {
            for p in circle_circle_intersection(&circles[i], &circles[j]) {
                points.push(Corner {
                    p,
                    parents: [i, j],
                    angle: 0.0,
                });
            }
        }
    }
    work.spend(points.len() as u64 * n);
    if work.exhausted() {
        return (0.0, Vec::new());
    }
    let mut inner: Vec<Corner> = points
        .into_iter()
        .filter(|c| {
            circles
                .iter()
                .all(|k| distance(c.p, at(k)) < k.radius + SMALL)
        })
        .collect();
    let mut arc_area = 0.0;
    let mut polygon_area = 0.0;
    let mut arcs = Vec::new();
    if inner.len() > 1 {
        let ps: Vec<Point> = inner.iter().map(|c| c.p).collect();
        let mid = center(&ps);
        for c in &mut inner {
            c.angle = jsmath::atan2(c.p.x - mid.x, c.p.y - mid.y);
        }
        sort_js(&mut inner, |a, b| b.angle - a.angle);
        let mut p2 = inner[inner.len() - 1];
        for &p1 in &inner {
            polygon_area += (p2.p.x + p1.p.x) * (p1.p.y - p2.p.y);
            let midpoint = Point {
                x: (p1.p.x + p2.p.x) / 2.0,
                y: (p1.p.y + p2.p.y) / 2.0,
            };
            let mut arc: Option<Arc> = None;
            for &parent in &p1.parents {
                if !p2.parents.contains(&parent) {
                    continue;
                }
                let circle = circles[parent];
                let a1 = jsmath::atan2(p1.p.x - circle.x, p1.p.y - circle.y);
                let a2 = jsmath::atan2(p2.p.x - circle.x, p2.p.y - circle.y);
                let mut diff = a2 - a1;
                if diff < 0.0 {
                    diff += 2.0 * PI;
                }
                let a = a2 - diff / 2.0;
                let mut width = distance(
                    midpoint,
                    Point {
                        x: circle.x + circle.radius * jsmath::sin(a),
                        y: circle.y + circle.radius * jsmath::cos(a),
                    },
                );
                if width > circle.radius * 2.0 {
                    width = circle.radius * 2.0;
                }
                if arc.is_none_or(|arc| arc.width > width) {
                    arc = Some(Arc {
                        circle,
                        width,
                        p1: p1.p,
                        p2: p2.p,
                        large: width > circle.radius,
                    });
                }
            }
            if let Some(arc) = arc {
                arcs.push(arc);
                arc_area += circle_area(arc.circle.radius, arc.width);
                p2 = p1;
            }
        }
    } else {
        let Some(mut smallest) = circles.first().copied() else {
            return (0.0, arcs);
        };
        for c in &circles[1..] {
            if c.radius < smallest.radius {
                smallest = *c;
            }
        }
        let disjoint = circles
            .iter()
            .any(|c| distance(at(c), at(&smallest)) > (smallest.radius - c.radius).abs());
        if disjoint {
            arc_area = 0.0;
            polygon_area = 0.0;
        } else {
            arc_area = smallest.radius * smallest.radius * PI;
            arcs.push(Arc {
                circle: smallest,
                p1: Point {
                    x: smallest.x,
                    y: smallest.y + smallest.radius,
                },
                p2: Point {
                    x: smallest.x - SMALL,
                    y: smallest.y + smallest.radius,
                },
                width: smallest.radius * 2.0,
                large: true,
            });
        }
    }
    polygon_area /= 2.0;
    (arc_area + polygon_area, arcs)
}

/// `Array.prototype.sort` with a comparator returning a number (stable; `NaN` compares
/// equal).
pub fn sort_js<T>(v: &mut [T], f: impl Fn(&T, &T) -> f64) {
    v.sort_by(|a, b| {
        let d = f(a, b);
        if d < 0.0 {
            std::cmp::Ordering::Less
        } else if d > 0.0 {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Equal
        }
    });
}

// ---- fmin ----

fn dot(a: &[f64], b: &[f64]) -> f64 {
    let mut r = 0.0;
    for (x, y) in a.iter().zip(b) {
        r += x * y;
    }
    r
}

fn norm2(a: &[f64]) -> f64 {
    dot(a, a).sqrt()
}

fn weighted_sum(ret: &mut [f64], w1: f64, v1: &[f64], w2: f64, v2: &[f64]) {
    for j in 0..ret.len() {
        ret[j] = w1 * v1[j] + w2 * v2[j];
    }
}

/// `bisect`: a zero of `f` between `a` and `b`.
fn bisect(f: impl Fn(f64) -> f64, mut a: f64, b: f64) -> Result<f64, LayoutError> {
    let fa = f(a);
    let fb = f(b);
    let mut delta = b - a;
    if fa * fb > 0.0 {
        return Err(LayoutError::Thrown(
            "Initial bisect points must have opposite signs".to_owned(),
        ));
    }
    if fa == 0.0 {
        return Ok(a);
    }
    if fb == 0.0 {
        return Ok(b);
    }
    for _ in 0..100 {
        delta /= 2.0;
        let mid = a + delta;
        let fmid = f(mid);
        if fmid * fa >= 0.0 {
            a = mid;
        }
        if delta.abs() < 1e-10 || fmid == 0.0 {
            return Ok(mid);
        }
    }
    Ok(a + delta)
}

/// `nelderMead`'s parameters as venn.js passes them.
#[derive(Debug, Clone, Copy)]
pub struct NelderMead {
    /// `maxIterations`.
    pub max_iterations: usize,
    /// `minErrorDelta` (also the tolerance, as fmin reads it).
    pub min_error_delta: Option<f64>,
}

/// `nelderMead`: minimizes `f` from `x0` (the downhill simplex method). Returns the best
/// point and its value.
pub fn nelder_mead(
    f: &mut dyn FnMut(&[f64]) -> f64,
    x0: &[f64],
    params: NelderMead,
    work: &Work,
) -> (Vec<f64>, f64) {
    let n = x0.len();
    let non_zero_delta = 1.05;
    let zero_delta = 0.001;
    let min_error_delta = params.min_error_delta.unwrap_or(1e-6);
    let min_tolerance = params.min_error_delta.unwrap_or(1e-5);
    let (rho, chi, psi, sigma) = (1.0, 2.0, -0.5, 0.5);
    struct Vertex {
        x: Vec<f64>,
        fx: f64,
    }
    let mut simplex: Vec<Vertex> = Vec::with_capacity(n + 1);
    let fx0 = f(x0);
    simplex.push(Vertex {
        x: x0.to_vec(),
        fx: fx0,
    });
    for i in 0..n {
        let mut point = x0.to_vec();
        // JavaScript's truthiness: 0 and NaN are false.
        point[i] = if point[i] != 0.0 && !point[i].is_nan() {
            point[i] * non_zero_delta
        } else {
            zero_delta
        };
        let fx = f(&point);
        simplex.push(Vertex { x: point, fx });
        work.spend(n as u64);
    }
    let order = |a: &Vertex, b: &Vertex| a.fx - b.fx;
    let mut centroid = x0.to_vec();
    let mut reflected = x0.to_vec();
    let mut contracted = x0.to_vec();
    let mut expanded = x0.to_vec();
    for _ in 0..params.max_iterations {
        if work.exhausted() {
            break;
        }
        work.spend((n * n) as u64 + 1);
        sort_js(&mut simplex, order);
        let mut max_diff: f64 = 0.0;
        for i in 0..n {
            max_diff = js_max(max_diff, (simplex[0].x[i] - simplex[1].x[i]).abs());
        }
        if (simplex[0].fx - simplex[n].fx).abs() < min_error_delta && max_diff < min_tolerance {
            break;
        }
        #[allow(clippy::needless_range_loop)] // as fmin's loop
        for i in 0..n {
            centroid[i] = 0.0;
            for v in &simplex[..n] {
                centroid[i] += v.x[i];
            }
            centroid[i] /= n as f64;
        }
        let worst_fx = simplex[n].fx;
        weighted_sum(&mut reflected, 1.0 + rho, &centroid, -rho, &simplex[n].x);
        let reflected_fx = f(&reflected);
        if reflected_fx < simplex[0].fx {
            weighted_sum(&mut expanded, 1.0 + chi, &centroid, -chi, &simplex[n].x);
            let expanded_fx = f(&expanded);
            let v = &mut simplex[n];
            if expanded_fx < reflected_fx {
                v.x.copy_from_slice(&expanded);
                v.fx = expanded_fx;
            } else {
                v.x.copy_from_slice(&reflected);
                v.fx = reflected_fx;
            }
        } else if reflected_fx >= simplex[n - 1].fx {
            let mut should_reduce = false;
            if reflected_fx > worst_fx {
                weighted_sum(&mut contracted, 1.0 + psi, &centroid, -psi, &simplex[n].x);
                let contracted_fx = f(&contracted);
                if contracted_fx < worst_fx {
                    simplex[n].x.copy_from_slice(&contracted);
                    simplex[n].fx = contracted_fx;
                } else {
                    should_reduce = true;
                }
            } else {
                weighted_sum(
                    &mut contracted,
                    1.0 - psi * rho,
                    &centroid,
                    psi * rho,
                    &simplex[n].x,
                );
                let contracted_fx = f(&contracted);
                if contracted_fx < reflected_fx {
                    simplex[n].x.copy_from_slice(&contracted);
                    simplex[n].fx = contracted_fx;
                } else {
                    should_reduce = true;
                }
            }
            if should_reduce {
                let best = simplex[0].x.clone();
                for v in &mut simplex[1..] {
                    let x = v.x.clone();
                    weighted_sum(&mut v.x, 1.0 - sigma, &best, sigma, &x);
                    v.fx = f(&v.x);
                }
            }
        } else {
            simplex[n].x.copy_from_slice(&reflected);
            simplex[n].fx = reflected_fx;
        }
    }
    sort_js(&mut simplex, order);
    let best = simplex.swap_remove(0);
    (best.x, best.fx)
}

/// A point of the conjugate gradient search: position, value and gradient.
#[derive(Debug, Clone)]
struct Probe {
    x: Vec<f64>,
    fx: f64,
    fxprime: Vec<f64>,
}

type Gradient<'a> = dyn FnMut(&[f64], &mut [f64]) -> f64 + 'a;

/// Moves `next` to `current.x + a * pk` and evaluates it: the value and the slope along `pk`.
fn probe(
    f: &mut Gradient<'_>,
    pk: &[f64],
    current: &Probe,
    next: &mut Probe,
    a: f64,
) -> (f64, f64) {
    weighted_sum(&mut next.x, 1.0, &current.x, a, pk);
    let fx = f(&next.x, &mut next.fxprime);
    next.fx = fx;
    (fx, dot(&next.fxprime, pk))
}

/// `wolfeLineSearch`'s `zoom`: bisects `[a_lo, a_high]` for a step that satisfies the Wolfe
/// conditions (0 when none was found).
fn zoom(
    f: &mut Gradient<'_>,
    pk: &[f64],
    current: &Probe,
    next: &mut Probe,
    (phi0, phi_prime0): (f64, f64),
    (mut a_lo, mut a_high): (f64, f64),
    mut phi_lo: f64,
) -> f64 {
    const C1: f64 = 1e-6;
    const C2: f64 = 0.1;
    for _ in 0..16 {
        let a = (a_lo + a_high) / 2.0;
        let (phi, phi_prime) = probe(f, pk, current, next, a);
        if phi > phi0 + C1 * a * phi_prime0 || phi >= phi_lo {
            a_high = a;
        } else {
            if phi_prime.abs() <= -C2 * phi_prime0 {
                return a;
            }
            if phi_prime * (a_high - a_lo) >= 0.0 {
                a_high = a_lo;
            }
            a_lo = a;
            phi_lo = phi;
        }
    }
    0.0
}

/// `wolfeLineSearch`: a step along `pk` that satisfies the Wolfe conditions (0 when none
/// was found).
fn wolfe_line_search(
    f: &mut Gradient<'_>,
    pk: &[f64],
    current: &Probe,
    next: &mut Probe,
    a: f64,
) -> f64 {
    const C1: f64 = 1e-6;
    const C2: f64 = 0.1;
    let phi0 = current.fx;
    let phi_prime0 = dot(&current.fxprime, pk);
    let mut phi_old = phi0;
    let mut a0 = 0.0;
    let mut a = if a == 0.0 || a.is_nan() { 1.0 } else { a };
    for iteration in 0..10 {
        let (phi, phi_prime) = probe(f, pk, current, next, a);
        if phi > phi0 + C1 * a * phi_prime0 || (iteration > 0 && phi >= phi_old) {
            return zoom(f, pk, current, next, (phi0, phi_prime0), (a0, a), phi_old);
        }
        if phi_prime.abs() <= -C2 * phi_prime0 {
            return a;
        }
        if phi_prime >= 0.0 {
            return zoom(f, pk, current, next, (phi0, phi_prime0), (a, a0), phi);
        }
        phi_old = phi;
        a0 = a;
        a *= 2.0;
    }
    a
}

/// `conjugateGradient` (Polak–Ribière), from `initial`, for at most `max_iterations`.
fn conjugate_gradient(
    f: &mut Gradient<'_>,
    initial: &[f64],
    max_iterations: usize,
    work: &Work,
) -> Probe {
    let mut current = Probe {
        x: initial.to_vec(),
        fx: 0.0,
        fxprime: initial.to_vec(),
    };
    let mut next = current.clone();
    let mut yk = initial.to_vec();
    let mut a = 1.0;
    current.fx = f(&current.x, &mut current.fxprime);
    let mut pk: Vec<f64> = current.fxprime.iter().map(|v| -v).collect();
    for _ in 0..max_iterations {
        if work.exhausted() {
            break;
        }
        a = wolfe_line_search(f, &pk, &current, &mut next, a);
        if a == 0.0 || a.is_nan() {
            for (p, g) in pk.iter_mut().zip(&current.fxprime) {
                *p = -g;
            }
        } else {
            weighted_sum(&mut yk, 1.0, &next.fxprime, -1.0, &current.fxprime);
            let delta_k = dot(&current.fxprime, &current.fxprime);
            let beta_k = js_max(0.0, dot(&yk, &next.fxprime) / delta_k);
            let old = pk.clone();
            weighted_sum(&mut pk, beta_k, &old, -1.0, &next.fxprime);
            std::mem::swap(&mut current, &mut next);
        }
        if norm2(&current.fxprime) <= 1e-5 {
            break;
        }
    }
    current
}

/// `Math.max` of two numbers (`NaN` wins).
fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

/// `Math.min` of two numbers (`NaN` wins).
fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

// ---- layout ----

/// `distanceFromIntersectArea`: how far apart circles of radius `r1` and `r2` sit to overlap
/// by `overlap`.
fn distance_from_intersect_area(r1: f64, r2: f64, overlap: f64) -> Result<f64, LayoutError> {
    if js_min(r1, r2) * js_min(r1, r2) * PI <= overlap + SMALL {
        return Ok((r1 - r2).abs());
    }
    bisect(|d| circle_overlap(r1, r2, d) - overlap, 0.0, r1 + r2)
}

/// `addMissingAreas`: pairs of sets with no declared intersection are disjoint.
/// Each added pair spends from `work` (weighed so that at most 500,000 are added, as every
/// loss evaluation then visits them): [`LayoutError::TooMuchWork`] when it runs out.
fn add_missing_areas(areas: &[Area], work: &Work) -> Result<Vec<Area>, LayoutError> {
    let mut r = areas.to_vec();
    let mut ids: Vec<String> = Vec::new();
    let mut pairs = std::collections::HashSet::new();
    for area in areas {
        match area.sets.as_slice() {
            [one] => ids.push(one.clone()),
            [a, b] => {
                pairs.insert(format!("{a};{b}"));
                pairs.insert(format!("{b};{a}"));
            }
            _ => {}
        }
    }
    ids.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    for i in 0..ids.len() {
        for j in i + 1..ids.len() {
            work.spend(WORK_LIMIT / 500_000);
            if work.exhausted() {
                return Err(LayoutError::TooMuchWork);
            }
            if !pairs.contains(&format!("{};{}", ids[i], ids[j])) {
                r.push(Area {
                    sets: vec![ids[i].clone(), ids[j].clone()],
                    size: 0.0,
                });
            }
        }
    }
    Ok(r)
}

/// `lossFunction`: the squared differences between the overlaps and the requested sizes.
pub fn loss(circles: &Solution, areas: &[Area], work: &Work) -> Result<f64, LayoutError> {
    // Each area looks its circles up by name: weighed as three units.
    work.spend(3 * areas.len() as u64);
    let mut output = 0.0;
    for area in areas {
        let overlap = match area.sets.as_slice() {
            [_] => continue,
            [a, b] => {
                let (Some(l), Some(r)) = (circles.get(a), circles.get(b)) else {
                    return Err(undefined_radius());
                };
                circle_overlap(l.radius, r.radius, distance(at(l), at(r)))
            }
            sets => {
                let mut cs = Vec::with_capacity(sets.len());
                for s in sets {
                    cs.push(*circles.get(s).ok_or_else(undefined_radius)?);
                }
                intersection_area(&cs, work).0
            }
        };
        output += (overlap - area.size) * (overlap - area.size);
    }
    Ok(output)
}

fn undefined_radius() -> LayoutError {
    LayoutError::Thrown("Cannot read properties of undefined (reading 'radius')".to_owned())
}

/// A circle of the greedy layout, with the size it stands for.
#[derive(Debug, Clone, Copy)]
struct Sized {
    circle: Circle,
    size: f64,
}

/// An overlap of one set with another, for the greedy layout.
#[derive(Debug, Clone)]
struct Overlap {
    set: String,
    size: f64,
    weight: f64,
}

fn solution(circles: &JsMap<Sized>) -> Solution {
    let mut out = Solution::default();
    for (k, v) in &circles.entries {
        out.set(k, v.circle);
    }
    out
}

/// `greedyLayout`: places the most overlapped set first, then each next one where it
/// overlaps the placed ones best.
fn greedy_layout(areas: &[Area], work: &Work) -> Result<Solution, LayoutError> {
    let mut circles: JsMap<Sized> = JsMap::default();
    let mut set_overlaps: JsMap<Vec<Overlap>> = JsMap::default();
    for area in areas {
        if let [set] = area.sets.as_slice() {
            circles.set(
                set,
                Sized {
                    circle: Circle {
                        x: 1e10,
                        y: 1e10,
                        radius: (area.size / PI).sqrt(),
                    },
                    size: area.size,
                },
            );
            set_overlaps.set(set, Vec::new());
        }
    }
    let pairs: Vec<Area> = areas
        .iter()
        .filter(|a| a.sets.len() == 2)
        .cloned()
        .collect();
    for current in &pairs {
        let (left, right) = (&current.sets[0], &current.sets[1]);
        let (Some(l), Some(r)) = (circles.get(left), circles.get(right)) else {
            return Err(LayoutError::Thrown(
                "Cannot read properties of undefined (reading 'size')".to_owned(),
            ));
        };
        let weight = if current.size + SMALL >= js_min(l.size, r.size) {
            0.0
        } else {
            1.0
        };
        for (a, b) in [(left, right), (right, left)] {
            if let Some(list) = set_overlaps.get_mut(a) {
                list.push(Overlap {
                    set: b.clone(),
                    size: current.size,
                    weight,
                });
            }
        }
    }
    let mut most: Vec<(String, f64)> = set_overlaps
        .keys()
        .into_iter()
        .map(|set| {
            let size = set_overlaps.get(&set).map_or(0.0, |l| {
                l.iter().fold(0.0, |acc, o| acc + o.size * o.weight)
            });
            (set, size)
        })
        .collect();
    sort_js(&mut most, |a, b| b.1 - a.1);
    let Some((first, _)) = most.first() else {
        return Err(LayoutError::Thrown(
            "Cannot read properties of undefined (reading 'set')".to_owned(),
        ));
    };
    let mut positioned: JsMap<()> = JsMap::default();
    let first = first.clone();
    if let Some(c) = circles.get_mut(&first) {
        c.circle.x = 0.0;
        c.circle.y = 0.0;
    }
    positioned.set(&first, ());
    for (set_index, _) in most.iter().skip(1) {
        let mut overlap: Vec<Overlap> = set_overlaps
            .get(set_index)
            .map(|l| {
                l.iter()
                    .filter(|o| positioned.has(&o.set))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        sort_js(&mut overlap, |a, b| b.size - a.size);
        if overlap.is_empty() {
            return Err(LayoutError::Thrown(
                "ERROR: missing pairwise overlap information".to_owned(),
            ));
        }
        let Some(set) = circles.get(set_index).map(|c| c.circle) else {
            return Err(undefined_radius());
        };
        let mut points: Vec<Point> = Vec::new();
        for j in 0..overlap.len() {
            work.spend(1);
            let Some(p1) = circles.get(&overlap[j].set).map(|c| c.circle) else {
                return Err(undefined_radius());
            };
            let d1 = distance_from_intersect_area(set.radius, p1.radius, overlap[j].size)?;
            points.push(Point {
                x: p1.x + d1,
                y: p1.y,
            });
            points.push(Point {
                x: p1.x - d1,
                y: p1.y,
            });
            points.push(Point {
                x: p1.x,
                y: p1.y + d1,
            });
            points.push(Point {
                x: p1.x,
                y: p1.y - d1,
            });
            for o2 in &overlap[j + 1..] {
                if work.exhausted() {
                    return Err(LayoutError::TooMuchWork);
                }
                let Some(p2) = circles.get(&o2.set).map(|c| c.circle) else {
                    return Err(undefined_radius());
                };
                let d2 = distance_from_intersect_area(set.radius, p2.radius, o2.size)?;
                points.extend(circle_circle_intersection(
                    &Circle {
                        x: p1.x,
                        y: p1.y,
                        radius: d1,
                    },
                    &Circle {
                        x: p2.x,
                        y: p2.y,
                        radius: d2,
                    },
                ));
            }
        }
        let mut best_loss = 1e50;
        let mut best_point = points[0];
        for point in &points {
            if work.exhausted() {
                return Err(LayoutError::TooMuchWork);
            }
            if let Some(c) = circles.get_mut(set_index) {
                c.circle.x = point.x;
                c.circle.y = point.y;
            }
            work.spend(circles.len() as u64);
            let local = loss(&solution(&circles), &pairs, work)?;
            if local < best_loss {
                best_loss = local;
                best_point = *point;
            }
        }
        if let Some(c) = circles.get_mut(set_index) {
            c.circle.x = best_point.x;
            c.circle.y = best_point.y;
        }
        positioned.set(set_index, ());
    }
    Ok(solution(&circles))
}

/// The distance and constraint matrices.
type Matrices = (Vec<Vec<f64>>, Vec<Vec<f64>>);

/// `getDistanceMatrices`: the distances the pairs' overlaps call for, and whether a pair is a
/// subset (1) or disjoint (-1).
fn distance_matrices(
    areas: &[Area],
    sets: &[Area],
    setids: &JsMap<usize>,
) -> Result<Matrices, LayoutError> {
    let n = sets.len();
    let mut distances = vec![vec![0.0; n]; n];
    let mut constraints = vec![vec![0.0; n]; n];
    for current in areas.iter().filter(|a| a.sets.len() == 2) {
        let (Some(&left), Some(&right)) =
            (setids.get(&current.sets[0]), setids.get(&current.sets[1]))
        else {
            return Err(LayoutError::Thrown(
                "Cannot read properties of undefined (reading 'size')".to_owned(),
            ));
        };
        let r1 = (sets[left].size / PI).sqrt();
        let r2 = (sets[right].size / PI).sqrt();
        let d = distance_from_intersect_area(r1, r2, current.size)?;
        distances[left][right] = d;
        distances[right][left] = d;
        let c = if current.size + 1e-10 >= js_min(sets[left].size, sets[right].size) {
            1.0
        } else if current.size <= 1e-10 {
            -1.0
        } else {
            0.0
        };
        constraints[left][right] = c;
        constraints[right][left] = c;
    }
    Ok((distances, constraints))
}

/// `constrainedMDSGradient`: the loss and its gradient for the constrained MDS optimizer.
fn constrained_mds_gradient(
    x: &[f64],
    fxprime: &mut [f64],
    distances: &[Vec<f64>],
    constraints: &[Vec<f64>],
    work: &Work,
) -> f64 {
    let n = distances.len();
    work.spend((n * n / 2) as u64 + 1);
    fxprime.fill(0.0);
    let mut loss = 0.0;
    for i in 0..n {
        let (xi, yi) = (x[2 * i], x[2 * i + 1]);
        for j in i + 1..n {
            let (xj, yj) = (x[2 * j], x[2 * j + 1]);
            let dij = distances[i][j];
            let constraint = constraints[i][j];
            let squared = (xj - xi) * (xj - xi) + (yj - yi) * (yj - yi);
            let distance = squared.sqrt();
            let delta = squared - dij * dij;
            if (constraint > 0.0 && distance <= dij) || (constraint < 0.0 && distance >= dij) {
                continue;
            }
            loss += 2.0 * delta * delta;
            fxprime[2 * i] += 4.0 * delta * (xi - xj);
            fxprime[2 * i + 1] += 4.0 * delta * (yi - yj);
            fxprime[2 * j] += 4.0 * delta * (xj - xi);
            fxprime[2 * j + 1] += 4.0 * delta * (yj - yi);
        }
    }
    loss
}

/// `constrainedMDSLayout`: multidimensional scaling of the pairs' distances, from ten random
/// starts.
fn constrained_mds_layout(
    areas: &[Area],
    random: &mut Random,
    work: &Work,
) -> Result<Solution, LayoutError> {
    let mut sets: Vec<Area> = Vec::new();
    let mut setids: JsMap<usize> = JsMap::default();
    for area in areas {
        if let [one] = area.sets.as_slice() {
            setids.set(one, sets.len());
            sets.push(area.clone());
        }
    }
    let (distances, constraints) = distance_matrices(areas, &sets, &setids)?;
    let rows: Vec<f64> = distances.iter().map(|r| norm2(r)).collect();
    let norm = norm2(&rows) / distances.len() as f64;
    let distances: Vec<Vec<f64>> = distances
        .iter()
        .map(|r| r.iter().map(|v| v / norm).collect())
        .collect();
    let mut f =
        |x: &[f64], g: &mut [f64]| constrained_mds_gradient(x, g, &distances, &constraints, work);
    let mut best: Option<Probe> = None;
    for _ in 0..10 {
        let initial: Vec<f64> = (0..distances.len() * 2)
            .map(|_| random.next_f64())
            .collect();
        let current = conjugate_gradient(&mut f, &initial, 500, work);
        if best.as_ref().is_none_or(|b| current.fx < b.fx) {
            best = Some(current);
        }
    }
    let positions = best.map(|b| b.x).unwrap_or_default();
    let mut circles = Solution::default();
    for (i, set) in sets.iter().enumerate() {
        circles.set(
            &set.sets[0],
            Circle {
                x: positions[2 * i] * norm,
                y: positions[2 * i + 1] * norm,
                radius: (set.size / PI).sqrt(),
            },
        );
    }
    Ok(circles)
}

/// `bestInitialLayout`: the greedy layout, or constrained MDS when it does better (tried
/// from eight areas on).
fn best_initial_layout(
    areas: &[Area],
    random: &mut Random,
    work: &Work,
) -> Result<Solution, LayoutError> {
    let mut initial = greedy_layout(areas, work)?;
    if areas.len() >= 8 {
        let constrained = constrained_mds_layout(areas, random, work)?;
        let constrained_loss = loss(&constrained, areas, work)?;
        let greedy_loss = loss(&initial, areas, work)?;
        if constrained_loss + 1e-8 < greedy_loss {
            initial = constrained;
        }
    }
    Ok(initial)
}

/// `venn`: circles for the sets whose overlaps approach the areas' sizes.
pub fn venn(sets: &[Area], random: &mut Random, work: &Work) -> Result<Solution, LayoutError> {
    let areas = add_missing_areas(sets, work)?;
    let mut circles = best_initial_layout(&areas, random, work)?;
    let setids = circles.keys();
    let mut initial = Vec::with_capacity(setids.len() * 2);
    let mut radii = Vec::with_capacity(setids.len());
    for id in &setids {
        let c = circles.get(id).copied().ok_or_else(undefined_radius)?;
        initial.push(c.x);
        initial.push(c.y);
        radii.push(c.radius);
    }
    let mut failed = None;
    let (positions, _) = nelder_mead(
        &mut |values: &[f64]| {
            let mut current = Solution::default();
            for (i, id) in setids.iter().enumerate() {
                current.set(
                    id,
                    Circle {
                        x: values[2 * i],
                        y: values[2 * i + 1],
                        radius: radii[i],
                    },
                );
            }
            match loss(&current, &areas, work) {
                Ok(v) => v,
                Err(e) => {
                    failed.get_or_insert(e);
                    f64::NAN
                }
            }
        },
        &initial,
        NelderMead {
            max_iterations: 500,
            min_error_delta: None,
        },
        work,
    );
    if let Some(e) = failed {
        return Err(e);
    }
    for (i, id) in setids.iter().enumerate() {
        if let Some(c) = circles.get_mut(id) {
            c.x = positions[2 * i];
            c.y = positions[2 * i + 1];
        }
    }
    if work.exhausted() {
        return Err(LayoutError::TooMuchWork);
    }
    Ok(circles)
}

/// A circle with its set, as `fromObjectNotation` hands them out.
#[derive(Debug, Clone)]
struct Named {
    id: String,
    c: Circle,
}

fn from_object(solution: &Solution) -> Vec<Named> {
    solution
        .keys()
        .into_iter()
        .filter_map(|id| solution.get(&id).map(|&c| Named { id, c }))
        .collect()
}

fn to_object(circles: &[Named]) -> Solution {
    let mut out = Solution::default();
    for n in circles {
        out.set(&n.id, n.c);
    }
    out
}

/// `orientateCircles`: the largest circle at the origin, the second largest at
/// `orientation` from it, and the third below the line through them.
fn orientate(circles: &mut [Named], orientation: f64) {
    sort_js(circles, |a, b| b.c.radius - a.c.radius);
    if let Some(first) = circles.first().map(|n| n.c) {
        for n in circles.iter_mut() {
            n.c.x -= first.x;
            n.c.y -= first.y;
        }
    }
    if circles.len() == 2 {
        let d = distance(at(&circles[0].c), at(&circles[1].c));
        if d < (circles[1].c.radius - circles[0].c.radius).abs() {
            circles[1].c.x = circles[0].c.x + circles[0].c.radius - circles[1].c.radius - 1e-10;
            circles[1].c.y = circles[0].c.y;
        }
    }
    if circles.len() > 1 {
        let rotation = jsmath::atan2(circles[1].c.x, circles[1].c.y) - orientation;
        let (c, s) = (jsmath::cos(rotation), jsmath::sin(rotation));
        for n in circles.iter_mut() {
            let (x, y) = (n.c.x, n.c.y);
            n.c.x = c * x - s * y;
            n.c.y = s * x + c * y;
        }
    }
    if circles.len() > 2 {
        let mut angle = jsmath::atan2(circles[2].c.x, circles[2].c.y) - orientation;
        while angle < 0.0 {
            angle += 2.0 * PI;
        }
        while angle > 2.0 * PI {
            angle -= 2.0 * PI;
        }
        if angle > PI {
            let slope = circles[1].c.y / (1e-10 + circles[1].c.x);
            for n in circles.iter_mut() {
                let d = (n.c.x + slope * n.c.y) / (1.0 + slope * slope);
                n.c.x = 2.0 * d - n.c.x;
                n.c.y = 2.0 * d * slope - n.c.y;
            }
        }
    }
}

/// `disjointCluster`: the groups of circles that overlap one another (union-find).
fn disjoint_clusters(circles: &[Named]) -> Vec<Vec<Named>> {
    let n = circles.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(parent: &mut [usize], mut i: usize) -> usize {
        let mut root = i;
        while parent[root] != root {
            root = parent[root];
        }
        while parent[i] != root {
            let next = parent[i];
            parent[i] = root;
            i = next;
        }
        root
    }
    for i in 0..n {
        for j in i + 1..n {
            let max = circles[i].c.radius + circles[j].c.radius;
            if distance(at(&circles[i].c), at(&circles[j].c)) + 1e-10 < max {
                let x = find(&mut parent, j);
                let y = find(&mut parent, i);
                parent[x] = y;
            }
        }
    }
    let mut order: Vec<usize> = Vec::new();
    let mut groups: HashMap<usize, Vec<Named>> = HashMap::new();
    for (i, c) in circles.iter().enumerate() {
        let root = find(&mut parent, i);
        groups
            .entry(root)
            .or_insert_with(|| {
                order.push(root);
                Vec::new()
            })
            .push(c.clone());
    }
    order
        .into_iter()
        .filter_map(|r| groups.remove(&r))
        .collect()
}

/// The ranges a set of circles covers.
#[derive(Debug, Clone, Copy)]
struct Bounds {
    x: (f64, f64),
    y: (f64, f64),
}

fn bounding_box(circles: &[Named]) -> Bounds {
    let range = |f: fn(&Circle) -> f64| {
        let hi = circles.iter().fold(f64::NEG_INFINITY, |acc, n| {
            js_max(acc, f(&n.c) + n.c.radius)
        });
        let lo = circles
            .iter()
            .fold(f64::INFINITY, |acc, n| js_min(acc, f(&n.c) - n.c.radius));
        (lo, hi)
    };
    Bounds {
        x: range(|c| c.x),
        y: range(|c| c.y),
    }
}

/// `normalizeSolution`: each cluster oriented, the largest at the top left and the others
/// in a grid around it.
pub fn normalize_solution(solution: &Solution, orientation: f64) -> Solution {
    let circles = from_object(solution);
    let mut clusters: Vec<(Vec<Named>, f64, Bounds)> = disjoint_clusters(&circles)
        .into_iter()
        .map(|mut cluster| {
            orientate(&mut cluster, orientation);
            let b = bounding_box(&cluster);
            let size = (b.x.1 - b.x.0) * (b.y.1 - b.y.0);
            (cluster, size, b)
        })
        .collect();
    sort_js(&mut clusters, |a, b| b.1 - a.1);
    let mut clusters = clusters.into_iter();
    let Some((mut circles, _, mut bounds)) = clusters.next() else {
        return Solution::default();
    };
    let spacing = (bounds.x.1 - bounds.x.0) / 50.0;
    let rest: Vec<(Vec<Named>, f64, Bounds)> = clusters.collect();
    let add = |circles: &mut Vec<Named>,
               ret: Bounds,
               cluster: Option<&(Vec<Named>, f64, Bounds)>,
               right: bool,
               bottom: bool| {
        let Some((cluster, _, b)) = cluster else {
            return;
        };
        let x_offset = if right {
            ret.x.1 - b.x.0 + spacing
        } else {
            let mut o = ret.x.1 - b.x.1;
            let centreing = (b.x.1 - b.x.0) / 2.0 - (ret.x.1 - ret.x.0) / 2.0;
            if centreing < 0.0 {
                o += centreing;
            }
            o
        };
        let y_offset = if bottom {
            ret.y.1 - b.y.0 + spacing
        } else {
            let mut o = ret.y.1 - b.y.1;
            let centreing = (b.y.1 - b.y.0) / 2.0 - (ret.y.1 - ret.y.0) / 2.0;
            if centreing < 0.0 {
                o += centreing;
            }
            o
        };
        for n in cluster {
            let mut n = n.clone();
            n.c.x += x_offset;
            n.c.y += y_offset;
            circles.push(n);
        }
    };
    let mut index = 0;
    while index < rest.len() {
        add(&mut circles, bounds, rest.get(index), true, false);
        add(&mut circles, bounds, rest.get(index + 1), false, true);
        add(&mut circles, bounds, rest.get(index + 2), true, true);
        index += 3;
        bounds = bounding_box(&circles);
    }
    to_object(&circles)
}

/// `scaleSolution`: scaled to fit `width` by `height` less `padding` around, and centred. A
/// solution with no extent comes back as it is.
pub fn scale_solution(solution: &Solution, width: f64, height: f64, padding: f64) -> Solution {
    let circles = from_object(solution);
    let width = width - 2.0 * padding;
    let height = height - 2.0 * padding;
    let b = bounding_box(&circles);
    if b.x.1 == b.x.0 || b.y.1 == b.y.0 {
        return solution.clone();
    }
    let x_scaling = width / (b.x.1 - b.x.0);
    let y_scaling = height / (b.y.1 - b.y.0);
    let scaling = js_min(y_scaling, x_scaling);
    let x_offset = (width - (b.x.1 - b.x.0) * scaling) / 2.0;
    let y_offset = (height - (b.y.1 - b.y.0) * scaling) / 2.0;
    let scaled: Vec<Named> = circles
        .into_iter()
        .map(|n| Named {
            id: n.id,
            c: Circle {
                radius: scaling * n.c.radius,
                x: padding + x_offset + (n.c.x - b.x.0) * scaling,
                y: padding + y_offset + (n.c.y - b.y.0) * scaling,
            },
        })
        .collect();
    to_object(&scaled)
}

/// `circleMargin`: how far `current` lies inside all of `interior` and outside all of
/// `exterior`.
fn circle_margin(current: Point, interior: &[Circle], exterior: &[Circle], work: &Work) -> f64 {
    work.spend((interior.len() + exterior.len()) as u64);
    let mut margin = interior[0].radius - distance(at(&interior[0]), current);
    for c in &interior[1..] {
        let m = c.radius - distance(at(c), current);
        if m <= margin {
            margin = m;
        }
    }
    for c in exterior {
        let m = distance(at(c), current) - c.radius;
        if m <= margin {
            margin = m;
        }
    }
    margin
}

/// `computeTextCentre`: the point of an area farthest from its edges.
/// `None` where venn.js marks the point `disjoint` (off the chart).
fn text_centre(interior: &[Circle], exterior: &[Circle], work: &Work) -> Option<Point> {
    let mut points = Vec::with_capacity(interior.len() * 5);
    for c in interior {
        points.push(Point { x: c.x, y: c.y });
        points.push(Point {
            x: c.x + c.radius / 2.0,
            y: c.y,
        });
        points.push(Point {
            x: c.x - c.radius / 2.0,
            y: c.y,
        });
        points.push(Point {
            x: c.x,
            y: c.y + c.radius / 2.0,
        });
        points.push(Point {
            x: c.x,
            y: c.y - c.radius / 2.0,
        });
    }
    let mut initial = points[0];
    let mut margin = circle_margin(points[0], interior, exterior, work);
    for &p in &points[1..] {
        let m = circle_margin(p, interior, exterior, work);
        if m >= margin {
            initial = p;
            margin = m;
        }
    }
    let (solution, _) = nelder_mead(
        &mut |p: &[f64]| -circle_margin(Point { x: p[0], y: p[1] }, interior, exterior, work),
        &[initial.x, initial.y],
        NelderMead {
            max_iterations: 500,
            min_error_delta: Some(1e-10),
        },
        work,
    );
    let ret = Point {
        x: solution[0],
        y: solution[1],
    };
    let valid = !interior.iter().any(|c| distance(ret, at(c)) > c.radius)
        && !exterior.iter().any(|c| distance(ret, at(c)) < c.radius);
    if valid {
        return Some(ret);
    }
    if interior.len() == 1 {
        return Some(at(&interior[0]));
    }
    let (_, arcs) = intersection_area(interior, work);
    if arcs.is_empty() {
        return None;
    }
    if arcs.len() == 1 {
        return Some(at(&arcs[0].circle));
    }
    if !exterior.is_empty() {
        return text_centre(interior, &[], work);
    }
    Some(center(&arcs.iter().map(|a| a.p1).collect::<Vec<_>>()))
}

/// `getOverlappingCircles`: for each set, the sets whose circles hold its circle.
fn overlapping(circles: &Solution) -> JsMap<Vec<String>> {
    let mut ret: JsMap<Vec<String>> = JsMap::default();
    let ids = circles.keys();
    for id in &ids {
        ret.set(id, Vec::new());
    }
    for i in 0..ids.len() {
        let Some(&a) = circles.get(&ids[i]) else {
            continue;
        };
        for j in i + 1..ids.len() {
            let Some(&b) = circles.get(&ids[j]) else {
                continue;
            };
            let d = distance(at(&a), at(&b));
            if d + b.radius <= a.radius + 1e-10 {
                if let Some(l) = ret.get_mut(&ids[j]) {
                    l.push(ids[i].clone());
                }
            } else if d + a.radius <= b.radius + 1e-10
                && let Some(l) = ret.get_mut(&ids[i])
            {
                l.push(ids[j].clone());
            }
        }
    }
    ret
}

/// Each area's label point by its sets; `None` where it is off the chart (venn.js's
/// `disjoint`).
pub type Centres = HashMap<Vec<String>, Option<Point>>;

/// `computeTextCentres`: each area's label point, keyed by its sets.
pub fn text_centres(
    circles: &Solution,
    areas: &[Area],
    work: &Work,
) -> Result<Centres, LayoutError> {
    let mut ret = Centres::new();
    let overlapped = overlapping(circles);
    let ids = circles.keys();
    for area in areas {
        if work.exhausted() {
            return Err(LayoutError::TooMuchWork);
        }
        let mut area_ids: JsMap<()> = JsMap::default();
        let mut exclude: JsMap<()> = JsMap::default();
        for set in &area.sets {
            area_ids.set(set, ());
            let Some(overlaps) = overlapped.get(set) else {
                return Err(LayoutError::Thrown(
                    "Cannot read properties of undefined (reading 'length')".to_owned(),
                ));
            };
            for o in overlaps {
                exclude.set(o, ());
            }
        }
        let mut interior = Vec::new();
        let mut exterior = Vec::new();
        for id in &ids {
            let Some(&c) = circles.get(id) else { continue };
            if area_ids.has(id) {
                interior.push(c);
            } else if !exclude.has(id) {
                exterior.push(c);
            }
        }
        if interior.is_empty() {
            return Err(LayoutError::Thrown(
                "Cannot read properties of undefined (reading 'x')".to_owned(),
            ));
        }
        let centre = text_centre(&interior, &exterior, work);
        ret.insert(area.sets.clone(), centre);
    }
    Ok(ret)
}

/// The seed every solve starts from.
pub const SEED: u32 = 0x2f6b_5a1d;

/// What the solve gives: the circles by set id and each area's label point.
#[derive(Debug, Clone, Default)]
pub struct Solved {
    /// The circles, scaled into the box.
    pub circles: Solution,
    /// The label points.
    pub centres: Centres,
}

/// `solveVenn`: lays out `areas` in a `width` by `height` box less `padding` on every side.
/// Every set an overlap names must be one of `areas` with a size above 0; no areas give no
/// circles.
pub fn solve_venn(
    areas: &[Area],
    width: f64,
    height: f64,
    padding: f64,
    work: &Work,
) -> Result<Solved, LayoutError> {
    if areas.is_empty() {
        return Ok(Solved::default());
    }
    let mut random = Random::new(SEED);
    let fitted = venn(areas, &mut random, work)?;
    let solution = normalize_solution(&fitted, PI / 2.0);
    let circles = scale_solution(&solution, width, height, padding);
    let centres = text_centres(&circles, areas, work)?;
    if work.exhausted() {
        return Err(LayoutError::TooMuchWork);
    }
    Ok(Solved { circles, centres })
}

/// The outline of an area: a start point and the arcs from it.
#[derive(Debug, Clone, PartialEq)]
pub struct Outline {
    /// Where the path starts.
    pub start: Point,
    /// The arcs: radius, large-arc flag, sweep flag and end point.
    pub arcs: Vec<(f64, bool, bool, Point)>,
}

/// `intersectionAreaPath`: the outline of the area inside every circle of `circles`; `None`
/// when they have no area in common. A whole circle is two half-circle arcs.
pub fn intersection_area_path(circles: &[Circle], work: &Work) -> Option<Outline> {
    if circles.is_empty() {
        return None;
    }
    let (_, arcs) = intersection_area(circles, work);
    match arcs.as_slice() {
        [] => None,
        [one] => {
            let Circle { x, y, radius: r } = one.circle;
            Some(Outline {
                start: Point { x: x - r, y },
                arcs: vec![
                    (
                        r,
                        true,
                        false,
                        Point {
                            x: x - r + r * 2.0,
                            y,
                        },
                    ),
                    (r, true, false, Point { x: x - r, y }),
                ],
            })
        }
        _ => Some(Outline {
            start: arcs[0].p2,
            arcs: arcs
                .iter()
                .map(|a| (a.circle.radius, a.large, true, a.p1))
                .collect(),
        }),
    }
}
