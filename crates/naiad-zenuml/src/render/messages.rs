// Ported from @mermaid-js/diagram-zenuml 13.0.0, `src/render/arrows.ts`, `core-msg.ts` and
// `core-return.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
//
// Adapted from https://github.com/mermaid-js/zenuml-core (MIT). Copyright (c) 2022 Peng Xiao.

//! The messages: the labels, the lines and the self-call loops, the inline arrowheads (with no
//! `<defs>` or `<marker>`) and the sequence number badges.

use naiad_core::jsnum;
use naiad_core::svg::{Attrs, PathBuilder, SvgWriter, Value, scale, transforms, translate};

use super::ink::{Anchor, GroupInk, Mark, NumberKind, ink_paint, label_ink};
use super::{Paint, Scene, draw_core_text, icons, n, opt_str, s, val};
use crate::emoji::resolve_emoji;
use crate::layout::{
    CORE_FRAME_HEADER, CORE_SELF_CALL_ASYNC, CORE_SELF_CALL_SYNC, HEAD_HALF_WIDTH, HEAD_LENGTH,
    MESSAGE_STROKE, Message,
};

fn arrow_ink(ink: Option<&GroupInk>, start: f64, end: f64, fallback: &str) -> super::ink::Ink {
    ink_paint(
        ink.and_then(|i| i.change(Mark::Arrow, start, end, false)),
        fallback,
    )
}

/// The fill and filter of a label.
fn label_attrs(
    ink: Option<&GroupInk>,
    x: f64,
    width: f64,
    fallback: &str,
    anchor: Anchor,
    number: Option<NumberKind>,
) -> (Option<Value>, Option<Value>) {
    let (fill, filter) = label_ink(ink, x, width, fallback, anchor, number);
    (Some(fill), filter)
}

fn draw_sequence_number(w: &mut SvgWriter, msg: &Message, paint: &Paint, ink: Option<&GroupInk>) {
    let Some(badge) = &msg.sequence_badge else {
        return;
    };
    let rect = badge.rect;
    w.leaf(
        "rect",
        &[
            ("x", n(rect.x)),
            ("y", n(rect.y)),
            ("width", n(rect.width)),
            ("height", n(rect.height)),
            ("class", s("zenuml-seq-num-badge")),
            ("rx", n(2.0)),
            ("fill", s(&paint.sequence)),
            ("fill-opacity", n(super::ink::NUMBER_BADGE_OPACITY)),
        ],
    );
    let x = rect.x + rect.width - 4.0;
    let (fill, filter) = label_attrs(
        ink,
        x,
        rect.width - 8.0,
        &paint.sequence,
        Anchor::End,
        Some(NumberKind::WithBadge),
    );
    w.open(
        "text",
        &[
            ("class", s("zenuml-seq-num")),
            ("font-size", n(12.0)),
            ("fill", fill),
            ("filter", filter),
            ("x", n(x)),
            ("y", n(rect.y + 12.0)),
            ("text-anchor", s("end")),
        ],
    );
    w.text(&badge.text);
    w.close();
}

/// The `translate(..)` of a head: the Core message head is a 7x9 box met by a 7x10 viewport.
fn draw_message_head(
    w: &mut SvgWriter,
    kind: &str,
    end_x: f64,
    shaft_y: f64,
    ltr: bool,
    color: &str,
    ink: Option<&GroupInk>,
) {
    let left = if ltr { end_x - 5.0 } else { end_x };
    let chosen = arrow_ink(ink, left, left + 5.15, color);
    let mut path = PathBuilder::new()
        .move_to(1.0, 1.25)
        .line_to(6.15, 4.5)
        .line_to(1.0, 7.75);
    if kind == "filled" {
        path = path.close();
    }
    w.open(
        "g",
        &[
            (
                "class",
                s(&format!("zenuml-arrowhead zenuml-arrowhead-{kind}")),
            ),
            (
                "transform",
                s(&translate(
                    if ltr { end_x - 7.0 } else { end_x },
                    shaft_y - 5.0,
                )),
            ),
        ],
    );
    w.open(
        "g",
        &[(
            "transform",
            if ltr {
                None
            } else {
                s(&transforms(&[&scale(-1.0, 1.0), &translate(-7.0, 0.0)]))
            },
        )],
    );
    w.leaf(
        "path",
        &[
            ("d", s(&path.done())),
            ("transform", s(&translate(1.0, 0.5))),
            ("stroke-linecap", s("round")),
            ("stroke-width", n(MESSAGE_STROKE)),
            ("stroke", s(&chosen.color)),
            ("filter", chosen.filter.map(Value::Str)),
            (
                "fill",
                if kind == "filled" {
                    s(&chosen.color)
                } else {
                    s("none")
                },
            ),
        ],
    );
    w.close();
    w.close();
}

