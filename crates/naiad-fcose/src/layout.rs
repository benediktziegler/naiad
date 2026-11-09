// Ported from cytoscape-fcose 2.2.0, `src/fcose/cose.js`; cose-base 2.2.0,
// `src/CoSELayout.js` and `src/CoSENode.js`; and layout-base 2.0.1, `src/Layout.js`,
// `src/LGraphManager.js`, `src/LGraph.js`, `src/LNode.js`, `src/LEdge.js` and `src/fd/*.js`.
// cytoscape-fcose, cose-base and layout-base: Copyright (c) 2018 - present, iVis-at-Bilkent.
// MIT License (see THIRD_PARTY_NOTICES).

//! The CoSE spring embedder on fcose's path: the graph manager's structures, the forces and
//! the cooling schedule.

use std::collections::HashSet;

use crate::constraints::{self, Vars};
use crate::fdlibm;
use crate::geometry::{Rect, clip_points, js_max, separation_amount, sign};
use crate::omap::OMap;
use crate::{Constraints, EdgeSpec, Error, MAX_GRID_CELLS, NodeSpec, Options};

/// `Integer.MAX_VALUE`.
const INT_MAX: f64 = 2_147_483_647.0;
/// `LayoutConstants.DEFAULT_GRAPH_MARGIN`.
const GRAPH_MARGIN: f64 = 15.0;
/// `LayoutConstants.SIMPLE_NODE_SIZE`.
const SIMPLE_NODE_SIZE: f64 = 40.0;
/// `LayoutConstants.EMPTY_COMPOUND_NODE_SIZE`.
const EMPTY_COMPOUND_NODE_SIZE: f64 = 40.0;
/// `FDLayoutConstants.CONVERGENCE_CHECK_PERIOD`.
const CONVERGENCE_CHECK_PERIOD: u64 = 100;
/// `FDLayoutConstants.GRID_CALCULATION_CHECK_PERIOD`.
const GRID_CALCULATION_CHECK_PERIOD: u64 = 10;
/// `FDLayoutConstants.ADAPTATION_LOWER_NODE_LIMIT` and `..._UPPER_...`.
const ADAPTATION_LOWER: f64 = 1000.0;
const ADAPTATION_UPPER: f64 = 5000.0;
/// `FDLayoutConstants.COOLING_ADAPTATION_FACTOR`.
const COOLING_ADAPTATION_FACTOR: f64 = 0.33;
/// `FDLayoutConstants.MAX_NODE_DISPLACEMENT_INCREMENTAL`.
const MAX_NODE_DISPLACEMENT_INCREMENTAL: f64 = 100.0;

/// A layout node (`CoSENode`).
#[derive(Debug, Clone)]
pub(crate) struct Node {
    pub id: String,
    pub rect: Rect,
    pub owner: usize,
    pub child: Option<usize>,
    pub edges: Vec<usize>,
    pub repulsion: f64,
    pub padding: f64,
    pub spring: (f64, f64),
    pub repulsion_force: (f64, f64),
    pub gravitation: (f64, f64),
    pub displacement: (f64, f64),
    pub grid: [f64; 4],
    pub surrounding: Vec<usize>,
    pub no_of_children: f64,
    pub estimated_size: f64,
    pub depth: f64,
}

/// A graph: the root or a compound node's children (`LGraph`).
#[derive(Debug, Clone)]
pub(crate) struct Graph {
    pub nodes: Vec<usize>,
    pub edges: Vec<usize>,
    /// The compound node it belongs to (`None` for the root, whose parent is a node without
    /// padding).
    pub parent: Option<usize>,
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
    pub estimated_size: f64,
}

/// A layout edge (`CoSEEdge`).
#[derive(Debug, Clone)]
pub(crate) struct Edge {
    pub source: usize,
    pub target: usize,
    pub ideal_length: f64,
    pub elasticity: f64,
    pub inter_graph: bool,
    pub lca: usize,
    pub source_in_lca: usize,
    pub target_in_lca: usize,
    pub length: f64,
    pub length_x: f64,
    pub length_y: f64,
}

