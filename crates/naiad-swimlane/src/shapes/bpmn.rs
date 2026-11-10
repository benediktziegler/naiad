// Ported from mermaid 12.3.0, `src/rendering-util/rendering-elements/shapes/bpmnShapeCore.ts`,
// `bpmnEvent.ts` (with `bpmnStart.ts`, `bpmnIntermediate.ts`, `bpmnBoundary.ts` and
// `bpmnEnd.ts`), `bpmnGateway.ts`, `bpmnActivity.ts`, `bpmnDataObject.ts`, `bpmnDataStore.ts`
// and `bpmnAnnotation.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The BPMN shapes. Their glyphs and markers come from `node.icon` and `node.markers`, which
//! swimlane nodes never set, so they are left out.

use naiad_core::jsnum::to_string as num;

use super::{Ctx, El, Intersect, Kind, Lab, N, circle, max, path, rect};

const EVENT_DIAMETER: f64 = 36.0;
const GATEWAY_SIZE: f64 = 50.0;
const ACTIVITY_WIDTH: f64 = 100.0;
const ACTIVITY_HEIGHT: f64 = 80.0;
const LABEL_GAP: f64 = 6.0;
const DATA_WIDTH: f64 = 36.0;
const DATA_HEIGHT: f64 = 50.0;
const FOLD: f64 = 10.0;
const STORE_SIZE: f64 = 50.0;

/// The BPMN shape `h`, or `None` when `h` is not one.
pub fn draw(ctx: &mut Ctx<'_>, h: &str, n: &mut N<'_>) -> Option<Option<El>> {
    Some(Some(match h {
        "bpmnStart" => event(ctx, n, "start", 1, 1.6),
        "bpmnIntermediate" => event(ctx, n, "intermediate", 2, 1.4),
        "bpmnBoundary" => event(ctx, n, "boundary", 2, 1.4),
        "bpmnEnd" => event(ctx, n, "end", 1, 3.4),
        "bpmnGateway" => gateway(ctx, n),
        "bpmnActivity" => activity(ctx, n),
        "bpmnDataObject" => data_object(ctx, n),
        "bpmnDataStore" => data_store(ctx, n),
        "bpmnAnnotation" => annotation(ctx, n),
        _ => return None,
    }))
}

/// `positionLabelBelow(label, bbox, centerY)` (the label's box starts at its origin).
fn label_below(l: &mut Lab, center_y: f64) {
    let (w, h) = (l.w, l.h);
    l.place(-w / 2.0, center_y - h / 2.0);
}

/// `reserveBounds`: a transparent rectangle of the shape's whole extent, as its first child.
fn reserve(l: &mut Lab, w: f64, h: f64) {
    let mut r = rect(-w / 2.0, -h / 2.0, w, h, "bpmn-bounds");
    r.set("opacity", "0");
    r.set("aria-hidden", "true");
    l.first(r);
}

/// The caption below a fixed-size glyph: places the label and reserves the bounds.
fn caption(l: &mut Lab, n: &mut N<'_>, size_w: f64, size_h: f64) {
    n.drawn = Some((size_w, size_h));
    let has_label = l.h > 0.0 && !n.label.is_empty();
    let band = if has_label { LABEL_GAP + l.h } else { 0.0 };
    let total_h = size_h + 2.0 * band;
    let total_w = max(&[size_w, if has_label { l.w } else { 0.0 }]);
    if has_label {
        let h = l.h;
        label_below(l, size_h / 2.0 + LABEL_GAP + h / 2.0);
    }
    reserve(l, total_w, total_h);
}

/// `renderBpmnEvent`.
fn event(ctx: &mut Ctx<'_>, n: &mut N<'_>, position: &str, rings: u32, stroke: f64) -> El {
    let node_styles = ctx.restyle(n);
    let radius = EVENT_DIAMETER / 2.0;
    let classes = ctx.classes(n, &format!("bpmn-event bpmn-event-{position}"));
    let mut l = ctx.helper(n, &classes, false);
    let mut body = El::g("bpmn-event-body");
    body.set("style", node_styles);
    for ring in 0..rings {
        let class = if ring == 0 {
            "bpmn-event-ring"
        } else {
            "bpmn-event-ring bpmn-event-ring-inner"
        };
        let mut c = circle(0.0, 0.0, radius - f64::from(ring) * 3.0, class);
        c.set("style", format!("stroke-width: {}px;", num(stroke)));
        body.children.push(c);
    }
    l.first(body);
    caption(&mut l, n, EVENT_DIAMETER, EVENT_DIAMETER);
    n.intersect = Some(Intersect::Ring(EVENT_DIAMETER));
    l.g
}

/// `bpmnGateway`.
fn gateway(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    let node_styles = ctx.restyle(n);
    let half = GATEWAY_SIZE / 2.0;
    let classes = ctx.classes(n, "bpmn-gateway");
    let mut l = ctx.helper(n, &classes, false);
    let mut body = El::g("bpmn-gateway-body");
    let mut d = El::new(
        Kind::Polygon(vec![(0.0, -half), (half, 0.0), (0.0, half), (-half, 0.0)]),
        "bpmn-gateway-diamond",
    );
    d.set("style", node_styles);
    body.children.push(d);
    l.first(body);
    caption(&mut l, n, GATEWAY_SIZE, GATEWAY_SIZE);
    n.intersect = Some(Intersect::FaceCentre {
        w: GATEWAY_SIZE,
        h: GATEWAY_SIZE,
    });
    l.g
}

