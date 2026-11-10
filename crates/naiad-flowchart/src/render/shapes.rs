// Ported from @mermaid-js/diagram-flowchart 13.0.0-alpha.2, `src/render/shapes.ts`, which
// upstream ported from Pele's `src/svg/shapes.ts` @ 3a2f075.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// Pele: Copyright (c) 2026 kepano. MIT License (see THIRD_PARTY_NOTICES).

//! Node shapes: size from the label, outline drawn through the writer, and how far the outline
//! sits inside the layout box (so edges meet the outline, not the box).

use naiad_core::svg::{Attrs, PathBuilder, SvgWriter, Value, translate};

use crate::names::SHAPE_GROUPS;

const CORNER: f64 = 12.0;
const CARD_PAD: f64 = 8.0;
const CARD_GAP: f64 = 8.0;
const CARD_ROW: f64 = 20.0;
const CARD_MIN_W: f64 = 80.0;

/// Horizontal and vertical padding.
#[derive(Debug, Clone, Copy, Default)]
pub struct Xy {
    pub x: f64,
    pub y: f64,
}

/// The theme's paddings and radii for shapes.
#[derive(Debug, Clone, Copy, Default)]
pub struct Pads {
    pub node: Xy,
    pub r: f64,
    pub pad: f64,
    pub stadium: Xy,
    pub hexagon: Xy,
    pub hexagon_slant: f64,
    pub subroutine: Xy,
    pub cylinder: Xy,
    pub lean: Xy,
    pub odd: Xy,
    pub ring_gap: f64,
    pub ring_pad: f64,
    pub circle_pad: f64,
    pub circle_min: f64,
}

/// A shape's box and the label's vertical shift.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Size {
    pub w: f64,
    pub h: f64,
    pub dy: f64,
}

const fn sz(w: f64, h: f64, dy: f64) -> Size {
    Size { w, h, dy }
}

/// The shapes drawn by their own code.
const DRAWN: &[&str] = &[
    "rect",
    "rounded",
    "stadium",
    "fr-rect",
    "cyl",
    "lin-cyl",
    "circle",
    "dbl-circ",
    "ellipse",
    "diam",
    "hex",
    "odd",
    "text",
    "sm-circ",
    "f-circ",
    "fr-circ",
    "fork",
    "hourglass",
    "bolt",
    "cross-circ",
    "choice",
    "anchor",
    "lean-r",
    "lean-l",
    "trap-b",
    "trap-t",
    "notch-rect",
    "notch-pent",
    "lin-rect",
    "div-rect",
    "win-pane",
    "tag-rect",
    "st-rect",
    "tri",
    "flip-tri",
    "sl-rect",
    "delay",
    "h-cyl",
    "curv-trap",
    "bow-rect",
    "doc",
    "tag-doc",
    "lin-doc",
    "docs",
    "flag",
    "brace",
    "brace-r",
    "braces",
    "datastore",
    "folder",
    "bucket",
    "console",
    "browser",
    "person",
    "bang",
    "cloud",
    "collapsedGroup",
];

fn def(shape: &str) -> &str {
    if DRAWN.contains(&shape) {
        shape
    } else {
        "rect"
    }
}

/// The shape drawn for a v12 vertex type or `@{ shape }` name; unknown names draw a rectangle.
pub fn canonical_shape(name: Option<&str>) -> String {
    let Some(name) = name else {
        return "rect".into();
    };
    match name {
        "square" => return "rect".into(),
        "round" => return "rounded".into(),
        _ => {}
    }
    if let Some(g) = SHAPE_GROUPS.iter().find(|g| g.contains(&name)) {
        return g[0].to_owned();
    }
    if DRAWN.contains(&name) {
        name.to_owned()
    } else {
        "rect".into()
    }
}

pub fn shape_has_label(shape: &str) -> bool {
    !matches!(
        def(shape),
        "sm-circ"
            | "f-circ"
            | "fr-circ"
            | "fork"
            | "hourglass"
            | "bolt"
            | "cross-circ"
            | "choice"
            | "anchor"
    )
}

pub fn shape_filled(shape: &str) -> bool {
    !matches!(
        def(shape),
        "text" | "anchor" | "brace" | "brace-r" | "braces"
    )
}

