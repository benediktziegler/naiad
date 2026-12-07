// Ported from @mermaid-js/diagram-xychart 13.0.0-beta.5, `src/layout/clear.ts`, with the
// Liang–Barsky clip of `@mermaid-js/shared/src/layout/segment-clip.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Collision avoidance for bar data labels and line point labels (#1374): keeps labels clear of
//! line segments, point labels, and one another. A label whose default position is already clear
//! stays untouched. Uses a bounded 1D spatial grid along the category axis so the layout stays
//! linear on large or densely packed charts. All lengths come from the chart's metrics.

use std::collections::{HashMap, HashSet};

use naiad_core::jsnum;

use crate::layout::metrics::{
    DATA_LABEL_MARGIN, LABEL_CLEARANCE, LABEL_GRID_CELL_CAP, LABEL_GRID_MAX_SPAN,
    LABEL_GRID_MIN_CELL, LABEL_MAX_NUDGE_STEPS, LABEL_NUDGE_STEP, POINT_LABEL_OFFSET,
    POINT_LABEL_STEP,
};
use crate::layout::{Anchor, Bar, Baseline, Measured, Point, Rect, Segment, XyText, place};

/// A line segment a label keeps clear of: the stroke's half width, and the points it joins.
#[derive(Debug, Clone, Copy)]
pub struct LineObstacle {
    /// The segment.
    pub segment: Segment,
    /// Half the stroke's width.
    pub half_stroke: f64,
    /// Its first point.
    pub a: Point,
    /// Its second point.
    pub b: Point,
}

/// The line segments (and isolated single-point dots) of a plot's possibly gapped points.
pub fn line_obstacles(all: &[Option<Point>], stroke_width: f64) -> Vec<LineObstacle> {
    let half_stroke = stroke_width / 2.0;
    let mut out = Vec::new();
    for i in 0..all.len() {
        let Some(cur) = all[i] else { continue };
        if let Some(next) = all.get(i + 1).copied().flatten() {
            out.push(LineObstacle {
                segment: Segment {
                    x1: cur.x,
                    y1: cur.y,
                    x2: next.x,
                    y2: next.y,
                },
                half_stroke,
                a: cur,
                b: next,
            });
        } else if i == 0 || all[i - 1].is_none() {
            out.push(LineObstacle {
                segment: Segment {
                    x1: cur.x,
                    y1: cur.y,
                    x2: cur.x,
                    y2: cur.y,
                },
                half_stroke,
                a: cur,
                b: cur,
            });
        }
    }
    out
}

/// Whether `a` and `b` overlap when inflated by `gap` (0 for strict interior intersection).
fn boxes_overlap(a: Rect, b: Rect, gap: f64) -> bool {
    a.x - gap < b.x + b.width
        && a.x + a.width + gap > b.x
        && a.y - gap < b.y + b.height
        && a.y + a.height + gap > b.y
}

/// Whether `inner` fits within `outer` on both axes.
fn fits_within(inner: Rect, outer: Rect) -> bool {
    inner.x >= outer.x
        && inner.x + inner.width <= outer.x + outer.width
        && inner.y >= outer.y
        && inner.y + inner.height <= outer.y + outer.height
}

/// The part of the segment from `p` by `d` that lies in the closed box, as `(enter, leave)`,
/// fractions of `d`; `None` when the segment misses the box (Liang–Barsky).
fn clip_segment(p: Point, d: Point, box_: (f64, f64, f64, f64)) -> Option<(f64, f64)> {
    let (x0, y0, x1, y1) = box_;
    let mut enter = 0.0f64;
    let mut leave = 1.0f64;
    for (d, room) in [
        (-d.x, p.x - x0),
        (d.x, x1 - p.x),
        (-d.y, p.y - y0),
        (d.y, y1 - p.y),
    ] {
        if d == 0.0 {
            if room < 0.0 {
                return None;
            }
        } else if d < 0.0 {
            enter = jsnum::max(enter, room / d);
        } else {
            leave = jsnum::min(leave, room / d);
        }
    }
    (enter <= leave).then_some((enter, leave))
}