/// `bpmnActivity`.
fn activity(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    let node_styles = ctx.restyle(n);
    let classes = ctx.classes(n, "bpmn-activity");
    let mut l = ctx.helper(n, &classes, false);
    let (top, bottom) = (10.0, 10.0);
    let width = max(&[ACTIVITY_WIDTH, l.w + 16.0]);
    let height = max(&[ACTIVITY_HEIGHT, l.h + top + bottom]);
    let mut body = El::g("bpmn-activity-body");
    let mut r = rect(
        -width / 2.0,
        -height / 2.0,
        width,
        height,
        "bpmn-activity-rect",
    );
    r.set("rx", "10");
    r.set("ry", "10");
    r.set("style", node_styles);
    body.children.push(r);
    l.first(body);
    if l.h > 0.0 {
        let band_top = -height / 2.0 + top;
        let band_bottom = height / 2.0 - bottom;
        label_below(&mut l, (band_top + band_bottom) / 2.0);
    }
    n.intersect = Some(Intersect::Face {
        w: width,
        h: height,
        left: false,
    });
    l.g
}

/// `bpmnDataObject`.
fn data_object(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    let node_styles = ctx.restyle(n);
    let classes = ctx.classes(n, "bpmn-data-object");
    let mut l = ctx.helper(n, &classes, false);
    let (left, top, right, bottom) = (
        -DATA_WIDTH / 2.0,
        -DATA_HEIGHT / 2.0,
        DATA_WIDTH / 2.0,
        DATA_HEIGHT / 2.0,
    );
    let mut body = El::g("bpmn-data-body");
    let mut page = path(
        format!(
            "M{},{} H{} L{},{} V{} H{} Z",
            num(left),
            num(top),
            num(right - FOLD),
            num(right),
            num(top + FOLD),
            num(bottom),
            num(left)
        ),
        "bpmn-data-page",
    );
    page.set("style", node_styles);
    body.children.push(page);
    body.children.push(path(
        format!(
            "M{},{} V{} H{}",
            num(right - FOLD),
            num(top),
            num(top + FOLD),
            num(right)
        ),
        "bpmn-data-fold",
    ));
    l.first(body);
    caption(&mut l, n, DATA_WIDTH, DATA_HEIGHT);
    n.intersect = Some(Intersect::Face {
        w: DATA_WIDTH,
        h: DATA_HEIGHT,
        left: false,
    });
    l.g
}

/// `bpmnDataStore`.
fn data_store(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    let node_styles = ctx.restyle(n);
    let classes = ctx.classes(n, "bpmn-data-store");
    let mut l = ctx.helper(n, &classes, false);
    let half = STORE_SIZE / 2.0;
    let ry = 6.0;
    let mut body = El::g("bpmn-data-body");
    let mut store = path(
        format!(
            "M{},{} a{},{} 0 0 1 {},0 V{} a{},{} 0 0 1 {},0 Z",
            num(-half),
            num(-half + ry),
            num(half),
            num(ry),
            num(STORE_SIZE),
            num(half - ry),
            num(half),
            num(ry),
            num(-STORE_SIZE)
        ),
        "bpmn-store-body",
    );
    store.set("style", node_styles);
    body.children.push(store);
    for offset in [0.0, 5.0, 10.0] {
        body.children.push(path(
            format!(
                "M{},{} a{},{} 0 0 0 {},0",
                num(-half),
                num(-half + ry + offset),
                num(half),
                num(ry),
                num(STORE_SIZE)
            ),
            "bpmn-store-rings",
        ));
    }
    l.first(body);
    caption(&mut l, n, STORE_SIZE, STORE_SIZE);
    n.intersect = Some(Intersect::Face {
        w: STORE_SIZE,
        h: STORE_SIZE,
        left: false,
    });
    l.g
}

/// `bpmnAnnotation`: text beside an open bracket (on the left; swimlane nodes have no
/// `attachFace`).
fn annotation(ctx: &mut Ctx<'_>, n: &mut N<'_>) -> El {
    ctx.restyle(n);
    n.wrapping_width = Some(160.0);
    let classes = ctx.classes(n, "bpmn-annotation");
    let mut l = ctx.helper(n, &classes, false);
    let padding = 8.0;
    let height = max(&[28.0, l.h + padding * 2.0]);
    let width = l.w + padding * 2.0 + 6.0;
    let mut body = El::g("bpmn-annotation-body");
    body.children.push(path(
        format!(
            "M{},{} h-6 V{} h6",
            num(-width / 2.0 + 6.0),
            num(-height / 2.0),
            num(height / 2.0)
        ),
        "bpmn-annotation-bracket",
    ));
    l.first(body);
    let h = l.h;
    l.place(-width / 2.0 + padding + 6.0, -h / 2.0);
    reserve(&mut l, width, height);
    n.intersect = Some(Intersect::Face {
        w: width,
        h: height,
        left: true,
    });
    l.g
}
