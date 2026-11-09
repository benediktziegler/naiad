// Ported from d3-format 3.1.0, `src/formatSpecifier.js`, `src/locale.js`,
// `src/defaultLocale.js`, `src/formatTypes.js`, `src/formatDecimal.js`, `src/formatGroup.js`,
// `src/formatTrim.js`, `src/formatPrefixAuto.js` and `src/formatRounded.js`, with the
// JavaScript number methods they call (`toFixed`, `toExponential`, `toPrecision`,
// `toString(radix)` and `toLocaleString("en")`) as ECMAScript and V8 define them.
// d3: Copyright 2010-2026 Mike Bostock. ISC License (see THIRD_PARTY_NOTICES).

//! d3-format's `format(specifier)` in the default (`en-US`) locale: `[[fill]align][sign]
//! [symbol][0][width][,][.precision][~][type]`.
//!
//! ```
//! use naiad_core::v12::format::Format;
//!
//! let f = Format::new(",.2f").unwrap();
//! assert_eq!(f.format(1234.5, &mut None), "1,234.50");
//! ```

use crate::jsnum;

/// The widest `width` naiad pads to. d3 has no limit; past this, `Format::new` refuses the
/// specifier (a page of padding is never meant).
pub const MAX_WIDTH: usize = 100;

/// SI prefixes, from 1e-24 to 1e24.
const PREFIXES: [&str; 17] = [
    "y", "z", "a", "f", "p", "n", "\u{b5}", "m", "", "k", "M", "G", "T", "P", "E", "Z", "Y",
];

/// A specifier that does not read, or pads wider than [`MAX_WIDTH`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidFormat(pub String);

impl std::fmt::Display for InvalidFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "invalid format: {}", self.0)
    }
}

/// A compiled format: what d3's `format(specifier)` returns.
#[derive(Debug, Clone, PartialEq)]
pub struct Format {
    fill: char,
    align: char,
    sign: char,
    prefix: String,
    suffix: String,
    zero: bool,
    width: Option<usize>,
    comma: bool,
    precision: usize,
    trim: bool,
    kind: char,
}

/// d3's `formatSpecifier` regex, `/^(?:(.)?([<>=^]))?([+\-( ])?([$#])?(0)?(\d+)?(,)?(\.\d+)?(~)?([a-z%])?$/i`,
/// with its backtracking: the parts after `[[fill]align]` are each optional and distinct, so
/// the first way to read the head that lets the rest match is the regex's.
struct Spec {
    fill: Option<char>,
    align: Option<char>,
    sign: Option<char>,
    symbol: Option<char>,
    zero: bool,
    width: Option<String>,
    comma: bool,
    precision: Option<String>,
    trim: bool,
    kind: Option<char>,
}

fn is_align(c: char) -> bool {
    matches!(c, '<' | '>' | '=' | '^')
}

/// `.` without the `u` flag: one UTF-16 unit that is not a line terminator. An astral
/// character is two units, so it never matches alone.
fn dot(c: char) -> bool {
    !matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}') && (c as u32) <= 0xffff
}

fn rest(chars: &[char]) -> Option<Spec> {
    let mut i = 0;
    let take = |i: &mut usize, f: &dyn Fn(char) -> bool| -> Option<char> {
        let c = *chars.get(*i)?;
        f(c).then(|| {
            *i += 1;
            c
        })
    };
    let sign = take(&mut i, &|c| matches!(c, '+' | '-' | '(' | ' '));
    let symbol = take(&mut i, &|c| matches!(c, '$' | '#'));
    let zero = take(&mut i, &|c| c == '0').is_some();
    let start = i;
    while i < chars.len() && chars[i].is_ascii_digit() {
        i += 1;
    }
    let width = (i > start).then(|| chars[start..i].iter().collect::<String>());
    let comma = take(&mut i, &|c| c == ',').is_some();
    let mut precision = None;
    if chars.get(i) == Some(&'.') {
        let start = i + 1;
        let mut j = start;
        while j < chars.len() && chars[j].is_ascii_digit() {
            j += 1;
        }
        if j == start {
            return None;
        }
        precision = Some(chars[start..j].iter().collect::<String>());
        i = j;
    }
    let trim = take(&mut i, &|c| c == '~').is_some();
    let kind = take(&mut i, &|c| c.is_ascii_alphabetic() || c == '%');
    (i == chars.len()).then_some(Spec {
        fill: None,
        align: None,
        sign,
        symbol,
        zero,
        width,
        comma,
        precision,
        trim,
        kind,
    })
}

