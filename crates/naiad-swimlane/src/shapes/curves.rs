// Ported from mermaid 12.3.0, `src/rendering-util/rendering-elements/shapes/`: `circle.ts`,
// `doubleCircle.ts`, `stateStart.ts`, `stateEnd.ts`, `filledCircle.ts`, `crossedCircle.ts`,
// `anchor.ts`, `cylinder.ts`, `linedCylinder.ts`, `tiltedCylinder.ts`, `bang.ts`, `cloud.ts`,
// `waveEdgedRectangle.ts`, `linedWaveEdgedRect.ts`, `multiWaveEdgedRectangle.ts`,
// `taggedWaveEdgedRectangle.ts`, `waveRectangle.ts`, `curlyBraceLeft.ts`,
// `curlyBraceRight.ts` and `curlyBraces.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The round, curved and wavy shapes.

use naiad_core::jsnum::to_string as num;

use super::{
    Ctx, Intersect, N, circle, css_styles, max, path, path_from_points, rough, rough_g, rough_path,
    sine_points,
};
use crate::scene::{El, Kind};

/// A list of points.
type Points = Vec<(f64, f64)>;

/// The shapes of this module; `None` for another module's.
pub fn draw(ctx: &mut Ctx<'_>, h: &str, n: &mut N<'_>) -> Option<Option<El>> {
    Some(match h {
        "circle" => Some(circle_shape(ctx, n)),
        "doublecircle" => Some(double_circle(ctx, n)),
        "stateStart" => Some(state_start(ctx, n)),
        "stateEnd" => Some(state_end(ctx, n)),
        "filledCircle" => Some(filled_circle(ctx, n)),
        "crossedCircle" => crossed_circle(ctx, n),
        "anchor" => Some(anchor(ctx, n)),
        "cylinder" => Some(cylinder(ctx, n, false)),
        "linedCylinder" => Some(cylinder(ctx, n, true)),
        "tiltedCylinder" => Some(tilted_cylinder(ctx, n)),
        "bang" => Some(bang(ctx, n)),
        "cloud" => Some(cloud(ctx, n)),
        "waveEdgedRectangle" => wave_edged_rectangle(ctx, n),
        "linedWaveEdgedRect" => Some(lined_wave_edged_rect(ctx, n)),
        "multiWaveEdgedRectangle" => multi_wave_edged_rectangle(ctx, n),
        "taggedWaveEdgedRectangle" => tagged_wave_edged_rectangle(ctx, n),
        "waveRectangle" => wave_rectangle(ctx, n),
        "curlyBraceLeft" => curly(ctx, n, Brace::Left),
        "curlyBraceRight" => curly(ctx, n, Brace::Right),
        "curlyBraces" => curly(ctx, n, Brace::Both),
        _ => return None,
    })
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

/// What `rc.circle(x, y, diameter)` inserts.
fn rough_circle(x: f64, y: f64, d: f64, class: &str) -> El {
    rough_g(rough::ellipse(x, y, d, d), class)
}

/// `circle`.
fn circle_shape(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    let node_styles = ctx.restyle(n);
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, true);
    let label_r = (l.w.powi(2) + l.h.powi(2)).sqrt() / 2.0;
    let r = if ctx.neo() {
        label_r + 16.0
    } else {
        label_r + l.half
    };
    let mut c = circle(0.0, 0.0, r, "basic label-container");
    c.set("style", node_styles);
    l.first(c);
    n.intersect = Some(Intersect::Circle(r));
    l.g
}

/// `doublecircle`.
fn double_circle(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    let node_styles = ctx.restyle(n);
    let gap = if ctx.neo() { 12.0 } else { 5.0 };
    let pad = if ctx.neo() { 16.0 } else { n.pad() };
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, true);
    let label_r = (l.w.powi(2) + l.h.powi(2)).sqrt() / 2.0;
    let inner = n.w().map_or(label_r, |w| w / 2.0) + pad;
    let outer = inner + gap;
    let mut g = El::g("basic label-container");
    g.set("style", node_styles.clone());
    let mut o = circle(0.0, 0.0, outer, "outer-circle");
    o.set("style", node_styles.clone());
    let mut i = circle(0.0, 0.0, inner, "inner-circle");
    i.set("style", node_styles);
    g.children.push(o);
    g.children.push(i);
    l.first(g);
    n.intersect = Some(Intersect::Circle(outer));
    l.g
}