/// The layout's state (`CoSELayout` with its graph manager).
pub(crate) struct Layout {
    pub nodes: Vec<Node>,
    pub graphs: Vec<Graph>,
    pub edges: Vec<Edge>,
    /// `getAllNodes()`: the nodes of every graph, graph by graph.
    pub all_nodes: Vec<usize>,
    /// `getAllEdges()`: the edges of every graph, then the inter-graph edges.
    pub all_edges: Vec<usize>,
    pub gravity_nodes: Vec<usize>,
    pub id_to_node: OMap<usize>,
    // FDLayout's constants as fcose sets them.
    pub default_edge_length: f64,
    pub min_repulsion_dist: f64,
    pub max_iterations: f64,
    pub nesting_factor: f64,
    // FDLayout and CoSELayout state.
    pub ideal_edge_length: f64,
    pub gravity_constant: f64,
    pub compound_gravity_constant: f64,
    pub gravity_range_factor: f64,
    pub compound_gravity_range_factor: f64,
    pub cooling_factor: f64,
    pub initial_cooling_factor: f64,
    pub max_node_displacement: f64,
    pub total_displacement: f64,
    pub old_total_displacement: f64,
    pub total_displacement_threshold: f64,
    pub total_iterations: u64,
    /// The work done so far, in naiad's units (node and edge visits, repulsion pairs, grid
    /// cells).
    pub work: f64,
    /// The work after which the layout stops with [`Error::TooMuchWork`].
    pub max_work: f64,
    /// The work of one tick besides the repulsion (nodes, edges and constraints).
    pub tick_work: f64,
    pub repulsion_range: f64,
    pub cooling_cycle: f64,
    pub max_cooling_cycle: f64,
    pub grid: Vec<Vec<Vec<usize>>>,
    pub grid_height: usize,
}

/// `parseInt(Math.ceil(v))` as an array length: an error where `new Array` throws.
fn array_length(v: f64) -> Result<usize, Error> {
    let v = v.ceil();
    if !v.is_finite() || !(0.0..1e21).contains(&v) || v > 4_294_967_295.0 {
        return Err(Error::InvalidArrayLength);
    }
    Ok(v as usize)
}

/// `parseInt(Math.floor(v))` (`NaN` stays `NaN`; the grid loops then do nothing).
fn floor_int(v: f64) -> f64 {
    let v = v.floor();
    if v.is_finite() { v } else { f64::NAN }
}

impl Layout {
    fn graph_margin(&self, g: usize) -> f64 {
        self.graphs[g]
            .parent
            .map_or(GRAPH_MARGIN, |p| self.nodes[p].padding)
    }

    /// `LGraph.updateBounds(true)`.
    fn update_graph_bounds(&mut self, g: usize) {
        let (mut left, mut right, mut top, mut bottom) = (INT_MAX, -INT_MAX, INT_MAX, -INT_MAX);
        for k in 0..self.graphs[g].nodes.len() {
            let n = self.graphs[g].nodes[k];
            if self.nodes[n].child.is_some() {
                self.update_node_bounds(n);
            }
            let r = self.nodes[n].rect;
            if left > r.x {
                left = r.x;
            }
            if right < r.right() {
                right = r.right();
            }
            if top > r.y {
                top = r.y;
            }
            if bottom < r.bottom() {
                bottom = r.bottom();
            }
        }
        let margin = self.graph_margin(g);
        let (w, h) = (right - left, bottom - top);
        let gr = &mut self.graphs[g];
        gr.left = left - margin;
        gr.right = left + w + margin;
        gr.top = top - margin;
        gr.bottom = top + h + margin;
    }

    /// `LNode.updateBounds`.
    fn update_node_bounds(&mut self, n: usize) {
        let Some(c) = self.nodes[n].child else { return };
        if self.graphs[c].nodes.is_empty() {
            return;
        }
        self.update_graph_bounds(c);
        let g = &self.graphs[c];
        let (l, t, w, h) = (g.left, g.top, g.right - g.left, g.bottom - g.top);
        let r = &mut self.nodes[n].rect;
        r.x = l;
        r.y = t;
        r.width = w;
        r.height = h;
    }

    /// `LGraphManager.updateBounds`.
    fn update_bounds(&mut self) {
        self.update_graph_bounds(0);
    }

    /// `LEdge.getOtherEndInGraph`.
    fn other_end_in_graph(&self, e: usize, node: usize, graph: usize) -> Option<usize> {
        let edge = &self.edges[e];
        let mut other = if edge.source == node {
            edge.target
        } else {
            edge.source
        };
        loop {
            let owner = self.nodes[other].owner;
            if owner == graph {
                return Some(other);
            }
            if owner == 0 {
                return None;
            }
            other = self.graphs[owner].parent?;
        }
    }

    /// `LNode.withChildren`, in the Set's order.
    fn with_children(&self, n: usize, out: &mut Vec<usize>, seen: &mut HashSet<usize>) {
        if seen.insert(n) {
            out.push(n);
        }
        if let Some(c) = self.nodes[n].child {
            for &m in &self.graphs[c].nodes {
                self.with_children(m, out, seen);
            }
        }
    }

