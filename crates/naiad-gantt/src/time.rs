// The ECMAScript `Date` operations (ECMA-262, "Date Objects") that dayjs and d3-time call, with
// the local time zone fixed to UTC, written from the specification (no third-party code).

//! JavaScript `Date` arithmetic on time values: milliseconds since the epoch as an `f64`, `NaN`
//! for an invalid date. Mermaid 12 computes gantt dates in the browser's local time zone; naiad
//! computes them in UTC, which is what Mermaid does in a UTC time zone.

/// A JavaScript time value: milliseconds since 1970-01-01T00:00:00Z, `NaN` when invalid.
pub type Time = f64;

/// Milliseconds in a second, minute, hour, day and week.
pub const MS_SECOND: f64 = 1_000.0;
/// Milliseconds in a minute.
pub const MS_MINUTE: f64 = 60.0 * MS_SECOND;
/// Milliseconds in an hour.
pub const MS_HOUR: f64 = 60.0 * MS_MINUTE;
/// Milliseconds in a day.
pub const MS_DAY: f64 = 24.0 * MS_HOUR;
/// Milliseconds in a week.
pub const MS_WEEK: f64 = 7.0 * MS_DAY;

/// The date naiad uses wherever Mermaid 12 reads the clock (`new Date()`): 2000-01-01T00:00:00Z.
/// The conformance fixtures are generated with the clock frozen at the same instant.
pub const REFERENCE_NOW: Time = 946_684_800_000.0;

/// `ToIntegerOrInfinity`.
pub fn to_integer(v: f64) -> f64 {
    if v.is_nan() { 0.0 } else { v.trunc() + 0.0 }
}

/// `TimeClip`.
pub fn time_clip(t: f64) -> Time {
    if !t.is_finite() || t.abs() > 8.64e15 {
        f64::NAN
    } else {
        t.trunc() + 0.0
    }
}

/// Days from 1970-01-01 to the first of month `m` (1–12) of year `y`, proleptic Gregorian.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Year, month (1–12) and day of a day number.
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// `MakeDay(year, month, date)`: the day number, `NaN` when out of range.
pub fn make_day(year: f64, month: f64, date: f64) -> f64 {
    if !year.is_finite() || !month.is_finite() || !date.is_finite() {
        return f64::NAN;
    }
    let (y, m, dt) = (to_integer(year), to_integer(month), to_integer(date));
    let ym = y + (m / 12.0).floor();
    if ym.abs() > 400_000.0 {
        return f64::NAN;
    }
    let mn = m.rem_euclid(12.0);
    days_from_civil(ym as i64, mn as i64 + 1, 1) as f64 + dt - 1.0
}

/// `MakeTime(hour, min, sec, ms)`.
pub fn make_time(h: f64, m: f64, s: f64, ms: f64) -> f64 {
    if !h.is_finite() || !m.is_finite() || !s.is_finite() || !ms.is_finite() {
        return f64::NAN;
    }
    to_integer(h) * MS_HOUR + to_integer(m) * MS_MINUTE + to_integer(s) * MS_SECOND + to_integer(ms)
}

/// `MakeDate(day, time)`.
pub fn make_date(day: f64, time: f64) -> f64 {
    if !day.is_finite() || !time.is_finite() {
        return f64::NAN;
    }
    day * MS_DAY + time
}

/// The calendar fields of a time value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fields {
    /// Full year.
    pub year: f64,
    /// Month, 0–11.
    pub month: f64,
    /// Day of the month, 1–31.
    pub date: f64,
    /// Day of the week, 0 (Sunday) – 6.
    pub weekday: f64,
    /// Hours, 0–23.
    pub hours: f64,
    /// Minutes.
    pub minutes: f64,
    /// Seconds.
    pub seconds: f64,
    /// Milliseconds.
    pub ms: f64,
}

/// The fields of `t`, or `None` for an invalid date.
pub fn fields(t: Time) -> Option<Fields> {
    if t.is_nan() {
        return None;
    }
    let day = (t / MS_DAY).floor();
    let within = t - day * MS_DAY;
    let (y, m, d) = civil_from_days(day as i64);
    Some(Fields {
        year: y as f64,
        month: (m - 1) as f64,
        date: d as f64,
        weekday: (day + 4.0).rem_euclid(7.0),
        hours: (within / MS_HOUR).floor(),
        minutes: (within / MS_MINUTE).floor().rem_euclid(60.0),
        seconds: (within / MS_SECOND).floor().rem_euclid(60.0),
        ms: within.rem_euclid(MS_SECOND),
    })
}

/// The milliseconds into its day of a valid `t`.
fn time_within_day(t: Time) -> f64 {
    t.rem_euclid(MS_DAY)
}

/// `Date.UTC` and `new Date(y, m, …)` in UTC: a year from 0 to 99 means 1900 to 1999.
pub fn utc(year: f64, month: f64, date: f64, h: f64, m: f64, s: f64, ms: f64) -> Time {
    let mut y = year;
    if !y.is_nan() {
        let yi = to_integer(y);
        if (0.0..=99.0).contains(&yi) {
            y = 1900.0 + yi;
        }
    }
    time_clip(make_date(make_day(y, month, date), make_time(h, m, s, ms)))
}

/// `date.setDate(d)`.
pub fn set_date(t: Time, d: f64) -> Time {
    let Some(f) = fields(t) else { return f64::NAN };
    time_clip(make_date(make_day(f.year, f.month, d), time_within_day(t)))
}

/// `date.setMonth(m)`, or `date.setMonth(m, d)`.
pub fn set_month(t: Time, m: f64, d: Option<f64>) -> Time {
    let Some(f) = fields(t) else { return f64::NAN };
    time_clip(make_date(
        make_day(f.year, m, d.unwrap_or(f.date)),
        time_within_day(t),
    ))
}

/// `date.setFullYear(y)`; an invalid date counts as `+0`.
pub fn set_full_year(t: Time, y: f64) -> Time {
    let t = if t.is_nan() { 0.0 } else { t };
    let f = fields(t).expect("valid");
    time_clip(make_date(make_day(y, f.month, f.date), time_within_day(t)))
}

/// `date.setHours(h, m, s, ms)`.
pub fn set_hours(t: Time, h: f64, m: f64, s: f64, ms: f64) -> Time {
    let Some(f) = fields(t) else { return f64::NAN };
    time_clip(make_date(
        make_day(f.year, f.month, f.date),
        make_time(h, m, s, ms),
    ))
}

/// The number of days in month `m` (0–11) of year `y`.
pub fn days_in_month(y: f64, m: f64) -> f64 {
    make_day(y, m + 1.0, 1.0) - make_day(y, m, 1.0)
}

/// JavaScript `Math.round`.
pub fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_round_trips() {
        assert_eq!(
            utc(2024.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0),
            1_704_067_200_000.0
        );
        let f = fields(1_704_067_200_000.0).unwrap();
        assert_eq!(
            (f.year, f.month, f.date, f.weekday),
            (2024.0, 0.0, 1.0, 1.0)
        );
        assert_eq!(
            utc(24.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0),
            utc(1924.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0)
        );
        // Month and day overflow as JavaScript's do.
        assert_eq!(
            utc(2024.0, 13.0, 0.0, 0.0, 0.0, 0.0, 0.0),
            utc(2025.0, 0.0, 31.0, 0.0, 0.0, 0.0, 0.0)
        );
        assert_eq!(fields(-1.0).unwrap().year, 1969.0);
        assert!(utc(1e9, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0).is_nan());
        assert_eq!(days_in_month(2024.0, 1.0), 29.0);
        assert_eq!(js_round(-2.5), -2.0);
    }
}
