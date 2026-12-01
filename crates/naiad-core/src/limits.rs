// Ported from @mermaid-js/core 13.0.0-alpha.4, `src/limits/index.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Resource limits (upstream's R-SEC-5). The integrator sets them, in the render options'
//! `limits` or with v12's root `maxTextSize` and `maxEdges`; diagram text cannot change them
//! (the config resolution drops `limits`, `maxTextSize` and `maxEdges` from front matter and
//! directives with `CONFIG_SECURE_KEY`).
//!
//! A breach is an error diagnostic with one of the [`LIMIT_CODES`] (upstream's `LIMIT`
//! `MermaidError`): the facade checks the source length before preprocessing and the output
//! length after drawing; parsers check edges, nodes and depth; layouts count their work.

use crate::jsnum;
use crate::{Diagnostic, Range};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The default [`Limits::max_layout_work`]: about a second of the slowest steps measured.
pub const MAX_STEPS: f64 = 1_500_000.0;

/// The limits of one render, resolved: each a non-negative number, `f64::INFINITY` for none.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    /// The longest diagram text, in UTF-16 code units (`SOURCE_LIMIT`). Default 50,000.
    pub max_source_length: f64,
    /// The most edges a diagram may have (`EDGE_LIMIT`). Default 5,000.
    pub max_edges: f64,
    /// The most nodes a diagram may have (`NODE_LIMIT`). Default 10,000.
    pub max_nodes: f64,
    /// The deepest nesting (`DEPTH_LIMIT`). Default 100.
    pub max_depth: f64,
    /// The longest SVG or text output, in UTF-16 code units (`OUTPUT_LIMIT`). Default
    /// 4,000,000.
    pub max_output_length: f64,
    /// The most layout steps where a layout counts them (`LAYOUT_LIMIT`). Default
    /// [`MAX_STEPS`].
    pub max_layout_work: f64,
}

/// Upstream's defaults. A source within 50,000 characters can still ask for megabytes of
/// drawing.
pub const DEFAULT_LIMITS: Limits = Limits {
    max_source_length: 50_000.0,
    max_edges: 5_000.0,
    max_nodes: 10_000.0,
    max_depth: 100.0,
    max_output_length: 4_000_000.0,
    max_layout_work: MAX_STEPS,
};

/// The diagnostic code of each limit, in [`Limits`] field order (upstream's `LIMIT_CODES`).
pub const LIMIT_CODES: [&str; 6] = [
    "SOURCE_LIMIT",
    "EDGE_LIMIT",
    "NODE_LIMIT",
    "DEPTH_LIMIT",
    "OUTPUT_LIMIT",
    "LAYOUT_LIMIT",
];

/// True for a diagnostic code that reports a breached limit.
pub fn is_limit_code(code: &str) -> bool {
    LIMIT_CODES.contains(&code)
}

impl Default for Limits {
    fn default() -> Self {
        DEFAULT_LIMITS
    }
}

/// A count limit as a parser counts: rounded down, `usize::MAX` for none (or a limit past
/// it). Upstream compares the number itself, so a fractional limit can differ by one in
/// parsers that compare with `===`.
pub fn count(limit: f64) -> usize {
    if limit >= usize::MAX as f64 {
        usize::MAX
    } else {
        // `as` rounds toward zero and maps NaN and negatives to 0.
        limit as usize
    }
}

/// The length of `s` in UTF-16 code units, JavaScript's `string.length`.
pub fn utf16_len(s: &str) -> usize {
    if s.is_ascii() {
        s.len()
    } else {
        s.chars().map(char::len_utf16).sum()
    }
}

/// What every breached-limit message ends with (upstream's `SET_BY`).
pub const SET_BY: &str = "The limit is set by the page or app that renders the diagram.";

