// Ported from @mermaid-js/diagram-agentflow 13.0.0-beta.4, `src/generated/config-defaults.ts`,
// `src/layout/config-length.ts` and `src/layout/metrics.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! What an agentflow reads from the config: the `agentflow` section, and from the `flowchart`
//! section `padding`, `curve`, `inheritDir` and `subGraphTitleMargin`. Values are kept as
//! written and read once per render: a length that is not a number from 0 up to 10000 draws
//! with the default, with one `AGENTFLOW_CONFIG_INVALID` warning per key.

use naiad_core::Diagnostic;
use naiad_core::config::{ConfigLength, ConfigLengths};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A config length the layout can't honour: it draws with the default instead.
pub const AGENTFLOW_CONFIG_INVALID: &str = "AGENTFLOW_CONFIG_INVALID";

/// The `agentflow` section's defaults (upstream's `configDefaults`).
pub(crate) mod defaults {
    pub const TITLE_TOP_MARGIN: f64 = 25.0;
    pub const DIAGRAM_PADDING: f64 = 8.0;
    pub const NODE_SPACING: f64 = 50.0;
    pub const RANK_SPACING: f64 = 50.0;
    pub const WRAPPING_WIDTH: f64 = 120.0;
    pub const MIN_NODE_WIDTH: f64 = 120.0;
    /// `flowchart.padding`, v12's schema default.
    pub const PADDING: f64 = 15.0;
}

/// The `agentflow` config section as written, every key optional and kept as its JSON value
/// (the facade's `Options.agentflow`). `theme` and `layout` are read by the facade; `look` and
/// `useWidth` are accepted and read by nothing.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentflowSection {
    /// The edges' curve (`rounded`, `linear`, `step`, …) when the diagram sets none; then the
    /// root `curve`, then `rounded`. A value that is not a string is drawn as an unknown name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub curve: Option<Value>,
    /// The margin around the drawing, in px (8).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagram_padding: Option<Value>,
    /// The layout engine, which beats the root `layout`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<Value>,
    /// In the schema; accepted and unused.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub look: Option<Value>,
    /// The least width of a vertex label, in px (120).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_node_width: Option<Value>,
    /// Space between nodes across the flow, in px (50).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node_spacing: Option<Value>,
    /// Space between ranks along the flow, in px (50).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rank_spacing: Option<Value>,
    /// The diagram's theme, which beats the root `theme`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<Value>,
    /// How far above the drawing the title's baseline sits, in px (25).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_top_margin: Option<Value>,
    /// Scale the SVG to its container; only `false` turns it off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_max_width: Option<Value>,
    /// In the schema; accepted and unused.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_width: Option<Value>,
    /// Where vertex labels wrap, in px (120).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wrapping_width: Option<Value>,
    /// Where each frame's title sits (`top-left` … `top-right`, or `auto`); any other value
    /// warns and is ignored.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group_title_position: Option<Value>,
}

/// The config an agentflow reads, as written.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AgentflowConfig {
    /// The `agentflow` section.
    pub section: AgentflowSection,
    /// `flowchart.padding`: the node padding the theme's paddings are multiples of.
    pub padding: Option<Value>,
    /// `flowchart.curve`: the edges' curve when the diagram sets none.
    pub curve: Option<Value>,
    /// `flowchart.inheritDir`: a flow without a direction takes its parent's (only `true`).
    pub inherit_dir: bool,
    /// `flowchart.subGraphTitleMargin`: `top` and `bottom` around a flow's title.
    pub title_margin: Option<Value>,
    /// The root `maxTextSize` (an integrator key; `None` when unset, infinite for no limit):
    /// past it, the text is lexed without its comments, as v12 did. The parser's default is
    /// 50,000.
    pub max_text_size: Option<f64>,
}

impl AgentflowConfig {
    /// Reads the `flowchart` and `agentflow` sections (JSON objects; anything else reads as
    /// empty). `null` is a missing key.
    pub fn from_json(flowchart: &Value, agentflow: &Value) -> Self {
        let f = |k: &str| flowchart.get(k).filter(|v| !v.is_null()).cloned();
        Self {
            section: serde_json::from_value(agentflow.clone()).unwrap_or_default(),
            padding: f("padding"),
            curve: f("curve"),
            inherit_dir: f("inheritDir") == Some(Value::Bool(true)),
            title_margin: f("subGraphTitleMargin"),
            max_text_size: None,
        }
    }

    /// Whether the SVG scales to its container.
    pub fn use_max_width(&self) -> bool {
        self.section.use_max_width != Some(Value::Bool(false))
    }

    /// The `agentflow.curve` as a name: any other value is no name (drawn with the default).
    pub(crate) fn curve_name(&self) -> Option<&str> {
        match &self.section.curve {
            Some(Value::String(s)) => Some(s),
            Some(_) => Some(""),
            None => None,
        }
    }

    /// `subGraphTitleMargin`'s `side`, as written.
    pub(crate) fn title_margin_side(&self, side: &str) -> Option<Value> {
        self.title_margin
            .as_ref()
            .and_then(|m| m.get(side))
            .filter(|v| !v.is_null())
            .cloned()
    }
}

/// One config object's lengths, read once each (`config-length.ts`).
pub(crate) struct Lengths {
    read: ConfigLengths,
}

impl Lengths {
    /// A reader for the object at `path` (`agentflow`, `flowchart.subGraphTitleMargin`).
    pub(crate) fn new(path: &'static str) -> Self {
        Self {
            read: ConfigLengths::new(path, AGENTFLOW_CONFIG_INVALID),
        }
    }

    /// The length of `key`: `value` when it is one, else `default` (with a warning when set).
    pub(crate) fn get(
        &mut self,
        key: &'static str,
        value: Option<&Value>,
        default: f64,
        warnings: &mut Vec<Diagnostic>,
    ) -> f64 {
        let v = ConfigLength::from_value(value.cloned());
        self.read
            .get(key, &v, Some(default), warnings)
            .unwrap_or(default)
    }
}

/// A config value as the lengths read it, when it is a number: a whole numeric string as its
/// number (`numericValue`).
pub(crate) fn numeric_value(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => naiad_core::config::length::numeric(s),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_leniently() {
        let c = AgentflowConfig::from_json(
            &json!({"padding": 3, "inheritDir": "yes"}),
            &json!({"useMaxWidth": 0, "nodeSpacing": "7", "curve": 4}),
        );
        assert!(!c.inherit_dir && c.use_max_width());
        assert_eq!(c.curve_name(), Some(""));
        assert_eq!(c.section.node_spacing, Some(json!("7")));
        let mut w = Vec::new();
        let mut l = Lengths::new("agentflow");
        assert_eq!(l.get("nodeSpacing", Some(&json!("7")), 50.0, &mut w), 7.0);
        assert_eq!(
            l.get("rankSpacing", Some(&json!("7px")), 50.0, &mut w),
            50.0
        );
        assert_eq!(
            l.get("rankSpacing", Some(&json!("7px")), 50.0, &mut w),
            50.0
        );
        assert_eq!(w.len(), 1);
        assert_eq!(
            AgentflowConfig::from_json(&Value::Null, &Value::Null),
            AgentflowConfig::default()
        );
    }
}
