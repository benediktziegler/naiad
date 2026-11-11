// Ported from mermaid 12.3.0, the `flowchart` and `agentflow` sections of
// `src/schemas/config.schema.yaml` (their defaults), as `src/diagrams/agentflow/agentflowDb.ts`
// and `src/diagrams/agentflow/renderer.ts` read them.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! What an agentflow diagram reads from the config: its DB reads the `flowchart` section's
//! `padding`, `curve` and `inheritDir` and the `agentflow` section's node sizes; its renderer
//! reads the rest of the `agentflow` section.

use serde_json::Value;

/// The config an agentflow diagram reads, with Mermaid 12's defaults.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentflowConfig {
    /// `flowchart.padding`: the space around a vertex's label (15; 0 means 8).
    pub padding: f64,
    /// `flowchart.curve`: the edges' curve when a link sets none (`basis`).
    pub curve: String,
    /// `flowchart.inheritDir`: whether a flow without a `direction` takes the diagram's.
    pub inherit_dir: bool,
    /// `agentflow.wrappingWidth`: the width vertex labels wrap at (120).
    pub wrapping_width: f64,
    /// `agentflow.minNodeWidth`: the smallest width of a vertex (120).
    pub min_node_width: f64,
    /// `agentflow.nodeSpacing`: the space between nodes of a rank (50; 0 means 50).
    pub node_spacing: f64,
    /// `agentflow.rankSpacing`: the space between ranks (50; 0 means 50).
    pub rank_spacing: f64,
    /// `agentflow.diagramPadding`: the space around the drawing (8).
    pub diagram_padding: f64,
    /// `agentflow.titleTopMargin`: how far above the drawing the title sits (25).
    pub title_top_margin: f64,
    /// `agentflow.useMaxWidth`: whether the SVG scales to its container.
    pub use_max_width: bool,
    /// `securityLevel`: which links are kept.
    pub security_level: naiad_core::svg::SecurityLevel,
    /// The look nodes and edges are drawn in: `neo`, the look of the redux themes v12 draws
    /// agentflow diagrams in (it decides the edges' arrow margins and dash animation).
    pub look: String,
}

impl Default for AgentflowConfig {
    fn default() -> Self {
        Self {
            padding: 15.0,
            curve: "basis".into(),
            inherit_dir: false,
            wrapping_width: 120.0,
            min_node_width: 120.0,
            node_spacing: 50.0,
            rank_spacing: 50.0,
            diagram_padding: 8.0,
            title_top_margin: 25.0,
            use_max_width: true,
            security_level: naiad_core::svg::SecurityLevel::default(),
            look: "neo".into(),
        }
    }
}

/// The `agentflow` config section as written, every key optional and kept as its JSON value
/// (the facade's `Options.agentflow`). The keys are v12's schema's.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[allow(missing_docs)]
pub struct AgentflowSection {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagram_padding: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub look: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_node_width: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node_spacing: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rank_spacing: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_top_margin: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_max_width: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_width: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wrapping_width: Option<Value>,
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

impl AgentflowConfig {
    /// Reads the config as v12 reads it, from the `flowchart` and `agentflow` sections (JSON
    /// objects; anything else reads as empty): `padding`, `nodeSpacing` and `rankSpacing`
    /// of 0 take the default (`||`), `inheritDir` counts when truthy and `useMaxWidth` unless
    /// `false`.
    pub fn from_json(flowchart: &Value, agentflow: &Value) -> Self {
        let mut c = Self::default();
        let f = |k: &str| flowchart.get(k).filter(|v| !v.is_null());
        let a = |k: &str| agentflow.get(k).filter(|v| !v.is_null());
        if let Some(n) = f("padding").and_then(length) {
            c.padding = if n == 0.0 { 8.0 } else { n };
        }
        if let Some(Value::String(curve)) = f("curve") {
            c.curve.clone_from(curve);
        }
        c.inherit_dir = f("inheritDir").is_some_and(truthy);
        if let Some(n) = a("wrappingWidth").and_then(length) {
            c.wrapping_width = n;
        }
        if let Some(n) = a("minNodeWidth").and_then(length) {
            c.min_node_width = n;
        }
        if let Some(n) = a("nodeSpacing").and_then(length).filter(|&n| n > 0.0) {
            c.node_spacing = n;
        }
        if let Some(n) = a("rankSpacing").and_then(length).filter(|&n| n > 0.0) {
            c.rank_spacing = n;
        }
        if let Some(n) = a("diagramPadding").and_then(length) {
            c.diagram_padding = n;
        }
        if let Some(n) = a("titleTopMargin").and_then(length) {
            c.title_top_margin = n;
        }
        c.use_max_width = a("useMaxWidth") != Some(&Value::Bool(false));
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_leniently() {
        let f = serde_json::json!({"padding": 0, "curve": 3, "inheritDir": "yes"});
        let a = serde_json::json!({"nodeSpacing": 0, "rankSpacing": 1e300, "wrappingWidth": "7",
            "diagramPadding": 2, "useMaxWidth": 0, "minNodeWidth": -1});
        let c = AgentflowConfig::from_json(&f, &a);
        let d = AgentflowConfig::default();
        assert_eq!(c.padding, 8.0);
        assert_eq!(c.curve, "basis");
        assert!(c.inherit_dir && c.use_max_width);
        assert_eq!(c.node_spacing, d.node_spacing);
        assert_eq!(c.rank_spacing, d.rank_spacing);
        assert_eq!(c.wrapping_width, d.wrapping_width);
        assert_eq!(c.min_node_width, d.min_node_width);
        assert_eq!(c.diagram_padding, 2.0);
        assert_eq!(AgentflowConfig::from_json(&Value::Null, &Value::Null), d);
    }
}
