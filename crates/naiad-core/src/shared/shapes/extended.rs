// Ported from @mermaid-js/shared 13.0.0-beta.5, `src/shapes/extended.ts`, which upstream
// ported from Pele's `src/svg/shapes.ts` @ 3a2f075.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// Pele: Copyright (c) 2026 kepano. MIT License (see THIRD_PARTY_NOTICES).

//! The shapes v12.2 added by name (`@{ shape: … }`) and the ones it draws for other diagrams'
//! nodes, which only flowchart draws: each one's size from its label, its drawer, and how far
//! its outline sits inside the layout box.

use std::f64::consts::{FRAC_1_SQRT_2, PI};

use super::Shape;
use super::basic::{draw_cylinder, rhombus_inset, rhombus_points, wave_inset};
use super::kit::{
    Barrel, CORNER, Frame, Pads, Size, WAVE_DEPTH, box_size, bulge, cap_inset, centred,
    circle_outline, cylinder_size, draw_circle, draw_rect, ellipse_polygon, flat, grown, lines,
    none_paint, path, person_figure, person_size, poly, polygon_inset, queue_path, queue_rim,
    queue_rx, round_inset, round_span, rounded_rect_polygon, sz, wave, wave_dip,
};
use super::outline::{Outline, cloud_outline, outline_box, outline_points};
use crate::jsmath;
use crate::svg::{Attrs, PathBuilder, SvgWriter, Value, translate};

fn n(v: f64) -> Value {
    Value::Num(v)
}

fn brace(w: &mut SvgWriter, x: f64, hh: f64, dir: f64, line: &Attrs) {
    let y = hh / 2.0;
    let k = 6.0 * dir;
    let d = PathBuilder::new()
        .move_to(x, -y)
        .quad_to(x + k, -y, x + k, -y + 6.0)
        .line_to(x + k, -6.0)
        .quad_to(x + k, 0.0, x + 2.0 * k, 0.0)
        .quad_to(x + k, 0.0, x + k, 6.0)
        .line_to(x + k, y - 6.0)
        .quad_to(x + k, y, x, y)
        .done();
    path(w, "node", d, line, true);
}

/// v12's triangle (#395): as wide as it is tall, `h = label width + padding + label height`,
/// the label at the base (at the top when flipped) with half the padding below it.
fn tri_size(tw: f64, th: f64, flip: bool, pad: f64) -> Size {
    let h = tw + pad + th;
    let dy = h / 2.0 - th / 2.0 - pad / 2.0;
    sz(h, h, if flip { -dy } else { dy })
}

/// How far a triangle's outline is inside its box: on the slanted sides by how far along them
/// `t` is from the apex end, and on the apex's own side by how far `t` is across.
fn tri_inset(flip: bool, w: f64, h: f64, side: u8, t: f64) -> f64 {
    if side & 1 == 1 {
        let from_apex = h.min(0f64.max(if flip { h / 2.0 + t } else { h / 2.0 - t }));
        return (w / 2.0) * (from_apex / h);
    }
    if side == if flip { 2 } else { 0 } {
        h.min((2.0 * h * t.abs()) / w)
    } else {
        0.0
    }
}

/// Each layer of a stacked rectangle is offset this far from the one behind it.
const STACK_RECT: f64 = 5.0;
/// Each layer of a stacked document.
const STACK_DOC: f64 = 10.0;

/// Three layers, back to front, each `s` further left and down: how far the union is inside
/// the box on `side` at `t`.
fn stack_inset(s: f64, drop: f64, w: f64, h: f64, side: u8, t: f64) -> f64 {
    let sideways = side & 1 == 1;
    let half = (if sideways { h } else { w }) / 2.0;
    let at = half.min((-half).max(t));
    let lo = |i: f64| {
        if sideways {
            -h / 2.0 + i * s
        } else {
            -w / 2.0 + (2.0 - i) * s
        }
    };
    let hi = |i: f64| {
        if sideways {
            h / 2.0 - (2.0 - i) * s - drop
        } else {
            w / 2.0 - i * s
        }
    };
    let back = side == 0 || side == 1;
    let mut best = if back { 0.0 } else { 2.0 };
    let mut gap = f64::INFINITY;
    for k in 0..3 {
        let k = f64::from(k);
        let i = if back { k } else { 2.0 - k };
        let g = (lo(i) - at).max(at - hi(i)).max(0.0);
        if g < gap {
            gap = g;
            best = i;
        }
    }
    if back { best * s } else { (2.0 - best) * s }
}