/// Whether segment `s` intersects `r` inflated by `pad` on every side.
fn segment_hits_rect(s: Segment, r: Rect, pad: f64) -> bool {
    clip_segment(
        Point { x: s.x1, y: s.y1 },
        Point {
            x: s.x2 - s.x1,
            y: s.y2 - s.y1,
        },
        (
            r.x - pad,
            r.y - pad,
            r.x + r.width + pad,
            r.y + r.height + pad,
        ),
    )
    .is_some()
}

fn same_point(a: Point, b: Point) -> bool {
    a.x == b.x && a.y == b.y
}

/// The bounding box of a line obstacle inflated by its clearance.
fn line_bounds(l: &LineObstacle) -> Rect {
    let pad = l.half_stroke + LABEL_CLEARANCE;
    let x0 = jsnum::min(l.segment.x1, l.segment.x2) - pad;
    let y0 = jsnum::min(l.segment.y1, l.segment.y2) - pad;
    let x1 = jsnum::max(l.segment.x1, l.segment.x2) + pad;
    let y1 = jsnum::max(l.segment.y1, l.segment.y2) + pad;
    Rect {
        x: x0,
        y: y0,
        width: x1 - x0,
        height: y1 - y0,
    }
}

/// A bounded 1D spatial grid along the category axis (`x` when vertical, `y` when horizontal).
/// Each bucket holds at most `LABEL_GRID_CELL_CAP` items, and an item spanning more than
/// `LABEL_GRID_MAX_SPAN` buckets goes to an overflow list, so adding and asking stay constant.
pub struct ObstacleGrid<T> {
    horizontal: bool,
    start: f64,
    cell: f64,
    buckets: HashMap<i64, Vec<usize>>,
    overflow: Vec<usize>,
    items: Vec<T>,
}

impl<T> ObstacleGrid<T> {
    /// A grid over `plot`, sized for `expected_items`.
    pub fn new(plot: Rect, horizontal: bool, expected_items: usize) -> Self {
        let span = if horizontal { plot.height } else { plot.width };
        Self {
            horizontal,
            start: if horizontal { plot.y } else { plot.x },
            cell: jsnum::max(LABEL_GRID_MIN_CELL, span / expected_items.max(1) as f64),
            buckets: HashMap::new(),
            overflow: Vec::new(),
            items: Vec::new(),
        }
    }

    fn range(&self, r: Rect, pad: f64) -> (i64, i64) {
        let (lo, size) = if self.horizontal {
            (r.y, r.height)
        } else {
            (r.x, r.width)
        };
        let cell = |v: f64| {
            let c = ((v - self.start) / self.cell).floor();
            if c.is_finite() {
                c.clamp(i64::MIN as f64, i64::MAX as f64) as i64
            } else if c < 0.0 {
                i64::MIN
            } else {
                i64::MAX
            }
        };
        (cell(lo - pad), cell(lo + size + pad))
    }

    /// Adds `item`, covering `box_`.
    pub fn add(&mut self, item: T, box_: Rect) {
        let (c0, c1) = self.range(box_, 0.0);
        let index = self.items.len();
        self.items.push(item);
        if c1.saturating_sub(c0).saturating_add(1) > LABEL_GRID_MAX_SPAN {
            if self.overflow.len() < LABEL_GRID_CELL_CAP {
                self.overflow.push(index);
            }
            return;
        }
        for c in c0..=c1 {
            let bucket = self.buckets.entry(c).or_default();
            if bucket.len() < LABEL_GRID_CELL_CAP {
                bucket.push(index);
            }
        }
    }

    /// The items that may cover `box_` inflated by `pad`.
    pub fn query(&self, box_: Rect, pad: f64) -> Vec<&T> {
        let mut seen: HashSet<usize> = self.overflow.iter().copied().collect();
        let (c0, c1) = self.range(box_, pad);
        let limit = c1.min(c0.saturating_add(LABEL_GRID_MAX_SPAN));
        for c in c0..=limit {
            if let Some(bucket) = self.buckets.get(&c) {
                seen.extend(bucket.iter().copied());
            }
        }
        let mut out: Vec<usize> = seen.into_iter().collect();
        out.sort_unstable();
        out.into_iter().map(|i| &self.items[i]).collect()
    }
}

