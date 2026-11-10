// Ported from mermaid 12.3.0, the `flowchart` and `swimlane` sections of
// `src/schemas/config.schema.yaml` (their defaults), as `src/diagrams/flowchart/flowDb.ts`
// reads them.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! What a swimlane diagram reads from the config: v12's flowchart DB reads the `flowchart`
//! section.

use serde_json::Value;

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
    /// `flowchart.nodeSpacing`, `flowchart.rankSpacing` and the `swimlane` layout switches.
    pub layout: crate::layout::LayoutConfig,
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
            layout: crate::layout::LayoutConfig::default(),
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

/// The `swimlane` config section as written, every key optional and kept as its JSON value
/// (the facade's `Options.swimlane`). v12 reads `lineHops`, `ignoreCrossLaneEdges`,
/// `optimizeRanksByCrossings` and `automaticLaneOrdering`; the other keys of its schema are
/// accepted and not used.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[allow(missing_docs)]
pub struct SwimlaneSection {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_hops: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ignore_cross_lane_edges: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub optimize_ranks_by_crossings: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub automatic_lane_ordering: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_max_width: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_width: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub look: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<Value>,
}

/// JavaScript truthiness.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// A length naiad takes: a number from 0 below 10000 (v12 takes any value and computes with
/// it; naiad keeps the default for the rest rather than drawing `NaN` or endless boxes).
fn length(v: &Value) -> Option<f64> {
    v.as_f64().filter(|n| (0.0..1e4).contains(n))
}

impl SwimlaneConfig {
    /// Reads the config as v12 reads it, from the `flowchart` and `swimlane` sections (JSON
    /// objects; anything else reads as empty). Booleans follow v12: `stepNumbers` and
    /// `flowchart.useMaxWidth` only when `true` and not `false` respectively,
    /// `inheritDir` and `automaticLaneOrdering` when truthy, `ignoreCrossLaneEdges` and
    /// `optimizeRanksByCrossings` unless `null`-ish and falsy. A `stepDuration` that is not a
    /// positive number is 1 (`getStepDuration`).
    pub fn from_json(flowchart: &Value, swimlane: &Value) -> Self {
        let mut c = Self::default();
        let f = |k: &str| flowchart.get(k).filter(|v| !v.is_null());
        let s = |k: &str| swimlane.get(k).filter(|v| !v.is_null());
        if let Some(n) = f("padding").and_then(length) {
            c.padding = n;
        }
        if let Some(n) = f("minNodeWidth").and_then(length) {
            c.min_node_width = n;
        }
        if let Some(n) = f("wrappingWidth").and_then(length) {
            c.wrapping_width = n;
        }
        if let Some(n) = f("diagramPadding").and_then(length) {
            c.diagram_padding = n;
        }
        if let Some(n) = f("titleTopMargin").and_then(length) {
            c.title_top_margin = n;
        }
        if let Some(n) = f("nodeSpacing").and_then(length) {
            c.layout.node_spacing = n;
        }
        if let Some(n) = f("rankSpacing").and_then(length) {
            c.layout.rank_spacing = n;
        }
        if let Some(Value::String(curve)) = f("curve") {
            c.curve.clone_from(curve);
        }
        c.inherit_dir = f("inheritDir").is_some_and(truthy);
        if let Some(n) = f("stepDuration").and_then(Value::as_f64)
            && n.is_finite()
            && n > 0.0
        {
            c.step_duration = n;
        }
        c.step_numbers = f("stepNumbers") == Some(&Value::Bool(true));
        c.use_max_width = f("useMaxWidth") != Some(&Value::Bool(false));
        c.line_hops = match s("lineHops") {
            Some(Value::Bool(false)) => LineHops::Off,
            Some(Value::String(g)) if g == "gap" => LineHops::Gap,
            _ => LineHops::Arc,
        };
        if let Some(v) = s("ignoreCrossLaneEdges") {
            c.layout.ignore_cross_lane_edges = truthy(v);
        }
        if let Some(v) = s("optimizeRanksByCrossings") {
            c.layout.optimize_ranks_by_crossings = truthy(v);
        }
        if let Some(v) = s("automaticLaneOrdering") {
            c.layout.automatic_lane_ordering = truthy(v);
        }
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_leniently() {
        let f = serde_json::json!({"padding": -3, "nodeSpacing": 1e300, "rankSpacing": "7",
            "stepDuration": 0, "stepNumbers": 1, "useMaxWidth": 0, "curve": 3,
            "diagramPadding": 2, "inheritDir": "yes"});
        let s = serde_json::json!({"lineHops": false, "ignoreCrossLaneEdges": 0,
            "automaticLaneOrdering": null});
        let c = SwimlaneConfig::from_json(&f, &s);
        let d = SwimlaneConfig::default();
        assert_eq!(c.padding, d.padding);
        assert_eq!(c.layout.node_spacing, d.layout.node_spacing);
        assert_eq!(c.layout.rank_spacing, d.layout.rank_spacing);
        assert_eq!(c.step_duration, 1.0);
        assert!(!c.step_numbers && c.use_max_width && c.inherit_dir);
        assert_eq!(c.curve, "basis");
        assert_eq!(c.diagram_padding, 2.0);
        assert_eq!(c.line_hops, LineHops::Off);
        assert!(!c.layout.ignore_cross_lane_edges && !c.layout.automatic_lane_ordering);
        assert_eq!(SwimlaneConfig::from_json(&Value::Null, &Value::Null), d);
    }
}