/// How far the bottom of a stack of documents is inside the box at `t`: the lowest of the
/// layers' waves there.
fn stacked_document_bottom(s: f64, w: f64, h: f64, t: f64) -> f64 {
    let half = (w - 2.0 * s) / 2.0;
    // An end past the corner of the box takes the corner, as `stack_inset` does.
    let at = (w / 2.0).min((-w / 2.0).max(t));
    let mut lowest = f64::NEG_INFINITY;
    for i in 0..3 {
        let i = f64::from(i);
        let x = at - (1.0 - i) * s;
        if x.abs() > half {
            continue;
        }
        lowest = lowest.max(h / 2.0 - WAVE_DEPTH - (2.0 - i) * s + wave_dip(x, half));
    }
    h / 2.0 - lowest
}

/// v12 `lin-cyl`: a cylinder with a second rim.
pub const LINED_CYLINDER: Shape = Shape {
    inset: Some(|w, h, side, t, _| cap_inset(w, h, side, t)),
    span: Some(|w, h, s| if s { h - 2.0 * CORNER - 20.0 } else { w * 0.6 }),
    ..Shape::new(
        |tw, th, p| cylinder_size(tw, th, p.cylinder, 8.0, 56.0),
        |w, ww, hh, a, line, _| draw_cylinder(w, ww, hh, 8.0, a, line),
    )
};

const ROUND: Shape = Shape {
    inset: Some(|w, h, side, t, _| round_inset(w, h, side, t)),
    span: Some(round_span),
    ..Shape::blank(box_size)
};

/// `ellipse`.
pub const ELLIPSE: Shape = Shape {
    size: |tw, th, p| sz(tw * 1.3 + 2.0 * p.node.x, th * 1.2 + 2.0 * p.node.y, 0.0),
    draw: |w, ww, hh, a, _, _| {
        let attrs = Attrs::new()
            .with("rx", n(ww / 2.0))
            .with("ry", n(hh / 2.0))
            .spread(a);
        w.outline("node", "ellipse", &attrs);
    },
    ..ROUND
};

/// `text`: a bare box.
pub const TEXT: Shape = Shape {
    bare: true,
    span: Some(flat),
    ..Shape::new(
        |tw, th, _| sz(tw + 8.0, th + 8.0, 0.0),
        |w, ww, hh, _, _, _| centred(w, ww, hh, &none_paint(), None),
    )
};

/// `sm-circ`.
pub const SMALL_CIRCLE: Shape = Shape {
    symbol: true,
    outline: Some(circle_outline),
    no_label: true,
    size: |_, _, _| sz(14.0, 14.0, 0.0),
    draw: |w, ww, _, a, _, _| draw_circle(w, ww / 2.0, a, "node", None, None),
    ..ROUND
};

/// `f-circ`: the outline's stroke, filled with the line colour.
pub const FILLED_CIRCLE: Shape = Shape {
    symbol: true,
    outline: Some(circle_outline),
    no_label: true,
    plain: true,
    size: |_, _, _| sz(14.0, 14.0, 0.0),
    draw: |w, ww, _, a, line, _| {
        let attrs = Attrs::new()
            .with("stroke", a.get("stroke").cloned())
            .with("stroke-width", line.get("stroke-width").cloned())
            .with("fill", line.get("stroke").cloned())
            .with("filter", a.get("filter").cloned());
        draw_circle(w, ww / 2.0, &attrs, "node", None, None);
    },
    ..ROUND
};

/// `fr-circ`.
pub const FRAMED_CIRCLE: Shape = Shape {
    symbol: true,
    outline: Some(circle_outline),
    no_label: true,
    plain: true,
    size: |_, _, _| sz(18.0, 18.0, 0.0),
    draw: |w, ww, _, a, line, _| {
        draw_circle(w, ww / 2.0, a, "node", None, None);
        let inner = line.clone().with("fill", line.get("stroke").cloned());
        draw_circle(w, ww / 2.0 - 4.0, &inner, "part", None, None);
    },
    ..ROUND
};

/// A small shape's span: 4 kept clear at each end, so edges on a short side still separate.
fn narrow(w: f64, h: f64, s: bool) -> f64 {
    (if s { h } else { w }) - 8.0
}

/// `fork`: v12 forkJoin, 70 × 10, filled plain and stroked like the outline.
pub const FORK: Shape = Shape {
    symbol: true,
    outline: Some(|w, h, _| {
        vec![vec![
            -w / 2.0,
            -h / 2.0,
            w / 2.0,
            -h / 2.0,
            w / 2.0,
            h / 2.0,
            -w / 2.0,
            h / 2.0,
        ]]
    }),
    no_label: true,
    plain: true,
    span: Some(narrow),
    ..Shape::new(
        |_, _, _| sz(70.0, 10.0, 0.0),
        |w, ww, hh, a, line, _| {
            let attrs = line
                .clone()
                .with("stroke", a.get("stroke").cloned())
                .with("fill", line.get("stroke").cloned())
                .with("filter", a.get("filter").cloned());
            centred(w, ww, hh, &attrs, Some(2.0));
        },
    )
};

