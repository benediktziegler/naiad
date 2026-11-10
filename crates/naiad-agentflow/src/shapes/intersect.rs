// Ported from mermaid 12.3.0, `src/rendering-util/rendering-elements/intersect/`
// (`intersect-rect.js`, `intersect-polygon.js`, `intersect-line.js`) and the `node.intersect`
// functions of `shapes/*.ts` (as `naiad-swimlane` ports them).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Where an edge toward a point leaves a node's outline (`node.intersect(point)`), from the
//! node's laid-out centre and size.

/// A point.
pub type Pt = (f64, f64);

/// A node's centre and size after the layout (`node.x`, `node.y`, `node.width`, `node.height`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    /// Centre.
    pub x: f64,
    /// Centre.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

/// What a shape's `node.intersect` does.
#[derive(Debug, Clone, PartialEq)]
pub enum Intersect {
    /// `intersect.rect(node, point)`.
    Rect,
    /// `intersect.polygon(node, points, point)`, the points in the shape's own frame.
    Polygon(Vec<Pt>),
    /// `question`'s `calcIntersect`: a diamond as wide as the node.
    Diamond,
}

/// `intersectRect`.
pub fn rect(node: Bounds, p: Pt) -> Pt {
    let (x, y) = (node.x, node.y);
    let (dx, dy) = (p.0 - x, p.1 - y);
    let (mut w, mut h) = (node.width / 2.0, node.height / 2.0);
    let (sx, sy);
    if dy.abs() * w > dx.abs() * h {
        if dy < 0.0 {
            h = -h;
        }
        sx = if dy == 0.0 { 0.0 } else { (h * dx) / dy };
        sy = h;
    } else {
        if dx < 0.0 {
            w = -w;
        }
        sx = w;
        sy = if dx == 0.0 { 0.0 } else { (w * dy) / dx };
    }
    (x + sx, y + sy)
}

/// `intersectLine`: where the segment `p1`–`p2` meets the line `q1`–`q2`, if they meet.
fn line(p1: Pt, p2: Pt, q1: Pt, q2: Pt) -> Option<Pt> {
    let same_sign = |a: f64, b: f64| a * b > 0.0;
    let a1 = p2.1 - p1.1;
    let b1 = p1.0 - p2.0;
    let c1 = p2.0 * p1.1 - p1.0 * p2.1;
    let r3 = a1 * q1.0 + b1 * q1.1 + c1;
    let r4 = a1 * q2.0 + b1 * q2.1 + c1;
    if r3 != 0.0 && r4 != 0.0 && same_sign(r3, r4) {
        return None;
    }
    let a2 = q2.1 - q1.1;
    let b2 = q1.0 - q2.0;
    let c2 = q2.0 * q1.1 - q1.0 * q2.1;
    let r1 = a2 * p1.0 + b2 * p1.1 + c2;
    let r2 = a2 * p2.0 + b2 * p2.1 + c2;
    let epsilon = 1e-6;
    if r1.abs() < epsilon && r2.abs() < epsilon && same_sign(r1, r2) {
        return None;
    }
    let denom = a1 * b2 - a2 * b1;
    if denom == 0.0 {
        return None;
    }
    Some(((b1 * c2 - b2 * c1) / denom, (a2 * c1 - a1 * c2) / denom))
}

/// `intersectPolygon`: the polygon's corner at its smallest coordinates is put at the node's
/// top left corner; the nearest crossing to `p`, or the node's centre when there is none.
pub fn polygon(node: Bounds, points: &[Pt], p: Pt) -> Pt {
    let (x1, y1) = (node.x, node.y);
    let min_x = points
        .iter()
        .fold(f64::INFINITY, |m, q| naiad_core::jsnum::min(m, q.0));
    let min_y = points
        .iter()
        .fold(f64::INFINITY, |m, q| naiad_core::jsnum::min(m, q.1));
    let left = x1 - node.width / 2.0 - min_x;
    let top = y1 - node.height / 2.0 - min_y;
    let mut hits: Vec<Pt> = Vec::new();
    for i in 0..points.len() {
        let a = points[i];
        let b = points[if i + 1 < points.len() { i + 1 } else { 0 }];
        if let Some(h) = line(
            (x1, y1),
            p,
            (left + a.0, top + a.1),
            (left + b.0, top + b.1),
        ) {
            hits.push(h);
        }
    }
    let dist = |q: &Pt| ((q.0 - p.0) * (q.0 - p.0) + (q.1 - p.1) * (q.1 - p.1)).sqrt();
    // `sort` with `<` (a stable merge sort in V8): the first of the nearest wins.
    let mut best: Option<Pt> = None;
    for h in hits {
        match best {
            Some(b) if dist(&h).partial_cmp(&dist(&b)) != Some(std::cmp::Ordering::Less) => {}
            _ => best = Some(h),
        }
    }
    best.unwrap_or((x1, y1))
}

impl Intersect {
    /// `node.intersect(point)`.
    pub fn at(&self, node: Bounds, p: Pt) -> Pt {
        match self {
            Self::Rect => rect(node, p),
            Self::Polygon(points) => polygon(node, points, p),
            Self::Diamond => {
                let s = node.width;
                let pts = [
                    (s / 2.0, 0.0),
                    (s, -s / 2.0),
                    (s / 2.0, -s),
                    (0.0, -s / 2.0),
                ];
                polygon(node, &pts, p)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const B: Bounds = Bounds {
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 40.0,
    };

    #[test]
    fn rect_meets_the_border() {
        assert_eq!(rect(B, (200.0, 0.0)), (50.0, 0.0));
        assert_eq!(rect(B, (0.0, -100.0)), (0.0, -20.0));
    }

    #[test]
    fn polygon_matches_rect_for_a_box() {
        let pts = [(0.0, 0.0), (100.0, 0.0), (100.0, 40.0), (0.0, 40.0)];
        assert_eq!(polygon(B, &pts, (200.0, 0.0)), (50.0, 0.0));
        // No crossing: the centre.
        assert_eq!(polygon(B, &[], (200.0, 0.0)), (0.0, 0.0));
    }
}
