// Ported from mermaid 12.3.0, `src/rendering-util/rendering-elements/shapes/icon.ts`,
// `iconSquare.ts`, `iconRounded.ts`, `iconCircle.ts` and `imageSquare.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Icon and image nodes: the icon (or image) above or below the label, in a transparent box
//! of both.

use naiad_core::jsnum::to_string as num;
use naiad_core::yaml::YamlValue;

use super::{Ctx, El, Intersect, Kind, Lab, N, max, rough, rough_g, rough_path, rounded_rect_d};

/// The icon or image shape `h`, or `None` when `h` is not one.
pub fn draw(ctx: &mut Ctx<'_>, h: &str, n: &mut N<'_>) -> Option<Option<El>> {
    Some(match h {
        "icon" => icon(ctx, n, Form::Plain),
        "iconSquare" => icon(ctx, n, Form::Square),
        "iconRounded" => icon(ctx, n, Form::Rounded),
        "iconCircle" => Some(icon_circle(ctx, n)),
        "imageSquare" => Some(image_square(ctx, n)),
        _ => return None,
    })
}

/// Which icon shape.
#[derive(Clone, Copy, PartialEq)]
enum Form {
    Plain,
    Square,
    Rounded,
}

/// `node.pos === 't'`.
fn top_label(n: &N<'_>) -> bool {
    matches!(&n.d.pos, Some(YamlValue::String(s)) if s == "t")
}

/// `node.icon` is truthy.
fn has_icon(n: &N<'_>) -> bool {
    n.d.icon.as_ref().is_some_and(YamlValue::truthy)
}

/// `max(assetHeight ?? 48, assetWidth ?? 48)`.
fn icon_size(n: &N<'_>) -> f64 {
    max(&[
        n.d.asset_height.unwrap_or(48.0),
        n.d.asset_width.unwrap_or(48.0),
    ])
}

/// The icon's group: v12's unknown icon (no icon pack is registered), which v12's DOM stand-in
/// measures 80 by 80.
fn icon_el(n: &N<'_>) -> El {
    let mut g = El::g("");
    if has_icon(n) {
        let mut inner = El::g("");
        inner.children.push(El::new(Kind::Icon, ""));
        g.children.push(inner);
    }
    g
}

/// Places the icon, the label and the icon's frame, as every icon shape does.
fn arrange(l: &mut Lab, n: &N<'_>, mut icon: Option<El>, outer_h: f64, lp: f64) {
    let top = top_label(n);
    let (bw, bh) = (l.w, l.h);
    if let Some(icon) = icon.as_mut() {
        let [ix, iy, ix1, iy1] = icon.bbox().unwrap_or([0.0; 4]);
        let (iw, ih) = (ix1 - ix, iy1 - iy);
        let y = if top {
            bh / 2.0 + lp / 2.0 - ih / 2.0 - iy
        } else {
            -bh / 2.0 - lp / 2.0 - ih / 2.0 - iy
        };
        icon.at = Some((-iw / 2.0 - ix, y));
    }
    if let Some(icon) = icon {
        l.push(icon);
    }
    l.place(
        -bw / 2.0,
        if top {
            -outer_h / 2.0
        } else {
            outer_h / 2.0 - bh
        },
    );
    // The frame is the first child.
    l.g.children[0].at = Some((
        0.0,
        if top {
            bh / 2.0 + lp / 2.0
        } else {
            -bh / 2.0 - lp / 2.0
        },
    ));
}

/// Sets `node.width` and draws the label, as the icon shapes start.
fn start(ctx: &mut Ctx<'_>, n: &mut N<'_>, size: f64) -> Lab {
    ctx.restyle(n);
    n.width = Some(max(&[size, ctx.wrapping_width]));
    ctx.helper(n, "icon-shape default", false)
}

/// `icon`, `iconSquare` and `iconRounded`. `None` where roughjs throws on the frame.
fn icon(ctx: &mut Ctx<'_>, n: &mut N<'_>, form: Form) -> Option<El> {
    let size = icon_size(n);
    let mut l = start(ctx, n, size);
    let half = if form == Form::Plain { 0.0 } else { l.half };
    let (w, h) = (size + half * 2.0, size + half * 2.0);
    let (x, y) = (-w / 2.0, -h / 2.0);
    let lp = if n.label.is_empty() { 0.0 } else { 8.0 };
    let frame = match form {
        Form::Plain => rough_g(rough::rectangle(x, y, w, h), ""),
        Form::Square => rough_path(&rounded_rect_d(x, y, w, h, 0.1), "")?,
        Form::Rounded => {
            let mut g = rough_path(&rounded_rect_d(x, y, w, h, 5.0), "")?;
            g.class = "icon-shape2".into();
            g
        }
    };
    let outer_w = max(&[w, l.w]);
    let outer_h = h + l.h + lp;
    l.first(frame);
    l.push(rough_g(
        rough::rectangle(-outer_w / 2.0, -outer_h / 2.0, outer_w, outer_h),
        "",
    ));
    n.intersect = Some(Intersect::Icon {
        width: w,
        height: h,
        label_w: l.w,
        label_h: l.h,
        label_padding: lp,
        top: top_label(n),
        labelled: !n.label.is_empty(),
    });
    let icon = has_icon(n).then(|| icon_el(n));
    arrange(&mut l, n, icon, outer_h, lp);
    Some(l.g)
}

