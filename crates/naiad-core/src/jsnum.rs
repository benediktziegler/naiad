//! Number formatting that matches JavaScript, for text upstream builds with `String(n)` or
//! template literals (a pie legend's `[42.96]`, for example).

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

#[cfg(test)]
mod tests {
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
    fn to_fixed_rounds_ties_up() {
        assert_eq!(to_fixed0(12.5), "13");
        assert_eq!(to_fixed0(0.49999999999999994), "0");
        assert_eq!(to_fixed0(99.5), "100");
        assert_eq!(to_fixed0(2.4), "2");
    }
}
