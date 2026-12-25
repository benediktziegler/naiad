// Ported from @mermaid-js/diagram-gantt 13.0.0-alpha.2, `src/dates/dates.ts`, which is
// ported from Pele (https://github.com/obsidianmd/pele), `src/diagrams/gantt/dates.ts`,
// Copyright (c) 2026 kepano, MIT License; it follows Day.js, Copyright (c) 2018-present
// iamkun, MIT License.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The parts of dayjs 1.11 that Mermaid's gantt code relies on, with the plugins it loads
//! (custom parse format, advanced format, ISO week) and the English locale: strict parsing
//! against a format, formatting, and calendar arithmetic, all in local time, which naiad fixes
//! to UTC. Quirks are kept, because a date is accepted only when formatting the parsed result
//! gives back the input. Strings are UTF-16, as JavaScript's.

use naiad_core::jsnum;
use naiad_core::parser_kit::string;

use crate::time::{self, Time};

/// The month names.
pub const MONTHS: [&str; 12] = [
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

/// The weekday names, Sunday first.
pub const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

const WEEK: f64 = 7.0 * time::MS_DAY;

/// `!Number.isNaN(date.getTime())`.
pub fn is_valid(t: Time) -> bool {
    !t.is_nan()
}

/// `String(n)` for an integral `n`.
fn int(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        // `String(n)` of a safe integer; `-0` is `0`.
        return (n as i64).to_string();
    }
    jsnum::to_string(n)
}

fn pad(value: f64, length: usize) -> String {
    let s = int(value);
    let n = s.encode_utf16().count();
    if n >= length {
        s
    } else {
        "0".repeat(length - n) + &s
    }
}

fn ordinal(n: f64) -> String {
    const S: [&str; 4] = ["th", "st", "nd", "rd"];
    let v = n % 100.0;
    let at = |i: f64| ((0.0..4.0).contains(&i) && i.fract() == 0.0).then(|| S[i as usize]);
    let suffix = at((v - 20.0) % 10.0).or_else(|| at(v)).unwrap_or(S[0]);
    format!("{}{suffix}", int(n))
}

fn f(t: Time) -> time::Fields {
    time::fields(t).unwrap_or(time::Fields {
        year: f64::NAN,
        month: f64::NAN,
        date: f64::NAN,
        weekday: f64::NAN,
        hours: f64::NAN,
        minutes: f64::NAN,
        seconds: f64::NAN,
        ms: f64::NAN,
    })
}

/// `new Date(y, m, d)`.
fn local(y: f64, m: f64, d: f64) -> Time {
    time::utc(y, m, d, 0.0, 0.0, 0.0, 0.0)
}

/// `date.getDay() || 7`.
pub fn iso_weekday(t: Time) -> f64 {
    if t.is_nan() {
        return 7.0;
    }
    let d = ((t / time::MS_DAY).floor() + 4.0).rem_euclid(7.0);
    if d == 0.0 { 7.0 } else { d }
}

/// A copy of `t` moved by `days` calendar days (`setDate(getDate() + days)`).
pub fn add_days(t: Time, days: f64) -> Time {
    // In UTC a whole number of days is that many days' milliseconds: `MakeDay` counts the
    // days and `TimeClip` bounds the result, as `setDate` does.
    if t.is_finite() && days.fract() == 0.0 && days.abs() <= 1e9 {
        return time::time_clip(t + days * time::MS_DAY);
    }
    time::set_date(t, f(t).date + days)
}

fn days_in_month(t: Time) -> f64 {
    let x = f(t);
    let last = local(x.year, x.month + 1.0, 0.0);
    f(last).date
}

/// Sets the month or the year, keeping the day of the month unless the new month is shorter.
fn set_calendar(t: Time, apply: impl Fn(Time) -> Time) -> Time {
    let next = time::set_date(t, 1.0);
    let next = apply(next);
    time::set_date(next, f(t).date.min(days_in_month(next)))
}

/// A dayjs unit of [`add`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    /// `M`.
    Month,
    /// `y`.
    Year,
    /// `d`.
    Day,
    /// `w`.
    Week,
    /// `h`.
    Hour,
    /// `m`.
    Minute,
    /// `s`.
    Second,
    /// `ms`.
    Millisecond,
}

