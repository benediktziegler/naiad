// Ported from mermaid 12.3.0, `src/rendering-util/rendering-elements/shapes/`: `drawRect.ts`,
// `squareRect.ts`, `roundedRect.ts`, `state.ts`, `datastore.ts`, `labelRect.ts`,
// `composite.ts`, `text.ts`, `note.ts`, `collapsedGroup.ts`, `folder.ts`, `bucket.ts`,
// `console.ts`, `browser.ts`, `person.ts`, `card.ts`, `shadedProcess.ts`, `dividedRect.ts`,
// `multiRect.ts`, `windowPane.ts`, `taggedRect.ts`, `slopedRect.ts`,
// `trapezoidalPentagon.ts` and `halfRoundedRectangle.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The rectangular shapes.

use naiad_core::jsnum::to_string as num;

use super::{
    Ctx, Intersect, N, circle, circle_points, css_styles, max, min, or, path, path_from_points,
    polygon, rect, rough, rough_g, rough_path,
};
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
        "state" => {
            let r = if ctx.neo() { 3.0 } else { 5.0 };
            // `state` gives no paddings: the box is NaN wide, and the rectangle draws nothing.
            Some(draw_rect(ctx, n, Some(r), Some(r), f64::NAN, f64::NAN))
        }
        "datastore" => Some(datastore(ctx, n)),
        "labelRect" => Some(label_rect(ctx, n)),
        "composite" => Some(composite(ctx, n)),
        "text" => Some(text(ctx, n)),
        "note" => Some(note(ctx, n)),
        "collapsedGroup" => Some(collapsed_group(ctx, n)),
        "folder" => Some(folder(ctx, n)),
        "bucket" => Some(bucket(ctx, n)),
        "consoleWindow" => Some(console_window(ctx, n)),
        "browser" => Some(browser(ctx, n)),
        "person" => Some(person(ctx, n)),
        "card" => Some(card(ctx, n)),
        "shadedProcess" => Some(shaded_process(ctx, n)),
        "dividedRectangle" => Some(divided_rectangle(ctx, n)),
        "multiRect" => multi_rect(ctx, n),
        "windowPane" => window_pane(ctx, n),
        "taggedRect" => tagged_rect(ctx, n),
        "slopedRect" => sloped_rect(ctx, n),
        "trapezoidalPentagon" => trapezoidal_pentagon(ctx, n),
        "halfRoundedRectangle" => half_rounded_rectangle(ctx, n),
        _ => return None,
    })
}

/// `themeVariables.radius ?? 5`: the themes v12 draws swimlanes with set none.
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
    // `options.rx && options.ry` override the node's (which swimlane nodes never have).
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

