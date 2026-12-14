// Ported from @mermaid-js/shared 13.0.0-beta.3, `src/shapes/basic.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The shapes more than one diagram draws: v12's bracket shapes and a few more.

use super::Shape;
use super::kit::{
    Barrel, CORNER, Pads, RULE, Size, TIP_STEPS, WAVE_DEPTH, box_size, bulge, cap_inset, cap_ry,
    centred, cylinder_path, cylinder_rim, cylinder_size, draw_circle, draw_poly, draw_rect, flat,
    flat_across, frame_lines, grown, lines, outline_inset, padded, path, poly, ring, round_inset,
    round_span, rounded_polygon, sz, wave, wave_dip,
};
use crate::svg::{Attrs, SvgWriter, Value};

/// v12 `rect` (`[ ]`).
pub const RECT: Shape = Shape {
    span: Some(flat),
    ..Shape::new(box_size, |w, ww, hh, a, _, _| centred(w, ww, hh, a, None))
};

/// v12 `roundedRect` (`( )`): the diagram's `padding` per side in every theme.
pub const ROUNDED: Shape = Shape {
    span: Some(flat),
    ..Shape::new(
        |tw, th, p| sz(tw.max(12.0) + 2.0 * p.pad, th + 2.0 * p.pad, 0.0),
        |w, ww, hh, a, _, p| centred(w, ww, hh, a, Some(p.r.min(hh / 2.0))),
    )
};

/// v12 `stadium` (`([ ])`).
pub const STADIUM: Shape = Shape {
    // Top and bottom: flat between the caps, then round with them (an end a layout puts on a
    // cap, as TALA can, D785).
    inset: Some(|w, h, side, t, _| {
        if side & 1 == 1 {
            bulge(t, h / 2.0, h / 2.0)
        } else {
            bulge(
                crate::jsnum::max(0.0, t.abs() - (w - h) / 2.0),
                h / 2.0,
                h / 2.0,
            )
        }
    }),
    span: Some(|w, h, s| if s { h * 0.6 } else { w - h }),
    // v12 stadiumDimensions: room for the label inside the caps, at least 1.5 × the height.
    ..Shape::new(
        |tw, th, p| {
            let (x, y) = (p.stadium.x, p.stadium.y);
            let h = th + y;
            let cap = (h * h - th * th).max(0.0).sqrt();
            sz(
                (tw + h / 4.0 + x).max(1.5 * h).max(tw + x + h - cap),
                h,
                0.0,
            )
        },
        |w, ww, hh, a, _, _| centred(w, ww, hh, a, Some(hh / 2.0)),
    )
};

/// v12 `subroutine` (`[[ ]]`): the padding inside the two 8px frames.
pub const FRAMED_RECT: Shape = Shape {
    span: Some(flat),
    ..Shape::new(
        |tw, th, p| padded(tw, th, p.subroutine, 16.0, 0.0, false),
        |w, ww, hh, a, line, _| {
            centred(w, ww, hh, a, None);
            frame_lines(w, ww, hh, line);
        },
    )
};

/// An upright cylinder `ww` × `hh` about the origin, with the rim of its top cap (and
/// `extra`'s).
pub fn draw_cylinder(w: &mut SvgWriter, ww: f64, hh: f64, extra: f64, a: &Attrs, line: &Attrs) {
    let rx = ww / 2.0;
    let ry = cap_ry(ww);
    let barrel = Barrel {
        left: -rx,
        right: rx,
        top: -hh / 2.0 + ry,
        bottom: hh / 2.0 - ry,
        rx,
        ry,
    };
    path(w, "node", cylinder_path(&barrel), a, false);
    path(w, "divider", cylinder_rim(&barrel, extra), line, true);
}

/// v12 `cylinder` (`[( )]`).
pub const CYLINDER: Shape = Shape {
    inset: Some(|w, h, side, t, _| cap_inset(w, h, side, t)),
    span: Some(|w, h, s| if s { h - 2.0 * CORNER - 12.0 } else { w * 0.6 }),
    ..Shape::new(
        |tw, th, p| cylinder_size(tw, th, p.cylinder, 0.0, 56.0),
        |w, ww, hh, a, line, _| draw_cylinder(w, ww, hh, 0.0, a, line),
    )
};

/// v12 `circle` (`(( ))`).
pub const CIRCLE: Shape = Shape {
    inset: Some(|w, h, side, t, _| round_inset(w, h, side, t)),
    span: Some(round_span),
    ..Shape::new(
        |tw, th, p| {
            let d = crate::jsnum::max(crate::jsnum::hypot(tw, th) + p.circle_pad, p.circle_min);
            sz(d, d, 0.0)
        },
        |w, ww, _, a, _, _| draw_circle(w, ww / 2.0, a, "node", None, None),
    )
};

