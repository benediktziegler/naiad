// Ported from cytoscape-fcose 2.2.0, `src/fcose/index.js` (the options and their defaults) and
// `src/fcose/aux.js` (`relocateComponent`).
// cytoscape-fcose: Copyright (c) 2018 - present, iVis-at-Bilkent. MIT License (see
// THIRD_PARTY_NOTICES).

//! The fcose force-directed layout for naiad, a Rust port of [Mermaid](https://mermaid.js.org).
//!
//! Mermaid 12 lays out architecture diagrams with cytoscape's fcose layout
//! (`cytoscape-fcose` 2.2.0), which runs the CoSE spring embedder of `cose-base` 2.2.0 on the
//! graph structures of `layout-base` 2.0.1. This crate ports the path Mermaid takes through
//! them: quality `proof`, no randomized start (so no spectral layout and no transformation of
//! the draft layout), constraints enforced (`alignmentConstraint` and
//! `relativePlacementConstraint`), no tiling, no tree reduction and no component packing. The
//! arithmetic follows the JavaScript step by step (with V8's `Math.log` and `Math.pow`, ported
//! from its fdlibm), so the result matches it to the last bit.
//!
//! The randomness (the shuffling of constrained nodes) comes from the caller, who seeds it as
//! Mermaid does.
//!
//! cytoscape-fcose, cose-base and layout-base: Copyright (c) 2018 - present, iVis-at-Bilkent,
//! MIT License. See `THIRD_PARTY_NOTICES` at the repository root.

mod constraints;
mod fdlibm;
mod geometry;
mod layout;
mod omap;

pub use geometry::Rect;
pub use layout::cose;

/// A node of the graph, in the order cytoscape lists them.
#[derive(Debug, Clone, PartialEq)]
pub struct NodeSpec {
    /// Its id (constraints name nodes by it).
    pub id: String,
    /// The compound node it is in, by index.
    pub parent: Option<usize>,
    /// Its centre before the layout.
    pub center: (f64, f64),
    /// Its width and height (compound nodes get theirs from their children).
    pub size: (f64, f64),
    /// The margin around a compound node's children (`parseInt` of its CSS padding).
    pub padding: f64,
}

/// An edge of the graph.
#[derive(Debug, Clone, PartialEq)]
pub struct EdgeSpec {
    /// The source node, by index.
    pub source: usize,
    /// The target node, by index.
    pub target: usize,
    /// Its ideal length.
    pub ideal_length: f64,
    /// Its elasticity.
    pub elasticity: f64,
}

/// A relative placement constraint.
#[derive(Debug, Clone, PartialEq)]
pub enum Relative {
    /// `{left, right, gap}`.
    Horizontal {
        /// The node on the left.
        left: String,
        /// The node on the right.
        right: String,
        /// The least distance between their centres.
        gap: f64,
    },
    /// `{top, bottom, gap}`.
    Vertical {
        /// The node above.
        top: String,
        /// The node below.
        bottom: String,
        /// The least distance between their centres.
        gap: f64,
    },
}

/// The constraints, as fcose's options give them (`None` where fcose's option is
/// `undefined`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Constraints {
    /// `alignmentConstraint`: present (if empty) in every architecture layout.
    pub alignment: Option<Alignment>,
    /// `relativePlacementConstraint`.
    pub relative: Option<Vec<Relative>>,
}

/// `alignmentConstraint`: groups of nodes sharing an x (`vertical`) or a y (`horizontal`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Alignment {
    /// Nodes in a column.
    pub vertical: Option<Vec<Vec<String>>>,
    /// Nodes in a row.
    pub horizontal: Option<Vec<Vec<String>>>,
}

/// fcose's numeric options, with its defaults.
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    /// `numIter` (2500).
    pub num_iter: f64,
    /// `nodeRepulsion` (4500).
    pub node_repulsion: f64,
    /// `gravity` (0.25).
    pub gravity: f64,
    /// `gravityRange` (3.8).
    pub gravity_range: f64,
    /// `gravityCompound` (1).
    pub gravity_compound: f64,
    /// `gravityRangeCompound` (1.5).
    pub gravity_range_compound: f64,
    /// `nestingFactor` (0.1).
    pub nesting_factor: f64,
    /// `initialEnergyOnIncremental` (0.3).
    pub initial_energy: f64,
    /// naiad's bound on the work, in node and edge visits, repulsion pairs and grid cells
    /// ([`DEFAULT_MAX_WORK`]): past it the layout stops with [`Error::TooMuchWork`].
    pub max_work: f64,
}