/// A parser's node or edge cap (upstream's `checkLimit`, #721): call it after each item is
/// added, with `count` those so far; it gives the error once, at the first item over `max`
/// (a fractional cap included). `code` is `NODE_LIMIT` or `EDGE_LIMIT`, and `what` names what
/// the limit counts in that diagram type ("sections").
pub fn check_limit(
    code: &str,
    count: usize,
    max: f64,
    what: &str,
    range: Range,
) -> Option<Diagnostic> {
    limit_breach(count, max, what).map(|m| Diagnostic::error(code, m, range))
}

/// [`check_limit`]'s message alone, for parsers that keep their own diagnostic records.
pub fn limit_breach(count: usize, max: f64, what: &str) -> Option<String> {
    let n = count as f64;
    (n > max && n - 1.0 <= max).then(|| {
        format!(
            "The diagram has more than {} {what}, the limit. {SET_BY}",
            jsnum::to_string(max)
        )
    })
}

/// [`check_depth`]'s message for a row `depth` deep.
pub fn depth_breach(depth: usize, max: f64) -> String {
    format!(
        "The diagram is nested {depth} deep here, over the limit of {}. {SET_BY}",
        jsnum::to_string(max)
    )
}

/// A parser's nesting cap (upstream's `checkDepth`, #721), once the tree is built: the
/// `DEPTH_LIMIT` error at the first of `rows` (depth and range, in source order) deeper than
/// `max`. Each diagram type says what depth 0 is.
pub fn check_depth(rows: impl IntoIterator<Item = (usize, Range)>, max: f64) -> Option<Diagnostic> {
    let (depth, range) = rows.into_iter().find(|&(d, _)| d as f64 > max)?;
    Some(Diagnostic::error(
        "DEPTH_LIMIT",
        depth_breach(depth, max),
        range,
    ))
}

impl Limits {
    /// No limit at all (every value infinite): for tests and tools that render large inputs.
    pub const NONE: Limits = Limits {
        max_source_length: f64::INFINITY,
        max_edges: f64::INFINITY,
        max_nodes: f64::INFINITY,
        max_depth: f64::INFINITY,
        max_output_length: f64::INFINITY,
        max_layout_work: f64::INFINITY,
    };

    /// [`max_edges`](Self::max_edges) as a parser's count limit (see [`count`]).
    pub fn edges(&self) -> usize {
        count(self.max_edges)
    }

    /// [`max_nodes`](Self::max_nodes) as a parser's count limit (see [`count`]).
    pub fn nodes(&self) -> usize {
        count(self.max_nodes)
    }

    /// [`max_depth`](Self::max_depth) as a parser's count limit (see [`count`]).
    pub fn depth(&self) -> usize {
        count(self.max_depth)
    }

    /// The first step of every render: refuses text over `max_source_length` before it is
    /// read at all, with a `SOURCE_LIMIT` error.
    ///
    /// # Errors
    ///
    /// The `SOURCE_LIMIT` error diagnostic.
    pub fn check_source(&self, text: &str) -> Result<(), Diagnostic> {
        let length = utf16_len(text);
        if length as f64 > self.max_source_length {
            return Err(Diagnostic::error(
                "SOURCE_LIMIT",
                format!(
                    "The diagram text is {length} characters long, over the limit of {}. The limit is set by the page or app that renders the diagram (maxTextSize).",
                    jsnum::to_string(self.max_source_length)
                ),
                Range::default(),
            ));
        }
        Ok(())
    }

    /// The last step of every render: refuses an SVG (or text drawing) over
    /// `max_output_length`, with an `OUTPUT_LIMIT` error. Upstream's message says "SVG" for
    /// text output too.
    ///
    /// # Errors
    ///
    /// The `OUTPUT_LIMIT` error diagnostic.
    pub fn check_output(&self, output: &str) -> Result<(), Diagnostic> {
        let length = utf16_len(output);
        if length as f64 > self.max_output_length {
            return Err(Diagnostic::error(
                "OUTPUT_LIMIT",
                format!(
                    "The rendered SVG is {length} characters long, over the limit of {}.",
                    jsnum::to_string(self.max_output_length)
                ),
                Range::default(),
            ));
        }
        Ok(())
    }

