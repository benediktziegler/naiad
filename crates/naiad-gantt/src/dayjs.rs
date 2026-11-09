// Ported from dayjs 1.11 (`esm/index.js`, `esm/utils.js`, `esm/locale/en.js` and the plugins
// `customParseFormat`, `advancedFormat`, `isoWeek` and `localizedFormat/utils`), as Mermaid 12's
// gantt DB calls it, with the local time zone fixed to UTC.
// dayjs: Copyright (c) 2018-present iamkun. MIT License (see THIRD_PARTY_NOTICES).

//! The dayjs operations the gantt DB uses: strict parsing against a format, formatting,
//! adding durations and the day boundaries.

use crate::time::{
    self, MS_DAY, MS_HOUR, MS_MINUTE, MS_SECOND, REFERENCE_NOW, Time, days_in_month, fields,
    js_round,
};

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// A format dayjs cannot apply without a plugin Mermaid does not load (`w`, `gggg`, `z`, …):
/// JavaScript throws a `TypeError` there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unsupported(pub &'static str);

/// `String(n)` for the integers dayjs formats.
fn int(n: f64) -> String {
    format!("{}", n as i64)
}

/// `Utils.s`: `String(n).padStart(len, '0')`.
fn pad(s: &str, len: usize) -> String {
    let n = s.chars().count();
    if n >= len {
        s.to_owned()
    } else {
        format!("{}{s}", "0".repeat(len - n))
    }
}

/// `locale.ordinal(n)`: `[1st]`, `[22nd]`, …
fn ordinal(n: f64) -> String {
    let s = ["th", "st", "nd", "rd"];
    let v = (n as i64).rem_euclid(100);
    let i = (v - 20).rem_euclid(10);
    let suffix = if (v - 20) % 10 >= 0 && (1..=3).contains(&i) {
        s[i as usize]
    } else if (1..=3).contains(&v) {
        s[v as usize]
    } else {
        s[0]
    };
    format!("[{}{suffix}]", n as i64)
}

/// `isoWeek()`: the ISO 8601 week number.
fn iso_week(t: Time) -> f64 {
    let f = fields(t).expect("valid");
    // The Thursday of this ISO week decides the year.
    let iso_wd = if f.weekday == 0.0 { 7.0 } else { f.weekday };
    let day = (t / MS_DAY).floor();
    let thursday = day - iso_wd + 4.0;
    let ty = fields(thursday * MS_DAY).expect("valid").year;
    let jan1 = time::make_day(ty, 0.0, 1.0);
    ((thursday - jan1) / 7.0).floor() + 1.0
}

/// `isoWeekYear()`.
fn iso_week_year(t: Time) -> f64 {
    let f = fields(t).expect("valid");
    let iso_wd = if f.weekday == 0.0 { 7.0 } else { f.weekday };
    let day = (t / MS_DAY).floor();
    fields((day - iso_wd + 4.0) * MS_DAY).expect("valid").year
}

/// The `advancedFormat` plugin's pass over the format.
fn advanced(t: Time, fmt: &str) -> Result<String, Unsupported> {
    let f = fields(t).expect("valid");
    let mut out = String::new();
    let mut rest = fmt;
    while !rest.is_empty() {
        if let Some(inner) = bracketed(rest) {
            out.push_str(&rest[..inner + 2]);
            rest = &rest[inner + 2..];
            continue;
        }
        let tokens = [
            "Q", "wo", "ww", "w", "WW", "W", "zzz", "z", "gggg", "GGGG", "Do", "X", "x", "kk", "k",
            "S",
        ];
        let Some(tok) = tokens.iter().find(|t| rest.starts_with(**t)) else {
            let c = rest.chars().next().expect("non-empty");
            out.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        };
        let piece = match *tok {
            "Q" => int(((f.month + 1.0) / 3.0).ceil()),
            "Do" => ordinal(f.date),
            "W" => pad(&int(iso_week(t)), 1),
            "WW" => pad(&int(iso_week(t)), 2),
            "GGGG" => int(iso_week_year(t)),
            "k" | "kk" => pad(&int(if f.hours == 0.0 { 24.0 } else { f.hours }), tok.len()),
            "X" => int((t / 1000.0).floor()),
            "x" => int(t),
            "S" => "S".into(),
            other => return Err(Unsupported(other)),
        };
        out.push_str(&piece);
        rest = &rest[tok.len()..];
    }
    Ok(out)
}

