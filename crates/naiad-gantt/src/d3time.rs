// Ported from d3-time 3.1 (`src/interval.js`, `millisecond.js`, `second.js`, `minute.js`,
// `hour.js`, `day.js`, `week.js`, `month.js`, `year.js`, `ticks.js`), d3-array 3.2 (`ticks.js`,
// `bisector.js`), d3-scale 4.0 (`time.js`, `continuous.js`) and d3-time-format 4.1
// (`locale.js`, `defaultLocale.js`), with the local time zone fixed to UTC.
// d3: Copyright 2010-2026 Mike Bostock. ISC License (see THIRD_PARTY_NOTICES).

//! The parts of d3 the gantt axis uses: time intervals and their ticks, the time scale and
//! `timeFormat`.

use crate::time::{self, MS_DAY, MS_HOUR, MS_MINUTE, MS_SECOND, MS_WEEK, Time, fields, js_round};

/// How long one interval step may search for a date its filter accepts before giving up.
/// d3 has no limit; every interval naiad builds finds one within a year of steps.
const SEARCH_LIMIT: usize = 100_000;

/// A d3 time interval.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Base {
    /// `timeMillisecond`, or `timeMillisecond.every(k)` for `k > 1`.
    Millisecond(f64),
    /// `timeSecond`.
    Second,
    /// `timeMinute`.
    Minute,
    /// `timeHour`.
    Hour,
    /// `timeDay`.
    Day,
    /// `timeSunday` … `timeSaturday` (0 – 6).
    Weekday(u8),
    /// `timeMonth`.
    Month,
    /// `timeYear`, or `timeYear.every(k)`.
    Year(f64),
}

/// An interval with `every(step)` applied: steps keep the dates whose field (or count from the
/// epoch) is a multiple of `step`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Interval {
    /// The interval filtered.
    pub base: Base,
    /// The `every` step; 1 keeps every date.
    pub step: f64,
}

impl Base {
    fn floor(self, t: Time) -> Time {
        let Some(f) = fields(t) else { return f64::NAN };
        match self {
            Base::Millisecond(k) => (t / k).floor() * k,
            Base::Second => t - f.ms,
            Base::Minute => t - f.ms - f.seconds * MS_SECOND,
            Base::Hour => t - f.ms - f.seconds * MS_SECOND - f.minutes * MS_MINUTE,
            Base::Day => time::set_hours(t, 0.0, 0.0, 0.0, 0.0),
            Base::Weekday(i) => {
                let t = time::set_date(t, f.date - (f.weekday + 7.0 - f64::from(i)) % 7.0);
                time::set_hours(t, 0.0, 0.0, 0.0, 0.0)
            }
            Base::Month => time::set_hours(time::set_date(t, 1.0), 0.0, 0.0, 0.0, 0.0),
            Base::Year(k) => {
                let t = time::set_full_year(t, (f.year / k).floor() * k);
                time::set_hours(time::set_month(t, 0.0, Some(1.0)), 0.0, 0.0, 0.0, 0.0)
            }
        }
    }

    fn offset(self, t: Time, step: f64) -> Time {
        let Some(f) = fields(t) else { return f64::NAN };
        match self {
            Base::Millisecond(k) => time::time_clip(t + step * k),
            Base::Second => time::time_clip(t + step * MS_SECOND),
            Base::Minute => time::time_clip(t + step * MS_MINUTE),
            Base::Hour => time::time_clip(t + step * MS_HOUR),
            Base::Day => time::set_date(t, f.date + step),
            Base::Weekday(_) => time::set_date(t, f.date + step * 7.0),
            Base::Month => time::set_month(t, f.month + step, None),
            Base::Year(k) => time::set_full_year(t, f.year + step * k),
        }
    }

