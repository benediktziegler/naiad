// Ported from mermaid 12.3.0, the `packet` section of `src/schemas/config.schema.yaml` (its
// defaults) as `src/diagrams/packet/db.ts` and `renderer.ts` read it.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `packet` config section.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The most bits a row may have (Mermaid 12 has no limit).
pub const MAX_BITS_PER_ROW: f64 = 4096.0;

/// The largest row height or bit width naiad draws (Mermaid 12 has no limit).
pub const MAX_SIZE: f64 = 10_000.0;

/// The order bits are numbered in along a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BitOrder {
    /// The first bit on the left.
    #[default]
    Ascending,
    /// The first bit on the right.
    Descending,
}

/// The `packet` config section, with Mermaid 12's defaults. Read leniently: `null` or a value
/// of the wrong type means the default (with a `PACKET_CONFIG_IGNORED` warning for a wrong
/// type), lengths must be finite, at least 0 and at most [`MAX_SIZE`], and a row has 1 to
/// [`MAX_BITS_PER_ROW`] bits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "RawConfig")]
pub struct PacketConfig {
    /// Scale the SVG to its container (`width="100%"` and a `max-width`).
    pub use_max_width: bool,
    /// A row's height (32).
    pub row_height: f64,
    /// A bit's width (32).
    pub bit_width: f64,
    /// The bits in a row (32).
    pub bits_per_row: f64,
    /// Write the first and last bit number over each block (and leave 10 more pixels between
    /// rows for them).
    pub show_bits: bool,
    /// `ascending` (the default) or `descending`.
    pub bit_order: BitOrder,
    /// The gap between blocks in a row (5).
    pub padding_x: f64,
    /// The gap between rows (5).
    pub padding_y: f64,
    /// Keys whose values were refused, as dotted paths.
    #[serde(skip)]
    pub refused: Vec<String>,
}

impl Default for PacketConfig {
    fn default() -> Self {
        RawConfig::default().into()
    }
}

/// [`PacketConfig`] as written.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct RawConfig {
    use_max_width: Option<Value>,
    row_height: Option<Value>,
    bit_width: Option<Value>,
    bits_per_row: Option<Value>,
    show_bits: Option<Value>,
    bit_order: Option<Value>,
    padding_x: Option<Value>,
    padding_y: Option<Value>,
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
        self.0.push(format!("packet.{key}"));
        default
    }
}

impl From<RawConfig> for PacketConfig {
    fn from(r: RawConfig) -> Self {
        let mut rd = Reader(Vec::new());
        let len = (0.0, MAX_SIZE);
        let bit_order = match r.bit_order {
            None | Some(Value::Null) => BitOrder::Ascending,
            // v12 compares with `descending`; any other text is ascending.
            Some(Value::String(s)) if s == "descending" => BitOrder::Descending,
            Some(Value::String(_)) => BitOrder::Ascending,
            Some(_) => rd.refuse("bitOrder", BitOrder::Ascending),
        };
        Self {
            use_max_width: rd.flag("useMaxWidth", r.use_max_width, true),
            row_height: rd.number("rowHeight", r.row_height, 32.0, len),
            bit_width: rd.number("bitWidth", r.bit_width, 32.0, len),
            bits_per_row: rd.number("bitsPerRow", r.bits_per_row, 32.0, (1.0, MAX_BITS_PER_ROW)),
            show_bits: rd.flag("showBits", r.show_bits, true),
            bit_order,
            padding_x: rd.number("paddingX", r.padding_x, 5.0, len),
            padding_y: rd.number("paddingY", r.padding_y, 5.0, len),
            refused: rd.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_leniently() {
        let c: PacketConfig = serde_json::from_value(serde_json::json!({
            "bitsPerRow": 0,
            "rowHeight": null,
            "bitOrder": "sideways",
            "showBits": "no",
        }))
        .unwrap();
        assert_eq!(c.bits_per_row, 32.0);
        assert_eq!(c.row_height, 32.0);
        assert_eq!(c.bit_order, BitOrder::Ascending);
        assert!(c.show_bits);
        assert_eq!(c.refused, ["packet.bitsPerRow", "packet.showBits"]);
    }

    #[test]
    fn round_trips() {
        let c = PacketConfig {
            bit_order: BitOrder::Descending,
            bits_per_row: 16.0,
            ..PacketConfig::default()
        };
        let back: PacketConfig = serde_json::from_value(serde_json::to_value(&c).unwrap()).unwrap();
        assert_eq!(back, c);
    }
}