    /// `LGraph.updateConnected`, returning `isConnected`.
    fn graph_connected(&self, g: usize) -> bool {
        let graph = &self.graphs[g];
        if graph.nodes.is_empty() {
            return true;
        }
        let mut queue = std::collections::VecDeque::new();
        let mut visited: HashSet<usize> = HashSet::new();
        let mut first = Vec::new();
        self.with_children(graph.nodes[0], &mut first, &mut HashSet::new());
        for n in first {
            queue.push_back(n);
            visited.insert(n);
        }
        while let Some(current) = queue.pop_front() {
            for &e in &self.nodes[current].edges {
                if let Some(nb) = self.other_end_in_graph(e, current, g)
                    && !visited.contains(&nb)
                {
                    let mut kids = Vec::new();
                    self.with_children(nb, &mut kids, &mut HashSet::new());
                    for k in kids {
                        queue.push_back(k);
                        visited.insert(k);
                    }
                }
            }
        }
        visited.len() >= graph.nodes.len()
            && visited
                .iter()
                .filter(|&&v| self.nodes[v].owner == g)
                .count()
                == graph.nodes.len()
    }

    /// `LNode.getNoOfChildren`.
    fn no_of_children(&self, n: usize) -> f64 {
        let mut count = 0.0;
        match self.nodes[n].child {
            None => count = 1.0,
            Some(c) => {
                for &m in &self.graphs[c].nodes {
                    count += self.no_of_children(m);
                }
            }
        }
        if count == 0.0 { 1.0 } else { count }
    }

    /// `LGraphManager.calcLowestCommonAncestors`.
    fn calc_lowest_common_ancestors(&mut self) {
        for k in 0..self.all_edges.len() {
            let e = self.all_edges[k];
            let (source, target) = (self.edges[e].source, self.edges[e].target);
            let mut lca = None;
            let mut source_in_lca = source;
            let mut target_in_lca = target;
            if source == target {
                lca = Some(self.nodes[source].owner);
            } else {
                let mut source_graph = self.nodes[source].owner;
                while lca.is_none() {
                    target_in_lca = target;
                    let mut target_graph = self.nodes[target].owner;
                    while lca.is_none() {
                        if target_graph == source_graph {
                            lca = Some(target_graph);
                            break;
                        }
                        if target_graph == 0 {
                            break;
                        }
                        let Some(p) = self.graphs[target_graph].parent else {
                            break;
                        };
                        target_in_lca = p;
                        target_graph = self.nodes[p].owner;
                    }
                    if source_graph == 0 {
                        break;
                    }
                    if lca.is_none() {
                        let Some(p) = self.graphs[source_graph].parent else {
                            break;
                        };
                        source_in_lca = p;
                        source_graph = self.nodes[p].owner;
                    }
                }
            }
            let edge = &mut self.edges[e];
            edge.lca = lca.unwrap_or(0);
            edge.source_in_lca = source_in_lca;
            edge.target_in_lca = target_in_lca;
        }
    }

    /// `LGraphManager.calcInclusionTreeDepths`.
    fn calc_depths(&mut self, g: usize, depth: f64) {
        for k in 0..self.graphs[g].nodes.len() {
            let n = self.graphs[g].nodes[k];
            self.nodes[n].depth = depth;
            if let Some(c) = self.nodes[n].child {
                self.calc_depths(c, depth + 1.0);
            }
        }
    }

    /// `LGraph.calcEstimatedSize`.
    fn graph_estimated_size(&mut self, g: usize) -> f64 {
        let mut size = 0.0;
        for k in 0..self.graphs[g].nodes.len() {
            let n = self.graphs[g].nodes[k];
            size += self.node_estimated_size(n);
        }
        let est = if size == 0.0 {
            EMPTY_COMPOUND_NODE_SIZE
        } else {
            size / (self.graphs[g].nodes.len() as f64).sqrt()
        };
        self.graphs[g].estimated_size = est;
        est
    }

    /// `LNode.calcEstimatedSize`.
    fn node_estimated_size(&mut self, n: usize) -> f64 {
        match self.nodes[n].child {
            None => {
                let r = self.nodes[n].rect;
                self.nodes[n].estimated_size = (r.width + r.height) / 2.0;
            }
            Some(c) => {
                let est = self.graph_estimated_size(c);
                let node = &mut self.nodes[n];
                node.estimated_size = est;
                node.rect.width = est;
                node.rect.height = est;
            }
        }
        self.nodes[n].estimated_size
    }