/// dayjs `add(amount, unit)`.
pub fn add(t: Time, amount: f64, unit: Unit) -> Time {
    match unit {
        Unit::Month => {
            let month = f(t).month;
            set_calendar(t, |d| time::set_month(d, month + amount, None))
        }
        Unit::Year => {
            let year = f(t).year;
            set_calendar(t, |d| time::set_full_year(d, year + amount))
        }
        Unit::Day => add_days(t, time::js_round(amount)),
        Unit::Week => add_days(t, time::js_round(7.0 * amount)),
        Unit::Hour => time::time_clip(t + amount * 3_600_000.0),
        Unit::Minute => time::time_clip(t + amount * 60_000.0),
        Unit::Second => time::time_clip(t + amount * 1000.0),
        Unit::Millisecond => time::time_clip(t + amount),
    }
}

fn week_thursday(t: Time) -> Time {
    add_days(t, 4.0 - iso_weekday(t))
}

fn iso_week(t: Time) -> f64 {
    let thursday = week_thursday(t);
    let jan1 = local(f(thursday).year, 0.0, 1.0);
    let weekday = iso_weekday(jan1);
    let first = add_days(jan1, 4.0 - weekday + if weekday > 4.0 { 7.0 } else { 0.0 });
    let weeks = (thursday - first) / WEEK;
    let w = if weeks < 0.0 {
        let c = weeks.ceil();
        if c == 0.0 || c.is_nan() { 0.0 } else { c }
    } else {
        weeks.floor()
    };
    w + 1.0
}

const DEFAULT_FORMAT: &str = "YYYY-MM-DDTHH:mm:ssZ";

/// UTF-16 units of `s`.
fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn at_lit(s: &[u16], i: usize, lit: &str) -> bool {
    let l = lit.as_bytes();
    i + l.len() <= s.len() && l.iter().enumerate().all(|(k, &b)| s[i + k] == u16::from(b))
}

/// `\[([^\]]+)]` at `i`: its end.
fn bracket(s: &[u16], i: usize) -> Option<usize> {
    if s.get(i) != Some(&u16::from(b'[')) {
        return None;
    }
    let close = s[i + 1..].iter().position(|&c| c == u16::from(b']'))?;
    (close > 0).then_some(i + 1 + close + 1)
}

/// The leftmost-alternative match of `alts` at `i` (each alternative a literal), its length.
fn first_of(s: &[u16], i: usize, alts: &[&str]) -> Option<usize> {
    alts.iter().find(|a| at_lit(s, i, a)).map(|a| a.len())
}

/// Count of `c` repeated at `i`, at most `max`.
fn run(s: &[u16], i: usize, c: u8, max: usize) -> usize {
    let mut n = 0;
    while n < max && s.get(i + n) == Some(&u16::from(c)) {
        n += 1;
    }
    n
}

/// A token of `RE_ADVANCED` at `i`: its length.
fn advanced_token(s: &[u16], i: usize) -> Option<usize> {
    if let Some(e) = bracket(s, i) {
        return Some(e - i);
    }
    if let Some(n) = first_of(
        s,
        i,
        &[
            "Q", "wo", "ww", "w", "WW", "W", "zzz", "z", "gggg", "GGGG", "Do", "X", "x",
        ],
    ) {
        return Some(n);
    }
    let k = run(s, i, b'k', 2);
    if k > 0 {
        return Some(k);
    }
    (s.get(i) == Some(&u16::from(b'S'))).then_some(1)
}

/// A token of `RE_FORMAT` at `i`: its length.
fn format_token(s: &[u16], i: usize) -> Option<usize> {
    if let Some(e) = bracket(s, i) {
        return Some(e - i);
    }
    if at_lit(s, i, "YYYY") {
        return Some(4);
    }
    if at_lit(s, i, "YY") {
        return Some(2);
    }
    for (c, max) in [
        (b'M', 4),
        (b'D', 2),
        (b'd', 4),
        (b'H', 2),
        (b'h', 2),
        (b'a', 1),
        (b'A', 1),
        (b'm', 2),
        (b's', 2),
        (b'Z', 2),
    ] {
        let n = run(s, i, c, max);
        if n > 0 {
            return Some(n);
        }
    }
    at_lit(s, i, "SSS").then_some(3)
}