/// The size `stateStart` and `stateEnd` give a node: at least 14 by 14.
fn state_size(n: &mut N<'_>) {
    if n.sized() {
        if n.w0() < 14.0 {
            n.width = Some(14.0);
        }
        if n.h0() < 14.0 {
            n.height = Some(14.0);
        }
    }
    if n.w().is_none() {
        n.width = Some(14.0);
    }
    if n.h().is_none() {
        n.height = Some(14.0);
    }
}

/// `stateStart`.
fn state_start(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    state_size(n);
    let mut g = ctx.bare(n, "node default");
    let w = n.w0();
    let mut c = circle(0.0, 0.0, w / 2.0, "state-start");
    c.set("width", num(w));
    c.set("height", num(n.h0()));
    g.children.insert(0, c);
    g
}

/// `stateEnd`.
fn state_end(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    let node_styles = ctx.restyle(n);
    state_size(n);
    let mut g = ctx.bare(n, "node default");
    let w = n.w0();
    let mut c = rough_circle(0.0, 0.0, w, "outer-path");
    c.children.push(
        rough_circle(0.0, 0.0, (w * 5.0) / 14.0, "")
            .children
            .remove(0),
    );
    if let Some(s) = css_styles(n) {
        style_paths(&mut c, &s);
    }
    style_paths(&mut c, &node_styles);
    g.children.insert(0, c);
    g
}

/// `filledCircle`.
fn filled_circle(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    let node_styles = ctx.restyle(n);
    n.label = String::new();
    let classes = ctx.classes(n, "");
    let mut g = ctx.bare(n, &classes);
    let mut c = rough_circle(0.0, 0.0, 14.0, "");
    style_paths(&mut c, "fill: var(--_node-border) !important;");
    style_paths(&mut c, &node_styles);
    g.children.insert(0, c);
    g
}

