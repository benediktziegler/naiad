// Ported from @mermaid-js/plugin-icons 13.0.0-alpha.3, `src/attrs.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Icon body attributes: each value is parsed and checked, and comes out as one of the
//! writer's typed attributes or not at all. Paint, opacity, stroke and font values go through
//! core's style allow-list; geometry, path data, points and transforms are parsed here.

use crate::jsnum;
use crate::preprocess::{is_space, js_trim};
use crate::svg::{Attrs, Value, check_color, check_style, style_property};

/// What reading an element's attributes found.
#[derive(Debug, Default)]
pub struct Report {
    /// Something that draws was dropped or changed.
    pub simplified: bool,
    /// `display: none`.
    pub hidden: bool,
}

const NUMBER_ATTRS: &[&str] = &[
    "x",
    "y",
    "x1",
    "y1",
    "x2",
    "y2",
    "cx",
    "cy",
    "r",
    "rx",
    "ry",
    "dx",
    "dy",
    "stroke-miterlimit",
];

const KEYWORDS: &[(&str, &[&str])] = &[
    ("fill-rule", &["nonzero", "evenodd"]),
    ("clip-rule", &["nonzero", "evenodd"]),
    ("text-anchor", &["start", "middle", "end"]),
    (
        "dominant-baseline",
        &["auto", "middle", "central", "hanging", "alphabetic"],
    ),
];

/// Attributes that point at another element: dropped, and the icon reported simplified.
const REFERENCES: &[&str] = &[
    "clip-path",
    "mask",
    "filter",
    "marker-start",
    "marker-mid",
    "marker-end",
];

/// Attributes that draw besides the style properties (and the static names of every
/// attribute a body may keep).
const DRAWING: &[&str] = &["width", "height", "d", "points", "transform", "color"];

fn static_name(name: &str) -> Option<&'static str> {
    NUMBER_ATTRS
        .iter()
        .chain(KEYWORDS.iter().map(|(k, _)| k))
        .chain(DRAWING)
        .find(|n| **n == name)
        .copied()
        .or_else(|| style_property(name))
}

fn is_drawing(name: &str) -> bool {
    NUMBER_ATTRS.contains(&name)
        || KEYWORDS.iter().any(|(k, _)| *k == name)
        || DRAWING.contains(&name)
}

fn digits(b: &[u8], mut i: usize) -> usize {
    while b.get(i).is_some_and(u8::is_ascii_digit) {
        i += 1;
    }
    i
}

/// `[+-]?(?:\d+\.?\d*|\.\d+)` (a mantissa) at `i`: its end, or `None`.
fn mantissa(b: &[u8], i: usize) -> Option<usize> {
    let mut j = i;
    if matches!(b.get(j), Some(b'+' | b'-')) {
        j += 1;
    }
    let d = digits(b, j);
    if d > j {
        let mut e = d;
        if b.get(e) == Some(&b'.') {
            e = digits(b, e + 1);
        }
        return Some(e);
    }
    if b.get(j) == Some(&b'.') {
        let e = digits(b, j + 1);
        if e > j + 1 {
            return Some(e);
        }
    }
    None
}

/// `(?:[eE][+-]?\d+)?` at `i`: its end.
fn exponent(b: &[u8], i: usize) -> usize {
    if matches!(b.get(i), Some(b'e' | b'E')) {
        let mut j = i + 1;
        if matches!(b.get(j), Some(b'+' | b'-')) {
            j += 1;
        }
        let d = digits(b, j);
        if d > j {
            return d;
        }
    }
    i
}

/// `/^[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?(?:px)?$/i`, then `parseFloat`.
fn to_number(value: &str) -> Option<f64> {
    let v = js_trim(value);
    let b = v.as_bytes();
    let mut i = mantissa(b, 0)?;
    i = exponent(b, i);
    if b.len() == i + 2 && b[i..].eq_ignore_ascii_case(b"px") {
        i += 2;
    }
    if i != b.len() {
        return None;
    }
    let n = jsnum::parse_float(v);
    n.is_finite().then_some(n)
}

