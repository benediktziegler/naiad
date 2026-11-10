// The box measurer follows naiad's fixture generator
// (`conformance/experimental/tools/geometry/swimlane.mjs` and `block.mjs`), which stands in for
// a browser's `getBBox` the way v12's renderer reads it; taken from `naiad-usecase`.

//! The drawing, as v12's renderer builds it in the DOM: groups with their `translate`s and the
//! shapes and labels in them. The layout sizes nodes and the view box by the boxes of what it
//! draws, as v12 does with `getBBox`; the renderer writes the same tree as SVG.

use naiad_core::text::LabelBox;

/// A label's `<foreignObject>`: its HTML and its box.
#[derive(Debug, Clone, PartialEq)]
pub struct Text {
    /// What the label's `<span>` holds.
    pub html: String,
    /// Its lines and size.
    pub label: LabelBox,
}

/// What an element draws.
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// A group.
    G,
    /// A rectangle.
    Rect {
        /// Left.
        x: f64,
        /// Top.
        y: f64,
        /// Width.
        w: f64,
        /// Height.
        h: f64,
    },
    /// An ellipse.
    Ellipse {
        /// Centre.
        cx: f64,
        /// Centre.
        cy: f64,
        /// Radius.
        rx: f64,
        /// Radius.
        ry: f64,
    },
    /// A circle.
    Circle {
        /// Centre.
        cx: f64,
        /// Centre.
        cy: f64,
        /// Radius.
        r: f64,
    },
    /// A path.
    Path(String),
    /// A polygon (or polyline): its points.
    Polygon(Vec<(f64, f64)>),
    /// A line.
    Line {
        /// Start.
        x1: f64,
        /// Start.
        y1: f64,
        /// End.
        x2: f64,
        /// End.
        y2: f64,
    },
    /// A label at (0, 0).
    Text(Box<Text>),
    /// An icon (v12's unknown icon) drawn into a box of `size` but measured as v12's DOM
    /// stand-in measures it, 80 by 80.
    Icon,
    /// An element the DOM stand-in has no box for (an `<image>`, a `<text>`): its tag and
    /// its text.
    Unmeasured {
        /// The tag.
        tag: &'static str,
        /// Its text content.
        text: String,
    },
}

/// An element of the drawing.
#[derive(Debug, Clone, PartialEq)]
pub struct El {
    /// What it draws.
    pub kind: Kind,
    /// Its classes.
    pub class: String,
    /// Its `translate`.
    pub at: Option<(f64, f64)>,
    /// Its other attributes.
    pub attrs: Vec<(&'static str, String)>,
    /// Its children.
    pub children: Vec<El>,
}

impl El {
    /// An element.
    pub fn new(kind: Kind, class: impl Into<String>) -> Self {
        Self {
            kind,
            class: class.into(),
            at: None,
            attrs: Vec::new(),
            children: Vec::new(),
        }
    }

    /// A group.
    pub fn g(class: impl Into<String>) -> Self {
        Self::new(Kind::G, class)
    }

    /// With an attribute.
    pub fn attr(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.set(name, value);
        self
    }

    /// Sets an attribute.
    pub fn set(&mut self, name: &'static str, value: impl Into<String>) {
        let value = value.into();
        if let Some(a) = self.attrs.iter_mut().find(|a| a.0 == name) {
            a.1 = value;
        } else {
            self.attrs.push((name, value));
        }
    }

    /// An attribute.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|a| a.0 == name)
            .map(|a| a.1.as_str())
    }

    /// Whether `class` is one of its classes.
    pub fn has_class(&self, class: &str) -> bool {
        self.class.split_ascii_whitespace().any(|c| c == class)
    }

