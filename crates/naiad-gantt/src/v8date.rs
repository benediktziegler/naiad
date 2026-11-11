// `new Date(string)` as Node.js reads it: written from the ECMAScript date time string format
// (ECMA-262, "Date Time String Format") and the legacy fallback of V8's date parser
// (`src/date/dateparser.h`, `dateparser-inl.h` and `dateparser.cc`), which v12's and v13's
// gantt reach for a start date that is not in the chart's `dateFormat`.
// V8: Copyright 2011 the V8 project authors. BSD 3-Clause License (see THIRD_PARTY_NOTICES).

//! `Date.parse` with V8's rules: an ECMAScript date time string, or else V8's legacy reading
//! (`Jan 5 2024`, `2024/01/05 10:00`, `5/6`, …). The local time zone is UTC, as naiad's.

use crate::time::{self, Time};

const NONE: i64 = i64::MAX;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kw {
    MonthName,
    AmPm,
    TimeZoneName,
    TimeSeparator,
    Invalid,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Token {
    Invalid,
    Unknown,
    Number { value: i64, length: usize },
    Symbol(u8),
    WhiteSpace,
    Keyword { kw: Kw, value: i64, length: usize },
    End,
}

impl Token {
    fn is_number(self) -> bool {
        matches!(self, Token::Number { .. })
    }
    fn number(self) -> i64 {
        match self {
            Token::Number { value, .. } => value,
            _ => 0,
        }
    }
    fn fixed(self, n: usize) -> bool {
        matches!(self, Token::Number { length, .. } if length == n)
    }
    fn is_symbol(self, c: u8) -> bool {
        self == Token::Symbol(c)
    }
    fn is_sign(self) -> bool {
        self.is_symbol(b'+') || self.is_symbol(b'-')
    }
    fn is_keyword_z(self) -> bool {
        matches!(
            self,
            Token::Keyword {
                kw: Kw::TimeZoneName,
                value: 0,
                length: 1
            }
        )
    }
    fn is_kw(self, k: Kw) -> bool {
        matches!(self, Token::Keyword { kw, .. } if kw == k)
    }
}

const KEYWORDS: [([u8; 3], Kw, i64); 27] = [
    (*b"jan", Kw::MonthName, 1),
    (*b"feb", Kw::MonthName, 2),
    (*b"mar", Kw::MonthName, 3),
    (*b"apr", Kw::MonthName, 4),
    (*b"may", Kw::MonthName, 5),
    (*b"jun", Kw::MonthName, 6),
    (*b"jul", Kw::MonthName, 7),
    (*b"aug", Kw::MonthName, 8),
    (*b"sep", Kw::MonthName, 9),
    (*b"oct", Kw::MonthName, 10),
    (*b"nov", Kw::MonthName, 11),
    (*b"dec", Kw::MonthName, 12),
    (*b"am\0", Kw::AmPm, 0),
    (*b"pm\0", Kw::AmPm, 12),
    (*b"ut\0", Kw::TimeZoneName, 0),
    (*b"utc", Kw::TimeZoneName, 0),
    (*b"z\0\0", Kw::TimeZoneName, 0),
    (*b"gmt", Kw::TimeZoneName, 0),
    (*b"cdt", Kw::TimeZoneName, -5),
    (*b"cst", Kw::TimeZoneName, -6),
    (*b"edt", Kw::TimeZoneName, -4),
    (*b"est", Kw::TimeZoneName, -5),
    (*b"mdt", Kw::TimeZoneName, -6),
    (*b"mst", Kw::TimeZoneName, -7),
    (*b"pdt", Kw::TimeZoneName, -7),
    (*b"pst", Kw::TimeZoneName, -8),
    (*b"t\0\0", Kw::TimeSeparator, 0),
];

fn lookup(pre: [u32; 3], len: usize) -> (Kw, i64) {
    for (word, kw, value) in KEYWORDS {
        let prefix = word.iter().zip(pre).all(|(&w, p)| u32::from(w) == p);
        if prefix && (len <= 3 || kw == Kw::MonthName) {
            return (kw, value);
        }
    }
    (Kw::Invalid, 0)
}

/// V8's `IsWhiteSpaceOrLineTerminator`.
fn is_white(c: u32) -> bool {
    naiad_core::parser_kit::is_space(c)
}

const MAX_SIGNIFICANT_DIGITS: usize = 9;

struct Scanner {
    s: Vec<u16>,
    p: usize,
    next: Token,
}

impl Scanner {
    fn new(s: &str) -> Self {
        let mut out = Self {
            s: s.encode_utf16().collect(),
            p: 0,
            next: Token::End,
        };
        out.next = out.scan();
        out
    }

    /// The current character, 0 at the end (as V8's reader).
    fn ch(&self) -> u32 {
        self.s.get(self.p).map_or(0, |&c| u32::from(c))
    }

    fn scan(&mut self) -> Token {
        let pre = self.p;
        if self.p >= self.s.len() {
            return Token::End;
        }
        let c = self.ch();
        if (48..=57).contains(&c) {
            let mut n: i64 = 0;
            while self.ch() == 48 {
                self.p += 1;
            }
            let mut i = 0;
            while (48..=57).contains(&self.ch()) {
                if i < MAX_SIGNIFICANT_DIGITS {
                    n = n * 10 + i64::from(self.ch() - 48);
                }
                i += 1;
                self.p += 1;
            }
            return Token::Number {
                value: n,
                length: self.p - pre,
            };
        }
        for sym in *b":-+.)" {
            if c == u32::from(sym) {
                self.p += 1;
                return Token::Symbol(sym);
            }
        }
        if c >= u32::from(b'A') && !is_white(c) {
            let mut buffer = [0u32; 3];
            let mut length = 0;
            while self.p < self.s.len() && self.ch() >= u32::from(b'A') && !is_white(self.ch()) {
                if length < 3 {
                    let ch = self.ch();
                    buffer[length] = if (65..=90).contains(&ch) { ch + 32 } else { ch };
                }
                length += 1;
                self.p += 1;
            }
            let (kw, value) = lookup(buffer, length);
            return Token::Keyword { kw, value, length };
        }
        if is_white(c) {
            while self.p < self.s.len() && is_white(self.ch()) {
                self.p += 1;
            }
            return Token::WhiteSpace;
        }
        if c == u32::from(b'(') {
            let mut balance = 0;
            loop {
                let ch = self.ch();
                if ch == u32::from(b')') {
                    balance -= 1;
                } else if ch == u32::from(b'(') {
                    balance += 1;
                }
                self.p += 1;
                if !(balance > 0 && self.ch() != 0) {
                    break;
                }
            }
            return Token::Unknown;
        }
        self.p += 1;
        Token::Unknown
    }

    fn next(&mut self) -> Token {
        let t = self.next;
        self.next = self.scan();
        t
    }

    fn peek(&self) -> Token {
        self.next
    }

    fn skip_symbol(&mut self, c: u8) -> bool {
        if self.next.is_symbol(c) {
            self.next();
            true
        } else {
            false
        }
    }
}

fn between(x: i64, lo: i64, hi: i64) -> bool {
    (lo..=hi).contains(&x)
}

fn is_day(x: i64) -> bool {
    between(x, 1, 31)
}
fn is_month(x: i64) -> bool {
    between(x, 1, 12)
}
fn is_hour(x: i64) -> bool {
    between(x, 0, 23)
}
fn is_minute(x: i64) -> bool {
    between(x, 0, 59)
}
fn is_second(x: i64) -> bool {
    between(x, 0, 59)
}
fn is_hour12(x: i64) -> bool {
    between(x, 0, 12)
}
fn is_millisecond(x: i64) -> bool {
    between(x, 0, 999)
}

#[derive(Default)]
struct Day {
    comp: [i64; 3],
    index: usize,
    named_month: Option<i64>,
    iso: bool,
}

impl Day {
    fn add(&mut self, n: i64) -> bool {
        if self.index < 3 {
            self.comp[self.index] = n;
            self.index += 1;
            true
        } else {
            false
        }
    }

    fn write(&mut self) -> Option<(i64, i64, i64)> {
        if self.index < 1 {
            return None;
        }
        while self.index < 3 {
            self.comp[self.index] = 1;
            self.index += 1;
        }
        let c = self.comp;
        let (mut year, month, day);
        match self.named_month {
            None => {
                if self.iso || !is_day(c[0]) {
                    (year, month, day) = (c[0], c[1], c[2]);
                } else {
                    (year, month, day) = (c[2], c[0], c[1]);
                }
            }
            Some(m) => {
                month = m;
                if !is_day(c[0]) {
                    (year, day) = (c[0], c[1]);
                } else {
                    (day, year) = (c[0], c[1]);
                }
            }
        }
        if !self.iso {
            if between(year, 0, 49) {
                year += 2000;
            } else if between(year, 50, 99) {
                year += 1900;
            }
        }
        if !is_month(month) || !is_day(day) {
            return None;
        }
        Some((year, month - 1, day))
    }
}

struct Clock {
    comp: [i64; 4],
    index: usize,
    hour_offset: Option<i64>,
}

impl Clock {
    fn is_empty(&self) -> bool {
        self.index == 0
    }
    fn is_expecting(&self, n: i64) -> bool {
        (self.index == 1 && is_minute(n))
            || (self.index == 2 && is_second(n))
            || (self.index == 3 && is_millisecond(n))
    }
    fn add(&mut self, n: i64) -> bool {
        if self.index < 4 {
            self.comp[self.index] = n;
            self.index += 1;
            true
        } else {
            false
        }
    }
    fn add_final(&mut self, n: i64) -> bool {
        if !self.add(n) {
            return false;
        }
        while self.index < 4 {
            self.comp[self.index] = 0;
            self.index += 1;
        }
        true
    }
    fn write(&mut self) -> Option<[i64; 4]> {
        while self.index < 4 {
            self.comp[self.index] = 0;
            self.index += 1;
        }
        let [mut hour, minute, second, ms] = self.comp;
        if let Some(offset) = self.hour_offset {
            if !is_hour12(hour) {
                return None;
            }
            hour %= 12;
            hour += offset;
        }
        if !(is_hour(hour) && is_minute(minute) && is_second(second) && is_millisecond(ms))
            && (hour != 24 || minute != 0 || second != 0 || ms != 0)
        {
            return None;
        }
        Some([hour, minute, second, ms])
    }
}

struct Zone {
    sign: Option<i64>,
    hour: i64,
    minute: i64,
}

impl Zone {
    fn set(&mut self, hours: i64) {
        let sign = if hours < 0 { -1 } else { 1 };
        self.sign = Some(sign);
        self.hour = hours * sign;
        self.minute = 0;
    }
    fn set_sign(&mut self, sign: i64) {
        self.sign = Some(if sign < 0 { -1 } else { 1 });
    }
    fn is_expecting(&self, n: i64) -> bool {
        self.hour != NONE && self.minute == NONE && is_minute(n)
    }
    fn is_utc(&self) -> bool {
        self.hour == 0 && self.minute == 0
    }
    fn is_empty(&self) -> bool {
        self.hour == NONE
    }
    /// The offset in seconds, `None` for local time; `Err` when it is out of range.
    fn write(&self) -> Result<Option<i64>, ()> {
        let Some(sign) = self.sign else {
            return Ok(None);
        };
        let hour = if self.hour == NONE { 0 } else { self.hour };
        let minute = if self.minute == NONE { 0 } else { self.minute };
        let total = hour * 3600 + minute * 60;
        if !(0..=1_073_741_823).contains(&total) {
            return Err(());
        }
        Ok(Some(total * sign))
    }
}

/// The first three significant digits of a fraction numeral.
fn milliseconds(t: Token) -> i64 {
    let Token::Number { value, length } = t else {
        return 0;
    };
    let mut number = value;
    let mut length = length;
    if length == 1 {
        number *= 100;
    } else if length == 2 {
        number *= 10;
    } else if length > 3 {
        length = length.min(MAX_SIGNIFICANT_DIGITS);
        let mut factor = 1;
        while length > 3 {
            factor *= 10;
            length -= 1;
        }
        number /= factor;
    }
    number
}

/// `ParseES5DateTime`: the token the legacy parser goes on with, `End` when done.
fn es5(s: &mut Scanner, day: &mut Day, clock: &mut Clock, tz: &mut Zone) -> Token {
    if s.peek().is_sign() {
        let sign_token = s.next();
        if !s.peek().fixed(6) {
            return sign_token;
        }
        let sign = if sign_token.is_symbol(b'-') { -1 } else { 1 };
        let year = s.next().number();
        if sign < 0 && year == 0 {
            return sign_token;
        }
        day.add(sign * year);
    } else if s.peek().fixed(4) {
        let y = s.next().number();
        day.add(y);
    } else {
        return s.next();
    }
    if s.skip_symbol(b'-') {
        if !s.peek().fixed(2) || !is_month(s.peek().number()) {
            return s.next();
        }
        let m = s.next().number();
        day.add(m);
        if s.skip_symbol(b'-') {
            if !s.peek().fixed(2) || !is_day(s.peek().number()) {
                return s.next();
            }
            let d = s.next().number();
            day.add(d);
        }
    }
    if !s.peek().is_kw(Kw::TimeSeparator) {
        if s.peek() != Token::End {
            return s.next();
        }
    } else {
        s.next();
        if !s.peek().fixed(2) || !between(s.peek().number(), 0, 24) {
            return Token::Invalid;
        }
        let hour_is_24 = s.peek().number() == 24;
        let h = s.next().number();
        clock.add(h);
        if !s.skip_symbol(b':') {
            return Token::Invalid;
        }
        if !s.peek().fixed(2)
            || !is_minute(s.peek().number())
            || (hour_is_24 && s.peek().number() > 0)
        {
            return Token::Invalid;
        }
        let m = s.next().number();
        clock.add(m);
        if s.skip_symbol(b':') {
            if !s.peek().fixed(2)
                || !is_second(s.peek().number())
                || (hour_is_24 && s.peek().number() > 0)
            {
                return Token::Invalid;
            }
            let sec = s.next().number();
            clock.add(sec);
            if s.skip_symbol(b'.') {
                if !s.peek().is_number() || (hour_is_24 && s.peek().number() > 0) {
                    return Token::Invalid;
                }
                let ms = milliseconds(s.next());
                clock.add(ms);
            }
        }
        if s.peek().is_keyword_z() {
            s.next();
            tz.set(0);
        } else if s.peek().is_sign() {
            let sign = if s.next().is_symbol(b'+') { 1 } else { -1 };
            tz.set_sign(sign);
            if s.peek().fixed(4) {
                let hm = s.next().number();
                let (hour, min) = (hm / 100, hm % 100);
                if !is_hour(hour) || !is_minute(min) {
                    return Token::Invalid;
                }
                tz.hour = hour;
                tz.minute = min;
            } else {
                if !s.peek().fixed(2) || !is_hour(s.peek().number()) {
                    return Token::Invalid;
                }
                tz.hour = s.next().number();
                if !s.skip_symbol(b':') {
                    return Token::Invalid;
                }
                if !s.peek().fixed(2) || !is_minute(s.peek().number()) {
                    return Token::Invalid;
                }
                tz.minute = s.next().number();
            }
        }
        if s.peek() != Token::End {
            return Token::Invalid;
        }
    }
    if tz.is_empty() && clock.is_empty() {
        tz.set(0);
    }
    day.iso = true;
    Token::End
}

/// The fields V8's parser reads from `input`, or `None` when it rejects it.
fn fields(input: &str) -> Option<([i64; 3], [i64; 4], Option<i64>)> {
    let mut s = Scanner::new(input);
    let mut day = Day::default();
    let mut clock = Clock {
        comp: [0; 4],
        index: 0,
        hour_offset: None,
    };
    let mut tz = Zone {
        sign: None,
        hour: NONE,
        minute: NONE,
    };
    let first = es5(&mut s, &mut day, &mut clock, &mut tz);
    if first == Token::Invalid {
        return None;
    }
    let mut has_read_number = day.index > 0;
    let mut token = first;
    while token != Token::End {
        match token {
            Token::Number { value: n, .. } => {
                has_read_number = true;
                if s.skip_symbol(b':') {
                    if s.skip_symbol(b':') {
                        if !clock.is_empty() {
                            return None;
                        }
                        clock.add(n);
                        clock.add(0);
                    } else {
                        if !clock.add(n) {
                            return None;
                        }
                        if s.peek().is_symbol(b'.') {
                            s.next();
                        }
                    }
                } else if s.skip_symbol(b'.') && clock.is_expecting(n) {
                    // V8 skips the `.` even when the clock does not expect the number.
                    clock.add(n);
                    if !s.peek().is_number() {
                        return None;
                    }
                    let ms = milliseconds(s.next());
                    clock.add_final(ms);
                } else if tz.is_expecting(n) {
                    tz.minute = n;
                } else if clock.is_expecting(n) {
                    clock.add_final(n);
                    let peek = s.peek();
                    if !(peek == Token::End
                        || peek == Token::WhiteSpace
                        || peek.is_keyword_z()
                        || peek.is_sign())
                    {
                        return None;
                    }
                } else {
                    if !day.add(n) {
                        return None;
                    }
                    s.skip_symbol(b'-');
                }
            }
            Token::Keyword { kw, value, .. } => {
                if kw == Kw::AmPm && !clock.is_empty() {
                    clock.hour_offset = Some(value);
                } else if kw == Kw::MonthName {
                    day.named_month = Some(value);
                    s.skip_symbol(b'-');
                } else if kw == Kw::TimeZoneName && has_read_number {
                    tz.set(value);
                } else {
                    if has_read_number {
                        return None;
                    }
                    if s.peek().is_number() {
                        return None;
                    }
                }
            }
            t if t.is_sign() && (tz.is_utc() || !clock.is_empty()) => {
                tz.set_sign(if t.is_symbol(b'+') { 1 } else { -1 });
                let mut n = 0;
                let mut length = 0;
                if let Token::Number { value, length: l } = s.peek() {
                    s.next();
                    n = value;
                    length = l;
                }
                has_read_number = true;
                if s.peek().is_symbol(b':') {
                    tz.hour = n;
                    tz.minute = NONE;
                } else if length == 1 || length == 2 {
                    tz.hour = n;
                    tz.minute = 0;
                } else if length == 3 || length == 4 {
                    tz.hour = n / 100;
                    tz.minute = n % 100;
                } else {
                    return None;
                }
            }
            t if (t.is_sign() || t.is_symbol(b')')) && has_read_number => return None,
            _ => {}
        }
        token = s.next();
    }
    let d = day.write()?;
    let c = clock.write()?;
    let z = tz.write().ok()?;
    Some(([d.0, d.1, d.2], c, z))
}

/// `new Date(input).getTime()` in Node.js, the local time zone being UTC: `NaN` when V8
/// rejects the text.
pub fn parse(input: &str) -> Time {
    let Some((d, c, offset)) = fields(input) else {
        return f64::NAN;
    };
    let f = |v: i64| v as f64;
    let day = time::make_day(f(d[0]), f(d[1]), f(d[2]));
    let t = time::make_time(f(c[0]), f(c[1]), f(c[2]), f(c[3]));
    let mut date = time::make_date(day, t);
    const MAX: f64 = 8.64e15;
    match offset {
        None => {
            if !(-MAX - 864e6..=MAX + 864e6).contains(&date) {
                return f64::NAN;
            }
        }
        Some(o) => {
            date -= f(o) * 1000.0;
            if !(-MAX..=MAX).contains(&date) {
                return f64::NAN;
            }
        }
    }
    time::time_clip(date)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(y: f64, m: f64, d: f64, h: f64, mi: f64) -> Time {
        time::utc(y, m, d, h, mi, 0.0, 0.0)
    }

    #[test]
    fn reads_iso_and_legacy_dates() {
        assert_eq!(parse("2024-01-05"), at(2024.0, 0.0, 5.0, 0.0, 0.0));
        assert_eq!(parse("2024-01-05T10:30"), at(2024.0, 0.0, 5.0, 10.0, 30.0));
        assert_eq!(parse("2024-01-05 10:30"), at(2024.0, 0.0, 5.0, 10.0, 30.0));
        assert_eq!(
            parse("2024-01-05T10:30+01:00"),
            at(2024.0, 0.0, 5.0, 9.0, 30.0)
        );
        assert_eq!(parse("Jan 5, 2024"), at(2024.0, 0.0, 5.0, 0.0, 0.0));
        assert_eq!(parse("5 January 2024"), at(2024.0, 0.0, 5.0, 0.0, 0.0));
        assert_eq!(parse("Jan 5"), at(2001.0, 0.0, 5.0, 0.0, 0.0));
        assert_eq!(parse("5/6"), at(2001.0, 4.0, 6.0, 0.0, 0.0));
        assert_eq!(parse("2024/1/5 3:04 pm"), at(2024.0, 0.0, 5.0, 15.0, 4.0));
        assert!(parse("tomorrow").is_nan());
        assert!(parse("2024-13-01").is_nan());
        assert!(parse("").is_nan());
    }
}