fn hourglass_points(w: f64, h: f64, _: &Pads) -> Vec<f64> {
    vec![
        -w / 2.0,
        -h / 2.0,
        w / 2.0,
        -h / 2.0,
        -w / 2.0,
        h / 2.0,
        w / 2.0,
        h / 2.0,
    ]
}

/// `hourglass`.
pub const HOURGLASS: Shape = Shape {
    symbol: true,
    points: Some(hourglass_points),
    no_label: true,
    inset: Some(|w, h, side, t, p| polygon_inset(&hourglass_points(w, h, p), w, h, side, t)),
    span: Some(narrow),
    ..Shape::new(
        |_, _, _| sz(32.0, 40.0, 0.0),
        |w, ww, hh, a, _, p| poly(w, hourglass_points(ww, hh, p), a),
    )
};

fn bolt_points(w: f64, h: f64, _: &Pads) -> Vec<f64> {
    vec![
        w * 0.15,
        -h / 2.0,
        -w / 2.0,
        h * 0.08,
        -w * 0.05,
        h * 0.08,
        -w * 0.15,
        h / 2.0,
        w / 2.0,
        -h * 0.08,
        w * 0.05,
        -h * 0.08,
    ]
}

/// `bolt`.
pub const BOLT: Shape = Shape {
    symbol: true,
    points: Some(bolt_points),
    no_label: true,
    inset: Some(|w, h, side, t, p| polygon_inset(&bolt_points(w, h, p), w, h, side, t)),
    span: Some(round_span),
    ..Shape::new(
        |_, _, _| sz(36.0, 56.0, 0.0),
        |w, ww, hh, a, _, p| poly(w, bolt_points(ww, hh, p), a),
    )
};

/// `cross-circ`.
pub const CROSSED_CIRCLE: Shape = Shape {
    symbol: true,
    outline: Some(circle_outline),
    no_label: true,
    size: |_, _, _| sz(44.0, 44.0, 0.0),
    draw: |w, ww, _, a, line, _| {
        let k = (ww / 2.0) * FRAC_1_SQRT_2;
        draw_circle(w, ww / 2.0, a, "node", None, None);
        lines(w, &[-k, -k, k, k, k, -k, -k, k], line);
    },
    ..ROUND
};

/// v12's `choice` (state diagrams): a small diamond without a label.
pub const CHOICE: Shape = Shape {
    symbol: true,
    no_label: true,
    inset: Some(rhombus_inset),
    span: Some(round_span),
    points: Some(rhombus_points),
    ..Shape::new(
        |_, _, _| sz(28.0, 28.0, 0.0),
        |w, ww, hh, a, _, p| poly(w, rhombus_points(ww, hh, p), a),
    )
};

/// v12's `anchor`: a point edges can meet, drawn as nothing.
pub const ANCHOR: Shape = Shape {
    symbol: true,
    no_label: true,
    bare: true,
    ..Shape::blank(|_, _, _| sz(2.0, 2.0, 0.0))
};

/// `notch-rect`.
pub const NOTCHED_RECT: Shape = Shape {
    span: Some(flat),
    ..Shape::new(box_size, |w, ww, hh, a, _, _| {
        let x = ww / 2.0;
        let y = hh / 2.0;
        poly(w, vec![-x + 10.0, -y, x, -y, x, y, -x, y, -x, -y + 10.0], a);
    })
};

/// `notch-pent`.
pub const NOTCHED_PENTAGON: Shape = Shape {
    span: Some(flat),
    ..Shape::new(box_size, |w, ww, hh, a, _, _| {
        let x = ww / 2.0;
        let y = hh / 2.0;
        poly(
            w,
            vec![
                -x + 10.0,
                -y,
                x - 10.0,
                -y,
                x,
                -y + 10.0,
                x,
                y,
                -x,
                y,
                -x,
                -y + 10.0,
            ],
            a,
        );
    })
};

/// `lin-rect`.
pub const LINED_RECT: Shape = Shape {
    plain: true,
    span: Some(flat),
    ..Shape::new(
        |tw, th, p| grown(tw, th, p, 8.0, 0.0, 0.0, 0.0),
        |w, ww, hh, a, line, _| {
            centred(w, ww, hh, a, None);
            lines(
                w,
                &[-ww / 2.0 + 8.0, -hh / 2.0, -ww / 2.0 + 8.0, hh / 2.0],
                line,
            );
        },
    )
};

/// `div-rect`.
pub const DIVIDED_RECT: Shape = Shape {
    plain: true,
    span: Some(flat),
    ..Shape::new(
        |tw, th, p| grown(tw, th, p, 0.0, 8.0, 4.0, 0.0),
        |w, ww, hh, a, line, _| {
            centred(w, ww, hh, a, None);
            lines(
                w,
                &[-ww / 2.0, -hh / 2.0 + 8.0, ww / 2.0, -hh / 2.0 + 8.0],
                line,
            );
        },
    )
};

