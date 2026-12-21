// Ported from @mermaid-js/diagram-eventmodeling 13.0.0, `src/layout/detour.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Relations between lanes that would meet a box other than their two (D743, amends D521). v12
//! drew one segment from ⅔ of the source's width to ⅓ of the target's, through whatever lay
//! between; a segment that enters another box, or comes within `RELATION_GAP` of it, is redrawn
//! here, after the lanes are stacked, from vertical and horizontal pieces:
//!
//! - it goes up or down at an x that is `DETOUR_CLEARANCE` clear of every box (and lane label) of
//!   the lanes between its two, and at most `DETOUR_REACH` outside its two boxes: the column;
//! - where the column meets the source's or the target's edge, at least `DETOUR_CLEARANCE` in
//!   from its corners, the relation leaves or enters there; else it leaves (or enters) that edge
//!   as near the column as it can, and runs across the gap between that box's lane and the next;
//! - so a detour is one vertical segment, or one with a jog at one end, or at both; fewer jogs
//!   first, then the shortest run across;
//! - runs that would share a line of a gap take its middle, then `DETOUR_RUN_STEP` away from the
//!   target, then toward it, inside the gap; columns keep `DETOUR_STEP` apart, and a moved end
//!   keeps `DETOUR_STEP` from the other ends on its side of the box.
//!
//! Relations that clear every box keep their segment, and so does one no detour fits. Every
//! lookup reads only the boxes, columns and runs near the relation, so the layout stays linear.

use std::collections::{BTreeMap, HashMap};

use naiad_core::jsnum;

use crate::layout::{BoxLayout, LaneLayout, Point, Rect, RelationLayout, Route, metrics as m};
use crate::self_loop::clip_segment;

/// Whether the segment from `p` to `q` passes through the inside of `r` shrunk by `inset` on
/// each side (a negative `inset` grows it) for more than `min` of its length.
pub fn segment_enters(p: Point, q: Point, r: Rect, inset: f64, min: f64) -> bool {
    let inner = (
        r.x + inset,
        r.y + inset,
        r.x + r.width - inset,
        r.y + r.height - inset,
    );
    clip_segment(
        p,
        Point {
            x: q.x - p.x,
            y: q.y - p.y,
        },
        inner,
    )
    .is_some_and(|(a, b)| b - a > min)
}

/// A vertical segment of a drawn line.
#[derive(Debug, Clone, Copy)]
struct Column {
    x: f64,
    span: (f64, f64),
}

/// A horizontal run across one gap between lanes.
#[derive(Debug, Clone, Copy)]
struct Run {
    gap: usize,
    level: i32,
    span: (f64, f64),
}

/// What the detours have taken so far.
#[derive(Default)]
struct Taken {
    runs: HashMap<(usize, i32), Vec<Run>>,
    columns: HashMap<i64, Vec<Column>>,
    /// The x of the ends on each box side (`2 * box + side`).
    ends: HashMap<usize, Vec<f64>>,
    /// Per arrival side (see [`arrival_side`]), the last segment of each up or down relation
    /// (by its index) that enters it.
    arrivals: BTreeMap<usize, BTreeMap<usize, (Point, Point)>>,
}

/// Everything the detours read.
struct Scene<'a> {
    boxes: &'a [BoxLayout],
    lanes: &'a [LaneLayout],
    /// The box indices of each lane, in x order.
    rows: Vec<Vec<usize>>,
    /// Each lane's topmost box top and lowest box bottom.
    bands: Vec<(f64, f64)>,
    /// Each looped box's loop box.
    loops: HashMap<usize, Rect>,
    taken: Taken,
}

/// One relation's drawn line.
pub struct Line {
    /// The points it is drawn from.
    pub points: Vec<Point>,
    /// No detour fitted, so the first route's segment stands.
    pub no_detour: bool,
}

