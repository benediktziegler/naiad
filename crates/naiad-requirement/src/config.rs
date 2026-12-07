// Ported from @mermaid-js/diagram-requirement 13.0.0-alpha.1: `src/generated/config-defaults.ts`
// and the config reads of `src/render/render.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `requirement` config section.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The `requirement` config section, read as upstream reads it: only `useMaxWidth` is drawn
/// with (only `false` turns it off). v12's box keys (`rect_fill`, `text_color`,
/// `rect_border_size`, `rect_border_color`, `rect_min_width`, `rect_min_height`, `fontSize`,
/// `rect_padding`, `line_height`) are kept as written and read by nothing, as upstream: the
/// theme draws the boxes. A JSON `null` is a missing key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "RawConfig")]
pub struct RequirementConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`).
    #[serde(rename = "useMaxWidth")]
    pub use_max_width: bool,
    /// Not read (v12's box fill).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rect_fill: Option<Value>,
    /// Not read (v12's text colour).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_color: Option<Value>,
    /// Not read (v12's border width).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rect_border_size: Option<Value>,
    /// Not read (v12's border colour).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rect_border_color: Option<Value>,
    /// Not read (v12's least box width).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rect_min_width: Option<Value>,
    /// Not read (v12's least box height).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rect_min_height: Option<Value>,
    /// Not read (labels use the global font size).
    #[serde(rename = "fontSize", skip_serializing_if = "Option::is_none")]
    pub font_size: Option<Value>,
    /// Not read (v12's box padding).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rect_padding: Option<Value>,
    /// Not read (v12's line height).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_height: Option<Value>,
    /// The relation line curve (`curved`, `linear`, `step`, …); unset, the root `curve` and then
    /// `rounded` apply. A value that is not a string is drawn as an unknown name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub curve: Option<Value>,
}

impl RequirementConfig {
    /// The `curve` name as written: a value that is not a string reads as an unknown name.
    pub(crate) fn curve_name(&self) -> Option<&str> {
        match &self.curve {
            Some(Value::String(s)) => Some(s),
            Some(_) => Some(""),
            None => None,
        }
    }
}

impl Default for RequirementConfig {
    fn default() -> Self {
        RawConfig::default().into()
    }
}

/// [`RequirementConfig`] as written.
#[derive(Deserialize, Default)]
#[serde(default)]
struct RawConfig {
    #[serde(rename = "useMaxWidth")]
    use_max_width: Option<Value>,
    rect_fill: Option<Value>,
    text_color: Option<Value>,
    rect_border_size: Option<Value>,
    rect_border_color: Option<Value>,
    rect_min_width: Option<Value>,
    rect_min_height: Option<Value>,
    #[serde(rename = "fontSize")]
    font_size: Option<Value>,
    rect_padding: Option<Value>,
    line_height: Option<Value>,
    curve: Option<Value>,
}

impl From<RawConfig> for RequirementConfig {
    fn from(r: RawConfig) -> Self {
        let keep = |v: Option<Value>| v.filter(|v| !v.is_null());
        Self {
            use_max_width: !matches!(r.use_max_width, Some(Value::Bool(false))),
            rect_fill: keep(r.rect_fill),
            text_color: keep(r.text_color),
            rect_border_size: keep(r.rect_border_size),
            rect_border_color: keep(r.rect_border_color),
            rect_min_width: keep(r.rect_min_width),
            rect_min_height: keep(r.rect_min_height),
            font_size: keep(r.font_size),
            rect_padding: keep(r.rect_padding),
            line_height: keep(r.line_height),
            curve: keep(r.curve),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let c: RequirementConfig =
            serde_json::from_str(r#"{"useMaxWidth":false,"rect_fill":"red","fontSize":null}"#)
                .unwrap();
        assert!(!c.use_max_width);
        assert_eq!(c.rect_fill, Some(Value::from("red")));
        assert_eq!(c.font_size, None);
        let again: RequirementConfig =
            serde_json::from_value(serde_json::to_value(&c).unwrap()).unwrap();
        assert_eq!(again, c);
    }
}
