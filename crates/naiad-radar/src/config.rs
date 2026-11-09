// Ported from mermaid 12.3.0, the `radar` section of `src/schemas/config.schema.yaml` (its
// defaults) as `src/diagrams/radar/db.ts` and `renderer.ts` read it.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `radar` config section.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The largest size or margin naiad draws (Mermaid 12 has no limit).
pub const MAX_SIZE: f64 = 10_000.0;

/// The largest factor or tension, either way (Mermaid 12 has no limit).
pub const MAX_FACTOR: f64 = 100.0;

/// The `radar` config section, with Mermaid 12's defaults. Read leniently: `null` or a value
/// of the wrong type means the default (with a `RADAR_CONFIG_IGNORED` warning for a wrong
/// type); sizes and margins must be finite, at least 0 and at most [`MAX_SIZE`], factors and
/// the tension at most [`MAX_FACTOR`] either way.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "RawConfig")]
pub struct RadarConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`).
    pub use_max_width: bool,
    /// The chart's width, margins excluded (600).
    pub width: f64,
    /// The chart's height, margins excluded (600).
    pub height: f64,
    /// The top margin (50), where the title goes.
    pub margin_top: f64,
    /// The right margin (50).
    pub margin_right: f64,
    /// The bottom margin (50).
    pub margin_bottom: f64,
    /// The left margin (50).
    pub margin_left: f64,
    /// The axis lines' length, in radii (1).
    pub axis_scale_factor: f64,
    /// The axis labels' distance, in radii (1.05).
    pub axis_label_factor: f64,
    /// How round the curves are (0.17; 0 draws straight lines).
    pub curve_tension: f64,
    /// Keys whose values were refused, as dotted paths.
    #[serde(skip)]
    pub refused: Vec<String>,
}

impl Default for RadarConfig {
    fn default() -> Self {
        RawConfig::default().into()
    }
}

/// [`RadarConfig`] as written.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawConfig {
    use_max_width: Option<Value>,
    width: Option<Value>,
    height: Option<Value>,
    margin_top: Option<Value>,
    margin_right: Option<Value>,
    margin_bottom: Option<Value>,
    margin_left: Option<Value>,
    axis_scale_factor: Option<Value>,
    axis_label_factor: Option<Value>,
    curve_tension: Option<Value>,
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
        self.0.push(format!("radar.{key}"));
        default
    }
}

impl From<RawConfig> for RadarConfig {
    fn from(r: RawConfig) -> Self {
        let mut rd = Reader(Vec::new());
        let len = (0.0, MAX_SIZE);
        let factor = (-MAX_FACTOR, MAX_FACTOR);
        Self {
            use_max_width: rd.flag("useMaxWidth", r.use_max_width, true),
            width: rd.number("width", r.width, 600.0, len),
            height: rd.number("height", r.height, 600.0, len),
            margin_top: rd.number("marginTop", r.margin_top, 50.0, len),
            margin_right: rd.number("marginRight", r.margin_right, 50.0, len),
            margin_bottom: rd.number("marginBottom", r.margin_bottom, 50.0, len),
            margin_left: rd.number("marginLeft", r.margin_left, 50.0, len),
            axis_scale_factor: rd.number("axisScaleFactor", r.axis_scale_factor, 1.0, factor),
            axis_label_factor: rd.number("axisLabelFactor", r.axis_label_factor, 1.05, factor),
            curve_tension: rd.number("curveTension", r.curve_tension, 0.17, factor),
            refused: rd.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_leniently() {
        let c: RadarConfig = serde_json::from_value(serde_json::json!({
            "width": -1,
            "height": null,
            "curveTension": 0.5,
            "useMaxWidth": "no",
        }))
        .unwrap();
        assert_eq!(c.width, 600.0);
        assert_eq!(c.height, 600.0);
        assert_eq!(c.curve_tension, 0.5);
        assert!(c.use_max_width);
        assert_eq!(c.refused, ["radar.useMaxWidth", "radar.width"]);
    }

    #[test]
    fn round_trips() {
        let c = RadarConfig {
            width: 400.0,
            curve_tension: 0.0,
            ..RadarConfig::default()
        };
        let back: RadarConfig = serde_json::from_value(serde_json::to_value(&c).unwrap()).unwrap();
        assert_eq!(back, c);
    }
}
