// Ported from @mermaid-js/core 13.0.0-beta.5, `src/layout/swimlane/selfLoops.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! `routeSelfLoops`: Mermaid 12's router skips self-loops; v13 gives each a right-angled loop
//! off the first clear side of its node, with its label past the far leg, widening the lane (and
//! growing nested groups) to hold it.

use std::collections::{HashMap, HashSet};

use super::lane_fit::{LaneSide, grow_group_to_box, is_placed, widen_lane_side};
use super::lanes::LaneModel;
use super::{LNode, Layout, P, Rect, Side};
use crate::jsnum::{max, min};

/// How far an unlabelled loop stands off its node (matches `layered`'s `M.loop`).
const LOOP: f64 = 26.0;
/// Minimum room between a node's face and the near edge of a self-loop's label.
const LABEL_CLEARANCE: f64 = 16.0;
/// Room kept between a labelled loop's legs and the label box.
const LABEL_GAP: f64 = 5.0;
/// Extra standoff between nested self-loops stacked on the same side of one node.
const STACK_GAP: f64 = 12.0;
/// Leg spread per nested loop on one side so legs and arrowheads stay apart.
const LEG_STEP: f64 = 6.0;
/// How far a leg keeps from the node's corners.
const CORNER: f64 = 4.0;
/// Buffer under which a candidate loop or label counts as meeting an obstacle.
const CLEAR_BUFFER: f64 = 3.0;
/// Distance under which a route end counts as sitting on a node's side.
const SIDE_TOUCH: f64 = 1.0;
/// Room kept between a self-loop (or its label) and a lane border (`laneFit.ts` `MARGIN`).
const LANE_MARGIN: f64 = 10.0;

fn centre(n: &LNode) -> P {
    P::new(n.x.unwrap_or(0.0), n.y.unwrap_or(0.0))
}

fn box_from_center(c: P, w: f64, h: f64) -> Rect {
    Rect {
        left: c.x - w / 2.0,
        right: c.x + w / 2.0,
        top: c.y - h / 2.0,
        bottom: c.y + h / 2.0,
    }
}

fn rect_of(n: &LNode) -> Rect {
    box_from_center(centre(n), n.width.unwrap_or(0.0), n.height.unwrap_or(0.0))
}

fn across(side: Side) -> bool {
    matches!(side, Side::Left | Side::Right)
}

/// A point in the frame of `side`: `u` along the side, `v` out from the node.
fn to_point(side: Side, u: f64, v: f64) -> P {
    if across(side) {
        P::new(v, u)
    } else {
        P::new(u, v)
    }
}

/// Standoff to the far leg and total outer reach of a self-loop with label extent `label_out`.
fn self_loop_reach(label_out: Option<f64>, extra_out: f64) -> (f64, f64) {
    match label_out {
        None => {
            let standoff = LOOP + extra_out;
            (standoff, standoff)
        }
        Some(out) => {
            let standoff = max(LOOP + extra_out, LABEL_CLEARANCE + extra_out + out / 2.0);
            (standoff, standoff + out / 2.0)
        }
    }
}

/// `selfLoopRoomAcross`: room across the flow each node with a self-loop needs beside it (its
/// largest loop reach plus lane margin), for sibling spacing in multi-node rows. `loops` gives
/// each self-loop's node and its label's size, if it has a label.
pub fn self_loop_room_across<'a>(
    loops: impl IntoIterator<Item = (&'a str, Option<(f64, f64)>)>,
    is_horizontal: bool,
) -> HashMap<&'a str, f64> {
    let mut room: HashMap<&str, f64> = HashMap::new();
    for (node, label) in loops {
        let label_out = label.map(|(w, h)| if is_horizontal { h } else { w });
        let need = self_loop_reach(label_out, 0.0).1 + LANE_MARGIN;
        let at = room.entry(node).or_insert(0.0);
        *at = max(*at, need);
    }
    room
}