/// A single text run with no style.
fn plain_text(msg: &Message) -> Option<String> {
    let lines = &msg.label_box.lines;
    if lines.len() != 1 || lines[0].len() != 1 {
        return None;
    }
    let span = &lines[0][0];
    (span.style == naiad_core::text::Style::NONE).then(|| span.text.clone())
}

fn draw_message_label(w: &mut SvgWriter, msg: &Message, paint: &Paint, ink: Option<&GroupInk>) {
    let (fill, filter) = label_attrs(
        ink,
        msg.label_x,
        msg.label_box.width,
        &paint.message_text,
        Anchor::Middle,
        None,
    );
    let attrs = || {
        Attrs::new()
            .with("class", val("zenuml-message-label"))
            .with("data-id", val(msg.ast.as_str()))
            .with("fill", fill.clone())
            .with("filter", filter.clone())
            .with("font-size", val(paint.message_font_size))
    };
    if let Some(return_type) = &msg.return_type {
        w.open(
            "text",
            &attrs()
                .with("x", val(msg.label_x))
                .with("y", val(msg.y.floor() - 2.0))
                .with("text-anchor", val("middle")),
        );
        w.text(&resolve_emoji(&msg.label));
        for part in [":".to_owned(), resolve_emoji(return_type)] {
            w.open("tspan", &[("dx", n(4.0))]);
            w.text(&part);
            w.close();
        }
        w.close();
        return;
    }
    let plain = plain_text(msg);
    if msg.self_loop.is_none() && (msg.label.is_empty() || plain.is_some()) {
        let returned = msg.kind == "return";
        // Core HTML puts the return label one pixel below its number baseline.
        let y = if returned {
            msg.y.floor() - 2.0
        } else {
            msg.y - 2.5
        };
        draw_core_text(
            w,
            attrs()
                .with("x", val(msg.label_x))
                .with("y", val(y))
                .with("text-anchor", val("middle")),
            plain.as_deref().unwrap_or(""),
        );
        return;
    }
    w.label(&msg.label_box, msg.label_x, msg.label_y, &attrs());
}

/// Regular returns use a separate paint pass and a shorter, freestanding tip.
fn draw_return_arrow(w: &mut SvgWriter, msg: &Message, paint: &Paint, ink: Option<&GroupInk>) {
    let direction = if msg.to_x > msg.from_x {
        1.0
    } else if msg.to_x < msg.from_x {
        -1.0
    } else {
        0.0
    };
    let shaft_y = msg.y.floor() + 0.5;
    let shoulder = msg.to_x - direction * HEAD_LENGTH;
    let shaft = arrow_ink(ink, msg.from_x, msg.to_x, &paint.message_line);
    let head = arrow_ink(
        ink,
        shoulder + direction,
        msg.to_x + direction,
        &paint.message_line,
    );
    w.leaf(
        "line",
        &[
            ("class", s("zenuml-message-line zenuml-message-dashed")),
            ("x1", n(msg.from_x)),
            ("y1", n(shaft_y)),
            ("x2", n(msg.to_x)),
            ("y2", n(shaft_y)),
            ("stroke", s(&shaft.color)),
            ("filter", shaft.filter.map(Value::Str)),
            ("stroke-width", n(MESSAGE_STROKE)),
            ("stroke-dasharray", opt_str(&paint.dash_message)),
        ],
    );
    w.leaf(
        "polyline",
        &[
            ("class", s("zenuml-arrowhead zenuml-arrowhead-open")),
            (
                "points",
                Some(Value::Points(vec![
                    shoulder,
                    shaft_y - HEAD_HALF_WIDTH,
                    msg.to_x,
                    shaft_y,
                    shoulder,
                    shaft_y + HEAD_HALF_WIDTH,
                ])),
            ),
            ("transform", s(&translate(direction, 0.0))),
            ("fill", s("none")),
            ("stroke", s(&head.color)),
            ("filter", head.filter.map(Value::Str)),
            ("stroke-width", n(MESSAGE_STROKE)),
            ("stroke-linecap", s("round")),
        ],
    );
}