/// The smallest rectangle holding every point.
fn points_box(points: &[Point]) -> Rect {
    let (mut x0, mut y0) = (f64::INFINITY, f64::INFINITY);
    let (mut x1, mut y1) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in points {
        x0 = jsnum::min(x0, p.x);
        y0 = jsnum::min(y0, p.y);
        x1 = jsnum::max(x1, p.x);
        y1 = jsnum::max(y1, p.y);
    }
    Rect {
        x: x0,
        y: y0,
        width: x1 - x0,
        height: y1 - y0,
    }
}

/// Each relation's line: its first route's, or a detour where that meets another box. Where no
/// detour fits, the first route's, marked.
pub fn detour_routes(
    routes: &[RelationLayout],
    boxes: &[BoxLayout],
    lanes: &[LaneLayout],
) -> Vec<Line> {
    let mut rows: Vec<Vec<usize>> = vec![Vec::new(); lanes.len()];
    let mut bands: Vec<(f64, f64)> = vec![(f64::INFINITY, f64::NEG_INFINITY); lanes.len()];
    for (k, b) in boxes.iter().enumerate() {
        if let Some(row) = rows.get_mut(b.lane) {
            row.push(k);
        }
        if let Some(band) = bands.get_mut(b.lane) {
            band.0 = jsnum::min(band.0, b.rect.y);
            band.1 = jsnum::max(band.1, b.rect.y + b.rect.height);
        }
    }
    let mut loops = HashMap::new();
    for r in routes {
        if r.route == Route::SelfLoop {
            loops.insert(r.source, points_box(&r.points));
        }
    }
    let mut scene = Scene {
        boxes,
        lanes,
        rows,
        bands,
        loops,
        taken: Taken::default(),
    };
    for r in routes {
        add_end(&mut scene, r.source, r.points.first().copied());
        add_end(&mut scene, r.target, r.points.last().copied());
    }
    // Only arrows entering the same side of a target can form a fan.
    for (k, r) in routes.iter().enumerate() {
        if matches!(r.route, Route::Up | Route::Down) {
            arrive(&mut scene, k, r, &r.points);
        }
    }
    routes
        .iter()
        .enumerate()
        .map(|(k, r)| {
            if !matches!(r.route, Route::Up | Route::Down)
                || !meets_another(&scene, r.source, r.target, r.points[0], r.points[1])
            {
                return Line {
                    points: r.points.clone(),
                    no_detour: false,
                };
            }
            reroute(&mut scene, k, r)
        })
        .collect()
}

/// `r`, which meets another box, redrawn: a fan's diagonal where one fits, else a detour.
fn reroute(scene: &mut Scene<'_>, k: usize, r: &RelationLayout) -> Line {
    let fan = scene
        .taken
        .arrivals
        .get(&arrival_side(r))
        .is_some_and(|list| list.len() > 1);
    let points = if fan { fan_detour(scene, k, r) } else { None }.or_else(|| detour(scene, r));
    match points {
        Some(points) => {
            arrive(scene, k, r, &points);
            Line {
                points,
                no_detour: false,
            }
        }
        None => Line {
            points: r.points.clone(),
            no_detour: true,
        },
    }
}

/// The target side an up or down relation enters: `2 × target`, plus 1 for the bottom.
fn arrival_side(r: &RelationLayout) -> usize {
    2 * r.target + usize::from(r.route == Route::Up)
}

/// Record `points`' last segment as the one relation `k` enters its target on.
fn arrive(scene: &mut Scene<'_>, k: usize, r: &RelationLayout, points: &[Point]) {
    let (Some(&a), Some(&b)) = (points.get(points.len().wrapping_sub(2)), points.last()) else {
        return;
    };
    scene
        .taken
        .arrivals
        .entry(arrival_side(r))
        .or_default()
        .insert(k, (a, b));
}