/// A spatial index over line segments and label boxes.
pub struct CollisionIndex {
    lines: ObstacleGrid<LineObstacle>,
    boxes: ObstacleGrid<Rect>,
    has_lines: bool,
    has_boxes: bool,
}

impl CollisionIndex {
    /// An index over `plot` holding `line_list`, sized for `expected_boxes` label boxes.
    pub fn new(
        plot: Rect,
        horizontal: bool,
        line_list: &[LineObstacle],
        expected_boxes: usize,
    ) -> Self {
        let mut lines = ObstacleGrid::new(plot, horizontal, line_list.len());
        for l in line_list {
            lines.add(*l, line_bounds(l));
        }
        Self {
            lines,
            boxes: ObstacleGrid::new(plot, horizontal, expected_boxes),
            has_lines: !line_list.is_empty(),
            has_boxes: false,
        }
    }

    /// Takes `box_` as occupied.
    pub fn add_box(&mut self, box_: Rect) {
        self.boxes.add(box_, box_);
        self.has_boxes = true;
    }
}

/// How many obstacles a box hits: those of other points, and those of its own point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Score {
    primary: usize,
    incident: usize,
}

/// The hits of `box_` against the line obstacles in `index`.
fn line_hits(index: &CollisionIndex, box_: Rect, own_point: Option<Point>) -> Score {
    if !index.has_lines {
        return Score {
            primary: 0,
            incident: 0,
        };
    }
    let mut primary = 0;
    let mut incident = 0;
    for l in index.lines.query(box_, LABEL_CLEARANCE) {
        let is_own = own_point.is_some_and(|p| same_point(l.a, p) || same_point(l.b, p));
        let pad = if is_own {
            l.half_stroke
        } else {
            l.half_stroke + LABEL_CLEARANCE
        };
        if !segment_hits_rect(l.segment, box_, pad) {
            continue;
        }
        if is_own {
            incident += 1;
        } else {
            primary += 1;
        }
    }
    Score { primary, incident }
}

/// The hits of `box_` against the occupied label boxes in `index`.
fn box_hits(index: &CollisionIndex, box_: Rect) -> usize {
    if !index.has_boxes {
        return 0;
    }
    index
        .boxes
        .query(box_, LABEL_CLEARANCE)
        .into_iter()
        .filter(|b| boxes_overlap(box_, **b, LABEL_CLEARANCE))
        .count()
}

/// The combined obstacle score of `box_`.
fn score_box(index: &CollisionIndex, box_: Rect, own_point: Option<Point>) -> Score {
    let lh = line_hits(index, box_, own_point);
    Score {
        primary: lh.primary + box_hits(index, box_),
        incident: lh.incident,
    }
}

/// One bar data label to place.
pub struct BarLabelInput<'a> {
    /// The measured text.
    pub measured: Measured,
    /// Its bar.
    pub bar: Rect,
    /// A horizontal chart.
    pub horizontal: bool,
    /// Its value tip is at the bar's other end (a bar growing away from zero).
    pub tip_reversed: bool,
    /// `showDataLabelOutsideBar`.
    pub prefer_outside: bool,
    /// The label is too small for its bar, so it goes outside.
    pub force_outside: bool,
    /// The plot box.
    pub plot: Rect,
    /// The labels and lines placed so far.
    pub index: &'a CollisionIndex,
    /// The bars of the plots drawn after this one.
    pub later_bars: Option<&'a ObstacleGrid<Rect>>,
}

fn place_horizontal_bar_label(
    m: &Measured,
    bar: Rect,
    tip_reversed: bool,
    offset: f64,
    outside: bool,
) -> XyText {
    let y = bar.y + bar.height / 2.0;
    let dir = if outside { 1.0 } else { -1.0 };
    if tip_reversed {
        return place(
            m,
            Point {
                x: bar.x - dir * offset,
                y,
            },
            if outside { Anchor::End } else { Anchor::Start },
            Baseline::Middle,
            0.0,
        );
    }
    place(
        m,
        Point {
            x: bar.x + bar.width + dir * offset,
            y,
        },
        if outside { Anchor::Start } else { Anchor::End },
        Baseline::Middle,
        0.0,
    )
}