fn parse_spec(specifier: &str) -> Option<Spec> {
    let chars: Vec<char> = specifier.chars().collect();
    // `(.)([<>=^])`, then `([<>=^])`, then neither.
    if chars.len() >= 2
        && dot(chars[0])
        && is_align(chars[1])
        && let Some(mut s) = rest(&chars[2..])
    {
        s.fill = Some(chars[0]);
        s.align = Some(chars[1]);
        return Some(s);
    }
    if let Some(&c) = chars.first()
        && is_align(c)
        && let Some(mut s) = rest(&chars[1..])
    {
        s.align = Some(c);
        return Some(s);
    }
    rest(&chars)
}

/// `+digits` for a run of ASCII digits, saturating (a huge width is refused anyway).
fn digits_value(s: &str) -> usize {
    s.bytes().fold(0usize, |n, b| {
        n.saturating_mul(10).saturating_add(usize::from(b - b'0'))
    })
}

impl Format {
    /// d3's `format(specifier)` in the default locale.
    ///
    /// # Errors
    ///
    /// When the specifier does not read (d3 throws `invalid format: …`), or pads wider than
    /// [`MAX_WIDTH`].
    pub fn new(specifier: &str) -> Result<Format, InvalidFormat> {
        let invalid = || InvalidFormat(specifier.to_owned());
        let s = parse_spec(specifier).ok_or_else(invalid)?;
        let mut fill = s.fill.unwrap_or(' ');
        let mut align = s.align.unwrap_or('>');
        let sign = s.sign.unwrap_or('-');
        let symbol = s.symbol;
        let mut zero = s.zero;
        let width = s.width.as_deref().map(digits_value);
        if width.is_some_and(|w| w > MAX_WIDTH) {
            return Err(invalid());
        }
        let mut comma = s.comma;
        let mut precision = s.precision.as_deref().map(digits_value);
        let mut trim = s.trim;
        let mut kind = s.kind.unwrap_or('\0');
        if kind == 'n' {
            comma = true;
            kind = 'g';
        } else if !"%bcdefgoprsXx".contains(kind) {
            precision.get_or_insert(12);
            trim = true;
            kind = 'g';
        }
        if zero || (fill == '0' && align == '=') {
            zero = true;
            fill = '0';
            align = '=';
        }
        let prefix = match symbol {
            Some('$') => "$".to_owned(),
            Some('#') if "boxX".contains(kind) => format!("0{}", kind.to_ascii_lowercase()),
            _ => String::new(),
        };
        let suffix = if symbol != Some('$') && "%p".contains(kind) {
            "%"
        } else {
            ""
        };
        let precision = match precision {
            None => 6,
            Some(p) if "gprs".contains(kind) => p.clamp(1, 21),
            Some(p) => p.min(20),
        };
        Ok(Format {
            fill,
            align,
            sign,
            prefix,
            suffix: suffix.to_owned(),
            zero,
            width,
            comma,
            precision,
            trim,
            kind,
        })
    }

