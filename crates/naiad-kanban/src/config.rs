// Ported from @mermaid-js/diagram-kanban 13.0.0-alpha.1, `src/generated/config-defaults.ts` and
// `configLengths` in `src/layout/metrics.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `kanban` config section. It keeps the values as given (so front matter and
//! `%%{init}%%` round-trip), and [`KanbanConfig::lengths`] reads them as upstream's
//! `configLengths` does.

use naiad_core::jsnum;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A `kanban` config value the layout can't honour: it lays out with another.
pub const KANBAN_CONFIG_IGNORED: &str = "KANBAN_CONFIG_IGNORED";

/// The default `sectionWidth`, px.
pub const SECTION_WIDTH: f64 = 200.0;
/// The default `padding`, px.
pub const PADDING: f64 = 8.0;
/// The largest length the config may set, px.
pub const MAX_LENGTH: f64 = 10_000.0;
/// The space a card's label wraps inside its column (`wrapInset`), px.
pub const WRAP_INSET: f64 = 35.0;
/// The least wrap width (`minWrap`), px.
pub const MIN_WRAP: f64 = 1.0;
/// The least `sectionWidth`, px: card labels still wrap at `minWrap`.
pub const MIN_SECTION_WIDTH: f64 = WRAP_INSET + MIN_WRAP;

/// The `kanban` config section as given; unset keys take upstream's defaults.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct KanbanConfig {
    /// Scale the SVG to its container (true); only `false` turns it off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_max_width: Option<Value>,
    /// The space around the board (8 px), a number or numeric string from 0 to 10,000.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<Value>,
    /// A column's width (200 px; 0 is the default), from 36 to 10,000.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section_width: Option<Value>,
    /// The link of a ticket: its first `#TICKET#` is replaced by the card's ticket.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticket_base_url: Option<Value>,
}

/// One config warning: its message and path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ignored {
    /// The message.
    pub message: String,
    /// `kanban.<key>`.
    pub path: String,
}

/// A value upstream sees: the core drops a `null` before the plugin reads the section.
fn given(v: &Option<Value>) -> Option<&Value> {
    v.as_ref().filter(|v| !v.is_null())
}

/// `/^\s*[+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?\s*$/i`.
fn numeric(s: &str) -> bool {
    let t = naiad_core::preprocess::js_trim(s).as_bytes();
    let mut i = 0;
    if matches!(t.first(), Some(b'+' | b'-')) {
        i += 1;
    }
    let digits = |i: &mut usize| {
        let from = *i;
        while *i < t.len() && t[*i].is_ascii_digit() {
            *i += 1;
        }
        *i > from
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

impl KanbanConfig {
    /// Whether the SVG scales to its container: only `false` turns it off.
    pub fn use_max_width(&self) -> bool {
        given(&self.use_max_width) != Some(&Value::Bool(false))
    }

    /// The ticket base URL, when it is a non-empty string.
    pub fn ticket_base_url(&self) -> Option<&str> {
        match given(&self.ticket_base_url) {
            Some(Value::String(s)) if !s.is_empty() => Some(s),
            _ => None,
        }
    }

    /// `sectionWidth` and `padding` in px, with a warning for each value it could not use.
    pub fn lengths(&self) -> (f64, f64, Vec<Ignored>) {
        let mut warnings = Vec::new();
        let mut read = |key: &str, value: &Option<Value>, fallback: f64| -> f64 {
            let Some(v) = given(value) else {
                return fallback;
            };
            let n = match v {
                Value::Number(n) => n.as_f64(),
                Value::String(s) if numeric(s) => Some(jsnum::parse_number(s)),
                _ => None,
            };
            if let Some(n) = n.filter(|n| n.is_finite() && (0.0..=MAX_LENGTH).contains(n)) {
                if key != "sectionWidth" {
                    return n;
                }
                if n == 0.0 {
                    return fallback;
                }
                if n >= MIN_SECTION_WIDTH {
                    return n;
                }
                warnings.push(Ignored {
                    message: format!(
                        "Ignored kanban.{key}: a column narrower than {} px leaves its cards no width; using {}",
                        jsnum::to_string(MIN_SECTION_WIDTH),
                        jsnum::to_string(MIN_SECTION_WIDTH)
                    ),
                    path: format!("kanban.{key}"),
                });
                return MIN_SECTION_WIDTH;
            }
            warnings.push(Ignored {
                message: format!(
                    "Ignored kanban.{key}: it is not a number from 0 to {}; using {}",
                    jsnum::to_string(MAX_LENGTH),
                    jsnum::to_string(fallback)
                ),
                path: format!("kanban.{key}"),
            });
            fallback
        };
        let section_width = read("sectionWidth", &self.section_width, SECTION_WIDTH);
        let padding = read("padding", &self.padding, PADDING);
        (section_width, padding, warnings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn numeric_strings() {
        for s in ["300", " 300 ", "+1.5", ".5", "1e3", "2.", "-0"] {
            assert!(numeric(s), "{s}");
        }
        for s in ["300px", "", ".", "e3", "1e", "0x10", "Infinity"] {
            assert!(!numeric(s), "{s}");
        }
    }

    #[test]
    fn reads_leniently() {
        let c: KanbanConfig = serde_json::from_value(json!({
            "sectionWidth": "10", "padding": -1, "useMaxWidth": null
        }))
        .unwrap();
        let (w, p, warnings) = c.lengths();
        assert_eq!((w, p), (MIN_SECTION_WIDTH, PADDING));
        assert_eq!(warnings.len(), 2);
        assert!(c.use_max_width());
        let c: KanbanConfig = serde_json::from_value(json!({"sectionWidth": 0})).unwrap();
        assert_eq!(c.lengths().0, SECTION_WIDTH);
        assert!(c.lengths().2.is_empty());
    }
}