    /// `getBBox`: the union of what it and its children draw, through the children's
    /// `translate`s, as `[x0, y0, x1, y1]`.
    pub fn bbox(&self) -> Option<[f64; 4]> {
        match &self.kind {
            // `parseFloat(…) || 0`: NaN reads as 0.
            Kind::Rect { x, y, w, h } => {
                let (x, y, w, h) = (z(*x), z(*y), z(*w), z(*h));
                (w != 0.0 || h != 0.0).then_some([x, y, x + w, y + h])
            }
            Kind::Text(t) => (t.label.width != 0.0 || t.label.height != 0.0).then_some([
                0.0,
                0.0,
                t.label.width,
                t.label.height,
            ]),
            Kind::Ellipse { cx, cy, rx, ry } => {
                let (cx, cy, rx, ry) = (z(*cx), z(*cy), z(*rx), z(*ry));
                Some([cx - rx, cy - ry, cx + rx, cy + ry])
            }
            Kind::Circle { cx, cy, r } => {
                let (cx, cy, r) = (z(*cx), z(*cy), z(*r));
                Some([cx - r, cy - r, cx + r, cy + r])
            }
            Kind::Unmeasured { .. } => None,
            Kind::Path(d) => path_box(d),
            Kind::Polygon(p) => p.first().map(|_| {
                p.iter().fold(
                    [
                        f64::INFINITY,
                        f64::INFINITY,
                        f64::NEG_INFINITY,
                        f64::NEG_INFINITY,
                    ],
                    |b, &(x, y)| {
                        [
                            naiad_core::jsnum::min(b[0], x),
                            naiad_core::jsnum::min(b[1], y),
                            naiad_core::jsnum::max(b[2], x),
                            naiad_core::jsnum::max(b[3], y),
                        ]
                    },
                )
            }),
            Kind::Line { x1, y1, x2, y2 } => Some([
                naiad_core::jsnum::min(*x1, *x2),
                naiad_core::jsnum::min(*y1, *y2),
                naiad_core::jsnum::max(*x1, *x2),
                naiad_core::jsnum::max(*y1, *y2),
            ]),
            Kind::Icon => Some([0.0, 0.0, 80.0, 80.0]),
            Kind::G => {
                let mut acc: Option<[f64; 4]> = None;
                for c in &self.children {
                    // Scaled to nothing (a step's parked dot and highlight).
                    if c.get("parked").is_some() {
                        continue;
                    }
                    let Some(mut b) = c.bbox() else { continue };
                    if let Some((tx, ty)) = c.at {
                        b = [b[0] + tx, b[1] + ty, b[2] + tx, b[3] + ty];
                    }
                    acc = Some(match acc {
                        None => b,
                        Some(a) => [
                            naiad_core::jsnum::min(a[0], b[0]),
                            naiad_core::jsnum::min(a[1], b[1]),
                            naiad_core::jsnum::max(a[2], b[2]),
                            naiad_core::jsnum::max(a[3], b[3]),
                        ],
                    });
                }
                acc
            }
        }
    }

    /// `getBBox` as v12 reads it: `{x, y, width, height}`, zeros for nothing drawn.
    pub fn bbox_size(&self) -> (f64, f64, f64, f64) {
        let b = self.bbox().unwrap_or([0.0; 4]);
        (b[0], b[1], b[2] - b[0], b[3] - b[1])
    }
}