/// `win-pane`.
pub const WINDOW_PANE: Shape = Shape {
    span: Some(flat),
    ..Shape::new(
        |tw, th, p| grown(tw, th, p, 8.0, 8.0, 4.0, 0.0),
        |w, ww, hh, a, line, _| {
            centred(w, ww, hh, a, None);
            lines(
                w,
                &[
                    -ww / 2.0 + 8.0,
                    -hh / 2.0,
                    -ww / 2.0 + 8.0,
                    hh / 2.0,
                    -ww / 2.0,
                    -hh / 2.0 + 8.0,
                    ww / 2.0,
                    -hh / 2.0 + 8.0,
                ],
                line,
            );
        },
    )
};

/// `tag-rect`.
pub const TAGGED_RECT: Shape = Shape {
    span: Some(flat),
    ..Shape::new(box_size, |w, ww, hh, a, line, _| {
        centred(w, ww, hh, a, None);
        lines(
            w,
            &[ww / 2.0 - 12.0, hh / 2.0, ww / 2.0, hh / 2.0 - 12.0],
            line,
        );
    })
};

/// `st-rect`: three rectangles, the label on the front one.
pub const STACKED_RECT: Shape = Shape {
    inset: Some(|w, h, side, t, _| stack_inset(STACK_RECT, 0.0, w, h, side, t)),
    span: Some(|w, h, s| (if s { h } else { w }) - 2.0 * CORNER - 2.0 * STACK_RECT),
    ..Shape::new(
        |tw, th, p| Size {
            dx: -STACK_RECT,
            ..grown(
                tw,
                th,
                p,
                2.0 * STACK_RECT,
                2.0 * STACK_RECT,
                STACK_RECT,
                0.0,
            )
        },
        |w, ww, hh, a, _, _| {
            let s = STACK_RECT;
            for i in 0..3 {
                let i = f64::from(i);
                draw_rect(
                    w,
                    -ww / 2.0 + (2.0 - i) * s,
                    -hh / 2.0 + i * s,
                    ww - 2.0 * s,
                    hh - 2.0 * s,
                    None,
                    a,
                );
            }
        },
    )
};

/// `tri`.
pub const TRIANGLE: Shape = Shape {
    inset: Some(|w, h, side, t, _| tri_inset(false, w, h, side, t)),
    span: Some(flat),
    ..Shape::new(
        |tw, th, p| tri_size(tw, th, false, p.pad),
        |w, ww, hh, a, _, _| {
            poly(
                w,
                vec![0.0, -hh / 2.0, ww / 2.0, hh / 2.0, -ww / 2.0, hh / 2.0],
                a,
            );
        },
    )
};

/// `flip-tri`.
pub const FLIPPED_TRIANGLE: Shape = Shape {
    inset: Some(|w, h, side, t, _| tri_inset(true, w, h, side, t)),
    span: Some(flat),
    ..Shape::new(
        |tw, th, p| tri_size(tw, th, true, p.pad),
        |w, ww, hh, a, _, _| {
            poly(
                w,
                vec![-ww / 2.0, -hh / 2.0, ww / 2.0, -hh / 2.0, 0.0, hh / 2.0],
                a,
            );
        },
    )
};

/// `sl-rect`: the top falls 10 from left to right, 5 inside the box at the middle.
pub const SLOPED_RECT: Shape = Shape {
    inset: Some(|w, _, side, t, _| {
        if side == 0 {
            5.0 - (10.0 * (-w / 2.0).max((w / 2.0).min(t))) / w
        } else {
            0.0
        }
    }),
    span: Some(flat),
    ..Shape::new(
        |tw, th, p| grown(tw, th, p, 0.0, 10.0, 5.0, 0.0),
        |w, ww, hh, a, _, _| {
            poly(
                w,
                vec![
                    -ww / 2.0,
                    -hh / 2.0 + 10.0,
                    ww / 2.0,
                    -hh / 2.0,
                    ww / 2.0,
                    hh / 2.0,
                    -ww / 2.0,
                    hh / 2.0,
                ],
                a,
            );
        },
    )
};

/// `delay`: the right end is a half circle of radius H / 2.
pub const DELAY: Shape = Shape {
    inset: Some(|w, h, side, t, _| {
        let r = h / 2.0;
        match side {
            3 => 0.0,
            1 => bulge(t, r, r),
            _ => bulge(0f64.max(t - w / 2.0 + r), r, r),
        }
    }),
    span: Some(flat),
    ..Shape::new(
        |tw, th, p| grown(tw, th, p, 0.0, 0.0, 0.0, 0.25),
        |w, ww, hh, a, _, _| {
            let r = hh / 2.0;
            let d = PathBuilder::new()
                .move_to(-ww / 2.0, -r)
                .line_to(ww / 2.0 - r, -r)
                .arc_to(r, r, 0.0, false, true, ww / 2.0 - r, r)
                .line_to(-ww / 2.0, r)
                .close()
                .done();
            path(w, "node", d, a, false);
        },
    )
};

