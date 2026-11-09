// Ported from cytoscape-cose-bilkent 4.1.0 (`src/index.js`, the options Mermaid 12 passes:
// quality `proof`, no animation, randomize, tile), cose-base 1.0.3 (`CoSELayout`, `CoSENode`,
// `CoSEConstants`) and layout-base 1.0.2 (`Layout`, `FDLayout`, `LGraph`, `LNode`, `LEdge`,
// `IGeometry`, `Transform`, `RectangleD`), as far as a mindmap reaches them: a flat graph that
// is one tree.
// The edge endpoints follow cytoscape 3.34's renderer (`intersectLineEllipse`).
// cytoscape, cytoscape-cose-bilkent: Copyright (c) 2016 - present, The Cytoscape Consortium.
// cose-base, layout-base: Copyright (c) 2019 - present, iVis@Bilkent. MIT License (see
// THIRD_PARTY_NOTICES).

//! The CoSE force-directed layout as Mermaid 12 runs it on a mindmap.
//!
//! A mindmap is one tree with no compound nodes, so CoSE places it radially around the tree's
//! center (no randomness) and then runs its spring embedder: springs along the edges, repulsion
//! between nearby nodes (the FR grid variant), no gravity (the graph is connected). Every
//! number follows the JavaScript operation for operation, with V8's `Math` functions
//! ([`naiad_core::jsmath`]), so the result is the same to the last bit.

use naiad_core::jsmath;

/// The ideal edge length (`idealEdgeLength`, also the radial separation's floor).
const EDGE_LENGTH: f64 = 50.0;
/// `edgeElasticity`.
const SPRING: f64 = 0.45;
/// `nodeRepulsion`.
const REPULSION: f64 = 4500.0;
/// `MIN_REPULSION_DIST`.
const MIN_REPULSION_DIST: f64 = EDGE_LENGTH / 10.0;
/// `MAX_ITERATIONS` (`numIter`).
const MAX_ITERATIONS: usize = 2500;
/// `CONVERGENCE_CHECK_PERIOD`.
const CHECK_PERIOD: usize = 100;
/// `GRID_CALCULATION_CHECK_PERIOD`.
const GRID_PERIOD: usize = 10;
/// `MAX_NODE_DISPLACEMENT`.
const MAX_DISPLACEMENT: f64 = 300.0;
/// `DEFAULT_GRAPH_MARGIN`.
const MARGIN: f64 = 15.0;
/// `WORLD_BOUNDARY`.
const WORLD_BOUNDARY: f64 = 1_000_000.0;
/// `Integer.MIN_VALUE`.
const INT_MIN: f64 = -2_147_483_648.0;
/// `Integer.MAX_VALUE`.
const INT_MAX: f64 = 2_147_483_647.0;

#[derive(Debug, Clone, Default)]
struct Node {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    /// Indices of the edges at this node, in the order they were added.
    edges: Vec<usize>,
    spring_x: f64,
    spring_y: f64,
    repulsion_x: f64,
    repulsion_y: f64,
    /// The grid cells the node covers.
    start_x: i64,
    finish_x: i64,
    start_y: i64,
    finish_y: i64,
    /// Later nodes close enough to repel this one.
    surrounding: Vec<usize>,
}

impl Node {
    fn right(&self) -> f64 {
        self.x + self.w
    }
    fn bottom(&self) -> f64 {
        self.y + self.h
    }
    fn center_x(&self) -> f64 {
        self.x + self.w / 2.0
    }
    fn center_y(&self) -> f64 {
        self.y + self.h / 2.0
    }
    fn set_center(&mut self, cx: f64, cy: f64) {
        self.x = cx - self.w / 2.0;
        self.y = cy - self.h / 2.0;
    }
    /// `RectangleD.intersects`.
    fn intersects(&self, b: &Node) -> bool {
        !(self.right() < b.x || self.bottom() < b.y || b.right() < self.x || b.bottom() < self.y)
    }
    /// `LNode.transform`: moves the (clamped) top left corner from `device` to `world`.
    fn transform(&mut self, device: (f64, f64), world: (f64, f64)) {
        let left = self.x.clamp(-WORLD_BOUNDARY, WORLD_BOUNDARY);
        let top = self.y.clamp(-WORLD_BOUNDARY, WORLD_BOUNDARY);
        self.x = world.0 + (left - device.0);
        self.y = world.1 + (top - device.1);
    }
}