    /// Formats `value`. `prefix_exponent` is d3's module-level `prefixExponent`, which an `s`
    /// format sets and reads: keep one per render, starting at `None` (d3 then writes
    /// `undefined` after a non-finite value).
    pub fn format(&self, value: f64, prefix_exponent: &mut Option<i32>) -> String {
        let mut value_prefix = self.prefix.clone();
        let mut value_suffix = self.suffix.clone();
        let mut text;
        if self.kind == 'c' {
            value_suffix = jsnum::to_string(value) + &value_suffix;
            text = String::new();
        } else {
            let mut negative = value < 0.0 || (value == 0.0 && value.is_sign_negative());
            text = if value.is_nan() {
                "NaN".to_owned()
            } else {
                format_type(self.kind, value.abs(), self.precision, prefix_exponent)
            };
            if self.trim {
                text = format_trim(&text);
            }
            if negative && jsnum::parse_number(&text) == 0.0 && self.sign != '+' {
                negative = false;
            }
            let sign = if negative {
                if self.sign == '(' { "(" } else { "\u{2212}" }.to_owned()
            } else if self.sign == '-' || self.sign == '(' {
                String::new()
            } else {
                self.sign.to_string()
            };
            value_prefix = sign + &value_prefix;
            let si = if self.kind == 's' {
                match prefix_exponent {
                    Some(e) => PREFIXES[(8 + *e / 3) as usize],
                    None => "undefined",
                }
            } else {
                ""
            };
            value_suffix = format!(
                "{si}{value_suffix}{}",
                if negative && self.sign == '(' {
                    ")"
                } else {
                    ""
                }
            );
            if "defgprs%".contains(self.kind)
                && let Some(i) = text.find(|c: char| !c.is_ascii_digit())
            {
                value_suffix = format!("{}{value_suffix}", &text[i..]);
                text.truncate(i);
            }
        }
        if self.comma && !self.zero {
            text = group(&text, f64::INFINITY);
        }
        let units = |s: &str| s.encode_utf16().count();
        let length = units(&value_prefix) + units(&text) + units(&value_suffix);
        let mut padding = match self.width {
            Some(w) if length < w => self.fill.to_string().repeat(w - length),
            _ => String::new(),
        };
        if self.comma && self.zero {
            let width = if padding.is_empty() {
                f64::INFINITY
            } else {
                self.width.unwrap_or(0) as f64 - units(&value_suffix) as f64
            };
            text = group(&(padding + &text), width);
            padding = String::new();
        }
        match self.align {
            '<' => format!("{value_prefix}{text}{value_suffix}{padding}"),
            '=' => format!("{value_prefix}{padding}{text}{value_suffix}"),
            '^' => {
                let half: Vec<char> = padding.chars().collect();
                let k = half.len() / 2;
                let left: String = half[..k].iter().collect();
                let right: String = half[k..].iter().collect();
                format!("{left}{value_prefix}{text}{value_suffix}{right}")
            }
            _ => format!("{padding}{value_prefix}{text}{value_suffix}"),
        }
    }
}

/// `formatGroup([3], ",")(value, width)`. `value` is ASCII (digits, or the fill digit `0`).
fn group(value: &str, width: f64) -> String {
    let mut i = value.len() as f64;
    let mut parts: Vec<&str> = Vec::new();
    let mut g = 3.0;
    let mut length = 0.0;
    while i > 0.0 && g > 0.0 {
        if length + g + 1.0 > width {
            g = f64::max(1.0, width - length);
        }
        i -= g;
        let start = i.max(0.0) as usize;
        let end = ((i + g).max(0.0) as usize).min(value.len());
        parts.push(&value[start.min(end)..end]);
        length += g + 1.0;
        if length > width {
            break;
        }
        g = 3.0;
    }
    parts.reverse();
    parts.join(",")
}

