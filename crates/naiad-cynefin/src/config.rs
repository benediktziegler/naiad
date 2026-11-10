// Ported from @mermaid-js/diagram-cynefin 13.0.0-alpha.2, `src/layout/config.ts` and
// `src/generated/config-defaults.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `cynefin` config section. It keeps the values as given (so front matter and
//! `%%{init}%%` round-trip), and [`CynefinConfig::checked`] reads them as upstream's
//! `cynefinOptions` does: a value it cannot use is the default (or, for `boundaryAmplitude`,
//! clamped), with a `CYNEFIN_CONFIG_INVALID` warning.

use naiad_core::jsnum;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::layout::HEADROOM;

/// The `cynefin` config section as given; unset keys take upstream's defaults.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CynefinConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`); only `false` turns
    /// it off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_max_width: Option<Value>,
    /// The canvas width (800), a number of 1 or more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<Value>,
    /// The canvas height (600), a number of 1 or more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<Value>,
    /// The space around the canvas (40), a number of 0 or more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<Value>,
    /// Draw each domain's decision model and practice (true; JavaScript truthiness).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_domain_descriptions: Option<Value>,
    /// How far the fold and the horizon wave (8), clamped to [0, 50].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub boundary_amplitude: Option<Value>,
    /// The boundaries' seed (0: a hash of the render id), a finite number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seed: Option<Value>,
}

/// The options a cynefin render uses, each checked.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CynefinOptions {
    /// The canvas width.
    pub width: f64,
    /// The canvas height.
    pub height: f64,
    /// The space around the canvas.
    pub padding: f64,
    /// Whether the domains' descriptions are drawn.
    pub show_domain_descriptions: bool,
    /// The waves' amplitude, in [0, 50].
    pub boundary_amplitude: f64,
    /// The seed as given (0: none).
    pub seed: f64,
}

/// Upstream's defaults (`configDefaults`, less `useMaxWidth`).
pub const DEFAULTS: CynefinOptions = CynefinOptions {
    width: 800.0,
    height: 600.0,
    padding: 40.0,
    show_domain_descriptions: true,
    boundary_amplitude: 8.0,
    seed: 0.0,
};

/// A config value upstream could not use: the `CYNEFIN_CONFIG_INVALID` warning's message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// The message: `cynefin.width is "x", not a number of 1 or more; using the default 800`.
    pub message: String,
}

/// A value as upstream's message shows it: a string quoted, an object or array as JSON, else
/// JavaScript's `String`.
fn shown(v: &Value) -> String {
    match v {
        Value::String(s) => format!("\"{s}\""),
        Value::Object(_) | Value::Array(_) => jsnum::json_stringify(v),
        Value::Number(n) => jsnum::to_string(n.as_f64().unwrap_or(f64::NAN)),
        Value::Bool(b) => b.to_string(),
        Value::Null => "null".into(),
    }
}

/// A finite number, as JavaScript's `typeof v === 'number'` sees one (JSON has no others).
fn number(v: &Value) -> Option<f64> {
    v.as_f64()
}

/// JavaScript's `Boolean(v)`.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// Whether a canvas `w` × `h` with padding `p` stays finite times the layout's headroom.
fn fits(w: f64, h: f64, p: f64) -> bool {
    ((w + 2.0 * p) * HEADROOM).is_finite() && ((h + 2.0 * p) * HEADROOM).is_finite()
}

/// A value the core dropped (`null`) is unset.
fn given(v: &Option<Value>) -> Option<&Value> {
    v.as_ref().filter(|v| !v.is_null())
}

impl CynefinConfig {
    /// Whether the SVG scales to its container: anything but `false`.
    pub fn use_max_width(&self) -> bool {
        self.use_max_width != Some(Value::Bool(false))
    }

    /// The checked options and the values that could not be used, in upstream's order.
    pub fn checked(&self) -> (CynefinOptions, Vec<Problem>) {
        let mut problems = Vec::new();
        let mut invalid = |key: &str, v: &Value, wants: &str, used: f64, clamped: bool| {
            problems.push(Problem {
                message: format!(
                    "cynefin.{key} is {}, not {wants}; using {}{}",
                    shown(v),
                    if clamped { "" } else { "the default " },
                    jsnum::to_string(used)
                ),
            });
        };
        let d = DEFAULTS;
        let mut size = |key: &str,
                        value: &Option<Value>,
                        default: f64,
                        min: f64,
                        fit: &dyn Fn(f64) -> bool| {
            let Some(v) = given(value) else {
                return default;
            };
            let wants = format!("a number of {} or more", jsnum::to_string(min));
            match number(v) {
                Some(n) if n.is_finite() && n >= min => {
                    if fit(n) {
                        return n;
                    }
                    invalid(
                        key,
                        v,
                        &format!("{wants} that keeps the canvas finite"),
                        default,
                        false,
                    );
                }
                _ => invalid(key, v, &wants, default, false),
            }
            default
        };
        let width = size("width", &self.width, d.width, 1.0, &|v| {
            fits(v, d.height, d.padding)
        });
        let height = size("height", &self.height, d.height, 1.0, &|v| {
            fits(d.width, v, d.padding)
        });
        let padding = size("padding", &self.padding, d.padding, 0.0, &|v| {
            fits(width, height, v)
        });
        let boundary_amplitude = match given(&self.boundary_amplitude) {
            None => d.boundary_amplitude,
            Some(v) => {
                let wants = "a number from 0 to 50";
                match number(v) {
                    Some(n) if !n.is_nan() => {
                        let clamped = jsnum::min(50.0, jsnum::max(0.0, n));
                        if clamped != n {
                            invalid("boundaryAmplitude", v, wants, clamped, true);
                        }
                        clamped
                    }
                    _ => {
                        invalid("boundaryAmplitude", v, wants, d.boundary_amplitude, false);
                        d.boundary_amplitude
                    }
                }
            }
        };
        let seed = match given(&self.seed) {
            None => d.seed,
            Some(v) => match number(v) {
                Some(n) if n.is_finite() => n,
                _ => {
                    invalid("seed", v, "a finite number", d.seed, false);
                    d.seed
                }
            },
        };
        // v12 tests it for truth, so only an absent key takes the default.
        let show_domain_descriptions = given(&self.show_domain_descriptions).is_none_or(truthy);
        let options = CynefinOptions {
            width,
            height,
            padding,
            show_domain_descriptions,
            boundary_amplitude,
            seed,
        };
        (options, problems)
    }
}