struct Frame {
    edge: f64,
    lo: f64,
    hi: f64,
    mid: f64,
}

/// The node's side line and its span along the side.
fn side_frame(node: &LNode, side: Side) -> Frame {
    let r = rect_of(node);
    let edge = match side {
        Side::Left => r.left,
        Side::Right => r.right,
        Side::Top => r.top,
        Side::Bottom => r.bottom,
    };
    let (lo, hi) = if across(side) {
        (r.top, r.bottom)
    } else {
        (r.left, r.right)
    };
    Frame {
        edge,
        lo,
        hi,
        mid: (lo + hi) / 2.0,
    }
}

/// The legs' offsets along the side, either side of its middle, spreading as loops stack.
fn leg_offset(side_length: f64, label_across: Option<f64>, nest_level: f64) -> f64 {
    let most = max(0.0, side_length / 2.0 - CORNER);
    let base = match label_across {
        None => side_length / 4.0,
        Some(l) => l / 2.0 + LABEL_GAP,
    };
    min(base + nest_level * LEG_STEP, most)
}

/// The box covering `points` and `label_box`.
fn bounds_of(points: &[P], label_box: Option<&Rect>) -> Rect {
    let mut b = Rect {
        left: f64::INFINITY,
        right: f64::NEG_INFINITY,
        top: f64::INFINITY,
        bottom: f64::NEG_INFINITY,
    };
    for p in points {
        b.left = min(b.left, p.x);
        b.right = max(b.right, p.x);
        b.top = min(b.top, p.y);
        b.bottom = max(b.bottom, p.y);
    }
    if let Some(l) = label_box {
        b.left = min(b.left, l.left);
        b.right = max(b.right, l.right);
        b.top = min(b.top, l.top);
        b.bottom = max(b.bottom, l.bottom);
    }
    b
}

struct Candidate {
    points: Vec<P>,
    label_center: Option<P>,
    label_box: Option<Rect>,
    outer_edge: f64,
    reach: f64,
    bounds: Rect,
}

/// A four-point right-angled self-loop on `side` of `node`.
fn build_candidate(
    node: &LNode,
    side: Side,
    label: Option<&LNode>,
    extra_out: f64,
    nest_level: f64,
) -> Candidate {
    let f = side_frame(node, side);
    let out = if matches!(side, Side::Right | Side::Bottom) {
        1.0
    } else {
        -1.0
    };
    let size = |l: &LNode, w: bool| if w { l.width } else { l.height }.unwrap_or(0.0);
    let label_out = label.map(|l| size(l, across(side)));
    let label_across = label.map(|l| size(l, !across(side)));
    let (standoff, reach) = self_loop_reach(label_out, extra_out);
    let far = f.edge + out * standoff;
    let offset = leg_offset(f.hi - f.lo, label_across, nest_level);
    let (a, b) = (f.mid - offset, f.mid + offset);
    let points = vec![
        to_point(side, a, f.edge),
        to_point(side, a, far),
        to_point(side, b, far),
        to_point(side, b, f.edge),
    ];
    let label_center = label.map(|_| to_point(side, f.mid, far));
    let label_box = label
        .zip(label_center)
        .map(|(l, c)| box_from_center(c, size(l, true), size(l, false)));
    let bounds = bounds_of(&points, label_box.as_ref());
    Candidate {
        points,
        label_center,
        label_box,
        outer_edge: f.edge + out * reach,
        reach,
        bounds,
    }
}

/// The faces a self-loop tries, in order: across the flow, then in, then out.
fn preferred_sides(direction: &str) -> [Side; 4] {
    use Side::{Bottom, Left, Right, Top};
    match direction {
        "LR" => [Bottom, Top, Left, Right],
        "RL" => [Bottom, Top, Right, Left],
        "BT" => [Right, Left, Bottom, Top],
        _ => [Right, Left, Top, Bottom],
    }
}