/// `formatTrim`: drops insignificant trailing zeros of the first number in `s`.
fn format_trim(s: &str) -> String {
    let b = s.as_bytes();
    let n = b.len();
    let mut i0: isize = -1;
    let mut i1: isize = 0;
    let mut i = 1;
    while i < n {
        match b[i] {
            b'.' => {
                i0 = i as isize;
                i1 = i as isize;
            }
            b'0' => {
                if i0 == 0 {
                    i0 = i as isize;
                }
                i1 = i as isize;
            }
            c => {
                // `!+s[i]`: a non-digit, or (unreachable here) `0`.
                if !(b'1'..=b'9').contains(&c) {
                    break;
                }
                if i0 > 0 {
                    i0 = 0;
                }
            }
        }
        i += 1;
    }
    if i0 > 0 {
        format!("{}{}", &s[..i0 as usize], &s[(i1 + 1) as usize..])
    } else {
        s.to_owned()
    }
}

fn format_type(kind: char, x: f64, p: usize, prefix_exponent: &mut Option<i32>) -> String {
    match kind {
        '%' => to_fixed(x * 100.0, p),
        'b' => to_radix(jsnum::round(x), 1),
        'd' => format_decimal(x),
        'e' => to_exponential(x, Some(p)),
        'f' => to_fixed(x, p),
        'g' => to_precision(x, p),
        'o' => to_radix(jsnum::round(x), 3),
        'p' => format_rounded(x * 100.0, p),
        'r' => format_rounded(x, p),
        's' => format_prefix_auto(x, p, prefix_exponent),
        'X' => to_radix(jsnum::round(x), 4).to_ascii_uppercase(),
        'x' => to_radix(jsnum::round(x), 4),
        // `c` is handled by the caller; the others never get here.
        _ => jsnum::to_string(x),
    }
}

/// `formatDecimal`: `Math.round(x)` in decimal; from 1e21 as `toLocaleString("en")` writes it
/// (the shortest digits, padded with zeros) without the commas.
fn format_decimal(x: f64) -> String {
    let x = jsnum::round(x);
    if x.abs() >= 1e21 {
        if x.is_infinite() {
            return if x > 0.0 { "\u{221e}" } else { "-\u{221e}" }.to_owned();
        }
        let (digits, point) = shortest(x.abs());
        let mut s = String::from(if x < 0.0 { "-" } else { "" });
        s.push_str(&digits);
        s.push_str(&"0".repeat((point as usize).saturating_sub(digits.len())));
        s
    } else {
        jsnum::to_string(x)
    }
}

/// `formatDecimalParts(x, p)`: the significant digits (without the dot) and the exponent of
/// `x.toExponential(p - 1)` (`toExponential()` when `p` is 0), or `None` when it has no
/// exponent (a non-finite `x`).
fn decimal_parts(x: f64, p: usize) -> Option<(String, i32)> {
    let s = to_exponential(x, p.checked_sub(1));
    let i = s.find('e')?;
    let coefficient = &s[..i];
    let digits = if coefficient.len() > 1 {
        format!("{}{}", &coefficient[..1], &coefficient[2..])
    } else {
        coefficient.to_owned()
    };
    Some((digits, s[i + 1..].parse().unwrap_or(0)))
}

/// `formatRounded` (`r`).
fn format_rounded(x: f64, p: usize) -> String {
    let Some((c, e)) = decimal_parts(x, p) else {
        return jsnum::to_string(x);
    };
    let n = c.len() as i32;
    if e < 0 {
        format!("0.{}{c}", "0".repeat((-e - 1) as usize))
    } else if n > e + 1 {
        format!("{}.{}", &c[..(e + 1) as usize], &c[(e + 1) as usize..])
    } else {
        format!("{c}{}", "0".repeat((e - n + 1) as usize))
    }
}

/// `formatPrefixAuto` (`s`), which sets d3's `prefixExponent`.
fn format_prefix_auto(x: f64, p: usize, prefix_exponent: &mut Option<i32>) -> String {
    let Some((c, exponent)) = decimal_parts(x, p) else {
        return jsnum::to_string(x);
    };
    let pe = (exponent.div_euclid(3)).clamp(-8, 8) * 3;
    *prefix_exponent = Some(pe);
    let i = exponent - pe + 1;
    let n = c.len() as i32;
    if i == n {
        c
    } else if i > n {
        format!("{c}{}", "0".repeat((i - n) as usize))
    } else if i > 0 {
        format!("{}.{}", &c[..i as usize], &c[i as usize..])
    } else {
        let more = decimal_parts(x, (p as i32 + i - 1).max(0) as usize)
            .map(|(d, _)| d)
            .unwrap_or_default();
        format!("0.{}{more}", "0".repeat((-i) as usize))
    }
}

