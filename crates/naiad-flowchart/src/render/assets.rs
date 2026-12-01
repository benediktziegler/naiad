// Ported from @mermaid-js/diagram-flowchart 13.0.0-alpha.4, `src/render/assets.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Image and icon nodes: the asset box with its label above or below it.

use naiad_core::icons::Glyph;
use naiad_core::svg::{Attrs, SecurityLevel, SvgWriter, Value, check_image_url, translate};
use naiad_core::text::Inline;
use naiad_core::theme::Theme;
use naiad_core::{Diagnostic, Range};

use super::View;
use super::shapes::Size;
use crate::model::Vertex;

const IMG: f64 = 80.0;
const ICON: f64 = 48.0;
const GAP: f64 = 6.0;
const FRAME_GAP: f64 = 8.0;
/// A rounded frame's corner radius (v12's `iconRounded`).
const ROUNDED: f64 = 5.0;

fn asset(v: Option<f64>, fallback: f64) -> f64 {
    match v {
        Some(v) if v > 0.0 && v <= 4000.0 => v,
        _ => fallback,
    }
}

/// Whether an icon has a frame.
fn framed(v: &Vertex) -> bool {
    v.img.is_none() && matches!(v.form.as_deref(), Some("circle" | "square" | "rounded"))
}

/// The square an icon's frame fills (D685): the glyph's square plus half of `pad`
/// (`flowchart.padding`) for `square` and `rounded`; for `circle`, the glyph's diagonal plus half
/// of `pad`. An icon without a frame, and an image, keep their asset's height.
fn frame_size(v: &Vertex, pad: f64) -> f64 {
    let size = asset(v.asset_height, if v.img.is_some() { IMG } else { ICON });
    if !framed(v) {
        return size;
    }
    (if v.form.as_deref() == Some("circle") {
        size * std::f64::consts::SQRT_2
    } else {
        size
    }) + pad / 2.0
}

/// The box of an image or icon node: the asset, or an icon's frame, with its label above or
/// below it, 6 px apart, or 8 from a frame. `pad` is `flowchart.padding`.
pub fn asset_size(v: &Vertex, tw: f64, th: f64, pad: f64) -> Size {
    let aw = asset(v.asset_width, if v.img.is_some() { IMG } else { ICON });
    let ah = frame_size(v, pad);
    let gap = if framed(v) { FRAME_GAP } else { GAP };
    let top = v.pos.as_deref() == Some("t");
    Size {
        w: aw.max(if framed(v) { ah } else { 0.0 }).max(tw + 8.0),
        h: ah + if th > 0.0 { th + gap } else { 0.0 },
        dy: if th > 0.0 {
            ((if top { -1.0 } else { 1.0 }) * (ah + gap)) / 2.0
        } else {
            0.0
        },
        dx: 0.0,
        frame: None,
    }
}

// The asset box sits above or below the label (`pos: t` puts the label on top).
fn asset_top(view: &View, size: f64) -> f64 {
    if view.label.height == 0.0 {
        return -size / 2.0;
    }
    if view.vertex.and_then(|v| v.pos.as_deref()) == Some("t") {
        view.h / 2.0 - size
    } else {
        -view.h / 2.0
    }
}

/// The label's band, from the frame (`top` to `bottom`) to the far side of the box; none
/// without a label.
fn label_band(view: &View, top: f64, bottom: f64) -> Option<(f64, f64)> {
    if view.label.height == 0.0 {
        return None;
    }
    Some(if view.vertex.and_then(|v| v.pos.as_deref()) == Some("t") {
        (-view.h / 2.0, top)
    } else {
        (bottom, view.h / 2.0)
    })
}

/// How far an edge end on a side of a framed icon's box (0 top, 1 right, 2 bottom, 3 left),
/// `t` along the side from its middle, moves in to meet the frame: the outline is the frame and
/// the label's band, the box's full width. An icon without a frame keeps its box (0).
pub fn icon_inset(view: &View, side: u8, t: f64, pad: f64) -> f64 {
    let Some(v) = view.vertex else { return 0.0 };
    if !framed(v) {
        return 0.0;
    }
    let size = frame_size(v, pad);
    let r = size / 2.0;
    let cy = asset_top(view, size) + r;
    let half = view.h / 2.0;
    let band = label_band(view, cy - r, cy + r);
    let circle = v.form.as_deref() == Some("circle");
    // Half the frame's chord on the line `d` from its centre, or None if the line misses it.
    let chord = |d: f64| {
        if d.abs() > r {
            None
        } else if circle {
            Some((r * r - d * d).sqrt())
        } else {
            Some(r)
        }
    };
    if side & 1 == 1 {
        let c = chord(t - cy);
        let in_band = band.is_some_and(|(a, b)| t >= a && t <= b);
        return match c {
            Some(c) if !in_band => view.w / 2.0 - c,
            _ => 0.0,
        };
    }
    let mut ys = Vec::with_capacity(4);
    if let Some(c) = chord(t) {
        ys.extend([cy - c, cy + c]);
    }
    if let Some((a, b)) = band {
        ys.extend([a, b]);
    }
    if ys.is_empty() {
        return 0.0;
    }
    if side == 0 {
        ys.iter().copied().fold(f64::INFINITY, f64::min) + half
    } else {
        half - ys.iter().copied().fold(f64::NEG_INFINITY, f64::max)
    }
}

