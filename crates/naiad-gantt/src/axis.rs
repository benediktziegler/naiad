// Ported from @mermaid-js/diagram-gantt 13.0.0-alpha.2, `src/dates/axis.ts`, which is ported
// from Pele (https://github.com/obsidianmd/pele), `src/diagrams/gantt/axis.ts`, Copyright (c)
// 2026 kepano, MIT License; it follows d3-time and d3-time-format, Copyright 2010-2026 Mike
// Bostock, ISC License.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Time axis support, following d3-time and d3-time-format (English locale, local time, which
//! naiad fixes to UTC): the `axisFormat` specifiers, tick intervals with d3's `every` rule, and
//! its choice of automatic ticks.

use naiad_core::jsnum;

use crate::dates::{MONTHS, WEEKDAYS};
use crate::time::{self, Time};

const SECOND: f64 = 1000.0;
const MINUTE: f64 = 60.0 * SECOND;
const HOUR: f64 = 60.0 * MINUTE;
const DAY: f64 = 24.0 * HOUR;
const WEEK: f64 = 7.0 * DAY;
const MONTH: f64 = 30.0 * DAY;
/// v12's tick estimate (`dayjs.duration({ month: 1 })`): 365 / 12 days.
const MONTH_ESTIMATE: f64 = (365.0 / 12.0) * DAY;
const YEAR: f64 = 365.0 * DAY;

/// A calendar unit; a week starts on its day (0 is Sunday).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Unit {
    /// Milliseconds.
    Millisecond,
    /// Seconds.
    Second,
    /// Minutes.
    Minute,
    /// Hours.
    Hour,
    /// Days.
    Day,
    /// Weeks starting on the given weekday.
    Week(f64),
    /// Months.
    Month,
    /// Years.
    Year,
}