/// The side of `node` that `p` lies on, if it lies on the node's border.
fn side_at(node: &LNode, p: P) -> Option<Side> {
    let r = rect_of(node);
    if (p.x - r.left).abs() <= SIDE_TOUCH {
        Some(Side::Left)
    } else if (p.x - r.right).abs() <= SIDE_TOUCH {
        Some(Side::Right)
    } else if (p.y - r.top).abs() <= SIDE_TOUCH {
        Some(Side::Top)
    } else if (p.y - r.bottom).abs() <= SIDE_TOUCH {
        Some(Side::Bottom)
    } else {
        None
    }
}

fn boxes_meet(a: &Rect, b: &Rect, buf: f64) -> bool {
    a.left - buf < b.right
        && b.left < a.right + buf
        && a.top - buf < b.bottom
        && b.top < a.bottom + buf
}

fn segment_box(a: P, b: P) -> Rect {
    Rect {
        left: min(a.x, b.x),
        right: max(a.x, b.x),
        top: min(a.y, b.y),
        bottom: max(a.y, b.y),
    }
}

fn shift_pt(p: P, x: bool, by: f64) -> P {
    if by == 0.0 {
        p
    } else if x {
        P::new(p.x + by, p.y)
    } else {
        P::new(p.x, p.y + by)
    }
}

fn shift_box(b: Rect, x: bool, by: f64) -> Rect {
    if by == 0.0 {
        b
    } else if x {
        Rect {
            left: b.left + by,
            right: b.right + by,
            ..b
        }
    } else {
        Rect {
            top: b.top + by,
            bottom: b.bottom + by,
            ..b
        }
    }
}

/// How a lane widens to hold a loop: along x (else y), on which side, by how much, from where,
/// and how far the loop itself moves with it.
#[derive(Clone, Copy)]
struct Plan {
    x: bool,
    lane_side: LaneSide,
    grow: f64,
    cut: f64,
    shift_candidate: f64,
}

fn shift_coord(p: P, plan: &Plan) -> P {
    let c = if plan.x { p.x } else { p.y };
    if plan.grow > 0.0 && c >= plan.cut {
        shift_pt(p, plan.x, plan.grow)
    } else {
        p
    }
}

/// Whether `side` runs across the diagram's flow direction.
fn is_cross_side(sideways: bool, side: Side) -> bool {
    if sideways {
        matches!(side, Side::Top | Side::Bottom)
    } else {
        across(side)
    }
}

/// How `lane` would widen on `side` so `outer_edge` keeps `(nested_depth + 1) * LANE_MARGIN`
/// inside.
fn lane_widening(
    direction: &str,
    lane: Option<&LNode>,
    side: Side,
    outer_edge: f64,
    nested_depth: usize,
) -> Plan {
    let sideways = direction == "LR" || direction == "RL";
    let x = !sideways;
    let none = Plan {
        x,
        lane_side: LaneSide::Hi,
        grow: 0.0,
        cut: f64::INFINITY,
        shift_candidate: 0.0,
    };
    let Some(lane) = lane else { return none };
    if !is_cross_side(sideways, side) || !is_placed(lane) {
        return none;
    }
    let half = if x { lane.width } else { lane.height }.unwrap_or(0.0) / 2.0;
    let center = if x { lane.x } else { lane.y }.unwrap_or(0.0);
    let margin = (nested_depth as f64 + 1.0) * LANE_MARGIN;
    if matches!(side, Side::Left | Side::Top) {
        let lo = center - half;
        let grow = max(0.0, lo + margin - outer_edge);
        return Plan {
            x,
            lane_side: LaneSide::Lo,
            grow,
            cut: lo + 0.5,
            shift_candidate: grow,
        };
    }
    let hi = center + half;
    Plan {
        x,
        lane_side: LaneSide::Hi,
        grow: max(0.0, outer_edge - (hi - margin)),
        cut: hi - 0.5,
        shift_candidate: 0.0,
    }
}

