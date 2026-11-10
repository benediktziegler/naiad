// Ported from @mermaid-js/diagram-timeline 13.0.0-alpha.2: the `timeline` config keys that
// `src/layout/env.ts` and `src/render/render.ts` read.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `timeline` config section.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A config length: a JSON number of at least 0. Anything else is kept as written, so the
/// layout can warn about it (`TIMELINE_CONFIG_IGNORED`) and use the default.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Length {
    /// Not set (or `null`): the default, without a warning.
    Unset,
    /// A usable length in px.
    Px(f64),
    /// A refused value, as written.
    Refused(Value),
}

impl Length {
    /// A length as written: unset for none or `null`, a number of at least 0, else refused.
    pub fn from_value(v: Option<Value>) -> Self {
        match v {
            None | Some(Value::Null) => Self::Unset,
            Some(Value::Number(n)) => match n.as_f64() {
                Some(x) if x.is_finite() && x >= 0.0 => Self::Px(x),
                _ => Self::Refused(Value::Number(n)),
            },
            Some(other) => Self::Refused(other),
        }
    }
}

/// The `timeline` config section, read as upstream reads it. Upstream has no defaults for it:
/// an unset key takes v12's effective value. Lengths that are not numbers of at least 0 fall
/// back to the default with a `TIMELINE_CONFIG_IGNORED` warning. Upstream's other `timeline`
/// keys (v12's, which it no longer reads) are not kept: the facade reports them as
/// `OPTION_UNKNOWN` warnings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "RawConfig")]
pub struct TimelineConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`).
    pub use_max_width: bool,
    /// Where the axis starts, left of the boxes (default 150).
    pub left_margin: Length,
    /// The margin around the drawing (default 50).
    pub padding: Length,
    /// Draw every period in the first colour when there are no sections.
    pub disable_multicolor: bool,
    /// Mermaid's root `fontSize` (not a `timeline` key): box heights scale with it (default
    /// 16). The facade copies it here from its options.
    #[serde(skip)]
    pub font_size: Length,
}

impl Default for TimelineConfig {
    fn default() -> Self {
        RawConfig::default().into()
    }
}

/// [`TimelineConfig`] as written.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawConfig {
    use_max_width: Option<Value>,
    left_margin: Option<Value>,
    padding: Option<Value>,
    disable_multicolor: Option<Value>,
}

impl From<RawConfig> for TimelineConfig {
    fn from(r: RawConfig) -> Self {
        Self {
            use_max_width: !matches!(r.use_max_width, Some(Value::Bool(false))),
            left_margin: Length::from_value(r.left_margin),
            padding: Length::from_value(r.padding),
            disable_multicolor: matches!(r.disable_multicolor, Some(Value::Bool(true))),
            font_size: Length::Unset,
        }
    }
}