/// Whether the shape's `line` paint is a colour, not the gradient.
pub fn uses_plain(shape: &str) -> bool {
    matches!(
        shape,
        "f-circ" | "fr-circ" | "fork" | "lin-doc" | "browser" | "lin-rect" | "div-rect"
    )
}

fn box_size(tw: f64, th: f64, p: &Pads) -> Size {
    sz(tw.max(12.0) + 2.0 * p.node.x, th + 2.0 * p.node.y, 0.0)
}

fn grown(tw: f64, th: f64, p: &Pads, ex: f64, ey: f64, dy: f64, ex_h: f64) -> Size {
    let h = th + 2.0 * p.node.y + ey;
    sz(tw + 2.0 * p.node.x + ex + ex_h * h, h, dy)
}

fn padded(tw: f64, th: f64, pick: Xy, ex: f64, ex_h: f64, each: bool) -> Size {
    let k = if each { 2.0 } else { 1.0 };
    let h = th + k * pick.y;
    sz(tw + k * pick.x + ex + ex_h * h, h, 0.0)
}

fn cap_ry(w: f64) -> f64 {
    12f64.min(6f64.max(w / 14.0))
}

fn cylinder_size(tw: f64, th: f64, p: &Pads, extra: f64) -> Size {
    let w = (tw + p.cylinder.x).max(56.0);
    let ry = cap_ry(w);
    sz(
        w,
        th + p.cylinder.y + 3.0 * ry + extra,
        ry / 2.0 + extra / 2.0,
    )
}

fn tri_size(tw: f64, th: f64, flip: bool) -> Size {
    let w = (1.6 * tw + 40.0).max(80.0);
    let h = (th + 10.0) / (1.0 - (tw + 8.0) / w);
    let dy = h / 2.0 - 10.0 - th / 2.0;
    sz(w, h, if flip { -dy } else { dy })
}