fn place_vertical_bar_label(
    m: &Measured,
    bar: Rect,
    tip_reversed: bool,
    offset: f64,
    outside: bool,
) -> XyText {
    let x = bar.x + bar.width / 2.0;
    let dir = if outside { 1.0 } else { -1.0 };
    if tip_reversed {
        let y = bar.y + bar.height + dir * offset;
        return place(
            m,
            Point { x, y },
            Anchor::Middle,
            if outside {
                Baseline::Hanging
            } else {
                Baseline::Alphabetic
            },
            0.0,
        );
    }
    let y = bar.y - dir * offset;
    place(
        m,
        Point { x, y },
        Anchor::Middle,
        if outside {
            Baseline::Alphabetic
        } else {
            Baseline::Hanging
        },
        0.0,
    )
}

/// A bar data label at `offset` from its bar's value tip, inside or outside.
fn place_bar_label(
    spec: &BarLabelInput<'_>,
    offset: f64,
    outside: bool,
    mark_outside: Option<bool>,
) -> XyText {
    let mut placed = if spec.horizontal {
        place_horizontal_bar_label(&spec.measured, spec.bar, spec.tip_reversed, offset, outside)
    } else {
        place_vertical_bar_label(&spec.measured, spec.bar, spec.tip_reversed, offset, outside)
    };
    if mark_outside.is_some() {
        placed.outside = mark_outside;
    }
    placed
}

/// The candidates inside the bar, moving away from its value tip in bounded steps.
fn inside_bar_candidates(
    spec: &BarLabelInput<'_>,
    start_offset: f64,
    mark_outside: Option<bool>,
) -> Vec<XyText> {
    let span = if spec.horizontal {
        spec.bar.width
    } else {
        spec.bar.height
    };
    let step = jsnum::max(
        LABEL_NUDGE_STEP,
        (span - start_offset) / LABEL_MAX_NUDGE_STEPS,
    );
    let mut out = Vec::new();
    let mut off = start_offset;
    while off <= span {
        let c = place_bar_label(spec, off, false, mark_outside);
        if fits_within(c.bbox, spec.bar) {
            out.push(c);
        }
        off += step;
    }
    out
}

/// The candidates outside the bar's tip that stay inside the plot.
fn outside_bar_candidates(
    spec: &BarLabelInput<'_>,
    start_offset: f64,
    mark_outside: Option<bool>,
) -> Vec<XyText> {
    let mut out = Vec::new();
    for off in [
        start_offset,
        start_offset + LABEL_NUDGE_STEP,
        start_offset + 2.0 * LABEL_NUDGE_STEP,
    ] {
        let c = place_bar_label(spec, off, true, mark_outside);
        if fits_within(c.bbox, spec.plot) {
            out.push(c);
        }
    }
    out
}

fn covered_by(box_: Rect, later_bars: Option<&ObstacleGrid<Rect>>) -> bool {
    later_bars.is_some_and(|bars| {
        bars.query(box_, 0.0)
            .into_iter()
            .any(|b| boxes_overlap(box_, *b, 0.0))
    })
}

/// The first uncovered placement of `candidates` with no hit, with the best fallback tracked.
struct Found {
    clear: Option<XyText>,
    covered_clear: Option<XyText>,
    best: XyText,
    best_score: usize,
}

fn scan_bar_candidates(
    candidates: Vec<XyText>,
    index: &CollisionIndex,
    later_bars: Option<&ObstacleGrid<Rect>>,
    best: XyText,
    best_score: usize,
) -> Found {
    let mut covered_clear: Option<XyText> = None;
    let mut cur_best = best;
    let mut cur_score = best_score;
    for candidate in candidates {
        let score = score_box(index, candidate.bbox, None).primary;
        if score == 0 {
            if !covered_by(candidate.bbox, later_bars) {
                return Found {
                    clear: Some(candidate),
                    covered_clear,
                    best: cur_best,
                    best_score: cur_score,
                };
            }
            if covered_clear.is_none() {
                covered_clear = Some(candidate);
            }
        } else if score < cur_score {
            cur_best = candidate;
            cur_score = score;
        }
    }
    Found {
        clear: None,
        covered_clear,
        best: cur_best,
        best_score: cur_score,
    }
}