    /// The limits for one render (upstream's `resolveLimits`): the defaults, then v12's
    /// `maxTextSize` and `maxEdges` from the integrator's config, then explicit `limits`.
    pub fn resolve(
        max_text_size: Option<Limit>,
        max_edges: Option<Limit>,
        overrides: &LimitOptions,
    ) -> Limits {
        let mut out = DEFAULT_LIMITS;
        if let Some(v) = max_text_size {
            out.max_source_length = v.get();
        }
        if let Some(v) = max_edges {
            out.max_edges = v.get();
        }
        let LimitOptions {
            max_source_length,
            max_edges,
            max_nodes,
            max_depth,
            max_output_length,
            max_layout_work,
        } = *overrides;
        for (slot, value) in [
            (&mut out.max_source_length, max_source_length),
            (&mut out.max_edges, max_edges),
            (&mut out.max_nodes, max_nodes),
            (&mut out.max_depth, max_depth),
            (&mut out.max_output_length, max_output_length),
            (&mut out.max_layout_work, max_layout_work),
        ] {
            if let Some(v) = value {
                *slot = v.get();
            }
        }
        out
    }
}

/// One limit as the integrator writes it: a non-negative number, or no limit.
///
/// Upstream takes a non-negative number, `Infinity` for none, and throws a `TypeError` for
/// anything else. JSON has no `Infinity`, so in JSON options `null` means no limit (upstream
/// rejects `null`, so no input it accepts reads differently), and a value that serializes as
/// infinity writes `null`. Deserializers that carry an infinite number (JavaScript values,
/// Python floats) may pass it as it is. Negative numbers, `NaN` and any other type do not
/// read.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limit(f64);

impl Limit {
    /// No limit (upstream's `Infinity`).
    pub const NONE: Limit = Limit(f64::INFINITY);

    /// The limit `value`, or `None` when it is negative or `NaN` (upstream's `TypeError`).
    pub fn new(value: f64) -> Option<Limit> {
        (value >= 0.0).then_some(Limit(value))
    }

    /// The limit's value, `f64::INFINITY` for none.
    pub fn get(self) -> f64 {
        self.0
    }
}

impl Serialize for Limit {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        // serde_json writes a non-finite number as `null`, which reads back as no limit.
        s.serialize_f64(self.0)
    }
}

impl<'de> Deserialize<'de> for Limit {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Visitor;
        const EXPECTED: &str = "a non-negative number (null or Infinity for none)";
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = Limit;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(EXPECTED)
            }
            fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<Limit, E> {
                Limit::new(v)
                    .ok_or_else(|| E::invalid_value(serde::de::Unexpected::Float(v), &EXPECTED))
            }
            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<Limit, E> {
                if v < 0 {
                    return Err(E::invalid_value(
                        serde::de::Unexpected::Signed(v),
                        &EXPECTED,
                    ));
                }
                Ok(Limit(v as f64))
            }
            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<Limit, E> {
                Ok(Limit(v as f64))
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<Limit, E> {
                Ok(Limit::NONE)
            }
            fn visit_none<E: serde::de::Error>(self) -> Result<Limit, E> {
                Ok(Limit::NONE)
            }
            fn visit_some<D: Deserializer<'de>>(self, d: D) -> Result<Limit, D::Error> {
                d.deserialize_any(self)
            }
        }
        d.deserialize_any(Visitor)
    }
}

/// Reads a limit field: absent is unset (`None`), `null` is [`Limit::NONE`].
///
/// # Errors
///
/// When the value is not a non-negative number or `null`.
pub fn limit_field<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Limit>, D::Error> {
    Limit::deserialize(d).map(Some)
}