/// `IMath.sign`.
fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// `IGeometry.getCardinalDirection`.
fn cardinal(slope: f64, slope_prime: f64, line: u8) -> u8 {
    if slope > slope_prime {
        line
    } else {
        1 + line % 4
    }
}

/// `IGeometry.getIntersection2`: the points where the line between the centers leaves `a` and
/// `b`, and whether the rectangles overlap. Coordinates it leaves unset are NaN.
fn clip_points(a: &Node, b: &Node) -> ([f64; 4], bool) {
    let mut r = [f64::NAN; 4];
    let (p1x, p1y, p2x, p2y) = (a.center_x(), a.center_y(), b.center_x(), b.center_y());
    if a.intersects(b) {
        return ([p1x, p1y, p2x, p2y], true);
    }
    let (half_wa, half_ha, half_wb, half_hb) = (a.w / 2.0, a.h / 2.0, b.w / 2.0, b.h / 2.0);
    if p1x == p2x {
        if p1y > p2y {
            r = [p1x, a.y, p2x, b.bottom()];
        } else if p1y < p2y {
            r = [p1x, a.bottom(), p2x, b.y];
        }
        return (r, false);
    }
    if p1y == p2y {
        if p1x > p2x {
            r = [a.x, p1y, b.right(), p2y];
        } else if p1x < p2x {
            r = [a.right(), p1y, b.x, p2y];
        }
        return (r, false);
    }
    let slope_a = a.h / a.w;
    let slope_b = b.h / b.w;
    let slope_prime = (p2y - p1y) / (p2x - p1x);
    let mut found_a = false;
    let mut found_b = false;
    if -slope_a == slope_prime {
        (r[0], r[1]) = if p1x > p2x {
            (a.x, a.bottom())
        } else {
            (a.right(), a.y)
        };
        found_a = true;
    } else if slope_a == slope_prime {
        (r[0], r[1]) = if p1x > p2x {
            (a.x, a.y)
        } else {
            (a.right(), a.bottom())
        };
        found_a = true;
    }
    if -slope_b == slope_prime {
        (r[2], r[3]) = if p2x > p1x {
            (b.x, b.bottom())
        } else {
            (b.right(), b.y)
        };
        found_b = true;
    } else if slope_b == slope_prime {
        (r[2], r[3]) = if p2x > p1x {
            (b.x, b.y)
        } else {
            (b.right(), b.bottom())
        };
        found_b = true;
    }
    if found_a && found_b {
        return (r, false);
    }
    let (dir_a, dir_b) = if p1x > p2x {
        if p1y > p2y {
            (
                cardinal(slope_a, slope_prime, 4),
                cardinal(slope_b, slope_prime, 2),
            )
        } else {
            (
                cardinal(-slope_a, slope_prime, 3),
                cardinal(-slope_b, slope_prime, 1),
            )
        }
    } else if p1y > p2y {
        (
            cardinal(-slope_a, slope_prime, 1),
            cardinal(-slope_b, slope_prime, 3),
        )
    } else {
        (
            cardinal(slope_a, slope_prime, 2),
            cardinal(slope_b, slope_prime, 4),
        )
    };
    let clip = |dir: u8, n: &Node, px: f64, py: f64, hw: f64, hh: f64| match dir {
        1 => (px + -hh / slope_prime, n.y),
        2 => (n.right(), py + hw * slope_prime),
        3 => (px + hh / slope_prime, n.bottom()),
        _ => (n.x, py + -hw * slope_prime),
    };
    if !found_a {
        (r[0], r[1]) = clip(dir_a, a, p1x, p1y, half_wa, half_ha);
    }
    if !found_b {
        (r[2], r[3]) = clip(dir_b, b, p2x, p2y, half_wb, half_hb);
    }
    (r, false)
}

