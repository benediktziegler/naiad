// Ported from @mermaid-js/diagram-mindmap 13.0.0-alpha.1, `src/generated/config-defaults.ts`
// and the config reads of `src/plugin.ts`, `src/layout/prepare.ts` and `src/render/render.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `mindmap` config section. It keeps the values as given (so front matter and
//! `%%{init}%%` round-trip), and reads them as upstream does: `colorBy` is `depth` or else
//! `branch`, only `false` turns `useMaxWidth` off, and a length it cannot use is the default,
//! with a `MINDMAP_CONFIG_IGNORED` warning.

use naiad_core::jsnum;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::ColorBy;

/// The `mindmap` config section as given; unset keys take upstream's defaults.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MindmapConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`); only `false` turns
    /// it off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_max_width: Option<Value>,
    /// How nodes get their colour: `depth`, else by branch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color_by: Option<Value>,
    /// The space round a node's label and round the drawing (10), a number of 0 or more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<Value>,
    /// The width labels wrap at (200), a number above 0.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_node_width: Option<Value>,
    /// Mermaid 12's layout algorithm (`cose-bilkent`); v13 reads `layout` instead.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout_algorithm: Option<Value>,
}

/// The default padding.
pub const PADDING: f64 = 10.0;
/// The default width labels wrap at.
pub const MAX_NODE_WIDTH: f64 = 200.0;
/// The range `mindmap.maxNodeWidth` is held in (D769).
pub const MAX_NODE_WIDTH_RANGE: (f64, f64) = (120.0, 1200.0);

/// A whole decimal number, blanks round it allowed (`^\s*[+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?\s*$`).
fn numeric(s: &str) -> bool {
    let t = naiad_core::preprocess::js_trim(s).as_bytes();
    let mut i = 0;
    if matches!(t.first(), Some(b'+' | b'-')) {
        i += 1;
    }
    let digits = |i: &mut usize| {
        let s = *i;
        while t.get(*i).is_some_and(u8::is_ascii_digit) {
            *i += 1;
        }
        *i > s
    };
    if digits(&mut i) {
        if t.get(i) == Some(&b'.') {
            i += 1;
            digits(&mut i);
        }
    } else if t.get(i) == Some(&b'.') {
        i += 1;
        if !digits(&mut i) {
            return false;
        }
    } else {
        return false;
    }
    if matches!(t.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(t.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        if !digits(&mut i) {
            return false;
        }
    }
    i == t.len()
}

impl MindmapConfig {
    /// Whether the SVG scales to its container: anything but `false`.
    pub fn use_max_width(&self) -> bool {
        self.use_max_width != Some(Value::Bool(false))
    }

    /// How nodes get their colour.
    pub fn color_by(&self) -> ColorBy {
        match &self.color_by {
            Some(Value::String(s)) if s == "depth" => ColorBy::Depth,
            _ => ColorBy::Branch,
        }
    }

    /// The padding and the wrapping width as the layout reads them, with a warning message
    /// for each value it cannot use.
    pub fn lengths(&self) -> (f64, f64, Vec<String>) {
        let mut problems = Vec::new();
        let padding = length_of(
            &self.padding,
            PADDING,
            "mindmap.padding",
            false,
            &mut problems,
        );
        let max_width = wrap_width(&self.max_node_width, &mut problems);
        (padding, max_width, problems)
    }
}

/// `mindmap.maxNodeWidth` (D769): a number above 0 (or a whole numeric string) held in the
/// range 120 to 1200, with one warning when that changes it; anything else is `length_of`'s.
fn wrap_width(value: &Option<Value>, problems: &mut Vec<String>) -> f64 {
    let path = "mindmap.maxNodeWidth";
    let width = length_of(value, MAX_NODE_WIDTH, path, true, problems);
    let (min, max) = MAX_NODE_WIDTH_RANGE;
    let clamped = jsnum::min(jsnum::max(width, min), max);
    if clamped != width {
        problems.push(format!(
            "Adjusted {path}: {} is outside {} to {}; using {}",
            jsnum::to_string(width),
            jsnum::to_string(min),
            jsnum::to_string(max),
            jsnum::to_string(clamped),
        ));
    }
    clamped
}

/// Upstream's `lengthOf`: a number, or a whole numeric string, of at least 0 (above 0 when
/// `positive`); else the default, with a warning.
fn length_of(
    value: &Option<Value>,
    fallback: f64,
    path: &str,
    positive: bool,
    problems: &mut Vec<String>,
) -> f64 {
    let Some(v) = value else {
        return fallback;
    };
    let n = match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) if numeric(s) => Some(jsnum::parse_number(s)),
        _ => None,
    };
    if let Some(n) = n
        && n.is_finite()
        && (if positive { n > 0.0 } else { n >= 0.0 })
    {
        return n;
    }
    let want = if positive { "above" } else { "of at least" };
    problems.push(format!(
        "Ignored {path}: it is not a number {want} 0; using {}",
        jsnum::to_string(fallback)
    ));
    fallback
}