/// A browser's `getTotalLength` for the absolute `M`, `L`, `H`, `V`, `C`, `Q`, `A` and `Z`
/// commands edges draw with (curves measured numerically).
pub fn path_length(d: &str) -> f64 {
    let toks = tokens(d);
    let mut i = 0;
    let n = |i: &mut usize| {
        let v = match toks.get(*i) {
            Some(Tok::Num(v)) => *v,
            _ => f64::NAN,
        };
        *i += 1;
        v
    };
    // 8-point Gauss-Legendre on [0, 1].
    const G: [(f64, f64); 8] = [
        (0.019_855_071_751_231_9, 0.050_614_268_145_188_1),
        (0.101_666_761_293_186_6, 0.111_190_517_226_687_2),
        (0.237_233_795_041_835_5, 0.156_853_322_938_943_6),
        (0.408_282_678_752_175_1, 0.181_341_891_689_181),
        (0.591_717_321_247_825, 0.181_341_891_689_181),
        (0.762_766_204_958_164_5, 0.156_853_322_938_943_6),
        (0.898_333_238_706_813_4, 0.111_190_517_226_687_2),
        (0.980_144_928_248_768_1, 0.050_614_268_145_188_1),
    ];
    let integrate = |speed: &dyn Fn(f64) -> f64| G.iter().map(|&(t, w)| w * speed(t)).sum::<f64>();
    let (mut x, mut y, mut sx, mut sy) = (0.0, 0.0, 0.0, 0.0);
    let mut total = 0.0;
    let mut cmd = ' ';
    while i < toks.len() {
        if let Tok::Cmd(c) = toks[i] {
            cmd = c;
            i += 1;
        }
        match cmd {
            'M' => {
                (x, y) = (n(&mut i), n(&mut i));
                (sx, sy) = (x, y);
                cmd = 'L';
            }
            'L' => {
                let (ex, ey) = (n(&mut i), n(&mut i));
                total += (ex - x).hypot(ey - y);
                (x, y) = (ex, ey);
            }
            'H' => {
                let ex = n(&mut i);
                total += (ex - x).abs();
                x = ex;
            }
            'V' => {
                let ey = n(&mut i);
                total += (ey - y).abs();
                y = ey;
            }
            'Q' => {
                let (x1, y1, ex, ey) = (n(&mut i), n(&mut i), n(&mut i), n(&mut i));
                let (x0, y0) = (x, y);
                total += integrate(&|t| {
                    let dx = 2.0 * (1.0 - t) * (x1 - x0) + 2.0 * t * (ex - x1);
                    let dy = 2.0 * (1.0 - t) * (y1 - y0) + 2.0 * t * (ey - y1);
                    dx.hypot(dy)
                });
                (x, y) = (ex, ey);
            }
            'C' => {
                let (x1, y1, x2, y2) = (n(&mut i), n(&mut i), n(&mut i), n(&mut i));
                let (ex, ey) = (n(&mut i), n(&mut i));
                let (x0, y0) = (x, y);
                total += integrate(&|t| {
                    let u = 1.0 - t;
                    let dx =
                        3.0 * u * u * (x1 - x0) + 6.0 * u * t * (x2 - x1) + 3.0 * t * t * (ex - x2);
                    let dy =
                        3.0 * u * u * (y1 - y0) + 6.0 * u * t * (y2 - y1) + 3.0 * t * t * (ey - y2);
                    dx.hypot(dy)
                });
                (x, y) = (ex, ey);
            }
            'A' => {
                // Circular arcs (the line hops): the shorter arc through the chord.
                let (rx, _ry) = (n(&mut i), n(&mut i));
                let (_rot, large, _sweep) = (n(&mut i), n(&mut i), n(&mut i));
                let (ex, ey) = (n(&mut i), n(&mut i));
                let chord = (ex - x).hypot(ey - y);
                let r = rx.abs().max(chord / 2.0);
                let mut angle = 2.0 * (chord / (2.0 * r)).min(1.0).asin();
                if large != 0.0 {
                    angle = 2.0 * std::f64::consts::PI - angle;
                }
                total += if r > 0.0 { r * angle } else { 0.0 };
                (x, y) = (ex, ey);
            }
            'Z' | 'z' => {
                total += (sx - x).hypot(sy - y);
                (x, y) = (sx, sy);
                cmd = ' ';
            }
            _ => i += 1,
        }
    }
    if total.is_finite() { total } else { 0.0 }
}

/// `v || 0`.
fn z(v: f64) -> f64 {
    if v.is_nan() { 0.0 } else { v }
}

enum Tok {
    Cmd(char),
    Num(f64),
}

