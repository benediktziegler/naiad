// Ported from @mermaid-js/core 13.0.0-alpha.2, `src/svg/escape.ts`, itself ported from Pele
// (https://github.com/obsidianmd/pele), src/svg/builder.ts at 3a2f075, and from
// @mermaid-js/core 13.0.0, `src/svg/encode.ts` (`formatDuration`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License.
// Pele: Copyright (c) 2026 kepano. MIT License. See THIRD_PARTY_NOTICES.

//! Escaping and number formatting.

/// Characters XML 1.0 does not allow: C0 controls but tab, LF and CR; DEL; U+FFFE and U+FFFF.
/// (Rust strings cannot hold lone surrogates, the other case upstream drops.)
pub(crate) fn is_invalid_xml(c: char) -> bool {
    matches!(c, '\u{0}'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{7f}' | '\u{fffe}' | '\u{ffff}')
}

/// Escapes text for XML text and double-quoted attribute values, dropping invalid characters.
pub fn esc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    esc_into(&mut out, text);
    out
}

/// Whether `b` starts a character [`esc`] or [`esc_attr`] may change: markup, an ASCII
/// control, DEL, or the lead byte of U+FFFE and U+FFFF.
fn special(b: u8) -> bool {
    matches!(b, b'&' | b'<' | b'>' | b'"' | 0..=0x1f | 0x7f | 0xef)
}

/// [`esc`], appended to `out`. With `attr`, tab, LF and CR become character references.
fn escape_into(out: &mut String, text: &str, attr: bool) {
    // Most text has nothing to escape: copy runs between special bytes in one go.
    let bytes = text.as_bytes();
    let mut start = 0;
    for (i, &b) in bytes.iter().enumerate() {
        if !special(b) {
            continue;
        }
        let rep = match b {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'"' => "&quot;",
            b'\t' if attr => "&#9;",
            b'\n' if attr => "&#10;",
            b'\r' if attr => "&#13;",
            b'\t' | b'\n' | b'\r' => continue,
            // U+FFFE and U+FFFF are EF BF BE and EF BF BF; other EF sequences stay.
            0xef if !matches!(bytes.get(i + 1..i + 3), Some([0xbf, 0xbe | 0xbf])) => continue,
            _ => "",
        };
        out.push_str(&text[start..i]);
        out.push_str(rep);
        start = if b == 0xef { i + 3 } else { i + 1 };
    }
    out.push_str(&text[start..]);
}

/// [`esc`], appended to `out`.
pub fn esc_into(out: &mut String, text: &str) {
    escape_into(out, text, false);
}

/// [`esc`] for a double-quoted attribute value: tab, LF and CR become character references,
/// since an XML reader would turn them into spaces.
pub fn esc_attr(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    esc_attr_into(&mut out, value);
    out
}

/// [`esc_attr`], appended to `out`.
pub fn esc_attr_into(out: &mut String, value: &str) {
    escape_into(out, value, true);
}

/// Formats a finite number with at most two decimals and no trailing zeros, rounding half
/// towards positive infinity as JavaScript's `Math.round` does.
///
/// NaN and the infinities have no place in SVG; upstream throws on them, and naiad writes
/// `0` rather than panic. Diagrams check their layout for them first (see
/// [`non_finite_error`]), so they fail as upstream does.
pub fn num(value: f64) -> String {
    let mut out = String::new();
    num_into(&mut out, value);
    out
}

/// `value.toFixed(digits)` without trailing zeros (upstream's `formatFixed`).
fn format_fixed(value: f64, digits: usize) -> String {
    if value == 0.0 || !value.is_finite() {
        return "0".into();
    }
    // JavaScript's `toFixed`: exact, ties away from zero (Rust's `{:.N}` rounds ties to even).
    let raw = crate::v12::format::to_fixed(value, digits);
    if raw.contains('e') {
        return raw;
    }
    let s = if raw.contains('.') {
        raw.trim_end_matches('0').trim_end_matches('.')
    } else {
        &raw
    };
    if s == "-0" || s.is_empty() {
        "0".into()
    } else {
        s.to_owned()
    }
}

/// A `dur` attribute's seconds (upstream's `formatDuration`, D948): six decimals, or as many as
/// a very short one needs.
pub fn format_duration(value: f64) -> String {
    if value >= 1e21 {
        return crate::jsnum::to_string(value);
    }
    let short = format_fixed(value, 6);
    if short == "0" {
        format_fixed(value, 16)
    } else {
        short
    }
}