fn fields(t: Time) -> time::Fields {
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

fn start_of_day(t: Time) -> Time {
    time::set_hours(t, 0.0, 0.0, 0.0, 0.0)
}

impl Unit {
    fn floor(self, t: Time) -> Time {
        let f = fields(t);
        match self {
            Unit::Millisecond => t,
            Unit::Second => time::time_clip(t - f.ms),
            Unit::Minute => time::time_clip(t - f.ms - f.seconds * SECOND),
            Unit::Hour => time::time_clip(t - f.ms - f.seconds * SECOND - f.minutes * MINUTE),
            Unit::Day => start_of_day(t),
            Unit::Week(start) => {
                start_of_day(time::set_date(t, f.date - (f.weekday + 7.0 - start) % 7.0))
            }
            Unit::Month => start_of_day(time::set_date(t, 1.0)),
            Unit::Year => start_of_day(time::set_month(t, 0.0, Some(1.0))),
        }
    }

    fn offset(self, t: Time, step: f64) -> Time {
        let f = fields(t);
        match self {
            Unit::Millisecond => time::time_clip(t + step),
            Unit::Second => time::time_clip(t + step * SECOND),
            Unit::Minute => time::time_clip(t + step * MINUTE),
            Unit::Hour => time::time_clip(t + step * HOUR),
            Unit::Day => time::set_date(t, f.date + step),
            Unit::Week(_) => time::set_date(t, f.date + step * 7.0),
            Unit::Month => time::set_month(t, f.month + step, None),
            Unit::Year => time::set_full_year(t, f.year + step),
        }
    }

    fn field(self, t: Time) -> f64 {
        let f = fields(t);
        match self {
            Unit::Second => f.seconds,
            Unit::Minute => f.minutes,
            Unit::Hour => f.hours,
            Unit::Day => f.date - 1.0,
            Unit::Month => f.month,
            _ => f64::NAN,
        }
    }

    fn cycle(self) -> f64 {
        match self {
            Unit::Second | Unit::Minute => 60.0,
            Unit::Hour => 24.0,
            Unit::Day => 31.0,
            Unit::Month => 12.0,
            _ => f64::INFINITY,
        }
    }

    fn ms(self) -> f64 {
        match self {
            Unit::Millisecond => 1.0,
            Unit::Second => SECOND,
            Unit::Minute => MINUTE,
            Unit::Hour => HOUR,
            Unit::Day => DAY,
            Unit::Week(_) => WEEK,
            Unit::Month => MONTH_ESTIMATE,
            Unit::Year => YEAR,
        }
    }
}

/// Whole units between two floored dates.
fn span(start: Time, end: Time, unit: f64) -> f64 {
    ((end - start) / unit).floor()
}

fn modulo(a: f64, b: f64) -> f64 {
    ((a % b) + b) % b
}

/// The interval d3's `unit.every(step)` gives.
#[derive(Clone, Copy, Debug)]
struct Calendar {
    unit: Unit,
    step: f64,
    epoch: Time,
}

impl Calendar {
    fn every(unit: Unit, step: f64) -> Self {
        let epoch = match unit {
            Unit::Week(_) => unit.floor(0.0),
            _ => 0.0,
        };
        Self { unit, step, epoch }
    }

    fn test(&self, t: Time) -> bool {
        self.unit.field(t) % self.step == 0.0
    }

    fn floor(&self, t: Time) -> Time {
        let (u, step) = (self.unit, self.step);
        if step <= 1.0 {
            return u.floor(t);
        }
        match u {
            Unit::Millisecond => time::time_clip((t / step).floor() * step),
            Unit::Year => u.floor(time::set_full_year(
                t,
                (fields(t).year / step).floor() * step,
            )),
            Unit::Week(_) => {
                let d = u.floor(t);
                u.offset(d, -modulo(span(self.epoch, d, WEEK), step))
            }
            _ => {
                let mut d = u.floor(t);
                while d.is_finite() && !self.test(d) {
                    d = u.floor(time::time_clip(d - 1.0));
                }
                d
            }
        }
    }

    fn offset(&self, t: Time, n: f64) -> Time {
        let (u, step) = (self.unit, self.step);
        if step <= 1.0 {
            return u.offset(t, n);
        }
        match u {
            Unit::Millisecond => time::time_clip(t + n * step),
            Unit::Year => time::set_full_year(t, fields(t).year + n * step),
            Unit::Week(_) => u.offset(t, n * step),
            _ => {
                let mut d = t;
                let mut i = 0.0;
                while i < n && d.is_finite() {
                    loop {
                        d = u.offset(d, 1.0);
                        if !(d.is_finite() && !self.test(d)) {
                            break;
                        }
                    }
                    i += 1.0;
                }
                d
            }
        }
    }

    fn cycle(&self) -> f64 {
        self.unit.cycle()
    }
}

/// Ticks from `start` to `stop` inclusive, or `None` when there would be more than `limit`.
fn range(c: &Calendar, start: Time, stop: Time, limit: usize) -> Option<Vec<Time>> {
    let mut d = c.floor(time::time_clip(start - 1.0));
    d = c.floor(c.offset(d, 1.0));
    let mut out = Vec::new();
    let mut previous = f64::NEG_INFINITY;
    while d <= stop && d > previous {
        if out.len() >= limit {
            return None;
        }
        previous = d;
        out.push(d);
        d = c.floor(c.offset(d, 1.0));
    }
    Some(out)
}

fn tick_step(start: f64, stop: f64, count: f64) -> f64 {
    let step = (stop - start) / count.max(0.0);
    let power = step.log10().floor();
    let error = step / 10f64.powf(power);
    let factor = if error >= 50f64.sqrt() {
        10.0
    } else if error >= 10f64.sqrt() {
        5.0
    } else if error >= std::f64::consts::SQRT_2 {
        2.0
    } else {
        1.0
    };
    10f64.powf(power) * factor
}

const AUTO: [(Unit, f64, f64); 18] = [
    (Unit::Second, 1.0, SECOND),
    (Unit::Second, 5.0, 5.0 * SECOND),
    (Unit::Second, 15.0, 15.0 * SECOND),
    (Unit::Second, 30.0, 30.0 * SECOND),
    (Unit::Minute, 1.0, MINUTE),
    (Unit::Minute, 5.0, 5.0 * MINUTE),
    (Unit::Minute, 15.0, 15.0 * MINUTE),
    (Unit::Minute, 30.0, 30.0 * MINUTE),
    (Unit::Hour, 1.0, HOUR),
    (Unit::Hour, 3.0, 3.0 * HOUR),
    (Unit::Hour, 6.0, 6.0 * HOUR),
    (Unit::Hour, 12.0, 12.0 * HOUR),
    (Unit::Day, 1.0, DAY),
    (Unit::Day, 2.0, 2.0 * DAY),
    (Unit::Week(0.0), 1.0, WEEK),
    (Unit::Month, 1.0, MONTH),
    (Unit::Month, 3.0, 3.0 * MONTH),
    (Unit::Year, 1.0, YEAR),
];

/// About `count` ticks at round times, chosen the way d3's time scale chooses them.
pub fn auto_ticks(start: Time, stop: Time, count: f64) -> Vec<Time> {
    let target = (stop - start) / count;
    let mut i = 0;
    while i < AUTO.len() && AUTO[i].2 <= target {
        i += 1;
    }
    let c = if i == AUTO.len() {
        Calendar::every(
            Unit::Year,
            tick_step(start / YEAR, stop / YEAR, count).max(1.0),
        )
    } else if i == 0 {
        Calendar::every(Unit::Millisecond, tick_step(start, stop, count).max(1.0))
    } else {
        let k = if target / AUTO[i - 1].2 < AUTO[i].2 / target {
            i - 1
        } else {
            i
        };
        Calendar::every(AUTO[k].0, AUTO[k].1)
    };
    range(&c, start, stop, (4.0 * count + 8.0) as usize).unwrap_or_default()
}

const WEEK_STARTS: [&str; 7] = [
    "sunday",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
];

/// A `tickInterval` such as `1week`: its count and unit name.
pub fn interval(s: &str) -> Option<(f64, &str)> {
    let digits = s.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 || s.as_bytes()[0] == b'0' {
        return None;
    }
    let unit = &s[digits..];
    matches!(
        unit,
        "millisecond" | "second" | "minute" | "hour" | "day" | "week" | "month"
    )
    .then(|| (jsnum::parse_number(&s[..digits]), unit))
}

/// Ticks for a `tickInterval` such as `1week`, or `None` when it is not one or asks for more
/// than `limit`.
pub fn interval_ticks(
    every: &str,
    weekday: &str,
    start: Time,
    stop: Time,
    limit: usize,
) -> Option<Vec<Time>> {
    let (step, unit) = interval(every)?;
    let week_start = WEEK_STARTS.iter().position(|d| *d == weekday).unwrap_or(0) as f64;
    let unit = match unit {
        "millisecond" => Unit::Millisecond,
        "second" => Unit::Second,
        "minute" => Unit::Minute,
        "hour" => Unit::Hour,
        "day" => Unit::Day,
        "week" => Unit::Week(week_start),
        _ => Unit::Month,
    };
    let c = Calendar::every(unit, step);
    if (stop - start) / (step.min(c.cycle()) * unit.ms()) > limit as f64 {
        return None;
    }
    range(&c, start, stop, limit)
}

// ---- formatting ------------------------------------------------------------------------------

fn pad(value: f64, fill: &str, width: usize) -> String {
    let neg = value < 0.0;
    let digits = jsnum::to_string(if neg { -value } else { value });
    let n = digits.encode_utf16().count();
    let body = if n < width {
        fill.repeat(width - n) + &digits
    } else {
        digits
    };
    if neg { format!("-{body}") } else { body }
}

fn floored(t: Time, unit: Unit) -> Time {
    unit.floor(t)
}

/// Weeks since the last `week_start` day before the year began: d3's `%U` and `%W`.
fn week_of_year(t: Time, week_start: f64) -> f64 {
    let week = Unit::Week(week_start);
    let year_start = floored(t, Unit::Year);
    span(floored(year_start - 1.0, week), floored(t, week), WEEK)
}

/// The Thursday that decides which ISO week and ISO year a date belongs to.
fn iso_thursday(t: Time) -> Time {
    let thursday = Unit::Week(4.0);
    let day = fields(t).weekday;
    if day >= 4.0 || day == 0.0 {
        floored(t, thursday)
    } else {
        let d = floored(t - 1.0, thursday);
        thursday.floor(thursday.offset(d, 1.0))
    }
}

fn iso_week_number(t: Time) -> f64 {
    let thursday = iso_thursday(t);
    let year_start = floored(thursday, Unit::Year);
    let first = floored(year_start, Unit::Week(4.0));
    span(first, thursday, WEEK)
        + if fields(year_start).weekday == 4.0 {
            1.0
        } else {
            0.0
        }
}

fn name(list: &[&str], i: f64, len: Option<usize>) -> String {
    if !(0.0..list.len() as f64).contains(&i) {
        return String::new();
    }
    let s = list[i as usize];
    len.map_or(s, |n| &s[..n]).to_owned()
}

fn directive(c: u16, t: Time, p: &str) -> Vec<u16> {
    let f = fields(t);
    let Some(ch) = char::from_u32(u32::from(c)).filter(char::is_ascii) else {
        return vec![c];
    };
    let s = match ch {
        'a' => name(&WEEKDAYS, f.weekday, Some(3)),
        'A' => name(&WEEKDAYS, f.weekday, None),
        'b' => name(&MONTHS, f.month, Some(3)),
        'B' => name(&MONTHS, f.month, None),
        'c' => time_format("%x, %X", t),
        'd' | 'e' => pad(f.date, p, 2),
        'f' => pad(f.ms, p, 3) + "000",
        'g' => pad(fields(iso_thursday(t)).year % 100.0, p, 2),
        'G' => pad(fields(iso_thursday(t)).year % 10000.0, p, 4),
        'H' => pad(f.hours, p, 2),
        'I' => {
            let h = f.hours % 12.0;
            pad(if h == 0.0 { 12.0 } else { h }, p, 2)
        }
        'j' => pad(
            1.0 + span(floored(t, Unit::Year), floored(t, Unit::Day), DAY),
            p,
            3,
        ),
        'L' => pad(f.ms, p, 3),
        'm' => pad(f.month + 1.0, p, 2),
        'M' => pad(f.minutes, p, 2),
        'p' => if f.hours >= 12.0 { "PM" } else { "AM" }.to_owned(),
        'q' => jsnum::to_string(1.0 + (f.month / 3.0).floor()),
        'Q' => jsnum::to_string(t),
        's' => jsnum::to_string((t / 1000.0).floor()),
        'S' => pad(f.seconds, p, 2),
        'u' => jsnum::to_string(if f.weekday == 0.0 { 7.0 } else { f.weekday }),
        'U' => pad(week_of_year(t, 0.0), p, 2),
        'V' => pad(iso_week_number(t), p, 2),
        'w' => jsnum::to_string(f.weekday),
        'W' => pad(week_of_year(t, 1.0), p, 2),
        'x' => time_format("%-m/%-d/%Y", t),
        'X' => time_format("%-I:%M:%S %p", t),
        'y' => pad(f.year % 100.0, p, 2),
        'Y' => pad(f.year % 10000.0, p, 4),
        'Z' => "+0000".to_owned(),
        '%' => "%".to_owned(),
        _ => return vec![c],
    };
    s.encode_utf16().collect()
}

/// Formats a date with a d3 time format specifier such as `%Y-%m-%d`.
pub fn time_format(specifier: &str, t: Time) -> String {
    let s: Vec<u16> = specifier.encode_utf16().collect();
    let mut out: Vec<u16> = Vec::with_capacity(s.len() + 8);
    let mut from = 0;
    let n = s.len();
    let mut i = 0;
    while i < n {
        if s[i] != u16::from(b'%') {
            i += 1;
            continue;
        }
        out.extend_from_slice(&s[from..i]);
        i += 1;
        let mut c = s.get(i).copied();
        let fill = match c.and_then(|c| char::from_u32(u32::from(c))) {
            Some('-') => Some(""),
            Some('_') => Some(" "),
            Some('0') => Some("0"),
            _ => None,
        };
        let fill = match fill {
            Some(f) => {
                i += 1;
                c = s.get(i).copied();
                f
            }
            None if c == Some(u16::from(b'e')) => " ",
            None => "0",
        };
        // `charAt` past the end is `''`, which no directive names: nothing is written.
        if let Some(c) = c {
            out.extend(directive(c, t, fill));
        }
        from = (i + 1).min(n);
        i += 1;
    }
    out.extend_from_slice(&s[from.min(n)..]);
    String::from_utf16_lossy(&out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn one_instant_has_one_tick() {
        let t = 1_704_448_800_000.0;
        assert_eq!(super::auto_ticks(t, t, 10.0), vec![t]);
    }

    use super::*;

    #[test]
    fn formats_like_d3() {
        let t = time::utc(2024.0, 0.0, 5.0, 13.0, 4.0, 5.0, 6.0);
        assert_eq!(time_format("%Y-%m-%d", t), "2024-01-05");
        assert_eq!(
            time_format("%a %b %e %-d %_m %I%p %j", t),
            "Fri Jan  5 5  1 01PM 005"
        );
        assert_eq!(time_format("%U %W %V %G %%", t), "00 01 01 2024 %");
        assert_eq!(time_format("%", t), "");
    }

    #[test]
    fn picks_ticks() {
        let a = time::utc(2024.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0);
        let b = time::utc(2024.0, 0.0, 31.0, 0.0, 0.0, 0.0, 0.0);
        let ticks = auto_ticks(a, b, 10.0);
        assert_eq!(ticks.len(), 16);
        let weeks = interval_ticks("1week", "monday", a, b, 100).unwrap();
        assert_eq!(weeks[0], a);
        assert_eq!(weeks.len(), 5);
    }
}