/// `str.replace(re, fn)` for a global regex whose matches `token` finds.
fn replace_tokens(
    s: &[u16],
    token: fn(&[u16], usize) -> Option<usize>,
    mut with: impl FnMut(&[u16]) -> Vec<u16>,
) -> Vec<u16> {
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        match token(s, i) {
            Some(n) if n > 0 => {
                out.extend(with(&s[i..i + n]));
                i += n;
            }
            _ => {
                out.push(s[i]);
                i += 1;
            }
        }
    }
    out
}

fn hours12(h: f64) -> f64 {
    let v = h % 12.0;
    if v == 0.0 { 12.0 } else { v }
}

fn basic(token: &str, t: Time) -> Option<String> {
    let x = f(t);
    Some(match token {
        "YY" => {
            let y = int(x.year);
            let u = units(&y);
            string(&u[u.len().saturating_sub(2)..])
        }
        "YYYY" => pad(x.year, 4),
        "M" => int(x.month + 1.0),
        "MM" => pad(x.month + 1.0, 2),
        "MMM" => MONTHS[x.month as usize][..3].to_owned(),
        "MMMM" => MONTHS[x.month as usize].to_owned(),
        "D" => int(x.date),
        "DD" => pad(x.date, 2),
        "d" => int(x.weekday),
        "dd" => WEEKDAYS[x.weekday as usize][..2].to_owned(),
        "ddd" => WEEKDAYS[x.weekday as usize][..3].to_owned(),
        "dddd" => WEEKDAYS[x.weekday as usize].to_owned(),
        "H" => int(x.hours),
        "HH" => pad(x.hours, 2),
        "h" => int(hours12(x.hours)),
        "hh" => pad(hours12(x.hours), 2),
        "a" => if x.hours < 12.0 { "am" } else { "pm" }.to_owned(),
        "A" => if x.hours < 12.0 { "AM" } else { "PM" }.to_owned(),
        "m" => int(x.minutes),
        "mm" => pad(x.minutes, 2),
        "s" => int(x.seconds),
        "ss" => pad(x.seconds, 2),
        "SSS" => pad(x.ms, 3),
        "Z" => "+00:00".to_owned(),
        "ZZ" => "+0000".to_owned(),
        _ => return None,
    })
}

fn advanced(token: &str, t: Time) -> Option<String> {
    let x = f(t);
    let k = if x.hours == 0.0 { 24.0 } else { x.hours };
    Some(match token {
        "Q" => int(((x.month + 1.0) / 3.0).ceil()),
        "Do" => format!("[{}]", ordinal(x.date)),
        "GGGG" => int(f(week_thursday(t)).year),
        "W" => int(iso_week(t)),
        "WW" => pad(iso_week(t), 2),
        "k" => int(k),
        "kk" => pad(k, 2),
        "X" => int((t / 1000.0).floor()),
        "x" => int(t),
        _ => return None,
    })
}

/// dayjs `format(template)`: `None` for the week-of-year and time zone name tokens, which need
/// dayjs plugins Mermaid does not load and so fail there.
pub fn format(t: Time, template: &str) -> Option<String> {
    if !is_valid(t) {
        return Some("Invalid Date".into());
    }
    let template = if template.is_empty() {
        DEFAULT_FORMAT
    } else {
        template
    };
    if template == "YYYY-MM-DD" {
        return Some(iso_date(t));
    }
    let s = units(template);
    let mut unsupported = false;
    let adv = replace_tokens(&s, advanced_token, |m| {
        let m = string(m);
        if matches!(m.as_str(), "gggg" | "wo" | "w" | "ww" | "z" | "zzz") {
            unsupported = true;
        }
        units(&advanced(&m, t).unwrap_or(m))
    });
    if unsupported {
        return None;
    }
    let out = replace_tokens(&adv, format_token, |m| {
        if bracket(m, 0) == Some(m.len()) {
            return m[1..m.len() - 1].to_vec();
        }
        let m = string(m);
        units(&basic(&m, t).unwrap_or(m))
    });
    Some(string(&out))
}

