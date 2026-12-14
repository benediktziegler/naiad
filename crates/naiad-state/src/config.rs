// Ported from @mermaid-js/diagram-state 13.0.0-beta.6: the `state` config keys that
// `src/layout/prepare.ts` and `src/render/render.ts` read, and `src/generated/config-defaults.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `state` config section.

use naiad_core::config::ConfigLength;
use naiad_core::jsnum;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The `state` config section, read as upstream reads it. Lengths are numbers or numeric
/// strings (`"12"`) from 0 up to 10000; any other length draws with the default and warns
/// (`STATE_CONFIG_IGNORED`, [`ConfigLength`]). A JSON `null` is a missing key. Upstream's
/// other `state` keys (v12's, which it no longer reads) are not kept: the facade reports them
/// as `OPTION_UNKNOWN` warnings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "RawConfig")]
pub struct StateConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`).
    pub use_max_width: bool,
    /// Where state labels wrap, in px (120 when unset).
    pub wrapping_width: ConfigLength,
    /// The least width of a state box, in px (120 when unset).
    pub min_node_width: ConfigLength,
    /// Space between states across the flow, in px.
    pub node_spacing: ConfigLength,
    /// Space between ranks along the flow, in px.
    pub rank_spacing: ConfigLength,
    /// How far above the drawing a title sits, in px. State diagrams do not read it.
    pub title_top_margin: Option<f64>,
    /// The transition curve (`curved`, `linear`, `step`, …); unset, the root `curve` and then
    /// `curved` apply (D733). A value that is not a string is drawn as an unknown name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub curve: Option<String>,
    /// `groupTitlePosition`, as written: where each composite's title sits (`top-left` …
    /// `top-right`, or `auto`); any other value warns and is ignored.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group_title_position: Option<Value>,
}

impl Default for StateConfig {
    fn default() -> Self {
        RawConfig::default().into()
    }
}

/// [`StateConfig`] as written.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawConfig {
    use_max_width: Option<Value>,
    wrapping_width: Option<Value>,
    min_node_width: Option<Value>,
    node_spacing: Option<Value>,
    rank_spacing: Option<Value>,
    title_top_margin: Option<Value>,
    curve: Option<Value>,
    group_title_position: Option<Value>,
}

/// Mermaid 12's reading of `titleTopMargin`: a number or a string read with `parseFloat`, kept
/// when `0 <= n < 10000`.
fn number(v: Option<Value>) -> Option<f64> {
    let n = match v? {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) => jsnum::parse_float(&s),
        _ => return None,
    };
    (0.0..1e4).contains(&n).then_some(n)
}

impl From<RawConfig> for StateConfig {
    fn from(r: RawConfig) -> Self {
        Self {
            use_max_width: !matches!(r.use_max_width, Some(Value::Bool(false))),
            wrapping_width: ConfigLength::from_value(r.wrapping_width),
            min_node_width: ConfigLength::from_value(r.min_node_width),
            node_spacing: ConfigLength::from_value(r.node_spacing),
            rank_spacing: ConfigLength::from_value(r.rank_spacing),
            title_top_margin: number(r.title_top_margin),
            curve: match r.curve {
                None | Some(Value::Null) => None,
                Some(Value::String(s)) => Some(s),
                Some(_) => Some(String::new()),
            },
            group_title_position: r.group_title_position.filter(|v| !v.is_null()),
        }
    }
}