/// `IGeometry.calcSeparationAmount` with `decideDirectionsForOverlappingNodes`: half the move
/// that separates two overlapping rectangles, plus `buffer`.
fn separation(a: &Node, b: &Node, buffer: f64) -> (f64, f64) {
    let dir_x = if a.center_x() < b.center_x() {
        -1.0
    } else {
        1.0
    };
    let dir_y = if a.center_y() < b.center_y() {
        -1.0
    } else {
        1.0
    };
    let mut ox = a.right().min(b.right()) - a.x.max(b.x);
    let mut oy = a.bottom().min(b.bottom()) - a.y.max(b.y);
    if a.x <= b.x && a.right() >= b.right() {
        ox += (b.x - a.x).min(a.right() - b.right());
    } else if b.x <= a.x && b.right() >= a.right() {
        ox += (a.x - b.x).min(b.right() - a.right());
    }
    if a.y <= b.y && a.bottom() >= b.bottom() {
        oy += (b.y - a.y).min(a.bottom() - b.bottom());
    } else if b.y <= a.y && b.bottom() >= a.bottom() {
        oy += (a.y - b.y).min(b.bottom() - a.bottom());
    }
    let mut slope = ((b.center_y() - a.center_y()) / (b.center_x() - a.center_x())).abs();
    if b.center_y() == a.center_y() && b.center_x() == a.center_x() {
        slope = 1.0;
    }
    let mut move_y = slope * ox;
    let mut move_x = oy / slope;
    if ox < move_x {
        move_x = ox;
    } else {
        move_y = oy;
    }
    (
        -dir_x * (move_x / 2.0 + buffer),
        -dir_y * (move_y / 2.0 + buffer),
    )
}

/// The JavaScript `Math.max` of two numbers (NaN wins).
fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

/// `parseInt(Math.floor(v))` for the grid: NaN and infinities become 0, as they cannot index.
fn cell(v: f64) -> i64 {
    let f = v.floor();
    if f.is_finite() { f as i64 } else { 0 }
}

struct Cose {
    nodes: Vec<Node>,
    /// Source and target of each edge.
    edges: Vec<(usize, usize)>,
    total_iterations: usize,
    max_iterations: usize,
    cooling_factor: f64,
    cooling_cycle: f64,
    max_cooling_cycle: f64,
    final_temperature: f64,
    total_displacement: f64,
    old_total_displacement: f64,
    displacement_threshold: f64,
    repulsion_range: f64,
    /// The root graph's bounds after `updateBounds`.
    left: f64,
    top: f64,
}

impl Cose {
    /// `LGraph.updateBounds` on the root graph: the nodes' left and top less the margin (the
    /// right and bottom only size the grid, which naiad does not build).
    fn update_bounds(&mut self) {
        let (mut left, mut top) = (INT_MAX, INT_MAX);
        for n in &self.nodes {
            if left > n.x {
                left = n.x;
            }
            if top > n.y {
                top = n.y;
            }
        }
        self.left = left - MARGIN;
        self.top = top - MARGIN;
    }

    /// `LGraph.updateLeftTop` and `Layout.transform(newLeftTop)`.
    fn transform(&mut self, world: (f64, f64)) {
        let (mut left, mut top) = (INT_MAX, INT_MAX);
        for n in &self.nodes {
            if top > n.y {
                top = n.y;
            }
            if left > n.x {
                left = n.x;
            }
        }
        if top == INT_MAX {
            return;
        }
        let device = (left - MARGIN, top - MARGIN);
        for n in &mut self.nodes {
            n.transform(device, world);
        }
    }