/// `crossedCircle`.
fn crossed_circle(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> Option<El> {
    let node_styles = ctx.restyle(n);
    n.label = String::new();
    let classes = ctx.classes(n, "");
    let mut g = ctx.bare(n, &classes);
    let r = max(&[30.0, n.w0()]);
    let mut c = rough_circle(0.0, 0.0, r * 2.0, "outer-path");
    // `createLine(r)`.
    let (cx, sy) = (
        (std::f64::consts::PI / 4.0).cos(),
        (std::f64::consts::PI / 4.0).sin(),
    );
    let q1 = (r * cx, r * sy);
    let q2 = (-r * cx, r * sy);
    let q3 = (-r * cx, -r * sy);
    let q4 = (r * cx, -r * sy);
    let d = format!(
        "M {},{} L {},{}\n                   M {},{} L {},{}",
        num(q2.0),
        num(q2.1),
        num(q4.0),
        num(q4.1),
        num(q1.0),
        num(q1.1),
        num(q3.0),
        num(q3.1)
    );
    c.children.push(rough_path(&d, "")?);
    style_paths(&mut c, &node_styles);
    g.children.insert(0, c);
    n.intersect = Some(Intersect::Circle(r));
    Some(g)
}

/// `anchor`.
fn anchor(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    ctx.restyle(n);
    let classes = ctx.classes(n, "");
    let mut g = ctx.bare(n, &classes);
    let mut c = rough_circle(0.0, 0.0, 2.0, "anchor");
    if let Some(s) = css_styles(n) {
        c.set("style", s);
    }
    g.children.insert(0, c);
    g
}

/// `cylinder` and `linedCylinder`.
fn cylinder(ctx: &mut Ctx<'_>, n: &mut N<'_>, lined: bool) -> El {
    let node_styles = ctx.restyle(n);
    let p = n.pad();
    let neo = ctx.neo();
    let (px, py) = match (neo, lined) {
        (true, false) => (24.0, 24.0),
        (true, true) => (16.0, 24.0),
        _ => (p, p),
    };
    let original = n.w0();
    if lined {
        if n.sized() {
            n.width = Some(clamp(n.w0() - px, 10.0));
            let rx = original / 2.0;
            let ry = rx / (2.5 + original / 50.0);
            n.height = Some(clamp(n.h0() - py - ry * 3.0, 10.0));
        }
    } else {
        // `cylinder` pads the width by `labelPaddingY` and the height by `labelPaddingX`.
        if n.w().is_some() {
            n.width = Some(clamp(n.w0() - py, 8.0));
        }
        if n.h().is_some() {
            let rx = original / 2.0;
            let ry = rx / (2.5 + original / 50.0);
            n.height = Some(clamp(n.h0() - px - ry * 3.0, 8.0));
        }
    }
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let (w, rx, ry, h, outer);
    if lined {
        w = n.w().unwrap_or(l.w) + px * 2.0;
        rx = w / 2.0;
        ry = rx / (2.5 + w / 50.0);
        h = n.h().unwrap_or(l.h) + ry + py * 2.0;
        outer = h * 0.1;
    } else {
        w = max(&[n.w0(), l.w]) + py;
        rx = w / 2.0;
        ry = rx / (2.5 + w / 50.0);
        h = max(&[n.h0(), l.h]) + px + ry;
        outer = 0.0;
    }
    let mut d = [
        format!("M{},{}", num(0.0), num(ry)),
        format!("a{},{} 0,0,0 {},0", num(rx), num(ry), num(w)),
        format!("a{},{} 0,0,0 {},0", num(rx), num(ry), num(-w)),
        format!("l0,{}", num(h)),
        format!("a{},{} 0,0,0 {},0", num(rx), num(ry), num(w)),
        format!("l0,{}", num(-h)),
    ]
    .join(" ");
    if lined {
        d.push_str(&format!(
            " M{},{} a{},{} 0,0,0 {},0",
            num(0.0),
            num(ry + outer),
            num(rx),
            num(ry),
            num(w)
        ));
    }
    let mut c = path(d, "basic label-container outer-path");
    c.set("style", node_styles);
    c.set("label-offset-y", num(ry));
    c.at = Some((-w / 2.0, -(h / 2.0 + ry)));
    l.first(c);
    let (lw, lh) = (l.w, l.h);
    if lined {
        l.place(-(lw / 2.0), -(lh / 2.0) + ry);
    } else {
        l.place(-(lw / 2.0), -(lh / 2.0) + p / 1.5);
    }
    n.intersect = Some(Intersect::Cylinder { rx, ry });
    l.g
}

/// `if (v < min) v = min`.
fn clamp(v: f64, min: f64) -> f64 {
    if v < min { min } else { v }
}

/// `tiltedCylinder`.
fn tilted_cylinder(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    let node_styles = ctx.restyle(n);
    let p = n.pad();
    let pad = if ctx.neo() { 12.0 } else { p / 2.0 };
    let original = n.h0();
    if n.h().is_some() {
        n.height = Some(clamp(n.h0() - pad, 5.0));
    }
    if n.w().is_some() {
        let ry = original / 2.0;
        let rx = ry / (2.5 + original / 50.0);
        n.width = Some(clamp(n.w0() - pad - rx * 3.0, 10.0));
    }
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let h = max(&[n.h0(), l.h]) + pad;
    let ry = h / 2.0;
    let rx = ry / (2.5 + h / 50.0);
    let w = max(&[n.w0(), l.w]) + rx + pad;
    let d = format!(
        "M{},{}\n    a{},{} 0,0,1 {},{}\n    l{},{}\n    a{},{} 0,0,1 {},{}\n    M{},{}\n    a{},{} 0,0,0 {},{}\n    l{},{}",
        num(0.0),
        num(0.0),
        num(rx),
        num(ry),
        num(0.0),
        num(-h),
        num(w),
        num(0.0),
        num(rx),
        num(ry),
        num(0.0),
        num(h),
        num(w),
        num(-h),
        num(rx),
        num(ry),
        num(0.0),
        num(h),
        num(-w),
        num(0.0)
    );
    let mut c = path(d, "basic label-container outer-path");
    c.set("style", node_styles);
    c.set("label-offset-x", num(rx));
    c.at = Some((-w / 2.0, h / 2.0));
    l.first(c);
    let (lw, lh) = (l.w, l.h);
    l.place(-(lw / 2.0) - rx, -(lh / 2.0));
    n.intersect = Some(Intersect::TiltedCylinder { rx, ry });
    l.g
}

/// `bang`.
fn bang(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    let node_styles = ctx.restyle(n);
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let w = l.w + 10.0 * l.half;
    let h = l.h + 8.0 * l.half;
    let r = 0.15 * w;
    let ew = max(&[w, l.w + 20.0]);
    let eh = max(&[h, l.h + 20.0]);
    let (lw, lh) = (l.w, l.h);
    l.place(-lw / 2.0, -lh / 2.0);
    let a = |rr: f64, dx: f64, dy: f64| {
        format!("a{},{} 1 0,0 {},{}", num(rr), num(rr), num(dx), num(dy))
    };
    let d = [
        "M0 0".to_owned(),
        a(r, ew * 0.25, -eh * 0.1),
        a(r, ew * 0.25, 0.0),
        a(r, ew * 0.25, 0.0),
        a(r, ew * 0.25, eh * 0.1),
        a(r, ew * 0.15, eh * 0.33),
        a(r * 0.8, 0.0, eh * 0.34),
        a(r, -ew * 0.15, eh * 0.33),
        a(r, -ew * 0.25, eh * 0.15),
        a(r, -ew * 0.25, 0.0),
        a(r, -ew * 0.25, 0.0),
        a(r, -ew * 0.25, -eh * 0.15),
        a(r, -ew * 0.1, -eh * 0.33),
        a(r * 0.8, 0.0, -eh * 0.34),
        a(r, ew * 0.1, -eh * 0.33),
        "H0 V0 Z".to_owned(),
    ]
    .join("\n    ");
    let mut p = path(d, "basic label-container");
    p.set("style", node_styles);
    p.at = Some((-ew / 2.0, -eh / 2.0));
    l.first(p);
    l.g
}

/// `cloud`.
fn cloud(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    let node_styles = ctx.restyle(n);
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let w = l.w + 2.0 * l.half;
    let h = l.h + 2.0 * l.half;
    let (r1, r2, r3, r4) = (0.15 * w, 0.25 * w, 0.35 * w, 0.2 * w);
    let a = |rx: f64, ry: f64, rot: &str, dx: f64, dy: f64| {
        format!("a{},{} {rot} 0,1 {},{}", num(rx), num(ry), num(dx), num(dy))
    };
    let d = [
        "M0 0".to_owned(),
        a(r1, r1, "0", w * 0.25, -w * 0.1),
        a(r3, r3, "1", w * 0.4, -w * 0.1),
        a(r2, r2, "1", w * 0.35, w * 0.2),
        a(r1, r1, "1", w * 0.15, h * 0.35),
        a(r4, r4, "1", -w * 0.15, h * 0.65),
        a(r2, r1, "1", -w * 0.25, w * 0.15),
        a(r3, r3, "1", -w * 0.5, 0.0),
        a(r1, r1, "1", -w * 0.25, -w * 0.15),
        a(r1, r1, "1", -w * 0.1, -h * 0.35),
        a(r4, r4, "1", w * 0.1, -h * 0.65),
        "H0 V0 Z".to_owned(),
    ]
    .join("\n    ");
    let (lw, lh) = (l.w, l.h);
    l.place(-lw / 2.0, -lh / 2.0);
    let mut p = path(d, "basic label-container");
    p.set("style", node_styles);
    p.at = Some((-w / 2.0, -h / 2.0));
    l.first(p);
    l.g
}

/// `waveEdgedRectangle` (`doc`).
fn wave_edged_rectangle(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> Option<El> {
    let node_styles = ctx.restyle(n);
    let p = n.pad();
    let neo = ctx.neo();
    let (px, py) = if neo { (16.0, 12.0) } else { (p, p) };
    let mut adjust = true;
    if n.sized() {
        adjust = false;
        n.width = Some(clamp(n.w0() - px * 2.0, 10.0));
        n.height = Some(clamp(n.h0() - py * 2.0, 10.0));
    }
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let w = n.w().unwrap_or(l.w) + px * 2.0;
    let h = n.h().unwrap_or(l.h) + py * 2.0;
    let amp = if neo { h / 4.0 } else { h / 8.0 };
    let fh = h + if adjust { amp } else { -amp };
    let extra = if 14.0 - w > 0.0 {
        (14.0 - w) / 2.0
    } else {
        0.0
    };
    let mut pts = vec![(-w / 2.0 - extra, fh / 2.0)];
    pts.extend(sine_points(
        -w / 2.0 - extra,
        fh / 2.0,
        w / 2.0 + extra,
        fh / 2.0,
        amp,
        0.8,
    ));
    pts.push((w / 2.0 + extra, -fh / 2.0));
    pts.push((-w / 2.0 - extra, -fh / 2.0));
    let mut g = rough_path(&path_from_points(&pts), "basic label-container outer-path")?;
    style_paths(&mut g, &node_styles);
    g.at = Some((0.0, -amp / 2.0));
    l.first(g);
    l.place(-w / 2.0 + p, -h / 2.0 + p - amp);
    n.intersect = Some(Intersect::Polygon(pts.to_vec()));
    Some(l.g)
}

/// `linedWaveEdgedRect` (`lin-doc`).
fn lined_wave_edged_rect(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    let node_styles = ctx.restyle(n);
    let p = n.pad();
    let neo = ctx.neo();
    let (px, py) = if neo { (16.0, 12.0) } else { (p, p) };
    if n.sized() {
        n.width = Some(clamp((n.w0() * 10.0) / 11.0 - px * 2.0, 10.0));
        n.height = Some(clamp(n.h0() - py * 2.0, 10.0));
    }
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let w = n.w().unwrap_or(l.w) + px * 2.0;
    let h = n.h().unwrap_or(l.h) + py * 2.0;
    let amp = if neo { h / 4.0 } else { h / 8.0 };
    let fh = h + amp;
    let e = (w / 2.0) * 0.1;
    let mut pts = vec![(-w / 2.0 - e, -fh / 2.0), (-w / 2.0 - e, fh / 2.0)];
    pts.extend(sine_points(
        -w / 2.0 - e,
        fh / 2.0,
        w / 2.0 + e,
        fh / 2.0,
        amp,
        0.8,
    ));
    pts.extend([
        (w / 2.0 + e, -fh / 2.0),
        (-w / 2.0 - e, -fh / 2.0),
        (-w / 2.0, -fh / 2.0),
        (-w / 2.0, (fh / 2.0) * 1.1),
        (-w / 2.0, -fh / 2.0),
    ]);
    let mut g = rough_g(rough::polygon(&pts), "basic label-container outer-path");
    style_paths(&mut g, &node_styles);
    g.at = Some((0.0, -amp / 2.0));
    l.first(g);
    l.place(-w / 2.0 + p + e / 2.0, -h / 2.0 + p - amp);
    n.intersect = Some(Intersect::Polygon(pts.to_vec()));
    l.g
}

/// `multiWaveEdgedRectangle` (`docs`).
fn multi_wave_edged_rectangle(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> Option<El> {
    let node_styles = ctx.restyle(n);
    let classes = ctx.classes(n, "");
    // v12 measures the label before it resizes the node.
    let mut l = ctx.helper(n, &classes, false);
    let p = n.pad();
    let neo = ctx.neo();
    let (px, py) = if neo { (16.0, 12.0) } else { (p, p) };
    let mut adjust = true;
    if n.sized() {
        adjust = false;
        n.width = Some(n.w0() - px * 2.0);
        n.height = Some(n.h0() - py * 3.0);
    }
    let w = max(&[l.w, n.w0()]) + px * 2.0;
    let h = max(&[l.h, n.h0()]) + py * 3.0;
    let amp = if neo { h / 4.0 } else { h / 8.0 };
    let fh = h + if adjust { amp / 2.0 } else { -amp / 2.0 };
    let (x, y) = (-w / 2.0, -fh / 2.0);
    let off = 10.0;
    let wave = sine_points(x - off, y + fh + off, x + w - off, y + fh + off, amp, 0.8);
    let last = wave.last().map_or(f64::NAN, |p| p.1);
    let mut outer = vec![(x - off, y + off), (x - off, y + fh + off)];
    outer.extend(wave);
    outer.extend([
        (x + w - off, last - off),
        (x + w, last - off),
        (x + w, last - 2.0 * off),
        (x + w + off, last - 2.0 * off),
        (x + w + off, y - off),
        (x + off, y - off),
        (x + off, y),
        (x, y),
        (x, y + off),
    ]);
    let inner = [
        (x, y + off),
        (x + w - off, y + off),
        (x + w - off, last - off),
        (x + w, last - off),
        (x + w, y),
        (x, y),
    ];
    let mut g = rough_path(
        &path_from_points(&outer),
        "basic label-container outer-path",
    )?;
    g.children.push(rough_path(&path_from_points(&inner), "")?);
    style_paths(&mut g, &node_styles);
    g.at = Some((0.0, -amp / 2.0));
    l.first(g);
    let (lw, lh) = (l.w, l.h);
    l.place(-(lw / 2.0) - off, -(lh / 2.0) + off - amp);
    n.intersect = Some(Intersect::Polygon(outer.to_vec()));
    Some(l.g)
}

/// `taggedWaveEdgedRectangle` (`tag-doc`).
fn tagged_wave_edged_rectangle(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> Option<El> {
    let node_styles = ctx.restyle(n);
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let p = n.pad();
    let w = max(&[l.w + p * 2.0, n.w0()]);
    let h = max(&[l.h + p * 2.0, n.h0()]);
    let amp = h / 8.0;
    let (tag_w, tag_h) = (0.2 * w, 0.2 * h);
    let fh = h + amp;
    let e = (w / 2.0) * 0.1;
    let mut pts = vec![(-w / 2.0 - e, fh / 2.0)];
    pts.extend(sine_points(
        -w / 2.0 - e,
        fh / 2.0,
        w / 2.0 + e,
        fh / 2.0,
        amp,
        0.8,
    ));
    pts.push((w / 2.0 + e, -fh / 2.0));
    pts.push((-w / 2.0 - e, -fh / 2.0));
    let x = -w / 2.0 + e;
    let y = -fh / 2.0 - tag_h * 0.4;
    let mut tag = vec![
        (x + w - tag_w, (y + h) * 1.3),
        (x + w, y + h - tag_h),
        (x + w, (y + h) * 0.9),
    ];
    tag.extend(sine_points(
        x + w,
        (y + h) * 1.25,
        x + w - tag_w,
        (y + h) * 1.3,
        -h * 0.02,
        0.5,
    ));
    let mut g = rough_path(&path_from_points(&tag), "basic label-container outer-path")?;
    g.children
        .insert(0, rough_path(&path_from_points(&pts), "")?);
    style_paths(&mut g, &node_styles);
    g.at = Some((0.0, -amp / 2.0));
    l.first(g);
    l.place(-w / 2.0 + p, -h / 2.0 + p - amp / 2.0);
    n.intersect = Some(Intersect::Polygon(pts.to_vec()));
    Some(l.g)
}

/// `waveRectangle` (`flag`).
fn wave_rectangle(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> Option<El> {
    let node_styles = ctx.restyle(n);
    let p = n.pad();
    let (px, py) = if ctx.neo() { (16.0, 20.0) } else { (p, p) };
    if n.sized() {
        let w = clamp(n.w0(), 20.0);
        let h = clamp(n.h0(), 10.0);
        let amp = (h * 0.2).min(h / 4.0);
        n.height = Some((h - py - amp * (20.0 / 9.0)).ceil());
        n.width = Some(w - px * 2.0);
    }
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let w = n.w().unwrap_or(l.w) + px * 2.0;
    let h = n.h().unwrap_or(l.h) + py;
    let amp = h / 8.0;
    let fh = h + amp * 2.0;
    let mut pts = vec![(-w / 2.0, fh / 2.0)];
    pts.extend(sine_points(-w / 2.0, fh / 2.0, w / 2.0, fh / 2.0, amp, 1.0));
    pts.push((w / 2.0, -fh / 2.0));
    pts.extend(sine_points(
        w / 2.0,
        -fh / 2.0,
        -w / 2.0,
        -fh / 2.0,
        amp,
        -1.0,
    ));
    let mut g = rough_path(&path_from_points(&pts), "basic label-container")?;
    style_paths(&mut g, &node_styles);
    l.first(g);
    n.intersect = Some(Intersect::Polygon(pts.to_vec()));
    Some(l.g)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Brace {
    Left,
    Right,
    Both,
}

/// The `generateCirclePoints` of the brace shapes (`curlyBraceRight.ts`'s does not negate).
fn arc(cx: f64, cy: f64, r: f64, n: usize, start: f64, end: f64, negate: bool) -> Vec<(f64, f64)> {
    let pts = super::circle_points(cx, cy, r, n, start, end);
    if negate {
        pts
    } else {
        pts.into_iter().map(|(x, y)| (-x, -y)).collect()
    }
}

/// `curlyBraceLeft`, `curlyBraceRight` and `curlyBraces`.
fn curly(ctx: &mut Ctx<'_>, n: &mut N<'_>, which: Brace) -> Option<El> {
    let node_styles = ctx.restyle(n);
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let p = n.pad();
    let neo = ctx.neo();
    let (px, py) = if neo { (18.0, 12.0) } else { (p, p) };
    let (w, h) = if which == Brace::Left {
        (l.w + px, l.h + py)
    } else {
        (
            l.w + if neo { px * 2.0 } else { px },
            l.h + if neo { py * 2.0 } else { py },
        )
    };
    let r = max(&[5.0, h * 0.1]);
    let neg = which != Brace::Right;
    let a = |cx, cy, k, s, e| arc(cx, cy, r, k, s, e, neg);
    let left = || {
        let mut v = a(w / 2.0, -h / 2.0, 30, -90.0, 0.0);
        v.push((-w / 2.0 - r, r));
        v.extend(a(w / 2.0 + r * 2.0, -r, 20, -180.0, -270.0));
        v.extend(a(w / 2.0 + r * 2.0, r, 20, -90.0, -180.0));
        v.push((-w / 2.0 - r, -h / 2.0));
        v.extend(a(w / 2.0, h / 2.0, 20, 0.0, 90.0));
        v
    };
    let right_of_both = || {
        let mut v = a(-w / 2.0 + r + r / 2.0, -h / 2.0, 20, -90.0, -180.0);
        v.push((w / 2.0 - r / 2.0, r));
        v.extend(a(-w / 2.0 - r / 2.0, -r, 20, 0.0, 90.0));
        v.extend(a(-w / 2.0 - r / 2.0, r, 20, -90.0, 0.0));
        v.push((w / 2.0 - r / 2.0, -r));
        v.extend(a(-w / 2.0 + r + r / 2.0, h / 2.0, 30, -180.0, -270.0));
        v
    };
    let (braces, rect_pts): (Vec<Points>, Points) = match which {
        Brace::Left => {
            let mut rp = vec![(w / 2.0, -h / 2.0 - r), (-w / 2.0, -h / 2.0 - r)];
            rp.extend(a(w / 2.0, -h / 2.0, 20, -90.0, 0.0));
            rp.push((-w / 2.0 - r, -r));
            rp.extend(a(w / 2.0 + w * 0.1, -r, 20, -180.0, -270.0));
            rp.extend(a(w / 2.0 + w * 0.1, r, 20, -90.0, -180.0));
            rp.push((-w / 2.0 - r, h / 2.0));
            rp.extend(a(w / 2.0, h / 2.0, 20, 0.0, 90.0));
            rp.push((-w / 2.0, h / 2.0 + r));
            rp.push((w / 2.0, h / 2.0 + r));
            (vec![left()], rp)
        }
        Brace::Right => {
            let mut v = a(w / 2.0, -h / 2.0, 20, -90.0, 0.0);
            v.push((w / 2.0 + r, -r));
            v.extend(a(w / 2.0 + r * 2.0, -r, 20, -180.0, -270.0));
            v.extend(a(w / 2.0 + r * 2.0, r, 20, -90.0, -180.0));
            v.push((w / 2.0 + r, h / 2.0));
            v.extend(a(w / 2.0, h / 2.0, 20, 0.0, 90.0));
            let mut rp = vec![(-w / 2.0, -h / 2.0 - r), (w / 2.0, -h / 2.0 - r)];
            rp.extend(a(w / 2.0, -h / 2.0, 20, -90.0, 0.0));
            rp.push((w / 2.0 + r, -r));
            rp.extend(a(w / 2.0 + r * 2.0, -r, 20, -180.0, -270.0));
            rp.extend(a(w / 2.0 + r * 2.0, r, 20, -90.0, -180.0));
            rp.push((w / 2.0 + r, h / 2.0));
            rp.extend(a(w / 2.0, h / 2.0, 20, 0.0, 90.0));
            rp.push((w / 2.0, h / 2.0 + r));
            rp.push((-w / 2.0, h / 2.0 + r));
            (vec![v], rp)
        }
        Brace::Both => {
            let mut rp = vec![(w / 2.0, -h / 2.0 - r), (-w / 2.0, -h / 2.0 - r)];
            rp.extend(a(w / 2.0, -h / 2.0, 20, -90.0, 0.0));
            rp.push((-w / 2.0 - r, -r));
            rp.extend(a(w / 2.0 + r * 2.0, -r, 20, -180.0, -270.0));
            rp.extend(a(w / 2.0 + r * 2.0, r, 20, -90.0, -180.0));
            rp.push((-w / 2.0 - r, h / 2.0));
            rp.extend(a(w / 2.0, h / 2.0, 20, 0.0, 90.0));
            rp.push((-w / 2.0, h / 2.0 + r));
            rp.push((w / 2.0 - r - r / 2.0, h / 2.0 + r));
            rp.extend(a(-w / 2.0 + r + r / 2.0, -h / 2.0, 20, -90.0, -180.0));
            rp.push((w / 2.0 - r / 2.0, r));
            rp.extend(a(-w / 2.0 - r / 2.0, -r, 20, 0.0, 90.0));
            rp.extend(a(-w / 2.0 - r / 2.0, r, 20, -90.0, 0.0));
            rp.push((w / 2.0 - r / 2.0, -r));
            rp.extend(a(-w / 2.0 + r + r / 2.0, h / 2.0, 30, -180.0, -270.0));
            (vec![left(), right_of_both()], rp)
        }
    };
    let mut g = El::g("text");
    // The rectangle under the braces (stroke-opacity 0), then each brace inserted first.
    let mut rect_shape = rough_path(&path_from_points(&rect_pts), "")?;
    rect_shape.set("stroke-opacity", "0");
    g.children.push(rect_shape);
    for b in braces {
        // `createPathFromPoints(…).replace('Z', '')`.
        let d = path_from_points(&b).replacen('Z', "", 1);
        g.children.insert(0, rough_path(&d, "")?);
    }
    for c in &mut g.children {
        style_paths(c, &node_styles);
    }
    g.at = Some(match which {
        Brace::Left => (r, 0.0),
        Brace::Right => (-r, 0.0),
        Brace::Both => (r - r / 4.0, 0.0),
    });
    l.first(g);
    if which == Brace::Left {
        l.place(-w / 2.0 + r, -h / 2.0 + p / 2.0);
    } else {
        l.place(-w / 2.0 + p / 2.0, -h / 2.0 + p / 2.0);
    }
    n.intersect = Some(Intersect::Polygon(rect_pts.to_vec()));
    Some(l.g)
}
