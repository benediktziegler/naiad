// Ported from @mermaid-js/diagram-architecture 13.0.0-beta.5: `src/generated/config-defaults.ts`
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
/// `fontSize`, `useWidth` and v12's fcose keys (`randomize`, `nodeSeparation`,
/// `idealEdgeLengthMultiplier`, `edgeElasticity`, `numIter`, `seed`) are kept as written and
/// read by nothing, as upstream: labels use the global font and `compass` lays out. A section
/// that sets any of them earns one `ARCHITECTURE_SETTINGS_IGNORED` (D763).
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
    /// Not read, in v12 either.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_width: Option<Value>,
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
    use_width: Option<Value>,
}

impl From<RawConfig> for ArchitectureConfig {
    fn from(r: RawConfig) -> Self {
        // A `null` the section holds is set too (upstream checks `!== undefined`).
        let kept = |v: Option<Value>| v;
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
            use_width: kept(r.use_width),
        }
    }
}

/// v12's fcose settings (D328), in the order a warning names them.
const FCOSE_KEYS: [&str; 6] = [
    "randomize",
    "nodeSeparation",
    "idealEdgeLengthMultiplier",
    "edgeElasticity",
    "numIter",
    "seed",
];

impl ArchitectureConfig {
    /// One `ARCHITECTURE_SETTINGS_IGNORED` naming every key v13 reads nowhere that the section
    /// holds (D763): none has a default, so each is one the author set, at any value.
    pub fn settings_ignored(&self) -> Option<Diagnostic> {
        let held = [
            ("randomize", &self.randomize),
            ("nodeSeparation", &self.node_separation),
            (
                "idealEdgeLengthMultiplier",
                &self.ideal_edge_length_multiplier,
            ),
            ("edgeElasticity", &self.edge_elasticity),
            ("numIter", &self.num_iter),
            ("seed", &self.seed),
            ("fontSize", &self.font_size),
            ("useWidth", &self.use_width),
        ];
        let set: Vec<&str> = held
            .iter()
            .filter(|(_, v)| v.is_some())
            .map(|(k, _)| *k)
            .collect();
        if set.is_empty() {
            return None;
        }
        let path = |k: &str| format!("architecture.{k}");
        let fcose: Vec<&str> = set
            .iter()
            .copied()
            .filter(|k| FCOSE_KEYS.contains(k))
            .collect();
        let mut message = format!(
            "Ignored {}.",
            set.iter().map(|k| path(k)).collect::<Vec<_>>().join(", ")
        );
        if !fcose.is_empty() {
            let verb = if fcose.len() == 1 { "does" } else { "do" };
            message.push_str(&format!(
                " v13 has no fcose layout, so {} {verb} nothing.",
                fcose.join(", ")
            ));
        }
        if set.contains(&"fontSize") {
            message.push_str(" For fontSize, use themeVariables.fontSize.");
        }
        if set.contains(&"useWidth") {
            message.push_str(" useWidth was never read, in v12 either.");
        }
        Some(Diagnostic::warning(
            crate::ARCHITECTURE_SETTINGS_IGNORED,
            message,
            naiad_core::Range::default(),
        ))
    }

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