    /// `CoSELayout.branchRadialLayout`.
    fn branch_radial(
        &mut self,
        node: usize,
        parent: Option<usize>,
        start: f64,
        end: f64,
        distance: f64,
        separation: f64,
    ) {
        let mut half = (end - start + 1.0) / 2.0;
        if half < 0.0 {
            half += 180.0;
        }
        let angle = (half + start) % 360.0;
        let teta = angle * (2.0 * std::f64::consts::PI) / 360.0;
        let x = distance * jsmath::cos(teta);
        let y = distance * jsmath::sin(teta);
        self.nodes[node].set_center(x, y);
        let neighbors = self.nodes[node].edges.clone();
        let count = neighbors.len();
        let mut child_count = count;
        let start_index = match parent {
            Some(p) => {
                child_count -= 1;
                // A tree has one edge between a node and its parent.
                let at = neighbors
                    .iter()
                    .position(|&e| self.other_end(e, node) == p)
                    .unwrap_or(0);
                (at + 1) % count
            }
            None => 0,
        };
        let step = (end - start).abs() / child_count as f64;
        let mut branch = 0;
        let mut i = start_index;
        while branch != child_count {
            let other = self.other_end(neighbors[i], node);
            i = (i + 1) % count;
            if Some(other) == parent {
                continue;
            }
            let child_start = (start + branch as f64 * step) % 360.0;
            let child_end = (child_start + step) % 360.0;
            self.branch_radial(
                other,
                Some(node),
                child_start,
                child_end,
                distance + separation,
                separation,
            );
            branch += 1;
        }
    }

    fn other_end(&self, edge: usize, node: usize) -> usize {
        let (s, t) = self.edges[edge];
        if s == node { t } else { s }
    }

    /// `positionNodesRadially` for a forest of one tree.
    fn position_radially(&mut self) {
        // `getFlatForest`: the tree's nodes in BFS order from the first node.
        let n = self.nodes.len();
        let mut order = vec![0];
        let mut seen = vec![false; n];
        seen[0] = true;
        let mut head = 0;
        while head < order.len() {
            let v = order[head];
            head += 1;
            for &e in &self.nodes[v].edges {
                let o = self.other_end(e, v);
                if !seen[o] {
                    seen[o] = true;
                    order.push(o);
                }
            }
        }
        // `findCenterOfTree`: each pass removes every other node (the loop deletes from the
        // list it walks), until one or two remain.
        let mut k = 0;
        while order.len() >> k > 2 {
            k += 1;
        }
        let center = order[(1 << k) - 1];
        // `radialLayout`.
        let mut max_diagonal = INT_MIN;
        for v in &order {
            let nd = &self.nodes[*v];
            let d = (nd.w * nd.w + nd.h * nd.h).sqrt();
            if d > max_diagonal {
                max_diagonal = d;
            }
        }
        let separation = js_max(max_diagonal, EDGE_LENGTH);
        self.branch_radial(center, None, 0.0, 359.0, 0.0, separation);
        // `LGraph.calculateBounds` and the transform to the starting point (0, 0).
        let (mut left, mut right, mut top, mut bottom) = (INT_MAX, -INT_MAX, INT_MAX, -INT_MAX);
        for v in &order {
            let nd = &self.nodes[*v];
            if left > nd.x {
                left = nd.x;
            }
            if right < nd.right() {
                right = nd.right();
            }
            if top > nd.y {
                top = nd.y;
            }
            if bottom < nd.bottom() {
                bottom = nd.bottom();
            }
        }
        let (width, height) = (right - left, bottom - top);
        for v in &order {
            self.nodes[*v].transform((left, top), (0.0, 0.0));
        }
        let point = (0.0 + (left + width - left), 0.0 + (top + height - top));
        self.transform((1200.0 - point.0 / 2.0, 900.0 - point.1 / 2.0));
    }

