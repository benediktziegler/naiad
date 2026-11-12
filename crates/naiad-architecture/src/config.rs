// Ported from @mermaid-js/diagram-architecture 13.0.0-alpha.1: `src/generated/config-defaults.ts`
// and the config reads of `src/layout/prepare.ts`, `src/layout/config-length.ts` and
// `src/render/render.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `architecture` config section.

use naiad_core::Diagnostic;
use naiad_core::config::{ConfigLength, ConfigLengths};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The default `padding`.
pub const PADDING: f64 = 40.0;
/// The default `iconSize`.
pub const ICON_SIZE: f64 = 80.0;

/// The `architecture` config section, read as upstream reads it. `iconSize` and `padding` are
/// numbers or numeric strings (`"40"`) from 0 up to 10000; any other value draws with the
/// default and warns (`ARCHITECTURE_CONFIG_IGNORED`). A JSON `null` is a missing key.
/// `fontSize` and v12's fcose keys (`randomize`, `nodeSeparation`,
/// `idealEdgeLengthMultiplier`, `edgeElasticity`, `numIter`, `seed`) are kept as written and
/// read by nothing, as upstream: labels use the global font and `compass` lays out.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "RawConfig")]
pub struct ArchitectureConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`); only `false`
    /// turns it off.
    pub use_max_width: bool,
    /// Room inside a group's border and round the drawing, in px (40).
    pub padding: ConfigLength,
    /// A service's icon and a junction's box are this square, in px (80).
    pub icon_size: ConfigLength,
    /// Not read (v12's labels used the global font size).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_size: Option<Value>,
    /// Not read (v12's fcose layout).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub randomize: Option<Value>,
    /// Not read (v12's fcose layout).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node_separation: Option<Value>,
    /// Not read (v12's fcose layout).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ideal_edge_length_multiplier: Option<Value>,
    /// Not read (v12's fcose layout).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edge_elasticity: Option<Value>,
    /// Not read (v12's fcose layout).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub num_iter: Option<Value>,
    /// Not read (v12's fcose layout).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seed: Option<Value>,
}

impl Default for ArchitectureConfig {
    fn default() -> Self {
        RawConfig::default().into()
    }
}

/// [`ArchitectureConfig`] as written.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawConfig {
    use_max_width: Option<Value>,
    padding: Option<Value>,
    icon_size: Option<Value>,
    font_size: Option<Value>,
    randomize: Option<Value>,
    node_separation: Option<Value>,
    ideal_edge_length_multiplier: Option<Value>,
    edge_elasticity: Option<Value>,
    num_iter: Option<Value>,
    seed: Option<Value>,
}

impl From<RawConfig> for ArchitectureConfig {
    fn from(r: RawConfig) -> Self {
        let kept = |v: Option<Value>| v.filter(|v| !v.is_null());
        Self {
            use_max_width: !matches!(r.use_max_width, Some(Value::Bool(false))),
            padding: ConfigLength::from_value(r.padding),
            icon_size: ConfigLength::from_value(r.icon_size),
            font_size: kept(r.font_size),
            randomize: kept(r.randomize),
            node_separation: kept(r.node_separation),
            ideal_edge_length_multiplier: kept(r.ideal_edge_length_multiplier),
            edge_elasticity: kept(r.edge_elasticity),
            num_iter: kept(r.num_iter),
            seed: kept(r.seed),
        }
    }
}

impl ArchitectureConfig {
    /// `iconSize` and `padding`, read in upstream's order, each refused one warning once.
    pub fn lengths(&self, warnings: &mut Vec<Diagnostic>) -> (f64, f64) {
        let mut r = ConfigLengths::new("architecture", crate::ARCHITECTURE_CONFIG_IGNORED);
        let icon = r
            .get("iconSize", &self.icon_size, Some(ICON_SIZE), warnings)
            .unwrap_or(ICON_SIZE);
        let padding = r
            .get("padding", &self.padding, Some(PADDING), warnings)
            .unwrap_or(PADDING);
        (icon, padding)
    }
}
