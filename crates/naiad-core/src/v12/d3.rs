// Ported from d3-array 3.2, `src/ticks.js` (`tickSpec`, `ticks`), d3-shape 3.2, `src/line.js`
// and `src/curve/basis.js`, and d3-path 3.1, `src/path.js` (with `digits(3)`).
// d3: Copyright 2010-2026 Mike Bostock. ISC License (see THIRD_PARTY_NOTICES).

//! The parts of d3 more than one experimental diagram uses.

use crate::jsnum::{round as js_round, to_string as js_string};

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

/// d3-path's number formatting with `digits(3)`: rounded to thousandths, as JavaScript writes
/// numbers.
pub fn path_number(v: f64) -> String {
    js_string(js_round(v * 1000.0) / 1000.0)
}

/// `d3.line().curve(d3.curveBasis)(points)`: the path, or `None` for no points.
pub fn line_basis(points: &[(f64, f64)]) -> Option<String> {
    use std::fmt::Write;
    let n = path_number;
    let mut out = String::new();
    let (mut x0, mut y0, mut x1, mut y1) = (f64::NAN, f64::NAN, f64::NAN, f64::NAN);
    let curve = |out: &mut String, x0: f64, y0: f64, x1: f64, y1: f64, x: f64, y: f64| {
        let _ = write!(
            out,
            "C{},{},{},{},{},{}",
            n((2.0 * x0 + x1) / 3.0),
            n((2.0 * y0 + y1) / 3.0),
            n((x0 + 2.0 * x1) / 3.0),
            n((y0 + 2.0 * y1) / 3.0),
            n((x0 + 4.0 * x1 + x) / 6.0),
            n((y0 + 4.0 * y1 + y) / 6.0)
        );
    };
    for (i, &(x, y)) in points.iter().enumerate() {
        match i {
            0 => {
                let _ = write!(out, "M{},{}", n(x), n(y));
            }
            1 => {}
            2 => {
                let _ = write!(
                    out,
                    "L{},{}",
                    n((5.0 * x0 + x1) / 6.0),
                    n((5.0 * y0 + y1) / 6.0)
                );
                curve(&mut out, x0, y0, x1, y1, x, y);
            }
            _ => curve(&mut out, x0, y0, x1, y1, x, y),
        }
        (x0, x1) = (x1, x);
        (y0, y1) = (y1, y);
    }
    match points.len() {
        0 => return None,
        1 => out.push('Z'),
        2 => {
            let _ = write!(out, "L{},{}", n(x1), n(y1));
        }
        _ => {
            curve(&mut out, x0, y0, x1, y1, x1, y1);
            let _ = write!(out, "L{},{}", n(x1), n(y1));
        }
    }
    Some(out)
}

#[cfg(test)]
mod line_tests {
    use super::*;

    #[test]
    fn draws_basis_curves_as_d3() {
        assert_eq!(line_basis(&[]), None);
        assert_eq!(line_basis(&[(1.0, 2.0)]).unwrap(), "M1,2Z");
        assert_eq!(line_basis(&[(0.0, 0.0), (3.0, 3.0)]).unwrap(), "M0,0L3,3");
        assert_eq!(
            line_basis(&[(82.48, 120.0), (82.48, 157.0), (82.48, 194.0)]).unwrap(),
            "M82.48,120L82.48,126.167C82.48,132.333,82.48,144.667,82.48,157C82.48,169.333,82.48,181.667,82.48,187.833L82.48,194"
        );
    }
}