pub fn shape_size(shape: &str, tw: f64, th: f64, p: &Pads) -> Size {
    match def(shape) {
        "rect" | "notch-rect" | "notch-pent" | "tag-rect" | "datastore" => box_size(tw, th, p),
        "rounded" => sz(tw.max(12.0) + 2.0 * p.pad, th + 2.0 * p.pad, 0.0),
        "stadium" => {
            let Xy { x, y } = p.stadium;
            let h = th + y;
            let cap = (h * h - th * th).max(0.0).sqrt();
            sz(
                (tw + h / 4.0 + x).max(1.5 * h).max(tw + x + h - cap),
                h,
                0.0,
            )
        }
        "fr-rect" => padded(tw, th, p.subroutine, 16.0, 0.0, false),
        "cyl" => cylinder_size(tw, th, p, 0.0),
        "lin-cyl" => cylinder_size(tw, th, p, 8.0),
        "circle" => {
            let d = (naiad_core::jsnum::hypot(tw, th) + p.circle_pad).max(p.circle_min);
            sz(d, d, 0.0)
        }
        "dbl-circ" => {
            let d = naiad_core::jsnum::hypot(tw, th) + 2.0 * (p.ring_pad + p.ring_gap);
            sz(d, d, 0.0)
        }
        "ellipse" => sz(tw * 1.3 + 2.0 * p.node.x, th * 1.2 + 2.0 * p.node.y, 0.0),
        "diam" => {
            let s = tw + th + 2.0 * p.pad;
            sz(s, s, 0.0)
        }
        "hex" => {
            let h = th + p.hexagon.y;
            sz(tw + 2.0 * (h / p.hexagon_slant) + p.hexagon.x, h, 0.0)
        }
        "odd" => padded(tw, th, p.odd, 0.0, 0.25, false),
        "text" => sz(tw + 8.0, th + 8.0, 0.0),
        "sm-circ" | "f-circ" => sz(14.0, 14.0, 0.0),
        "fr-circ" => sz(18.0, 18.0, 0.0),
        "fork" => sz(72.0, 8.0, 0.0),
        "hourglass" => sz(32.0, 40.0, 0.0),
        "bolt" => sz(36.0, 56.0, 0.0),
        "cross-circ" => sz(44.0, 44.0, 0.0),
        "choice" => sz(28.0, 28.0, 0.0),
        "anchor" => sz(2.0, 2.0, 0.0),
        "lean-r" | "lean-l" | "trap-b" => padded(tw, th, p.lean, 0.0, 0.5, false),
        "trap-t" => padded(tw, th, p.lean, 0.0, 0.5, true),
        "lin-rect" => grown(tw, th, p, 8.0, 0.0, 0.0, 0.0),
        "div-rect" => grown(tw, th, p, 0.0, 8.0, 4.0, 0.0),
        "win-pane" | "st-rect" => grown(tw, th, p, 8.0, 8.0, 4.0, 0.0),
        "tri" => tri_size(tw, th, false),
        "flip-tri" => tri_size(tw, th, true),
        "sl-rect" => grown(tw, th, p, 0.0, 10.0, 5.0, 0.0),
        "delay" => grown(tw, th, p, 0.0, 0.0, 0.0, 0.25),
        "h-cyl" => {
            let h = th + 2.0 * p.node.y;
            sz(tw + 2.0 * p.node.x + 2.0 * 12f64.min(h / 4.0), h, 0.0)
        }
        "curv-trap" => grown(tw, th, p, 0.0, 0.0, 0.0, 0.6),
        "bow-rect" => grown(tw, th, p, 0.0, 0.0, 0.0, 0.4),
        "doc" | "tag-doc" => grown(tw, th, p, 0.0, 10.0, -5.0, 0.0),
        "lin-doc" => grown(tw, th, p, 8.0, 10.0, -5.0, 0.0),
        "docs" => grown(tw, th, p, 8.0, 18.0, -1.0, 0.0),
        "flag" => grown(tw, th, p, 0.0, 16.0, 0.0, 0.0),
        "brace" | "brace-r" => grown(tw, th, p, 12.0, 0.0, 0.0, 0.0),
        "braces" => grown(tw, th, p, 24.0, 0.0, 0.0, 0.0),
        "folder" => sz(
            (tw + 2.0 * p.node.x).max(64.0),
            th + 2.0 * p.node.y + 8.0,
            4.0,
        ),
        "bucket" => grown(tw, th, p, 20.0, 10.0, 3.0, 0.0),
        "console" | "browser" => sz(
            (tw + 2.0 * p.node.x).max(72.0),
            th + 2.0 * p.node.y + 12.0,
            6.0,
        ),
        "person" => sz(
            (tw + 2.0 * p.node.x).max(56.0),
            th + 2.0 * p.node.y + 26.0,
            13.0,
        ),
        "bang" => grown(tw, th, p, 28.0, 24.0, 0.0, 0.0),
        "cloud" => grown(tw, th, p, 32.0, 24.0, 0.0, 0.0),
        "collapsedGroup" => sz(
            (tw + 2.0 * CARD_PAD).max(CARD_MIN_W),
            th + CARD_GAP + CARD_ROW + 2.0 * CARD_PAD,
            -(CARD_GAP + CARD_ROW) / 2.0,
        ),
        _ => unreachable!("def() returns drawn shapes"),
    }
}

fn flat(w: f64, h: f64, s: bool) -> f64 {
    (if s { h } else { w }) - 2.0 * CORNER
}

fn round_span(w: f64, h: f64, s: bool) -> f64 {
    (if s { h } else { w }) * 0.6
}

/// How far along the flow the shape's straight middle runs (the engine's `span`).
pub fn shape_span(shape: &str, w: f64, h: f64, s: bool) -> f64 {
    let v = match def(shape) {
        "rect" | "rounded" | "fr-rect" | "text" | "notch-rect" | "notch-pent" | "lin-rect"
        | "div-rect" | "win-pane" | "tag-rect" | "datastore" | "console" | "browser"
        | "collapsedGroup" => flat(w, h, s),
        "stadium" => {
            if s {
                h * 0.6
            } else {
                w - h
            }
        }
        "cyl" => {
            if s {
                h - 2.0 * CORNER - 12.0
            } else {
                w * 0.6
            }
        }
        "lin-cyl" => {
            if s {
                h - 2.0 * CORNER - 20.0
            } else {
                w * 0.6
            }
        }
        "circle" | "dbl-circ" | "ellipse" | "diam" | "sm-circ" | "f-circ" | "fr-circ"
        | "cross-circ" => round_span(w, h, s),
        "hex" => {
            if s {
                h * 0.5
            } else {
                w - h / 2.0 - CORNER
            }
        }
        "odd" => {
            if s {
                0.0
            } else {
                w - 2.0 * CORNER
            }
        }
        "fork" => (if s { h } else { w }) - 8.0,
        "lean-r" | "lean-l" | "trap-b" | "trap-t" => {
            if s {
                0.0
            } else {
                w - 2.0 * (h / 4.0) - 2.0 * CORNER
            }
        }
        "st-rect" => (if s { h } else { w }) - 2.0 * CORNER - 8.0,
        _ => 0.0,
    };
    v.max(0.0)
}

