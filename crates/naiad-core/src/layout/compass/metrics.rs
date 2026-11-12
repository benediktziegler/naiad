// Ported from @mermaid-js/core 13.0.0-alpha.3, `src/layout/compass/metrics.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! `compass`'s lengths: v12's two architecture defaults and the constants of Pele's pixel pass.

/// Every length the engine uses, in px.
#[derive(Clone, Copy, Debug)]
pub struct Metrics {
    /// v12's `architecture.iconSize`: an empty group's cell is this wide.
    pub icon_size: f64,
    /// v12's `architecture.padding`, the least gap between cells.
    pub padding: f64,
    /// Gap between cells: Pele's `max(40, 0.75 × iconSize)`.
    pub gap: f64,
    /// An empty group's cell is this tall.
    pub empty_height: f64,
    /// How far a route runs straight out of a port before it may turn.
    pub stub: f64,
    /// Room an edge label adds to the gap it sits in, across the columns.
    pub label_gap_x: f64,
    /// Room an edge label adds to the gap it sits in, along the columns.
    pub label_gap_y: f64,
    /// Room an edge label keeps either side when it widens its column, or sits on a run.
    pub label_pad: f64,
    /// Room between an edge label nudged off a node and the node.
    pub label_clear: f64,
    /// Room between a group's title and the top of its content.
    pub title_gap: f64,
    /// Room between a group's top border and its title's top.
    pub title_top: f64,
    /// How far in from the group's left border the title starts.
    pub title_left: f64,
    /// Room a title keeps from an edge that comes down through it.
    pub title_clear: f64,
    /// Room a title keeps from the right border.
    pub title_right: f64,
    /// Room a title wants beyond its own width before its group widens for it.
    pub title_room: f64,
    /// How far apart the two ends of an edge from a side back to the same side are drawn.
    pub loop_part: f64,
    /// Room kept around route points at the drawing's border.
    pub route_margin: f64,
    /// Room between an edge-end label and the line and side it sits by.
    pub end_label_gap: f64,
}

const ICON_SIZE: f64 = 80.0;
const PADDING: f64 = 40.0;

/// The engine's lengths.
pub const METRICS: Metrics = Metrics {
    icon_size: ICON_SIZE,
    padding: PADDING,
    // max(40, round(80 × 0.75)) = 60.
    gap: 60.0,
    empty_height: ICON_SIZE / 2.0,
    stub: 12.0,
    label_gap_x: 28.0,
    label_gap_y: 24.0,
    label_pad: 8.0,
    label_clear: 4.0,
    title_gap: 12.0,
    title_top: 6.0,
    title_left: 10.0,
    title_clear: 6.0,
    title_right: 4.0,
    title_room: 20.0,
    loop_part: 8.0,
    route_margin: 4.0,
    end_label_gap: 4.0,
};
