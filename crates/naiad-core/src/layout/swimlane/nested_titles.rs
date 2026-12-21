// Ported from @mermaid-js/core 13.0.0, `src/layout/swimlane/nestedTitles.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! `placeNestedTitles`: gives every group nested in a lane a title box that no route crosses,
//! where one can be had. Room for a title is opened by moving what lies beyond a cut, or by
//! growing the groups around the title on one side.

use std::collections::{HashMap, HashSet};

use super::helpers::nested_title_band;
use super::lane_fit::{Span, follow_border, is_placed, span_of};
use super::lanes::LaneModel;
use super::{LNode, Layout, Rect};
use crate::jsnum;

/// Room kept between a title and a route beside it: half an arrowhead and some air.
const BESIDE: f64 = 10.0;
/// Room kept between a title and a route along it, above or below.
const ALONG: f64 = 4.0;
/// Room kept between a title and its group's far border.
const FAR_INSET: f64 = 8.0;
/// The share of a title band's free height that goes above the title: a little over the middle.
const ABOVE: f64 = 1.0 / 3.0;
/// How far beyond a border or a route a cut runs.
const EDGE: f64 = 0.01;
/// Tolerance for classifying a route leg as horizontal (matching `adapter.ts`).
const AXIS_EPS: f64 = 0.5;

fn overlap(a: Span, b: Span) -> bool {
    a.lo < b.hi && b.lo < a.hi
}

/// A leg of a route: its spans along x and y, whether it runs level along x, and its ends.
struct Leg {
    x: Span,
    y: Span,
    level: bool,
    start: String,
    end: String,
}

/// A way to make room for a title beside a group: the cut, its size, the groups it grows, and
/// the side it grows on.
struct Side {
    at: f64,
    by: f64,
    grown: Vec<(usize, f64)>,
    far: bool,
}

/// The state of the title placement: the layout, its boxes by id, the lanes, and the placed
/// boxes (nodes that are not groups).
struct Ctx<'a> {
    data: &'a mut Layout,
    by_id: HashMap<String, usize>,
    lanes: LaneModel,
    boxes: Vec<usize>,
}

fn set_center(n: &mut LNode, x: bool, v: f64) {
    if x {
        n.x = Some(v);
    } else {
        n.y = Some(v);
    }
}

fn set_size(n: &mut LNode, x: bool, v: f64) {
    if x {
        n.width = Some(v);
    } else {
        n.height = Some(v);
    }
}

/// `cutTitle`: a title's place after a cut at `at`. A lane's band grows with its lane. A nested
/// title keeps its size: it goes down with the members under it, and stays at its group's start.
fn cut_title(r: Option<Rect>, is_lane: bool, x: bool, at: f64, by: f64) -> Option<Rect> {
    let mut out = r?;
    let (lo, hi) = if x {
        (out.left, out.right)
    } else {
        (out.top, out.bottom)
    };
    let splits = lo < at;
    if hi <= at || (splits && !is_lane && x) {
        return Some(out);
    }
    let new_lo = lo + if splits && is_lane { 0.0 } else { by };
    let new_hi = hi + by;
    if x {
        out.left = new_lo;
        out.right = new_hi;
    } else {
        out.top = new_lo;
        out.bottom = new_hi;
    }
    Some(out)
}