fn bulge(t: f64, half: f64, depth: f64) -> f64 {
    let k = 1f64.min(t.abs() / half);
    depth * (1.0 - (1.0 - k * k).sqrt())
}

fn round_inset(w: f64, h: f64, side: u8, t: f64) -> f64 {
    if side & 1 == 1 {
        bulge(t, h / 2.0, w / 2.0)
    } else {
        bulge(t, w / 2.0, h / 2.0)
    }
}

fn corner_inset(len: f64, t: f64, r: f64) -> f64 {
    let k = t.abs() - (len / 2.0 - r);
    if r > 0.0 && k > 0.0 {
        r - (r * r - k.min(r).powi(2)).max(0.0).sqrt()
    } else {
        0.0
    }
}

fn card_radius(w: f64, h: f64, p: &Pads) -> f64 {
    p.r.min(w / 2.0).min(h / 2.0)
}

/// How far inside the layout box the outline is on `side` (0 top, 1 right, 2 bottom, 3 left)
/// at `t` along that side from its middle.
pub fn shape_inset(shape: &str, w: f64, h: f64, side: u8, t: f64, p: &Pads) -> f64 {
    let odd = side & 1 == 1;
    match def(shape) {
        "stadium" => {
            if odd {
                bulge(t, h / 2.0, h / 2.0)
            } else {
                0.0
            }
        }
        "cyl" | "lin-cyl" => {
            if odd {
                0.0
            } else {
                bulge(t, w / 2.0, cap_ry(w))
            }
        }
        "circle" | "dbl-circ" | "ellipse" | "sm-circ" | "f-circ" | "fr-circ" | "cross-circ" => {
            round_inset(w, h, side, t)
        }
        "diam" | "choice" => {
            if odd {
                t.abs() * w / h
            } else {
                t.abs() * h / w
            }
        }
        "hex" => {
            if odd {
                2.0 * t.abs() / p.hexagon_slant
            } else {
                0.0
            }
        }
        "odd" => {
            if side == 3 {
                h / 4.0
            } else {
                0.0
            }
        }
        "hourglass" => {
            if odd {
                w / 2.0
            } else {
                0.0
            }
        }
        "bolt" | "tri" | "flip-tri" => {
            if odd {
                w / 4.0
            } else {
                0.0
            }
        }
        "lean-r" | "lean-l" | "trap-b" | "trap-t" => {
            if odd {
                h / 8.0
            } else {
                0.0
            }
        }
        "sl-rect" => {
            if side == 0 {
                5.0
            } else {
                0.0
            }
        }
        "bow-rect" => {
            if side == 1 {
                h * 0.2
            } else {
                0.0
            }
        }
        "doc" | "tag-doc" | "lin-doc" | "docs" => {
            if side == 2 {
                10.0
            } else {
                0.0
            }
        }
        "flag" => {
            if odd {
                0.0
            } else {
                8.0
            }
        }
        "bucket" => {
            if odd {
                h / 12.0
            } else {
                0.0
            }
        }
        "bang" => 3.0,
        "cloud" => {
            if odd {
                2.0
            } else {
                1.0
            }
        }
        "collapsedGroup" => corner_inset(if odd { h } else { w }, t, card_radius(w, h, p)),
        _ => 0.0,
    }
}

fn none_paint() -> Attrs {
    Attrs::new()
        .with("fill", Value::from("none"))
        .with("stroke", Value::from("none"))
}

fn n(v: f64) -> Value {
    Value::Num(v)
}

fn rect(w: &mut SvgWriter, x: f64, y: f64, ww: f64, hh: f64, a: &Attrs, rx: Option<f64>) {
    let attrs = Attrs::new()
        .with("x", n(x))
        .with("y", n(y))
        .with("width", n(ww))
        .with("height", n(hh))
        .with("rx", rx.map(Value::Num))
        .spread(a);
    w.outline("node", "rect", &attrs);
}

fn centred(w: &mut SvgWriter, ww: f64, hh: f64, a: &Attrs, rx: Option<f64>) {
    rect(w, -ww / 2.0, -hh / 2.0, ww, hh, a, rx);
}