fn draw_arrowhead(
    w: &mut SvgWriter,
    kind: &str,
    tip_x: f64,
    tip_y: f64,
    angle: f64,
    color: &str,
    ink: Option<&GroupInk>,
) {
    let cos = angle.cos();
    let sin = angle.sin();
    let bx1 = tip_x - HEAD_LENGTH * cos - HEAD_HALF_WIDTH * sin;
    let by1 = tip_y - HEAD_LENGTH * sin + HEAD_HALF_WIDTH * cos;
    let bx2 = tip_x - HEAD_LENGTH * cos + HEAD_HALF_WIDTH * sin;
    let by2 = tip_y - HEAD_LENGTH * sin - HEAD_HALF_WIDTH * cos;
    let chosen = arrow_ink(
        ink,
        jsnum::min(jsnum::min(tip_x, bx1), bx2),
        jsnum::max(jsnum::max(tip_x, bx1), bx2),
        color,
    );
    if kind == "filled" {
        w.leaf(
            "polygon",
            &[
                ("class", s("zenuml-arrowhead zenuml-arrowhead-filled")),
                (
                    "points",
                    Some(Value::Points(vec![tip_x, tip_y, bx1, by1, bx2, by2])),
                ),
                ("fill", s(&chosen.color)),
                ("stroke", s(&chosen.color)),
                ("filter", chosen.filter.map(Value::Str)),
                ("stroke-width", n(1.0)),
            ],
        );
    } else {
        w.leaf(
            "polyline",
            &[
                ("class", s("zenuml-arrowhead zenuml-arrowhead-open")),
                (
                    "points",
                    Some(Value::Points(vec![bx1, by1, tip_x, tip_y, bx2, by2])),
                ),
                ("fill", s("none")),
                ("stroke", s(&chosen.color)),
                ("filter", chosen.filter.map(Value::Str)),
                ("stroke-width", n(MESSAGE_STROKE)),
                ("stroke-linecap", s("round")),
                ("stroke-linejoin", s("round")),
            ],
        );
    }
}

fn draw_call_arrow(w: &mut SvgWriter, msg: &Message, paint: &Paint, ink: Option<&GroupInk>) {
    let line = arrow_ink(
        ink,
        msg.from_x,
        msg.self_loop.map_or(msg.to_x, |l| l.right),
        &paint.message_line,
    );
    let class = if msg.dashed {
        "zenuml-message-line zenuml-message-dashed"
    } else {
        "zenuml-message-line"
    };
    let line_attrs = || {
        Attrs::new()
            .with("class", val(class))
            .with("fill", val("none"))
            .with("stroke", val(line.color.as_str()))
            .with("filter", line.filter.clone().map(Value::Str))
            .with("stroke-width", val(MESSAGE_STROKE))
            .with(
                "stroke-dasharray",
                if msg.dashed {
                    paint.dash_message.clone().map(Value::Str)
                } else {
                    None
                },
            )
    };
    if let Some(self_loop) = msg.self_loop {
        let (right, bottom) = (self_loop.right, self_loop.bottom);
        let corner = jsnum::min(
            jsnum::min(6.0, (bottom - msg.y) / 3.0),
            (right - msg.from_x) / 3.0,
        );
        let d = PathBuilder::new()
            .move_to(msg.from_x, msg.y)
            .line_to(right - corner, msg.y)
            .quad_to(right, msg.y, right, msg.y + corner)
            .line_to(right, bottom - corner)
            .quad_to(right, bottom, right - corner, bottom)
            .line_to(msg.to_x, bottom)
            .done();
        w.leaf("path", &line_attrs().with("d", val(d)));
        draw_arrowhead(
            w,
            msg.arrow_head,
            msg.to_x,
            bottom,
            std::f64::consts::PI,
            &paint.message_line,
            ink,
        );
    } else {
        let ltr = msg.to_x >= msg.from_x;
        let start_x = msg.from_x + if ltr { 1.0 } else { 0.0 };
        let tip_x = msg.to_x + if ltr { 0.0 } else { 1.0 };
        w.leaf(
            "line",
            &line_attrs()
                .with("x1", val(start_x))
                .with("y1", val(msg.y))
                .with("x2", val(tip_x))
                .with("y2", val(msg.y)),
        );
        draw_message_head(
            w,
            msg.arrow_head,
            tip_x,
            msg.y,
            ltr,
            &paint.message_line,
            ink,
        );
    }
}