/// v12 `h-cyl`: a cylinder on its side, its caps half ellipses `queue_rx` deep.
pub const HORIZONTAL_CYLINDER: Shape = Shape {
    inset: Some(|w, h, side, t, _| {
        let rx = queue_rx(h);
        if side & 1 == 1 {
            bulge(t, h / 2.0, rx)
        } else {
            bulge(0f64.max(t.abs() - w / 2.0 + rx), rx, h / 2.0)
        }
    }),
    span: Some(|w, h, s| if s { h * 0.6 } else { w - 2.0 * CORNER }),
    ..Shape::new(
        |tw, th, p| {
            let h = th + 2.0 * p.node.y;
            sz(tw + 2.0 * p.node.x + 2.0 * queue_rx(h), h, 0.0)
        },
        |w, ww, hh, a, line, _| {
            let ry = hh / 2.0;
            let rx = queue_rx(hh);
            let barrel = Barrel {
                left: -ww / 2.0 + rx,
                right: ww / 2.0 - rx,
                top: -ry,
                bottom: ry,
                rx,
                ry,
            };
            path(w, "node", queue_path(&barrel), a, false);
            path(w, "divider", queue_rim(&barrel), line, true);
        },
    )
};

/// `curv-trap`: a point on the left, `k` deep, and a half ellipse `k` deep on the right.
pub const CURVED_TRAPEZOID: Shape = Shape {
    inset: Some(|w, h, side, t, _| {
        let k = h * 0.3;
        let x = w / 2.0;
        let y = h / 2.0;
        if side & 1 == 1 {
            return if side == 1 {
                bulge(t, y, k)
            } else {
                k * 1f64.min(t.abs() / y)
            };
        }
        if t < k - x {
            y.min((y * (k - x - t)) / k)
        } else {
            bulge(0f64.max(t - x + k), k, y)
        }
    }),
    span: Some(flat),
    ..Shape::new(
        |tw, th, p| grown(tw, th, p, 0.0, 0.0, 0.0, 0.6),
        |w, ww, hh, a, _, _| {
            let x = ww / 2.0;
            let y = hh / 2.0;
            let k = hh * 0.3;
            let d = PathBuilder::new()
                .move_to(-x + k, -y)
                .line_to(x - k, -y)
                .arc_to(k, y, 0.0, false, true, x - k, y)
                .line_to(-x + k, y)
                .line_to(-x, 0.0)
                .close()
                .done();
            path(w, "node", d, a, false);
        },
    )
};

/// `bow-rect`: both ends half ellipses `k` deep, bowed out on the left and in on the right.
pub const BOW_RECT: Shape = Shape {
    inset: Some(|w, h, side, t, _| {
        let k = h * 0.2;
        if side & 1 == 1 {
            return if side == 1 {
                k - bulge(t, h / 2.0, k)
            } else {
                bulge(t, h / 2.0, k)
            };
        }
        bulge((t + w / 2.0 - k).min(0.0), k, h / 2.0)
    }),
    span: Some(flat),
    ..Shape::new(
        |tw, th, p| grown(tw, th, p, 0.0, 0.0, 0.0, 0.4),
        |w, ww, hh, a, _, _| {
            let x = ww / 2.0;
            let y = hh / 2.0;
            let k = hh * 0.2;
            let d = PathBuilder::new()
                .move_to(-x + k, -y)
                .line_to(x, -y)
                .arc_to(k, y, 0.0, false, false, x, y)
                .line_to(-x + k, y)
                .arc_to(k, y, 0.0, false, true, -x + k, -y)
                .close()
                .done();
            path(w, "node", d, a, false);
        },
    )
};

/// v12 `doc`: a box whose bottom is a wave.
pub const DOC: Shape = Shape {
    inset: Some(wave_inset),
    span: Some(flat),
    ..Shape::new(
        |tw, th, p| grown(tw, th, p, 0.0, 10.0, -5.0, 0.0),
        |w, ww, hh, a, _, _| wave(w, ww, hh, a),
    )
};

/// `tag-doc`.
pub const TAGGED_DOCUMENT: Shape = Shape {
    draw: |w, ww, hh, a, line, _| {
        wave(w, ww, hh, a);
        lines(
            w,
            &[ww / 2.0 - 12.0, hh / 2.0 - 14.0, ww / 2.0, hh / 2.0 - 26.0],
            line,
        );
    },
    ..DOC
};