fn poly(w: &mut SvgWriter, points: Vec<f64>, a: &Attrs) {
    let attrs = Attrs::new().with("points", Value::Points(points)).spread(a);
    w.outline("node", "polygon", &attrs);
}

fn circle(
    w: &mut SvgWriter,
    r: f64,
    a: &Attrs,
    role: &'static str,
    cx: Option<f64>,
    cy: Option<f64>,
) {
    let attrs = Attrs::new()
        .with("cx", cx.map(Value::Num))
        .with("cy", cy.map(Value::Num))
        .with("r", n(r))
        .spread(a);
    w.outline(role, "circle", &attrs);
}

fn path(w: &mut SvgWriter, role: &'static str, d: String, a: &Attrs, fill_none: bool) {
    let mut attrs = Attrs::new().with("d", Value::Str(d)).spread(a);
    if fill_none {
        attrs.set("fill", Value::from("none"));
    }
    w.outline(role, "path", &attrs);
}

fn lines(w: &mut SvgWriter, coords: &[f64], a: &Attrs) {
    let mut b = PathBuilder::new();
    let mut i = 0;
    while i + 3 < coords.len() {
        b = b
            .move_to(coords[i], coords[i + 1])
            .line_to(coords[i + 2], coords[i + 3]);
        i += 4;
    }
    path(w, "divider", b.done(), a, true);
}

