//! Number formatting that matches JavaScript, for text upstream builds with `String(n)` or
//! template literals (a pie legend's `[42.96]`, for example).

use std::cmp::Ordering;

/// `Number.prototype.toString()` for a finite or non-finite `f64`, as ECMAScript specifies it
/// (`Number::toString`, radix 10): shortest round-trip digits, exponent form only below 1e-6
/// or from 1e21.
pub fn to_string(v: f64) -> String {
    if v.is_nan() {
        return "NaN".into();
    }
    if v == 0.0 {
        return "0".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    let sign = if v < 0.0 { "-" } else { "" };
    // Rust's `{:e}` gives the shortest round-trip digits: `d.ddddde±x`.
    let sci = format!("{:e}", v.abs());
    let (mantissa, exp) = sci.split_once('e').expect("`{:e}` always has an exponent");
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let k = digits.len() as i32;
    // n: the position of the decimal point relative to the digits, as in the spec.
    let n = exp.parse::<i32>().expect("exponent is an integer") + 1;
    let body = if k <= n && n <= 21 {
        format!("{digits}{}", "0".repeat((n - k) as usize))
    } else if 0 < n && n <= 21 {
        format!("{}.{}", &digits[..n as usize], &digits[n as usize..])
    } else if -6 < n && n <= 0 {
        format!("0.{}{digits}", "0".repeat((-n) as usize))
    } else {
        let e = n - 1;
        let e = if e >= 0 {
            format!("+{e}")
        } else {
            e.to_string()
        };
        if k == 1 {
            format!("{digits}e{e}")
        } else {
            format!("{}.{}e{e}", &digits[..1], &digits[1..])
        }
    };
    format!("{sign}{body}")
}

/// `Number.prototype.toFixed(0)` for a non-negative finite `f64` below 1e21: the nearest
/// integer, ties to the larger one.
pub fn to_fixed0(v: f64) -> String {
    debug_assert!(v.is_finite() && v.abs() < 1e21);
    // `f64::round` is exact and takes ties away from zero: the larger one for v >= 0.
    to_string(v.round())
}

/// JavaScript's `Math.min` of two numbers: NaN wins, and `-0` is less than `0`.
pub fn min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == b {
        if a.is_sign_negative() { a } else { b }
    } else {
        a.min(b)
    }
}

/// JavaScript's `Math.max` of two numbers: NaN wins, and `0` is greater than `-0`.
pub fn max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == b {
        if a.is_sign_positive() { a } else { b }
    } else {
        a.max(b)
    }
}

/// JavaScript's `Math.round`: the nearest integer, ties towards +∞, and -0 for inputs in
/// [-0.5, 0).
pub fn round(x: f64) -> f64 {
    let f = x.floor();
    let r = if x - f >= 0.5 { f + 1.0 } else { f };
    if r == 0.0 && x.is_sign_negative() {
        -0.0
    } else {
        r
    }
}

/// V8's `Math.hypot` for two arguments: scaled by the larger magnitude, then summed with
/// Kahan compensation, so results agree to the last bit.
pub fn hypot(a: f64, b: f64) -> f64 {
    let (a, b) = (a.abs(), b.abs());
    if a.is_infinite() || b.is_infinite() {
        return f64::INFINITY;
    }
    if a.is_nan() || b.is_nan() {
        return f64::NAN;
    }
    let max = a.max(b);
    if max == 0.0 {
        return 0.0;
    }
    let mut sum = 0.0;
    let mut compensation = 0.0;
    for v in [a, b] {
        let n = v / max;
        let summand = n * n - compensation;
        let preliminary = sum + summand;
        compensation = (preliminary - sum) - summand;
        sum = preliminary;
    }
    sum.sqrt() * max
}

/// What a JavaScript sort comparator's numeric result means: below zero puts `a` first, above
/// zero puts `b` first, and zero or NaN keeps them as they are (so `x - y || z` reads as
/// `cmp(x - y).then(...)`).
pub fn cmp(d: f64) -> Ordering {
    if d < 0.0 {
        Ordering::Less
    } else if d > 0.0 {
        Ordering::Greater
    } else {
        Ordering::Equal
    }
}

