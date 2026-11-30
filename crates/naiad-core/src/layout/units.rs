// Ported from @mermaid-js/core 13.0.0-alpha.2, `src/layout/units.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The unit profile: every length a graph builder or the layout engine uses. The px profile
//! holds upstream's numbers for SVG output.
//! The cell profile lays out in character cells for ASCII output.

/// Length constants of the layered layout engine.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(missing_docs)]
pub struct EngineMetrics {
    pub port_pitch: f64,
    pub min_pitch: f64,
    pub port_sep: f64,
    pub track_margin: f64,
    pub track_pitch: f64,
    pub track_spread: f64,
    pub level_margin: f64,
    pub level_pitch: f64,
    pub level_lead: f64,
    pub level_clear: f64,
    pub level_touch: f64,
    pub snap: f64,
    pub bend_snap: f64,
    pub lean_clear: f64,
    pub fan: f64,
    pub loop_: f64,
    pub loop_gap: f64,
    pub loop_label: f64,
    pub corner: f64,
    pub turn_breakpoint: f64,
    pub end_label_along: f64,
    pub end_label_across: f64,
}

/// The px engine constants (Pele's numbers).
pub const PX_ENGINE: EngineMetrics = EngineMetrics {
    port_pitch: 16.0,
    min_pitch: 8.0,
    port_sep: 20.0,
    track_margin: 18.0,
    track_pitch: 10.0,
    track_spread: 14.0,
    level_margin: 28.0,
    level_pitch: 12.0,
    level_lead: 12.0,
    level_clear: 8.0,
    level_touch: 4.0,
    snap: 12.0,
    bend_snap: 24.0,
    lean_clear: 40.0,
    fan: 24.0,
    loop_: 26.0,
    loop_gap: 6.0,
    loop_label: 28.0,
    corner: 12.0,
    turn_breakpoint: 640.0,
    end_label_along: 4.0,
    end_label_across: 6.0,
};

/// Spacing between nodes, ranks and edges: the layout contract's own type.
pub type Spacing = super::types::LayoutSpacing;

/// Lengths a graph builder uses.
#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(missing_docs)]
pub struct BuilderMetrics {
    pub node_pad: (f64, f64),
    pub group_pad: f64,
    pub title_pad: f64,
    pub label_patch: (f64, f64),
    pub head_room: f64,
    pub wrap_width: f64,
    pub edge_wrap: f64,
    pub spacing: Spacing,
    pub min_spacing: Spacing,
    pub diagram_padding: f64,
}

/// The px builder constants.
pub const PX_BUILDER: BuilderMetrics = BuilderMetrics {
    node_pad: (16.0, 12.0),
    group_pad: 20.0,
    title_pad: 16.0,
    label_patch: (16.0, 8.0),
    head_room: 7.0,
    wrap_width: 200.0,
    edge_wrap: 200.0,
    spacing: Spacing {
        node: 50.0,
        rank: 50.0,
        edge: 20.0,
    },
    min_spacing: Spacing {
        node: 0.0,
        rank: 0.0,
        edge: 0.0,
    },
    diagram_padding: 8.0,
};

/// The engine constants in character cells: the px constants scaled by hand (about px / 8, ties
/// up). Port pitch 2 leaves a free cell between edge ends.
pub const CELL_ENGINE: EngineMetrics = EngineMetrics {
    port_pitch: 2.0,
    min_pitch: 1.0,
    port_sep: 2.0,
    track_margin: 2.0,
    track_pitch: 1.0,
    track_spread: 2.0,
    level_margin: 3.0,
    level_pitch: 1.0,
    level_lead: 1.0,
    level_clear: 1.0,
    level_touch: 0.5,
    snap: 2.0,
    bend_snap: 3.0,
    lean_clear: 5.0,
    fan: 3.0,
    loop_: 3.0,
    loop_gap: 1.0,
    loop_label: 3.0,
    corner: 1.0,
    turn_breakpoint: 80.0,
    // On the grid an end label starts in the row (or column) just off the side, with one blank
    // cell between it and the line.
    end_label_along: 0.0,
    end_label_across: 1.0,
};

/// The compact cell builder constants: a text-form box is label + 4 wide and lines + 2 high.
pub const CELL_COMPACT: BuilderMetrics = BuilderMetrics {
    node_pad: (1.0, 0.0),
    group_pad: 1.0,
    // The title sits on the group's top border.
    title_pad: 0.0,
    label_patch: (2.0, 0.0),
    head_room: 1.0,
    wrap_width: 25.0,
    edge_wrap: 25.0,
    spacing: Spacing {
        node: 2.0,
        rank: 4.0,
        edge: 1.0,
    },
    min_spacing: Spacing {
        node: 2.0,
        rank: 3.0,
        edge: 1.0,
    },
    diagram_padding: 0.0,
};

/// The roomy cell builder constants (mermaid-ascii-like: box padding 1 each way, gaps of 5).
pub const CELL_ROOMY: BuilderMetrics = BuilderMetrics {
    node_pad: (1.0, 1.0),
    spacing: Spacing {
        node: 5.0,
        rank: 5.0,
        edge: 1.0,
    },
    ..CELL_COMPACT
};

/// A unit profile: the builder and engine lengths, and how many px a unit is along each axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnitProfile {
    /// Px per unit, across (x) and down (y).
    pub px_per_unit: (f64, f64),
    /// Builder lengths.
    pub builder: BuilderMetrics,
    /// Engine lengths.
    pub engine: EngineMetrics,
    /// The grid pitch, for cell profiles.
    pub grid: Option<f64>,
}

/// The px profile: SVG output.
pub const PX_PROFILE: UnitProfile = UnitProfile {
    px_per_unit: (1.0, 1.0),
    builder: PX_BUILDER,
    engine: PX_ENGINE,
    grid: None,
};

/// The cell profile for ASCII output; `compact` unless `roomy` is asked for.
pub fn cell_profile(roomy: bool) -> UnitProfile {
    UnitProfile {
        px_per_unit: (8.0, 16.0),
        builder: if roomy { CELL_ROOMY } else { CELL_COMPACT },
        engine: CELL_ENGINE,
        grid: Some(1.0),
    }
}

/// A px config value in the profile's units along x (`horizontal`) or y, rounded to whole units
/// unless the profile is px, and at least `min`.
pub fn from_px(profile: &UnitProfile, px: f64, horizontal: bool, min: f64) -> f64 {
    let scale = if horizontal {
        profile.px_per_unit.0
    } else {
        profile.px_per_unit.1
    };
    let v = if scale == 1.0 {
        px
    } else {
        crate::jsnum::round(px / scale)
    };
    min.max(v)
}