/// The date as `YYYY-MM-DD`, dayjs's fast path.
pub fn iso_date(t: Time) -> String {
    use std::fmt::Write as _;
    let x = f(t);
    let mut out = String::with_capacity(10);
    if (1000.0..=9999.0).contains(&x.year) {
        let _ = write!(out, "{}", x.year as i64);
    } else {
        out.push_str(&pad(x.year, 4));
    }
    let _ = write!(out, "-{:02}-{:02}", (x.month + 1.0) as i64, x.date as i64);
    out
}

/// [`iso_date`] in `buffer`: `None` for an invalid date and a year that is not of four digits.
pub fn iso_date_in(t: Time, buffer: &mut [u8; 10]) -> Option<&str> {
    let x = time::fields(t).filter(|x| (1000.0..=9999.0).contains(&x.year))?;
    let (year, month, day) = (x.year as u32, x.month as u32 + 1, x.date as u32);
    let digit = |n: u32| b'0' + (n % 10) as u8;
    *buffer = [
        digit(year / 1000),
        digit(year / 100),
        digit(year / 10),
        digit(year),
        b'-',
        digit(month / 10),
        digit(month),
        b'-',
        digit(day / 10),
        digit(day),
    ];
    std::str::from_utf8(buffer).ok()
}

// ---- parsing ---------------------------------------------------------------------------------

/// The fields a parse format reads.
#[derive(Default)]
struct Read {
    afternoon: Option<bool>,
    hours: Option<f64>,
    minutes: Option<f64>,
    seconds: Option<f64>,
    milliseconds: Option<f64>,
    day: Option<f64>,
    day_given: bool,
    week: Option<f64>,
    month: Option<f64>,
    year: Option<f64>,
    offset: Option<f64>,
}

#[derive(Clone, Copy)]
enum Matcher {
    /// `\d{n}`.
    Digits(usize),
    /// `\d\d?`.
    OneToTwo,
    /// `[+-]?\d+`.
    Signed,
    /// `[+-]\d\d:?(\d\d)?|Z`.
    Offset,
    /// `\d*[^-_:/,()\s\d]+`.
    Word,
}

#[derive(Clone, Copy)]
enum Reader {
    Afternoon(bool),
    Quarter,
    Millis(f64),
    Seconds,
    Minutes,
    Hours,
    Day,
    Ordinal,
    Week,
    Month,
    MonthName(bool),
    Year,
    Year2,
    Offset,
}

enum Step {
    Literal(usize),
    Read(Matcher, Reader),
}

fn reader(token: &str) -> Option<(Matcher, Reader)> {
    use Matcher as M;
    use Reader as R;
    Some(match token {
        "A" => (M::Word, R::Afternoon(true)),
        "a" => (M::Word, R::Afternoon(false)),
        "Q" => (M::Digits(1), R::Quarter),
        "S" => (M::Digits(1), R::Millis(100.0)),
        "SS" => (M::Digits(2), R::Millis(10.0)),
        "SSS" => (M::Digits(3), R::Millis(1.0)),
        "s" | "ss" => (M::OneToTwo, R::Seconds),
        "m" | "mm" => (M::OneToTwo, R::Minutes),
        "H" | "h" | "HH" | "hh" => (M::OneToTwo, R::Hours),
        "D" => (M::OneToTwo, R::Day),
        "DD" => (M::Digits(2), R::Day),
        "Do" => (M::Word, R::Ordinal),
        "w" => (M::OneToTwo, R::Week),
        "ww" => (M::Digits(2), R::Week),
        "M" => (M::OneToTwo, R::Month),
        "MM" => (M::Digits(2), R::Month),
        "MMM" => (M::Word, R::MonthName(false)),
        "MMMM" => (M::Word, R::MonthName(true)),
        "Y" => (M::Signed, R::Year),
        "YY" => (M::Digits(2), R::Year2),
        "YYYY" => (M::Digits(4), R::Year),
        "Z" | "ZZ" => (M::Offset, R::Offset),
        _ => return None,
    })
}

