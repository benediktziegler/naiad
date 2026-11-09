// Ported from layout-base 2.0.1, `src/util/RectangleD.js`, `src/util/IGeometry.js` and
// `src/util/IMath.js`.
// layout-base: Copyright (c) 2018 - present, iVis-at-Bilkent. MIT License (see THIRD_PARTY_NOTICES).

//! Rectangles and the clipping and separation computations of the force-directed layout.

/// A rectangle by its top-left corner and size (`RectangleD`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    /// Left.
    pub x: f64,
    /// Top.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

impl Rect {
    /// `getRight`.
    pub fn right(&self) -> f64 {
        self.x + self.width
    }

    /// `getBottom`.
    pub fn bottom(&self) -> f64 {
        self.y + self.height
    }

    /// `getCenterX`.
    pub fn center_x(&self) -> f64 {
        self.x + self.width / 2.0
    }

    /// `getCenterY`.
    pub fn center_y(&self) -> f64 {
        self.y + self.height / 2.0
    }

    /// `intersects`: the rectangles touch or overlap (false when a coordinate is `NaN` only
    /// as JavaScript's comparisons make it).
    pub fn intersects(&self, a: &Rect) -> bool {
        !(self.right() < a.x || self.bottom() < a.y || a.right() < self.x || a.bottom() < self.y)
    }
}

/// `IMath.sign`.
pub fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// `IGeometry.calcSeparationAmount`: half the amount the two (intersecting) rectangles must
/// move apart, plus `buffer`, as `[x, y]` for `a`.
pub fn separation_amount(a: &Rect, b: &Rect, buffer: f64) -> [f64; 2] {
    let dir_x = if a.center_x() < b.center_x() {
        -1.0
    } else {
        1.0
    };
    let dir_y = if a.center_y() < b.center_y() {
        -1.0
    } else {
        1.0
    };
    let mut ox = js_min(a.right(), b.right()) - js_max(a.x, b.x);
    let mut oy = js_min(a.bottom(), b.bottom()) - js_max(a.y, b.y);
    if a.x <= b.x && a.right() >= b.right() {
        ox += js_min(b.x - a.x, a.right() - b.right());
    } else if b.x <= a.x && b.right() >= a.right() {
        ox += js_min(a.x - b.x, b.right() - a.right());
    }
    if a.y <= b.y && a.bottom() >= b.bottom() {
        oy += js_min(b.y - a.y, a.bottom() - b.bottom());
    } else if b.y <= a.y && b.bottom() >= a.bottom() {
        oy += js_min(a.y - b.y, b.bottom() - a.bottom());
    }
    let mut slope = ((b.center_y() - a.center_y()) / (b.center_x() - a.center_x())).abs();
    if b.center_y() == a.center_y() && b.center_x() == a.center_x() {
        slope = 1.0;
    }
    let mut move_y = slope * ox;
    let mut move_x = oy / slope;
    if ox < move_x {
        move_x = ox;
    } else {
        move_y = oy;
    }
    [
        -dir_x * (move_x / 2.0 + buffer),
        -dir_y * (move_y / 2.0 + buffer),
    ]
}

/// `Math.min`, which propagates `NaN` (Rust's `f64::min` does not).
pub fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

/// `Math.max`, which propagates `NaN`.
pub fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

fn cardinal(slope: f64, slope_prime: f64, line: u8) -> u8 {
    if slope > slope_prime {
        line
    } else {
        1 + line % 4
    }
}