/// `docs`: three documents, the label on the front one.
pub const STACKED_DOCUMENT: Shape = Shape {
    span: Some(|w, h, s| (if s { h } else { w }) - 2.0 * CORNER - 2.0 * STACK_DOC),
    inset: Some(|w, h, side, t, _| {
        if side == 2 {
            stacked_document_bottom(STACK_DOC, w, h, t)
        } else {
            stack_inset(STACK_DOC, WAVE_DEPTH, w, h, side, t)
        }
    }),
    ..Shape::new(
        |tw, th, p| Size {
            dx: -STACK_DOC,
            ..grown(
                tw,
                th,
                p,
                2.0 * STACK_DOC,
                2.0 * STACK_DOC + WAVE_DEPTH,
                STACK_DOC - WAVE_DEPTH / 2.0,
                0.0,
            )
        },
        |w, ww, hh, a, _, _| {
            let s = STACK_DOC;
            for i in 0..3 {
                let i = f64::from(i);
                w.open(
                    "g",
                    &[(
                        "transform",
                        Some(Value::Str(translate((1.0 - i) * s, (i - 1.0) * s))),
                    )],
                );
                wave(w, ww - 2.0 * s, hh - 2.0 * s, a);
                w.close();
            }
        },
    )
};

/// `flag`: the waves are 8 inside the box and rise and fall 5 about that.
pub const FLAG: Shape = Shape {
    inset: Some(|w, _, side, t, _| {
        let u = 1f64.min((2.0 * t.abs()) / w);
        if side & 1 == 1 {
            0.0
        } else {
            8.0 + 20.0 * u * (1.0 - u) * if (side == 0) == (t < 0.0) { -1.0 } else { 1.0 }
        }
    }),
    span: Some(flat),
    ..Shape::new(
        |tw, th, p| grown(tw, th, p, 0.0, 16.0, 0.0, 0.0),
        |w, ww, hh, a, _, _| {
            let x = ww / 2.0;
            let y = hh / 2.0 - 8.0;
            let q = ww / 4.0;
            let d = PathBuilder::new()
                .move_to(-x, -y)
                .quad_to(-x + q, -y - 10.0, 0.0, -y)
                .quad_to(x - q, -y + 10.0, x, -y)
                .line_to(x, y)
                .quad_to(x - q, y + 10.0, 0.0, y)
                .quad_to(-x + q, y - 10.0, -x, y)
                .close()
                .done();
            path(w, "node", d, a, false);
        },
    )
};

/// `brace`.
pub const BRACE_LEFT: Shape = Shape {
    bare: true,
    span: Some(flat),
    ..Shape::new(
        |tw, th, p| grown(tw, th, p, 12.0, 0.0, 0.0, 0.0),
        |w, ww, hh, _, line, _| {
            centred(w, ww, hh, &none_paint(), None);
            brace(w, -ww / 2.0 + 12.0, hh, -1.0, line);
        },
    )
};

/// `brace-r`.
pub const BRACE_RIGHT: Shape = Shape {
    draw: |w, ww, hh, _, line, _| {
        centred(w, ww, hh, &none_paint(), None);
        brace(w, ww / 2.0 - 12.0, hh, 1.0, line);
    },
    ..BRACE_LEFT
};

/// `braces`.
pub const BRACES: Shape = Shape {
    size: |tw, th, p| grown(tw, th, p, 24.0, 0.0, 0.0, 0.0),
    draw: |w, ww, hh, _, line, _| {
        centred(w, ww, hh, &none_paint(), None);
        brace(w, -ww / 2.0 + 12.0, hh, -1.0, line);
        brace(w, ww / 2.0 - 12.0, hh, 1.0, line);
    },
    ..BRACE_LEFT
};

/// `datastore`.
pub const DATASTORE: Shape = Shape {
    span: Some(flat),
    ..Shape::new(box_size, |w, ww, hh, a, line, _| {
        centred(
            w,
            ww,
            hh,
            &a.clone().with("stroke", Value::from("none")),
            None,
        );
        lines(
            w,
            &[
                -ww / 2.0,
                -hh / 2.0,
                ww / 2.0,
                -hh / 2.0,
                -ww / 2.0,
                hh / 2.0,
                ww / 2.0,
                hh / 2.0,
            ],
            line,
        );
    })
};

fn folder_points(w: f64, h: f64, _: &Pads) -> Vec<f64> {
    let x = w / 2.0;
    let y = h / 2.0;
    let tab = (w * 0.4).min(48.0);
    vec![
        -x,
        -y,
        -x + tab,
        -y,
        -x + tab + 8.0,
        -y + 8.0,
        x,
        -y + 8.0,
        x,
        y,
        -x,
        y,
    ]
}