fn is_digit(c: u16) -> bool {
    (48..=57).contains(&c)
}

fn is_js_space(c: u16) -> bool {
    naiad_core::parser_kit::is_space(u32::from(c))
}

/// Whether `c` is in `[-_:/.,()\s]`.
fn is_separator(c: u16) -> bool {
    matches!(
        char::from_u32(u32::from(c)),
        Some('-' | '_' | ':' | '/' | '.' | ',' | '(' | ')')
    ) || is_js_space(c)
}

/// Whether `c` is in `[^-_:/,()\s\d]`.
fn is_word_char(c: u16) -> bool {
    !(matches!(
        char::from_u32(u32::from(c)),
        Some('-' | '_' | ':' | '/' | ',' | '(' | ')')
    ) || is_js_space(c)
        || is_digit(c))
}

/// `RE_TOKENS`'s token at `i`: its length.
fn parse_token(s: &[u16], i: usize) -> Option<usize> {
    // `\[[^[]*\]`: greedy, so up to the last `]` before the next `[`.
    if s[i] == u16::from(b'[') {
        let stop = s[i + 1..]
            .iter()
            .position(|&c| c == u16::from(b'['))
            .map_or(s.len(), |p| i + 1 + p);
        if let Some(close) = s[i + 1..stop].iter().rposition(|&c| c == u16::from(b']')) {
            return Some(close + 2);
        }
    }
    if is_separator(s[i]) {
        let mut j = i;
        while j < s.len() && is_separator(s[j]) {
            j += 1;
        }
        return Some(j - i);
    }
    let c = s[i];
    let b = |x: u8| c == u16::from(x);
    if b(b'A') || b(b'a') || b(b'Q') || b(b'z') {
        return Some(1);
    }
    if at_lit(s, i, "YYYY") {
        return Some(4);
    }
    if b(b'Y') {
        return Some(run(s, i, b'Y', 2));
    }
    if b(b'w') {
        return Some(run(s, i, b'w', 2));
    }
    if b(b'M') {
        return Some(run(s, i, b'M', 4));
    }
    if at_lit(s, i, "Do") {
        return Some(2);
    }
    for x in *b"DhHmsZ" {
        if b(x) {
            return Some(run(s, i, x, 2));
        }
    }
    if b(b'S') {
        return Some(run(s, i, b'S', 3));
    }
    None
}

fn compile(template: &[u16]) -> Option<Vec<Step>> {
    // dayjs expands localized tokens through a locale table the English locale lacks.
    let mut i = 0;
    while i < template.len() {
        if let Some(e) = bracket(template, i) {
            i = e;
            continue;
        }
        if template[i] == u16::from(b'L') || template[i] == u16::from(b'l') {
            return None;
        }
        i += 1;
    }
    let mut steps = Vec::new();
    let mut i = 0;
    while i < template.len() {
        let Some(n) = parse_token(template, i) else {
            i += 1;
            continue;
        };
        let token = &template[i..i + n];
        i += n;
        match reader(&string(token)) {
            Some((m, r)) => steps.push(Step::Read(m, r)),
            None => {
                // `token.replace(/^\[|\]$/g, '')`.
                let mut len = token.len();
                if token.first() == Some(&u16::from(b'[')) {
                    len -= 1;
                }
                if len > 0 && token.last() == Some(&u16::from(b']')) {
                    len -= 1;
                }
                steps.push(Step::Literal(len));
            }
        }
    }
    (!steps.is_empty()).then_some(steps)
}

