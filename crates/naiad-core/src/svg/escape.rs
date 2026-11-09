// Ported from @mermaid-js/core 13.0.0-alpha.1, `src/svg/escape.ts`, itself ported from Pele
// (https://github.com/obsidianmd/pele), src/svg/builder.ts at 3a2f075.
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
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c if is_invalid_xml(c) => {}
            c => out.push(c),
        }
    }
    out
}

/// [`esc`] for a double-quoted attribute value: tab, LF and CR become character references,
/// since an XML reader would turn them into spaces.
pub fn esc_attr(value: &str) -> String {
    let e = esc(value);
    if !e.contains(['\t', '\n', '\r']) {
        return e;
    }
    e.replace('\t', "&#9;")
        .replace('\n', "&#10;")
        .replace('\r', "&#13;")
}

/// Formats a finite number with at most two decimals and no trailing zeros, rounding half
/// towards positive infinity as JavaScript's `Math.round` does.
///
/// NaN and the infinities have no place in SVG; upstream throws on them, and naiad writes
/// `0` rather than panic. Diagrams check their layout for them first (see
/// [`non_finite_error`]), so they fail as upstream does.
pub fn num(value: f64) -> String {
    if !value.is_finite() {
        return "0".into();
    }
    // `Math.round`: the nearest integer, ties towards +∞.
    let n = js_round(value * 100.0);
    if n == 0.0 {
        return "0".into();
    }
    if n.abs() < 1e11 {
        let m = n.abs() as u64;
        let (q, r) = (m / 100, m % 100);
        let sign = if n < 0.0 { "-" } else { "" };
        let frac = match r {
            0 => String::new(),
            r if r % 10 == 0 => format!(".{}", r / 10),
            r => format!(".{r:02}"),
        };
        return format!("{sign}{q}{frac}");
    }
    crate::jsnum::to_string(n / 100.0)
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
    }
}
