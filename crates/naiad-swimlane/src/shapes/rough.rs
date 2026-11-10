// Ported from roughjs 4.6.6 (`bin/renderer.js`, `bin/generator.js`) and path-data-parser 0.1.0
// (`lib/parser.js`, `lib/absolutize.js`, `lib/normalize.js`), as far as v12's shapes call them
// at roughness 0. roughjs: Copyright (c) 2019 Preet Shihn; path-data-parser: Copyright (c) 2020
// Preet Shihn. MIT License (see THIRD_PARTY_NOTICES).

//! The outlines roughjs draws at roughness 0, the roughness v12 gives every look but
//! `handDrawn`. At roughness 0 roughjs keeps each line on its segment and each curve on its
//! control points, so an outline is the path it follows, with its arcs and quadratic curves
//! turned into cubic ones as roughjs turns them, and its ellipses into roughjs' cubic
//! approximations (which bulge slightly past the ellipse). The paths here draw each segment
//! on its own (`M` before each), as roughjs does, so a lone `M` draws nothing.

use naiad_core::jsnum::to_string as num;

/// A path's segments: its command and numbers.
type Segment = (char, Vec<f64>);

/// `PARAMS`: how many numbers each command takes.
fn params(c: char) -> Option<usize> {
    Some(match c.to_ascii_uppercase() {
        'A' => 7,
        'C' => 6,
        'H' | 'V' => 1,
        'L' | 'M' | 'T' => 2,
        'Q' | 'S' => 4,
        'Z' => 0,
        _ => return None,
    })
}

enum Tok {
    Cmd(char),
    Num(f64),
}

/// `tokenize`: `None` where path-data-parser gives up (it returns no tokens).
fn tokenize(d: &str) -> Option<Vec<Tok>> {
    let b = d.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if matches!(c, b' ' | b'\t' | b'\r' | b'\n' | b',') {
            i += 1;
        } else if params(c as char).is_some() {
            out.push(Tok::Cmd(c as char));
            i += 1;
        } else {
            // `[-+]?[0-9]+(\.[0-9]*)?|[-+]?\.[0-9]+`, then `([eE][-+]?[0-9]+)?`.
            let start = i;
            let mut j = i;
            if j < b.len() && (b[j] == b'-' || b[j] == b'+') {
                j += 1;
            }
            let int = j;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            if j > int {
                if j < b.len() && b[j] == b'.' {
                    j += 1;
                    while j < b.len() && b[j].is_ascii_digit() {
                        j += 1;
                    }
                }
            } else if j < b.len() && b[j] == b'.' && j + 1 < b.len() && b[j + 1].is_ascii_digit() {
                j += 1;
                while j < b.len() && b[j].is_ascii_digit() {
                    j += 1;
                }
            } else {
                return None;
            }
            if j < b.len() && (b[j] == b'e' || b[j] == b'E') {
                let mut k = j + 1;
                if k < b.len() && (b[k] == b'-' || b[k] == b'+') {
                    k += 1;
                }
                let digits = k;
                while k < b.len() && b[k].is_ascii_digit() {
                    k += 1;
                }
                if k > digits {
                    j = k;
                }
            }
            out.push(Tok::Num(d[start..j].parse().unwrap_or(f64::NAN)));
            i = j;
        }
    }
    Some(out)
}

/// `parsePath`: `None` where path-data-parser throws (or finds no tokens, where roughjs then
/// throws reading them).
fn parse(d: &str) -> Option<Vec<Segment>> {
    let toks = tokenize(d)?;
    if toks.is_empty() {
        // An empty token list has no end token: roughjs throws reading it.
        return if d.is_empty() { Some(Vec::new()) } else { None };
    }
    let mut out = Vec::new();
    let mut mode: Option<char> = None;
    let mut i = 0;
    while i < toks.len() {
        let count;
        match (mode, &toks[i]) {
            (None, Tok::Cmd(c)) if *c == 'M' || *c == 'm' => {
                i += 1;
                count = 2;
                mode = Some(*c);
            }
            (None, _) => return parse(&format!("M0,0{d}")),
            (Some(m), Tok::Num(_)) => count = params(m)?,
            (Some(_), Tok::Cmd(c)) => {
                i += 1;
                count = params(*c)?;
                mode = Some(*c);
            }
        }
        // `index + paramsCount < tokens.length`, where the tokens end with an end token.
        if i + count > toks.len() {
            return None;
        }
        let mut data = Vec::with_capacity(count);
        for t in &toks[i..i + count] {
            match t {
                Tok::Num(v) => data.push(*v),
                Tok::Cmd(_) => return None,
            }
        }
        let m = mode?;
        out.push((m, data));
        i += count;
        if m == 'M' {
            mode = Some('L');
        } else if m == 'm' {
            mode = Some('l');
        }
    }
    Some(out)
}