fn outside_fits_plot(box_: Rect, input: &BarLabelInput<'_>) -> bool {
    let plot = input.plot;
    if input.horizontal {
        return if input.tip_reversed {
            box_.x >= plot.x
        } else {
            box_.x + box_.width <= plot.x + plot.width
        };
    }
    if input.tip_reversed {
        box_.y + box_.height <= plot.y + plot.height
    } else {
        box_.y >= plot.y
    }
}

fn place_inside_fallback(input: &BarLabelInput<'_>) -> XyText {
    let def = place_bar_label(input, DATA_LABEL_MARGIN, false, Some(false));
    let def_hits = score_box(input.index, def.bbox, None).primary;
    if def_hits == 0 {
        return def;
    }
    let alts = inside_bar_candidates(input, DATA_LABEL_MARGIN + LABEL_NUDGE_STEP, Some(false));
    let found = scan_bar_candidates(alts, input.index, input.later_bars, def, def_hits);
    found.clear.or(found.covered_clear).unwrap_or(found.best)
}

fn place_forced_outside(input: &BarLabelInput<'_>) -> XyText {
    let def = place_bar_label(input, DATA_LABEL_MARGIN, true, Some(true));
    let def_hits = score_box(input.index, def.bbox, None).primary;
    if def_hits == 0 {
        return def;
    }
    let alts = outside_bar_candidates(input, DATA_LABEL_MARGIN + LABEL_NUDGE_STEP, Some(true));
    let found = scan_bar_candidates(alts, input.index, input.later_bars, def, def_hits);
    found.clear.or(found.covered_clear).unwrap_or(found.best)
}

/// Places one bar data label: moves an outside label inside its bar when it would cross outside
/// the plot box (D860, #1439); otherwise keeps the default position when clear of lines and other
/// labels, or prefers an uncovered clear spot on the preferred side, then an uncovered clear spot
/// on the opposite side (marking `outside` for the D749 ink), then a clear preferred-side spot
/// behind a later bar, and finally the candidate with the fewest collisions.
pub fn place_bar_data_label(input: &BarLabelInput<'_>) -> XyText {
    if input.force_outside {
        return place_forced_outside(input);
    }
    let prefer_outside = input.prefer_outside;
    let def = place_bar_label(input, DATA_LABEL_MARGIN, prefer_outside, None);
    if prefer_outside && !outside_fits_plot(def.bbox, input) {
        return place_inside_fallback(input);
    }
    let def_hits = score_box(input.index, def.bbox, None).primary;
    if def_hits == 0 {
        return def;
    }
    let preferred = if prefer_outside {
        outside_bar_candidates(input, DATA_LABEL_MARGIN + LABEL_NUDGE_STEP, None)
    } else {
        inside_bar_candidates(input, DATA_LABEL_MARGIN + LABEL_NUDGE_STEP, None)
    };
    let first = scan_bar_candidates(preferred, input.index, input.later_bars, def, def_hits);
    if let Some(clear) = first.clear {
        return clear;
    }
    let opposite = if prefer_outside {
        inside_bar_candidates(input, DATA_LABEL_MARGIN, Some(false))
    } else {
        outside_bar_candidates(input, DATA_LABEL_MARGIN, Some(true))
    };
    let second = scan_bar_candidates(
        opposite,
        input.index,
        input.later_bars,
        first.best.clone(),
        first.best_score,
    );
    if let Some(clear) = second.clear {
        return clear;
    }
    first.covered_clear.unwrap_or(second.best)
}

/// The default placement of a line point label (v12: 10 px above, or 10 px right when
/// horizontal).
pub fn default_point_label(p: Point, m: &Measured, horizontal: bool) -> XyText {
    if horizontal {
        place(
            m,
            Point {
                x: p.x + POINT_LABEL_OFFSET,
                y: p.y,
            },
            Anchor::Start,
            Baseline::Middle,
            0.0,
        )
    } else {
        place(
            m,
            Point {
                x: p.x,
                y: p.y - POINT_LABEL_OFFSET,
            },
            Anchor::Middle,
            Baseline::Middle,
            0.0,
        )
    }
}