/// The leftmost match of `m` in `s`: start and end.
fn find(s: &[u16], m: Matcher) -> Option<(usize, usize)> {
    let digits_from = |j: usize| {
        let mut e = j;
        while e < s.len() && is_digit(s[e]) {
            e += 1;
        }
        e
    };
    for i in 0..s.len() {
        let c = s[i];
        match m {
            Matcher::Digits(n) => {
                if i + n <= s.len() && s[i..i + n].iter().all(|&c| is_digit(c)) {
                    return Some((i, i + n));
                }
            }
            Matcher::OneToTwo => {
                if is_digit(c) {
                    let e = if s.get(i + 1).is_some_and(|&d| is_digit(d)) {
                        i + 2
                    } else {
                        i + 1
                    };
                    return Some((i, e));
                }
            }
            Matcher::Signed => {
                let j = if c == u16::from(b'+') || c == u16::from(b'-') {
                    i + 1
                } else {
                    i
                };
                let e = digits_from(j);
                if e > j {
                    return Some((i, e));
                }
            }
            Matcher::Offset => {
                if (c == u16::from(b'+') || c == u16::from(b'-'))
                    && s.get(i + 1).is_some_and(|&d| is_digit(d))
                    && s.get(i + 2).is_some_and(|&d| is_digit(d))
                {
                    let mut e = i + 3;
                    if s.get(e) == Some(&u16::from(b':')) {
                        e += 1;
                    }
                    if s.get(e).is_some_and(|&d| is_digit(d))
                        && s.get(e + 1).is_some_and(|&d| is_digit(d))
                    {
                        e += 2;
                    }
                    return Some((i, e));
                }
                if c == u16::from(b'Z') {
                    return Some((i, i + 1));
                }
            }
            Matcher::Word => {
                let j = digits_from(i);
                if j < s.len() && is_word_char(s[j]) {
                    let mut e = j;
                    while e < s.len() && is_word_char(s[e]) {
                        e += 1;
                    }
                    return Some((i, e));
                }
            }
        }
    }
    None
}

/// `+input` of a digit string.
fn number(s: &[u16]) -> f64 {
    jsnum::parse_number(&string(s))
}

fn read_offset(r: &mut Read, input: &[u16]) {
    if input == [u16::from(b'Z')] {
        r.offset = Some(0.0);
        return;
    }
    // `input.match(/([+-]|\d\d)/g)`.
    let mut parts: Vec<&[u16]> = Vec::new();
    let mut i = 0;
    while i < input.len() {
        let c = input[i];
        if c == u16::from(b'+') || c == u16::from(b'-') {
            parts.push(&input[i..=i]);
            i += 1;
        } else if is_digit(c) && input.get(i + 1).is_some_and(|&d| is_digit(d)) {
            parts.push(&input[i..i + 2]);
            i += 2;
        } else {
            i += 1;
        }
    }
    let hours = parts.get(1).map_or(f64::NAN, |p| number(p));
    let rest = parts.get(2).map_or(0.0, |p| number(p));
    let rest = if rest.is_nan() { 0.0 } else { rest };
    let minutes = hours * 60.0 + rest;
    r.offset = Some(if minutes == 0.0 {
        0.0
    } else if parts.first() == Some(&&[u16::from(b'+')][..]) {
        -minutes
    } else {
        minutes
    });
}

fn apply(r: &mut Read, reader: Reader, input: &[u16]) -> bool {
    let n = || number(input);
    match reader {
        Reader::Afternoon(upper) => {
            r.afternoon = Some(string(input) == if upper { "PM" } else { "pm" });
        }
        Reader::Quarter => r.month = Some((n() - 1.0) * 3.0 + 1.0),
        Reader::Millis(k) => r.milliseconds = Some(n() * k),
        Reader::Seconds => r.seconds = Some(n()),
        Reader::Minutes => r.minutes = Some(n()),
        Reader::Hours => r.hours = Some(n()),
        Reader::Day => r.day = Some(n()),
        Reader::Ordinal => {
            let Some(s) = input.iter().position(|&c| is_digit(c)) else {
                return false;
            };
            let mut e = s;
            while e < input.len() && is_digit(input[e]) {
                e += 1;
            }
            r.day = Some(number(&input[s..e]));
            r.day_given = true;
            let text = string(input);
            for i in 1..=31 {
                if ordinal(f64::from(i)) == text {
                    r.day = Some(f64::from(i));
                }
            }
        }
        Reader::Week => r.week = Some(n()),
        Reader::Month => r.month = Some(n()),
        Reader::MonthName(long) => {
            let text = string(input);
            let Some(k) = MONTHS
                .iter()
                .position(|m| if long { *m == text } else { m[..3] == text })
            else {
                return false;
            };
            let index = k as f64 + 1.0;
            let v = index % 12.0;
            r.month = Some(if v == 0.0 { index } else { v });
        }
        Reader::Year => r.year = Some(n()),
        Reader::Year2 => {
            let v = n();
            r.year = Some(v + if v > 68.0 { 1900.0 } else { 2000.0 });
        }
        Reader::Offset => read_offset(r, input),
    }
    true
}