impl Ctx<'_> {
    fn span(&self, i: usize, x: bool) -> Span {
        span_of(&self.data.nodes[i], x)
    }

    /// The span of a box's far (`far`) or near side along an axis.
    fn border_of(&self, i: usize, far: bool) -> f64 {
        let s = self.span(i, true);
        if far { s.hi } else { s.lo }
    }

    /// `getLegs`: the spans of every leg of the routes, from the current points.
    fn legs(&self) -> Vec<Leg> {
        let between = |a: f64, b: f64| Span {
            lo: a.min(b),
            hi: a.max(b),
        };
        let mut legs = Vec::new();
        for e in &self.data.edges {
            if e.is_layout_only {
                continue;
            }
            let Some(points) = e.points.as_ref() else {
                continue;
            };
            for pair in points.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                let x = between(a.x, b.x);
                let y = between(a.y, b.y);
                let level = y.hi - y.lo < AXIS_EPS && x.hi - x.lo >= AXIS_EPS;
                legs.push(Leg {
                    x,
                    y,
                    level,
                    start: e.start.clone(),
                    end: e.end.clone(),
                });
            }
        }
        legs
    }

    /// `cut`: moves everything beyond `at` along an axis on by `by`; a group the cut runs
    /// through grows.
    fn cut(&mut self, x: bool, at: f64, by: f64) {
        for i in 0..self.data.nodes.len() {
            let s = self.span(i, x);
            if s.hi <= at {
                continue;
            }
            let grow = if s.lo < at { by } else { 0.0 };
            let is_lane = self.lanes.is_lane(&self.data.nodes[i].id);
            let n = &mut self.data.nodes[i];
            set_size(n, x, s.hi - s.lo + grow);
            set_center(n, x, (s.lo + s.hi + grow) / 2.0 + by - grow);
            n.group_title_rect = cut_title(n.group_title_rect, is_lane, x, at, by);
        }
        for e in &mut self.data.edges {
            for p in e.points.iter_mut().flatten() {
                let v = if x { &mut p.x } else { &mut p.y };
                if *v >= at {
                    *v += by;
                }
            }
        }
    }

    /// `cutLine`: the first line from `from` towards `sign` that runs through no node or label.
    fn cut_line(&self, x: bool, from: f64, sign: f64) -> f64 {
        let mut spans: Vec<Span> = self.boxes.iter().map(|&i| self.span(i, x)).collect();
        spans.sort_by(|a, b| {
            let d = if sign > 0.0 { a.lo - b.lo } else { b.hi - a.hi };
            jsnum::cmp(d)
        });
        let mut line = from;
        for s in spans {
            if sign > 0.0 {
                if s.lo >= line {
                    break;
                }
                if s.hi > line {
                    line = s.hi + EDGE;
                }
            } else {
                if s.hi <= line {
                    break;
                }
                if s.lo < line {
                    line = s.lo - EDGE;
                }
            }
        }
        line
    }

    /// `blockers`: the spans along x taken in title `t`'s band, and the heights of the legs
    /// running along it.
    fn blockers(&self, group: usize, t: Rect) -> (Vec<Span>, Vec<f64>) {
        let band = Span {
            lo: t.top - ALONG,
            hi: t.bottom + ALONG,
        };
        let inside = self.span(group, true);
        let routes: Vec<Leg> = self
            .legs()
            .into_iter()
            .map(|l| Leg {
                x: Span {
                    lo: l.x.lo - BESIDE,
                    hi: l.x.hi + BESIDE,
                },
                ..l
            })
            .filter(|l| l.y.lo < band.hi && l.y.hi > band.lo && overlap(l.x, inside))
            .collect();
        let boxes: Vec<Span> = self
            .boxes
            .iter()
            .map(|&i| (self.span(i, true), self.span(i, false)))
            .filter(|(x, y)| overlap(*y, band) && overlap(*x, inside))
            .map(|(x, _)| x)
            .collect();
        let mut spans: Vec<Span> = routes.iter().map(|l| l.x).chain(boxes).collect();
        spans.sort_by(|a, b| jsnum::cmp(a.lo - b.lo));
        let along = routes.iter().filter(|l| l.level).map(|l| l.y.hi).collect();
        (spans, along)
    }

    /// `openAbove`: moves the group's members down, and its title with them, off the routes that
    /// run along its band. Returns how far, 0 where a node stands in the way.
    fn open_above(&mut self, group: usize, t: Rect, along: &[f64]) -> f64 {
        let members = self.span(group, false).lo + nested_title_band(&self.data.nodes[group]);
        let top_route = along
            .iter()
            .fold(f64::NEG_INFINITY, |m, &v| jsnum::max(m, v));
        let at = self.cut_line(false, top_route + EDGE, 1.0);
        if at > members {
            return 0.0;
        }
        let by = at + ALONG - t.top;
        self.cut(false, at, by);
        by
    }

    /// `nestedChain`: every group around `group`, itself first, up to its lane (left out).
    fn nested_chain(&self, group: usize) -> Vec<usize> {
        let mut chain: Vec<usize> = Vec::new();
        let mut g = Some(group);
        while let Some(gi) = g {
            if self.data.nodes[gi].parent_id.is_none() || chain.contains(&gi) {
                break;
            }
            chain.push(gi);
            g = self.data.nodes[gi]
                .parent_id
                .as_ref()
                .and_then(|p| self.by_id.get(p))
                .copied();
        }
        chain
    }

    /// `inGroup`: whether `id` is `root` or lies inside it.
    fn in_group(&self, root: &str, id: &str) -> bool {
        let mut seen: HashSet<&str> = HashSet::new();
        let mut p: Option<&str> = Some(id);
        while let Some(cur) = p {
            if seen.contains(cur) {
                break;
            }
            if cur == root {
                return true;
            }
            seen.insert(cur);
            p = self
                .by_id
                .get(cur)
                .and_then(|&i| self.data.nodes[i].parent_id.as_deref());
        }
        false
    }

    /// `grownGroups`: the new borders of the groups of `chain`, innermost first, when that one
    /// takes `need` more.
    fn grown_groups(&self, chain: &[usize], need: f64, at: f64, far: bool) -> Vec<(usize, f64)> {
        let sign = if far { 1.0 } else { -1.0 };
        let mut grown = Vec::new();
        let Some(&first) = chain.first() else {
            return grown;
        };
        let mut to = self.border_of(first, far) + sign * need;
        for &group in chain {
            let border = self.border_of(group, far);
            if !grown.is_empty()
                && let Some(p) = self.data.nodes[group].padding_box
            {
                to += sign * if far { p.right } else { p.left };
            }
            // A border past the cut moves on with it.
            if sign * (border - at) > 0.0 || sign * (border - to) >= 0.0 {
                break;
            }
            grown.push((group, to));
        }
        grown
    }

    /// `routeBlocksStrip`: whether any foreign route, non-level leg, or title-band leg blocks
    /// `strip` x `rows`.
    fn route_blocks_strip(
        &self,
        strip: Span,
        rows: Span,
        band: Span,
        outer_id: &str,
        grown: &[(usize, f64)],
    ) -> bool {
        self.legs().iter().any(|l| {
            if !overlap(l.x, strip) || !overlap(l.y, rows) {
                return false;
            }
            if !l.level {
                return true;
            }
            if !self.in_group(outer_id, &l.start) && !self.in_group(outer_id, &l.end) {
                return true;
            }
            overlap(l.y, band)
                && !grown.iter().any(|&(g, _)| {
                    let id = self.data.nodes[g].id.as_str();
                    id == l.start || id == l.end
                })
        })
    }

    /// `leavesLane`: whether `at` leaves or lands on `group`'s owning lane border on side `far`.
    fn leaves_lane(&self, group: usize, at: f64, far: bool) -> bool {
        let lane = self
            .lanes
            .lane_id_of(&self.data.nodes[group].id)
            .and_then(|id| self.by_id.get(id))
            .copied();
        match lane {
            Some(li) if is_placed(&self.data.nodes[li]) => {
                let sign = if far { 1.0 } else { -1.0 };
                sign * (self.border_of(li, far) - at) <= 0.0
            }
            _ => false,
        }
    }

    /// `sideRoom`: how to make `group` wider by `need` on one side, or `None` when something
    /// stands there. The cut runs just inside the border, or, where a wider node above or below
    /// lies across that, beyond the node; then the groups take the free room up to it.
    fn side_room(&self, group: usize, need: f64, far: bool, band: Span) -> Option<Side> {
        if need <= 0.0 {
            return None;
        }
        let sign = if far { 1.0 } else { -1.0 };
        let border = self.border_of(group, far);
        let start = border - sign * EDGE;
        let at = self.cut_line(true, start, sign);
        if at == start {
            return Some(Side {
                at,
                by: need,
                grown: Vec::new(),
                far,
            });
        }
        if self.leaves_lane(group, at, far) {
            return None;
        }
        let chain = self.nested_chain(group);
        let grown = self.grown_groups(&chain, need, at, far);
        let &(outer, outer_to) = grown.last()?;
        // What the groups would grow over: a node, another group, or a route between border and cut.
        let strip = Span {
            lo: at.min(start),
            hi: at.max(start),
        };
        let rows = self.span(outer, false);
        let node_taken = (0..self.data.nodes.len())
            .filter(|&i| {
                is_placed(&self.data.nodes[i])
                    && !self.lanes.is_lane(&self.data.nodes[i].id)
                    && !chain.contains(&i)
            })
            .filter(|&i| sign * (self.border_of(i, far) - border) > 0.0)
            .any(|i| overlap(self.span(i, true), strip) && overlap(self.span(i, false), rows));
        if node_taken
            || self.route_blocks_strip(strip, rows, band, &self.data.nodes[outer].id, &grown)
        {
            return None;
        }
        Some(Side {
            at,
            by: jsnum::max(0.0, sign * (outer_to - at) + FAR_INSET),
            grown,
            far,
        })
    }

    /// `openBeside`: makes `group` wide enough for its title, on the side that needs less.
    fn open_beside(&mut self, group: usize, spans: &[Span], room: Span, w: f64, band: Span) {
        let last = spans.iter().fold(room.lo, |m, s| jsnum::max(m, s.hi));
        let first = spans.iter().fold(f64::INFINITY, |m, s| jsnum::min(m, s.lo));
        let blocked = room.lo + w > first;
        let far_need = (if blocked { last } else { room.lo }) + w - room.hi;
        let near_need = if spans.is_empty() || blocked {
            room.lo + w - jsnum::min(first, room.hi)
        } else {
            0.0
        };
        // Where the title ends before the first span, only the far border is in its way.
        let sides = [
            self.side_room(group, far_need, true, band),
            self.side_room(group, near_need, false, band),
        ];
        let side = sides
            .into_iter()
            .flatten()
            .fold(None, |a: Option<Side>, b| match a {
                Some(a) if a.by <= b.by => Some(a),
                _ => Some(b),
            });
        let Some(side) = side else {
            return;
        };
        if side.by > 0.0 {
            self.cut(true, side.at, side.by);
        }
        for (g, to) in side.grown {
            let s = self.span(g, true);
            // Cut before its near border, the whole group has moved on by `by`.
            let (lo, hi, old, next) = if side.far {
                (s.lo, to, s.hi, to)
            } else {
                (to + side.by, s.hi, s.lo, to + side.by)
            };
            let id = self.data.nodes[g].id.clone();
            let n = &mut self.data.nodes[g];
            set_center(n, true, (lo + hi) / 2.0);
            set_size(n, true, hi - lo);
            follow_border(&mut self.data.edges, &id, true, old, next);
        }
    }

    /// The room a title may take across its group: the group's span, less its padding and
    /// far inset.
    fn title_room(&self, group: usize) -> Span {
        let s = self.span(group, true);
        let left = self.data.nodes[group].padding_box.map_or(0.0, |p| p.left);
        Span {
            lo: s.lo + left,
            hi: s.hi - FAR_INSET,
        }
    }

    /// `look`: the spans the title's band meets, and where the title fits among them.
    fn look(&self, group: usize, t: Rect, width: f64) -> (Vec<Span>, Vec<f64>, Option<f64>) {
        let (spans, along) = self.blockers(group, t);
        let x = first_fit(&spans, self.title_room(group), width);
        (spans, along, x)
    }

    /// `placeTitle`: places one group's title, opening room for it where it has none.
    fn place_title(&mut self, g: usize, width: f64, height: f64) {
        let at = |left: f64, top: f64| Rect {
            left,
            right: left + width,
            top,
            bottom: top + height,
        };
        let above =
            (self.span(g, false).lo) + (nested_title_band(&self.data.nodes[g]) - height) * ABOVE;
        let mut title = at(self.title_room(g).lo, above);
        let (mut spans, along, mut x) = self.look(g, title, width);
        if x.is_none() && !along.is_empty() {
            let by = self.open_above(g, title, &along);
            title = at(title.left, title.top + by);
            (spans, _, x) = self.look(g, title, width);
        }
        if x.is_none() {
            let band = Span {
                lo: title.top - ALONG,
                hi: title.bottom + ALONG,
            };
            let room = self.title_room(g);
            self.open_beside(g, &spans, room, width, band);
            x = self.look(g, title, width).2;
        }
        let left = x.unwrap_or_else(|| self.title_room(g).lo);
        self.data.nodes[g].group_title_rect = Some(at(left, title.top));
    }
}