    /// `FDLayout.calcSpringForce` with `LEdge.updateLength`.
    fn spring_force(&mut self, e: usize) {
        let (s, t) = self.edges[e];
        let (clip, overlap) = clip_points(&self.nodes[t], &self.nodes[s]);
        if overlap {
            return;
        }
        let mut lx = clip[0] - clip[2];
        let mut ly = clip[1] - clip[3];
        if lx.abs() < 1.0 {
            lx = sign(lx);
        }
        if ly.abs() < 1.0 {
            ly = sign(ly);
        }
        let length = (lx * lx + ly * ly).sqrt();
        if length == 0.0 {
            return;
        }
        let force = SPRING * (length - EDGE_LENGTH);
        let fx = force * (lx / length);
        let fy = force * (ly / length);
        self.nodes[s].spring_x += fx;
        self.nodes[s].spring_y += fy;
        self.nodes[t].spring_x -= fx;
        self.nodes[t].spring_y -= fy;
    }

    /// `FDLayout.calcRepulsionForce` (every node has one child: itself).
    fn repulsion_force(&mut self, a: usize, b: usize) {
        let (na, nb) = (&self.nodes[a], &self.nodes[b]);
        let (fx, fy) = if na.intersects(nb) {
            let (ox, oy) = separation(na, nb, EDGE_LENGTH / 2.0);
            // `childrenConstant` is 1 * 1 / (1 + 1).
            (0.5 * (2.0 * ox), 0.5 * (2.0 * oy))
        } else {
            let (clip, _) = clip_points(na, nb);
            let mut dx = clip[2] - clip[0];
            let mut dy = clip[3] - clip[1];
            if dx.abs() < MIN_REPULSION_DIST {
                dx = sign(dx) * MIN_REPULSION_DIST;
            }
            if dy.abs() < MIN_REPULSION_DIST {
                dy = sign(dy) * MIN_REPULSION_DIST;
            }
            let squared = dx * dx + dy * dy;
            let distance = squared.sqrt();
            let force = REPULSION * 1.0 * 1.0 / squared;
            (force * dx / distance, force * dy / distance)
        };
        self.nodes[a].repulsion_x -= fx;
        self.nodes[a].repulsion_y -= fy;
        self.nodes[b].repulsion_x += fx;
        self.nodes[b].repulsion_y += fy;
    }

    /// `updateGrid`: each node's grid cells.
    fn update_grid(&mut self) {
        let (left, top, range) = (self.left, self.top, self.repulsion_range);
        for n in &mut self.nodes {
            n.start_x = cell((n.x - left) / range);
            n.finish_x = cell((n.w + n.x - left) / range);
            n.start_y = cell((n.y - top) / range);
            n.finish_y = cell((n.h + n.y - top) / range);
        }
    }

    /// The surrounding of node `a` as `calculateRepulsionForceOfANode` collects it: later
    /// nodes in the cells around `a` that are within the repulsion range, in the order the grid
    /// walk meets them (column, then row, then node order).
    ///
    /// `by_x` lists the nodes by their first grid column, and `span` is the most columns a node
    /// covers, so only the nodes starting in `[x0 - span, x1]` can share a column with `a`.
    fn surrounding(&self, a: usize, by_x: &[(i64, usize)], span: i64) -> Vec<usize> {
        let na = &self.nodes[a];
        let (x0, x1) = (na.start_x.saturating_sub(1), na.finish_x.saturating_add(1));
        let (y0, y1) = (na.start_y.saturating_sub(1), na.finish_y.saturating_add(1));
        let from = by_x.partition_point(|&(x, _)| x < x0.saturating_sub(span));
        let to = by_x.partition_point(|&(x, _)| x <= x1);
        let mut found: Vec<(i64, i64, usize)> = Vec::new();
        for &(_, b) in &by_x[from..to.max(from)] {
            let nb = &self.nodes[b];
            if b <= a || nb.finish_x < x0 || nb.start_y > y1 || nb.finish_y < y0 {
                continue;
            }
            let dx = (na.center_x() - nb.center_x()).abs() - (na.w / 2.0 + nb.w / 2.0);
            let dy = (na.center_y() - nb.center_y()).abs() - (na.h / 2.0 + nb.h / 2.0);
            if dx <= self.repulsion_range && dy <= self.repulsion_range {
                found.push((nb.start_x.max(x0).max(0), nb.start_y.max(y0).max(0), b));
            }
        }
        found.sort_unstable();
        found.into_iter().map(|(_, _, b)| b).collect()
    }