/// A stable sort, as `Array.prototype.sort` is, that never panics on a comparator that is not
/// a total order. For comparators that are one, the result is the same as upstream's.
pub fn sort_by<T: Copy>(v: &mut [T], mut compare: impl FnMut(&T, &T) -> Ordering) {
    let n = v.len();
    if n < 2 {
        return;
    }
    if n <= 16 {
        for i in 1..n {
            let item = v[i];
            let mut j = i;
            while j > 0 && compare(&item, &v[j - 1]) == Ordering::Less {
                v[j] = v[j - 1];
                j -= 1;
            }
            v[j] = item;
        }
        return;
    }
    let mut buf = v.to_vec();
    let mut width = 1;
    let (mut from, mut to): (&mut [T], &mut [T]) = (v, &mut buf);
    let mut flipped = false;
    while width < n {
        let mut s = 0;
        while s < n {
            let mid = (s + width).min(n);
            let end = (s + 2 * width).min(n);
            let (mut i, mut j, mut k) = (s, mid, s);
            while i < mid && j < end {
                if compare(&from[j], &from[i]) == Ordering::Less {
                    to[k] = from[j];
                    j += 1;
                } else {
                    to[k] = from[i];
                    i += 1;
                }
                k += 1;
            }
            to[k..k + mid - i].copy_from_slice(&from[i..mid]);
            k += mid - i;
            to[k..k + end - j].copy_from_slice(&from[j..end]);
            s += 2 * width;
        }
        std::mem::swap(&mut from, &mut to);
        flipped = !flipped;
        width *= 2;
    }
    if flipped {
        to.copy_from_slice(from);
    }
}

/// JavaScript `Number(string)`: white space around is ignored, the empty string is 0,
/// `0x`/`0o`/`0b` prefixes read integers, and anything else not a decimal literal is NaN.
pub fn parse_number(s: &str) -> f64 {
    let t = s.trim_matches(crate::preprocess::is_space);
    if t.is_empty() {
        return 0.0;
    }
    let radix = |prefix: [&str; 2], radix: u32| -> Option<f64> {
        let rest = t
            .strip_prefix(prefix[0])
            .or_else(|| t.strip_prefix(prefix[1]))?;
        if rest.is_empty() || !rest.chars().all(|c| c.is_digit(radix)) {
            return Some(f64::NAN);
        }
        Some(rest.chars().fold(0.0, |acc, c| {
            acc * f64::from(radix) + f64::from(c.to_digit(radix).unwrap_or(0))
        }))
    };
    if let Some(v) = radix(["0x", "0X"], 16)
        .or_else(|| radix(["0o", "0O"], 8))
        .or_else(|| radix(["0b", "0B"], 2))
    {
        return v;
    }
    let body = t.strip_prefix(['+', '-']).unwrap_or(t);
    if body == "Infinity" {
        return if t.starts_with('-') {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    // Rust accepts `inf`, `nan` and `infinity`, which JavaScript does not.
    if !body.starts_with(|c: char| c.is_ascii_digit() || c == '.')
        || !body
            .bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'e' | b'E' | b'+' | b'-'))
    {
        return f64::NAN;
    }
    t.parse::<f64>().unwrap_or(f64::NAN)
}