/// `absolutize`.
fn absolutize(segments: Vec<Segment>) -> Vec<Segment> {
    let (mut cx, mut cy, mut sx, mut sy) = (0.0, 0.0, 0.0, 0.0);
    let mut out = Vec::new();
    for (key, data) in segments {
        let rel = |d: &[f64], cx: f64, cy: f64| -> Vec<f64> {
            d.iter()
                .enumerate()
                .map(|(i, v)| if i % 2 == 1 { v + cy } else { v + cx })
                .collect()
        };
        match key {
            'M' => {
                (cx, cy) = (data[0], data[1]);
                (sx, sy) = (cx, cy);
                out.push(('M', data));
            }
            'm' => {
                cx += data[0];
                cy += data[1];
                (sx, sy) = (cx, cy);
                out.push(('M', vec![cx, cy]));
            }
            'L' => {
                (cx, cy) = (data[0], data[1]);
                out.push(('L', data));
            }
            'l' => {
                cx += data[0];
                cy += data[1];
                out.push(('L', vec![cx, cy]));
            }
            'C' => {
                (cx, cy) = (data[4], data[5]);
                out.push(('C', data));
            }
            'c' => {
                let d = rel(&data, cx, cy);
                (cx, cy) = (d[4], d[5]);
                out.push(('C', d));
            }
            'Q' => {
                (cx, cy) = (data[2], data[3]);
                out.push(('Q', data));
            }
            'q' => {
                let d = rel(&data, cx, cy);
                (cx, cy) = (d[2], d[3]);
                out.push(('Q', d));
            }
            'A' => {
                (cx, cy) = (data[5], data[6]);
                out.push(('A', data));
            }
            'a' => {
                cx += data[5];
                cy += data[6];
                out.push((
                    'A',
                    vec![data[0], data[1], data[2], data[3], data[4], cx, cy],
                ));
            }
            'H' => {
                cx = data[0];
                out.push(('H', data));
            }
            'h' => {
                cx += data[0];
                out.push(('H', vec![cx]));
            }
            'V' => {
                cy = data[0];
                out.push(('V', data));
            }
            'v' => {
                cy += data[0];
                out.push(('V', vec![cy]));
            }
            'S' => {
                (cx, cy) = (data[2], data[3]);
                out.push(('S', data));
            }
            's' => {
                let d = rel(&data, cx, cy);
                (cx, cy) = (d[2], d[3]);
                out.push(('S', d));
            }
            'T' => {
                (cx, cy) = (data[0], data[1]);
                out.push(('T', data));
            }
            't' => {
                cx += data[0];
                cy += data[1];
                out.push(('T', vec![cx, cy]));
            }
            _ => {
                (cx, cy) = (sx, sy);
                out.push(('Z', Vec::new()));
            }
        }
    }
    out
}

fn rotate(x: f64, y: f64, a: f64) -> (f64, f64) {
    (x * a.cos() - y * a.sin(), x * a.sin() + y * a.cos())
}

/// `parseFloat(v.toFixed(9))`.
fn fixed9(v: f64) -> f64 {
    if !v.is_finite() {
        return v;
    }
    // Rust rounds the exact binary value as `toFixed` does, and no double is a tie at nine
    // decimals.
    if v.abs() >= 1e21 {
        return v;
    }
    format!("{v:.9}").parse().unwrap_or(v)
}