/// Two segments on one line that overlap for more than a point (D659): the other's ends lie
/// within `tol` of this one's line and their spans along it overlap by more than `tol`.
fn share_run(a: Point, b: Point, c: Point, d: Point, tol: f64) -> bool {
    let (ux, uy) = (b.x - a.x, b.y - a.y);
    let length = ux.hypot(uy);
    if length <= tol {
        return false;
    }
    // Both of the other segment's ends on this one's line …
    let off = |p: Point| (ux * (p.y - a.y) - uy * (p.x - a.x)).abs() / length;
    if off(c) > tol || off(d) > tol {
        return false;
    }
    // … and their spans along it overlapping.
    let along = |p: Point| (ux * (p.x - a.x) + uy * (p.y - a.y)) / length;
    let lo = jsnum::max(0.0, jsnum::min(along(c), along(d)));
    let hi = jsnum::min(length, jsnum::max(along(c), along(d)));
    hi - lo > tol
}

/// A horizontal run across a fan cuts through its inner arrows (#9358). Step away from the
/// source row, then go directly to the shared tip. Keep the ordinary detour when the diagonal
/// would graze a box, run along another arrow into the same side, or there is another lane to
/// cross (D743).
fn fan_detour(scene: &mut Scene<'_>, k: usize, r: &RelationLayout) -> Option<Vec<Point>> {
    let s = scene.boxes[r.source].lane;
    let t = scene.boxes[r.target].lane;
    if s.abs_diff(t) != 1 {
        return None;
    }
    let from = r.points[0];
    let to = r.points[1];
    if (to.y - from.y).abs() <= m::DETOUR_CLEARANCE {
        return None;
    }
    let step = (to.y - from.y).signum() * m::DETOUR_CLEARANCE;
    let bend = Point {
        x: from.x,
        y: from.y + step,
    };
    let points = vec![from, bend, to];
    if !verticals_free(scene, &points, &[from.x])
        || meets_another(scene, r.source, r.target, bend, to)
    {
        return None;
    }
    // Diagonals from stepped sources can line up on the tip; one would hide the other (D659).
    let side = arrival_side(r);
    if let Some(list) = scene.taken.arrivals.get(&side) {
        for (&other, &(c, d)) in list {
            if other != k && share_run(bend, to, c, d, m::RELATION_GAP) {
                return None;
            }
        }
    }
    take(scene, r, &[], &points);
    Some(points)
}

/// 0 for an end on a box's top edge, 1 on its bottom; `None` for any other.
fn side_of(box_: Rect, y: f64) -> Option<usize> {
    if y == box_.y {
        return Some(0);
    }
    (y == box_.y + box_.height).then_some(1)
}

fn end_key(scene: &Scene<'_>, k: usize, y: f64) -> Option<usize> {
    let box_ = scene.boxes.get(k)?.rect;
    side_of(box_, y).map(|side| 2 * k + side)
}

fn add_end(scene: &mut Scene<'_>, k: usize, p: Option<Point>) {
    if let Some(p) = p
        && let Some(key) = end_key(scene, k, p.y)
    {
        scene.taken.ends.entry(key).or_default().push(p.x);
    }
}

/// Whether `test` holds for a box of lane `lane` that reaches into `lo` to `hi` widened by `pad`
/// on each side; boxes are tried in x order and the first that passes stops the search.
fn some_in_row(
    scene: &Scene<'_>,
    lane: usize,
    (lo, hi): (f64, f64),
    pad: f64,
    mut test: impl FnMut(usize) -> bool,
) -> bool {
    let empty = Vec::new();
    let row = scene.rows.get(lane).unwrap_or(&empty);
    let right = |k: usize| {
        let b = scene.boxes[k].rect;
        b.x + b.width + pad
    };
    let mut a = 0usize;
    let mut b = row.len();
    while a < b {
        let mid = (a + b) / 2;
        if right(row[mid]) < lo {
            a = mid + 1;
        } else {
            b = mid;
        }
    }
    for &k in &row[a..] {
        if scene.boxes[k].rect.x - pad > hi {
            return false;
        }
        if test(k) {
            return true;
        }
    }
    false
}

