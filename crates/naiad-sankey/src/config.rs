// Ported from @mermaid-js/diagram-sankey 13.0.0-alpha.1, `src/config.ts` and
// `src/generated/config-defaults.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `sankey` config section. It keeps the values as given (so front matter and `%%{init}%%`
//! round-trip), and [`SankeyConfig::checked`] reads them as upstream's `sankeyLayoutConfig`
//! does: a value it cannot use is the default, with one `SANKEY_CONFIG_INVALID` warning per key,
//! and every colour that fails core's colour check is named in one `SANKEY_COLOR_INVALID`.

use std::collections::HashMap;

use naiad_core::jsnum;
use naiad_core::svg::check_css_color;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The `sankey` config section as given; unset keys take upstream's defaults.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SankeyConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`) (true).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_max_width: Option<Value>,
    /// The layout's width (600).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<Value>,
    /// The layout's height (400).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<Value>,
    /// `gradient` (the default), `source`, `target`, or one colour for every link.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link_color: Option<Value>,
    /// `justify` (the default), `left`, `right` or `center`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node_alignment: Option<Value>,
    /// Write each node's value after its name (true).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_values: Option<Value>,
    /// Text before a value ("").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prefix: Option<Value>,
    /// Text after a value ("").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suffix: Option<Value>,
    /// A node's width (10).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node_width: Option<Value>,
    /// The gap between nodes in a column (12).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node_padding: Option<Value>,
    /// `legacy` (the default) or `outlined` (labels with a halo, placed by layer).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_style: Option<Value>,
    /// Colours by node name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub node_colors: Option<Value>,
}

/// How nodes are placed in columns (d3-sankey's aligns).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alignment {
    /// `sankeyLeft`: by depth.
    Left,
    /// `sankeyRight`: by height from the right.
    Right,
    /// `sankeyCenter`.
    Center,
    /// `sankeyJustify`: sinks in the last column.
    Justify,
}

/// How labels are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabelStyle {
    /// Plain text, left or right of the node by its side of the diagram.
    Legacy,
    /// Text with a halo, left of nodes before the central layer.
    Outlined,
}

/// How links are painted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkColor {
    /// A gradient from the source's colour to the target's.
    Gradient,
    /// The source's colour.
    Source,
    /// The target's colour.
    Target,
    /// One colour for every link.
    Color(String),
}

/// The options a sankey render uses, each checked.
#[derive(Debug, Clone, PartialEq)]
pub struct SankeyOptions {
    /// The layout's width.
    pub width: f64,
    /// The layout's height.
    pub height: f64,
    /// A node's width.
    pub node_width: f64,
    /// The gap between nodes in a column.
    pub node_padding: f64,
    /// How nodes are placed in columns.
    pub alignment: Alignment,
    /// Whether values follow names.
    pub show_values: bool,
    /// Text before a value.
    pub prefix: String,
    /// Text after a value.
    pub suffix: String,
    /// How labels are drawn.
    pub label_style: LabelStyle,
    /// Whether the SVG scales to its container.
    pub use_max_width: bool,
    /// Colours by node name, each checked.
    pub node_colors: HashMap<String, String>,
    /// How links are painted.
    pub link_color: LinkColor,
}

/// A config value upstream could not use: the warning's code and message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// `SANKEY_CONFIG_INVALID` or `SANKEY_COLOR_INVALID`.
    pub code: &'static str,
    /// The message.
    pub message: String,
}

/// How a message shows a value: a string in quotes, else its JSON.
fn shown(v: &Value) -> String {
    match v {
        Value::String(s) => format!("\"{s}\""),
        other => jsnum::json_stringify(other),
    }
}

/// A finite number of 0 or more, or a string that reads as one.
fn length(v: &Value) -> Option<f64> {
    let n = match v {
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) if !naiad_core::preprocess::js_trim(s).is_empty() => {
            jsnum::parse_number(s)
        }
        _ => f64::NAN,
    };
    (n.is_finite() && n >= 0.0).then_some(n)
}

/// Reads config values as upstream's readers do, collecting one problem per bad key.
#[derive(Default)]
struct Reader {
    problems: Vec<Problem>,
}

impl Reader {
    fn invalid(&mut self, key: &str, value: &Value, wants: &str, using: &str) {
        self.problems.push(Problem {
            code: "SANKEY_CONFIG_INVALID",
            message: format!(
                "sankey.{key} is {}, not {wants}; using {using}",
                shown(value)
            ),
        });
    }