fn draw_core_self_call(
    w: &mut SvgWriter,
    msg: &Message,
    paint: &Paint,
    top: f64,
    ink: Option<&GroupInk>,
) {
    let x = msg.from_x;
    let is_async = msg.kind == "async";
    let metrics = if is_async {
        CORE_SELF_CALL_ASYNC
    } else {
        CORE_SELF_CALL_SYNC
    };
    let loop_ink = arrow_ink(ink, x + 1.0, x + 29.0, &paint.message_line);
    let tip_x = x + if is_async { 1.0 } else { 8.0 };
    let arrow = arrow_ink(ink, tip_x, tip_x + 7.0, &paint.message_line);
    let path = PathBuilder::new()
        .move_to(0.0, 2.0)
        .line_to(26.0, 2.0)
        .quad_to(28.0, 2.0, 28.0, 4.0)
        .line_to(28.0, 13.0)
        .quad_to(28.0, 15.0, 26.0, 15.0)
        .line_to(if is_async { 1.0 } else { 14.0 }, 15.0)
        .done();
    w.open(
        "svg",
        &[
            ("x", n(x + 1.0)),
            ("y", n(top + metrics.arrow_top)),
            ("width", n(30.0)),
            ("height", n(24.0)),
            ("viewBox", Some(Value::Nums(vec![0.0, 0.0, 30.0, 24.0]))),
        ],
    );
    w.leaf(
        "path",
        &[
            ("d", s(&path)),
            ("fill", s("none")),
            ("stroke", s(&loop_ink.color)),
            ("filter", loop_ink.filter.map(Value::Str)),
            ("stroke-width", n(1.0)),
            ("class", s("self-call-line")),
        ],
    );
    w.open(
        "g",
        &[(
            "transform",
            s(&translate(if is_async { 0.0 } else { 7.0 }, 10.0)),
        )],
    );
    w.open(
        "svg",
        &[
            ("height", n(10.0)),
            ("width", n(7.0)),
            ("viewBox", Some(Value::Nums(vec![0.0, 0.0, 7.0, 9.0]))),
        ],
    );
    w.open(
        "g",
        &[(
            "transform",
            s(&transforms(&[&scale(-1.0, 1.0), &translate(-7.0, 0.0)])),
        )],
    );
    let mut tip = PathBuilder::new()
        .move_to(1.0, 1.25)
        .line_to(6.15, 4.5)
        .line_to(1.0, 7.75);
    if !is_async {
        tip = tip.close();
    }
    w.leaf(
        "path",
        &[
            ("d", s(&tip.done())),
            ("stroke", s(&arrow.color)),
            ("filter", arrow.filter.map(Value::Str)),
            ("fill", if is_async { s("none") } else { s(&arrow.color) }),
            ("stroke-linecap", s("round")),
            ("stroke-width", n(1.0)),
        ],
    );
    w.close();
    w.close();
    w.close();
    w.close();
    let (fill, filter) = label_attrs(
        ink,
        x + 6.0,
        msg.label_box.width,
        &paint.message_text,
        Anchor::Start,
        None,
    );
    let attrs = Attrs::new()
        .with("x", val(x + 6.0))
        .with("y", val(top + metrics.label_baseline))
        .with("text-anchor", val("start"))
        .with("fill", fill)
        .with("filter", filter)
        .with("font-size", val(paint.message_font_size))
        .with("class", val("zenuml-message-label message-label"));
    let signature = resolve_emoji(naiad_core::preprocess::js_trim(&msg.label));
    let Some(assignment) = &msg.self_assignment else {
        draw_core_text(w, attrs, &signature);
        return;
    };
    w.open("text", &attrs);
    for (text, text_x) in [
        (assignment.name.as_str(), None),
        ("=", Some(assignment.equals_x)),
        (signature.as_str(), Some(assignment.signature_x)),
    ] {
        w.open("tspan", &[("x", text_x.and_then(n))]);
        w.text(text);
        w.close();
    }
    w.close();
}