/// Whether the segment from `p` to `q` comes within `RELATION_GAP` of a box other than its
/// two (`source` and `target`).
fn meets_another(scene: &Scene<'_>, source: usize, target: usize, p: Point, q: Point) -> bool {
    let s = &scene.boxes[source];
    let t = &scene.boxes[target];
    let gap = m::RELATION_GAP;
    for lane in s.lane.min(t.lane)..=s.lane.max(t.lane) {
        let (top, bottom) = scene.bands[lane];
        let Some(xs) = xs_within(p, q, (top - gap, bottom + gap)) else {
            continue;
        };
        let meets = |k: usize| {
            k != source && k != target && segment_enters(p, q, scene.boxes[k].rect, -gap, 0.0)
        };
        if some_in_row(scene, lane, xs, gap, meets) {
            return true;
        }
    }
    false
}

/// The x the segment from `p` to `q` takes while its y is within `ys`; none if it never is.
fn xs_within(p: Point, q: Point, (lo, hi): (f64, f64)) -> Option<(f64, f64)> {
    let dy = q.y - p.y;
    if dy == 0.0 {
        if p.y < lo || p.y > hi {
            return None;
        }
        return Some((jsnum::min(p.x, q.x), jsnum::max(p.x, q.x)));
    }
    let ta = jsnum::max(0.0, jsnum::min((lo - p.y) / dy, (hi - p.y) / dy));
    let tb = jsnum::min(1.0, jsnum::max((lo - p.y) / dy, (hi - p.y) / dy));
    if ta > tb {
        return None;
    }
    let xa = p.x + (q.x - p.x) * ta;
    let xb = p.x + (q.x - p.x) * tb;
    Some((jsnum::min(xa, xb), jsnum::max(xa, xb)))
}

/// A detour's shape: where it jogs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    Column,
    JogAtTarget,
    JogAtSource,
    Jogs,
}

const SHAPES: [Shape; 4] = [
    Shape::Column,
    Shape::JogAtTarget,
    Shape::JogAtSource,
    Shape::Jogs,
];

/// One candidate column.
struct Candidate {
    shape: Shape,
    x: f64,
    cost: f64,
}

/// The detour with the fewest jogs and the shortest run across that fits; none if none does.
fn detour(scene: &mut Scene<'_>, r: &RelationLayout) -> Option<Vec<Point>> {
    let s = scene.boxes[r.source].rect;
    let t = scene.boxes[r.target].rect;
    let from = r.points[0];
    let to = r.points[1];
    let ys = (jsnum::min(from.y, to.y), jsnum::max(from.y, to.y));
    let free: Vec<(f64, f64)> = reach_of(s, t)
        .into_iter()
        .flat_map(|reach| free_spans(scene, r, reach, ys))
        .collect();
    for c in candidates(&free, inner(s), inner(t), from.x, to.x) {
        if let Some(placed) = place(scene, r, &c) {
            return Some(placed);
        }
    }
    None
}

/// Where a column may run: within `DETOUR_REACH` of the source or of the target, one span when
/// the two meet.
fn reach_of(s: Rect, t: Rect) -> Vec<(f64, f64)> {
    let around = |b: Rect| (b.x - m::DETOUR_REACH, b.x + b.width + m::DETOUR_REACH);
    let mut both = [around(s), around(t)];
    both.sort_by(|u, v| u.0.partial_cmp(&v.0).unwrap_or(std::cmp::Ordering::Equal));
    let [a, b] = both;
    if a.1 >= b.0 {
        vec![(a.0, jsnum::max(a.1, b.1))]
    } else {
        vec![a, b]
    }
}

/// Where a column may meet a box's edge: `DETOUR_CLEARANCE` in from its corners.
fn inner(b: Rect) -> (f64, f64) {
    (
        b.x + m::DETOUR_CLEARANCE,
        b.x + b.width - m::DETOUR_CLEARANCE,
    )
}

fn meet(a: Option<(f64, f64)>, b: (f64, f64)) -> Option<(f64, f64)> {
    let a = a?;
    let lo = jsnum::max(a.0, b.0);
    let hi = jsnum::min(a.1, b.1);
    (lo <= hi).then_some((lo, hi))
}

fn clamp_to(v: f64, (lo, hi): (f64, f64)) -> f64 {
    jsnum::max(lo, jsnum::min(hi, v))
}