    /// `count(start, end)` of the floored dates, before d3's `Math.floor`.
    fn count(self, a: Time, b: Time) -> f64 {
        let (Some(fa), Some(fb)) = (fields(a), fields(b)) else {
            return f64::NAN;
        };
        match self {
            Base::Millisecond(k) => (b - a) / k,
            Base::Second => (b - a) / MS_SECOND,
            Base::Minute => (b - a) / MS_MINUTE,
            Base::Hour => (b - a) / MS_HOUR,
            Base::Day => (b - a) / MS_DAY,
            Base::Weekday(_) => (b - a) / MS_WEEK,
            Base::Month => fb.month - fa.month + (fb.year - fa.year) * 12.0,
            Base::Year(_) => fb.year - fa.year,
        }
    }

    /// The field `every` filters on, where d3 has one.
    fn field(self, t: Time) -> Option<f64> {
        let f = fields(t)?;
        match self {
            Base::Second => Some(f.seconds),
            Base::Minute => Some(f.minutes),
            Base::Hour => Some(f.hours),
            Base::Day => Some(f.date - 1.0),
            Base::Month => Some(f.month),
            _ => None,
        }
    }

    /// `interval.count(start, end)`.
    pub fn count_floored(self, a: Time, b: Time) -> f64 {
        self.count(self.floor(a), self.floor(b)).floor()
    }
}

impl Interval {
    /// `interval.every(step)`: `None` where d3 returns `null`.
    pub fn every(base: Base, step: f64) -> Option<Self> {
        let step = step.floor();
        if !step.is_finite() || step <= 0.0 {
            return None;
        }
        Some(match base {
            Base::Millisecond(_) => Self {
                base: Base::Millisecond(step),
                step: 1.0,
            },
            Base::Year(_) => Self {
                base: Base::Year(step),
                step: 1.0,
            },
            _ => Self { base, step },
        })
    }

    fn test(self, t: Time) -> bool {
        if self.step <= 1.0 {
            return true;
        }
        let v = match self.base.field(t) {
            Some(v) => v,
            None => self.base.count_floored(0.0, t),
        };
        v % self.step == 0.0
    }

    /// `interval.floor(t)`.
    pub fn floor(self, t: Time) -> Time {
        let mut t = self.base.floor(t);
        if self.step <= 1.0 {
            return t;
        }
        for _ in 0..SEARCH_LIMIT {
            if t.is_nan() || self.test(t) {
                return t;
            }
            t = self.base.floor(t - 1.0);
        }
        f64::NAN
    }

    /// `interval.offset(t, step)` for a positive step.
    fn offset(self, t: Time, step: f64) -> Time {
        if self.step <= 1.0 {
            return self.base.offset(t, step);
        }
        let mut t = t;
        for _ in 0..step as usize {
            let mut found = false;
            for _ in 0..SEARCH_LIMIT {
                t = self.base.offset(t, 1.0);
                if t.is_nan() || self.test(t) {
                    found = true;
                    break;
                }
            }
            if !found {
                return f64::NAN;
            }
        }
        t
    }

    /// `interval.ceil(t)`.
    pub fn ceil(self, t: Time) -> Time {
        let t = self.floor(t - 1.0);
        self.floor(self.offset(t, 1.0))
    }

    /// `interval.range(start, stop)`, at most `limit` dates.
    pub fn range(self, start: Time, stop: Time, limit: usize) -> Vec<Time> {
        let mut out = Vec::new();
        let mut start = self.ceil(start);
        if start.is_nan() || stop.is_nan() || start >= stop {
            return out;
        }
        loop {
            let previous = start;
            out.push(previous);
            start = self.floor(self.offset(start, 1.0));
            if out.len() >= limit || !(previous < start && start < stop) {
                return out;
            }
        }
    }
}