/// The placements around a line point tried when the default collides.
fn point_label_alternatives(p: Point, m: &Measured, horizontal: bool) -> Vec<XyText> {
    let far = POINT_LABEL_OFFSET + POINT_LABEL_STEP;
    let farther = POINT_LABEL_OFFSET + 2.0 * POINT_LABEL_STEP;
    let at =
        |x: f64, y: f64, anchor: Anchor| place(m, Point { x, y }, anchor, Baseline::Middle, 0.0);
    if horizontal {
        return vec![
            at(p.x - POINT_LABEL_OFFSET, p.y, Anchor::End),
            at(p.x, p.y - POINT_LABEL_OFFSET, Anchor::Middle),
            at(p.x, p.y + POINT_LABEL_OFFSET, Anchor::Middle),
            at(p.x + far, p.y, Anchor::Start),
            at(p.x - far, p.y, Anchor::End),
            at(p.x, p.y - far, Anchor::Middle),
            at(p.x, p.y + far, Anchor::Middle),
        ];
    }
    vec![
        at(p.x, p.y + POINT_LABEL_OFFSET, Anchor::Middle),
        at(p.x, p.y - far, Anchor::Middle),
        at(p.x, p.y + far, Anchor::Middle),
        at(p.x + POINT_LABEL_OFFSET, p.y, Anchor::Start),
        at(p.x - POINT_LABEL_OFFSET, p.y, Anchor::End),
        at(p.x, p.y - farther, Anchor::Middle),
        at(p.x, p.y + farther, Anchor::Middle),
    ]
}

fn better_score(a: Score, b: Score) -> bool {
    a.primary < b.primary || (a.primary == b.primary && a.incident < b.incident)
}

/// A line point label waiting to be placed.
pub struct PendingLabel {
    /// Its point.
    pub point: Point,
    /// Its measured text.
    pub measured: Measured,
}

/// Resolves a line plot's point labels against bar data labels, other point labels and line
/// segments. Each chosen label's box joins `index`.
pub fn resolve_point_labels(
    pending: &[PendingLabel],
    horizontal: bool,
    plot: Rect,
    canvas: Rect,
    index: &mut CollisionIndex,
) -> Vec<XyText> {
    let mut out = Vec::new();
    for PendingLabel { point, measured } in pending {
        let def = default_point_label(*point, measured, horizontal);
        let def_score = score_box(index, def.bbox, Some(*point));
        let chosen = if def_score.primary == 0 {
            def
        } else {
            let alts = point_label_alternatives(*point, measured, horizontal);
            pick_point_candidate(def, def_score, alts, *point, plot, canvas, index)
        };
        index.add_box(chosen.bbox);
        out.push(chosen);
    }
    out
}

fn pick_point_candidate(
    def: XyText,
    def_score: Score,
    alts: Vec<XyText>,
    point: Point,
    plot: Rect,
    canvas: Rect,
    index: &CollisionIndex,
) -> XyText {
    let mut best = def;
    let mut best_score = def_score;
    let mut clear_in_canvas: Option<XyText> = None;
    for candidate in alts {
        if !fits_within(candidate.bbox, canvas) {
            continue;
        }
        let score = score_box(index, candidate.bbox, Some(point));
        if score.primary == 0 && score.incident == 0 {
            if fits_within(candidate.bbox, plot) {
                return candidate;
            }
            if clear_in_canvas.is_none() {
                clear_in_canvas = Some(candidate.clone());
            }
        }
        if better_score(score, best_score) {
            best = candidate;
            best_score = score;
        }
    }
    clear_in_canvas.unwrap_or(best)
}

/// The bars of a plot as an obstacle grid, for the labels of the plots drawn before it.
pub fn bars_grid(bars: &[Bar], plot: Rect, horizontal: bool) -> ObstacleGrid<Rect> {
    let mut grid = ObstacleGrid::new(plot, horizontal, bars.len());
    for b in bars {
        grid.add(b.rect, b.rect);
    }
    grid
}