/// For each free span, the best x of each shape there, ordered by jogs, then length across.
fn candidates(
    free: &[(f64, f64)],
    source: (f64, f64),
    target: (f64, f64),
    from_x: f64,
    to_x: f64,
) -> Vec<Candidate> {
    let mid = (from_x + to_x) / 2.0;
    let mut out = Vec::new();
    for &span in free {
        for shape in SHAPES {
            let (within, aim) = match shape {
                Shape::Column => (meet(meet(Some(span), source), target), mid),
                Shape::JogAtTarget => (meet(Some(span), source), to_x),
                Shape::JogAtSource => (meet(Some(span), target), from_x),
                Shape::Jogs => (Some(span), mid),
            };
            let Some(within) = within else { continue };
            let x = clamp_to(aim, within);
            out.push(Candidate {
                shape,
                x,
                cost: (x - from_x).abs() + (x - to_x).abs(),
            });
        }
    }
    let rank = |c: &Candidate| SHAPES.iter().position(|s| *s == c.shape).unwrap_or(0);
    out.sort_by(|a, b| {
        rank(a).cmp(&rank(b)).then(
            a.cost
                .partial_cmp(&b.cost)
                .unwrap_or(std::cmp::Ordering::Equal),
        )
    });
    out
}

/// The x of `reach` where a column may run between the two boxes' lanes: clear of every box and
/// lane label of the lanes between, and of the columns already taken over `ys`.
fn free_spans(
    scene: &Scene<'_>,
    r: &RelationLayout,
    reach: (f64, f64),
    ys: (f64, f64),
) -> Vec<(f64, f64)> {
    let s_lane = scene.boxes[r.source].lane;
    let t_lane = scene.boxes[r.target].lane;
    let mut blocked: Vec<(f64, f64)> = Vec::new();
    let c = m::DETOUR_CLEARANCE;
    for lane in (s_lane.min(t_lane) + 1)..s_lane.max(t_lane) {
        let mut found: Vec<Rect> = Vec::new();
        some_in_row(scene, lane, reach, c, |k| {
            found.push(scene.boxes[k].rect);
            false
        });
        for b in found {
            blocked.push((b.x - c, b.x + b.width + c));
        }
        if let Some(l) = scene.lanes.get(lane) {
            let label = label_rect(l);
            blocked.push((label.x - c, label.x + label.width + c));
        }
    }
    let step = m::DETOUR_STEP;
    for col in columns_near(scene, (reach.0 - step, reach.1 + step)) {
        if col.span.0 < ys.1 && ys.0 < col.span.1 {
            blocked.push((col.x - step, col.x + step));
        }
    }
    complement(&mut blocked, reach)
}

/// A lane label's box, as the layout placed it.
fn label_rect(l: &LaneLayout) -> Rect {
    Rect {
        x: l.label.rect.x,
        y: l.label.rect.y,
        width: l.label.rect.width,
        height: l.label.rect.height,
    }
}

/// The x of `within` outside every span of `blocked` (their insides), as closed spans.
fn complement(blocked: &mut [(f64, f64)], (from, to): (f64, f64)) -> Vec<(f64, f64)> {
    blocked.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut out = Vec::new();
    let mut x = from;
    for &(a, b) in blocked.iter() {
        if a > x {
            out.push((x, jsnum::min(a, to)));
        }
        x = jsnum::max(x, b);
        if x > to {
            return out;
        }
    }
    out.push((x, to));
    out
}

fn cell_of(x: f64) -> i64 {
    let c = (x / m::BOX_MIN_WIDTH).floor();
    if c.is_finite() {
        c.clamp(i64::MIN as f64, i64::MAX as f64) as i64
    } else if c < 0.0 {
        i64::MIN
    } else {
        i64::MAX
    }
}

/// The columns taken whose x lies within `lo` to `hi`, or in the cells it meets.
fn columns_near(scene: &Scene<'_>, (lo, hi): (f64, f64)) -> Vec<Column> {
    let mut out = Vec::new();
    let (a, b) = (cell_of(lo), cell_of(hi));
    let mut c = a;
    while c <= b {
        if let Some(list) = scene.taken.columns.get(&c) {
            out.extend(list.iter().copied());
        }
        if c == i64::MAX {
            break;
        }
        c += 1;
    }
    out
}

