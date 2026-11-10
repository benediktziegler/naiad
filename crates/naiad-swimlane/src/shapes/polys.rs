// Ported from mermaid 12.3.0, `src/rendering-util/rendering-elements/shapes/`: `question.ts`,
// `hexagon.ts`, `leanRight.ts`, `leanLeft.ts`, `trapezoid.ts`, `invertedTrapezoid.ts`,
// `subroutine.ts`, `rectLeftInvArrow.ts`, `triangle.ts`, `flippedTriangle.ts`,
// `hourglass.ts`, `lightningBolt.ts`, `choice.ts`, `forkJoin.ts`, `bowTieRect.ts`,
// `curvedTrapezoid.ts` and `stadium.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The shapes drawn as polygons.

use super::{
    Ctx, Intersect, N, circle_points, max, path_from_points, polygon, rough, rough_g, rough_path,
};
use crate::scene::{El, Kind};

/// The shapes of this module; `None` for another module's.
pub fn draw(ctx: &mut Ctx<'_>, h: &str, n: &mut N<'_>) -> Option<Option<El>> {
    Some(match h {
        "question" => Some(question(ctx, n)),
        "hexagon" => Some(hexagon(ctx, n)),
        "lean_right" | "lean_left" | "trapezoid" | "inv_trapezoid" => Some(slanted(ctx, h, n)),
        "subroutine" => Some(subroutine(ctx, n)),
        "rect_left_inv_arrow" => rect_left_inv_arrow(ctx, n),
        "triangle" => triangle(ctx, n, false),
        "flippedTriangle" => triangle(ctx, n, true),
        "hourglass" => hourglass(ctx, n),
        "lightningBolt" => lightning_bolt(ctx, n),
        "choice" => choice(ctx, n),
        "forkJoin" => Some(fork_join(ctx, n)),
        "bowTieRect" => bow_tie_rect(ctx, n),
        "curvedTrapezoid" => curved_trapezoid(ctx, n),
        "stadium" => stadium(ctx, n),
        _ => return None,
    })
}

/// Sets the node styles on a polygon (`if (nodeStyles) polygon.attr('style', …)`).
fn styled(mut el: El, node_styles: String) -> El {
    if !node_styles.is_empty() {
        el.set("style", node_styles);
    }
    el
}

/// Sets the node styles on a rough shape's paths.
fn style_paths(g: &mut El, node_styles: &str) {
    if node_styles.is_empty() {
        return;
    }
    for c in &mut g.children {
        if matches!(c.kind, Kind::Path(_)) {
            c.set("style", node_styles.to_owned());
        }
    }
}

/// `question`: the diamond.
fn question(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    let node_styles = ctx.restyle(n);
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let w = l.w + n.pad();
    let h = l.h + n.pad();
    let s = w + h;
    let pts = vec![
        (s / 2.0, 0.0),
        (s, -s / 2.0),
        (s / 2.0, -s),
        (0.0, -s / 2.0),
    ];
    let mut p = polygon(s, s, pts);
    p.at = Some((-s / 2.0 + 0.5, s / 2.0));
    l.first(styled(p, node_styles));
    l.g
}

/// `hexagon`.
fn hexagon(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    let node_styles = ctx.restyle(n);
    let f = if ctx.neo() { 3.5 } else { 4.0 };
    let p = n.pad();
    let (px, py) = if ctx.neo() { (70.0, 32.0) } else { (p, p) };
    if n.sized() {
        let m = n.h0() / f;
        n.width = Some(n.w0() - 2.0 * m - py);
        n.height = Some(n.h0() - px);
    }
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let h = n.h().unwrap_or(l.h) + px;
    let m = h / f;
    let w = n.w().unwrap_or(l.w) + 2.0 * m + py;
    let pts = vec![
        (m, 0.0),
        (w - m, 0.0),
        (w, -h / 2.0),
        (w - m, -h),
        (m, -h),
        (0.0, -h / 2.0),
    ];
    l.first(styled(polygon(w, h, pts.clone()), node_styles));
    n.width = Some(w);
    n.height = Some(h);
    n.intersect = Some(Intersect::Polygon(pts.to_vec()));
    l.g
}