/// Whether `points` or `label_box` comes within `CLEAR_BUFFER` of `target`.
fn candidate_hits_box(points: &[P], label_box: Option<&Rect>, target: &Rect) -> bool {
    if label_box.is_some_and(|l| boxes_meet(l, target, CLEAR_BUFFER)) {
        return true;
    }
    points
        .windows(2)
        .any(|w| boxes_meet(&segment_box(w[0], w[1]), target, CLEAR_BUFFER))
}

/// The candidate's points and label box moved by `plan.shift_candidate`.
fn shifted_candidate(c: &Candidate, plan: &Plan) -> (Vec<P>, Option<Rect>) {
    let pts = c
        .points
        .iter()
        .map(|&p| shift_pt(p, plan.x, plan.shift_candidate))
        .collect();
    let l_box = c
        .label_box
        .map(|b| shift_box(b, plan.x, plan.shift_candidate));
    (pts, l_box)
}

struct Ctx<'d> {
    data: &'d Layout,
    edge: usize,
    node: usize,
    label: Option<usize>,
    lane: Option<usize>,
    nested_depth: usize,
    stack: &'d HashMap<(String, Side), (f64, f64)>,
}

impl Ctx<'_> {
    fn node(&self) -> &LNode {
        &self.data.nodes[self.node]
    }

    fn label(&self) -> Option<&LNode> {
        self.label.map(|l| &self.data.nodes[l])
    }

    fn lane(&self) -> Option<&LNode> {
        self.lane.map(|l| &self.data.nodes[l])
    }

    fn candidate(&self, side: Side, extra_out: f64, nest_level: f64) -> Candidate {
        build_candidate(self.node(), side, self.label(), extra_out, nest_level)
    }

    fn plan(&self, side: Side, c: &Candidate) -> Plan {
        lane_widening(
            &self.data.direction,
            self.lane(),
            side,
            c.outer_edge,
            self.nested_depth,
        )
    }

    /// Whether shifted `pts` or `l_box` hits any other placed node that is not a group.
    fn hits_other_node(&self, pts: &[P], l_box: Option<&Rect>, plan: &Plan) -> bool {
        self.data.nodes.iter().enumerate().any(|(i, n)| {
            if i == self.node
                || Some(i) == self.label
                || n.is_group
                || n.x.is_none()
                || n.y.is_none()
            {
                return false;
            }
            let c = if plan.x { n.x } else { n.y }.unwrap_or(0.0);
            let by = if plan.grow > 0.0 && c >= plan.cut {
                plan.grow
            } else {
                0.0
            };
            candidate_hits_box(pts, l_box, &shift_box(rect_of(n), plan.x, by))
        })
    }

    /// Whether `predicate` holds for some shifted segment box of a route other than this edge's.
    fn some_edge_segment(&self, plan: &Plan, mut predicate: impl FnMut(&Rect) -> bool) -> bool {
        for (k, e) in self.data.edges.iter().enumerate() {
            let Some(pts) = e.points.as_deref() else {
                continue;
            };
            if k == self.edge || e.is_layout_only || pts.len() < 2 {
                continue;
            }
            for w in pts.windows(2) {
                if predicate(&segment_box(
                    shift_coord(w[0], plan),
                    shift_coord(w[1], plan),
                )) {
                    return true;
                }
            }
        }
        false
    }

    /// Whether `c` stays clear of every other node, label and (unless `label_only`, where only
    /// its own label must clear) route after applying `plan`.
    fn clear_with_shift(&self, c: &Candidate, plan: &Plan, label_only: bool) -> bool {
        let (pts, l_box) = shifted_candidate(c, plan);
        if self.hits_other_node(&pts, l_box.as_ref(), plan) {
            return false;
        }
        if label_only && l_box.is_none() {
            return true;
        }
        !self.some_edge_segment(plan, |seg| match (label_only, l_box.as_ref()) {
            (true, Some(l)) => boxes_meet(l, seg, CLEAR_BUFFER),
            _ => candidate_hits_box(&pts, l_box.as_ref(), seg),
        })
    }

    /// Extra standoff needed so the candidate's label sits past any route crossing it.
    fn extra_to_clear_label(&self, side: Side, c: &Candidate, plan: &Plan) -> f64 {
        let (_, l_box) = shifted_candidate(c, plan);
        let Some(l) = l_box else { return 0.0 };
        let mut extra: f64 = 0.0;
        self.some_edge_segment(plan, |seg| {
            if boxes_meet(&l, seg, CLEAR_BUFFER) {
                extra = max(extra, clearance_past(side, &l, seg));
            }
            false
        });
        extra
    }

    fn stacked_choice(&self, side: Side, use_stack: bool) -> Choice {
        let entry = if use_stack {
            self.stack.get(&(self.node().id.clone(), side))
        } else {
            None
        };
        match entry {
            Some(&(reach, count)) => Choice {
                side,
                extra_out: reach + STACK_GAP,
                nest_level: count,
            },
            None => Choice {
                side,
                extra_out: 0.0,
                nest_level: 0.0,
            },
        }
    }

    fn first_clear_side(&self, sides: &[Side], use_stack: bool) -> Option<Choice> {
        sides.iter().find_map(|&side| {
            let choice = self.stacked_choice(side, use_stack);
            let c = self.candidate(side, choice.extra_out, choice.nest_level);
            let plan = self.plan(side, &c);
            self.clear_with_shift(&c, &plan, false).then_some(choice)
        })
    }

    fn first_label_side(&self, sides: &[Side]) -> Option<Choice> {
        sides.iter().find_map(|&side| {
            let Choice {
                extra_out,
                nest_level,
                ..
            } = self.stacked_choice(side, true);
            let c = self.candidate(side, extra_out, nest_level);
            let plan = self.plan(side, &c);
            let bump = self.extra_to_clear_label(side, &c, &plan);
            let total = extra_out + bump;
            let next = if bump > 0.0 {
                self.candidate(side, total, nest_level)
            } else {
                c
            };
            let next_plan = self.plan(side, &next);
            self.clear_with_shift(&next, &next_plan, true)
                .then_some(Choice {
                    side,
                    extra_out: total,
                    nest_level,
                })
        })
    }

    /// The best side and nesting depth for this loop.
    fn pick_side(&self) -> Choice {
        let sides = preferred_sides(&self.data.direction);
        let (by_other, by_loop) = used_sides_of(self.data, self.edge, self.node());
        let non_other: Vec<Side> = sides
            .iter()
            .copied()
            .filter(|s| !by_other.contains(s))
            .collect();
        let free: Vec<Side> = non_other
            .iter()
            .copied()
            .filter(|s| !by_loop.contains(s))
            .collect();
        let looped: Vec<Side> = non_other
            .iter()
            .copied()
            .filter(|s| by_loop.contains(s))
            .collect();
        self.first_clear_side(&free, false)
            .or_else(|| self.first_clear_side(&looped, true))
            .or_else(|| self.first_label_side(&non_other))
            .or_else(|| non_other.first().map(|&s| self.stacked_choice(s, true)))
            .or_else(|| self.first_clear_side(&sides, true))
            .unwrap_or_else(|| self.stacked_choice(sides[0], true))
    }
}