/// The gaps a relation's runs may use, next to the source's lane and the target's.
struct Gaps {
    source: usize,
    target: usize,
    away: f64,
}

fn gaps_of(s_lane: usize, t_lane: usize) -> Gaps {
    let up = s_lane > t_lane;
    Gaps {
        source: if up { s_lane - 1 } else { s_lane },
        target: if up { t_lane } else { t_lane - 1 },
        away: if up { 1.0 } else { -1.0 },
    }
}

/// The middle of the gap below lane `k`: `LANE_GAP / 2` below it.
fn gap_middle(scene: &Scene<'_>, k: usize) -> f64 {
    let lane = &scene.lanes[k];
    lane.rect.y + lane.rect.height + m::LANE_GAP / 2.0
}

/// The candidate's line, with its runs placed and taken, or none if a run or an end does not fit.
fn place(scene: &mut Scene<'_>, r: &RelationLayout, c: &Candidate) -> Option<Vec<Point>> {
    let s_lane = scene.boxes[r.source].lane;
    let t_lane = scene.boxes[r.target].lane;
    let from = r.points[0];
    let to = r.points[1];
    let start = if matches!(c.shape, Shape::Column | Shape::JogAtTarget) {
        c.x
    } else {
        toward(scene, r.source, from, c.x)
    };
    let end = if matches!(c.shape, Shape::Column | Shape::JogAtSource) {
        c.x
    } else {
        toward(scene, r.target, to, c.x)
    };
    if !end_fits(scene, r.source, from, start) || !end_fits(scene, r.target, to, end) {
        return None;
    }
    let gaps = gaps_of(s_lane, t_lane);
    let mut runs: Vec<Run> = Vec::new();
    let mut points = vec![Point {
        x: start,
        y: from.y,
    }];
    for (gap, a, b) in [(gaps.source, start, c.x), (gaps.target, c.x, end)] {
        if a == b {
            continue;
        }
        let run = free_run(scene, gap, (jsnum::min(a, b), jsnum::max(a, b)), &runs)?;
        runs.push(run);
        let y = gap_middle(scene, gap) + gaps.away * f64::from(run.level) * m::DETOUR_RUN_STEP;
        points.push(Point { x: a, y });
        points.push(Point { x: b, y });
    }
    points.push(Point { x: end, y: to.y });
    if !verticals_free(scene, &points, &[from.x, to.x]) {
        return None;
    }
    take(scene, r, &runs, &points);
    Some(points)
}

/// The line's vertical segments.
fn verticals(points: &[Point]) -> Vec<Column> {
    let mut out = Vec::new();
    for k in 1..points.len() {
        let p = points[k - 1];
        let q = points[k];
        if p.x == q.x && p.y != q.y {
            out.push(Column {
                x: p.x,
                span: (jsnum::min(p.y, q.y), jsnum::max(p.y, q.y)),
            });
        }
    }
    out
}

/// No vertical segment of the line comes within a step of a column already taken beside it; a
/// leg at an anchor the relation kept (spread a little less apart, D743) only may not lie on one.
fn verticals_free(scene: &Scene<'_>, points: &[Point], kept: &[f64]) -> bool {
    verticals(points).into_iter().all(|col| {
        let beside = |c: &Column| {
            if kept.contains(&col.x) {
                c.x != col.x
            } else {
                (c.x - col.x).abs() >= m::DETOUR_STEP
            }
        };
        columns_near(scene, (col.x - m::DETOUR_STEP, col.x + m::DETOUR_STEP))
            .iter()
            .all(|c| beside(c) || c.span.1 <= col.span.0 || col.span.1 <= c.span.0)
    })
}

/// Off the middle of a gap, in run steps: the middle, one away from the target, one toward it;
/// only those that keep `DETOUR_RUN_MARGIN` from the lanes on both sides.
fn levels() -> Vec<i32> {
    [0i32, 1, -1]
        .into_iter()
        .filter(|level| {
            f64::from(level.abs()) * m::DETOUR_RUN_STEP <= m::LANE_GAP / 2.0 - m::DETOUR_RUN_MARGIN
        })
        .collect()
}

