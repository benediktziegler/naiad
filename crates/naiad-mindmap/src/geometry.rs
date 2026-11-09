// The bounding boxes v12's mindmap layout reads with `getBBox`, computed as
// `conformance/experimental/tools/geometry/mindmap.mjs` computes them for the v12 fixtures:
// the exact extent of path data (lines, quadratic and cubic curves, arcs), following SVG 1.1's
// arc implementation notes (F.6.5, F.6.6).

//! Bounding boxes of SVG geometry.

use naiad_core::jsmath;

/// An axis-aligned box: left, top, right, bottom.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BBox {
    /// Left.
    pub x0: f64,
    /// Top.
    pub y0: f64,
    /// Right.
    pub x1: f64,
    /// Bottom.
    pub y1: f64,
}

impl BBox {
    /// A box around one point.
    pub fn point(x: f64, y: f64) -> Self {
        Self {
            x0: x,
            y0: y,
            x1: x,
            y1: y,
        }
    }

    /// The box from `x`, `y` with the given size.
    pub fn rect(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self {
            x0: x,
            y0: y,
            x1: x + w,
            y1: y + h,
        }
    }

    /// The smallest box around both (JavaScript's `Math.min` and `Math.max`).
    pub fn union(self, o: Self) -> Self {
        Self {
            x0: js_min(self.x0, o.x0),
            y0: js_min(self.y0, o.y0),
            x1: js_max(self.x1, o.x1),
            y1: js_max(self.y1, o.y1),
        }
    }

    /// The box moved by `dx`, `dy`.
    pub fn translate(self, dx: f64, dy: f64) -> Self {
        Self {
            x0: self.x0 + dx,
            y0: self.y0 + dy,
            x1: self.x1 + dx,
            y1: self.y1 + dy,
        }
    }

    /// Width.
    pub fn width(&self) -> f64 {
        self.x1 - self.x0
    }

    /// Height.
    pub fn height(&self) -> f64 {
        self.y1 - self.y0
    }
}

fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

/// `a ∪ b` where either may be missing.
pub fn union(a: Option<BBox>, b: Option<BBox>) -> Option<BBox> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.union(b)),
        (a, None) => a,
        (None, b) => b,
    }
}

/// The extremes of an SVG arc from `(x1, y1)` to `(x2, y2)`.
#[allow(clippy::too_many_arguments)]
pub fn arc_box(
    x1: f64,
    y1: f64,
    rx: f64,
    ry: f64,
    deg: f64,
    large: bool,
    sweep: bool,
    x2: f64,
    y2: f64,
) -> BBox {
    let mut b = BBox::point(x1, y1).union(BBox::point(x2, y2));
    if x1 == x2 && y1 == y2 {
        return b;
    }
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx == 0.0 || ry == 0.0 {
        return b;
    }
    let phi = ((deg % 360.0) * std::f64::consts::PI) / 180.0;
    let c = jsmath::cos(phi);
    let s = jsmath::sin(phi);
    let dx = (x1 - x2) / 2.0;
    let dy = (y1 - y2) / 2.0;
    let x1p = c * dx + s * dy;
    let y1p = -s * dx + c * dy;
    let lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if lambda > 1.0 {
        let k = lambda.sqrt();
        rx *= k;
        ry *= k;
    }
    let num = rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p;
    let den = rx * rx * y1p * y1p + ry * ry * x1p * x1p;
    let q = num / den;
    let mut coef = (if q.is_nan() { f64::NAN } else { q.max(0.0) }).sqrt();
    if large == sweep {
        coef = -coef;
    }
    let cxp = (coef * rx * y1p) / ry;
    let cyp = (-coef * ry * x1p) / rx;
    let cx = c * cxp - s * cyp + (x1 + x2) / 2.0;
    let cy = s * cxp + c * cyp + (y1 + y2) / 2.0;
    let u1 = ((x1p - cxp) / rx, (y1p - cyp) / ry);
    let u2 = ((-x1p - cxp) / rx, (-y1p - cyp) / ry);
    let pseudo = |(x, y): (f64, f64)| {
        let p = y / (x.abs() + y.abs());
        if x < 0.0 {
            2.0 - p
        } else if y < 0.0 {
            4.0 + p
        } else {
            p
        }
    };
    let turn = |a: (f64, f64), b: (f64, f64)| {
        let d = pseudo(b) - pseudo(a);
        if d < 0.0 { d + 4.0 } else { d }
    };
    let (from, to) = if sweep { (u1, u2) } else { (u2, u1) };
    let span = turn(from, to);
    let lx = (rx * c * (rx * c) + ry * s * (ry * s)).sqrt();
    let ly = (rx * s * (rx * s) + ry * c * (ry * c)).sqrt();
    for u in [
        ((rx * c) / lx, (-ry * s) / lx),
        ((-rx * c) / lx, (ry * s) / lx),
        ((rx * s) / ly, (ry * c) / ly),
        ((-rx * s) / ly, (-ry * c) / ly),
    ] {
        if turn(from, u) <= span {
            let px = cx + rx * c * u.0 - ry * s * u.1;
            let py = cy + rx * s * u.0 + ry * c * u.1;
            b = b.union(BBox::point(px, py));
        }
    }
    b
}