/// `folder`.
pub const FOLDER: Shape = Shape {
    inset: Some(|w, h, side, t, p| polygon_inset(&folder_points(w, h, p), w, h, side, t)),
    span: Some(flat),
    ..Shape::new(
        |tw, th, p| {
            sz(
                (tw + 2.0 * p.node.x).max(64.0),
                th + 2.0 * p.node.y + 8.0,
                4.0,
            )
        },
        |w, ww, hh, a, _, p| poly(w, folder_points(ww, hh, p), a),
    )
};

/// `bucket`: rims 5 deep, the sides drawn in by H / 6 from the top rim to the bottom one.
pub const BUCKET: Shape = Shape {
    inset: Some(|w, h, side, t, _| {
        if side & 1 == 1 {
            return (1f64.min(0f64.max((t + h / 2.0 - 5.0) / (h - 10.0))) * h) / 6.0;
        }
        bulge(
            t,
            if side != 0 {
                w / 2.0 - h / 6.0
            } else {
                w / 2.0
            },
            5.0,
        )
    }),
    span: Some(|w, h, s| (if s { h } else { w - h / 3.0 }) - 2.0 * CORNER),
    ..Shape::new(
        |tw, th, p| grown(tw, th, p, 20.0, 10.0, 3.0, 0.0),
        |w, ww, hh, a, line, _| {
            let x = ww / 2.0;
            let y = hh / 2.0;
            let t = hh / 6.0;
            let d = PathBuilder::new()
                .move_to(-x, -y + 5.0)
                .arc_to(x, 5.0, 0.0, false, true, x, -y + 5.0)
                .line_to(x - t, y - 5.0)
                .arc_to(x - t, 5.0, 0.0, false, true, -x + t, y - 5.0)
                .close()
                .done();
            path(w, "node", d, a, false);
            let e = PathBuilder::new()
                .move_to(-x, -y + 5.0)
                .arc_to(x, 5.0, 0.0, false, false, x, -y + 5.0)
                .done();
            path(w, "divider", e, line, true);
        },
    )
};

/// v12's console and browser windows: rounded 12, at least 90 wide, `band` over the label.
fn window_size(band: f64, tw: f64, th: f64, p: &Pads) -> Size {
    sz(
        (tw + 2.0 * p.pad).max(90.0),
        th + 2.0 * p.pad + band,
        band / 2.0,
    )
}

/// v12 `consoleWindow`: the prompt `>_` in the top left, as text in the border colour.
pub const TERMINAL: Shape = Shape {
    plain: true,
    span: Some(flat),
    ..Shape::new(
        |tw, th, p| window_size(20.0, tw, th, p),
        |w, ww, hh, a, line, _| {
            centred(w, ww, hh, a, Some(12.0));
            let attrs = Attrs::new()
                .with("x", n(-ww / 2.0 + 12.0))
                .with("y", n(-hh / 2.0 + 16.0))
                .with("font-family", Value::from("monospace"))
                .with("font-weight", Value::from("bold"))
                .with("font-size", n(14.0))
                .with("fill", line.get("stroke").cloned());
            w.open("text", &attrs);
            w.text(">_");
            w.close();
        },
    )
};

/// v12 `browser`: an 18 high bar of three dots and an address bar, in the border colour.
pub const BROWSER: Shape = Shape {
    plain: true,
    span: Some(flat),
    ..Shape::new(
        |tw, th, p| window_size(18.0, tw, th, p),
        |w, ww, hh, a, line, _| {
            let x = -ww / 2.0;
            let y = -hh / 2.0;
            centred(w, ww, hh, a, Some(12.0));
            lines(w, &[x, y + 18.0, -x, y + 18.0], line);
            let dot = Attrs::new()
                .with("fill", line.get("stroke").cloned())
                .with("stroke", Value::from("none"));
            for i in 0..3 {
                draw_circle(
                    w,
                    2.5,
                    &dot,
                    "mark",
                    Some(x + 12.0 + f64::from(i) * 9.0),
                    Some(y + 9.0),
                );
            }
            let bar = Attrs::new()
                .with("x", n(x + 44.0))
                .with("y", n(y + 4.0))
                .with("width", n((ww - 56.0).max(10.0)))
                .with("height", n(10.0))
                .with("rx", n(3.0))
                .spread(line)
                .with("fill", Value::from("none"))
                .with("opacity", n(0.6));
            w.outline("divider", "rect", &bar);
        },
    )
};