fn draw_core_creation(w: &mut SvgWriter, msg: &Message, paint: &Paint, ink: Option<&GroupInk>) {
    let rtl = msg.to_x < msg.from_x;
    let from_x = msg.from_x + if rtl { 0.0 } else { 1.0 };
    let points = if rtl { 1.0 } else { -1.0 };
    let (to_x, y) = (msg.to_x, msg.y);
    let shaft = arrow_ink(ink, from_x, to_x, &paint.message_line);
    let edge = to_x + if rtl { -1.0 } else { 1.0 };
    let head = arrow_ink(ink, edge, edge + points * HEAD_LENGTH, &paint.message_line);
    w.leaf(
        "line",
        &[
            ("x1", n(from_x)),
            ("y1", n(y)),
            ("x2", n(to_x)),
            ("y2", n(y)),
            ("stroke", s(&shaft.color)),
            ("filter", shaft.filter.map(Value::Str)),
            ("stroke-width", n(1.0)),
            ("stroke-dasharray", opt_str(&paint.dash_message)),
            ("class", s("message-line")),
        ],
    );
    w.leaf(
        "polyline",
        &[
            (
                "points",
                Some(Value::Points(vec![
                    to_x + points * HEAD_LENGTH,
                    y - HEAD_HALF_WIDTH,
                    to_x,
                    y,
                    to_x + points * HEAD_LENGTH,
                    y + HEAD_HALF_WIDTH,
                ])),
            ),
            (
                "transform",
                s(&translate(if rtl { -1.0 } else { 1.0 }, 0.0)),
            ),
            ("fill", s("none")),
            ("stroke", s(&head.color)),
            ("filter", head.filter.map(Value::Str)),
            ("stroke-linecap", s("round")),
        ],
    );
    let label_x = from_x + (to_x - from_x) / 2.0 + if rtl { 3.5 } else { -3.0 };
    let (fill, filter) = label_attrs(
        ink,
        label_x,
        msg.label_box.width,
        &paint.message_text,
        Anchor::Middle,
        None,
    );
    w.open(
        "text",
        &[
            ("x", n(label_x)),
            ("y", n(y - 3.0)),
            ("fill", fill),
            ("filter", filter),
            ("font-size", n(paint.message_font_size)),
            ("text-anchor", s("middle")),
            ("class", s("zenuml-message-label message-label")),
        ],
    );
    let payload = msg
        .label
        .strip_prefix('\u{ab}')
        .and_then(|rest| rest.strip_suffix('\u{bb}'))
        .filter(|p| !p.is_empty() && *p != "create");
    if let Some(payload) = payload {
        w.open("tspan", &[]);
        w.text("\u{ab}");
        w.close();
        w.open("tspan", &[("dx", n(4.0))]);
        w.text(payload);
        w.close();
        w.open("tspan", &[("dx", n(4.0))]);
        w.text("\u{bb}");
        w.close();
    } else {
        w.open("tspan", &[]);
        w.text(&msg.label);
        w.close();
    }
    w.close();
    if let Some(badge) = &msg.sequence_badge {
        let number_x = jsnum::min(from_x, to_x) - 4.0;
        let (fill, filter) = label_attrs(
            ink,
            number_x,
            badge.rect.width - 8.0,
            &paint.sequence,
            Anchor::End,
            Some(NumberKind::WithoutBadge),
        );
        w.open(
            "text",
            &[
                ("x", n(number_x)),
                ("y", n(y - 3.0)),
                ("text-anchor", s("end")),
                ("font-size", n(12.0)),
                ("fill", fill),
                ("filter", filter),
                ("class", s("zenuml-seq-num seq-number")),
            ],
        );
        w.text(&badge.text);
        w.close();
    }
}