/// `arcToCubicCurves`.
#[allow(clippy::too_many_arguments, clippy::many_single_char_names)]
fn arc_to_cubic(
    mut x1: f64,
    mut y1: f64,
    mut x2: f64,
    mut y2: f64,
    mut r1: f64,
    mut r2: f64,
    angle: f64,
    large: bool,
    sweep: bool,
    recursive: Option<[f64; 4]>,
    depth: usize,
) -> Vec<[f64; 2]> {
    let rad = std::f64::consts::PI * angle / 180.0;
    let (mut f1, mut f2, cx, cy);
    let mut params = Vec::new();
    if let Some([a, b, c, d]) = recursive {
        (f1, f2, cx, cy) = (a, b, c, d);
    } else {
        (x1, y1) = rotate(x1, y1, -rad);
        (x2, y2) = rotate(x2, y2, -rad);
        let x = (x1 - x2) / 2.0;
        let y = (y1 - y2) / 2.0;
        let mut h = (x * x) / (r1 * r1) + (y * y) / (r2 * r2);
        if h > 1.0 {
            h = h.sqrt();
            r1 *= h;
            r2 *= h;
        }
        let sign = if large == sweep { -1.0 } else { 1.0 };
        let (r1p, r2p) = (r1 * r1, r2 * r2);
        let left = r1p * r2p - r1p * y * y - r2p * x * x;
        let right = r1p * y * y + r2p * x * x;
        let k = sign * (left / right).abs().sqrt();
        cx = k * r1 * y / r2 + (x1 + x2) / 2.0;
        cy = k * -r2 * x / r1 + (y1 + y2) / 2.0;
        f1 = fixed9((y1 - cy) / r2).asin();
        f2 = fixed9((y2 - cy) / r2).asin();
        let pi = std::f64::consts::PI;
        if x1 < cx {
            f1 = pi - f1;
        }
        if x2 < cx {
            f2 = pi - f2;
        }
        if f1 < 0.0 {
            f1 += pi * 2.0;
        }
        if f2 < 0.0 {
            f2 += pi * 2.0;
        }
        if sweep && f1 > f2 {
            f1 -= pi * 2.0;
        }
        if !sweep && f2 > f1 {
            f2 -= pi * 2.0;
        }
    }
    let max = std::f64::consts::PI * 120.0 / 180.0;
    // NaN angles would recurse forever; JavaScript compares them false and stops.
    if (f2 - f1).abs() > max && depth < 64 {
        let (f2old, x2old, y2old) = (f2, x2, y2);
        f2 = if sweep && f2 > f1 { f1 + max } else { f1 - max };
        x2 = cx + r1 * f2.cos();
        y2 = cy + r2 * f2.sin();
        params = arc_to_cubic(
            x2,
            y2,
            x2old,
            y2old,
            r1,
            r2,
            angle,
            false,
            sweep,
            Some([f2, f2old, cx, cy]),
            depth + 1,
        );
    }
    let df = f2 - f1;
    let (c1, s1, c2, s2) = (f1.cos(), f1.sin(), f2.cos(), f2.sin());
    let t = (df / 4.0).tan();
    let hx = 4.0 / 3.0 * r1 * t;
    let hy = 4.0 / 3.0 * r2 * t;
    let m1 = [x1, y1];
    let mut m2 = [x1 + hx * s1, y1 - hy * c1];
    let m3 = [x2 + hx * s2, y2 - hy * c2];
    let m4 = [x2, y2];
    m2[0] = 2.0 * m1[0] - m2[0];
    m2[1] = 2.0 * m1[1] - m2[1];
    let mut all = vec![m2, m3, m4];
    all.extend(params);
    if recursive.is_some() {
        return all;
    }
    all.into_iter()
        .map(|[x, y]| {
            let (x, y) = rotate(x, y, rad);
            [x, y]
        })
        .collect()
}