/// `datastore`: a rectangle whose dashes leave only its top and bottom.
fn datastore(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    let p = n.pad();
    let mut g = draw_rect(ctx, n, Some(0.0), Some(0.0), p * 2.0, p);
    if let Some(Kind::Rect { w, h, .. }) = g.children.first().map(|c| c.kind.clone())
        && w > 0.0
        && h > 0.0
    {
        g.children[0].set("stroke-dasharray", format!("{} {}", num(w), num(h)));
    }
    g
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

/// `composite`.
fn composite(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    let classes: Vec<&str> = ["node", n.d.css_classes.as_str()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect();
    let mut l = ctx.helper(n, &classes.join(" "), false);
    let p = n.pad();
    let (tw, th) = (l.w + p, l.h + p);
    let r = rect(
        -l.w / 2.0 - l.half,
        -l.h / 2.0 - l.half,
        tw,
        th,
        "basic cluster composite label-container",
    );
    l.first(r);
    l.g
}

/// `text`.
fn text(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    let node_styles = ctx.restyle(n);
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let p = n.pad();
    let tw = max(&[l.w + p, or(n.w0(), 0.0)]);
    let th = max(&[l.h + p, or(n.h0(), 0.0)]);
    let mut r = rect(-tw / 2.0, -th / 2.0, tw, th, "text");
    r.set("style", node_styles);
    r.set("rx", "0");
    r.set("ry", "0");
    l.first(r);
    l.g
}

/// `note`.
fn note(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    let node_styles = ctx.restyle(n);
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let p = n.pad();
    let tw = max(&[l.w + p * 2.0, n.w0()]);
    let th = max(&[l.h + p * 2.0, n.h0()]);
    let mut g = rough_g(
        rough::rectangle(-tw / 2.0, -th / 2.0, tw, th),
        "basic label-container outer-path",
    );
    style_paths(&mut g, n, &node_styles);
    l.first(g);
    let (w, h) = (l.w, l.h);
    let label = l.label();
    label.class = "label noteLabel".into();
    label.at = Some((-w / 2.0, -h / 2.0));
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

/// Places the label at the middle of a body from `top`, `height` high.
fn place_in_body(l: &mut super::Lab, center_y: f64) {
    let (w, h) = (l.w, l.h);
    l.place(-(w / 2.0), center_y - h / 2.0);
}

/// `folder`.
fn folder(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    let node_styles = ctx.restyle(n);
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let pad = n.padding.unwrap_or(12.0);
    let w = max(&[l.w + pad * 2.0, n.w0(), 90.0]);
    let content = l.h + pad * 2.0;
    let tab_h = max(&[min(&[content * 0.16, 14.0]), 8.0]);
    let total = max(&[content + tab_h, n.h0()]);
    let body = total - tab_h;
    let tab_w = max(&[w * 0.38, 28.0]);
    let top = -total / 2.0;
    let pts = [
        (-w / 2.0, top),
        (-w / 2.0 + tab_w, top),
        (-w / 2.0 + tab_w, top + tab_h),
        (w / 2.0, top + tab_h),
        (w / 2.0, total / 2.0),
        (-w / 2.0, total / 2.0),
    ];
    let mut d = format!("M{},{}", num(pts[0].0), num(pts[0].1));
    for p in &pts[1..] {
        d.push_str(&format!(" L{},{}", num(p.0), num(p.1)));
    }
    d.push_str(" Z");
    let mut p = path(d, "basic label-container");
    p.set("style", node_styles);
    l.first(p);
    place_in_body(&mut l, top + tab_h + body / 2.0);
    n.intersect = Some(Intersect::Polygon(pts.to_vec()));
    l.g
}

/// `bucket`.
fn bucket(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    let node_styles = ctx.restyle(n);
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let pad = n.padding.unwrap_or(12.0);
    let w = max(&[l.w + pad * 2.0, n.w0(), 80.0]);
    let rim = max(&[min(&[w * 0.08, 12.0]), 5.0]);
    let total = max(&[l.h + pad * 2.0 + rim, n.h0()]);
    let top_y = -total / 2.0 + rim;
    let bottom_y = total / 2.0;
    let bottom_w = w * 0.72;
    let d = [
        format!("M{},{}", num(-w / 2.0), num(top_y)),
        format!("L{},{}", num(-bottom_w / 2.0), num(bottom_y)),
        format!(
            "A{},{} 0 0 0 {},{}",
            num(bottom_w / 2.0),
            num(rim),
            num(bottom_w / 2.0),
            num(bottom_y)
        ),
        format!("L{},{}", num(w / 2.0), num(top_y)),
        format!(
            "A{},{} 0 0 0 {},{}",
            num(w / 2.0),
            num(rim),
            num(-w / 2.0),
            num(top_y)
        ),
        "Z".into(),
    ]
    .join(" ");
    let mut g = El::g("basic label-container");
    let mut p = path(d, "");
    p.set("style", node_styles);
    g.children.push(p);
    let mut e = El::new(
        Kind::Ellipse {
            cx: 0.0,
            cy: top_y,
            rx: w / 2.0,
            ry: rim,
        },
        "",
    );
    e.set(
        "style",
        "fill:none;stroke:var(--_node-border);stroke-width:1px",
    );
    g.children.push(e);
    l.first(g);
    place_in_body(&mut l, top_y + (bottom_y - top_y) / 2.0);
    n.intersect = Some(Intersect::Polygon(bucket_outline(
        w, bottom_w, top_y, bottom_y, rim,
    )));
    l.g
}

/// `consoleWindow`.
fn console_window(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    let node_styles = ctx.restyle(n);
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let pad = n.padding.unwrap_or(12.0);
    let band = 20.0;
    let w = max(&[l.w + pad * 2.0, n.w0(), 90.0]);
    let h = max(&[l.h + pad * 2.0 + band, n.h0()]);
    let top = -h / 2.0;
    let mut g = El::g("basic label-container");
    let mut r = rect(-w / 2.0, top, w, h, "");
    r.set("rx", "12");
    r.set("ry", "12");
    r.set("style", node_styles);
    g.children.push(r);
    let mut t = El::new(
        Kind::Unmeasured {
            tag: "text",
            text: ">_".into(),
        },
        "console-glyph",
    );
    t.set("x", num(-w / 2.0 + 12.0));
    t.set("y", num(top + 16.0));
    t.set(
        "style",
        "font-family:monospace;font-weight:bold;font-size:14px;fill:var(--_node-border)",
    );
    g.children.push(t);
    l.first(g);
    place_in_body(&mut l, top + band + (h - band) / 2.0);
    l.g
}

/// `browser`.
fn browser(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    let node_styles = ctx.restyle(n);
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let pad = n.padding.unwrap_or(12.0);
    let bar = 18.0;
    let w = max(&[l.w + pad * 2.0, n.w0(), 90.0]);
    let h = max(&[l.h + pad * 2.0 + bar, n.h0()]);
    let top = -h / 2.0;
    let mut g = El::g("basic label-container");
    let mut r = rect(-w / 2.0, top, w, h, "");
    r.set("rx", "12");
    r.set("ry", "12");
    r.set("style", node_styles);
    g.children.push(r);
    let mut line = El::new(
        Kind::Line {
            x1: -w / 2.0,
            y1: top + bar,
            x2: w / 2.0,
            y2: top + bar,
        },
        "",
    );
    line.set("style", "stroke:var(--_node-border);stroke-width:1px");
    g.children.push(line);
    for i in 0..3 {
        let mut c = circle(
            -w / 2.0 + 12.0 + f64::from(i) * 9.0,
            top + bar / 2.0,
            2.5,
            "",
        );
        c.set("style", "fill:var(--_node-border);stroke:none");
        g.children.push(c);
    }
    let mut bar_rect = rect(
        -w / 2.0 + 44.0,
        top + 4.0,
        max(&[w - 56.0, 10.0]),
        bar - 8.0,
        "browser-address-bar",
    );
    bar_rect.set("rx", "3");
    bar_rect.set("ry", "3");
    bar_rect.set(
        "style",
        "fill:none;stroke:var(--_node-border);stroke-width:1px;opacity:0.6",
    );
    g.children.push(bar_rect);
    l.first(g);
    place_in_body(&mut l, top + bar + (h - bar) / 2.0);
    l.g
}

/// `person`.
fn person(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    let node_styles = ctx.restyle(n);
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let pad = n.padding.unwrap_or(20.0);
    let w = max(&[l.w + pad * 2.0, n.w0(), 100.0]);
    let head = min(&[max(&[w * 0.23, 16.0]), 56.0]);
    let overlap = head * 0.27;
    let body_h = max(&[
        l.h + pad * 2.0,
        n.h().map_or(0.0, |h| h - (2.0 * head - overlap)),
    ]);
    let body_r = min(&[w * 0.177, body_h * 0.45]);
    let total = body_h + 2.0 * head - overlap;
    let top = -total / 2.0;
    let body_top = top + 2.0 * head - overlap;
    let mut g = El::g("basic label-container");
    let mut r = rect(-w / 2.0, body_top, w, body_h, "");
    r.set("rx", num(body_r));
    r.set("ry", num(body_r));
    r.set("style", node_styles.clone());
    g.children.push(r);
    let mut c = circle(0.0, top + head, head, "");
    c.set("style", node_styles);
    g.children.push(c);
    l.first(g);
    place_in_body(&mut l, body_top + body_h / 2.0);
    n.intersect = Some(Intersect::Polygon(person_outline(
        w, head, top, body_top, body_r, total,
    )));
    l.g
}

/// `card`.
fn card(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    const NOTCH: f64 = 12.0;
    let node_styles = ctx.restyle(n);
    let p = n.pad();
    let (px, py) = if ctx.neo() { (28.0, 24.0) } else { (p, p) };
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let w = n.width.unwrap_or(l.w) + if ctx.neo() { px * 2.0 } else { px + NOTCH };
    let h = n.height.unwrap_or(l.h) + if ctx.neo() { py * 2.0 } else { py };
    let pts = vec![
        (NOTCH, -h),
        (w, -h),
        (w, 0.0),
        (0.0, 0.0),
        (0.0, -h + NOTCH),
        (NOTCH, -h),
    ];
    n.intersect = Some(Intersect::Polygon(pts.clone()));
    let mut poly = polygon(w, h, pts);
    if !node_styles.is_empty() {
        poly.set("style", node_styles);
    }
    l.first(poly);
    l.g
}

/// Sets the node's styles on a rough shape's paths, as the shapes do outside `handDrawn`.
fn style_paths(g: &mut El, n: &N<'_>, node_styles: &str) {
    let style = if node_styles.is_empty() {
        css_styles(n)
    } else {
        Some(node_styles.to_owned())
    };
    if let Some(s) = style.filter(|s| !s.is_empty()) {
        for c in &mut g.children {
            if matches!(c.kind, Kind::Path(_)) {
                c.set("style", s.clone());
            }
        }
    }
}

/// `shadedProcess`.
fn shaded_process(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    const FRAME: f64 = 8.0;
    let node_styles = ctx.restyle(n);
    let p = n.pad();
    let (px, py) = if ctx.neo() { (16.0, 12.0) } else { (p, p) };
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let tw = n.width.unwrap_or(l.w) + px * 2.0 + if ctx.neo() { FRAME } else { FRAME * 2.0 };
    let th = n.height.unwrap_or(l.h) + py * 2.0;
    let (w, h) = (tw - FRAME, th);
    let (x, y) = (FRAME - tw / 2.0, -th / 2.0);
    let pts = [
        (x, y),
        (x + w, y),
        (x + w, y + h),
        (x - FRAME, y + h),
        (x - FRAME, y),
        (x, y),
        (x, y + h),
    ];
    let mut g = rough_g(rough::polygon(&pts), "basic label-container outer-path");
    if let Some(s) = css_styles(n) {
        g.set("style", s);
    }
    style_paths(&mut g, n, &node_styles);
    l.first(g);
    let (lw, lh) = (l.w, l.h);
    l.place(FRAME / 2.0 - lw / 2.0, -(lh / 2.0));
    l.g
}

/// `dividedRectangle`.
fn divided_rectangle(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    let node_styles = ctx.restyle(n);
    let p = n.pad();
    let (px, py) = if ctx.neo() { (16.0, 16.0) } else { (p, p) };
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let (w, h) = (l.w + px, l.h + py);
    let off = h * 0.2;
    let (x, y) = (-w / 2.0, -h / 2.0 - off / 2.0);
    let pts = [
        (x, y + off),
        (-x, y + off),
        (-x, -y),
        (x, -y),
        (x, y),
        (-x, y),
        (-x, y + off),
    ];
    let mut g = rough_g(rough::polygon(&pts), "basic label-container outer-path");
    style_paths(&mut g, n, &node_styles);
    l.first(g);
    l.place(x + p / 2.0, y + off + p / 2.0);
    l.g
}

/// `multiRect`.
fn multi_rect(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> Option<El> {
    let node_styles = ctx.restyle(n);
    let p = n.pad();
    let (px, py) = if ctx.neo() { (16.0, 12.0) } else { (p, p) };
    let off = if ctx.neo() { 10.0 } else { 5.0 };
    if n.sized() {
        n.width = Some(max(&[n.w0() - px * 2.0 - 2.0 * off, 10.0]));
        n.height = Some(max(&[n.h0() - py * 2.0 - 2.0 * off, 10.0]));
    }
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let tw = n.w().unwrap_or(l.w) + px * 2.0 + 2.0 * off;
    let th = n.h().unwrap_or(l.h) + py * 2.0 + 2.0 * off;
    let (w, h) = (tw - 2.0 * off, th - 2.0 * off);
    let (x, y) = (-w / 2.0, -h / 2.0);
    let outer = [
        (x - off, y + off),
        (x - off, y + h + off),
        (x + w - off, y + h + off),
        (x + w - off, y + h),
        (x + w, y + h),
        (x + w, y + h - off),
        (x + w + off, y + h - off),
        (x + w + off, y - off),
        (x + off, y - off),
        (x + off, y),
        (x, y),
        (x, y + off),
    ];
    let inner = [
        (x, y + off),
        (x + w - off, y + off),
        (x + w - off, y + h),
        (x + w, y + h),
        (x + w, y),
        (x, y),
    ];
    let mut g = El::g("basic label-container outer-path");
    g.children
        .push(rough_g(rough::path(&path_from_points(&outer))?, ""));
    g.children
        .push(rough_g(rough::path(&path_from_points(&inner))?, ""));
    for c in &mut g.children {
        style_paths(c, n, &node_styles);
    }
    l.first(g);
    let (lw, lh) = (l.w, l.h);
    l.place(-(lw / 2.0) - off, -(lh / 2.0) + off);
    n.intersect = Some(Intersect::Polygon(outer.to_vec()));
    Some(l.g)
}

/// `windowPane`.
fn window_pane(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> Option<El> {
    const OFF: f64 = 10.0;
    let node_styles = ctx.restyle(n);
    let p = n.pad();
    let (px, py) = if ctx.neo() { (16.0, 12.0) } else { (p, p) };
    if n.sized() {
        n.width = Some(max(&[n.w0() - px * 2.0 - OFF, 10.0]));
        n.height = Some(max(&[n.h0() - py * 2.0 - OFF, 10.0]));
    }
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let tw = n.w().unwrap_or(l.w) + px * 2.0 + OFF;
    let th = n.h().unwrap_or(l.h) + py * 2.0 + OFF;
    let (w, h) = (tw - OFF, th - OFF);
    let (x, y) = (-w / 2.0, -h / 2.0);
    let d = format!(
        "M{},{} L{},{} L{},{} L{},{} L{},{}\n                M{},{} L{},{}\n                M{},{} L{},{}",
        num(x - OFF),
        num(y - OFF),
        num(x + w),
        num(y - OFF),
        num(x + w),
        num(y + h),
        num(x - OFF),
        num(y + h),
        num(x - OFF),
        num(y - OFF),
        num(x - OFF),
        num(y),
        num(x + w),
        num(y),
        num(x),
        num(y - OFF),
        num(x),
        num(y + h)
    );
    let mut g = rough_path(&d, "basic label-container outer-path")?;
    g.at = Some((OFF / 2.0, OFF / 2.0));
    style_paths(&mut g, n, &node_styles);
    l.first(g);
    let (lw, lh) = (l.w, l.h);
    l.place(-(lw / 2.0) + OFF / 2.0, -(lh / 2.0) + OFF / 2.0);
    n.intersect = Some(Intersect::Polygon(vec![
        (x - OFF, y - OFF),
        (x - OFF, y + h),
        (x + w, y + h),
        (x + w, y - OFF),
    ]));
    Some(l.g)
}

/// `taggedRect`.
fn tagged_rect(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> Option<El> {
    const TAG: f64 = 0.2;
    let node_styles = ctx.restyle(n);
    let p = n.pad();
    let (px, py) = if ctx.neo() { (16.0, 12.0) } else { (p, p) };
    if n.sized() {
        let h = max(&[n.h0() - py * 2.0, 10.0]);
        n.height = Some(h);
        n.width = Some(max(&[n.w0() - px * 2.0 - TAG * (h + py * 2.0), 10.0]));
    }
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let th = n.h().unwrap_or(l.h) + py * 2.0;
    let (tag_w, tag_h) = (TAG * th, TAG * th);
    let tw = n.w().unwrap_or(l.w) + px * 2.0 + tag_w;
    let (w, h) = (tw - tag_w, th);
    let (x, y) = (-w / 2.0, -h / 2.0);
    let rect_pts = [
        (x - tag_w / 2.0, y),
        (x + w + tag_w / 2.0, y),
        (x + w + tag_w / 2.0, y + h),
        (x - tag_w / 2.0, y + h),
    ];
    let tag_pts = [
        (x + w - tag_w / 2.0, y + h),
        (x + w + tag_w / 2.0, y + h),
        (x + w + tag_w / 2.0, y + h - tag_h),
    ];
    let mut g = rough_g(
        rough::path(&path_from_points(&tag_pts))?,
        "basic label-container outer-path",
    );
    g.children
        .insert(0, rough_g(rough::path(&path_from_points(&rect_pts))?, ""));
    style_paths(&mut g, n, &node_styles);
    l.first(g);
    n.intersect = Some(Intersect::Polygon(rect_pts.to_vec()));
    Some(l.g)
}

/// `slopedRect`.
fn sloped_rect(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> Option<El> {
    let node_styles = ctx.restyle(n);
    let p = n.pad();
    let (px, py) = if ctx.neo() { (16.0, 12.0) } else { (p, p) };
    if n.sized() {
        n.width = Some(max(&[n.w0() - px * 2.0, 10.0]));
        n.height = Some(max(&[n.h0() / 1.5 - py * 2.0, 10.0]));
    }
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let tw = n.w().unwrap_or(l.w) + px * 2.0;
    let th = (n.h().unwrap_or(l.h) + py * 2.0) * 1.5;
    let (w, h) = (tw, th / 1.5);
    let (x, y) = (-w / 2.0, -h / 2.0);
    let pts = [(x, y), (x, y + h), (x + w, y + h), (x + w, y - h / 2.0)];
    let mut g = rough_path(&path_from_points(&pts), "basic label-container  outer-path")?;
    style_paths(&mut g, n, &node_styles);
    g.at = Some((0.0, h / 4.0));
    l.first(g);
    l.place(-w / 2.0 + p, -h / 4.0 + p);
    n.intersect = Some(Intersect::Polygon(pts.to_vec()));
    Some(l.g)
}

/// `trapezoidalPentagon`.
fn trapezoidal_pentagon(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> Option<El> {
    let node_styles = ctx.restyle(n);
    let p = n.pad();
    let (px, py) = if ctx.neo() { (16.0, 12.0) } else { (p, p) };
    if n.sized() {
        n.height = Some(max(&[n.h0() - py * 2.0, 5.0]).max_js(5.0));
        n.width = Some((n.w0() - px * 2.0).max_js(15.0));
    }
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let w = n.w().unwrap_or(l.w) + px * 2.0;
    let h = n.h().unwrap_or(l.h) + py * 2.0;
    let pts = [
        ((-w / 2.0) * 0.8, -h / 2.0),
        ((w / 2.0) * 0.8, -h / 2.0),
        (w / 2.0, (-h / 2.0) * 0.6),
        (w / 2.0, h / 2.0),
        (-w / 2.0, h / 2.0),
        (-w / 2.0, (-h / 2.0) * 0.6),
    ];
    let mut g = rough_path(&path_from_points(&pts), "basic label-container outer-path")?;
    style_paths(&mut g, n, &node_styles);
    l.first(g);
    n.intersect = Some(Intersect::Polygon(pts.to_vec()));
    Some(l.g)
}

/// `if (v < min) v = min`, as the shapes clamp their sizes (NaN stays).
trait MaxJs {
    fn max_js(self, min: f64) -> f64;
}

impl MaxJs for f64 {
    fn max_js(self, min: f64) -> f64 {
        if self < min { min } else { self }
    }
}

/// `halfRoundedRectangle`.
fn half_rounded_rectangle(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> Option<El> {
    let (min_w, min_h) = (15.0, 10.0);
    let node_styles = ctx.restyle(n);
    let p = n.pad();
    let (px, py) = if ctx.neo() { (16.0, 12.0) } else { (p, p) };
    if n.sized() {
        n.height = Some((n.h0() - py * 2.0).max_js(min_h));
        n.width = Some((n.w0() - px * 2.0).max_js(min_w));
    }
    let classes = ctx.classes(n, "");
    let mut l = ctx.helper(n, &classes, false);
    let h = n.h().unwrap_or_else(|| max(&[min_h, l.h])) + py * 2.0;
    let r = h / 2.0;
    let cap = r - max(&[0.0, r * r - (l.h / 2.0).powi(2)]).sqrt();
    let w = n.w().unwrap_or_else(|| max(&[min_w, l.w]) + cap * 2.0) + px * 2.0;
    let mut pts = vec![(-w / 2.0, -h / 2.0), (w / 2.0 - r, -h / 2.0)];
    pts.extend(circle_points(-w / 2.0 + r, 0.0, r, 50, 90.0, 270.0));
    pts.push((w / 2.0 - r, h / 2.0));
    pts.push((-w / 2.0, h / 2.0));
    let mut g = rough_path(&path_from_points(&pts), "basic label-container outer-path")?;
    style_paths(&mut g, n, &node_styles);
    l.first(g);
    n.intersect = Some(Intersect::Polygon(pts.to_vec()));
    Some(l.g)
}

/// `bucket`'s outline for edges: the rim's upper arc and the base's lower arc.
fn bucket_outline(w: f64, bottom_w: f64, top_y: f64, bottom_y: f64, rim: f64) -> Vec<(f64, f64)> {
    const SEGMENTS: u32 = 12;
    let arc = |rx: f64, cy: f64, y_sign: f64| -> Vec<(f64, f64)> {
        (0..=SEGMENTS)
            .map(|i| {
                let theta = std::f64::consts::PI
                    - (f64::from(i) * std::f64::consts::PI) / f64::from(SEGMENTS);
                (rx * theta.cos(), cy + y_sign * rim * theta.sin())
            })
            .collect()
    };
    let mut out = arc(w / 2.0, top_y, -1.0);
    let mut base = arc(bottom_w / 2.0, bottom_y, 1.0);
    base.reverse();
    out.extend(base);
    out
}

/// `person`'s outline for edges: the head's exposed arc and the body's rounded rectangle.
fn person_outline(
    w: f64,
    head: f64,
    top: f64,
    body_top: f64,
    body_r: f64,
    total: f64,
) -> Vec<(f64, f64)> {
    let head_cy = top + head;
    let phi = (min(&[1.0, (body_top - head_cy) / head]).asin() * 180.0) / std::f64::consts::PI;
    let mut out = circle_points(0.0, -head_cy, head, 24, 180.0 + phi, -phi);
    let (l, r) = (-(-w / 2.0 + body_r), -(w / 2.0 - body_r));
    out.extend(circle_points(
        l,
        -(body_top + body_r),
        body_r,
        12,
        90.0,
        0.0,
    ));
    out.extend(circle_points(
        l,
        -(total / 2.0 - body_r),
        body_r,
        12,
        360.0,
        270.0,
    ));
    out.extend(circle_points(
        r,
        -(total / 2.0 - body_r),
        body_r,
        12,
        270.0,
        180.0,
    ));
    out.extend(circle_points(
        r,
        -(body_top + body_r),
        body_r,
        12,
        180.0,
        90.0,
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_keep_nan() {
        assert!(f64::NAN.max_js(5.0).is_nan());
        assert_eq!(1.0_f64.max_js(5.0), 5.0);
        assert!(super::super::rounded_rect_d(0.0, 0.0, 1.0, 1.0, 0.1).starts_with("M 0.1 0 H"));
    }
}
