// Ported from mermaid 12.3.0, the `treeView` section of `src/schemas/config.schema.yaml` (its
// defaults) as `src/diagrams/treeView/db.ts` (`cleanAndMerge`) and `renderer.ts` read it.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `treeView` config section.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The largest length naiad takes. Mermaid 12 has no limit.
pub const MAX_LENGTH: f64 = 1_000.0;

/// The `treeView` config section, with Mermaid 12's defaults. Read leniently: `null` means the
/// default, and a value of the wrong type or a length that is not a finite number from 0 to
/// [`MAX_LENGTH`] means the default with a `TREEVIEW_CONFIG_IGNORED` warning.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "RawConfig")]
pub struct TreeViewConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`).
    pub use_max_width: bool,
    /// The indent of each level, besides `paddingX` (10).
    pub row_indent: f64,
    /// The space left and right of a label (5).
    pub padding_x: f64,
    /// The space above and below a label (5).
    pub padding_y: f64,
    /// The width of the tree's lines (1).
    pub line_thickness: f64,
    /// Draw a folder or file icon before every name (false).
    pub show_icons: bool,
    /// The icon pack of icon names without a pack (none).
    pub default_icon_pack: String,
    /// Icons by file name.
    pub filename_icons: BTreeMap<String, String>,
    /// Icons by extension (`.rs` or `rs`).
    pub extension_icons: BTreeMap<String, String>,
    /// Keys whose values were refused.
    #[serde(skip)]
    pub refused: Vec<String>,
}

impl Default for TreeViewConfig {
    fn default() -> Self {
        RawConfig::default().into()
    }
}

/// [`TreeViewConfig`] as written.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawConfig {
    use_max_width: Option<Value>,
    row_indent: Option<Value>,
    padding_x: Option<Value>,
    padding_y: Option<Value>,
    line_thickness: Option<Value>,
    show_icons: Option<Value>,
    default_icon_pack: Option<Value>,
    filename_icons: Option<Value>,
    extension_icons: Option<Value>,
}

fn length(v: Option<Value>, default: f64, key: &str, refused: &mut Vec<String>) -> f64 {
    match v {
        None | Some(Value::Null) => default,
        Some(Value::Number(n)) if n.as_f64().is_some_and(|n| (0.0..=MAX_LENGTH).contains(&n)) => {
            n.as_f64().unwrap_or(default)
        }
        Some(_) => {
            refused.push(format!("treeView.{key}"));
            default
        }
    }
}

fn flag(v: Option<Value>, default: bool, key: &str, refused: &mut Vec<String>) -> bool {
    match v {
        None | Some(Value::Null) => default,
        Some(Value::Bool(b)) => b,
        Some(_) => {
            refused.push(format!("treeView.{key}"));
            default
        }
    }
}

fn icons(v: Option<Value>, key: &str, refused: &mut Vec<String>) -> BTreeMap<String, String> {
    match v {
        None | Some(Value::Null) => BTreeMap::new(),
        Some(Value::Object(m)) => m
            .into_iter()
            .filter_map(|(k, v)| match v {
                Value::String(s) => Some((k, s)),
                _ => None,
            })
            .collect(),
        Some(_) => {
            refused.push(format!("treeView.{key}"));
            BTreeMap::new()
        }
    }
}

impl From<RawConfig> for TreeViewConfig {
    fn from(raw: RawConfig) -> Self {
        let mut refused = Vec::new();
        let r = &mut refused;
        Self {
            use_max_width: flag(raw.use_max_width, true, "useMaxWidth", r),
            row_indent: length(raw.row_indent, 10.0, "rowIndent", r),
            padding_x: length(raw.padding_x, 5.0, "paddingX", r),
            padding_y: length(raw.padding_y, 5.0, "paddingY", r),
            line_thickness: length(raw.line_thickness, 1.0, "lineThickness", r),
            show_icons: flag(raw.show_icons, false, "showIcons", r),
            default_icon_pack: match raw.default_icon_pack {
                None | Some(Value::Null) => String::new(),
                Some(Value::String(s)) => s,
                Some(_) => {
                    r.push("treeView.defaultIconPack".into());
                    String::new()
                }
            },
            filename_icons: icons(raw.filename_icons, "filenameIcons", r),
            extension_icons: icons(raw.extension_icons, "extensionIcons", r),
            refused,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_leniently() {
        let c: TreeViewConfig = serde_json::from_str(
            r#"{"rowIndent": 20, "paddingX": -1, "paddingY": "x", "showIcons": true,
                "extensionIcons": {"rs": "rust", "n": 1}, "useMaxWidth": null}"#,
        )
        .unwrap();
        assert_eq!(c.row_indent, 20.0);
        assert_eq!(c.padding_x, 5.0);
        assert_eq!(c.padding_y, 5.0);
        assert!(c.show_icons && c.use_max_width);
        assert_eq!(c.extension_icons.len(), 1);
        assert_eq!(c.refused, ["treeView.paddingX", "treeView.paddingY"]);
        let back: TreeViewConfig =
            serde_json::from_value(serde_json::to_value(&c).unwrap()).unwrap();
        assert_eq!(back.row_indent, 20.0);
        assert_eq!(back.extension_icons, c.extension_icons);
    }
}