/// `person`: a head over a body in c4model.com's proportions (#683).
pub const PERSON: Shape = Shape {
    // The head and the body, for an end beside the head or below the body's corners.
    outline: Some(|w, h, _| {
        let (r, body_top) = person_figure(w, h);
        vec![
            ellipse_polygon(0.0, -h / 2.0 + r, r, r, 64),
            rounded_rect_polygon(-w / 2.0, body_top, w, h / 2.0 - body_top, CORNER),
        ]
    }),
    // Ends on top spread over the head, ends on the sides along the body and into its top
    // corners.
    inset: Some(|w, h, side, t, _| {
        let (r, body_top) = person_figure(w, h);
        let k = CORNER.min(body_top + CORNER - t);
        if side & 1 == 1 {
            return if k > 0.0 {
                CORNER - (CORNER * CORNER - k * k).sqrt()
            } else {
                0.0
            };
        }
        if side != 0 {
            return 0.0;
        }
        if t.abs() < r {
            bulge(t, r, r)
        } else {
            body_top + h / 2.0
        }
    }),
    span: Some(|w, h, s| {
        let (r, body_top) = person_figure(w, h);
        if s { -2.0 * body_top - CORNER } else { 1.2 * r }
    }),
    ..Shape::new(
        |tw, th, p| {
            let w = (tw + 2.0 * p.node.x).max(56.0);
            let (h, dy) = person_size(w, th + 2.0 * p.node.y);
            sz(w, h, dy)
        },
        |w, ww, hh, a, _, _| {
            let (r, body_top) = person_figure(ww, hh);
            draw_rect(
                w,
                -ww / 2.0,
                body_top,
                ww,
                hh / 2.0 - body_top,
                Some(CORNER),
                a,
            );
            draw_circle(w, r, a, "node", None, Some(-hh / 2.0 + r));
        },
    )
};

fn bang_points(w: f64, h: f64) -> Vec<f64> {
    let mut pts = Vec::with_capacity(56);
    for i in 0..28 {
        let angle = (PI * f64::from(i)) / 14.0 - PI / 2.0;
        let k = if i % 2 == 0 { 1.0 } else { 0.82 };
        pts.push(jsmath::cos(angle) * (w / 2.0) * k);
        pts.push(jsmath::sin(angle) * (h / 2.0) * k);
    }
    pts
}

/// `bang`: ends stop on the polygon through the spikes' tips, so an arrowhead never reaches
/// into a notch.
pub const BANG: Shape = Shape {
    outline: Some(|w, h, _| vec![bang_points(w, h)]),
    inset: Some(|w, h, side, t, _| {
        let tips: Vec<f64> = bang_points(w, h)
            .into_iter()
            .enumerate()
            .filter(|(i, _)| i % 4 < 2)
            .map(|(_, v)| v)
            .collect();
        polygon_inset(&tips, w, h, side, t)
    }),
    span: Some(round_span),
    ..Shape::new(
        |tw, th, p| grown(tw, th, p, 28.0, 24.0, 0.0, 0.0),
        |w, ww, hh, a, _, _| poly(w, bang_points(ww, hh), a),
    )
};

/// v12's cloud round a frame and how far it moves to centre the box it covers at 0.
fn placed_cloud(f: Frame) -> (Outline, f64, f64, f64, f64) {
    let o = cloud_outline(f.w, f.h);
    let b = outline_box(&o);
    (
        o,
        b.x1 - b.x0,
        b.y1 - b.y0,
        -(b.x0 + b.x1) / 2.0,
        -(b.y0 + b.y1) / 2.0,
    )
}

fn cloud_frame(w: f64, h: f64, p: &Pads) -> Frame {
    p.frame.unwrap_or(Frame { w, h })
}

/// v12 `cloud`: ten arcs round the label and its padding (the frame), which bulge out of it;
/// the node is the box they cover, the label at the frame's centre (as mindmap's cloud). Edge
/// ends stop on the arcs, each in 16 straight pieces.
pub const CLOUD: Shape = Shape {
    outline: Some(|w, h, p| {
        let (o, _, _, dx, dy) = placed_cloud(cloud_frame(w, h, p));
        vec![outline_points(&o, 64, dx, dy)]
    }),
    inset: Some(|w, h, side, t, p| {
        let (o, _, _, dx, dy) = placed_cloud(cloud_frame(w, h, p));
        polygon_inset(&outline_points(&o, 16, dx, dy), w, h, side, t)
    }),
    span: Some(round_span),
    ..Shape::new(
        |tw, th, p| {
            let frame = Frame {
                w: tw + p.pad,
                h: th + p.pad,
            };
            let (_, w, h, dx, dy) = placed_cloud(frame);
            Size {
                w,
                h,
                dy,
                dx,
                frame: Some(frame),
            }
        },
        |w, ww, hh, a, _, p| {
            let (o, _, _, dx, dy) = placed_cloud(cloud_frame(ww, hh, p));
            let mut d = PathBuilder::new().move_to(o.start.x + dx, o.start.y + dy);
            for c in &o.arcs {
                d = d.arc_to(c.rx, c.ry, c.rotation, c.large, c.sweep, c.x + dx, c.y + dy);
            }
            path(w, "node", d.close().done(), a, false);
        },
    )
};