/// The extremes of a quadratic Bézier curve.
fn quad_box(p0: (f64, f64), p1: (f64, f64), p2: (f64, f64)) -> BBox {
    let mut b = BBox::point(p0.0, p0.1).union(BBox::point(p2.0, p2.1));
    for axis in 0..2 {
        let (a, bb, c) = if axis == 0 {
            (p0.0, p1.0, p2.0)
        } else {
            (p0.1, p1.1, p2.1)
        };
        let d = a - 2.0 * bb + c;
        if d == 0.0 {
            continue;
        }
        let t = (a - bb) / d;
        if t > 0.0 && t < 1.0 {
            let mt = 1.0 - t;
            let v = mt * mt * a + 2.0 * mt * t * bb + t * t * c;
            let o = if axis == 0 {
                (p0.1, p1.1, p2.1)
            } else {
                (p0.0, p1.0, p2.0)
            };
            let w = mt * mt * o.0 + 2.0 * mt * t * o.1 + t * t * o.2;
            b = b.union(if axis == 0 {
                BBox::point(v, w)
            } else {
                BBox::point(w, v)
            });
        }
    }
    b
}

/// The extremes of a cubic Bézier curve.
pub fn cubic_box(p0: (f64, f64), p1: (f64, f64), p2: (f64, f64), p3: (f64, f64)) -> BBox {
    let mut b = BBox::point(p0.0, p0.1).union(BBox::point(p3.0, p3.1));
    let at = |t: f64| {
        let mt = 1.0 - t;
        let a = mt * mt * mt;
        let bb = 3.0 * mt * mt * t;
        let c = 3.0 * mt * t * t;
        let d = t * t * t;
        BBox::point(
            a * p0.0 + bb * p1.0 + c * p2.0 + d * p3.0,
            a * p0.1 + bb * p1.1 + c * p2.1 + d * p3.1,
        )
    };
    for k in 0..2 {
        let g = |p: (f64, f64)| if k == 0 { p.0 } else { p.1 };
        let a = -g(p0) + 3.0 * g(p1) - 3.0 * g(p2) + g(p3);
        let bb = 2.0 * (g(p0) - 2.0 * g(p1) + g(p2));
        let c = g(p1) - g(p0);
        let mut roots = Vec::new();
        if a == 0.0 {
            if bb != 0.0 {
                roots.push(-c / bb);
            }
        } else {
            let disc = bb * bb - 4.0 * a * c;
            if disc >= 0.0 {
                let q = disc.sqrt();
                roots.push((-bb + q) / (2.0 * a));
                roots.push((-bb - q) / (2.0 * a));
            }
        }
        for t in roots {
            if t > 0.0 && t < 1.0 {
                b = b.union(at(t));
            }
        }
    }
    b
}

/// A path data token: a command letter or a number.
#[derive(Debug, Clone, Copy)]
enum Tok {
    Cmd(char),
    Num(f64),
}