/// `lean_right`, `lean_left`, `trapezoid` and `inv_trapezoid`.
fn slanted(ctx: &mut Ctx<'_>, which: &str, n: &mut N<'_>) -> El {
    let node_styles = ctx.restyle(n);
    let p = n.pad();
    let py = p;
    let px = if ctx.neo() { p * 2.0 } else { p };
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    // `inv_trapezoid` pads both sides.
    let k = if which == "inv_trapezoid" { 2.0 } else { 1.0 };
    let h = max(&[l.h + py * k, n.h0()]);
    let w = max(&[l.w + px * k, n.w0() - h]);
    let s = (3.0 * h) / 6.0;
    let pts = match which {
        "lean_right" => vec![(-s, 0.0), (w, 0.0), (w + s, -h), (0.0, -h)],
        "lean_left" => vec![(0.0, 0.0), (w + s, 0.0), (w, -h), (-s, -h)],
        "trapezoid" => vec![(-s, 0.0), (w + s, 0.0), (w, -h), (0.0, -h)],
        _ => vec![(0.0, 0.0), (w, 0.0), (w + s, -h), (-s, -h)],
    };
    l.first(styled(polygon(w, h, pts.clone()), node_styles));
    n.width = Some(w);
    n.height = Some(h);
    n.intersect = Some(Intersect::Polygon(pts.to_vec()));
    l.g
}

/// `subroutine`.
fn subroutine(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    const FRAME: f64 = 8.0;
    let node_styles = ctx.restyle(n);
    let p = n.padding.unwrap_or(8.0);
    let (px, py) = if ctx.neo() { (28.0, 12.0) } else { (p, p) };
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let tw = max(&[l.w + 2.0 * FRAME + px, n.w0()]);
    let th = max(&[l.h + py, n.h0()]);
    let (w, h) = (tw - 2.0 * FRAME, th);
    let pts = vec![
        (0.0, 0.0),
        (w, 0.0),
        (w, -h),
        (0.0, -h),
        (0.0, 0.0),
        (-8.0, 0.0),
        (w + 8.0, 0.0),
        (w + 8.0, -h),
        (-8.0, -h),
        (-8.0, 0.0),
    ];
    l.first(styled(polygon(w, h, pts.clone()), node_styles));
    n.intersect = Some(Intersect::Polygon(pts.to_vec()));
    l.g
}