/// The length of a `[...]` escape's content at the start of `s` (`\[([^\]]+)]`).
fn bracketed(s: &str) -> Option<usize> {
    let body = s.strip_prefix('[')?;
    let end = body.find(']')?;
    (end > 0).then_some(end)
}

/// `dayjs(t).format(fmt)` with the `advancedFormat` and `isoWeek` plugins.
///
/// # Errors
///
/// For a token whose plugin Mermaid does not load.
pub fn format(t: Time, fmt: &str) -> Result<String, Unsupported> {
    if t.is_nan() {
        return Ok("Invalid Date".into());
    }
    let pass = advanced(t, fmt)?;
    let f = fields(t).expect("valid");
    let mut out = String::new();
    let mut rest = pass.as_str();
    while !rest.is_empty() {
        if let Some(inner) = bracketed(rest) {
            out.push_str(&rest[1..=inner]);
            rest = &rest[inner + 2..];
            continue;
        }
        let tokens = [
            "YYYY", "YY", "MMMM", "MMM", "MM", "M", "DD", "D", "dddd", "ddd", "dd", "d", "HH", "H",
            "hh", "h", "a", "A", "mm", "m", "ss", "s", "ZZ", "Z", "SSS",
        ];
        let Some(tok) = tokens.iter().find(|t| rest.starts_with(**t)) else {
            let c = rest.chars().next().expect("non-empty");
            out.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        };
        let h12 = if f.hours % 12.0 == 0.0 {
            12.0
        } else {
            f.hours % 12.0
        };
        let piece = match *tok {
            "YY" => {
                let y = int(f.year);
                let n = y.chars().count();
                y.chars().skip(n.saturating_sub(2)).collect()
            }
            "YYYY" => pad(&int(f.year), 4),
            "M" => int(f.month + 1.0),
            "MM" => pad(&int(f.month + 1.0), 2),
            "MMM" => MONTHS[f.month as usize][..3].to_owned(),
            "MMMM" => MONTHS[f.month as usize].to_owned(),
            "D" => int(f.date),
            "DD" => pad(&int(f.date), 2),
            "d" => int(f.weekday),
            "dd" => WEEKDAYS[f.weekday as usize][..2].to_owned(),
            "ddd" => WEEKDAYS[f.weekday as usize][..3].to_owned(),
            "dddd" => WEEKDAYS[f.weekday as usize].to_owned(),
            "H" => int(f.hours),
            "HH" => pad(&int(f.hours), 2),
            "h" => pad(&int(h12), 1),
            "hh" => pad(&int(h12), 2),
            "a" => (if f.hours < 12.0 { "am" } else { "pm" }).into(),
            "A" => (if f.hours < 12.0 { "AM" } else { "PM" }).into(),
            "m" => int(f.minutes),
            "mm" => pad(&int(f.minutes), 2),
            "s" => int(f.seconds),
            "ss" => pad(&int(f.seconds), 2),
            "SSS" => pad(&int(f.ms), 3),
            "Z" => "+00:00".into(),
            _ => "+0000".into(),
        };
        out.push_str(&piece);
        rest = &rest[tok.len()..];
    }
    Ok(out)
}

/// What `customParseFormat`'s parser reads into.
#[derive(Default)]
struct Parts {
    year: Option<f64>,
    month: Option<f64>,
    day: Option<f64>,
    hours: Option<f64>,
    minutes: Option<f64>,
    seconds: Option<f64>,
    ms: Option<f64>,
    zone: Option<f64>,
    week: bool,
    afternoon: Option<bool>,
}

/// The format tokens `customParseFormat` splits a format into (its `formattingTokens`); text
/// that is none of them is dropped.
fn parse_tokens(fmt: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < fmt.len() {
        let rest = &fmt[i..];
        // `\[[^[]*\]`
        if let Some(body) = rest.strip_prefix('[')
            && let Some(end) = body[..body.find('[').unwrap_or(body.len())].rfind(']')
        {
            out.push(&rest[..end + 2]);
            i += end + 2;
            continue;
        }
        // `[-_:/.,()\s]+`
        let sep = rest
            .char_indices()
            .find(|&(_, c)| !("-_:/.,()".contains(c) || naiad_core::preprocess::is_space(c)))
            .map_or(rest.len(), |(k, _)| k);
        if sep > 0 {
            out.push(&rest[..sep]);
            i += sep;
            continue;
        }
        let tokens = [
            "A", "a", "Q", "YYYY", "YY", "Y", "ww", "w", "MMMM", "MMM", "MM", "M", "Do", "DD", "D",
            "hh", "h", "HH", "H", "mm", "m", "ss", "s", "SSS", "SS", "S", "z", "ZZ", "Z",
        ];
        if let Some(t) = tokens.iter().find(|t| rest.starts_with(**t)) {
            out.push(&rest[..t.len()]);
            i += t.len();
            continue;
        }
        i += rest.chars().next().map_or(1, char::len_utf8);
    }
    out
}