    fn length(&mut self, key: &str, value: &Option<Value>, default: f64) -> f64 {
        let Some(v) = value else { return default };
        length(v).unwrap_or_else(|| {
            let using = format!("the default {}", jsnum::to_string(default));
            self.invalid(key, v, "a number of 0 or more", &using);
            default
        })
    }

    fn boolean(&mut self, key: &str, value: &Option<Value>, default: bool) -> bool {
        match value {
            None => default,
            Some(Value::Bool(b)) => *b,
            Some(v) => {
                self.invalid(key, v, "true or false", &format!("the default {default}"));
                default
            }
        }
    }

    fn string(&mut self, key: &str, value: &Option<Value>) -> String {
        match value {
            None => String::new(),
            Some(Value::String(s)) => s.clone(),
            Some(v) => {
                self.invalid(key, v, "a string", "the default \"\"");
                String::new()
            }
        }
    }

    /// The value of the name in `choices` (listed in upstream's order) that `value` is, else
    /// that of `choices[default]`.
    fn one_of<T: Copy>(
        &mut self,
        key: &str,
        value: &Option<Value>,
        choices: &[(&str, T)],
        default: usize,
    ) -> T {
        let (name, fallback) = choices[default];
        let Some(v) = value else { return fallback };
        if let Some(&(_, c)) = choices.iter().find(|(n, _)| v.as_str() == Some(n)) {
            return c;
        }
        let names: Vec<&str> = choices.iter().map(|(n, _)| *n).collect();
        let wants = format!("one of {}", names.join(", "));
        self.invalid(key, v, &wants, &format!("the default \"{name}\""));
        fallback
    }
}

impl SankeyConfig {
    /// The checked options and the values that could not be used, as upstream warns them.
    pub fn checked(&self) -> (SankeyOptions, Vec<Problem>) {
        let mut r = Reader::default();
        let width = r.length("width", &self.width, 600.0);
        let height = r.length("height", &self.height, 400.0);
        let node_width = r.length("nodeWidth", &self.node_width, 10.0);
        let node_padding = r.length("nodePadding", &self.node_padding, 12.0);
        let alignment = r.one_of(
            "nodeAlignment",
            &self.node_alignment,
            &[
                ("left", Alignment::Left),
                ("right", Alignment::Right),
                ("center", Alignment::Center),
                ("justify", Alignment::Justify),
            ],
            3,
        );
        let show_values = r.boolean("showValues", &self.show_values, true);
        let prefix = r.string("prefix", &self.prefix);
        let suffix = r.string("suffix", &self.suffix);
        let label_style = r.one_of(
            "labelStyle",
            &self.label_style,
            &[
                ("legacy", LabelStyle::Legacy),
                ("outlined", LabelStyle::Outlined),
            ],
            0,
        );
        let use_max_width = r.boolean("useMaxWidth", &self.use_max_width, true);
        let mut dropped: Vec<(String, String)> = Vec::new();
        let link_color = match &self.link_color {
            None => LinkColor::Gradient,
            Some(Value::String(s)) if s == "gradient" => LinkColor::Gradient,
            Some(Value::String(s)) if s == "source" => LinkColor::Source,
            Some(Value::String(s)) if s == "target" => LinkColor::Target,
            Some(v) => match v.as_str().and_then(check_css_color) {
                Some(c) => LinkColor::Color(c),
                None => {
                    dropped.push(("linkColor".into(), shown(v)));
                    LinkColor::Gradient
                }
            },
        };
        let mut node_colors = HashMap::new();
        match &self.node_colors {
            None => {}
            Some(Value::Object(map)) => {
                for (id, value) in jsnum::js_entries(map) {
                    match value.as_str().and_then(check_css_color) {
                        Some(c) => {
                            node_colors.insert(id.clone(), c);
                        }
                        None => dropped.push((format!("nodeColors.{id}"), shown(value))),
                    }
                }
            }
            Some(v) => r.invalid("nodeColors", v, "an object of node colours", "none"),
        }
        if !dropped.is_empty() {
            let list: Vec<String> = dropped
                .iter()
                .map(|(k, v)| format!("sankey.{k} {v}"))
                .collect();
            r.problems.push(Problem {
                code: "SANKEY_COLOR_INVALID",
                message: format!(
                    "Not a colour, so the default is drawn instead: {}",
                    list.join(", ")
                ),
            });
        }
        let options = SankeyOptions {
            width,
            height,
            node_width,
            node_padding,
            alignment,
            show_values,
            prefix,
            suffix,
            label_style,
            use_max_width,
            node_colors,
            link_color,
        };
        (options, r.problems)
    }
}