    /// `CoSENode.move`.
    fn move_node(&mut self, i: usize) {
        let cf = self.cooling_factor;
        let n = &mut self.nodes[i];
        let mut dx = cf * (n.spring_x + n.repulsion_x + 0.0) / 1.0;
        let mut dy = cf * (n.spring_y + n.repulsion_y + 0.0) / 1.0;
        if dx.abs() > cf * MAX_DISPLACEMENT {
            dx = cf * MAX_DISPLACEMENT * sign(dx);
        }
        if dy.abs() > cf * MAX_DISPLACEMENT {
            dy = cf * MAX_DISPLACEMENT * sign(dy);
        }
        n.x += dx;
        n.y += dy;
        self.total_displacement += dx.abs() + dy.abs();
        n.spring_x = 0.0;
        n.spring_y = 0.0;
        n.repulsion_x = 0.0;
        n.repulsion_y = 0.0;
    }

    /// `FDLayout.isConverged`.
    fn is_converged(&mut self) -> bool {
        let oscillating = self.total_iterations as f64 > self.max_iterations as f64 / 3.0
            && (self.total_displacement - self.old_total_displacement).abs() < 2.0;
        let converged = self.total_displacement < self.displacement_threshold;
        self.old_total_displacement = self.total_displacement;
        converged || oscillating
    }

    /// `CoSELayout.tick`: one iteration; true when the layout is done.
    fn tick(&mut self) -> bool {
        self.total_iterations += 1;
        if self.total_iterations == self.max_iterations {
            return true;
        }
        if self.total_iterations.is_multiple_of(CHECK_PERIOD) {
            if self.is_converged() {
                return true;
            }
            self.cooling_cycle += 1.0;
            let exponent = jsmath::log(100.0 * (1.0 - self.final_temperature))
                / jsmath::log(self.max_cooling_cycle);
            self.cooling_factor = js_max(
                1.0 - jsmath::pow(self.cooling_cycle, exponent) / 100.0 * 1.0,
                self.final_temperature,
            );
        }
        self.total_displacement = 0.0;
        self.update_bounds();
        for e in 0..self.edges.len() {
            self.spring_force(e);
        }
        let update = self.total_iterations % GRID_PERIOD == 1;
        let mut by_x = Vec::new();
        let mut span = 0;
        if update {
            self.update_grid();
            by_x = self
                .nodes
                .iter()
                .enumerate()
                .map(|(i, n)| (n.start_x, i))
                .collect();
            by_x.sort_unstable();
            span = self
                .nodes
                .iter()
                .map(|n| n.finish_x.saturating_sub(n.start_x))
                .max()
                .unwrap_or(0);
        }
        for a in 0..self.nodes.len() {
            if update {
                self.nodes[a].surrounding = self.surrounding(a, &by_x, span);
            }
            let around = std::mem::take(&mut self.nodes[a].surrounding);
            for &b in &around {
                self.repulsion_force(a, b);
            }
            self.nodes[a].surrounding = around;
        }
        for i in 0..self.nodes.len() {
            self.move_node(i);
        }
        false
    }
}