/// A token's value pattern: the first match in `s`, as `regex.exec(part)` finds it.
fn find_value<'s>(token: &str, s: &'s str) -> Option<&'s str> {
    let digits = |min: usize, max: usize| -> Option<&'s str> {
        let b = s.as_bytes();
        let mut i = 0;
        while i < b.len() {
            if b[i].is_ascii_digit() {
                let mut j = i;
                while j < b.len() && b[j].is_ascii_digit() && j - i < max {
                    j += 1;
                }
                if j - i >= min {
                    return Some(&s[i..j]);
                }
                i = j.max(i + 1);
            } else {
                i += 1;
            }
        }
        None
    };
    match token {
        "Q" | "S" => digits(1, 1),
        "SS" | "DD" | "MM" | "ww" | "YY" => digits(2, 2),
        "SSS" => digits(3, 3),
        "YYYY" => digits(4, 4),
        "s" | "ss" | "m" | "mm" | "H" | "h" | "HH" | "hh" | "D" | "w" | "M" => digits(1, 2),
        "Y" => {
            // `[+-]?\d+`
            let b = s.as_bytes();
            (0..b.len()).find_map(|i| {
                let start = i;
                let mut j = i;
                if b[j] == b'+' || b[j] == b'-' {
                    j += 1;
                }
                let d = j;
                while j < b.len() && b[j].is_ascii_digit() {
                    j += 1;
                }
                (j > d).then(|| &s[start..j])
            })
        }
        "Z" | "ZZ" => {
            // `[+-]\d\d:?(\d\d)?|Z`
            let b = s.as_bytes();
            (0..b.len()).find_map(|i| {
                if b[i] == b'Z' {
                    return Some(&s[i..=i]);
                }
                if (b[i] == b'+' || b[i] == b'-')
                    && b.get(i + 1).is_some_and(u8::is_ascii_digit)
                    && b.get(i + 2).is_some_and(u8::is_ascii_digit)
                {
                    let mut j = i + 3;
                    let colon = b.get(j) == Some(&b':');
                    let k = if colon { j + 1 } else { j };
                    if b.get(k).is_some_and(u8::is_ascii_digit)
                        && b.get(k + 1).is_some_and(u8::is_ascii_digit)
                    {
                        j = k + 2;
                    } else if colon {
                        j += 1;
                    }
                    return Some(&s[i..j]);
                }
                None
            })
        }
        // `\d*[^-_:/,()\s\d]+`
        _ => {
            let stop = |c: char| "-_:/,()".contains(c) || naiad_core::preprocess::is_space(c);
            let chars: Vec<(usize, char)> = s.char_indices().collect();
            for (n, &(i, _)) in chars.iter().enumerate() {
                let mut k = n;
                while k < chars.len() && chars[k].1.is_ascii_digit() {
                    k += 1;
                }
                let word = k;
                while k < chars.len() && !stop(chars[k].1) && !chars[k].1.is_ascii_digit() {
                    k += 1;
                }
                if k > word {
                    let end = chars.get(k).map_or(s.len(), |&(e, _)| e);
                    return Some(&s[i..end]);
                }
            }
            None
        }
    }
}

/// `+input` for the digit strings the patterns match.
fn number(s: &str) -> f64 {
    naiad_core::jsnum::parse_number(s)
}