/// d3-array's `tickSpec`.
fn tick_spec(start: f64, stop: f64, count: f64) -> (f64, f64, f64) {
    let (e10, e5, e2) = (50f64.sqrt(), 10f64.sqrt(), 2f64.sqrt());
    let step = (stop - start) / count.max(0.0);
    let power = step.log10().floor();
    let error = step / 10f64.powf(power);
    let factor = if error >= e10 {
        10.0
    } else if error >= e5 {
        5.0
    } else if error >= e2 {
        2.0
    } else {
        1.0
    };
    let (mut i1, mut i2, inc);
    if power < 0.0 {
        let p = 10f64.powf(-power) / factor;
        i1 = js_round(start * p);
        i2 = js_round(stop * p);
        if i1 / p < start {
            i1 += 1.0;
        }
        if i2 / p > stop {
            i2 -= 1.0;
        }
        inc = -p;
    } else {
        let p = 10f64.powf(power) * factor;
        i1 = js_round(start / p);
        i2 = js_round(stop / p);
        if i1 * p < start {
            i1 += 1.0;
        }
        if i2 * p > stop {
            i2 -= 1.0;
        }
        inc = p;
    }
    if i2 < i1 && (0.5..2.0).contains(&count) {
        return tick_spec(start, stop, count * 2.0);
    }
    (i1, i2, inc)
}

/// d3-array's `tickStep`.
fn tick_step(start: f64, stop: f64, count: f64) -> f64 {
    let reverse = stop < start;
    let inc = if reverse {
        tick_spec(stop, start, count).2
    } else {
        tick_spec(start, stop, count).2
    };
    (if reverse { -1.0 } else { 1.0 }) * if inc < 0.0 { 1.0 / -inc } else { inc }
}

/// d3-time's `timeTickInterval(start, stop, count)`.
pub fn tick_interval(start: Time, stop: Time, count: f64) -> Option<Interval> {
    let durations: [(Base, f64, f64); 18] = [
        (Base::Second, 1.0, MS_SECOND),
        (Base::Second, 5.0, 5.0 * MS_SECOND),
        (Base::Second, 15.0, 15.0 * MS_SECOND),
        (Base::Second, 30.0, 30.0 * MS_SECOND),
        (Base::Minute, 1.0, MS_MINUTE),
        (Base::Minute, 5.0, 5.0 * MS_MINUTE),
        (Base::Minute, 15.0, 15.0 * MS_MINUTE),
        (Base::Minute, 30.0, 30.0 * MS_MINUTE),
        (Base::Hour, 1.0, MS_HOUR),
        (Base::Hour, 3.0, 3.0 * MS_HOUR),
        (Base::Hour, 6.0, 6.0 * MS_HOUR),
        (Base::Hour, 12.0, 12.0 * MS_HOUR),
        (Base::Day, 1.0, MS_DAY),
        (Base::Day, 2.0, 2.0 * MS_DAY),
        (Base::Weekday(0), 1.0, MS_WEEK),
        (Base::Month, 1.0, 30.0 * MS_DAY),
        (Base::Month, 3.0, 90.0 * MS_DAY),
        (Base::Year(1.0), 1.0, 365.0 * MS_DAY),
    ];
    let target = (stop - start).abs() / count;
    // bisector(step).right; a NaN target bisects to the end.
    let i = if target.is_nan() {
        durations.len()
    } else {
        durations.iter().take_while(|d| d.2 <= target).count()
    };
    let year = 365.0 * MS_DAY;
    if i == durations.len() {
        return Interval::every(Base::Year(1.0), tick_step(start / year, stop / year, count));
    }
    if i == 0 {
        // `Math.max`, which keeps a NaN.
        let step = tick_step(start, stop, count);
        return Interval::every(
            Base::Millisecond(1.0),
            if step.is_nan() { step } else { step.max(1.0) },
        );
    }
    let pick = if target / durations[i - 1].2 < durations[i].2 / target {
        i - 1
    } else {
        i
    };
    let (base, step, _) = durations[pick];
    Interval::every(base, step)
}