/// v12 `doublecircle` (`((( )))`).
pub const DOUBLE_CIRCLE: Shape = Shape {
    inset: Some(|w, h, side, t, _| round_inset(w, h, side, t)),
    span: Some(round_span),
    // v12: the inner ring clears the label diagonal by ringPad, the outer ring is ringGap out.
    ..Shape::new(
        |tw, th, p| {
            let d = crate::jsnum::hypot(tw, th) + 2.0 * (p.ring_pad + p.ring_gap);
            sz(d, d, 0.0)
        },
        |w, ww, _, a, line, p| {
            draw_circle(w, ww / 2.0, a, "node", None, None);
            ring(w, (ww / 2.0 - p.ring_gap).max(0.0), line);
        },
    )
};

/// A diamond with its points at the middle of each side.
pub fn rhombus_points(w: f64, h: f64, _: &Pads) -> Vec<f64> {
    vec![0.0, -h / 2.0, w / 2.0, 0.0, 0.0, h / 2.0, -w / 2.0, 0.0]
}

/// A diamond's inset.
pub fn rhombus_inset(w: f64, h: f64, side: u8, t: f64, _: &Pads) -> f64 {
    if side & 1 == 1 {
        (t.abs() * w) / h
    } else {
        (t.abs() * h) / w
    }
}

/// Whether the theme rounds a diamond's tips: a `diamondRadius` above 0.
fn rounds(p: &Pads) -> bool {
    p.diamond_r > 0.0
}

/// The diamond as drawn: its tips rounded by the theme's `diamondRadius` (D909), sharp at 0.
pub fn diamond_outline(w: f64, h: f64, p: &Pads) -> Vec<Vec<f64>> {
    let points = rhombus_points(w, h, p);
    vec![if rounds(p) {
        rounded_polygon(&points, p.diamond_r, TIP_STEPS)
    } else {
        points
    }]
}

/// [`rhombus_inset`] for rounded tips: what [`outline_inset`] finds on [`diamond_outline`],
/// without building the polygon for each end. Along a straight side it is the rhombus's own
/// inset. Across the near tip it is the chord of the tip's curve the end falls on
/// (`rounded_polygon` draws the curve in `TIP_STEPS` chords). An end over one of the two far
/// tips, which the layouts' span never reaches, is left to [`outline_inset`].
fn rounded_rhombus_inset(w: f64, h: f64, side: u8, t: f64, p: &Pads) -> f64 {
    // `along` the side from its middle to a far tip, `deep` from the side to the centre.
    let (along, deep) = if side & 1 == 1 {
        (h / 2.0, w / 2.0)
    } else {
        (w / 2.0, h / 2.0)
    };
    let k = (p.diamond_r / crate::jsnum::hypot(along, deep)).min(0.5);
    let at = t.abs();
    if at > along * (1.0 - k) {
        return outline_inset(&diamond_outline(w, h, p), w, h, side, t);
    }
    if at >= along * k {
        return (at * deep) / along;
    }
    // The curve's parameter at `t` (the curve is linear in it along the side), and its chord.
    let steps = TIP_STEPS as f64;
    let u = (t / (along * k) + 1.0) / 2.0;
    let i = (u * steps).floor().min(steps - 1.0);
    let depth = |v: f64| deep * k * (1.0 - 2.0 * v + 2.0 * v * v);
    let (d0, d1) = (depth(i / steps), depth((i + 1.0) / steps));
    d0 + (d1 - d0) * (u * steps - i)
}

/// [`rhombus_inset`] as the theme draws the diamond's tips.
fn diamond_inset(w: f64, h: f64, side: u8, t: f64, p: &Pads) -> f64 {
    if rounds(p) {
        rounded_rhombus_inset(w, h, side, t, p)
    } else {
        rhombus_inset(w, h, side, t, p)
    }
}

/// v12 `question` (`{ }`): a square rhombus, side = label width + label height + 2 × padding.
/// Its tips are rounded by the theme's `diamondRadius` (D909): they stand back from the box, so
/// an end at a tip meets the curve.
pub const DIAMOND: Shape = Shape {
    inset: Some(diamond_inset),
    span: Some(round_span),
    points: Some(rhombus_points),
    outline: Some(diamond_outline),
    ..Shape::new(
        |tw, th, p| {
            let s = tw + th + 2.0 * p.pad;
            sz(s, s, 0.0)
        },
        |w, ww, hh, a, _, p| draw_poly(w, "node", rhombus_points(ww, hh, p), p.diamond_r, a),
    )
};