/// The default [`Options::max_work`]: a few seconds of layout, far more than diagrams of a
/// few hundred nodes need.
pub const DEFAULT_MAX_WORK: f64 = 50_000_000.0;

impl Default for Options {
    fn default() -> Self {
        Options {
            num_iter: 2500.0,
            node_repulsion: 4500.0,
            gravity: 0.25,
            gravity_range: 3.8,
            gravity_compound: 1.0,
            gravity_range_compound: 1.5,
            nesting_factor: 0.1,
            initial_energy: 0.3,
            max_work: DEFAULT_MAX_WORK,
        }
    }
}

/// Why a layout failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The repulsion grid's size is not a valid array length (JavaScript's `RangeError:
    /// Invalid array length`), as when contradicting constraints place nodes at infinity.
    InvalidArrayLength,
    /// A constraint names a node the graph does not have (fcose fails with a `TypeError`).
    UnknownNode(String),
    /// The repulsion grid would be larger than naiad allows ([`MAX_GRID_CELLS`]).
    TooLarge,
    /// The layout would take more work than [`Options::max_work`] allows.
    TooMuchWork,
}

/// The most cells the repulsion grid may have (JavaScript allows up to 2³² − 1 columns of
/// as many rows, and runs out of memory long before).
pub const MAX_GRID_CELLS: f64 = 4_000_000.0;

/// fcose's `relocateComponent`: moves the laid out nodes so that the centre of their bounds
/// is `center`.
pub fn relocate(rects: &mut [Rect], center: (f64, f64)) {
    let (mut min_x, mut max_x) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut min_y, mut max_y) = (f64::INFINITY, f64::NEG_INFINITY);
    for r in rects.iter() {
        let (l, rt, t, b) = (r.x, r.x + r.width, r.y, r.y + r.height);
        if l < min_x {
            min_x = l;
        }
        if rt > max_x {
            max_x = rt;
        }
        if t < min_y {
            min_y = t;
        }
        if b > max_y {
            max_y = b;
        }
    }
    let dx = center.0 - (max_x + min_x) / 2.0;
    let dy = center.1 - (max_y + min_y) / 2.0;
    for r in rects.iter_mut() {
        let (cx, cy) = (r.center_x() + dx, r.center_y() + dy);
        r.x = cx - r.width / 2.0;
        r.y = cy - r.height / 2.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph(n: usize) -> (Vec<NodeSpec>, Vec<EdgeSpec>) {
        let nodes = (0..n)
            .map(|i| NodeSpec {
                id: format!("n{i}"),
                parent: None,
                center: (i as f64 * 7.0 % 50.0, i as f64 * 13.0 % 50.0),
                size: (80.0, 80.0),
                padding: 0.0,
            })
            .collect();
        let edges = (1..n)
            .map(|i| EdgeSpec {
                source: i - 1,
                target: i,
                ideal_length: 120.0,
                elasticity: 0.45,
            })
            .collect();
        (nodes, edges)
    }

    #[test]
    fn lays_out_a_chain() {
        let (nodes, edges) = graph(5);
        let mut seed = 0.0;
        let rects = cose(
            &nodes,
            &edges,
            &Constraints::default(),
            &Options::default(),
            &mut || {
                seed = (seed + 0.37) % 1.0;
                seed
            },
        )
        .unwrap();
        assert_eq!(rects.len(), 5);
        assert!(rects.iter().all(|r| r.x.is_finite() && r.y.is_finite()));
    }

    #[test]
    fn stops_at_the_work_budget() {
        let (nodes, edges) = graph(30);
        let options = Options {
            max_work: 1000.0,
            ..Options::default()
        };
        let r = cose(
            &nodes,
            &edges,
            &Constraints::default(),
            &options,
            &mut || 0.5,
        );
        assert_eq!(r, Err(Error::TooMuchWork));
    }
}