/// d3-time's `timeTicks(start, stop, interval)`, at most `limit` ticks; without `interval`, the
/// automatic one for about 10 ticks.
pub fn ticks(start: Time, stop: Time, interval: Option<Interval>, limit: usize) -> Vec<Time> {
    let (lo, hi, reverse) = if stop < start {
        (stop, start, true)
    } else {
        (start, stop, false)
    };
    // The automatic interval is chosen after the swap.
    let Some(interval) = interval.or_else(|| tick_interval(lo, hi, 10.0)) else {
        return Vec::new();
    };
    let mut out = interval.range(lo, hi + 1.0, limit);
    if reverse {
        out.reverse();
    }
    out
}

/// `scaleTime().domain([d0, d1]).rangeRound([0, r])`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimeScale {
    /// The domain.
    pub domain: [Time; 2],
    /// The upper end of the range (the lower is 0).
    pub range: f64,
}

impl TimeScale {
    /// The scaled, rounded position of `t`.
    pub fn at(&self, t: Time) -> f64 {
        let [a, b] = self.domain;
        let d = b - a;
        let x = if d != 0.0 && !d.is_nan() {
            (t - a) / d
        } else if d.is_nan() {
            f64::NAN
        } else {
            0.5
        };
        js_round(self.range * x)
    }

    /// `scale.ticks(10)`, or `scale.ticks(interval)`.
    pub fn ticks(&self, interval: Option<Interval>, limit: usize) -> Vec<Time> {
        let [a, b] = self.domain;
        ticks(a, b, interval, limit)
    }
}

const DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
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

/// d3-time-format's `pad(value, fill, width)` for an integer value.
fn pad(value: f64, fill: &str, width: usize) -> String {
    let neg = value < 0.0;
    let s = format!("{}", value.abs() as i64);
    let s = if s.len() < width {
        format!("{}{s}", fill.repeat(width - s.len()))
    } else {
        s
    };
    if neg { format!("-{s}") } else { s }
}

/// `dISO(d)`: the Thursday of `t`'s ISO week.
fn d_iso(t: Time) -> Time {
    let day = fields(t).map_or(f64::NAN, |f| f.weekday);
    let thursday = Interval::every(Base::Weekday(4), 1.0).expect("step 1");
    if day >= 4.0 || day == 0.0 {
        thursday.floor(t)
    } else {
        thursday.ceil(t)
    }
}

fn year_start(t: Time) -> Time {
    Base::Year(1.0).floor(t)
}

fn directive(c: char, t: Time, p: &str) -> Option<String> {
    let f = fields(t)?;
    Some(match c {
        'a' => DAYS[f.weekday as usize][..3].to_owned(),
        'A' => DAYS[f.weekday as usize].to_owned(),
        'b' => MONTHS[f.month as usize][..3].to_owned(),
        'B' => MONTHS[f.month as usize].to_owned(),
        'c' => format_time("%x, %X", t),
        'd' | 'e' => pad(f.date, p, 2),
        'f' => format!("{}000", pad(f.ms, p, 3)),
        'g' => pad(fields(d_iso(t))?.year % 100.0, p, 2),
        'G' => pad(fields(d_iso(t))?.year % 10000.0, p, 4),
        'H' => pad(f.hours, p, 2),
        'I' => pad(
            if f.hours % 12.0 == 0.0 {
                12.0
            } else {
                f.hours % 12.0
            },
            p,
            2,
        ),
        'j' => pad(1.0 + Base::Day.count_floored(year_start(t), t), p, 3),
        'L' => pad(f.ms, p, 3),
        'm' => pad(f.month + 1.0, p, 2),
        'M' => pad(f.minutes, p, 2),
        'p' => (if f.hours >= 12.0 { "PM" } else { "AM" }).to_owned(),
        'q' => format!("{}", 1 + (f.month / 3.0) as i64),
        'Q' => format!("{}", t as i64),
        's' => format!("{}", (t / 1000.0).floor() as i64),
        'S' => pad(f.seconds, p, 2),
        'u' => format!(
            "{}",
            if f.weekday == 0.0 {
                7
            } else {
                f.weekday as i64
            }
        ),
        'U' => pad(Base::Weekday(0).count_floored(year_start(t) - 1.0, t), p, 2),
        'V' => {
            let d = d_iso(t);
            let ys = year_start(d);
            let jan1_thursday = fields(ys).is_some_and(|y| y.weekday == 4.0);
            pad(
                Base::Weekday(4).count_floored(ys, d) + if jan1_thursday { 1.0 } else { 0.0 },
                p,
                2,
            )
        }
        'w' => format!("{}", f.weekday as i64),
        'W' => pad(Base::Weekday(1).count_floored(year_start(t) - 1.0, t), p, 2),
        'x' => format_time("%-m/%-d/%Y", t),
        'X' => format_time("%-I:%M:%S %p", t),
        'y' => pad(f.year % 100.0, p, 2),
        'Y' => pad(f.year % 10000.0, p, 4),
        'Z' => "+0000".to_owned(),
        '%' => "%".to_owned(),
        _ => return None,
    })
}