/// A `values`, `keyTimes` or `keyPoints` list (upstream's `formatKeyList`): six decimals, or 16
/// for the whole list when rounding would collapse two different neighbours or move an interior
/// value onto `0` or `1`.
pub fn format_key_list(numbers: &[f64]) -> String {
    let short: Vec<String> = numbers.iter().map(|&n| format_fixed(n, 6)).collect();
    let collapsed = numbers.iter().enumerate().any(|(i, &n)| {
        let s = &short[i];
        let boundary = (n != 0.0 && s == "0") || (n != 1.0 && s == "1");
        let pair = i > 0 && n != numbers[i - 1] && *s == short[i - 1];
        boundary || pair
    });
    if collapsed {
        numbers
            .iter()
            .map(|&n| format_fixed(n, 16))
            .collect::<Vec<_>>()
            .join(";")
    } else {
        short.join(";")
    }
}

/// [`num`], appended to `out`.
pub fn num_into(out: &mut String, value: f64) {
    if !value.is_finite() {
        out.push('0');
        return;
    }
    // `Math.round`: the nearest integer, ties towards +∞.
    let n = js_round(value * 100.0);
    if n == 0.0 {
        out.push('0');
        return;
    }
    if n.abs() < 1e11 {
        let m = n.abs() as u64;
        let (q, r) = (m / 100, m % 100);
        if n < 0.0 {
            out.push('-');
        }
        push_u64(out, q);
        if r != 0 {
            out.push('.');
            out.push((b'0' + (r / 10) as u8) as char);
            if r % 10 != 0 {
                out.push((b'0' + (r % 10) as u8) as char);
            }
        }
        return;
    }
    out.push_str(&crate::jsnum::to_string(n / 100.0));
}

/// The decimal digits of `n`, appended to `out`.
fn push_u64(out: &mut String, mut n: u64) {
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    loop {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    // Only ASCII digits were written.
    out.push_str(std::str::from_utf8(&buf[i..]).unwrap_or("0"));
}

use crate::jsnum::round as js_round;

/// The error upstream throws when it is asked to write `value`, a NaN or an infinity, into
/// SVG: `Cannot write the number Infinity into SVG`, reported as `INTERNAL`.
pub fn non_finite_error(value: f64) -> crate::Error {
    crate::Error::Internal {
        message: format!(
            "Cannot write the number {} into SVG",
            crate::jsnum::to_string(value)
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_and_key_lists_round_as_javascript_does() {
        // `toFixed` rounds the exact tie 0.0078125 up, not to even.
        assert_eq!(format_duration(0.0078125), "0.007813");
        assert_eq!(format_duration(0.0000001), "0.0000001");
        assert_eq!(format_key_list(&[0.0, 0.5, 1.0]), "0;0.5;1");
        // An interior value that rounds onto 1 switches the whole list to 16 decimals.
        let t = 2_999_999.0 / 3_000_000.0;
        assert_eq!(format_key_list(&[0.0, t, 1.0]), "0;0.9999996666666666;1");
        // So do two different neighbours that round alike.
        assert_eq!(
            format_key_list(&[0.0, 0.5, 0.5000001, 1.0]),
            "0;0.5;0.5000000999999999;1"
        );
    }

    #[test]
    fn formats_like_upstream() {
        assert_eq!(num(0.0), "0");
        assert_eq!(num(-0.004), "0");
        assert_eq!(num(-177.8989), "-177.9");
        assert_eq!(num(110.885), "110.89");
        assert_eq!(num(-0.005), "0");
        assert_eq!(num(0.005), "0.01");
        assert_eq!(num(225.0), "225");
        assert_eq!(num(-50.76), "-50.76");
        assert_eq!(num(1.05), "1.05");
        assert_eq!(num(-1.1), "-1.1");
        assert_eq!(num(1234567.896), "1234567.9");
        assert_eq!(num(1e12), "1000000000000");
        assert_eq!(num(-0.3), "-0.3");
    }

    #[test]
    fn non_finite_numbers_do_not_panic() {
        assert_eq!(num(f64::INFINITY), "0");
        assert_eq!(num(f64::NAN), "0");
        assert_eq!(
            non_finite_error(f64::NEG_INFINITY).to_string(),
            "Cannot write the number -Infinity into SVG"
        );
    }

    #[test]
    fn escapes() {
        assert_eq!(esc("a<b>&\"c\u{1}"), "a&lt;b&gt;&amp;&quot;c");
        assert_eq!(esc_attr("a\tb\n"), "a&#9;b&#10;");
        assert_eq!(
            esc("x\u{fffe}y\u{ffff}z\u{fffd}\u{7f}é\t"),
            "xyz\u{fffd}é\t"
        );
        assert_eq!(esc_attr("\r\u{0}<\"\u{ef}"), "&#13;&lt;&quot;\u{ef}");
    }
}
