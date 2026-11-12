// Ported from @mermaid-js/diagram-treeview 13.0.0-alpha.1, `src/config.ts` and
// `src/generated/config-defaults.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `treeView` config section. It keeps the values as given (so front matter and
//! `%%{init}%%` round-trip), and reads them as upstream does: each key that does not read falls
//! back to its default with one `TREEVIEW_CONFIG_INVALID` warning.

use naiad_core::jsnum::{json_stringify, parse_number};
use naiad_core::preprocess::js_trim;
use naiad_core::{Diagnostic, Range};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// A `treeView` option that does not read, replaced by its default.
pub const TREEVIEW_CONFIG_INVALID: &str = "TREEVIEW_CONFIG_INVALID";

/// The `treeView` config section as given; unset keys take upstream's defaults.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TreeViewConfig {
    /// Scale the SVG to its container (true).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_max_width: Option<Value>,
    /// The indent of each level, besides `paddingX` (10).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row_indent: Option<Value>,
    /// The space left and right of a label (5).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding_x: Option<Value>,
    /// The space above and below a label (5).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding_y: Option<Value>,
    /// The width of the tree's lines (1).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_thickness: Option<Value>,
    /// Draw a folder or file icon before every name (false).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_icons: Option<Value>,
    /// The icon pack of icon names without one (none).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_icon_pack: Option<Value>,
    /// Icons by file name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filename_icons: Option<Value>,
    /// Icons by extension (`.rs` or `rs`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extension_icons: Option<Value>,
    /// In the schema, read by nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<Value>,
    /// In the schema, read by nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub look: Option<Value>,
    /// In the schema, read by nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<Value>,
    /// In the schema, read by nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_width: Option<Value>,
}

/// The checked options.
#[derive(Debug, Clone, PartialEq)]
pub struct TreeViewOptions {
    /// The indent of each level, besides `padding_x`.
    pub row_indent: f64,
    /// The space left and right of a label.
    pub padding_x: f64,
    /// The space above and below a label.
    pub padding_y: f64,
    /// The width of the tree's lines.
    pub line_thickness: f64,
    /// Whether every node gets an icon.
    pub show_icons: bool,
    /// The icon pack of icon names without one.
    pub default_icon_pack: String,
    /// Icons by file name, as given (string entries only).
    pub filename_icons: Option<Map<String, Value>>,
    /// Icons by extension.
    pub extension_icons: Option<Map<String, Value>>,
}

const ROW_INDENT: f64 = 10.0;
const PADDING_X: f64 = 5.0;
const PADDING_Y: f64 = 5.0;
const LINE_THICKNESS: f64 = 1.0;

/// JavaScript truthiness of a JSON value.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// How a warning shows a value: a string in quotes, anything else as JSON.
fn shown(v: &Value) -> String {
    match v {
        Value::String(s) => format!("\"{s}\""),
        v => json_stringify(v),
    }
}

/// A number, or a string that reads as one; else NaN.
fn config_number(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) if !js_trim(s).is_empty() => parse_number(s),
        _ => f64::NAN,
    }
}

/// `value` when it is a plain object: its string entries.
fn icon_map(v: &Value) -> Option<Map<String, Value>> {
    let Value::Object(map) = v else { return None };
    Some(
        map.iter()
            .filter(|(_, v)| v.is_string())
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
    )
}

impl TreeViewConfig {
    /// The options, each checked; `warn` (when given) is told once per key that falls back.
    pub fn options(&self, mut warn: Option<&mut Vec<Diagnostic>>) -> TreeViewOptions {
        let mut invalid = |key: &str, given: &Value, wants: &str, used: &str| {
            if let Some(w) = warn.as_deref_mut() {
                w.push(Diagnostic::warning(
                    TREEVIEW_CONFIG_INVALID,
                    format!(
                        "treeView.{key} is {}, not {wants}; using the default {used}",
                        shown(given)
                    ),
                    Range::default(),
                ));
            }
        };
        let mut length = |key: &str, given: &Option<Value>, default: f64| -> f64 {
            let Some(v) = given else { return default };
            let n = config_number(v);
            if n.is_finite() && n >= 0.0 {
                return n;
            }
            invalid(
                key,
                v,
                "a number of 0 or more",
                &naiad_core::jsnum::to_string(default),
            );
            default
        };
        let row_indent = length("rowIndent", &self.row_indent, ROW_INDENT);
        let padding_x = length("paddingX", &self.padding_x, PADDING_X);
        let padding_y = length("paddingY", &self.padding_y, PADDING_Y);
        let line_thickness = length("lineThickness", &self.line_thickness, LINE_THICKNESS);
        let default_icon_pack = match &self.default_icon_pack {
            None => String::new(),
            Some(Value::String(s)) => s.clone(),
            Some(v) => {
                invalid("defaultIconPack", v, "a string", "\"\"");
                String::new()
            }
        };
        let mut map = |key: &str, given: &Option<Value>| {
            let v = given.as_ref()?;
            let m = icon_map(v);
            if m.is_none() {
                invalid(key, v, "a map of names to icons", "{}");
            }
            m
        };
        let filename_icons = map("filenameIcons", &self.filename_icons);
        let extension_icons = map("extensionIcons", &self.extension_icons);
        TreeViewOptions {
            row_indent,
            padding_x,
            padding_y,
            line_thickness,
            show_icons: self.show_icons.as_ref().is_some_and(truthy),
            default_icon_pack,
            filename_icons,
            extension_icons,
        }
    }

    /// `useMaxWidth` (default true): only a falsy value turns it off.
    pub fn use_max_width(&self) -> bool {
        self.use_max_width.as_ref().is_none_or(truthy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_leniently() {
        let c: TreeViewConfig = serde_json::from_value(json!({
            "rowIndent": " 12 ", "paddingX": -1, "paddingY": "x", "lineThickness": true,
            "showIcons": "yes", "defaultIconPack": 3, "filenameIcons": [], "useMaxWidth": 0,
        }))
        .unwrap();
        let mut w = Vec::new();
        let o = c.options(Some(&mut w));
        assert_eq!(o.row_indent, 12.0);
        assert_eq!(o.padding_x, 5.0);
        assert!(o.show_icons);
        assert!(!c.use_max_width());
        let messages: Vec<&str> = w.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(
            messages,
            [
                "treeView.paddingX is -1, not a number of 0 or more; using the default 5",
                "treeView.paddingY is \"x\", not a number of 0 or more; using the default 5",
                "treeView.lineThickness is true, not a number of 0 or more; using the default 1",
                "treeView.defaultIconPack is 3, not a string; using the default \"\"",
                "treeView.filenameIcons is [], not a map of names to icons; using the default {}",
            ]
        );
    }
}