/// Upstream's `limits` render option (`Partial<Limits>`): each limit set here wins over the
/// default and over v12's root `maxTextSize` and `maxEdges`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LimitOptions {
    /// `maxSourceLength` (default 50,000): the longest diagram text, in UTF-16 code units.
    #[serde(
        deserialize_with = "limit_field",
        skip_serializing_if = "Option::is_none"
    )]
    pub max_source_length: Option<Limit>,
    /// `maxEdges` (default 5,000).
    #[serde(
        deserialize_with = "limit_field",
        skip_serializing_if = "Option::is_none"
    )]
    pub max_edges: Option<Limit>,
    /// `maxNodes` (default 10,000).
    #[serde(
        deserialize_with = "limit_field",
        skip_serializing_if = "Option::is_none"
    )]
    pub max_nodes: Option<Limit>,
    /// `maxDepth` (default 100).
    #[serde(
        deserialize_with = "limit_field",
        skip_serializing_if = "Option::is_none"
    )]
    pub max_depth: Option<Limit>,
    /// `maxOutputLength` (default 4,000,000): the longest SVG or text output.
    #[serde(
        deserialize_with = "limit_field",
        skip_serializing_if = "Option::is_none"
    )]
    pub max_output_length: Option<Limit>,
    /// `maxLayoutWork` (default 1,500,000): the most steps a layout that counts them takes.
    #[serde(
        deserialize_with = "limit_field",
        skip_serializing_if = "Option::is_none"
    )]
    pub max_layout_work: Option<Limit>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_aliases_below_limits() {
        let limits = Limits::resolve(
            Limit::new(10.0),
            Limit::new(3.0),
            &LimitOptions {
                max_source_length: Limit::new(20.0),
                ..LimitOptions::default()
            },
        );
        assert_eq!(limits.max_source_length, 20.0);
        assert_eq!(limits.max_edges, 3.0);
        assert_eq!(limits.max_nodes, 10_000.0);
        assert_eq!(
            Limits::resolve(None, None, &LimitOptions::default()),
            DEFAULT_LIMITS
        );
    }

    #[test]
    fn reads_and_writes_json() {
        let o: LimitOptions =
            serde_json::from_str(r#"{"maxEdges": null, "maxNodes": 2, "maxDepth": 2.5}"#).unwrap();
        assert_eq!(o.max_edges, Some(Limit::NONE));
        assert_eq!(o.max_nodes, Limit::new(2.0));
        assert_eq!(o.max_depth, Limit::new(2.5));
        assert_eq!(o.max_source_length, None);
        let json = serde_json::to_string(&o).unwrap();
        assert_eq!(json, r#"{"maxEdges":null,"maxNodes":2.0,"maxDepth":2.5}"#);
        assert_eq!(serde_json::from_str::<LimitOptions>(&json).unwrap(), o);
        for bad in [
            r#"{"maxEdges": -1}"#,
            r#"{"maxEdges": "5"}"#,
            r#"{"maxEdges": true}"#,
        ] {
            assert!(serde_json::from_str::<LimitOptions>(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn checks_lengths_in_utf16_units() {
        let limits = Limits {
            max_source_length: 2.0,
            max_output_length: 1.0,
            ..DEFAULT_LIMITS
        };
        assert!(limits.check_source("é😀").is_err());
        assert!(limits.check_source("éé").is_ok());
        let d = limits.check_source("abc").unwrap_err();
        assert_eq!(d.code, "SOURCE_LIMIT");
        assert_eq!(
            d.message,
            "The diagram text is 3 characters long, over the limit of 2. The limit is set by the page or app that renders the diagram (maxTextSize)."
        );
        assert_eq!(limits.check_output("ab").unwrap_err().code, "OUTPUT_LIMIT");
        assert!(Limits::NONE.check_output("ab").is_ok());
        assert_eq!(count(f64::INFINITY), usize::MAX);
        assert_eq!(count(2.5), 2);
        assert_eq!(count(f64::NAN), 0);
    }
}