/// `iconCircle`: the icon in a circle around it.
fn icon_circle(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    let size = icon_size(n);
    let mut l = start(ctx, n, size);
    let padding = 20.0;
    let lp = if n.label.is_empty() { 0.0 } else { 8.0 };
    let icon = icon_el(n);
    let [ix, iy, ix1, iy1] = icon.bbox().unwrap_or([0.0; 4]);
    let d = max(&[ix1 - ix, iy1 - iy]) * std::f64::consts::SQRT_2 + padding * 2.0;
    let outer_w = max(&[d, l.w]);
    let outer_h = d + l.h + lp;
    l.first(rough_g(rough::ellipse(0.0, 0.0, d, d), ""));
    l.push(rough_g(
        rough::rectangle(-outer_w / 2.0, -outer_h / 2.0, outer_w, outer_h),
        "",
    ));
    arrange(&mut l, n, Some(icon), outer_h, lp);
    l.g
}

/// `imageSquare`. v12 reads the image's natural size from the browser; naiad loads no images,
/// so the natural size is `assetWidth` by `assetHeight` (one standing for the other, 0 when
/// neither is given). v12's DOM stand-in fails here (`img.decode is not a function`).
fn image_square(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    let (aw, ah) = (n.d.asset_width, n.d.asset_height);
    let nat_w = aw.or(ah).unwrap_or(0.0);
    let nat_h = ah.or(aw).unwrap_or(0.0);
    let ratio = nat_w / nat_h;
    ctx.restyle(n);
    let labelled = !n.label.is_empty();
    let raw_w = max(&[
        if labelled { ctx.wrapping_width } else { 0.0 },
        aw.unwrap_or(nat_w),
    ]);
    let on = matches!(&n.d.constraint, Some(YamlValue::String(s)) if s == "on");
    let asset_h = ah.filter(|v| *v != 0.0 && !v.is_nan());
    let iw = match (on, asset_h) {
        (true, Some(h)) => h * ratio,
        _ => raw_w,
    };
    let ih = if on { iw / ratio } else { ah.unwrap_or(nat_h) };
    n.width = Some(max(&[iw, ctx.wrapping_width]));
    let mut l = ctx.helper(n, "image-shape default", false);
    let top = top_label(n);
    let lp = if labelled { 8.0 } else { 0.0 };
    let (bw, bh) = (l.w, l.h);
    let outer_w = max(&[iw, bw]);
    let outer_h = ih + bh + lp;
    let mut frame = rough_g(rough::rectangle(-iw / 2.0, -ih / 2.0, iw, ih), "");
    frame.at = Some((
        0.0,
        if top {
            bh / 2.0 + lp / 2.0
        } else {
            -bh / 2.0 - lp / 2.0
        },
    ));
    l.first(frame);
    l.push(rough_g(
        rough::rectangle(-outer_w / 2.0, -outer_h / 2.0, outer_w, outer_h),
        "",
    ));
    if let Some(src) = n.d.img.as_ref().filter(|v| v.truthy()) {
        let href = match src {
            YamlValue::String(s) => s.clone(),
            other => other.to_js_string(),
        };
        let mut image = El::new(
            Kind::Unmeasured {
                tag: "image",
                text: String::new(),
            },
            "",
        );
        image.set("href", href);
        image.set("width", num(iw));
        image.set("height", num(ih));
        image.set("preserveAspectRatio", "none");
        image.at = Some((
            -iw / 2.0,
            if top {
                outer_h / 2.0 - ih
            } else {
                -outer_h / 2.0
            },
        ));
        l.push(image);
    }
    let y = if top {
        -ih / 2.0 - bh / 2.0 - lp / 2.0
    } else {
        ih / 2.0 - bh / 2.0 + lp / 2.0
    };
    l.place(-bw / 2.0, y);
    n.intersect = Some(Intersect::Icon {
        width: iw,
        height: ih,
        label_w: bw,
        label_h: bh,
        label_padding: lp,
        top,
        labelled,
    });
    l.g
}
