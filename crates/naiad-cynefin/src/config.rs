// Ported from mermaid 12.3.0, the `cynefin` section of `src/schemas/config.schema.yaml` (its
// defaults) as `src/diagrams/cynefin/cynefinDb.ts` and `cynefinRenderer.ts` read it.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `cynefin` config section.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The largest width, height, padding or boundary amplitude naiad draws (Mermaid 12 has no
/// limit).
pub const MAX_SIZE: f64 = 10_000.0;

/// The `cynefin` config section, with Mermaid 12's defaults. Read leniently: `null` or a
/// value of the wrong type means the default (with a `CYNEFIN_CONFIG_IGNORED` warning for a
/// wrong type). Lengths must be finite and at most [`MAX_SIZE`]; the width and height at
/// least 1 (Mermaid 12 draws `NaN` arrows in an empty diagram), the others at least 0. The
/// seed is any finite number.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "RawConfig")]
pub struct CynefinConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`).
    pub use_max_width: bool,
    /// The width of the four domains together (800).
    pub width: f64,
    /// Their height (600).
    pub height: f64,
    /// The space around them (40).
    pub padding: f64,
    /// Write each domain's decision model and practice under its name.
    pub show_domain_descriptions: bool,
    /// How far the wavy boundaries swing, in pixels (8).
    pub boundary_amplitude: f64,
    /// The seed of the boundaries' waves; 0 (the default) seeds them from the SVG's id.
    pub seed: f64,
    /// Keys whose values were refused, as dotted paths.
    #[serde(skip)]
    pub refused: Vec<String>,
}

impl Default for CynefinConfig {
    fn default() -> Self {
        RawConfig::default().into()
    }
}

/// [`CynefinConfig`] as written.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawConfig {
    use_max_width: Option<Value>,
    width: Option<Value>,
    height: Option<Value>,
    padding: Option<Value>,
    show_domain_descriptions: Option<Value>,
    boundary_amplitude: Option<Value>,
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
        self.0.push(format!("cynefin.{key}"));
        default
    }
}

impl From<RawConfig> for CynefinConfig {
    fn from(r: RawConfig) -> Self {
        let mut rd = Reader(Vec::new());
        let side = (1.0, MAX_SIZE);
        let len = (0.0, MAX_SIZE);
        Self {
            use_max_width: rd.flag("useMaxWidth", r.use_max_width, true),
            width: rd.number("width", r.width, 800.0, side),
            height: rd.number("height", r.height, 600.0, side),
            padding: rd.number("padding", r.padding, 40.0, len),
            show_domain_descriptions: rd.flag(
                "showDomainDescriptions",
                r.show_domain_descriptions,
                true,
            ),
            boundary_amplitude: rd.number("boundaryAmplitude", r.boundary_amplitude, 8.0, len),
            seed: rd.number("seed", r.seed, 0.0, (f64::MIN, f64::MAX)),
            refused: rd.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_leniently() {
        let c: CynefinConfig = serde_json::from_value(serde_json::json!({
            "width": 0,
            "height": null,
            "padding": "wide",
            "seed": -3.5,
            "showDomainDescriptions": false,
        }))
        .unwrap();
        assert_eq!(c.width, 800.0);
        assert_eq!(c.height, 600.0);
        assert_eq!(c.padding, 40.0);
        assert_eq!(c.seed, -3.5);
        assert!(!c.show_domain_descriptions);
        assert_eq!(c.refused, ["cynefin.width", "cynefin.padding"]);
    }

    #[test]
    fn round_trips() {
        let c = CynefinConfig {
            seed: 42.0,
            width: 500.0,
            ..CynefinConfig::default()
        };
        let back: CynefinConfig =
            serde_json::from_value(serde_json::to_value(&c).unwrap()).unwrap();
        assert_eq!(back, c);
    }
}