/// `d3.timeFormat(specifier)(t)`.
pub fn format_time(spec: &str, t: Time) -> String {
    let chars: Vec<char> = spec.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] != '%' {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        i += 1;
        let mut c = chars.get(i).copied();
        let pad = match c {
            Some('-') => Some(""),
            Some('_') => Some(" "),
            Some('0') => Some("0"),
            _ => None,
        };
        let pad = match pad {
            Some(p) => {
                i += 1;
                c = chars.get(i).copied();
                p
            }
            None if c == Some('e') => " ",
            None => "0",
        };
        if let Some(c) = c {
            match directive(c, t, pad) {
                Some(s) => out.push_str(&s),
                None if fields(t).is_none() && "aAbBcdefgGHIjLmMpqQsSuUVwWxXyYZ".contains(c) => {
                    out.push_str("NaN");
                }
                None => out.push(c),
            }
        }
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ymd(y: f64, m: f64, d: f64) -> Time {
        time::utc(y, m - 1.0, d, 0.0, 0.0, 0.0, 0.0)
    }

    #[test]
    fn default_ticks_pick_an_interval() {
        let s = TimeScale {
            domain: [ymd(2024.0, 1.0, 1.0), ymd(2024.0, 1.0, 20.0)],
            range: 1050.0,
        };
        let t = s.ticks(None, 10_000);
        assert_eq!(t.len(), 10);
        assert_eq!(t[1], ymd(2024.0, 1.0, 3.0));
        assert_eq!(s.at(t[1]), 111.0);
    }

    #[test]
    fn every_filters_by_field() {
        let days = Interval::every(Base::Day, 3.0).unwrap();
        let r = days.range(ymd(2024.0, 1.0, 25.0), ymd(2024.0, 2.0, 15.0), 100);
        let dates: Vec<f64> = r.iter().map(|t| fields(*t).unwrap().date).collect();
        assert_eq!(dates, [25.0, 28.0, 31.0, 1.0, 4.0, 7.0, 10.0, 13.0]);
    }

    #[test]
    fn formats() {
        let t = time::utc(2024.0, 11.0, 30.0, 15.0, 4.0, 5.0, 6.0);
        assert_eq!(
            format_time("%a %A %b %B %d %e %-d %H %I %j %L %m %M %p %S %y %Y %%", t),
            "Mon Monday Dec December 30 30 30 15 03 365 006 12 04 PM 05 24 2024 %"
        );
        assert_eq!(
            format_time("%U %W %V %u %w %G %g %q %k %", t),
            "52 53 01 1 1 2025 25 4 k "
        );
        assert_eq!(format_time("%c", t), "12/30/2024, 3:04:05 PM");
    }
}
