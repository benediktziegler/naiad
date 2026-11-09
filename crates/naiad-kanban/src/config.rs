// Ported from mermaid 12.3.0, the `kanban` section of `src/schemas/config.schema.yaml` (its
// defaults) as `src/diagrams/kanban/kanbanRenderer.ts` and
// `src/rendering-util/rendering-elements/shapes/kanbanItem.ts` read it.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `kanban` config section.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The widest section naiad draws (Mermaid 12 has no limit).
pub const MAX_SECTION_WIDTH: f64 = 100_000.0;

/// The `kanban` config section, with Mermaid 12's defaults. Read leniently: `null` or a value
/// of the wrong type means the default (with a `KANBAN_CONFIG_IGNORED` warning for a wrong
/// type).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "RawConfig")]
pub struct KanbanConfig {
    /// Kept for the schema (true); Mermaid 12 sizes the SVG by `mindmap.useMaxWidth` instead,
    /// so naiad always scales the SVG to its container (`width="100%"` and a `max-width`).
    pub use_max_width: bool,
    /// Kept for the schema (8); Mermaid 12 pads the drawing by `mindmap.padding` (10) instead.
    pub padding: f64,
    /// A section's width (200; 0 also means 200, as in Mermaid 12). At most
    /// [`MAX_SECTION_WIDTH`].
    pub section_width: f64,
    /// The link of a ticket: `#TICKET#` is replaced by the item's ticket (none when empty).
    pub ticket_base_url: String,
    /// Keys whose values were refused, as dotted paths.
    #[serde(skip)]
    pub refused: Vec<String>,
}

impl Default for KanbanConfig {
    fn default() -> Self {
        RawConfig::default().into()
    }
}

/// [`KanbanConfig`] as written.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawConfig {
    use_max_width: Option<Value>,
    padding: Option<Value>,
    section_width: Option<Value>,
    ticket_base_url: Option<Value>,
}

struct Reader(Vec<String>);

impl Reader {
    fn number(&mut self, key: &str, v: Option<Value>, default: f64, max: f64) -> f64 {
        match v {
            None | Some(Value::Null) => default,
            Some(Value::Number(n)) => match n.as_f64() {
                Some(x) if x.is_finite() && (0.0..=max).contains(&x) => x,
                _ => self.refuse(key, default),
            },
            Some(_) => self.refuse(key, default),
        }
    }

    fn refuse<T>(&mut self, key: &str, default: T) -> T {
        self.0.push(format!("kanban.{key}"));
        default
    }
}

impl From<RawConfig> for KanbanConfig {
    fn from(r: RawConfig) -> Self {
        let mut rd = Reader(Vec::new());
        let use_max_width = match r.use_max_width {
            None | Some(Value::Null) => true,
            Some(Value::Bool(b)) => b,
            Some(_) => rd.refuse("useMaxWidth", true),
        };
        let padding = rd.number("padding", r.padding, 8.0, f64::MAX);
        // `conf.kanban.sectionWidth || 200`.
        let section_width =
            match rd.number("sectionWidth", r.section_width, 200.0, MAX_SECTION_WIDTH) {
                0.0 => 200.0,
                w => w,
            };
        let ticket_base_url = match r.ticket_base_url {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(s)) => s,
            Some(_) => rd.refuse("ticketBaseUrl", String::new()),
        };
        Self {
            use_max_width,
            padding,
            section_width,
            ticket_base_url,
            refused: rd.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_leniently() {
        let c: KanbanConfig = serde_json::from_value(serde_json::json!({
            "sectionWidth": 0,
            "padding": -1,
            "ticketBaseUrl": 3,
            "useMaxWidth": null,
        }))
        .unwrap();
        assert_eq!(c.section_width, 200.0);
        assert_eq!(c.ticket_base_url, "");
        assert!(c.use_max_width);
        assert_eq!(c.refused, ["kanban.padding", "kanban.ticketBaseUrl"]);
        let c: KanbanConfig =
            serde_json::from_value(serde_json::json!({"sectionWidth": 1e9})).unwrap();
        assert_eq!(c.section_width, 200.0);
        assert_eq!(c.refused, ["kanban.sectionWidth"]);
    }

    #[test]
    fn round_trips() {
        let c = KanbanConfig {
            section_width: 150.0,
            ticket_base_url: "https://x/#TICKET#".into(),
            ..KanbanConfig::default()
        };
        let back: KanbanConfig = serde_json::from_value(serde_json::to_value(&c).unwrap()).unwrap();
        assert_eq!(back, c);
    }
}