fn truthy(v: Option<f64>) -> bool {
    v.is_some_and(|x| x != 0.0 && !x.is_nan())
}

/// The date the read fields name, with `now` supplying the ones the format leaves out.
fn resolve(mut r: Read, now: Time) -> Option<Time> {
    if let (Some(pm), Some(h)) = (r.afternoon, r.hours) {
        if pm {
            if h < 12.0 {
                r.hours = Some(h + 12.0);
            }
        } else if h == 12.0 {
            r.hours = Some(0.0);
        }
    }
    let n = f(now);
    let mut day = 1.0;
    if r.day_given || truthy(r.day) {
        day = r.day.unwrap_or(f64::NAN);
    } else if !truthy(r.year) && !truthy(r.month) {
        day = n.date;
    }
    let year = if truthy(r.year) {
        r.year.unwrap_or(0.0)
    } else {
        n.year
    };
    let mut month = 0.0;
    if !(truthy(r.year) && !truthy(r.month)) {
        month = match r.month {
            Some(m) if m > 0.0 => m - 1.0,
            _ => n.month,
        };
    }
    let hours = r.hours.unwrap_or(0.0);
    let minutes = r.minutes.unwrap_or(0.0);
    let seconds = r.seconds.unwrap_or(0.0);
    let ms = r.milliseconds.unwrap_or(0.0);
    if let Some(offset) = r.offset {
        return Some(time::utc(
            year,
            month,
            day,
            hours,
            minutes,
            seconds,
            ms + offset * 60_000.0,
        ));
    }
    if truthy(r.week) {
        return None;
    }
    Some(time::utc(year, month, day, hours, minutes, seconds, ms))
}

fn loose(input: &[u16], template: &[u16], now: Time) -> Option<Time> {
    if template == [u16::from(b'x')] || template == [u16::from(b'X')] {
        let k = if template[0] == u16::from(b'X') {
            1000.0
        } else {
            1.0
        };
        return Some(time::time_clip(k * number(input)));
    }
    let steps = compile(template)?;
    let mut r = Read::default();
    let mut rest: Vec<u16> = input.to_vec();
    let mut start = 0;
    for step in steps {
        match step {
            Step::Literal(n) => start += n,
            Step::Read(m, reader) => {
                let from = start.min(rest.len());
                let (s, e) = find(&rest[from..], m)?;
                let found: Vec<u16> = rest[from + s..from + e].to_vec();
                if !apply(&mut r, reader, &found) {
                    return None;
                }
                // dayjs drops the first occurrence of the matched text, wherever it is.
                if let Some(at) = rest
                    .windows(found.len())
                    .position(|w| w == found.as_slice())
                {
                    rest.drain(at..at + found.len());
                }
            }
        }
    }
    resolve(r, now)
}

/// Parses the way `dayjs(input, format, true)` does. `now` supplies the fields the format
/// leaves out.
pub fn parse_strict(input: &str, template: &str, now: Time) -> Option<Time> {
    let date = loose(&units(input), &units(template), now)?;
    (is_valid(date) && format(date, template).as_deref() == Some(input)).then_some(date)
}