#[derive(Clone, Copy)]
struct Choice {
    side: Side,
    extra_out: f64,
    nest_level: f64,
}

/// Distance needed to push `l` along `side` clear of `seg` by `CLEAR_BUFFER`.
fn clearance_past(side: Side, l: &Rect, seg: &Rect) -> f64 {
    match side {
        Side::Right => seg.right + CLEAR_BUFFER - l.left,
        Side::Left => l.right - (seg.left - CLEAR_BUFFER),
        Side::Bottom => seg.bottom + CLEAR_BUFFER - l.top,
        Side::Top => l.bottom - (seg.top - CLEAR_BUFFER),
    }
}

/// Sides of `node` already used by other edges, and by already-routed self-loops.
fn used_sides_of(data: &Layout, edge: usize, node: &LNode) -> (HashSet<Side>, HashSet<Side>) {
    let mut by_other = HashSet::new();
    let mut by_loop = HashSet::new();
    for (k, e) in data.edges.iter().enumerate() {
        let Some(pts) = e.points.as_deref() else {
            continue;
        };
        if k == edge || e.is_layout_only || pts.is_empty() {
            continue;
        }
        let bucket = if e.start == e.end {
            &mut by_loop
        } else {
            &mut by_other
        };
        if e.start == node.id
            && let Some(s) = side_at(node, pts[0])
        {
            bucket.insert(s);
        }
        if e.end == node.id
            && let Some(s) = side_at(node, pts[pts.len() - 1])
        {
            bucket.insert(s);
        }
    }
    (by_other, by_loop)
}

