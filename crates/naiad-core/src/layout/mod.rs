//! Graph layout, ported from `@mermaid-js/core`'s `src/layout`: the layout contract, the unit
//! profiles, the layered engine (which upstream ports from Pele), with compound graphs, and the
//! two-sided `tree` engine mindmaps use, and `compass`, architecture's grid engine (also from
//! Pele). `layered` treats the sides an edge names as hints (`sides`).

// The ports keep upstream's index loops, so that they read line by line against the source.
#[allow(clippy::needless_range_loop)]
pub mod compass;
#[allow(clippy::needless_range_loop)]
pub mod compound;
#[allow(clippy::needless_range_loop)]
pub mod graph;
#[allow(clippy::needless_range_loop)]
pub mod layered;
pub mod ports;
pub mod sides;
/// The `swimlane` engine.
pub mod swimlane;
#[allow(clippy::needless_range_loop)]
pub mod tree;
pub mod types;
pub mod units;

pub use graph::{LayoutError, layout};
pub use tree::layout_tree;
pub use types::*;

/// A graph layout engine a render can pick with `layout`: core's `layered` (the default, also
/// for every name naiad does not have) or `compass`, which upstream lets any graph diagram use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GraphEngine {
    /// The layered engine.
    #[default]
    Layered,
    /// The grid engine architecture lays out with.
    Compass,
    /// The swimlane engine, with the `swimlane` config section's tuning.
    Swimlane(swimlane::Tuning),
}

impl GraphEngine {
    /// The engine a `layout` name picks.
    pub fn named(name: Option<&str>) -> GraphEngine {
        match name {
            Some("compass") => GraphEngine::Compass,
            Some("swimlane") => GraphEngine::Swimlane(swimlane::Tuning::default()),
            _ => GraphEngine::Layered,
        }
    }
}

/// Lays out `graph` with `engine`, a group whose title is at the bottom having its title's room
/// below the content (upstream's `layoutTitles` without a ladder: the engine after
/// `withTitleRoom`).
///
/// # Errors
///
/// [`LayoutError`] when the graph is malformed.
pub fn layout_with(engine: GraphEngine, graph: &LayoutGraph) -> Result<LayoutModel, LayoutError> {
    let roomed = with_title_room(graph);
    let graph = roomed.as_ref().unwrap_or(graph);
    match engine {
        GraphEngine::Layered => layout(graph),
        GraphEngine::Compass => compass::layout_compass(graph),
        GraphEngine::Swimlane(tuning) => swimlane::layout_swimlane(graph, tuning),
    }
}

// Ported from @mermaid-js/core 13.0.0-beta.6, `src/layout/title-room.ts`.
/// The graph as the engines take it (upstream's `withTitleRoom`, D899): a group whose title is at
/// the bottom has its top and bottom padding swapped, so that its title's room, which a diagram
/// sets in `padding.top`, is below the content. This is the one place that swaps. `None` when no
/// group has a bottom title.
pub fn with_title_room(graph: &LayoutGraph) -> Option<LayoutGraph> {
    if !graph.groups.iter().any(title_low) {
        return None;
    }
    let mut out = graph.clone();
    for g in out.groups.iter_mut().filter(|g| title_low(g)) {
        std::mem::swap(&mut g.padding.top, &mut g.padding.bottom);
    }
    Some(out)
}
