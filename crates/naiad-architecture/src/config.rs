// Ported from mermaid 12.3.0, the `architecture` section of `src/schemas/config.schema.yaml`
// (its defaults) as `src/diagrams/architecture/architectureRenderer.ts` reads it.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `architecture` config section.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The largest length naiad accepts for `padding`, `iconSize`, `fontSize` and
/// `nodeSeparation` (Mermaid 12 has no limit).
pub const MAX_SIZE: f64 = 10_000.0;

/// The largest `idealEdgeLengthMultiplier` and `edgeElasticity` (Mermaid 12 has no limit).
pub const MAX_FACTOR: f64 = 100.0;

/// The most layout iterations naiad runs (`numIter`; Mermaid 12 has no limit).
pub const MAX_ITERATIONS: f64 = 100_000.0;

/// The `architecture` config section, with Mermaid 12's defaults. Read leniently: `null` or a
/// value of the wrong type or out of range means the default, with an
/// `ARCHITECTURE_CONFIG_IGNORED` warning.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "RawConfig")]
pub struct ArchitectureConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`).
    pub use_max_width: bool,
    /// The space around the diagram and inside groups (40).
    pub padding: f64,
    /// The size of a service's icon (80).
    pub icon_size: f64,
    /// The labels' font size (16).
    pub font_size: f64,
    /// Start the layout from random positions (false). naiad does not port fcose's spectral
    /// start, so it lays out as if this were false and warns.
    pub randomize: bool,
    /// The separation between nodes the layout keeps (75).
    pub node_separation: f64,
    /// An edge's ideal length, in icon sizes (1.5).
    pub ideal_edge_length_multiplier: f64,
    /// How strongly edges pull (0.45).
    pub edge_elasticity: f64,
    /// The layout's iterations (2500).
    pub num_iter: f64,
    /// The layout's random seed (1; 0 leaves the layout unseeded, which naiad treats as 1).
    pub seed: f64,
    /// Keys whose values were refused, as dotted paths.
    #[serde(skip)]
    pub refused: Vec<String>,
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

struct Reader(Vec<String>);

impl Reader {
    fn number(&mut self, key: &str, v: Option<Value>, default: f64, range: (f64, f64)) -> f64 {
        match v {
            None | Some(Value::Null) => default,
            Some(Value::Number(n)) => match n.as_f64() {
                Some(x) if x.is_finite() && x >= range.0 && x <= range.1 => x,
                _ => self.refuse(key, default),
            },
            Some(_) => self.refuse(key, default),
        }
    }

    fn flag(&mut self, key: &str, v: Option<Value>, default: bool) -> bool {
        match v {
            None | Some(Value::Null) => default,
            Some(Value::Bool(b)) => b,
            Some(_) => self.refuse(key, default),
        }
    }

    fn refuse<T>(&mut self, key: &str, default: T) -> T {
        self.0.push(format!("architecture.{key}"));
        default
    }
}

impl From<RawConfig> for ArchitectureConfig {
    fn from(r: RawConfig) -> Self {
        let mut rd = Reader(Vec::new());
        let len = (0.0, MAX_SIZE);
        let factor = (0.0, MAX_FACTOR);
        Self {
            use_max_width: rd.flag("useMaxWidth", r.use_max_width, true),
            padding: rd.number("padding", r.padding, 40.0, len),
            icon_size: rd.number("iconSize", r.icon_size, 80.0, (1.0, MAX_SIZE)),
            font_size: rd.number("fontSize", r.font_size, 16.0, (1.0, MAX_SIZE)),
            randomize: rd.flag("randomize", r.randomize, false),
            node_separation: rd.number("nodeSeparation", r.node_separation, 75.0, len),
            ideal_edge_length_multiplier: rd.number(
                "idealEdgeLengthMultiplier",
                r.ideal_edge_length_multiplier,
                1.5,
                factor,
            ),
            edge_elasticity: rd.number("edgeElasticity", r.edge_elasticity, 0.45, factor),
            num_iter: rd.number("numIter", r.num_iter, 2500.0, (0.0, MAX_ITERATIONS)),
            seed: rd.number("seed", r.seed, 1.0, (-4_294_967_296.0, 4_294_967_296.0)),
            refused: rd.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_leniently() {
        let c: ArchitectureConfig = serde_json::from_value(serde_json::json!({
            "padding": -1,
            "iconSize": null,
            "seed": 7,
            "useMaxWidth": "no",
        }))
        .unwrap();
        assert_eq!(c.padding, 40.0);
        assert_eq!(c.icon_size, 80.0);
        assert_eq!(c.seed, 7.0);
        assert!(c.use_max_width);
        assert_eq!(
            c.refused,
            ["architecture.useMaxWidth", "architecture.padding"]
        );
    }

    #[test]
    fn round_trips() {
        let c = ArchitectureConfig {
            padding: 10.0,
            seed: 3.0,
            ..ArchitectureConfig::default()
        };
        let back: ArchitectureConfig =
            serde_json::from_value(serde_json::to_value(&c).unwrap()).unwrap();
        assert_eq!(back, c);
    }
}
