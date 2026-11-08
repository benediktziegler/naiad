//! Graph layout, ported from `@mermaid-js/core`'s `src/layout`: the layout contract, the unit
//! profiles, and the layered engine (which upstream ports from Pele), with compound graphs.

// The ports keep upstream's index loops, so that they read line by line against the source.
#[allow(clippy::needless_range_loop)]
pub mod compound;
#[allow(clippy::needless_range_loop)]
pub mod graph;
#[allow(clippy::needless_range_loop)]
pub mod layered;
pub mod types;
pub mod units;

pub use graph::{LayoutError, layout};
pub use types::*;