/// `IGeometry.getIntersection2`: where the line between the two centres leaves `a` (`[0]`,
/// `[1]`) and `b` (`[2]`, `[3]`), and whether the rectangles intersect. Entries JavaScript
/// leaves unset are `NaN`.
pub fn clip_points(a: &Rect, b: &Rect) -> ([f64; 4], bool) {
    let mut r = [f64::NAN; 4];
    let (p1x, p1y, p2x, p2y) = (a.center_x(), a.center_y(), b.center_x(), b.center_y());
    if a.intersects(b) {
        return ([p1x, p1y, p2x, p2y], true);
    }
    let (top_left_ax, top_left_ay, top_right_ax) = (a.x, a.y, a.right());
    let (bottom_left_ax, bottom_left_ay, bottom_right_ax) = (a.x, a.bottom(), a.right());
    let (half_width_a, half_height_a) = (a.width / 2.0, a.height / 2.0);
    let (top_left_bx, top_left_by, top_right_bx) = (b.x, b.y, b.right());
    let (bottom_left_bx, bottom_left_by, bottom_right_bx) = (b.x, b.bottom(), b.right());
    let (half_width_b, half_height_b) = (b.width / 2.0, b.height / 2.0);
    let mut a_found = false;
    let mut b_found = false;
    if p1x == p2x {
        if p1y > p2y {
            r = [p1x, top_left_ay, p2x, bottom_left_by];
        } else if p1y < p2y {
            r = [p1x, bottom_left_ay, p2x, top_left_by];
        }
        return (r, false);
    }
    if p1y == p2y {
        if p1x > p2x {
            r = [top_left_ax, p1y, top_right_bx, p2y];
        } else if p1x < p2x {
            r = [top_right_ax, p1y, top_left_bx, p2y];
        }
        return (r, false);
    }
    let slope_a = a.height / a.width;
    let slope_b = b.height / b.width;
    let slope_prime = (p2y - p1y) / (p2x - p1x);
    if -slope_a == slope_prime {
        if p1x > p2x {
            r[0] = bottom_left_ax;
            r[1] = bottom_left_ay;
        } else {
            r[0] = top_right_ax;
            r[1] = top_left_ay;
        }
        a_found = true;
    } else if slope_a == slope_prime {
        if p1x > p2x {
            r[0] = top_left_ax;
            r[1] = top_left_ay;
        } else {
            r[0] = bottom_right_ax;
            r[1] = bottom_left_ay;
        }
        a_found = true;
    }
    if -slope_b == slope_prime {
        if p2x > p1x {
            r[2] = bottom_left_bx;
            r[3] = bottom_left_by;
        } else {
            r[2] = top_right_bx;
            r[3] = top_left_by;
        }
        b_found = true;
    } else if slope_b == slope_prime {
        if p2x > p1x {
            r[2] = top_left_bx;
            r[3] = top_left_by;
        } else {
            r[2] = bottom_right_bx;
            r[3] = bottom_left_by;
        }
        b_found = true;
    }
    if a_found && b_found {
        return (r, false);
    }
    let (dir_a, dir_b) = if p1x > p2x {
        if p1y > p2y {
            (
                cardinal(slope_a, slope_prime, 4),
                cardinal(slope_b, slope_prime, 2),
            )
        } else {
            (
                cardinal(-slope_a, slope_prime, 3),
                cardinal(-slope_b, slope_prime, 1),
            )
        }
    } else if p1y > p2y {
        (
            cardinal(-slope_a, slope_prime, 1),
            cardinal(-slope_b, slope_prime, 3),
        )
    } else {
        (
            cardinal(slope_a, slope_prime, 2),
            cardinal(slope_b, slope_prime, 4),
        )
    };
    if !a_found {
        match dir_a {
            1 => {
                r[0] = p1x + (-half_height_a) / slope_prime;
                r[1] = top_left_ay;
            }
            2 => {
                r[0] = bottom_right_ax;
                r[1] = p1y + half_width_a * slope_prime;
            }
            3 => {
                r[0] = p1x + half_height_a / slope_prime;
                r[1] = bottom_left_ay;
            }
            _ => {
                r[0] = bottom_left_ax;
                r[1] = p1y + (-half_width_a) * slope_prime;
            }
        }
    }
    if !b_found {
        match dir_b {
            1 => {
                r[2] = p2x + (-half_height_b) / slope_prime;
                r[3] = top_left_by;
            }
            2 => {
                r[2] = bottom_right_bx;
                r[3] = p2y + half_width_b * slope_prime;
            }
            3 => {
                r[2] = p2x + half_height_b / slope_prime;
                r[3] = bottom_left_by;
            }
            _ => {
                r[2] = bottom_left_bx;
                r[3] = p2y + (-half_width_b) * slope_prime;
            }
        }
    }
    (r, false)
}