/// Lays out a tree: `sizes` are the nodes' widths and heights, `edges` the (parent, child)
/// pairs in the order Mermaid adds them. Returns each node's center.
pub fn layout(sizes: &[(f64, f64)], edges: &[(usize, usize)]) -> Vec<(f64, f64)> {
    let n = sizes.len();
    if n == 0 {
        return Vec::new();
    }
    let mut nodes: Vec<Node> = sizes
        .iter()
        .map(|&(w, h)| Node {
            x: 0.0 - w / 2.0,
            y: 0.0 - h / 2.0,
            w,
            h,
            ..Node::default()
        })
        .collect();
    let mut kept = Vec::new();
    for &(s, t) in edges {
        // cytoscape-cose-bilkent skips loops and second edges between the same nodes.
        if s == t
            || s >= n
            || t >= n
            || kept
                .iter()
                .any(|&(a, b)| (a, b) == (s, t) || (a, b) == (t, s))
        {
            continue;
        }
        nodes[s].edges.push(kept.len());
        nodes[t].edges.push(kept.len());
        kept.push((s, t));
    }
    let max_iterations = (n * 5).max(MAX_ITERATIONS);
    let mut cose = Cose {
        nodes,
        edges: kept,
        total_iterations: 0,
        max_iterations,
        cooling_factor: 1.0,
        cooling_cycle: 0.0,
        // Set by `initParameters`, before `initSpringEmbedder` raises `maxIterations`.
        max_cooling_cycle: MAX_ITERATIONS as f64 / CHECK_PERIOD as f64,
        final_temperature: CHECK_PERIOD as f64 / MAX_ITERATIONS as f64,
        total_displacement: 0.0,
        old_total_displacement: 0.0,
        displacement_threshold: 3.0 * EDGE_LENGTH / 100.0 * n as f64,
        repulsion_range: 2.0 * (0.0 + 1.0) * EDGE_LENGTH,
        left: 0.0,
        top: 0.0,
    };
    cose.position_radially();
    while !cose.tick() {}
    // `doPostLayout`: the drawing's top left (less the margin) to (0, 0).
    cose.transform((0.0, 0.0));
    cose.nodes
        .iter()
        .map(|n| (n.center_x(), n.center_y()))
        .collect()
}

/// cytoscape's endpoints of a straight edge between nodes centered at `source` and `target`
/// (its default 30 by 30 ellipses, no arrows): `(start, end)`, NaN when the centers are closer
/// than the ellipse.
pub fn edge_endpoints(source: (f64, f64), target: (f64, f64)) -> ((f64, f64), (f64, f64)) {
    /// `intersectLineEllipse`.
    fn intersect(from: (f64, f64), center: (f64, f64)) -> (f64, f64) {
        let dx = (center.0 - from.0) / 15.0;
        let dy = (center.1 - from.1) / 15.0;
        let len = (dx * dx + dy * dy).sqrt();
        let new_len = len - 1.0;
        if new_len < 0.0 {
            return (f64::NAN, f64::NAN);
        }
        let p = new_len / len;
        (
            (center.0 - from.0) * p + from.0,
            (center.1 - from.1) * p + from.1,
        )
    }
    /// `shortenIntersection` by 0.
    fn shorten(i: (f64, f64), offset: (f64, f64)) -> (f64, f64) {
        let disp = (i.0 - offset.0, i.1 - offset.1);
        let length = (disp.0 * disp.0 + disp.1 * disp.1).sqrt();
        let mut ratio = (length - 0.0) / length;
        if ratio < 0.0 {
            ratio = 0.00001;
        }
        (offset.0 + ratio * disp.0, offset.1 + ratio * disp.1)
    }
    let end = shorten(intersect(source, target), source);
    let start = shorten(intersect(target, source), target);
    (start, end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lays_out_small_trees() {
        assert_eq!(layout(&[], &[]), []);
        // One node: the margin puts its top left at (15, 15).
        assert_eq!(layout(&[(40.0, 20.0)], &[]), [(35.0, 25.0)]);
        let p = layout(
            &[(40.0, 20.0), (30.0, 30.0), (30.0, 30.0)],
            &[(0, 1), (0, 2)],
        );
        assert!(p.iter().all(|&(x, y)| x.is_finite() && y.is_finite()));
        // The two children end up on opposite sides of the root.
        assert!((p[1].0 - p[0].0) * (p[2].0 - p[0].0) < 0.0);
    }
}
