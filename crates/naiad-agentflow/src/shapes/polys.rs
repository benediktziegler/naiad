// Ported from mermaid 12.3.0, `src/rendering-util/rendering-elements/shapes/`: `question.ts`,
// `hexagon.ts`, `leanRight.ts`, `leanLeft.ts`, `trapezoid.ts`, `invertedTrapezoid.ts` and
// `subroutine.ts` (as `naiad-swimlane` ports them).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The shapes drawn as polygons.

use super::{Ctx, Intersect, N, max, polygon};
use crate::scene::El;

/// The shapes of this module; `None` for another module's.
pub fn draw(ctx: &mut Ctx<'_>, h: &str, n: &mut N<'_>) -> Option<Option<El>> {
    Some(match h {
        "question" => Some(question(ctx, n)),
        "hexagon" => Some(hexagon(ctx, n)),
        "lean_right" | "lean_left" | "trapezoid" | "inv_trapezoid" => Some(slanted(ctx, h, n)),
        "subroutine" => Some(subroutine(ctx, n)),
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
