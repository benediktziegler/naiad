// Ported from @mermaid-js/core 13.0.0-alpha.1, `src/ascii/options.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The `ascii` config section and its resolution.

use serde::{Deserialize, Serialize};

use super::glyphs::{ASCII, Charset, Glyphs, UNICODE};

/// Mermaid's `ascii` config section, kept as written and read leniently: a value of the wrong
/// type or out of range is ignored, as upstream ignores it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AsciiConfig {
    /// `unicode` (box drawing, the default) or `ascii` (plain ASCII).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub charset: Option<serde_json::Value>,
    /// `compact` (the default) or `roomy` (more space around boxes and between them).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub padding: Option<serde_json::Value>,
    /// The width in columns the drawing should fit: graph layouts tighten and may turn LR into
    /// TB, and a drawing still wider gets an `ASCII_TOO_WIDE` warning (it is never cropped).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_width: Option<serde_json::Value>,
}

/// The resolved `ascii` options.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AsciiOptions {
    /// The glyph set.
    pub charset: Charset,
    /// Whether the layout is `roomy` rather than `compact`.
    pub roomy: bool,
    /// The width budget in columns, at least 1.
    pub max_width: Option<u32>,
}

impl Default for AsciiOptions {
    fn default() -> Self {
        Self {
            charset: Charset::Unicode,
            roomy: false,
            max_width: None,
        }
    }
}

impl AsciiOptions {
    /// The glyphs of the charset.
    pub fn glyphs(&self) -> &'static Glyphs {
        match self.charset {
            Charset::Unicode => &UNICODE,
            Charset::Ascii => &ASCII,
        }
    }
}

/// The resolved `ascii` options of `config`. Keys set in `explicit` (the API's per-call text
/// options, the CLI's flags) win over the config's, key by key.
pub fn ascii_options(config: &AsciiConfig, explicit: &AsciiConfig) -> AsciiOptions {
    let pick = |e: &Option<serde_json::Value>, c: &Option<serde_json::Value>| {
        // `explicit[key] ?? own[key]`: null and unset fall through.
        match e {
            Some(v) if !v.is_null() => Some(v.clone()),
            _ => c.clone(),
        }
    };
    let charset = pick(&explicit.charset, &config.charset);
    let padding = pick(&explicit.padding, &config.padding);
    let width = pick(&explicit.max_width, &config.max_width);
    AsciiOptions {
        charset: if charset.as_ref().and_then(|v| v.as_str()) == Some("ascii") {
            Charset::Ascii
        } else {
            Charset::Unicode
        },
        roomy: padding.as_ref().and_then(|v| v.as_str()) == Some("roomy"),
        max_width: width
            .as_ref()
            .and_then(serde_json::Value::as_f64)
            .filter(|w| *w >= 1.0)
            .map(|w| w.floor().min(f64::from(u32::MAX)) as u32),
    }
}
