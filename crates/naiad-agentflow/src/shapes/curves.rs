// Ported from mermaid 12.3.0, `src/rendering-util/rendering-elements/shapes/linedWaveEdgedRect.ts`
// (as `naiad-swimlane` ports it).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The lined document (`lin-doc`).

use super::{Ctx, Intersect, N, rough, rough_g, sine_points};
use crate::scene::{El, Kind};

/// The shapes of this module; `None` for another module's.
pub fn draw(ctx: &mut Ctx<'_>, h: &str, n: &mut N<'_>) -> Option<Option<El>> {
    Some(match h {
        "linedWaveEdgedRect" => Some(lined_wave_edged_rect(ctx, n)),
        _ => return None,
    })
}

/// `if (v < min) v = min`.
fn clamp(v: f64, min: f64) -> f64 {
    if v < min { min } else { v }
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