pub fn draw_image(
    w: &mut SvgWriter,
    view: &View,
    url: &str,
    level: SecurityLevel,
    warnings: &mut Vec<Diagnostic>,
) {
    let v = view.vertex.expect("an image node has a vertex");
    let href = check_image_url(url, level, warnings);
    let aw = asset(v.asset_width, IMG);
    let ah = asset(v.asset_height, IMG);
    let Some(href) = href else { return };
    let attrs = Attrs::new()
        .with("href", Value::Str(href))
        .with("x", Value::Num(-aw / 2.0))
        .with("y", Value::Num(asset_top(view, ah)))
        .with("width", Value::Num(aw))
        .with("height", Value::Num(ah))
        .with(
            "preserveAspectRatio",
            Value::from(if v.constraint.as_deref() == Some("on") {
                "xMidYMid meet"
            } else {
                "none"
            }),
        );
    w.leaf("image", &attrs);
}

/// The frame, when the icon has a form, then the glyph the icons extension has for it, centred
/// in the frame. With the glyph the frame is borderless (its stroke is its fill) and the glyph
/// takes `paint`: its `color`, or under `useGradient` the gradient on its `currentColor` paints.
/// Without one the frame keeps its outline, and it warns as [`icon_missed`].
pub fn draw_icon(w: &mut SvgWriter, view: &View, a: &Attrs, paint: &str, theme: &Theme, pad: f64) {
    let v = view.vertex.expect("an icon node has a vertex");
    let size = asset(v.asset_height, ICON);
    let frame = frame_size(v, pad);
    let top = asset_top(view, frame);
    let found = theme.icon(v.icon.as_deref().unwrap_or(""), size, None, Some(paint));
    let glyph = match found {
        Glyph::Drawn(g) => Some(g),
        Glyph::None => {
            icon_missed(theme.inline(), true);
            None
        }
        Glyph::Unresolved => {
            icon_missed(theme.inline(), false);
            None
        }
    };
    let mut f = a.clone();
    if glyph.is_some() {
        f.set("stroke", a.get("fill").cloned());
    }
    if v.form.as_deref() == Some("circle") {
        let attrs = Attrs::new()
            .with("cy", Value::Num(top + frame / 2.0))
            .with("r", Value::Num(frame / 2.0))
            .spread(&f);
        w.outline("node", "circle", &attrs);
    } else if framed(v) {
        let attrs = Attrs::new()
            .with("x", Value::Num(-frame / 2.0))
            .with("y", Value::Num(top))
            .with("width", Value::Num(frame))
            .with("height", Value::Num(frame))
            .with(
                "rx",
                (v.form.as_deref() == Some("rounded")).then_some(Value::Num(ROUNDED)),
            )
            .spread(&f);
        w.outline("node", "rect", &attrs);
    }
    let Some(glyph) = glyph else { return };
    w.open(
        "g",
        &[(
            "transform",
            Some(Value::Str(translate(
                -size / 2.0,
                top + (frame - size) / 2.0,
            ))),
        )],
    );
    w.fragment(&glyph);
    w.close();
}

/// When an icon shape's glyph is not drawn: there is no icons extension, or it has no glyph
/// for it (`missing`), and flowchart says `ICON_NOT_RENDERED` itself; or the extension reported
/// it unresolved and says `ICON_NOT_RENDERED`, naming it. Beside it, for one alpha, the
/// deprecated alias `ICON_UNAVAILABLE`. Both go through the render's deduplicating warnings.
fn icon_missed(inline: &Inline, missing: bool) {
    if inline.icons().is_none() {
        inline.warn(Diagnostic::warning(
            "ICON_NOT_RENDERED",
            "Icons are not rendered without an icons extension: icon shapes draw their frame alone, or nothing without a form.",
            Range::default(),
        ));
    } else if missing {
        inline.warn(Diagnostic::warning(
            "ICON_NOT_RENDERED",
            "Icons not rendered: no icons extension has a glyph for an icon shape, which draws its frame alone, or nothing without a form.",
            Range::default(),
        ));
    }
    inline.warn(Diagnostic::warning(
        "ICON_UNAVAILABLE",
        "ICON_UNAVAILABLE is deprecated and goes in the next alpha: read ICON_NOT_RENDERED.",
        Range::default(),
    ));
}