/// `normalize`: only `M`, `L`, `C` and `Z`.
fn normalize(segments: Vec<Segment>) -> Vec<Segment> {
    let mut out = Vec::new();
    let mut last = ' ';
    let (mut cx, mut cy, mut sx, mut sy, mut lcx, mut lcy) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for (key, data) in segments {
        match key {
            'M' => {
                (cx, cy) = (data[0], data[1]);
                (sx, sy) = (cx, cy);
                out.push(('M', data));
            }
            'C' => {
                (cx, cy, lcx, lcy) = (data[4], data[5], data[2], data[3]);
                out.push(('C', data));
            }
            'L' => {
                (cx, cy) = (data[0], data[1]);
                out.push(('L', data));
            }
            'H' => {
                cx = data[0];
                out.push(('L', vec![cx, cy]));
            }
            'V' => {
                cy = data[0];
                out.push(('L', vec![cx, cy]));
            }
            'S' => {
                let (c1x, c1y) = if last == 'C' || last == 'S' {
                    (cx + (cx - lcx), cy + (cy - lcy))
                } else {
                    (cx, cy)
                };
                out.push(('C', vec![c1x, c1y, data[0], data[1], data[2], data[3]]));
                (lcx, lcy, cx, cy) = (data[0], data[1], data[2], data[3]);
            }
            'T' | 'Q' => {
                let (x1, y1, x, y) = if key == 'T' {
                    let (x1, y1) = if last == 'Q' || last == 'T' {
                        (cx + (cx - lcx), cy + (cy - lcy))
                    } else {
                        (cx, cy)
                    };
                    (x1, y1, data[0], data[1])
                } else {
                    (data[0], data[1], data[2], data[3])
                };
                out.push((
                    'C',
                    vec![
                        cx + 2.0 * (x1 - cx) / 3.0,
                        cy + 2.0 * (y1 - cy) / 3.0,
                        x + 2.0 * (x1 - x) / 3.0,
                        y + 2.0 * (y1 - y) / 3.0,
                        x,
                        y,
                    ],
                ));
                (lcx, lcy, cx, cy) = (x1, y1, x, y);
            }
            'A' => {
                let (r1, r2) = (data[0].abs(), data[1].abs());
                let (x, y) = (data[5], data[6]);
                if r1 == 0.0 || r2 == 0.0 {
                    out.push(('C', vec![cx, cy, x, y, x, y]));
                    (cx, cy) = (x, y);
                } else if cx != x || cy != y {
                    let pts = arc_to_cubic(
                        cx,
                        cy,
                        x,
                        y,
                        r1,
                        r2,
                        data[2],
                        data[3] != 0.0,
                        data[4] != 0.0,
                        None,
                        0,
                    );
                    for c in pts.chunks(3) {
                        if let [a, b, e] = c {
                            out.push(('C', vec![a[0], a[1], b[0], b[1], e[0], e[1]]));
                        }
                    }
                    (cx, cy) = (x, y);
                }
            }
            _ => {
                (cx, cy) = (sx, sy);
                out.push(('Z', Vec::new()));
            }
        }
        last = key;
    }
    out
}

/// What roughjs draws for `path(d)`: each segment as `M` and the segment. `None` where v12
/// throws on the path.
pub fn path(d: &str) -> Option<String> {
    // `d.replace(/(-\s)/g, '-')`.
    let d = d.replace('\n', " ").replace("- ", "-");
    let d = d.replace("-\t", "-").replace("-\r", "-");
    let segs = normalize(absolutize(parse(&d)?));
    let mut out = String::new();
    let (mut first, mut cur) = ((0.0, 0.0), (0.0, 0.0));
    let mv = |out: &mut String, p: (f64, f64)| {
        out.push_str(&format!("M{} {} ", num(p.0), num(p.1)));
    };
    for (key, data) in segs {
        match key {
            'M' => {
                cur = (data[0], data[1]);
                first = cur;
            }
            'L' => {
                mv(&mut out, cur);
                out.push_str(&format!("L{} {} ", num(data[0]), num(data[1])));
                cur = (data[0], data[1]);
            }
            'C' => {
                mv(&mut out, cur);
                out.push_str(&format!(
                    "C{} {}, {} {}, {} {} ",
                    num(data[0]),
                    num(data[1]),
                    num(data[2]),
                    num(data[3]),
                    num(data[4]),
                    num(data[5])
                ));
                cur = (data[4], data[5]);
            }
            _ => {
                mv(&mut out, cur);
                out.push_str(&format!("L{} {} ", num(first.0), num(first.1)));
                cur = first;
            }
        }
    }
    Some(out.trim_end().to_string())
}