/// `rect_left_inv_arrow` (`odd`).
fn rect_left_inv_arrow(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> Option<El> {
    let node_styles = ctx.restyle(n);
    let p = n.pad();
    let neo = ctx.neo();
    let (px, py) = if neo { (21.0, 12.0) } else { (p, p) };
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let label_w = l.w + if neo { px * 2.0 } else { px };
    let h = max(&[l.h + if neo { py * 2.0 } else { py }, n.h0()]);
    let notch_w = h / 4.0;
    let w = max(&[label_w, n.w0() - notch_w]);
    let (x, y) = (-w / 2.0, -h / 2.0);
    let notch = y / 2.0;
    let pts = [(x + notch, y), (x, 0.0), (x + notch, -y), (-x, -y), (-x, y)];
    let mut g = rough_path(&path_from_points(&pts), "basic label-container outer-path")?;
    style_paths(&mut g, &node_styles);
    g.at = Some((-notch / 2.0, 0.0));
    l.first(g);
    let (lw, lh) = (l.w, l.h);
    l.place(-notch / 2.0 - lw / 2.0, -(lh / 2.0));
    n.intersect = Some(Intersect::Polygon(pts.to_vec()));
    Some(l.g)
}

/// `triangle` and `flippedTriangle`.
fn triangle(ctx: &mut Ctx<'_>, n: &mut N<'_>, flipped: bool) -> Option<El> {
    let node_styles = ctx.restyle(n);
    let p = n.pad();
    let px = if ctx.neo() { p * 2.0 } else { p };
    if n.sized() {
        if flipped {
            n.height = Some(clamp(n.h0(), 10.0));
            n.width = Some(clamp(n.w0() - px - px / 2.0, 10.0));
        } else {
            n.width = Some(clamp((n.w0() - px) / 2.0, 10.0));
            n.height = Some(clamp(n.h0(), 10.0));
        }
    }
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let w = n.w().unwrap_or(l.w) + px;
    let h = n.h().unwrap_or(w + l.h);
    let tw = h;
    let pts = if flipped {
        [(0.0, -h), (tw, -h), (tw / 2.0, 0.0)]
    } else {
        [(0.0, 0.0), (tw, 0.0), (tw / 2.0, -h)]
    };
    let mut g = rough_path(&path_from_points(&pts), "outer-path")?;
    g.at = Some((-h / 2.0, h / 2.0));
    style_paths(&mut g, &node_styles);
    l.first(g);
    n.width = Some(w);
    n.height = Some(h);
    let lw = l.w;
    let lh = l.h;
    if flipped {
        l.place(-lw / 2.0, -h / 2.0 + p / 2.0);
    } else {
        // HTML labels: `padding / 2`.
        l.place(-lw / 2.0, h / 2.0 - (lh + p / 2.0));
    }
    n.intersect = Some(Intersect::Polygon(pts.to_vec()));
    Some(l.g)
}

/// `if (v < min) v = min`.
fn clamp(v: f64, min: f64) -> f64 {
    if v < min { min } else { v }
}

/// `hourglass`.
fn hourglass(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> Option<El> {
    let node_styles = ctx.restyle(n);
    n.label = String::new();
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let w = max(&[30.0, n.w0()]);
    let h = max(&[30.0, n.h0()]);
    let pts = [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)];
    let mut g = rough_path(&path_from_points(&pts), "basic label-container outer-path")?;
    style_paths(&mut g, &node_styles);
    g.at = Some((-w / 2.0, -h / 2.0));
    l.first(g);
    n.intersect = Some(Intersect::Polygon(pts.to_vec()));
    Some(l.g)
}

/// `lightningBolt`.
fn lightning_bolt(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> Option<El> {
    let node_styles = ctx.restyle(n);
    n.label = String::new();
    let classes = ctx.classes(n, "");
    let mut g = ctx.bare(n, &classes);
    let w = max(&[35.0, n.w0()]);
    let h = max(&[35.0, n.h0()]);
    let gap = 7.0;
    let pts = [
        (w, 0.0),
        (0.0, h + gap / 2.0),
        (w - 2.0 * gap, h + gap / 2.0),
        (0.0, 2.0 * h),
        (w, h - gap / 2.0),
        (2.0 * gap, h - gap / 2.0),
    ];
    let mut s = rough_path(&path_from_points(&pts), "outer-path")?;
    style_paths(&mut s, &node_styles);
    // `translate(-${width / 2},${-height})`.
    s.at = Some((-(w / 2.0), -h));
    g.children.insert(0, s);
    n.intersect = Some(Intersect::Polygon(pts.to_vec()));
    Some(g)
}

/// `choice`: the small diamond.
fn choice(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> Option<El> {
    let (_, node_styles) = super::styles(n);
    n.label = String::new();
    let classes = ctx.classes(n, "");
    let mut g = ctx.bare(n, &classes);
    let s = max(&[28.0, n.w0()]);
    let pts = [
        (0.0, s / 2.0),
        (s / 2.0, 0.0),
        (0.0, -s / 2.0),
        (-s / 2.0, 0.0),
    ];
    let mut c = rough_path(&path_from_points(&pts), "")?;
    style_paths(&mut c, &node_styles);
    g.children.insert(0, c);
    n.width = Some(28.0);
    n.height = Some(28.0);
    n.intersect = Some(Intersect::Polygon(pts.to_vec()));
    Some(g)
}

/// `forkJoin`: a bar across the flow.
fn fork_join(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    let (_, node_styles) = super::styles(n);
    n.label = String::new();
    let classes = ctx.classes(n, "");
    let mut g = ctx.bare(n, &classes);
    let across = matches!(n.dir.as_deref(), Some("LR" | "RL"));
    let (w, h) = if across {
        (max(&[10.0, n.w0()]), max(&[70.0, n.h0()]))
    } else {
        (max(&[70.0, n.w0()]), max(&[10.0, n.h0()]))
    };
    let mut s = rough_g(rough::rectangle(-w / 2.0, -h / 2.0, w, h), "");
    style_paths(&mut s, &node_styles);
    g.children.insert(0, s);
    g
}

/// `generateArcPoints` (`bowTieRect.ts`): `None` where v12 throws (radii too small).
fn arc_points(
    (x1, y1): (f64, f64),
    (x2, y2): (f64, f64),
    rx: f64,
    ry: f64,
    clockwise: bool,
) -> Option<Vec<(f64, f64)>> {
    let pi = std::f64::consts::PI;
    let (mx, my) = ((x1 + x2) / 2.0, (y1 + y2) / 2.0);
    let angle = (y2 - y1).atan2(x2 - x1);
    let (dx, dy) = ((x2 - x1) / 2.0, (y2 - y1) / 2.0);
    let distance = ((dx / rx).powi(2) + (dy / ry).powi(2)).sqrt();
    if distance > 1.0 {
        return None;
    }
    let scaled = (1.0 - distance.powi(2)).sqrt();
    let sign = if clockwise { -1.0 } else { 1.0 };
    let cx = mx + scaled * ry * angle.sin() * sign;
    let cy = my - scaled * rx * angle.cos() * sign;
    let start = ((y1 - cy) / ry).atan2((x1 - cx) / rx);
    let end = ((y2 - cy) / ry).atan2((x2 - cx) / rx);
    let mut range = end - start;
    if clockwise && range < 0.0 {
        range += 2.0 * pi;
    }
    if !clockwise && range > 0.0 {
        range -= 2.0 * pi;
    }
    Some(
        (0..20)
            .map(|i| {
                let a = start + (f64::from(i) / 19.0) * range;
                (cx + rx * a.cos(), cy + ry * a.sin())
            })
            .collect(),
    )
}

/// `bowTieRect`.
fn bow_tie_rect(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> Option<El> {
    let node_styles = ctx.restyle(n);
    let p = n.pad();
    let (px, py) = if ctx.neo() { (16.0, 12.0) } else { (p, p) };
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let th = n.h().unwrap_or(l.h) + py;
    let ry = th / 2.0;
    let rx = ry / (2.5 + th / 50.0);
    // `calculateArcSagitta(chord, rx, ry)`, the radii sorted largest first.
    let (major, minor) = if ry > rx { (ry, rx) } else { (rx, ry) };
    let sagitta = minor * (1.0 - (1.0 - (th / major / 2.0).powi(2)).sqrt());
    let tw = n.w().unwrap_or(l.w) + px * 2.0 + sagitta;
    let (w, h) = (tw - sagitta, th);
    let mut pts = vec![(w / 2.0, -h / 2.0), (-w / 2.0, -h / 2.0)];
    pts.extend(arc_points(
        (-w / 2.0, -h / 2.0),
        (-w / 2.0, h / 2.0),
        rx,
        ry,
        false,
    )?);
    pts.push((w / 2.0, h / 2.0));
    pts.extend(arc_points(
        (w / 2.0, h / 2.0),
        (w / 2.0, -h / 2.0),
        rx,
        ry,
        true,
    )?);
    let mut g = rough_path(&path_from_points(&pts), "basic label-container outer-path")?;
    style_paths(&mut g, &node_styles);
    g.at = Some((rx / 2.0, 0.0));
    l.first(g);
    n.intersect = Some(Intersect::Polygon(pts.to_vec()));
    Some(l.g)
}

/// `curvedTrapezoid`.
fn curved_trapezoid(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> Option<El> {
    let node_styles = ctx.restyle(n);
    let p = n.pad();
    let (px, py) = if ctx.neo() { (16.0, 12.0) } else { (p, p) };
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let h = max(&[5.0, l.h + py * 2.0, n.h0()]);
    let r = h / 2.0;
    let cap = r - max(&[0.0, r * r - (l.h / 2.0).powi(2)]).sqrt();
    let side = max(&[h / 4.0, cap]);
    let w = max(&[
        20.0,
        l.w + px * 2.0 + side * 2.0,
        (l.w + px * 2.0) * 1.25,
        n.w0(),
    ]);
    let rw = w - r;
    let tw = h / 4.0;
    let mut pts = vec![(rw, 0.0), (tw, 0.0), (0.0, h / 2.0), (tw, h), (rw, h)];
    pts.extend(circle_points(-rw, -h / 2.0, r, 50, 270.0, 90.0));
    let mut g = rough_path(&path_from_points(&pts), "basic label-container outer-path")?;
    style_paths(&mut g, &node_styles);
    g.at = Some((-w / 2.0, -h / 2.0));
    l.first(g);
    n.intersect = Some(Intersect::Polygon(pts.to_vec()));
    Some(l.g)
}

/// `stadium`.
fn stadium(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> Option<El> {
    const ARC_POINTS: usize = 50;
    let node_styles = ctx.restyle(n);
    let p = n.pad();
    let (px, py) = if ctx.neo() { (40.0, 24.0) } else { (p, p) };
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    // `stadiumDimensions`.
    let h = l.h + py;
    let inscribed = h * (std::f64::consts::PI / (2.0 * (ARC_POINTS as f64 - 1.0))).cos();
    let cap = max(&[0.0, inscribed.powi(2) - l.h.powi(2)]).sqrt();
    let w = max(&[
        l.w + h / 4.0 + px,
        1.5 * h + (h - inscribed),
        l.w + px + h - cap,
    ]);
    let r = h / 2.0;
    let mut pts = vec![(-w / 2.0 + r, -h / 2.0), (w / 2.0 - r, -h / 2.0)];
    pts.extend(circle_points(-w / 2.0 + r, 0.0, r, ARC_POINTS, 90.0, 270.0));
    pts.push((w / 2.0 - r, h / 2.0));
    pts.extend(circle_points(w / 2.0 - r, 0.0, r, ARC_POINTS, 270.0, 450.0));
    let mut g = rough_path(&path_from_points(&pts), "basic label-container outer-path")?;
    style_paths(&mut g, &node_styles);
    l.first(g);
    n.intersect = Some(Intersect::Polygon(pts.to_vec()));
    Some(l.g)
}