/// The exact decimal digits of a finite `x >= 0` (no leading or trailing zeros; empty for 0)
/// and the position of the decimal point in them (`0.5`: `"5"`, 0; `120`: `"12"`, 3).
fn exact(x: f64) -> (Vec<u8>, i32) {
    // x = m · 2^e: at most -e fraction digits.
    let bits = x.to_bits();
    let biased = ((bits >> 52) & 0x7ff) as i32;
    let e = if biased == 0 { -1074 } else { biased - 1075 };
    let fraction_digits = (-e).max(0) as usize;
    let s = format!("{x:.fraction_digits$}");
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    let mut digits: Vec<u8> = int.bytes().chain(frac.bytes()).map(|b| b - b'0').collect();
    let mut point = int.len() as i32;
    let lead = digits.iter().take_while(|d| **d == 0).count();
    digits.drain(..lead);
    point -= lead as i32;
    while digits.last() == Some(&0) {
        digits.pop();
    }
    if digits.is_empty() {
        point = 0;
    }
    (digits, point)
}

/// Keeps the first `keep` digits, rounding half up (ties go to the larger magnitude, as
/// `toFixed`, `toExponential` and `toPrecision` pick), and pads to `keep` with zeros.
fn round_digits(digits: &[u8], point: i32, keep: i32) -> (Vec<u8>, i32) {
    if keep < 0 {
        return (Vec::new(), point);
    }
    let keep = keep as usize;
    if digits.len() <= keep {
        let mut d = digits.to_vec();
        d.resize(keep, 0);
        return (d, point);
    }
    let mut d = digits[..keep].to_vec();
    let mut point = point;
    if digits[keep] >= 5 {
        let mut i = keep;
        loop {
            if i == 0 {
                d.insert(0, 1);
                d.truncate(keep.max(1));
                point += 1;
                break;
            }
            i -= 1;
            if d[i] == 9 {
                d[i] = 0;
            } else {
                d[i] += 1;
                break;
            }
        }
    }
    (d, point)
}

fn text(digits: &[u8]) -> String {
    digits.iter().map(|d| char::from(b'0' + d)).collect()
}