/// What roughjs draws for `ellipse(x, y, width, height)` (and `circle`, with both the
/// diameter) at roughness 0: `generateEllipseParams`, `_computeEllipsePoints` (its `coreOnly`
/// branch) and `_curve`.
pub fn ellipse(x: f64, y: f64, width: f64, height: f64) -> String {
    let pi = std::f64::consts::PI;
    let (curve_step_count, _curve_fitting) = (9.0_f64, 0.95);
    let psq = (pi * 2.0 * (((width / 2.0).powi(2) + (height / 2.0).powi(2)) / 2.0).sqrt()).sqrt();
    let step_count = curve_step_count
        .max((curve_step_count / 200f64.sqrt()) * psq)
        .ceil();
    let increment = (pi * 2.0) / step_count;
    let (rx, ry) = ((width / 2.0).abs(), (height / 2.0).abs());
    let inc = increment / 4.0;
    let mut pts = vec![(x + rx * (-inc).cos(), y + ry * (-inc).sin())];
    // `for (angle = 0; angle <= 2π; angle += increment)`, bounded for non-finite sizes.
    let mut angle = 0.0;
    let mut n = 0;
    while angle <= pi * 2.0 && n < 10_000 {
        pts.push((x + rx * angle.cos(), y + ry * angle.sin()));
        angle += inc;
        n += 1;
    }
    pts.push((x + rx * 0f64.cos(), y + ry * 0f64.sin()));
    pts.push((x + rx * inc.cos(), y + ry * inc.sin()));
    curve(&pts)
}

/// `_curve(points, null, o)` with `curveTightness` 0.
fn curve(p: &[(f64, f64)]) -> String {
    let mut out = String::new();
    let len = p.len();
    if len > 3 {
        out.push_str(&format!("M{} {} ", num(p[1].0), num(p[1].1)));
        let mut i = 1;
        while i + 2 < len {
            let b1 = (
                p[i].0 + (p[i + 1].0 - p[i - 1].0) / 6.0,
                p[i].1 + (p[i + 1].1 - p[i - 1].1) / 6.0,
            );
            let b2 = (
                p[i + 1].0 + (p[i].0 - p[i + 2].0) / 6.0,
                p[i + 1].1 + (p[i].1 - p[i + 2].1) / 6.0,
            );
            out.push_str(&format!(
                "C{} {}, {} {}, {} {} ",
                num(b1.0),
                num(b1.1),
                num(b2.0),
                num(b2.1),
                num(p[i + 1].0),
                num(p[i + 1].1)
            ));
            i += 1;
        }
    }
    out.trim_end().to_string()
}

/// What roughjs draws for `polygon(points)` (and `rectangle`): its sides.
pub fn polygon(points: &[(f64, f64)]) -> String {
    let mut out = String::new();
    for (i, a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        if points.len() <= 2 && i + 1 == points.len() {
            break;
        }
        out.push_str(&format!(
            "M{} {} L{} {} ",
            num(a.0),
            num(a.1),
            num(b.0),
            num(b.1)
        ));
    }
    out.trim_end().to_string()
}

/// `rectangle(x, y, width, height)`.
pub fn rectangle(x: f64, y: f64, w: f64, h: f64) -> String {
    polygon(&[(x, y), (x + w, y), (x + w, y + h), (x, y + h)])
}

/// `line(x1, y1, x2, y2)`.
pub fn line(x1: f64, y1: f64, x2: f64, y2: f64) -> String {
    format!("M{} {} L{} {}", num(x1), num(y1), num(x2), num(y2))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::path_box;

    #[test]
    fn small_circle_bulges_like_roughjs() {
        // v12's anchor: `rc.circle(0, 0, 2)` measures 2.002 wide in v12.
        let b = path_box(&ellipse(0.0, 0.0, 2.0, 2.0)).unwrap();
        assert!(((b[2] - b[0]) - 2.002).abs() < 5e-4, "{b:?}");
    }

    #[test]
    fn bad_paths_fail_like_path_data_parser() {
        assert!(path("M0,0 L1").is_none());
        assert!(path("M0,0 LNaN,1").is_none());
        assert_eq!(path("M1,2 M3,4").as_deref(), Some(""));
    }
}