/// `d.match(/[a-zA-Z]|-?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?/g)`.
fn tokens(d: &str) -> Vec<Tok> {
    let b = d.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let digits = |k: &mut usize| {
        let s = *k;
        while *k < b.len() && b[*k].is_ascii_digit() {
            *k += 1;
        }
        *k > s
    };
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_alphabetic() {
            out.push(Tok::Cmd(c as char));
            i += 1;
            continue;
        }
        let start = i;
        let mut j = i;
        if b[j] == b'-' {
            j += 1;
        }
        let ok = if j < b.len() && b[j].is_ascii_digit() {
            digits(&mut j);
            if j < b.len() && b[j] == b'.' {
                j += 1;
                digits(&mut j);
            }
            true
        } else if j + 1 < b.len() && b[j] == b'.' && b[j + 1].is_ascii_digit() {
            j += 1;
            digits(&mut j);
            true
        } else {
            false
        };
        if !ok {
            i += 1;
            continue;
        }
        if j < b.len() && b[j] == b'e' {
            let mut k = j + 1;
            if k < b.len() && (b[k] == b'-' || b[k] == b'+') {
                k += 1;
            }
            if digits(&mut k) {
                j = k;
            }
        }
        out.push(Tok::Num(d[start..j].parse().unwrap_or(f64::NAN)));
        i = j;
    }
    out
}

/// `extend`: comparisons, so NaN changes nothing.
fn extend(b: &mut [f64; 4], x: f64, y: f64) {
    if x < b[0] {
        b[0] = x;
    }
    if y < b[1] {
        b[1] = y;
    }
    if x > b[2] {
        b[2] = x;
    }
    if y > b[3] {
        b[3] = y;
    }
}

/// `pathBox` (`tools/geometry/block.mjs`): the box of a path, Bézier extremes and arcs
/// included.
pub fn path_box(d: &str) -> Option<[f64; 4]> {
    let toks = tokens(d);
    let mut b = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    let mut i = 0;
    let mut cmd = ' ';
    let (mut x, mut y, mut sx, mut sy) = (0.0, 0.0, 0.0, 0.0);
    // `Number(toks[i++])`: a command reads as NaN, past the end as NaN.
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
        }
        let rel = cmd == cmd.to_ascii_lowercase();
        let (ox, oy) = if rel { (x, y) } else { (0.0, 0.0) };
        match cmd.to_ascii_uppercase() {
            'M' => {
                x = ox + n(&mut i);
                y = oy + n(&mut i);
                (sx, sy) = (x, y);
                extend(&mut b, x, y);
                cmd = if rel { 'l' } else { 'L' };
            }
            'L' => {
                x = ox + n(&mut i);
                y = oy + n(&mut i);
                extend(&mut b, x, y);
            }
            'H' => {
                x = ox + n(&mut i);
                extend(&mut b, x, y);
            }
            'V' => {
                y = oy + n(&mut i);
                extend(&mut b, x, y);
            }
            'C' => {
                let x1 = ox + n(&mut i);
                let y1 = oy + n(&mut i);
                let x2 = ox + n(&mut i);
                let y2 = oy + n(&mut i);
                let ex = ox + n(&mut i);
                let ey = oy + n(&mut i);
                for v in cubic_extremes(x, x1, x2, ex) {
                    extend(&mut b, v, y);
                }
                for v in cubic_extremes(y, y1, y2, ey) {
                    extend(&mut b, x, v);
                }
                x = ex;
                y = ey;
                extend(&mut b, x, y);
            }
            'Q' => {
                let x1 = ox + n(&mut i);
                let y1 = oy + n(&mut i);
                let ex = ox + n(&mut i);
                let ey = oy + n(&mut i);
                if let Some(v) = quad_extreme(x, x1, ex) {
                    extend(&mut b, v, y);
                }
                if let Some(v) = quad_extreme(y, y1, ey) {
                    extend(&mut b, x, v);
                }
                x = ex;
                y = ey;
                extend(&mut b, x, y);
            }
            'A' => {
                let rx = n(&mut i);
                let ry = n(&mut i);
                n(&mut i);
                // `n() !== 0`: NaN is true.
                let large = n(&mut i) != 0.0;
                let sweep = n(&mut i) != 0.0;
                let ex = ox + n(&mut i);
                let ey = oy + n(&mut i);
                arc_box(&mut b, (x, y), rx, ry, large, sweep, (ex, ey));
                x = ex;
                y = ey;
            }
            'Z' => {
                x = sx;
                y = sy;
            }
            _ => {
                i += 1;
            }
        }
    }
    (b[0] != f64::INFINITY).then_some(b)
}

