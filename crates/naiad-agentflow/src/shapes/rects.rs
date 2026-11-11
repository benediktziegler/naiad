// Ported from mermaid 12.3.0, `src/rendering-util/rendering-elements/shapes/`: `drawRect.ts`,
// `squareRect.ts`, `roundedRect.ts`, `labelRect.ts` and `collapsedGroup.ts` (as
// `naiad-swimlane` ports them).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The rectangular shapes.

use naiad_core::jsnum::to_string as num;

use super::{Ctx, N, circle, max, or, rect};
use crate::scene::{El, Kind};

/// The shapes of this module; `None` for another module's.
pub fn draw(ctx: &mut Ctx<'_>, h: &str, n: &mut N<'_>) -> Option<Option<El>> {
    Some(match h {
        "squareRect" => Some(square_rect(ctx, n)),
        "roundedRect" => {
            let r = ctx_radius();
            let p = n.pad();
            Some(draw_rect(ctx, n, Some(r), Some(r), p, p))
        }
        "labelRect" => Some(label_rect(ctx, n)),
        "collapsedGroup" => Some(collapsed_group(ctx, n)),
        _ => return None,
    })
}

/// `themeVariables.radius ?? 5`: the themes v12 draws agentflow diagrams with set none.
fn ctx_radius() -> f64 {
    5.0
}

/// `drawRect(parent, node, { rx, ry, labelPaddingX, labelPaddingY })`.
fn draw_rect(
    ctx: &mut Ctx<'_>,
    n: &mut N<'_>,
    rx: Option<f64>,
    ry: Option<f64>,
    pad_x: f64,
    pad_y: f64,
) -> El {
    let node_styles = ctx.restyle(n);
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let tw = max(&[l.w + pad_x * 2.0, or(n.w0(), 0.0)]);
    let th = max(&[l.h + pad_y * 2.0, or(n.h0(), 0.0)]);
    let mut r = rect(-tw / 2.0, -th / 2.0, tw, th, "basic label-container");
    r.set("style", node_styles);
    // `options.rx && options.ry` override the node's (which agentflow nodes never have).
    if let (Some(a), Some(b)) = (
        rx.filter(|v| or(*v, 0.0) != 0.0),
        ry.filter(|v| or(*v, 0.0) != 0.0),
    ) {
        r.set("rx", num(a));
        r.set("ry", num(b));
    }
    l.first(r);
    l.g
}

/// `squareRect`.
fn square_rect(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    let p = n.pad();
    let (px, py) = if ctx.neo() {
        (16.0, 12.0)
    } else {
        (p * 2.0, p)
    };
    draw_rect(ctx, n, Some(0.0), Some(0.0), px, py)
}

/// `labelRect`: the label of an edge, as a node.
fn label_rect(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    let mut l = ctx.helper(n, "label", false);
    l.first(rect(0.0, 0.0, 0.1, 0.1, ""));
    l.g.class = "label edgeLabel".into();
    let (w, h) = (l.w, l.h);
    l.place(-w / 2.0, -h / 2.0);
    l.g
}

/// `collapsedGroup`: a collapsed subgraph.
fn collapsed_group(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    let flow =
        n.d.metadata
            .as_ref()
            .and_then(|m| naiad_core::yaml::get(m, "containerType"))
            .is_some_and(|v| matches!(v, naiad_core::yaml::YamlValue::String(s) if s == "flow"));
    let (rx, css) = if flow {
        (10.0, "flow-collapsed")
    } else {
        (8.0, "collapsed-group")
    };
    let (_, node_styles) = super::styles(n);
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    // `stampColorSlot`.
    if let Some(c) = n.d.color_index {
        l.g.set("data-color-id", format!("color-{}", c % 12));
    }
    let pad = n.padding.unwrap_or(8.0);
    let title = l.h;
    let tw = max(&[l.w + pad * 2.0, 80.0, n.w0()]);
    let th = max(&[title + 8.0 + 20.0 + pad * 2.0, n.h0()]);
    let (x, y) = (-tw / 2.0, -th / 2.0);
    let shift = -(8.0 + 20.0) / 2.0;
    let (w, h) = (l.w, l.h);
    l.place(-w / 2.0, -h / 2.0 + shift);
    let mut r = rect(x, y, tw, th, &format!("basic label-container {css}"));
    r.set("style", node_styles);
    r.set("rx", num(rx));
    r.set("ry", num(rx));
    l.first(r);
    let sep = y + pad + title + 8.0;
    let mut line = El::new(
        Kind::Line {
            x1: x + 8.0,
            y1: sep,
            x2: x + tw - 8.0,
            y2: sep,
        },
        "collapsed-separator",
    );
    line.set("stroke-dasharray", "3, 3");
    // The separator's `stroke` attribute (`getCollapsedStyle`), which no style sheet rule
    // overrides.
    line.set("container", if flow { "flow" } else { "group" });
    l.push(line);
    for i in -1..=1 {
        l.push(circle(
            f64::from(i) * 10.0,
            sep + 10.0,
            2.5,
            "collapsed-indicator",
        ));
    }
    l.g
}