    /// `LGraph.getInclusionTreeDepth`.
    fn graph_depth(&self, g: usize) -> f64 {
        match self.graphs[g].parent {
            Some(p) if g != 0 => self.nodes[p].depth,
            _ => 1.0,
        }
    }

    /// `FDLayout.calcIdealEdgeLengths`.
    fn calc_ideal_edge_lengths(&mut self) {
        for k in 0..self.all_edges.len() {
            let e = self.all_edges[k];
            let edge = &self.edges[e];
            if !edge.inter_graph {
                continue;
            }
            let original = edge.ideal_length;
            let size_s = self.nodes[edge.source_in_lca].estimated_size;
            let size_t = self.nodes[edge.target_in_lca].estimated_size;
            let lca_depth = self.graph_depth(edge.lca);
            let depths = self.nodes[edge.source].depth + self.nodes[edge.target].depth;
            let mut ideal = original + (size_s + size_t - 2.0 * SIMPLE_NODE_SIZE);
            ideal += original * self.nesting_factor * (depths - 2.0 * lca_depth);
            self.edges[e].ideal_length = ideal;
        }
    }

    /// `FDLayout.calcSpringForce`.
    fn calc_spring_force(&mut self, e: usize) {
        let (s, t) = (self.edges[e].source, self.edges[e].target);
        let (clip, overlapping) = clip_points(&self.nodes[t].rect, &self.nodes[s].rect);
        if overlapping {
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
        let edge = &mut self.edges[e];
        edge.length_x = lx;
        edge.length_y = ly;
        edge.length = length;
        if length == 0.0 {
            return;
        }
        let force = edge.elasticity * (length - edge.ideal_length);
        let fx = force * (lx / length);
        let fy = force * (ly / length);
        self.nodes[s].spring.0 += fx;
        self.nodes[s].spring.1 += fy;
        self.nodes[t].spring.0 -= fx;
        self.nodes[t].spring.1 -= fy;
    }

    /// `FDLayout.calcRepulsionForce`.
    fn calc_repulsion_force(&mut self, a: usize, b: usize) {
        let (ra, rb) = (self.nodes[a].rect, self.nodes[b].rect);
        let (na, nb) = (self.nodes[a].no_of_children, self.nodes[b].no_of_children);
        if ra.intersects(&rb) {
            let o = separation_amount(&ra, &rb, self.default_edge_length / 2.0);
            let (fx, fy) = (2.0 * o[0], 2.0 * o[1]);
            let c = na * nb / (na + nb);
            self.nodes[a].repulsion_force.0 -= c * fx;
            self.nodes[a].repulsion_force.1 -= c * fy;
            self.nodes[b].repulsion_force.0 += c * fx;
            self.nodes[b].repulsion_force.1 += c * fy;
        } else {
            let (clip, _) = clip_points(&ra, &rb);
            let mut dx = clip[2] - clip[0];
            let mut dy = clip[3] - clip[1];
            if dx.abs() < self.min_repulsion_dist {
                dx = sign(dx) * self.min_repulsion_dist;
            }
            if dy.abs() < self.min_repulsion_dist {
                dy = sign(dy) * self.min_repulsion_dist;
            }
            let d2 = dx * dx + dy * dy;
            let d = d2.sqrt();
            let force =
                (self.nodes[a].repulsion / 2.0 + self.nodes[b].repulsion / 2.0) * na * nb / d2;
            let fx = force * dx / d;
            let fy = force * dy / d;
            self.nodes[a].repulsion_force.0 -= fx;
            self.nodes[a].repulsion_force.1 -= fy;
            self.nodes[b].repulsion_force.0 += fx;
            self.nodes[b].repulsion_force.1 += fy;
        }
    }

    /// `FDLayout.calcGrid` and `updateGrid`.
    fn update_grid(&mut self) -> Result<(), Error> {
        let root = &self.graphs[0];
        let (left, top) = (root.left, root.top);
        let size_x = array_length((root.right - root.left) / self.repulsion_range)?;
        let size_y = if size_x > 0 {
            array_length((root.bottom - root.top) / self.repulsion_range)?
        } else {
            0
        };
        if size_x as f64 * size_y as f64 > MAX_GRID_CELLS {
            return Err(Error::TooLarge);
        }
        // Empty cells are cheap: a sixteenth of a unit each.
        self.work += size_x as f64 * size_y as f64 / 16.0;
        if self.work > self.max_work {
            return Err(Error::TooMuchWork);
        }
        self.grid = vec![vec![Vec::new(); size_y]; size_x];
        self.grid_height = size_y;
        for k in 0..self.all_nodes.len() {
            let n = self.all_nodes[k];
            let r = self.nodes[n].rect;
            let range = self.repulsion_range;
            let sx = floor_int((r.x - left) / range);
            let fx = floor_int((r.width + r.x - left) / range);
            let sy = floor_int((r.y - top) / range);
            let fy = floor_int((r.height + r.y - top) / range);
            self.work += (fx - sx + 1.0).max(0.0) * (fy - sy + 1.0).max(0.0);
            if self.work > self.max_work {
                return Err(Error::TooMuchWork);
            }
            let mut i = sx;
            while i <= fx {
                let mut j = sy;
                while j <= fy {
                    if i >= 0.0 && j >= 0.0 && (i as usize) < size_x && (j as usize) < size_y {
                        self.grid[i as usize][j as usize].push(n);
                    }
                    self.nodes[n].grid = [sx, fx, sy, fy];
                    j += 1.0;
                }
                i += 1.0;
            }
        }
        Ok(())
    }

    /// `FDLayout.calculateRepulsionForceOfANode`.
    fn repulsion_of_node(&mut self, a: usize, processed: &[bool], update: bool) {
        if update {
            let mut surrounding: Vec<usize> = Vec::new();
            let mut in_surrounding: HashSet<usize> = HashSet::new();
            let [sx, fx, sy, fy] = self.nodes[a].grid;
            // Bounded: the grid's cells were counted when it was built.
            self.work += (fx - sx + 3.0).max(0.0) * (fy - sy + 3.0).max(0.0);
            let mut i = sx - 1.0;
            while i < fx + 2.0 {
                let mut j = sy - 1.0;
                while j < fy + 2.0 {
                    if !(i < 0.0
                        || j < 0.0
                        || i >= self.grid.len() as f64
                        || j >= self.grid_height as f64)
                    {
                        self.work += self.grid[i as usize][j as usize].len() as f64;
                        for k in 0..self.grid[i as usize][j as usize].len() {
                            let b = self.grid[i as usize][j as usize][k];
                            if self.nodes[a].owner != self.nodes[b].owner || a == b {
                                continue;
                            }
                            if !processed[b] && !in_surrounding.contains(&b) {
                                let (na, nb) = (&self.nodes[a].rect, &self.nodes[b].rect);
                                let dx = (na.center_x() - nb.center_x()).abs()
                                    - (na.width / 2.0 + nb.width / 2.0);
                                let dy = (na.center_y() - nb.center_y()).abs()
                                    - (na.height / 2.0 + nb.height / 2.0);
                                if dx <= self.repulsion_range && dy <= self.repulsion_range {
                                    in_surrounding.insert(b);
                                    surrounding.push(b);
                                }
                            }
                        }
                    }
                    j += 1.0;
                }
                i += 1.0;
            }
            self.nodes[a].surrounding = surrounding;
        }
        self.work += self.nodes[a].surrounding.len() as f64;
        for k in 0..self.nodes[a].surrounding.len() {
            let b = self.nodes[a].surrounding[k];
            self.calc_repulsion_force(a, b);
        }
    }

    /// `FDLayout.calcRepulsionForces` with the grid variant.
    fn calc_repulsion_forces(&mut self) -> Result<(), Error> {
        let update = self.total_iterations % GRID_CALCULATION_CHECK_PERIOD == 1;
        if update {
            self.update_grid()?;
        }
        let mut processed = vec![false; self.nodes.len()];
        for k in 0..self.all_nodes.len() {
            let a = self.all_nodes[k];
            self.repulsion_of_node(a, &processed, update);
            processed[a] = true;
        }
        if self.work > self.max_work {
            return Err(Error::TooMuchWork);
        }
        Ok(())
    }

    /// `FDLayout.calcGravitationalForce`.
    fn calc_gravitational_force(&mut self, n: usize) {
        let owner = self.nodes[n].owner;
        let g = &self.graphs[owner];
        let cx = (g.right + g.left) / 2.0;
        let cy = (g.top + g.bottom) / 2.0;
        let r = self.nodes[n].rect;
        let dx = r.center_x() - cx;
        let dy = r.center_y() - cy;
        let ax = dx.abs() + r.width / 2.0;
        let ay = dy.abs() + r.height / 2.0;
        if owner == 0 {
            let est = g.estimated_size * self.gravity_range_factor;
            if ax > est || ay > est {
                self.nodes[n].gravitation =
                    (-self.gravity_constant * dx, -self.gravity_constant * dy);
            }
        } else {
            let est = g.estimated_size * self.compound_gravity_range_factor;
            if ax > est || ay > est {
                self.nodes[n].gravitation = (
                    -self.gravity_constant * dx * self.compound_gravity_constant,
                    -self.gravity_constant * dy * self.compound_gravity_constant,
                );
            }
        }
    }

    /// `CoSENode.propogateDisplacementToChildren`.
    fn propagate_displacement(&mut self, n: usize, dx: f64, dy: f64) {
        let Some(c) = self.nodes[n].child else { return };
        for k in 0..self.graphs[c].nodes.len() {
            let m = self.graphs[c].nodes[k];
            if self.nodes[m].child.is_none() {
                self.nodes[m].displacement.0 += dx;
                self.nodes[m].displacement.1 += dy;
            } else {
                self.propagate_displacement(m, dx, dy);
            }
        }
    }

    /// `CoSENode.calculateDisplacement`.
    fn calculate_displacement(&mut self, n: usize) {
        let cf = self.cooling_factor;
        let max = self.max_node_displacement;
        let node = &mut self.nodes[n];
        node.displacement.0 += cf * (node.spring.0 + node.repulsion_force.0 + node.gravitation.0)
            / node.no_of_children;
        node.displacement.1 += cf * (node.spring.1 + node.repulsion_force.1 + node.gravitation.1)
            / node.no_of_children;
        if node.displacement.0.abs() > cf * max {
            node.displacement.0 = cf * max * sign(node.displacement.0);
        }
        if node.displacement.1.abs() > cf * max {
            node.displacement.1 = cf * max * sign(node.displacement.1);
        }
        let (dx, dy) = node.displacement;
        if let Some(c) = node.child
            && !self.graphs[c].nodes.is_empty()
        {
            self.propagate_displacement(n, dx, dy);
        }
    }

    /// `CoSENode.move`.
    fn move_node(&mut self, n: usize) {
        let simple = self.nodes[n]
            .child
            .is_none_or(|c| self.graphs[c].nodes.is_empty());
        let node = &mut self.nodes[n];
        if simple {
            node.rect.x += node.displacement.0;
            node.rect.y += node.displacement.1;
            self.total_displacement += node.displacement.0.abs() + node.displacement.1.abs();
        }
        node.spring = (0.0, 0.0);
        node.repulsion_force = (0.0, 0.0);
        node.gravitation = (0.0, 0.0);
        node.displacement = (0.0, 0.0);
    }

    /// `FDLayout.isConverged`.
    fn is_converged(&mut self) -> bool {
        let oscillating = self.total_iterations as f64 > self.max_iterations / 3.0
            && (self.total_displacement - self.old_total_displacement).abs() < 2.0;
        let converged = self.total_displacement < self.total_displacement_threshold;
        self.old_total_displacement = self.total_displacement;
        converged || oscillating
    }

    /// `CoSELayout.tick`: true when the layout ends.
    fn tick(
        &mut self,
        c: &Constraints,
        vars: &mut Option<Vars>,
        random: &mut dyn FnMut() -> f64,
    ) -> Result<bool, Error> {
        self.total_iterations += 1;
        self.work += self.tick_work;
        if self.work > self.max_work {
            return Err(Error::TooMuchWork);
        }
        if self.total_iterations as f64 == self.max_iterations {
            return Ok(true);
        }
        if self
            .total_iterations
            .is_multiple_of(CONVERGENCE_CHECK_PERIOD)
        {
            if self.is_converged() {
                return Ok(true);
            }
            self.cooling_cycle += 1.0;
            let final_temperature = 0.04;
            self.cooling_factor = js_max(
                self.initial_cooling_factor
                    - fdlibm::pow(
                        self.cooling_cycle,
                        fdlibm::log(100.0 * (self.initial_cooling_factor - final_temperature))
                            / fdlibm::log(self.max_cooling_cycle),
                    ) / 100.0,
                final_temperature,
            );
        }
        self.total_displacement = 0.0;
        self.update_bounds();
        for k in 0..self.all_edges.len() {
            let e = self.all_edges[k];
            self.calc_spring_force(e);
        }
        self.calc_repulsion_forces()?;
        for k in 0..self.gravity_nodes.len() {
            let n = self.gravity_nodes[k];
            self.calc_gravitational_force(n);
        }
        for k in 0..self.all_nodes.len() {
            let n = self.all_nodes[k];
            self.calculate_displacement(n);
        }
        constraints::update_displacements(self, c, vars.as_mut(), random)?;
        for k in 0..self.all_nodes.len() {
            let n = self.all_nodes[k];
            self.move_node(n);
        }
        Ok(false)
    }
}

/// fcose's CoSE layout of the graph, from the given positions, with the constraints. The
/// result is the rectangle of every node, in the order of `nodes`, before fcose relocates
/// them (see [`crate::relocate`]).
///
/// # Errors
///
/// Where fcose throws: an invalid grid size ([`Error::InvalidArrayLength`]) or a constraint
/// on an unknown node; and [`Error::TooLarge`] for a grid naiad will not allocate.
pub fn cose(
    nodes: &[NodeSpec],
    edges: &[EdgeSpec],
    constraints: &Constraints,
    options: &Options,
    random: &mut dyn FnMut() -> f64,
) -> Result<Vec<crate::Rect>, Error> {
    let mut l = Layout {
        nodes: Vec::with_capacity(nodes.len()),
        graphs: vec![Graph {
            nodes: Vec::new(),
            edges: Vec::new(),
            parent: None,
            left: 0.0,
            right: 0.0,
            top: 0.0,
            bottom: 0.0,
            estimated_size: 0.0,
        }],
        edges: Vec::new(),
        all_nodes: Vec::new(),
        all_edges: Vec::new(),
        gravity_nodes: Vec::new(),
        id_to_node: OMap::default(),
        default_edge_length: 50.0,
        min_repulsion_dist: 5.0,
        max_iterations: options.num_iter,
        nesting_factor: options.nesting_factor,
        ideal_edge_length: 50.0,
        gravity_constant: options.gravity,
        compound_gravity_constant: options.gravity_compound,
        gravity_range_factor: options.gravity_range,
        compound_gravity_range_factor: options.gravity_range_compound,
        cooling_factor: options.initial_energy,
        initial_cooling_factor: options.initial_energy,
        max_node_displacement: 0.0,
        total_displacement: 0.0,
        old_total_displacement: 0.0,
        total_displacement_threshold: 0.0,
        total_iterations: 0,
        work: 0.0,
        max_work: options.max_work,
        tick_work: 0.0,
        repulsion_range: 0.0,
        cooling_cycle: 0.0,
        max_cooling_cycle: 0.0,
        grid: Vec::new(),
        grid_height: 0,
    };
    // processChildrenList: the top-most nodes, then each compound's children, depth first.
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    let mut top = Vec::new();
    for (i, n) in nodes.iter().enumerate() {
        match n.parent {
            Some(p) if p < nodes.len() && p != i => children[p].push(i),
            _ => top.push(i),
        }
    }
    let mut index = vec![usize::MAX; nodes.len()];
    fn add(
        l: &mut Layout,
        graph: usize,
        list: &[usize],
        specs: &[NodeSpec],
        children: &[Vec<usize>],
        index: &mut [usize],
        options: &Options,
    ) {
        for &i in list {
            if index[i] != usize::MAX {
                continue;
            }
            let s = &specs[i];
            let n = l.nodes.len();
            index[i] = n;
            l.nodes.push(Node {
                id: s.id.clone(),
                rect: Rect {
                    x: s.center.0 - s.size.0 / 2.0,
                    y: s.center.1 - s.size.1 / 2.0,
                    width: s.size.0,
                    height: s.size.1,
                },
                owner: graph,
                child: None,
                edges: Vec::new(),
                repulsion: options.node_repulsion,
                padding: s.padding,
                spring: (0.0, 0.0),
                repulsion_force: (0.0, 0.0),
                gravitation: (0.0, 0.0),
                displacement: (0.0, 0.0),
                grid: [0.0; 4],
                surrounding: Vec::new(),
                no_of_children: 1.0,
                estimated_size: 0.0,
                depth: 0.0,
            });
            if l.nodes[n].rect.x.is_nan() {
                l.nodes[n].rect.x = 0.0;
            }
            if l.nodes[n].rect.y.is_nan() {
                l.nodes[n].rect.y = 0.0;
            }
            l.graphs[graph].nodes.push(n);
            l.id_to_node.set(&s.id, n);
            if !children[i].is_empty() {
                let g = l.graphs.len();
                l.graphs.push(Graph {
                    nodes: Vec::new(),
                    edges: Vec::new(),
                    parent: Some(n),
                    left: 0.0,
                    right: 0.0,
                    top: 0.0,
                    bottom: 0.0,
                    estimated_size: 0.0,
                });
                l.nodes[n].child = Some(g);
                add(l, g, &children[i], specs, children, index, options);
            }
        }
    }
    add(&mut l, 0, &top, nodes, &children, &mut index, options);
    // A parent cycle leaves nodes out; cytoscape has none.
    // processEdges.
    let mut inter = Vec::new();
    let mut total = 0.0;
    let mut count = 0.0;
    for e in edges {
        let (Some(&s), Some(&t)) = (index.get(e.source), index.get(e.target)) else {
            continue;
        };
        if s == usize::MAX || t == usize::MAX || s == t {
            continue;
        }
        let between = l.nodes[s]
            .edges
            .iter()
            .any(|&x| l.edges[x].source == t || l.edges[x].target == t);
        if between {
            continue;
        }
        let k = l.edges.len();
        let inter_graph = l.nodes[s].owner != l.nodes[t].owner;
        l.edges.push(Edge {
            source: s,
            target: t,
            ideal_length: e.ideal_length,
            elasticity: e.elasticity,
            inter_graph,
            lca: 0,
            source_in_lca: s,
            target_in_lca: t,
            length: 0.0,
            length_x: 0.0,
            length_y: 0.0,
        });
        if inter_graph {
            inter.push(k);
        } else {
            let g = l.nodes[s].owner;
            l.graphs[g].edges.push(k);
        }
        l.nodes[s].edges.push(k);
        l.nodes[t].edges.push(k);
        total += e.ideal_length;
        count += 1.0;
    }
    l.default_edge_length = if count > 0.0 { total / count } else { 50.0 };
    l.min_repulsion_dist = l.default_edge_length / 10.0;
    l.all_nodes = l.graphs.iter().flat_map(|g| g.nodes.clone()).collect();
    l.all_edges = l
        .graphs
        .iter()
        .flat_map(|g| g.edges.clone())
        .chain(inter)
        .collect();
    let mut out: Vec<Rect> = Vec::with_capacity(nodes.len());
    // runLayout: no nodes, no layout.
    if !l.graphs[0].nodes.is_empty() {
        run(&mut l, constraints, random)?;
    }
    for &i in &index {
        out.push(if i == usize::MAX {
            Rect::default()
        } else {
            l.nodes[i].rect
        });
    }
    Ok(out)
}

/// `CoSELayout.initParameters`, `classicLayout` and `runSpringEmbedder`.
fn run(l: &mut Layout, c: &Constraints, random: &mut dyn FnMut() -> f64) -> Result<(), Error> {
    l.ideal_edge_length = if l.default_edge_length < 10.0 {
        10.0
    } else {
        l.default_edge_length
    };
    // calculateNodesToApplyGravitationTo.
    let mut gravity = Vec::new();
    for g in 0..l.graphs.len() {
        if !l.graph_connected(g) {
            gravity.extend(l.graphs[g].nodes.iter().copied());
        }
    }
    l.gravity_nodes = gravity;
    for k in 0..l.all_nodes.len() {
        let n = l.all_nodes[k];
        l.nodes[n].no_of_children = l.no_of_children(n);
    }
    l.calc_lowest_common_ancestors();
    l.calc_depths(0, 1.0);
    l.graph_estimated_size(0);
    l.calc_ideal_edge_lengths();
    let constrained = c.alignment.as_ref().map_or(0, |a| {
        a.vertical
            .iter()
            .chain(&a.horizontal)
            .flatten()
            .map(Vec::len)
            .sum()
    }) + c.relative.as_ref().map_or(0, Vec::len);
    l.tick_work = (l.nodes.len() + l.all_edges.len() + constrained) as f64;
    let mut vars = None;
    if c.alignment.is_some() || c.relative.is_some() {
        constraints::handle_constraints(l, c)?;
        vars = constraints::init_vars(l, c)?;
    }
    // initSpringEmbedder, incremental.
    let s = l.all_nodes.len() as f64;
    if s > ADAPTATION_LOWER {
        l.cooling_factor = (l.cooling_factor * COOLING_ADAPTATION_FACTOR).max(
            l.cooling_factor
                - (s - ADAPTATION_LOWER) / (ADAPTATION_UPPER - ADAPTATION_LOWER)
                    * l.cooling_factor
                    * (1.0 - COOLING_ADAPTATION_FACTOR),
        );
    }
    l.max_node_displacement = MAX_NODE_DISPLACEMENT_INCREMENTAL;
    l.max_iterations = (s * 5.0).max(l.max_iterations);
    l.total_displacement_threshold = 3.0 * l.default_edge_length / 100.0 * s;
    l.repulsion_range = 2.0 * l.ideal_edge_length;
    l.cooling_cycle = 0.0;
    l.max_cooling_cycle = l.max_iterations / CONVERGENCE_CHECK_PERIOD as f64;
    while !l.tick(c, &mut vars, random)? {}
    l.update_bounds();
    Ok(())
}