/// `/^(?:\d+(?:\.\d*)?|\.\d+)%$/`.
fn is_percent(v: &str) -> bool {
    let b = v.as_bytes();
    if matches!(b.first(), Some(b'+' | b'-')) {
        return false;
    }
    mantissa(b, 0).is_some_and(|e| e + 1 == b.len() && b[e] == b'%')
}

/// `/^[MLHVCSQTAZmlhvcsqtaz\d\s,.eE+-]*$/`.
fn is_path(v: &str) -> bool {
    v.chars()
        .all(|c| "MLHVCSQTAZmlhvcsqtaz0123456789,.eE+-".contains(c) || is_space(c))
}

/// `/^url\s*\(/i` on the trimmed value.
fn is_url(value: &str) -> bool {
    let v = js_trim(value);
    v.len() >= 3
        && v.as_bytes()[..3].eq_ignore_ascii_case(b"url")
        && v[3..].trim_start_matches(is_space).starts_with('(')
}

fn skip_space(v: &str, i: usize) -> usize {
    v.len() - v[i..].trim_start_matches(is_space).len()
}

/// An SVG number list: numbers apart by spaces or one comma, or by nothing where the grammar
/// allows it (`1-1`, `.5.5`).
fn numbers(value: &str) -> Option<Vec<f64>> {
    let b = value.as_bytes();
    let mut out = Vec::new();
    let mut i = skip_space(value, 0);
    while i < value.len() {
        if !out.is_empty() && b[i] == b',' {
            i = skip_space(value, i + 1);
        }
        let end = exponent(b, mantissa(b, i)?);
        let n = jsnum::parse_number(&value[i..end]);
        if !n.is_finite() {
            return None;
        }
        out.push(n);
        i = skip_space(value, end);
    }
    (!value.trim_end_matches(is_space).ends_with(',')).then_some(out)
}

const TRANSFORMS: &[(&str, &[usize])] = &[
    ("matrix", &[6]),
    ("translate", &[1, 2]),
    ("scale", &[1, 2]),
    ("rotate", &[1, 3]),
    ("skewX", &[1]),
    ("skewY", &[1]),
];

/// A transform list rebuilt from checked functions and numbers.
fn transform(value: &str) -> Option<String> {
    let mut out = Vec::new();
    let mut rest = js_trim(value);
    while !rest.is_empty() {
        // `^\s*(name)\s*\(([^()]*)\)\s*,?`
        let r = rest.trim_start_matches(is_space);
        let &(name, counts) = TRANSFORMS.iter().find(|(n, _)| r.starts_with(n))?;
        let r = r[name.len()..].trim_start_matches(is_space);
        let r = r.strip_prefix('(')?;
        let close = r.find([')', '('])?;
        if r.as_bytes()[close] != b')' {
            return None;
        }
        let args = numbers(&r[..close])?;
        if !counts.contains(&args.len()) {
            return None;
        }
        let parts: Vec<String> = args.iter().map(|&a| jsnum::to_string(a)).collect();
        out.push(format!("{name}({})", parts.join(" ")));
        let mut r = r[close + 1..].trim_start_matches(is_space);
        if let Some(t) = r.strip_prefix(',') {
            r = t;
        }
        rest = js_trim(r);
    }
    (!out.is_empty()).then(|| out.join(" "))
}

/// A value through core's style allow-list, as the attribute `name` takes it.
fn styled(name: &str, value: &str) -> Option<String> {
    let checked = check_style(&[format!("{name}:{value}")], &mut Vec::new());
    checked
        .shape
        .str(name)
        .or_else(|| checked.text.str(name))
        .map(str::to_owned)
}