/// `arcBox`: an arc's ends and the ellipse's extremes its sweep passes (x-axis rotation 0).
fn arc_box(
    b: &mut [f64; 4],
    (x1, y1): (f64, f64),
    rx: f64,
    ry: f64,
    large: bool,
    sweep: bool,
    (x2, y2): (f64, f64),
) {
    use std::f64::consts::PI;
    extend(b, x2, y2);
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx == 0.0 || ry == 0.0 || (x1 == x2 && y1 == y2) {
        return;
    }
    let dx = (x1 - x2) / 2.0;
    let dy = (y1 - y2) / 2.0;
    let lambda = (dx * dx) / (rx * rx) + (dy * dy) / (ry * ry);
    if lambda > 1.0 {
        rx *= lambda.sqrt();
        ry *= lambda.sqrt();
    }
    let num2 = rx * rx * ry * ry - rx * rx * dy * dy - ry * ry * dx * dx;
    let den = rx * rx * dy * dy + ry * ry * dx * dx;
    let mut k = naiad_core::jsnum::max(0.0, num2 / den).sqrt();
    if large == sweep {
        k = -k;
    }
    let cxp = (k * rx * dy) / ry;
    let cyp = (-k * ry * dx) / rx;
    let cx = cxp + (x1 + x2) / 2.0;
    let cy = cyp + (y1 + y2) / 2.0;
    let t1 = ((dy - cyp) / ry).atan2((dx - cxp) / rx);
    let mut dt = ((-dy - cyp) / ry).atan2((-dx - cxp) / rx) - t1;
    if sweep && dt < 0.0 {
        dt += 2.0 * PI;
    }
    if !sweep && dt > 0.0 {
        dt -= 2.0 * PI;
    }
    for q in -4..=4 {
        let a = (f64::from(q) * PI) / 2.0;
        let rel = if dt > 0.0 { a - t1 } else { t1 - a };
        if rel > 0.0 && rel < dt.abs() {
            extend(b, cx + rx * a.cos(), cy + ry * a.sin());
        }
    }
}

/// `quadExtreme`: the extreme of one coordinate of a quadratic Bézier inside it.
fn quad_extreme(p0: f64, p1: f64, p2: f64) -> Option<f64> {
    let den = p0 - 2.0 * p1 + p2;
    if den.abs() < 1e-12 {
        return None;
    }
    let t = (p0 - p1) / den;
    if !(t > 0.0 && t < 1.0) {
        return None;
    }
    let u = 1.0 - t;
    Some(u * u * p0 + 2.0 * u * t * p1 + t * t * p2)
}

/// `cubicExtremes`: the extremes of one coordinate of a cubic Bézier inside it.
fn cubic_extremes(p0: f64, p1: f64, p2: f64, p3: f64) -> Vec<f64> {
    let a = -p0 + 3.0 * p1 - 3.0 * p2 + p3;
    let b = 2.0 * (p0 - 2.0 * p1 + p2);
    let c = p1 - p0;
    let at = |t: f64| {
        let u = 1.0 - t;
        u * u * u * p0 + 3.0 * u * u * t * p1 + 3.0 * u * t * t * p2 + t * t * t * p3
    };
    let mut roots = Vec::new();
    if a.abs() < 1e-12 {
        if b.abs() > 1e-12 {
            roots.push(-c / b);
        }
    } else {
        let d = b * b - 4.0 * a * c;
        if d >= 0.0 {
            let s = d.sqrt();
            roots.push((-b + s) / (2.0 * a));
            roots.push((-b - s) / (2.0 * a));
        }
    }
    roots
        .into_iter()
        .filter(|&t| t > 0.0 && t < 1.0)
        .map(at)
        .collect()
}