/// The nested groups between `node` and its lane (innermost first), and the lane, if any.
fn ancestry_of(
    data: &Layout,
    node: usize,
    by_id: &HashMap<String, usize>,
    lanes: &LaneModel,
) -> (Option<usize>, Vec<usize>) {
    let n = &data.nodes[node];
    if n.is_group && lanes.is_lane(&n.id) {
        return (None, Vec::new());
    }
    let mut nested = Vec::new();
    let mut seen: HashSet<&str> = HashSet::from([n.id.as_str()]);
    let mut p = n.parent_id.as_deref();
    while let Some(id) = p {
        if !seen.insert(id) {
            break;
        }
        let Some(&g) = by_id.get(id) else { break };
        let group = &data.nodes[g];
        if !group.is_group {
            break;
        }
        if lanes.is_lane(&group.id) {
            return (Some(g), nested);
        }
        nested.push(g);
        p = group.parent_id.as_deref();
    }
    (None, nested)
}

/// `routeSelfLoops`: gives every self-loop of `data` its route, placing its label and widening
/// its lane as needed.
pub fn route_self_loops(data: &mut Layout) {
    let by_id = data.index();
    let lanes = LaneModel::build(&data.nodes);
    let mut stack: HashMap<(String, Side), (f64, f64)> = HashMap::new();
    for k in 0..data.edges.len() {
        let e = &data.edges[k];
        if e.is_layout_only || e.start != e.end {
            continue;
        }
        let Some(&node) = by_id.get(&e.start) else {
            continue;
        };
        let label = e
            .label_node_id
            .as_ref()
            .and_then(|id| by_id.get(id))
            .copied();
        let (lane, nested) = ancestry_of(data, node, &by_id, &lanes);
        let choice = Ctx {
            data,
            edge: k,
            node,
            label,
            lane,
            nested_depth: nested.len(),
            stack: &stack,
        }
        .pick_side();
        let Choice {
            side,
            extra_out,
            nest_level,
        } = choice;
        let build = |data: &Layout| {
            build_candidate(
                &data.nodes[node],
                side,
                label.map(|l| &data.nodes[l]),
                extra_out,
                nest_level,
            )
        };
        let mut candidate = build(data);
        let plan = lane_widening(
            &data.direction,
            lane.map(|l| &data.nodes[l]),
            side,
            candidate.outer_edge,
            nested.len(),
        );
        if plan.grow > 0.0
            && let Some(lane) = lane
        {
            widen_lane_side(data, lane, plan.x, plan.lane_side, plan.grow);
            candidate = build(data);
        }
        data.edges[k].points = Some(candidate.points.clone());
        if let (Some(l), Some(c)) = (label, candidate.label_center) {
            data.nodes[l].x = Some(c.x);
            data.nodes[l].y = Some(c.y);
        }
        stack.insert(
            (data.nodes[node].id.clone(), side),
            (candidate.reach, nest_level + 1.0),
        );
        let mut bx = candidate.bounds;
        for group in nested {
            grow_group_to_box(data, group, &bx, LANE_MARGIN);
            bx = rect_of(&data.nodes[group]);
        }
    }
}
