// Ported from @mermaid-js/diagram-flowchart 13.0.0-alpha.2, `src/render/assets.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Image and icon nodes: the asset box with its label above or below it.
//!
//! Not ported yet: icon glyphs, which need an icons extension; icon shapes draw their frame.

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

fn asset(v: Option<f64>, fallback: f64) -> f64 {
    match v {
        Some(v) if v > 0.0 && v <= 4000.0 => v,
        _ => fallback,
    }
}

/// The box of an image or icon node.
pub fn asset_size(v: &Vertex, tw: f64, th: f64) -> Size {
    let fallback = if v.img.is_some() { IMG } else { ICON };
    let aw = asset(v.asset_width, fallback);
    let ah = asset(v.asset_height, fallback);
    let top = v.pos.as_deref() == Some("t");
    Size {
        w: aw.max(tw + 8.0),
        h: ah + if th > 0.0 { th + 6.0 } else { 0.0 },
        dy: if th > 0.0 {
            (if top { -ah / 2.0 } else { ah / 2.0 }) - (if top { 3.0 } else { -3.0 })
        } else {
            0.0
        },
    }
}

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

/// The frame, when the icon has a form, then the glyph the icons extension has for it, in the
/// frame's square. With the glyph the frame is borderless (its stroke is its fill) and the glyph
/// takes `paint`: its `color`, or under `useGradient` the gradient on its `currentColor` paints.
/// Without one the frame keeps its outline, and it warns as [`icon_missed`].
pub fn draw_icon(w: &mut SvgWriter, view: &View, a: &Attrs, paint: &str, theme: &Theme) {
    let v = view.vertex.expect("an icon node has a vertex");
    let size = asset(v.asset_height, ICON);
    let top = asset_top(view, size);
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
    match v.form.as_deref() {
        Some("circle") => {
            let attrs = Attrs::new()
                .with("cy", Value::Num(top + size / 2.0))
                .with("r", Value::Num(size / 2.0))
                .spread(&f);
            w.outline("node", "circle", &attrs);
        }
        Some(form @ ("square" | "rounded")) => {
            let attrs = Attrs::new()
                .with("x", Value::Num(-size / 2.0))
                .with("y", Value::Num(top))
                .with("width", Value::Num(size))
                .with("height", Value::Num(size))
                .with("rx", (form == "rounded").then_some(Value::Num(8.0)))
                .spread(&f);
            w.outline("node", "rect", &attrs);
        }
        _ => {}
    }
    let Some(glyph) = glyph else { return };
    w.open(
        "g",
        &[("transform", Some(Value::Str(translate(-size / 2.0, top))))],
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