/// The shortest round-trip digits of a finite `x > 0` and their decimal point.
fn shortest(x: f64) -> (String, i32) {
    let sci = format!("{x:e}");
    let (mantissa, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    (digits, exp.parse::<i32>().unwrap_or(0) + 1)
}

/// `Number.prototype.toFixed(f)`.
pub fn to_fixed(x: f64, f: usize) -> String {
    if !x.is_finite() || x.abs() >= 1e21 {
        return jsnum::to_string(x);
    }
    let sign = if x < 0.0 { "-" } else { "" };
    let (digits, point) = exact(x.abs());
    let (d, point) = round_digits(&digits, point, point + f as i32);
    // x · 10^f as an integer: the kept digits, padded to the units digit.
    let mut n = text(&d);
    let len = point + f as i32;
    if d.is_empty() || len <= 0 {
        n = "0".to_owned();
    } else {
        while (n.len() as i32) < len {
            n.push('0');
        }
    }
    if n.len() <= f {
        n = "0".repeat(f + 1 - n.len()) + &n;
    }
    let (int, frac) = n.split_at(n.len() - f);
    let body = if f == 0 {
        int.to_owned()
    } else {
        format!("{int}.{frac}")
    };
    // `(-0.0001).toFixed(2)` is `-0.00`: toFixed keeps the sign of any x < 0.
    format!("{sign}{body}")
}

fn exponent_text(e: i32) -> String {
    if e >= 0 {
        format!("e+{e}")
    } else {
        format!("e{e}")
    }
}

/// `Number.prototype.toExponential(f)` (`None`: as many digits as it takes).
pub fn to_exponential(x: f64, f: Option<usize>) -> String {
    if !x.is_finite() {
        return jsnum::to_string(x);
    }
    let sign = if x < 0.0 { "-" } else { "" };
    let x = x.abs();
    let (d, e) = if x == 0.0 {
        (vec![0; f.unwrap_or(0) + 1], 0)
    } else {
        match f {
            None => {
                let (s, point) = shortest(x);
                (s.bytes().map(|b| b - b'0').collect(), point - 1)
            }
            Some(f) => {
                let (digits, point) = exact(x);
                let (d, point) = round_digits(&digits, point, f as i32 + 1);
                (d, point - 1)
            }
        }
    };
    let t = text(&d);
    let body = if t.len() > 1 {
        format!("{}.{}", &t[..1], &t[1..])
    } else {
        t
    };
    format!("{sign}{body}{}", exponent_text(e))
}

/// `Number.prototype.toPrecision(p)`, `p` from 1.
pub fn to_precision(x: f64, p: usize) -> String {
    if !x.is_finite() {
        return jsnum::to_string(x);
    }
    let sign = if x < 0.0 { "-" } else { "" };
    let x = x.abs();
    let p = p.max(1);
    let (d, e) = if x == 0.0 {
        (vec![0; p], 0)
    } else {
        let (digits, point) = exact(x);
        let (d, point) = round_digits(&digits, point, p as i32);
        (d, point - 1)
    };
    let m = text(&d);
    let p = p as i32;
    let body = if e < -6 || e >= p {
        let head = if p > 1 {
            format!("{}.{}", &m[..1], &m[1..])
        } else {
            m.clone()
        };
        format!("{head}{}", exponent_text(e))
    } else if e == p - 1 {
        m
    } else if e >= 0 {
        format!("{}.{}", &m[..(e + 1) as usize], &m[(e + 1) as usize..])
    } else {
        format!("0.{}{m}", "0".repeat((-(e + 1)) as usize))
    };
    format!("{sign}{body}")
}

/// `Number.prototype.toString(2 ** bits)` for an integer-valued `x` (binary, octal or hex),
/// exact as V8 writes it.
fn to_radix(x: f64, bits: u32) -> String {
    if !x.is_finite() {
        return jsnum::to_string(x);
    }
    let sign = if x < 0.0 { "-" } else { "" };
    let x = x.abs();
    if x == 0.0 {
        return "0".to_owned();
    }
    let raw = x.to_bits();
    let biased = ((raw >> 52) & 0x7ff) as i64;
    let (mantissa, shift) = if biased == 0 {
        (raw & ((1 << 52) - 1), -1074)
    } else {
        ((raw & ((1 << 52) - 1)) | (1 << 52), biased - 1075)
    };
    // An integer: drop the fraction bits (zero), or append `shift` zero bits.
    let mut binary: Vec<u8> = if shift < 0 {
        let m = mantissa >> (-shift).min(63);
        format!("{m:b}").into_bytes()
    } else {
        let mut b = format!("{mantissa:b}").into_bytes();
        b.resize(b.len() + shift as usize, b'0');
        b
    };
    let bits = bits as usize;
    let pad = (bits - binary.len() % bits) % bits;
    let mut padded = vec![b'0'; pad];
    padded.append(&mut binary);
    let mut out = String::from(sign);
    for chunk in padded.chunks(bits) {
        let v = chunk.iter().fold(0u32, |v, b| v * 2 + u32::from(b - b'0'));
        out.push(char::from_digit(v, 16).unwrap_or('0'));
    }
    let digits = out.trim_start_matches(sign).trim_start_matches('0');
    format!("{sign}{}", if digits.is_empty() { "0" } else { digits })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(spec: &str, v: f64) -> String {
        Format::new(spec).unwrap().format(v, &mut None)
    }

    #[test]
    fn number_methods_match_javascript() {
        assert_eq!(to_fixed(0.5, 0), "1");
        assert_eq!(to_fixed(2.5, 0), "3");
        assert_eq!(to_fixed(1.005, 2), "1.00");
        assert_eq!(to_fixed(1.45, 1), "1.4");
        assert_eq!(to_fixed(5e-7, 20), "0.00000050000000000000");
        assert_eq!(to_fixed(1e21, 2), "1e+21");
        assert_eq!(to_fixed(0.0, 2), "0.00");
        assert_eq!(to_fixed(99.99, 1), "100.0");
        assert_eq!(to_precision(0.000001234, 2), "0.0000012");
        assert_eq!(to_precision(123456.0, 2), "1.2e+5");
        assert_eq!(to_precision(0.0, 3), "0.00");
        assert_eq!(to_precision(1234.5, 12), "1234.50000000");
        assert_eq!(to_precision(1e-7, 1), "1e-7");
        assert_eq!(to_exponential(0.0, Some(2)), "0.00e+0");
        assert_eq!(to_exponential(0.0, None), "0e+0");
        assert_eq!(to_exponential(25.0, Some(0)), "3e+1");
        assert_eq!(to_exponential(35.0, Some(0)), "4e+1");
        assert_eq!(to_exponential(999.0, Some(1)), "1.0e+3");
        assert_eq!(to_exponential(0.1, None), "1e-1");
        assert_eq!(to_radix(255.0, 4), "ff");
        assert_eq!(
            to_radix(2f64.powi(70) + 2f64.powi(20), 4),
            "400000000000100000"
        );
        assert_eq!(to_radix(12.0, 1), "1100");
        assert_eq!(to_radix(8.0, 3), "10");
        assert_eq!(
            format_decimal(1.2345678901234567e25),
            "12345678901234566000000000"
        );
        assert_eq!(format_decimal(f64::INFINITY), "\u{221e}");
    }

    #[test]
    fn formats_as_d3_does() {
        assert_eq!(f(",", 1234.5), "1,234.5");
        assert_eq!(f(",", 1e21), "1e+21");
        assert_eq!(f(",.2f", 1234.5678), "1,234.57");
        assert_eq!(f(".1%", 0.25), "25.0%");
        assert_eq!(f(".3s", 1234567.0), "1.23M");
        assert_eq!(f(".3s", 0.00042), "420\u{b5}");
        assert_eq!(f(".2e", 1234567.0), "1.23e+6");
        assert_eq!(f("#x", 255.0), "0xff");
        assert_eq!(f("b", 5.0), "101");
        assert_eq!(f(".4~g", 2.25), "2.25");
        assert_eq!(f("*^9,d", 1234.0), "**1,234**");
        assert_eq!(f("012,.1f", 1234.25), "00,001,234.3");
        assert_eq!(f(".2r", 0.0567), "0.057");
        assert_eq!(f("c", 12.5), "12.5");
        assert_eq!(f("+d", 3.0), "+3");
        assert_eq!(f("(d", -3.0), "(3)");
        assert_eq!(f("d", -3.0), "\u{2212}3");
        assert_eq!(f("", 0.1 + 0.2), "0.3");
        assert_eq!(f("D", 5.0), "5");
        assert_eq!(f("s", f64::INFINITY), "Infinityundefined");
        assert_eq!(f(",d", f64::INFINITY), "\u{221e}");
    }

    #[test]
    fn rejects_what_d3_rejects() {
        for spec in ["not a format", "zz", ".f", "\u{1f600}>5", "1.2.3", ",,"] {
            assert!(Format::new(spec).is_err(), "{spec}");
        }
        assert!(Format::new("101").is_err());
        assert!(Format::new("100").is_ok());
        assert!(Format::new("\n>5").is_err());
        assert!(Format::new(">>5").is_ok());
    }
}