/// `firstFit`: the first x from `room.lo` where `width` fits between `spans`, if any.
fn first_fit(spans: &[Span], room: Span, width: f64) -> Option<f64> {
    let mut x = room.lo;
    for s in spans {
        if s.lo >= x + width {
            break;
        }
        x = jsnum::max(x, s.hi);
    }
    if x + width <= room.hi { Some(x) } else { None }
}

/// `placeNestedTitles`: gives every group nested in a lane a title box that no route crosses,
/// where one can be had.
pub fn place_nested_titles(data: &mut Layout) {
    let mut by_id: HashMap<String, usize> = HashMap::new();
    for (i, n) in data.nodes.iter().enumerate() {
        by_id.insert(n.id.clone(), i);
    }
    let lanes = LaneModel::build(&data.nodes);
    let boxes: Vec<usize> = (0..data.nodes.len())
        .filter(|&i| !data.nodes[i].is_group && is_placed(&data.nodes[i]))
        .collect();
    let mut ctx = Ctx {
        data,
        by_id,
        lanes,
        boxes,
    };
    let mut groups: Vec<(usize, usize, (f64, f64))> = Vec::new();
    for (i, n) in ctx.data.nodes.iter().enumerate() {
        let Some(size) = n.title_size else {
            continue;
        };
        if n.is_group && n.parent_id.is_some() && size.0 > 0.0 && is_placed(n) {
            groups.push((ctx.nested_chain(i).len(), i, size));
        }
    }
    // Shallowest first; equal depths keep their order.
    groups.sort_by_key(|&(depth, _, _)| depth);
    for (_, g, (width, height)) in groups {
        ctx.place_title(g, width, height);
    }
}