/// `customParseFormat`'s `makeParser(format)(input)`; `None` where JavaScript throws.
fn read_parts(input: &str, fmt: &str) -> Option<Parts> {
    // `localizedFormat`'s `u()` with no locale formats throws on any `L` or `l` token.
    let mut rest = fmt;
    while !rest.is_empty() {
        if let Some(inner) = bracketed(rest) {
            rest = &rest[inner + 2..];
            continue;
        }
        if rest.starts_with(['L', 'l']) {
            return None;
        }
        rest = &rest[rest.chars().next().map_or(1, char::len_utf8)..];
    }
    let mut parts = Parts::default();
    let mut input = input.to_owned();
    let mut start = 0usize;
    for token in parse_tokens(fmt) {
        let known = !matches!(token, "z") && !token.starts_with('[') && {
            let c = token.chars().next().expect("non-empty");
            !("-_:/.,()".contains(c) || naiad_core::preprocess::is_space(c))
        };
        if !known {
            let lit = token.strip_prefix('[').unwrap_or(token);
            let lit = lit.strip_suffix(']').unwrap_or(lit);
            start += lit.encode_utf16().count();
            continue;
        }
        let units: Vec<u16> = input.encode_utf16().collect();
        let part = String::from_utf16_lossy(&units[start.min(units.len())..]);
        let value = find_value(token, &part)?.to_owned();
        match token {
            "A" => parts.afternoon = Some(value == "PM"),
            "a" => parts.afternoon = Some(value == "pm"),
            "Q" => parts.month = Some((number(&value) - 1.0) * 3.0 + 1.0),
            "S" => parts.ms = Some(number(&value) * 100.0),
            "SS" => parts.ms = Some(number(&value) * 10.0),
            "SSS" => parts.ms = Some(number(&value)),
            "s" | "ss" => parts.seconds = Some(number(&value)),
            "m" | "mm" => parts.minutes = Some(number(&value)),
            "H" | "h" | "HH" | "hh" => parts.hours = Some(number(&value)),
            "D" | "DD" => parts.day = Some(number(&value)),
            "Do" => {
                let digits: String = value
                    .chars()
                    .skip_while(|c| !c.is_ascii_digit())
                    .take_while(char::is_ascii_digit)
                    .collect();
                if digits.is_empty() {
                    return None;
                }
                let mut day = number(&digits);
                for i in 1..=31 {
                    let o = ordinal(f64::from(i));
                    if o[1..o.len() - 1] == value {
                        day = f64::from(i);
                    }
                }
                parts.day = Some(day);
            }
            "w" | "ww" => parts.week = number(&value) != 0.0,
            "M" | "MM" => parts.month = Some(number(&value)),
            "MMM" => {
                let i = MONTHS.iter().position(|m| m[..3] == value)?;
                parts.month = Some((i + 1) as f64);
            }
            "MMMM" => {
                let i = MONTHS.iter().position(|m| *m == value)?;
                parts.month = Some((i + 1) as f64);
            }
            "Y" | "YYYY" => parts.year = Some(number(&value)),
            "YY" => {
                let n = number(&value);
                parts.year = Some(n + if n > 68.0 { 1900.0 } else { 2000.0 });
            }
            _ => {
                // `Z`, `ZZ`: offsetFromString.
                let offset = if value == "Z" {
                    0.0
                } else {
                    let sign = &value[..1];
                    let bare = value[1..].replace(':', "");
                    let digits: Vec<f64> = bare
                        .as_bytes()
                        .chunks(2)
                        .filter(|c| c.len() == 2)
                        .map(|c| number(std::str::from_utf8(c).unwrap_or("0")))
                        .collect();
                    let minutes = digits.first().copied().unwrap_or(0.0) * 60.0
                        + digits.get(1).copied().unwrap_or(0.0);
                    if minutes == 0.0 {
                        0.0
                    } else if sign == "+" {
                        -minutes
                    } else {
                        minutes
                    }
                };
                parts.zone = Some(offset);
            }
        }
        input = input.replacen(&value, "", 1);
    }
    // correctHours
    if let Some(pm) = parts.afternoon {
        let h = parts.hours.unwrap_or(f64::NAN);
        if pm {
            if h < 12.0 {
                parts.hours = Some(h + 12.0);
            }
        } else if h == 12.0 {
            parts.hours = Some(0.0);
        }
    }
    Some(parts)
}

/// JavaScript truthiness of a number.
fn truthy(v: Option<f64>) -> Option<f64> {
    v.filter(|n| *n != 0.0 && !n.is_nan())
}