/// The tokens of path data, as the fixture tool's regular expression reads them.
fn tokens(d: &str) -> Vec<Tok> {
    let b = d.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_alphabetic() {
            out.push(Tok::Cmd(c as char));
            i += 1;
            continue;
        }
        let start = i;
        let mut j = i;
        if b[j] == b'-' || b[j] == b'+' {
            j += 1;
        }
        let digits_from = j;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        let int_digits = j > digits_from;
        let mut frac_digits = false;
        if j < b.len()
            && b[j] == b'.'
            && (int_digits || b.get(j + 1).is_some_and(u8::is_ascii_digit))
        {
            j += 1;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
                frac_digits = true;
            }
        }
        if !int_digits && !frac_digits {
            i = start + 1;
            continue;
        }
        if j < b.len() && (b[j] == b'e' || b[j] == b'E') {
            let mut k = j + 1;
            if k < b.len() && (b[k] == b'-' || b[k] == b'+') {
                k += 1;
            }
            if k < b.len() && b[k].is_ascii_digit() {
                while k < b.len() && b[k].is_ascii_digit() {
                    k += 1;
                }
                j = k;
            }
        }
        out.push(Tok::Num(d[start..j].parse().unwrap_or(f64::NAN)));
        i = j;
    }
    out
}

/// The extent of path data with the commands mindmap shapes and edges write (`M`, `L`, `H`,
/// `V`, `Q`, `C`, `A`, `Z`, absolute or relative). `None` for no points.
pub fn path_box(d: &str) -> Option<BBox> {
    let toks = tokens(d);
    let mut i = 0;
    let mut cmd = 'M';
    let (mut x, mut y, mut sx, mut sy) = (0.0, 0.0, 0.0, 0.0);
    let mut b: Option<BBox> = None;
    let n = |i: &mut usize| {
        let v = match toks.get(*i) {
            Some(Tok::Num(v)) => *v,
            _ => f64::NAN,
        };
        *i += 1;
        v
    };
    while i < toks.len() {
        if let Tok::Cmd(c) = toks[i] {
            cmd = c;
            i += 1;
            if c == 'Z' || c == 'z' {
                x = sx;
                y = sy;
            }
            continue;
        }
        let rel = cmd.is_ascii_lowercase();
        let (ox, oy) = if rel { (x, y) } else { (0.0, 0.0) };
        match cmd.to_ascii_uppercase() {
            'M' => {
                x = ox + n(&mut i);
                y = oy + n(&mut i);
                sx = x;
                sy = y;
                b = union(b, Some(BBox::point(x, y)));
                cmd = if rel { 'l' } else { 'L' };
            }
            'L' => {
                x = ox + n(&mut i);
                y = oy + n(&mut i);
                b = union(b, Some(BBox::point(x, y)));
            }
            'H' => {
                x = ox + n(&mut i);
                b = union(b, Some(BBox::point(x, y)));
            }
            'V' => {
                y = oy + n(&mut i);
                b = union(b, Some(BBox::point(x, y)));
            }
            'Q' => {
                let p1 = (ox + n(&mut i), oy + n(&mut i));
                let p2 = (ox + n(&mut i), oy + n(&mut i));
                b = union(b, Some(quad_box((x, y), p1, p2)));
                (x, y) = p2;
            }
            'C' => {
                let p1 = (ox + n(&mut i), oy + n(&mut i));
                let p2 = (ox + n(&mut i), oy + n(&mut i));
                let p3 = (ox + n(&mut i), oy + n(&mut i));
                b = union(b, Some(cubic_box((x, y), p1, p2, p3)));
                (x, y) = p3;
            }
            'A' => {
                let rx = n(&mut i);
                let ry = n(&mut i);
                let rot = n(&mut i);
                let large = n(&mut i) != 0.0;
                let sweep = n(&mut i) != 0.0;
                let x2 = ox + n(&mut i);
                let y2 = oy + n(&mut i);
                b = union(b, Some(arc_box(x, y, rx, ry, rot, large, sweep, x2, y2)));
                (x, y) = (x2, y2);
            }
            _ => i += 1,
        }
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes() {
        // A half circle bulging up from (0, 0) to (20, 0).
        let b = path_box("M0 0 a10,10 0 0,1 20,0").unwrap();
        assert!((b.y0 + 10.0).abs() < 1e-12 && b.y1 == 0.0 && b.x0 == 0.0 && b.x1 == 20.0);
        let b = path_box("M0,0C0,10,10,10,10,0").unwrap();
        assert!((b.y1 - 7.5).abs() < 1e-12);
        let b = path_box("M0 0 q5,5 10,0 H0 V0 Z").unwrap();
        assert!((b.y1 - 2.5).abs() < 1e-12);
        assert_eq!(path_box(""), None);
    }
}
