// Ported from mermaid 12.3.0, the `flowchart` and `swimlane` sections of
// `src/schemas/config.schema.yaml` (their defaults), as `src/diagrams/flowchart/flowDb.ts`
// reads them.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! What a swimlane diagram reads from the config: v12's flowchart DB reads the `flowchart`
//! section.

/// The config a swimlane diagram reads, with Mermaid 12's defaults.
#[derive(Debug, Clone, PartialEq)]
pub struct SwimlaneConfig {
    /// `flowchart.padding`: the space around a vertex's label (15; 0 means 8).
    pub padding: f64,
    /// `flowchart.minNodeWidth`: the smallest width of a vertex (120).
    pub min_node_width: f64,
    /// `flowchart.curve`: the edges' curve when a link sets none (`basis`).
    pub curve: String,
    /// `flowchart.inheritDir`: whether a subgraph without a `direction` takes the diagram's.
    pub inherit_dir: bool,
    /// `flowchart.stepDuration`: the seconds an edge step takes (1).
    pub step_duration: f64,
    /// `flowchart.stepNumbers`: whether edge steps show their number.
    pub step_numbers: bool,
    /// `flowchart.wrappingWidth`: the width labels wrap at (120).
    pub wrapping_width: f64,
    /// `flowchart.diagramPadding`: the space around the drawing (8).
    pub diagram_padding: f64,
    /// `flowchart.titleTopMargin`: how far above the drawing the title sits (25).
    pub title_top_margin: f64,
    /// `flowchart.useMaxWidth`: whether the SVG scales to its container.
    pub use_max_width: bool,
    /// `swimlane.lineHops`: how an edge crosses another.
    pub line_hops: LineHops,
    /// `securityLevel`: which links and images are kept.
    pub security_level: naiad_core::svg::SecurityLevel,
    /// The look nodes are drawn in: `neo` (the look of the redux themes v12 draws swimlane
    /// diagrams in), `classic` or `handDrawn`.
    pub look: String,
}

impl Default for SwimlaneConfig {
    fn default() -> Self {
        Self {
            padding: 15.0,
            min_node_width: 120.0,
            curve: "basis".into(),
            inherit_dir: false,
            step_duration: 1.0,
            step_numbers: false,
            wrapping_width: 120.0,
            diagram_padding: 8.0,
            title_top_margin: 25.0,
            use_max_width: true,
            line_hops: LineHops::Arc,
            security_level: naiad_core::svg::SecurityLevel::default(),
            look: "neo".into(),
        }
    }
}

/// `swimlane.lineHops`: how an edge crosses another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineHops {
    /// With a half circle over the other (the default, and any value but these).
    #[default]
    Arc,
    /// With a gap (`gap`).
    Gap,
    /// Straight through (`false`).
    Off,
}