/// JavaScript `parseFloat`: the longest decimal prefix after leading white space, else NaN.
pub fn parse_float(s: &str) -> f64 {
    let t = s.trim_start_matches(crate::preprocess::is_space);
    let b = t.as_bytes();
    let mut i = 0;
    if matches!(b.first(), Some(b'+' | b'-')) {
        i = 1;
    }
    if t[i..].starts_with("Infinity") {
        return if b[0] == b'-' {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    let digits_start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let mut any = i > digits_start;
    if i < b.len() && b[i] == b'.' {
        let f = i + 1;
        let mut j = f;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > f || any {
            any = any || j > f;
            i = j;
        }
    }
    if !any {
        return f64::NAN;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let mut j = i + 1;
        if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
            j += 1;
        }
        let e = j;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > e {
            i = j;
        }
    }
    t[..i].parse::<f64>().unwrap_or(f64::NAN)
}

/// `JSON.stringify(s.slice(0, units))`: the first `units` UTF-16 code units of `s`, quoted, as
/// upstream shows a dropped value in a warning.
pub fn json_string_prefix(s: &str, units: usize) -> String {
    let head: Vec<u16> = s.encode_utf16().take(units).collect();
    json_string(&String::from_utf16_lossy(&head))
}

/// JavaScript `JSON.stringify` of a string.
pub fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// JavaScript's `JSON.stringify(v)` of a JSON value: numbers as JavaScript writes them (`2`,
/// not `2.0`), objects in their key order.
pub fn json_stringify(v: &serde_json::Value) -> String {
    use serde_json::Value;
    match v {
        Value::Number(n) => to_string(n.as_f64().unwrap_or(f64::NAN)),
        Value::Array(items) => {
            let items: Vec<String> = items.iter().map(json_stringify).collect();
            format!("[{}]", items.join(","))
        }
        Value::Object(map) => {
            let entries: Vec<String> = js_entries(map)
                .into_iter()
                .map(|(k, v)| {
                    let key = serde_json::to_string(k).unwrap_or_default();
                    format!("{key}:{}", json_stringify(v))
                })
                .collect();
            format!("{{{}}}", entries.join(","))
        }
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

/// An object's entries in JavaScript's `Object.entries` order: keys that are array indexes
/// (`"0"`, `"12"`, not `"01"`) first, ascending, then the others in insertion order.
pub fn js_entries(
    map: &serde_json::Map<String, serde_json::Value>,
) -> Vec<(&String, &serde_json::Value)> {
    let mut indexes: Vec<(u32, &String, &serde_json::Value)> = Vec::new();
    let mut rest = Vec::new();
    for (k, v) in map {
        let index = k
            .parse::<u32>()
            .ok()
            .filter(|n| *n != u32::MAX && n.to_string() == *k);
        match index {
            Some(n) => indexes.push((n, k, v)),
            None => rest.push((k, v)),
        }
    }
    indexes.sort_by_key(|(n, _, _)| *n);
    indexes
        .into_iter()
        .map(|(_, k, v)| (k, v))
        .chain(rest)
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn stringifies_as_javascript() {
        let v: serde_json::Value =
            serde_json::from_str(r#"{"z":1.0,"10":[2.5,null,"a"],"2":true,"01":{}}"#).unwrap();
        assert_eq!(
            super::json_stringify(&v),
            r#"{"2":true,"10":[2.5,null,"a"],"z":1,"01":{}}"#
        );
    }

    use super::*;

    #[test]
    fn matches_javascript() {
        let cases = [
            (0.0, "0"),
            (-0.0, "0"),
            (1.0, "1"),
            (42.96, "42.96"),
            (-5.5, "-5.5"),
            (0.1 + 0.2, "0.30000000000000004"),
            (1e21, "1e+21"),
            (123456789012345680000.0, "123456789012345680000"),
            (0.000001, "0.000001"),
            (0.0000001, "1e-7"),
            (1.5e-10, "1.5e-10"),
            (f64::MAX, "1.7976931348623157e+308"),
        ];
        for (v, s) in cases {
            assert_eq!(to_string(v), s, "{v:?}");
        }
    }

    #[test]
    fn parses_like_javascript() {
        assert_eq!(parse_number(" 12 "), 12.0);
        assert_eq!(parse_number(""), 0.0);
        assert_eq!(parse_number("0x1f"), 31.0);
        assert!(parse_number("12px").is_nan());
        assert!(parse_number("inf").is_nan());
        assert_eq!(parse_number("-Infinity"), f64::NEG_INFINITY);
        assert_eq!(parse_float("12.5px"), 12.5);
        assert_eq!(parse_float(".5"), 0.5);
        assert!(parse_float("px").is_nan());
        assert_eq!(parse_float("1e3x"), 1000.0);
    }

    #[test]
    fn to_fixed_rounds_ties_up() {
        assert_eq!(to_fixed0(12.5), "13");
        assert_eq!(to_fixed0(0.49999999999999994), "0");
        assert_eq!(to_fixed0(99.5), "100");
        assert_eq!(to_fixed0(2.4), "2");
    }
}
