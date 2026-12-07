// Ported from @mermaid-js/diagram-class 13.0.0-beta.5: the `class` config keys that
// `src/layout/prepare.ts` and `src/render/render.ts` read, and `src/generated/config-defaults.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `class` config section.

use naiad_core::Diagnostic;
use naiad_core::config::{ConfigLength, ConfigLengths};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The `class` config section, read as upstream reads it. Lengths are numbers or numeric
/// strings (`"12"`) from 0 up to 10000; any other length draws with the default and warns
/// (`CLASS_CONFIG_IGNORED`, [`ConfigLength`]). A JSON `null` is a missing key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "RawConfig")]
pub struct ClassConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`).
    pub use_max_width: bool,
    /// Room around each part of a class box, notes and namespaces, in px. Unset, class boxes
    /// get 12, notes 6 and namespaces 16, as in v12.
    pub padding: ConfigLength,
    /// Space between nodes across the flow, in px.
    pub node_spacing: ConfigLength,
    /// Space between ranks along the flow, in px.
    pub rank_spacing: ConfigLength,
    /// The margin around the drawing, in px (8 when unset).
    pub diagram_padding: ConfigLength,
    /// Draw a class without members as its header alone.
    pub hide_empty_members_box: bool,
    /// Nest namespaces written `A.B` inside `A`.
    pub hierarchical_namespaces: bool,
    /// The room between the front-matter title's baseline and the drawing, in px (25 when
    /// unset).
    pub title_top_margin: Option<f64>,
    /// The edge curve (`rounded`, `linear`, `basis`, …); unset, the root `curve` and then
    /// `rounded` apply (D733). A value that is not a string is drawn as an unknown name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub curve: Option<String>,
}

impl Default for ClassConfig {
    fn default() -> Self {
        RawConfig::default().into()
    }
}

/// [`ClassConfig`] as written.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawConfig {
    use_max_width: Option<Value>,
    padding: Option<Value>,
    node_spacing: Option<Value>,
    rank_spacing: Option<Value>,
    diagram_padding: Option<Value>,
    hide_empty_members_box: Option<Value>,
    hierarchical_namespaces: Option<Value>,
    title_top_margin: Option<Value>,
    curve: Option<Value>,
}

/// The `class` lengths the layout uses, in px; `None` where the layout's own applies.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Lengths {
    pub padding: Option<f64>,
    pub node_spacing: Option<f64>,
    pub rank_spacing: Option<f64>,
    pub diagram_padding: Option<f64>,
}

impl ClassConfig {
    /// The lengths, read in upstream's order, each refused one warning once. The defaults are
    /// upstream's `configDefaults` without `padding`, which v12 read as unset: its documented
    /// 12 padded class boxes, but namespaces got 16 and notes 6. Upstream reads `padding`
    /// before it measures the labels and the rest after: their warnings go to `later`.
    pub(crate) fn lengths(
        &self,
        warnings: &mut Vec<Diagnostic>,
        later: &mut Vec<Diagnostic>,
    ) -> Lengths {
        let mut r = ConfigLengths::new("class", "CLASS_CONFIG_IGNORED");
        Lengths {
            padding: r.get("padding", &self.padding, None, warnings),
            node_spacing: r.get("nodeSpacing", &self.node_spacing, None, later),
            rank_spacing: r.get("rankSpacing", &self.rank_spacing, None, later),
            diagram_padding: r.get("diagramPadding", &self.diagram_padding, Some(8.0), later),
        }
    }
}

impl From<RawConfig> for ClassConfig {
    fn from(r: RawConfig) -> Self {
        Self {
            use_max_width: !matches!(r.use_max_width, Some(Value::Bool(false))),
            padding: ConfigLength::from_value(r.padding),
            node_spacing: ConfigLength::from_value(r.node_spacing),
            rank_spacing: ConfigLength::from_value(r.rank_spacing),
            diagram_padding: ConfigLength::from_value(r.diagram_padding),
            hide_empty_members_box: matches!(r.hide_empty_members_box, Some(Value::Bool(true))),
            hierarchical_namespaces: !matches!(r.hierarchical_namespaces, Some(Value::Bool(false))),
            title_top_margin: r.title_top_margin.as_ref().and_then(Value::as_f64),
            curve: match r.curve {
                None | Some(Value::Null) => None,
                Some(Value::String(s)) => Some(s),
                Some(_) => Some(String::new()),
            },
        }
    }
}