/// A self return has an icon and label and does not draw a second call loop.
fn draw_core_self_return(w: &mut SvgWriter, r: &Message, paint: &Paint, ink: Option<&GroupInk>) {
    let icon_size = 12.0;
    let icon_margin = 4.0;
    let icon_x = r.from_x + icon_margin;
    let icon_y = r.y - 12.0;
    let label_x = icon_x + icon_size + icon_margin;
    let label_y = r.y - 1.0;
    let icon = ink_paint(
        ink.and_then(|i| i.change(Mark::Label, icon_x, icon_x + icon_size, false)),
        &paint.message_text,
    );
    icons::draw_return_icon(w, icon_x, icon_y, icon_size, &icon.color, icon.filter);
    let (fill, filter) = label_attrs(
        ink,
        label_x,
        r.label_box.width,
        &paint.message_text,
        Anchor::Start,
        None,
    );
    draw_core_text(
        w,
        Attrs::new()
            .with("x", val(label_x))
            .with("y", val(label_y))
            .with("text-anchor", val("start"))
            .with("class", val("zenuml-message-label return-label"))
            .with("fill", fill)
            .with("filter", filter)
            .with("font-size", val(paint.message_font_size)),
        &resolve_emoji(&r.label),
    );
}

/// Draws a single message: label, line or self loop, inline arrowhead and sequence number.
fn draw_message(w: &mut SvgWriter, msg: &Message, paint: &Paint, ink: Option<&GroupInk>) {
    let class = format!("zenuml-message zenuml-message-{}", msg.kind);
    w.open(
        "g",
        &[
            ("class", s(&class)),
            ("data-id", s(&msg.ast)),
            ("data-ast", s(&msg.ast)),
        ],
    );
    if msg.kind == "create" {
        draw_core_creation(w, msg, paint, ink);
        w.close();
        return;
    }
    if let Some(top) = msg.core_self_top {
        draw_core_self_call(w, msg, paint, top, ink);
        draw_sequence_number(w, msg, paint, ink);
        w.close();
        return;
    }
    if msg.kind == "return" && msg.from == msg.to {
        draw_core_self_return(w, msg, paint, ink);
        w.close();
        return;
    }
    if msg.kind == "return" && msg.self_loop.is_none() {
        draw_return_arrow(w, msg, paint, ink);
    } else {
        draw_call_arrow(w, msg, paint, ink);
    }
    draw_message_label(w, msg, paint, ink);
    draw_sequence_number(w, msg, paint, ink);
    w.close();
}

pub(crate) fn draw_messages(scene: &mut Scene<'_>) {
    if scene.layout.messages.is_empty() {
        return;
    }
    let mut ordered: [Vec<&Message>; 4] = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for message in &scene.layout.messages {
        let mut layer = usize::from(message.self_loop.is_some());
        if message.kind == "create" {
            layer = 2;
        }
        if message.kind == "return" {
            layer = 3;
        }
        ordered[layer].push(message);
    }
    scene.w.open("g", &[("class", s("zenuml-messages"))]);
    for layer in &ordered {
        for message in layer {
            draw_message(scene.w, message, scene.paint, scene.ink);
        }
    }
    scene.w.close();
    let _ = CORE_FRAME_HEADER;
}