fn hexagon_points(w: f64, h: f64, p: &Pads) -> Vec<f64> {
    let m = h / p.hexagon_slant;
    let x = w / 2.0;
    let y = h / 2.0;
    vec![-x + m, -y, x - m, -y, x, 0.0, x - m, y, -x + m, y, -x, 0.0]
}

/// v12 `hexagon` (`{{ }}`) with the axes corrected (D151): X padding to the width, Y to the
/// height.
pub const HEXAGON: Shape = Shape {
    inset: Some(|_, _, side, t, p| {
        if side & 1 == 1 {
            (2.0 * t.abs()) / p.hexagon_slant
        } else {
            0.0
        }
    }),
    span: Some(|w, h, s| if s { h * 0.5 } else { w - h / 2.0 - CORNER }),
    points: Some(hexagon_points),
    ..Shape::new(
        |tw, th, p| {
            let h = th + p.hexagon.y;
            sz(tw + 2.0 * (h / p.hexagon_slant) + p.hexagon.x, h, 0.0)
        },
        |w, ww, hh, a, _, p| poly(w, hexagon_points(ww, hh, p), a),
    )
};

fn odd_points(w: f64, h: f64, _: &Pads) -> Vec<f64> {
    let x = w / 2.0;
    let y = h / 2.0;
    vec![-x, -y, x, -y, x, y, -x, y, -x + h / 4.0, 0.0]
}

/// v12 `rect_left_inv_arrow` (`> ]`).
pub const ODD: Shape = Shape {
    // The notch on the left is H / 4 deep at the middle and runs out at the corners.
    inset: Some(|_, h, side, t, _| {
        if side == 3 {
            (h / 4.0) * (1.0 - 1f64.min((2.0 * t.abs()) / h))
        } else {
            0.0
        }
    }),
    span: Some(|w, h, s| flat_across(0.0, w, h, s)),
    points: Some(odd_points),
    ..Shape::new(
        |tw, th, p| padded(tw, th, p.odd, 0.0, 0.25, false),
        |w, ww, hh, a, _, p| poly(w, odd_points(ww, hh, p), a),
    )
};

/// How far a slanted side is inside the box at `t`: H / 4 at a cut corner, nothing at the
/// other, in a straight line between them.
fn lean_inset(cuts: [bool; 4], h: f64, side: u8, t: f64) -> f64 {
    let [tl, tr, br, bl] = cuts;
    if side & 1 == 0 {
        return 0.0;
    }
    let down = 1f64.min(0f64.max(t / h + 0.5));
    let (top, bottom) = if side == 1 { (tr, br) } else { (tl, bl) };
    (h / 4.0) * ((if top { 1.0 - down } else { 0.0 }) + (if bottom { down } else { 0.0 }))
}

fn slanted_points(cuts: [bool; 4], w: f64, h: f64) -> Vec<f64> {
    let [tl, tr, br, bl] = cuts;
    let s = h / 4.0;
    let l = -w / 2.0;
    let r = w / 2.0;
    vec![
        if tl { l + s } else { l },
        -h / 2.0,
        if tr { r - s } else { r },
        -h / 2.0,
        if br { r - s } else { r },
        h / 2.0,
        if bl { l + s } else { l },
        h / 2.0,
    ]
}

fn lean_size(tw: f64, th: f64, p: &Pads) -> Size {
    padded(tw, th, p.lean, 0.0, 0.5, false)
}

fn lean_span(w: f64, h: f64, s: bool) -> f64 {
    flat_across(h / 4.0, w, h, s)
}

/// A box with some corners cut in by a quarter of its height: the lean and trapezoid shapes.
macro_rules! slanted {
    ($cuts:expr, $size:expr) => {
        Shape {
            inset: Some(|_, h, side, t, _| lean_inset($cuts, h, side, t)),
            span: Some(lean_span),
            points: Some(|w, h, _| slanted_points($cuts, w, h)),
            ..Shape::new($size, |w, ww, hh, a, _, _| {
                poly(w, slanted_points($cuts, ww, hh), a)
            })
        }
    };
}

