//! Graph layout, ported from `@mermaid-js/core`'s `src/layout`: the layout contract, the unit
//! profiles, the layered engine (which upstream ports from Pele), with compound graphs, and the
//! two-sided `tree` engine mindmaps use.

// The ports keep upstream's index loops, so that they read line by line against the source.
#[allow(clippy::needless_range_loop)]
pub mod compound;
#[allow(clippy::needless_range_loop)]
pub mod graph;
#[allow(clippy::needless_range_loop)]
pub mod layered;
#[allow(clippy::needless_range_loop)]
pub mod tree;
pub mod types;
pub mod units;

pub use graph::{LayoutError, layout};
pub use tree::layout_tree;
pub use types::*;