/// The checked value of one attribute, or `None` to drop it.
fn attr_value(name: &str, value: &str, report: &mut Report) -> Option<Value> {
    if NUMBER_ATTRS.contains(&name) {
        return to_number(value).map(Value::Num);
    }
    if let Some((_, words)) = KEYWORDS.iter().find(|(k, _)| *k == name) {
        let v = js_trim(value);
        return words.contains(&v).then(|| Value::Str(v.to_owned()));
    }
    match name {
        "width" | "height" => {
            let v = js_trim(value);
            if is_percent(v) {
                Some(Value::Str(v.to_owned()))
            } else {
                to_number(v).map(Value::Num)
            }
        }
        "d" => is_path(value).then(|| Value::Str(js_trim(value).to_owned())),
        "points" => {
            let list = numbers(value)?;
            if list.len() < 2 {
                return None;
            }
            let even = list.len() & !1;
            Some(Value::Points(list[..even].to_vec()))
        }
        "transform" => transform(value).map(Value::Str),
        "fill" | "stroke" => {
            if is_url(value) {
                report.simplified = true;
                return Some(Value::Str("currentColor".into()));
            }
            styled(name, value).map(Value::Str)
        }
        "color" => {
            if is_url(value) {
                None
            } else {
                check_color(value).map(Value::Str)
            }
        }
        _ => style_property(name)
            .and_then(|_| styled(name, value))
            .map(Value::Str),
    }
}

/// Sets one attribute from a body, or notes why it was not kept.
fn read_attr(out: &mut Attrs, name: &str, value: &str, report: &mut Report) {
    if name == "display" {
        if js_trim(value) == "none" {
            report.hidden = true;
        }
        return;
    }
    if REFERENCES.contains(&name) {
        if js_trim(value) != "none" {
            report.simplified = true;
        }
        return;
    }
    let Some(v) = attr_value(name, value, report) else {
        if is_drawing(name) || style_property(name).is_some() {
            report.simplified = true;
        }
        return;
    };
    let name = static_name(name).expect("a kept attribute has a known name");
    out.set(name, v);
}

/// One element's attributes: its presentation attributes, then its `style`, which wins.
pub fn read_attrs(raw: &[(String, String)], report: &mut Report) -> Attrs {
    let mut out = Attrs::new();
    for (name, value) in raw {
        if name != "style" {
            read_attr(&mut out, name, value, report);
        }
    }
    if let Some((_, style)) = raw.iter().find(|(n, _)| n == "style") {
        for decl in style.split(';') {
            let Some(at) = decl.find(':') else {
                continue;
            };
            let name = js_trim(&decl[..at]).to_lowercase();
            let value = remove_important(&decl[at + 1..]);
            read_attr(&mut out, &name, &value, report);
        }
    }
    out
}

/// `replace(/!important/gi, '')`.
fn remove_important(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest
        .as_bytes()
        .windows(10)
        .position(|w| w.eq_ignore_ascii_case(b"!important"))
    {
        out.push_str(&rest[..at]);
        rest = &rest[at + 10..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_numbers_and_lists() {
        assert_eq!(to_number(" 1.5px "), Some(1.5));
        assert_eq!(to_number("1e3"), Some(1000.0));
        assert_eq!(to_number("1e999"), None);
        assert_eq!(to_number("."), None);
        assert_eq!(to_number("1.px"), Some(1.0));
        assert_eq!(numbers("1-1.5.5,2"), Some(vec![1.0, -1.5, 0.5, 2.0]));
        assert_eq!(numbers("1,"), None);
        assert_eq!(numbers("1,,2"), None);
        assert_eq!(
            transform(" translate(1,2) scale(.5)").as_deref(),
            Some("translate(1 2) scale(0.5)")
        );
        assert_eq!(transform("rotate(1 2)"), None);
        assert!(is_percent("50%"));
        assert!(!is_percent("-5%"));
        assert!(is_url(" URL (x)"));
    }
}