/// `parseFormattedInput(input, format)`: the date before the strict check.
fn parse_formatted(input: &str, fmt: &str) -> Time {
    if fmt == "x" || fmt == "X" {
        let n =
            naiad_core::jsnum::parse_number(input.trim_matches(naiad_core::preprocess::is_space));
        return time::time_clip(if fmt == "X" { 1000.0 * n } else { n });
    }
    let Some(p) = read_parts(input, fmt) else {
        return f64::NAN;
    };
    if p.week {
        return f64::NAN;
    }
    let now = fields(REFERENCE_NOW).expect("valid");
    let (year, month) = (truthy(p.year), truthy(p.month));
    let d = truthy(p.day).unwrap_or(if year.is_none() && month.is_none() {
        now.date
    } else {
        1.0
    });
    let y = year.unwrap_or(now.year);
    let mut m = 0.0;
    if !(year.is_some() && month.is_none()) {
        m = match p.month {
            Some(v) if v > 0.0 => v - 1.0,
            _ => now.month,
        };
    }
    let h = truthy(p.hours).unwrap_or(0.0);
    let mi = truthy(p.minutes).unwrap_or(0.0);
    let s = truthy(p.seconds).unwrap_or(0.0);
    let ms = truthy(p.ms).unwrap_or(0.0);
    match p.zone {
        Some(z) => time::utc(y, m, d, h, mi, s, ms + z * 60.0 * 1000.0),
        None => time::utc(y, m, d, h, mi, s, ms),
    }
}

/// `dayjs(input, format, true)`: the date, `NaN` when the input does not match the format.
///
/// # Errors
///
/// Where JavaScript throws (the strict check formats with a token Mermaid has no plugin for).
pub fn parse_strict(input: &str, fmt: &str) -> Result<Time, Unsupported> {
    let t = parse_formatted(input, fmt);
    if t.is_nan() {
        return Ok(f64::NAN);
    }
    Ok(if format(t, fmt)? == input {
        t
    } else {
        f64::NAN
    })
}

/// A unit `dayjs().add()` takes, as the gantt duration syntax writes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    /// `y`
    Year,
    /// `M`
    Month,
    /// `w`
    Week,
    /// `d`
    Day,
    /// `h`
    Hour,
    /// `m`
    Minute,
    /// `s`
    Second,
    /// `ms`
    Millisecond,
}

/// `dayjs(t).add(n, unit)`.
pub fn add(t: Time, n: f64, unit: Unit) -> Time {
    if t.is_nan() {
        return f64::NAN;
    }
    match unit {
        Unit::Month | Unit::Year => {
            let f = fields(t).expect("valid");
            // `$set(M|Y)`: on the 1st, then back to the day, clamped to the month's length.
            let first = time::set_date(t, 1.0);
            let moved = if unit == Unit::Month {
                time::set_month(first, f.month + n, None)
            } else {
                time::set_full_year(first, f.year + n)
            };
            let Some(g) = fields(moved) else {
                return f64::NAN;
            };
            time::set_date(moved, f.date.min(days_in_month(g.year, g.month)))
        }
        Unit::Day | Unit::Week => {
            let per = if unit == Unit::Day { 1.0 } else { 7.0 };
            let f = fields(t).expect("valid");
            time::set_date(t, f.date + js_round(per * n))
        }
        Unit::Hour => time::time_clip(t + n * MS_HOUR),
        Unit::Minute => time::time_clip(t + n * MS_MINUTE),
        Unit::Second => time::time_clip(t + n * MS_SECOND),
        Unit::Millisecond => time::time_clip(t + n),
    }
}

/// `dayjs(t).startOf('day')`.
pub fn start_of_day(t: Time) -> Time {
    if t.is_nan() {
        t
    } else {
        (t / MS_DAY).floor() * MS_DAY
    }
}

/// `dayjs(t).endOf('day')`.
pub fn end_of_day(t: Time) -> Time {
    if t.is_nan() {
        t
    } else {
        start_of_day(t) + MS_DAY - 1.0
    }
}

/// `dayjs(t).isoWeekday()`: 1 (Monday) – 7.
pub fn iso_weekday(t: Time) -> f64 {
    let w = fields(t).map_or(f64::NAN, |f| f.weekday);
    if w == 0.0 { 7.0 } else { w }
}

