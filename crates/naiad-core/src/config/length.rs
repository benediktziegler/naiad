// Ported from @mermaid-js/diagram-flowchart 13.0.0-alpha.2, `src/render/config-length.ts`, which
// @mermaid-js/diagram-class, -state and -er carry too (`src/layout/config-length.ts`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Config lengths, read as upstream's graph diagrams read them: a number, or a whole numeric
//! string as its number (`"20"`, `" 2.5 "`), from 0 up to 10000. Anything else that is set
//! (`"20px"`, `-5`, `true`) reads as the schema default, with one `<SECTION>_CONFIG_IGNORED`
//! warning per key, however often the key is read.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::{Diagnostic, Range};

/// Lengths at or above this are not taken.
const MAX: f64 = 1e4;

/// A config length as written.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum ConfigLength {
    /// Not set, or `null`: the schema default applies, without a warning.
    #[default]
    Unset,
    /// A usable length in px: a number from 0 up to 10000, or a numeric string's number.
    Px(f64),
    /// Any other value, as written: the schema default applies, with a warning.
    Refused(Value),
}

/// `^\s*[+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?\s*$` (case-insensitive): the number of a
/// whole numeric string (`"20"`, `" 2.5 "`), as upstream's `numericValue` reads it.
pub fn numeric(s: &str) -> Option<f64> {
    let t = crate::preprocess::js_trim(s).as_bytes();
    let mut i = usize::from(matches!(t.first(), Some(b'+' | b'-')));
    let digits = |i: &mut usize| {
        let at = *i;
        while t.get(*i).is_some_and(u8::is_ascii_digit) {
            *i += 1;
        }
        *i - at
    };
    let int = digits(&mut i);
    if t.get(i) == Some(&b'.') {
        i += 1;
        if digits(&mut i) == 0 && int == 0 {
            return None;
        }
    } else if int == 0 {
        return None;
    }
    if matches!(t.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(t.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        if digits(&mut i) == 0 {
            return None;
        }
    }
    if i != t.len() {
        return None;
    }
    std::str::from_utf8(t).ok()?.parse().ok()
}

impl ConfigLength {
    /// A length as written: unset for none or `null`; else taken when it is a number (or a
    /// numeric string) from 0 up to 10000, refused otherwise.
    pub fn from_value(v: Option<Value>) -> Self {
        let n = match &v {
            None | Some(Value::Null) => return Self::Unset,
            Some(Value::Number(n)) => n.as_f64(),
            Some(Value::String(s)) => numeric(s),
            Some(_) => None,
        };
        match n {
            Some(n) if (0.0..MAX).contains(&n) => Self::Px(n),
            _ => Self::Refused(v.unwrap_or(Value::Null)),
        }
    }
}

impl Serialize for ConfigLength {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Unset => s.serialize_none(),
            Self::Px(n) => s.serialize_f64(*n),
            Self::Refused(v) => v.serialize(s),
        }
    }
}

impl<'de> Deserialize<'de> for ConfigLength {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Self::from_value(Some(Value::deserialize(d)?)))
    }
}

/// Reads one section's lengths, warning once for each key that is no length.
#[derive(Debug)]
pub struct ConfigLengths {
    section: &'static str,
    code: &'static str,
    read: Vec<(&'static str, Option<f64>)>,
}

impl ConfigLengths {
    /// A reader for the section `section` (`flowchart`), warning with `code`
    /// (`FLOWCHART_CONFIG_IGNORED`).
    pub fn new(section: &'static str, code: &'static str) -> Self {
        Self {
            section,
            code,
            read: Vec::new(),
        }
    }

    /// The length of `key`: its value when taken, else `default` (the schema default, `None`
    /// when the schema has none). A refused value warns the first time its key is read.
    pub fn get(
        &mut self,
        key: &'static str,
        value: &ConfigLength,
        default: Option<f64>,
        warnings: &mut Vec<Diagnostic>,
    ) -> Option<f64> {
        if let Some((_, px)) = self.read.iter().find(|(k, _)| *k == key) {
            return *px;
        }
        let px = match value {
            ConfigLength::Px(n) => Some(*n),
            ConfigLength::Unset => default,
            ConfigLength::Refused(_) => {
                warnings.push(Diagnostic::warning(
                    self.code,
                    format!(
                        "Ignored {}.{key}: it is not a number from 0 up to 10000; using {}",
                        self.section,
                        default.map_or_else(|| "the default".into(), crate::jsnum::to_string)
                    ),
                    Range::default(),
                ));
                default
            }
        };
        self.read.push((key, px));
        px
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_like_upstream() {
        let l = |v: Value| ConfigLength::from_value(Some(v));
        assert_eq!(l(json!(20)), ConfigLength::Px(20.0));
        assert_eq!(l(json!(" 2.5 ")), ConfigLength::Px(2.5));
        assert_eq!(l(json!("1e2")), ConfigLength::Px(100.0));
        assert_eq!(l(json!(".5")), ConfigLength::Px(0.5));
        assert_eq!(l(json!("5.")), ConfigLength::Px(5.0));
        assert_eq!(l(json!("-0")), ConfigLength::Px(-0.0));
        for bad in [
            json!("20px"),
            json!(-5),
            json!(1e4),
            json!(true),
            json!("."),
            json!(""),
            json!("0x10"),
            json!("1e"),
            json!([1]),
        ] {
            assert_eq!(l(bad.clone()), ConfigLength::Refused(bad));
        }
        assert_eq!(
            ConfigLength::from_value(Some(Value::Null)),
            ConfigLength::Unset
        );
    }

    #[test]
    fn warns_once_per_key() {
        let mut r = ConfigLengths::new("er", "ER_CONFIG_IGNORED");
        let mut w = Vec::new();
        let bad = ConfigLength::Refused(json!("x"));
        assert_eq!(r.get("nodeSpacing", &bad, Some(140.0), &mut w), Some(140.0));
        assert_eq!(r.get("nodeSpacing", &bad, Some(140.0), &mut w), Some(140.0));
        assert_eq!(r.get("padding", &bad, None, &mut w), None);
        assert_eq!(
            w.iter().map(|d| d.message.as_str()).collect::<Vec<_>>(),
            [
                "Ignored er.nodeSpacing: it is not a number from 0 up to 10000; using 140",
                "Ignored er.padding: it is not a number from 0 up to 10000; using the default"
            ]
        );
    }

    #[test]
    fn round_trips() {
        for v in [json!(null), json!(12), json!("20px"), json!(-5)] {
            let l = ConfigLength::from_value(Some(v));
            let back: ConfigLength =
                serde_json::from_value(serde_json::to_value(&l).unwrap()).unwrap();
            assert_eq!(back, l);
        }
    }
}