fn wave(w: &mut SvgWriter, ww: f64, hh: f64, a: &Attrs) {
    let x = ww / 2.0;
    let base = hh / 2.0 - 10.0;
    let q = ww / 4.0;
    let d = PathBuilder::new()
        .move_to(-x, -hh / 2.0)
        .line_to(x, -hh / 2.0)
        .line_to(x, base)
        .quad_to(x - q, base - 12.0, 0.0, base)
        .quad_to(-q, base + 12.0, -x, base)
        .close()
        .done();
    path(w, "node", d, a, false);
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

fn cylinder(w: &mut SvgWriter, ww: f64, hh: f64, a: &Attrs, line: &Attrs, extra: f64) {
    let rx = ww / 2.0;
    let ry = cap_ry(ww);
    let top = -hh / 2.0 + ry;
    let bottom = hh / 2.0 - ry;
    let d = PathBuilder::new()
        .move_to(-rx, top)
        .arc_to(rx, ry, 0.0, false, true, rx, top)
        .line_to(rx, bottom)
        .arc_to(rx, ry, 0.0, false, true, -rx, bottom)
        .close()
        .done();
    path(w, "node", d, a, false);
    let mut b = PathBuilder::new()
        .move_to(-rx, top)
        .arc_to(rx, ry, 0.0, false, false, rx, top);
    if extra != 0.0 {
        b = b
            .move_to(-rx, top + extra)
            .arc_to(rx, ry, 0.0, false, false, rx, top + extra);
    }
    path(w, "divider", b.done(), line, true);
}

fn slanted(w: &mut SvgWriter, ww: f64, hh: f64, a: &Attrs, c: [bool; 4]) {
    let s = hh / 4.0;
    let l = -ww / 2.0;
    let r = ww / 2.0;
    poly(
        w,
        vec![
            if c[0] { l + s } else { l },
            -hh / 2.0,
            if c[1] { r - s } else { r },
            -hh / 2.0,
            if c[2] { r - s } else { r },
            hh / 2.0,
            if c[3] { l + s } else { l },
            hh / 2.0,
        ],
        a,
    );
}

fn rhombus(w: &mut SvgWriter, ww: f64, hh: f64, a: &Attrs) {
    poly(
        w,
        vec![0.0, -hh / 2.0, ww / 2.0, 0.0, 0.0, hh / 2.0, -ww / 2.0, 0.0],
        a,
    );
}

/// `{...line, fill: …}` and the like: `base` with `pairs` set over it.
fn over(base: &Attrs, pairs: &[(&'static str, Option<Value>)]) -> Attrs {
    let mut out = base.clone();
    for (k, v) in pairs {
        out.set(k, v.clone());
    }
    out
}

/// Draws `shape` centred on the origin in a `ww` × `hh` box. `a` paints the outline, `line`
/// the inner lines.
#[allow(clippy::too_many_lines)]
pub fn draw_shape(
    shape: &str,
    w: &mut SvgWriter,
    ww: f64,
    hh: f64,
    a: &Attrs,
    line: &Attrs,
    p: &Pads,
) {
    let stroke = |x: &Attrs| x.get("stroke").cloned();
    let fill_none = Some(Value::from("none"));
    match def(shape) {
        "rect" => centred(w, ww, hh, a, None),
        "rounded" => centred(w, ww, hh, a, Some(p.r.min(hh / 2.0))),
        "stadium" => centred(w, ww, hh, a, Some(hh / 2.0)),
        "fr-rect" => {
            let x = ww / 2.0 - 8.0;
            centred(w, ww, hh, a, None);
            lines(
                w,
                &[-x, -hh / 2.0, -x, hh / 2.0, x, -hh / 2.0, x, hh / 2.0],
                line,
            );
        }
        "cyl" => cylinder(w, ww, hh, a, line, 0.0),
        "lin-cyl" => cylinder(w, ww, hh, a, line, 8.0),
        "circle" | "sm-circ" => circle(w, ww / 2.0, a, "node", None, None),
        "dbl-circ" => {
            circle(w, ww / 2.0, a, "node", None, None);
            circle(
                w,
                (ww / 2.0 - p.ring_gap).max(0.0),
                &over(line, &[("fill", fill_none.clone())]),
                "divider",
                None,
                None,
            );
        }
        "ellipse" => {
            let attrs = Attrs::new()
                .with("rx", n(ww / 2.0))
                .with("ry", n(hh / 2.0))
                .spread(a);
            w.outline("node", "ellipse", &attrs);
        }
        "diam" | "choice" => rhombus(w, ww, hh, a),
        "hex" => {
            let m = hh / p.hexagon_slant;
            let x = ww / 2.0;
            let y = hh / 2.0;
            poly(
                w,
                vec![-x + m, -y, x - m, -y, x, 0.0, x - m, y, -x + m, y, -x, 0.0],
                a,
            );
        }
        "odd" => {
            let x = ww / 2.0;
            let y = hh / 2.0;
            poly(w, vec![-x, -y, x, -y, x, y, -x, y, -x + hh / 4.0, 0.0], a);
        }
        "text" => centred(w, ww, hh, &none_paint(), None),
        "f-circ" => {
            let attrs = Attrs::new()
                .with("stroke", stroke(a))
                .with("stroke-width", line.get("stroke-width").cloned())
                .with("fill", stroke(line))
                .with("filter", a.get("filter").cloned());
            circle(w, ww / 2.0, &attrs, "node", None, None);
        }
        "fr-circ" => {
            circle(w, ww / 2.0, a, "node", None, None);
            circle(
                w,
                ww / 2.0 - 4.0,
                &over(line, &[("fill", stroke(line))]),
                "part",
                None,
                None,
            );
        }
        "fork" => {
            let attrs = over(
                line,
                &[
                    ("stroke", stroke(a)),
                    ("fill", stroke(line)),
                    ("filter", a.get("filter").cloned()),
                ],
            );
            centred(w, ww, hh, &attrs, Some(2.0));
        }
        "hourglass" => poly(
            w,
            vec![
                -ww / 2.0,
                -hh / 2.0,
                ww / 2.0,
                -hh / 2.0,
                -ww / 2.0,
                hh / 2.0,
                ww / 2.0,
                hh / 2.0,
            ],
            a,
        ),
        "bolt" => poly(
            w,
            vec![
                ww * 0.15,
                -hh / 2.0,
                -ww / 2.0,
                hh * 0.08,
                -ww * 0.05,
                hh * 0.08,
                -ww * 0.15,
                hh / 2.0,
                ww / 2.0,
                -hh * 0.08,
                ww * 0.05,
                -hh * 0.08,
            ],
            a,
        ),
        "cross-circ" => {
            let k = (ww / 2.0) * std::f64::consts::FRAC_1_SQRT_2;
            circle(w, ww / 2.0, a, "node", None, None);
            lines(w, &[-k, -k, k, k, k, -k, -k, k], line);
        }
        "anchor" => {}
        "lean-r" => slanted(w, ww, hh, a, [true, false, true, false]),
        "lean-l" => slanted(w, ww, hh, a, [false, true, false, true]),
        "trap-b" => slanted(w, ww, hh, a, [true, true, false, false]),
        "trap-t" => slanted(w, ww, hh, a, [false, false, true, true]),
        "notch-rect" => {
            let x = ww / 2.0;
            let y = hh / 2.0;
            poly(w, vec![-x + 10.0, -y, x, -y, x, y, -x, y, -x, -y + 10.0], a);
        }
        "notch-pent" => {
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
        }
        "lin-rect" => {
            centred(w, ww, hh, a, None);
            lines(
                w,
                &[-ww / 2.0 + 8.0, -hh / 2.0, -ww / 2.0 + 8.0, hh / 2.0],
                line,
            );
        }
        "div-rect" => {
            centred(w, ww, hh, a, None);
            lines(
                w,
                &[-ww / 2.0, -hh / 2.0 + 8.0, ww / 2.0, -hh / 2.0 + 8.0],
                line,
            );
        }
        "win-pane" => {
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
        }
        "tag-rect" => {
            centred(w, ww, hh, a, None);
            lines(
                w,
                &[ww / 2.0 - 12.0, hh / 2.0, ww / 2.0, hh / 2.0 - 12.0],
                line,
            );
        }
        "st-rect" => {
            for i in 0..3 {
                let i = f64::from(i);
                rect(
                    w,
                    -ww / 2.0 + (2.0 - i) * 4.0,
                    -hh / 2.0 + i * 4.0,
                    ww - 8.0,
                    hh - 8.0,
                    a,
                    None,
                );
            }
        }
        "tri" => poly(
            w,
            vec![0.0, -hh / 2.0, ww / 2.0, hh / 2.0, -ww / 2.0, hh / 2.0],
            a,
        ),
        "flip-tri" => poly(
            w,
            vec![-ww / 2.0, -hh / 2.0, ww / 2.0, -hh / 2.0, 0.0, hh / 2.0],
            a,
        ),
        "sl-rect" => poly(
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
        ),
        "delay" => {
            let r = hh / 2.0;
            let d = PathBuilder::new()
                .move_to(-ww / 2.0, -r)
                .line_to(ww / 2.0 - r, -r)
                .arc_to(r, r, 0.0, false, true, ww / 2.0 - r, r)
                .line_to(-ww / 2.0, r)
                .close()
                .done();
            path(w, "node", d, a, false);
        }
        "h-cyl" => {
            let ry = hh / 2.0;
            let rx = 12f64.min(hh / 4.0);
            let l = -ww / 2.0 + rx;
            let r = ww / 2.0 - rx;
            let d = PathBuilder::new()
                .move_to(l, -ry)
                .line_to(r, -ry)
                .arc_to(rx, ry, 0.0, false, true, r, ry)
                .line_to(l, ry)
                .arc_to(rx, ry, 0.0, false, true, l, -ry)
                .close()
                .done();
            path(w, "node", d, a, false);
            let e = PathBuilder::new()
                .move_to(r, -ry)
                .arc_to(rx, ry, 0.0, false, false, r, ry)
                .done();
            path(w, "divider", e, line, true);
        }
        "curv-trap" => {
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
        }
        "bow-rect" => {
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
        }
        "doc" => wave(w, ww, hh, a),
        "tag-doc" => {
            wave(w, ww, hh, a);
            lines(
                w,
                &[ww / 2.0 - 12.0, hh / 2.0 - 14.0, ww / 2.0, hh / 2.0 - 26.0],
                line,
            );
        }
        "lin-doc" => {
            wave(w, ww, hh, a);
            lines(
                w,
                &[-ww / 2.0 + 8.0, -hh / 2.0, -ww / 2.0 + 8.0, hh / 2.0 - 6.0],
                line,
            );
        }
        "docs" => {
            for i in 0..3 {
                let i = f64::from(i);
                w.open(
                    "g",
                    &[(
                        "transform",
                        Some(Value::Str(translate((1.0 - i) * 4.0, (i - 1.0) * 4.0))),
                    )],
                );
                wave(w, ww - 8.0, hh - 8.0, a);
                w.close();
            }
        }
        "flag" => {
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
        }
        "brace" => {
            centred(w, ww, hh, &none_paint(), None);
            brace(w, -ww / 2.0 + 12.0, hh, -1.0, line);
        }
        "brace-r" => {
            centred(w, ww, hh, &none_paint(), None);
            brace(w, ww / 2.0 - 12.0, hh, 1.0, line);
        }
        "braces" => {
            centred(w, ww, hh, &none_paint(), None);
            brace(w, -ww / 2.0 + 12.0, hh, -1.0, line);
            brace(w, ww / 2.0 - 12.0, hh, 1.0, line);
        }
        "datastore" => {
            centred(w, ww, hh, &over(a, &[("stroke", fill_none.clone())]), None);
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
        }
        "folder" => {
            let x = ww / 2.0;
            let y = hh / 2.0;
            let tab = (ww * 0.4).min(48.0);
            poly(
                w,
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
                ],
                a,
            );
        }
        "bucket" => {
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
        }
        "console" => {
            let x = -ww / 2.0;
            let y = -hh / 2.0;
            centred(w, ww, hh, a, None);
            lines(
                w,
                &[
                    x,
                    y + 12.0,
                    -x,
                    y + 12.0,
                    x + 7.0,
                    y + 4.0,
                    x + 10.0,
                    y + 6.5,
                    x + 10.0,
                    y + 6.5,
                    x + 7.0,
                    y + 9.0,
                    x + 13.0,
                    y + 9.0,
                    x + 17.0,
                    y + 9.0,
                ],
                line,
            );
        }
        "browser" => {
            centred(w, ww, hh, a, None);
            lines(
                w,
                &[-ww / 2.0, -hh / 2.0 + 12.0, ww / 2.0, -hh / 2.0 + 12.0],
                line,
            );
            for i in 0..3 {
                circle(
                    w,
                    1.5,
                    &over(line, &[("fill", fill_none.clone())]),
                    "mark",
                    Some(-ww / 2.0 + 8.0 + f64::from(i) * 7.0),
                    Some(-hh / 2.0 + 6.0),
                );
            }
        }
        "person" => {
            rect(w, -ww / 2.0, -hh / 2.0 + 26.0, ww, hh - 26.0, a, Some(12.0));
            circle(w, 13.0, a, "node", None, Some(-hh / 2.0 + 14.0));
        }
        "bang" => {
            let mut pts = Vec::with_capacity(56);
            for i in 0..28 {
                let angle = std::f64::consts::PI * f64::from(i) / 14.0 - std::f64::consts::PI / 2.0;
                let k = if i % 2 == 0 { 1.0 } else { 0.82 };
                pts.push(angle.cos() * (ww / 2.0) * k);
                pts.push(angle.sin() * (hh / 2.0) * k);
            }
            poly(w, pts, a);
        }
        "cloud" => {
            let x = ww / 2.0;
            let y = hh / 2.0;
            let r = y * 0.55;
            let d = PathBuilder::new()
                .move_to(-x + r, y)
                .arc_to(r, r, 0.0, false, true, -x + r * 0.6, -y * 0.1)
                .arc_to(x * 0.42, y * 0.7, 0.0, false, true, -x * 0.1, -y * 0.72)
                .arc_to(x * 0.4, y * 0.62, 0.0, false, true, x * 0.62, -y * 0.42)
                .arc_to(r * 1.05, r * 1.05, 0.0, false, true, x - r, y)
                .close()
                .done();
            path(w, "node", d, a, false);
        }
        "collapsedGroup" => {
            let x = -ww / 2.0;
            let y = -hh / 2.0;
            rect(w, x, y, ww, hh, a, Some(card_radius(ww, hh, p)));
            let th = hh - CARD_GAP - CARD_ROW - 2.0 * CARD_PAD;
            let sy = y + CARD_PAD + th + CARD_GAP;
            let sep = Attrs::new()
                .with("class", Value::from("collapsed-separator"))
                .with("x1", n(x + CARD_PAD))
                .with("y1", n(sy))
                .with("x2", n(x + ww - CARD_PAD))
                .with("y2", n(sy))
                .with("stroke", stroke(line))
                .with("stroke-width", n(0.75))
                .with("stroke-dasharray", Value::from("3,3"));
            w.outline("divider", "line", &sep);
            for i in -1..=1 {
                let dot = Attrs::new()
                    .with("class", Value::from("collapsed-indicator"))
                    .with("cx", n(f64::from(i) * 10.0))
                    .with("cy", n(sy + CARD_ROW / 2.0))
                    .with("r", n(2.5))
                    .with("fill", stroke(line))
                    .with("opacity", n(0.6));
                w.outline("mark", "circle", &dot);
            }
        }
        _ => unreachable!("def() returns drawn shapes"),
    }
}