/// The first level of the gap where the span keeps a step from every run there, and from `own`.
fn free_run(scene: &Scene<'_>, gap: usize, span: (f64, f64), own: &[Run]) -> Option<Run> {
    let apart =
        |o: &Run| o.span.1 + m::DETOUR_STEP <= span.0 || span.1 + m::DETOUR_STEP <= o.span.0;
    for level in levels() {
        if own
            .iter()
            .any(|o| o.gap == gap && o.level == level && !apart(o))
        {
            continue;
        }
        let empty = Vec::new();
        let list = scene.taken.runs.get(&(gap, level)).unwrap_or(&empty);
        let i = first_run_after(list, span.0);
        let before = i.checked_sub(1).and_then(|j| list.get(j));
        let after = list.get(i);
        if before.is_none_or(&apart) && after.is_none_or(&apart) {
            return Some(Run { gap, level, span });
        }
    }
    None
}

/// The first run of `list` (in x order) that starts at `x` or later.
fn first_run_after(list: &[Run], x: f64) -> usize {
    let mut a = 0usize;
    let mut b = list.len();
    while a < b {
        let mid = (a + b) / 2;
        if list[mid].span.0 < x {
            a = mid + 1;
        } else {
            b = mid;
        }
    }
    a
}

/// Where a relation that jogs leaves (or enters) its box: as near the column as the box's edge
/// allows, so the run across stays short and passes no other end of the box; at its anchor when
/// that place is too near another end.
fn toward(scene: &Scene<'_>, k: usize, at: Point, x: f64) -> f64 {
    let near = clamp_to(x, inner(scene.boxes[k].rect));
    if end_fits(scene, k, at, near) {
        near
    } else {
        at.x
    }
}

/// Whether `x` on box `k`'s edge at `y` lies inside (or within a step of) its self loop.
fn in_loop(scene: &Scene<'_>, k: usize, y: f64, x: f64) -> bool {
    let Some(loop_) = scene.loops.get(&k) else {
        return false;
    };
    if y != loop_.y {
        return false;
    }
    x > loop_.x - m::DETOUR_STEP && x < loop_.x + loop_.width + m::DETOUR_STEP
}

/// A moved end keeps `DETOUR_STEP` from the other ends and any self loop on its side of the box.
fn end_fits(scene: &Scene<'_>, k: usize, was: Point, x: f64) -> bool {
    if x == was.x {
        return true;
    }
    if in_loop(scene, k, was.y, x) {
        return false;
    }
    let empty = Vec::new();
    let others = end_key(scene, k, was.y)
        .and_then(|key| scene.taken.ends.get(&key))
        .unwrap_or(&empty);
    let mut own = false;
    for &o in others {
        if !own && o == was.x {
            own = true;
            continue;
        }
        if (o - x).abs() < m::DETOUR_STEP {
            return false;
        }
    }
    true
}

/// Records the detour's runs, its vertical segments, and its moved ends.
fn take(scene: &mut Scene<'_>, r: &RelationLayout, runs: &[Run], points: &[Point]) {
    for run in runs {
        let list = scene.taken.runs.entry((run.gap, run.level)).or_default();
        let i = first_run_after(list, run.span.0);
        list.insert(i, *run);
    }
    for col in verticals(points) {
        scene
            .taken
            .columns
            .entry(cell_of(col.x))
            .or_default()
            .push(col);
    }
    move_end(scene, r.source, r.points[0], points[0]);
    move_end(scene, r.target, r.points[1], points[points.len() - 1]);
}

fn move_end(scene: &mut Scene<'_>, k: usize, was: Point, now: Point) {
    let Some(key) = end_key(scene, k, was.y) else {
        return;
    };
    if let Some(list) = scene.taken.ends.get_mut(&key)
        && let Some(i) = list.iter().position(|&x| x == was.x)
    {
        list[i] = now.x;
    }
}
