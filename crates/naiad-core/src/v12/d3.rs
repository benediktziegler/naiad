// Ported from d3-array 3.2, `src/ticks.js` (`tickSpec`, `ticks`).
// d3: Copyright 2010-2026 Mike Bostock. ISC License (see THIRD_PARTY_NOTICES).

//! The parts of d3 more than one experimental diagram uses.

use crate::jsnum::round as js_round;

/// d3-array's `tickSpec`: the first and last tick index and the increment (negative: its
/// inverse) for about `count` ticks from `start` to `stop`.
pub fn tick_spec(start: f64, stop: f64, count: f64) -> (f64, f64, f64) {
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

/// The most ticks naiad writes (d3 makes about ten).
pub const MAX_TICKS: f64 = 1000.0;

/// d3-array's `ticks(start, stop, count)`, at most [`MAX_TICKS`] of them.
pub fn ticks(start: f64, stop: f64, count: f64) -> Vec<f64> {
    if count.is_nan() || count <= 0.0 {
        return Vec::new();
    }
    if start == stop {
        return vec![start];
    }
    let reverse = stop < start;
    let (i1, i2, inc) = if reverse {
        tick_spec(stop, start, count)
    } else {
        tick_spec(start, stop, count)
    };
    if i2.is_nan() || i1.is_nan() || i2 < i1 {
        return Vec::new();
    }
    let n = (i2 - i1 + 1.0).min(MAX_TICKS) as usize;
    (0..n)
        .map(|i| {
            let i = i as f64;
            if reverse {
                if inc < 0.0 {
                    (i2 - i) / -inc
                } else {
                    (i2 - i) * inc
                }
            } else if inc < 0.0 {
                (i1 + i) / -inc
            } else {
                (i1 + i) * inc
            }
        })
        .collect()
}