/// A duration such as `1.5d`, as v12's `parseDuration` reads it.
pub fn parse_duration(s: &str) -> Option<(f64, Unit)> {
    let s = naiad_core::preprocess::js_trim(s);
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    if i == 0 {
        return None;
    }
    if i < b.len() && b[i] == b'.' {
        let mut j = i + 1;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > i + 1 {
            i = j;
        }
    }
    let unit = match &s[i..] {
        "M" => Unit::Month,
        "d" => Unit::Day,
        "h" => Unit::Hour,
        "m" => Unit::Minute,
        "s" => Unit::Second,
        "w" => Unit::Week,
        "y" => Unit::Year,
        "ms" => Unit::Millisecond,
        _ => return None,
    };
    Some((jsnum::parse_number(&s[..i]), unit))
}

/// A task start written as a date (not `after …`), as v12's `getStartDate` reads it: with
/// `dateFormat x` or `X`, digits are milliseconds; then a strict parse against the trimmed
/// format; then the `Date` constructor, which v12 rejects past the year 10000 either way.
pub fn read_start_date(input: &str, template: &str, now: Time) -> Option<Time> {
    let s = naiad_core::preprocess::js_trim(input);
    let fmt = naiad_core::preprocess::js_trim(template);
    if (fmt == "x" || fmt == "X") && !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) {
        return Some(time::time_clip(jsnum::parse_number(s)));
    }
    if let Some(d) = parse_strict(s, fmt, now) {
        return Some(d);
    }
    let fallback = crate::v8date::parse(s);
    let year = f(fallback).year;
    (is_valid(fallback) && (-10_000.0..=10_000.0).contains(&year)).then_some(fallback)
}

/// A task end written as a date, as v12's `getEndDate` reads it: a strict parse against the
/// trimmed format only.
pub fn read_end_date(input: &str, template: &str, now: Time) -> Option<Time> {
    parse_strict(
        naiad_core::preprocess::js_trim(input),
        naiad_core::preprocess::js_trim(template),
        now,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: Time = time::REFERENCE_NOW;

    #[test]
    fn the_date_in_a_buffer_is_the_date() {
        let mut buffer = [0; 10];
        let first = time::utc(990.0, 0.0, 1.0, 5.0, 0.0, 0.0, 0.0);
        for n in 0..3_400 {
            let t = add_days(first, f64::from(n) * 971.0);
            let year = time::fields(t).unwrap().year;
            let day = iso_date_in(t, &mut buffer).map(str::to_owned);
            let whole = (1000.0..=9999.0).contains(&year);
            assert_eq!(day, whole.then(|| iso_date(t)));
        }
        assert_eq!(iso_date_in(f64::NAN, &mut buffer), None);
    }

    #[test]
    fn formats_and_parses() {
        let t = time::utc(2024.0, 0.0, 5.0, 13.0, 4.0, 5.0, 6.0);
        assert_eq!(format(t, "YYYY-MM-DD").unwrap(), "2024-01-05");
        assert_eq!(
            format(t, "Do MMM YYYY, h:mm a [at] Q").unwrap(),
            "5th Jan 2024, 1:04 pm at 1"
        );
        assert_eq!(format(t, "W WW kk").unwrap(), "1 01 13");
        assert!(format(t, "w").is_none());
        assert_eq!(
            parse_strict("2024-01-05", "YYYY-MM-DD", NOW),
            Some(time::utc(2024.0, 0.0, 5.0, 0.0, 0.0, 0.0, 0.0))
        );
        assert_eq!(parse_strict("2024-1-05", "YYYY-MM-DD", NOW), None);
        assert_eq!(
            parse_strict("05/01/24", "DD/MM/YY", NOW),
            Some(time::utc(2024.0, 0.0, 5.0, 0.0, 0.0, 0.0, 0.0))
        );
        assert_eq!(parse_duration("1.5d"), Some((1.5, Unit::Day)));
        assert_eq!(parse_duration("3ms"), Some((3.0, Unit::Millisecond)));
        assert_eq!(parse_duration("d"), None);
    }

    #[test]
    fn adds_months_keeping_the_day() {
        let t = time::utc(2024.0, 0.0, 31.0, 0.0, 0.0, 0.0, 0.0);
        assert_eq!(
            add(t, 1.0, Unit::Month),
            time::utc(2024.0, 1.0, 29.0, 0.0, 0.0, 0.0, 0.0)
        );
    }
}
