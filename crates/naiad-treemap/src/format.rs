// Ported from @mermaid-js/diagram-treemap 13.0.0-alpha.1, `src/format/index.ts` and
// `src/format/d3-format.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// d3-format: Copyright 2010-2026 Mike Bostock. ISC License (see THIRD_PARTY_NOTICES).

//! `treemap.valueFormat`: v12's formatter over d3-format. v12 special-cased three `$` forms
//! before calling d3: `$0,0` is `$` and `,`; a `$` specifier with a comma is `$` and `,` with
//! the first `.digits` in it; any other `$x` is `$` and `x`. A specifier d3 rejects falls back
//! to `,`.
//!
//! The formatting itself is core's port of d3-format ([`naiad_core::v12::format`]), which
//! upstream re-implemented step for step; each value is formatted on its own (no SI prefix
//! carried over from the value before). A specifier that pads wider than
//! [`naiad_core::v12::format::MAX_WIDTH`] is refused like one d3 rejects.

use naiad_core::v12::format::Format;

/// A value formatter: an optional `$` in front of a d3 format.
#[derive(Debug, Clone)]
pub struct ValueFormat {
    dollar: bool,
    format: Format,
}

fn comma() -> Format {
    Format::new(",").expect("`,` is a valid specifier")
}

impl ValueFormat {
    /// The formatter for a `treemap.valueFormat` value.
    pub fn new(value_format: &str) -> Self {
        let plain = |format| Self {
            dollar: false,
            format,
        };
        let dollar = |format| Self {
            dollar: true,
            format,
        };
        if value_format.is_empty() {
            return plain(comma());
        }
        if value_format == "$0,0" {
            return dollar(comma());
        }
        if let Some(rest) = value_format.strip_prefix('$') {
            if value_format.contains(',') {
                let precision = first_precision(value_format);
                return dollar(Format::new(&format!(",{precision}")).unwrap_or_else(|_| comma()));
            }
            return match Format::new(rest) {
                Ok(f) => dollar(f),
                Err(_) => plain(comma()),
            };
        }
        plain(Format::new(value_format).unwrap_or_else(|_| comma()))
    }

    /// The text of `value`.
    pub fn format(&self, value: f64) -> String {
        let text = self.format.format(value, &mut None);
        if self.dollar {
            format!("${text}")
        } else {
            text
        }
    }
}

/// `/\.\d+/.exec(s)?.[0] ?? ''`.
fn first_precision(s: &str) -> &str {
    let b = s.as_bytes();
    for i in 0..b.len() {
        if b[i] == b'.' {
            let mut j = i + 1;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            if j > i + 1 {
                return &s[i..j];
            }
        }
    }
    ""
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(ValueFormat::new(",").format(1234.5), "1,234.5");
        assert_eq!(ValueFormat::new("$0,0").format(1234.0), "$1,234");
        assert_eq!(ValueFormat::new("$.2f").format(3.0), "$3.00");
        assert_eq!(ValueFormat::new("$abc").format(1234.0), "1,234");
        assert_eq!(ValueFormat::new("zz").format(1234.0), "1,234");
    }
}