/// v12 `lean_right` (`[/ /]`).
pub const LEAN_RIGHT: Shape = slanted!([true, false, true, false], lean_size);
/// v12 `lean_left` (`[\ \]`).
pub const LEAN_LEFT: Shape = slanted!([false, true, false, true], lean_size);
/// v12 `trapezoid` (`[/ \]`).
pub const TRAPEZOID_BOTTOM: Shape = slanted!([true, true, false, false], lean_size);
/// v12 `inv_trapezoid` (`[\ /]`), which pads each side.
pub const TRAPEZOID_TOP: Shape = slanted!([false, false, true, true], |tw, th, p| padded(
    tw, th, p.lean, 0.0, 0.5, true
));

/// A document's wave: its outline is about 10 inside the box along the bottom.
pub fn wave_inset(w: f64, _h: f64, side: u8, t: f64, _: &Pads) -> f64 {
    if side == 2 {
        WAVE_DEPTH - wave_dip(t, w / 2.0)
    } else {
        0.0
    }
}

// A rounded corner of radius r on a side of length `len`: how far in the outline is at `t`.
fn corner_inset(len: f64, t: f64, r: f64) -> f64 {
    let k = t.abs() - (len / 2.0 - r);
    if r > 0.0 && k > 0.0 {
        r - (r * r - k.min(r).powi(2)).max(0.0).sqrt()
    } else {
        0.0
    }
}

// The collapsed-subgraph card (v12 collapsedGroup): fixed padding, gap and indicator row.
const CARD_PAD: f64 = 8.0;
const CARD_GAP: f64 = 8.0;
const CARD_ROW: f64 = 20.0;
const CARD_MIN_W: f64 = 80.0;

fn card_radius(w: f64, h: f64, p: &Pads) -> f64 {
    p.r.min(w / 2.0).min(h / 2.0)
}

/// v12 `lin-doc`: a document with a rule down its left side.
pub const LINED_DOCUMENT: Shape = Shape {
    plain: true,
    inset: Some(wave_inset),
    span: Some(flat),
    ..Shape::new(
        |tw, th, p| grown(tw, th, p, RULE, WAVE_DEPTH, -WAVE_DEPTH / 2.0, 0.0),
        |w, ww, hh, a, line, _| {
            wave(w, ww, hh, a);
            lines(
                w,
                &[
                    -ww / 2.0 + RULE,
                    -hh / 2.0,
                    -ww / 2.0 + RULE,
                    hh / 2.0 - 6.0,
                ],
                line,
            );
        },
    )
};

/// v12's collapsedGroup: a rounded card, the label above a dashed separator and an indicator
/// row of three dots. Padding is v12's fixed 8, not the theme's; `line` carries clusterBorder.
pub const COLLAPSED_GROUP: Shape = Shape {
    span: Some(flat),
    inset: Some(|w, h, side, t, p| {
        corner_inset(if side & 1 == 1 { h } else { w }, t, card_radius(w, h, p))
    }),
    ..Shape::new(
        |tw, th, _| {
            sz(
                (tw + 2.0 * CARD_PAD).max(CARD_MIN_W),
                th + CARD_GAP + CARD_ROW + 2.0 * CARD_PAD,
                -(CARD_GAP + CARD_ROW) / 2.0,
            )
        },
        draw_collapsed,
    )
};

fn draw_collapsed(w: &mut SvgWriter, ww: f64, hh: f64, a: &Attrs, line: &Attrs, p: &Pads) {
    let x = -ww / 2.0;
    let y = -hh / 2.0;
    draw_rect(w, x, y, ww, hh, Some(card_radius(ww, hh, p)), a);
    let th = hh - CARD_GAP - CARD_ROW - 2.0 * CARD_PAD;
    let sy = y + CARD_PAD + th + CARD_GAP;
    let stroke = line.get("stroke").cloned();
    let sep = Attrs::new()
        .with("class", Value::from("collapsed-separator"))
        .with("x1", Value::Num(x + CARD_PAD))
        .with("y1", Value::Num(sy))
        .with("x2", Value::Num(x + ww - CARD_PAD))
        .with("y2", Value::Num(sy))
        .with("stroke", stroke.clone())
        .with("stroke-width", Value::Num(0.75))
        .with("stroke-dasharray", Value::from("3,3"));
    w.outline("divider", "line", &sep);
    for i in -1..=1 {
        let dot = Attrs::new()
            .with("class", Value::from("collapsed-indicator"))
            .with("cx", Value::Num(f64::from(i) * 10.0))
            .with("cy", Value::Num(sy + CARD_ROW / 2.0))
            .with("r", Value::Num(2.5))
            .with("fill", stroke.clone())
            .with("opacity", Value::Num(0.6));
        w.outline("mark", "circle", &dot);
    }
}