/// `monthDiff(a, b)` from `utils.js` (moment's).
fn month_diff(a: Time, b: Time) -> f64 {
    let (fa, fb) = (fields(a).expect("valid"), fields(b).expect("valid"));
    if fa.date < fb.date {
        return -month_diff(b, a);
    }
    let whole = (fb.year - fa.year) * 12.0 + (fb.month - fa.month);
    let anchor = add(a, whole, Unit::Month);
    let c = b - anchor < 0.0;
    let anchor2 = add(a, whole + if c { -1.0 } else { 1.0 }, Unit::Month);
    let r = -(whole
        + (b - anchor)
            / if c {
                anchor - anchor2
            } else {
                anchor2 - anchor
            });
    if r.is_nan() { 0.0 } else { r + 0.0 }
}

/// `dayjs(a).diff(dayjs(b), 'year')`.
pub fn diff_years(a: Time, b: Time) -> f64 {
    if a.is_nan() || b.is_nan() {
        return f64::NAN;
    }
    let r = month_diff(a, b) / 12.0;
    if r < 0.0 { r.ceil() + 0.0 } else { r.floor() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ymd(y: f64, m: f64, d: f64) -> Time {
        time::utc(y, m - 1.0, d, 0.0, 0.0, 0.0, 0.0)
    }

    #[test]
    fn strict_parsing() {
        assert_eq!(
            parse_strict("2024-01-05", "YYYY-MM-DD"),
            Ok(ymd(2024.0, 1.0, 5.0))
        );
        assert!(parse_strict("2024-1-05", "YYYY-MM-DD").unwrap().is_nan());
        assert!(parse_strict("2d", "YYYY-MM-DD").unwrap().is_nan());
        assert_eq!(
            parse_strict("05-02-2024", "DD-MM-YYYY"),
            Ok(ymd(2024.0, 2.0, 5.0))
        );
        assert_eq!(
            parse_strict("Jan 5 2024", "MMM D YYYY"),
            Ok(ymd(2024.0, 1.0, 5.0))
        );
        assert_eq!(
            parse_strict("22nd March 2024", "Do MMMM YYYY"),
            Ok(ymd(2024.0, 3.0, 22.0))
        );
        assert_eq!(
            parse_strict("2024-01-01 1:30 PM", "YYYY-MM-DD h:mm A"),
            Ok(time::utc(2024.0, 0.0, 1.0, 13.0, 30.0, 0.0, 0.0))
        );
        // Missing fields come from the reference date.
        assert_eq!(
            parse_strict("07:00", "HH:mm"),
            Ok(REFERENCE_NOW + 7.0 * MS_HOUR)
        );
        assert_eq!(parse_strict("1700000000", "X"), Ok(1_700_000_000_000.0));
        assert!(parse_strict("x", "LL").unwrap().is_nan());
        assert!(parse_strict("2024-01", "YYYY-ww").unwrap().is_nan());
        assert_eq!(parse_strict("2024-00", "YYYY-ww"), Err(Unsupported("ww")));
    }

    #[test]
    fn formatting() {
        let t = time::utc(2024.0, 0.0, 5.0, 13.0, 4.0, 9.0, 7.0);
        assert_eq!(
            format(t, "YYYY-MM-DD HH:mm:ss.SSS").unwrap(),
            "2024-01-05 13:04:09.007"
        );
        assert_eq!(
            format(t, "dddd ddd dd d [at] h A a").unwrap(),
            "Friday Fri Fr 5 at 1 PM pm"
        );
        assert_eq!(
            format(t, "Do Q W GGGG X kk Z ZZ").unwrap(),
            "5th 1 1 2024 1704459849 13 +00:00 +0000"
        );
        assert_eq!(format(t, "w"), Err(Unsupported("w")));
    }

    #[test]
    fn adding() {
        let jan31 = ymd(2024.0, 1.0, 31.0);
        assert_eq!(add(jan31, 1.0, Unit::Month), ymd(2024.0, 2.0, 29.0));
        assert_eq!(
            add(ymd(2024.0, 2.0, 29.0), 1.0, Unit::Year),
            ymd(2025.0, 2.0, 28.0)
        );
        assert_eq!(add(jan31, 0.5, Unit::Day), ymd(2024.0, 2.0, 1.0));
        assert_eq!(add(jan31, 1.5, Unit::Hour), jan31 + 1.5 * MS_HOUR);
        assert_eq!(
            diff_years(ymd(2030.0, 1.0, 2.0), ymd(2024.0, 1.0, 1.0)),
            6.0
        );
    }
}
