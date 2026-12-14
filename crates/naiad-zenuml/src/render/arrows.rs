// Ported from @mermaid-js/diagram-zenuml 13.0.0-beta.1, `src/render/arrows.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! A message: its label, its line or self loop, its arrowhead and its sequence number.

use naiad_core::svg::{PathBuilder, Value};

use super::{Scene, n, s};
use crate::layout::{ArrowHead, Message};

/// The message line's stroke width.
const MESSAGE_STROKE: f64 = 1.5;
/// The arrowhead's length and half width.
const HEAD_LENGTH: f64 = 9.0;
const HEAD_HALF_WIDTH: f64 = 4.5;

/// Draws an arrowhead at `(tip_x, tip_y)`, pointing at `angle`.
fn draw_arrowhead(
    scene: &mut Scene<'_>,
    kind: ArrowHead,
    tip: (f64, f64),
    angle: f64,
    color: &str,
) {
    let (tip_x, tip_y) = tip;
    let (cos, sin) = (angle.cos(), angle.sin());
    let bx1 = tip_x - HEAD_LENGTH * cos - HEAD_HALF_WIDTH * sin;
    let by1 = tip_y - HEAD_LENGTH * sin + HEAD_HALF_WIDTH * cos;
    let bx2 = tip_x - HEAD_LENGTH * cos + HEAD_HALF_WIDTH * sin;
    let by2 = tip_y - HEAD_LENGTH * sin - HEAD_HALF_WIDTH * cos;
    match kind {
        ArrowHead::Filled => scene.w.leaf(
            "polygon",
            &[
                ("class", s("zenuml-arrowhead zenuml-arrowhead-filled")),
                (
                    "points",
                    Some(Value::Points(vec![tip_x, tip_y, bx1, by1, bx2, by2])),
                ),
                ("fill", s(color)),
                ("stroke", s(color)),
                ("stroke-width", n(1.0)),
            ],
        ),
        ArrowHead::Open => scene.w.leaf(
            "polyline",
            &[
                ("class", s("zenuml-arrowhead zenuml-arrowhead-open")),
                (
                    "points",
                    Some(Value::Points(vec![bx1, by1, tip_x, tip_y, bx2, by2])),
                ),
                ("fill", s("none")),
                ("stroke", s(color)),
                ("stroke-width", n(MESSAGE_STROKE)),
                ("stroke-linecap", s("round")),
                ("stroke-linejoin", s("round")),
            ],
        ),
    }
}

/// The number written over a message's start.
fn draw_sequence_number(scene: &mut Scene<'_>, msg: &Message) {
    let Some(seq) = msg.sequence_number else {
        return;
    };
    let m = scene.m;
    if m.number_radius <= 0.0 {
        return;
    }
    let dir = if msg.self_loop.is_some() || msg.to_x >= msg.from_x {
        1.0
    } else {
        -1.0
    };
    let cx = msg.from_x + dir * m.number_offset_x;
    let cy = msg.y;
    let text = seq.to_string();
    let fill = scene.paint.message_line.clone();
    scene.w.leaf(
        "circle",
        &[
            ("class", s("zenuml-seq-num-circle")),
            ("cx", n(cx)),
            ("cy", n(cy)),
            ("r", n(m.number_radius)),
            ("fill", s(&fill)),
        ],
    );
    let size = if text.len() > 2 { 9.0 } else { 11.0 };
    let text_fill = scene.paint.actor.fill.clone();
    scene.w.open(
        "text",
        &[
            ("class", s("zenuml-seq-num")),
            ("x", n(cx)),
            ("y", n(cy + 3.5)),
            ("font-size", n(size)),
            ("font-weight", s("bold")),
            ("text-anchor", s("middle")),
            ("fill", s(&text_fill)),
        ],
    );
    scene.w.text(&text);
    scene.w.close();
}

/// Draws one message.
pub(crate) fn draw_message(scene: &mut Scene<'_>, msg: &Message) {
    let line_color = scene.paint.message_line.clone();
    let text_color = scene.paint.message_text.clone();
    let class = if msg.dashed {
        "zenuml-message-line zenuml-message-dashed"
    } else {
        "zenuml-message-line"
    };
    let dash = if msg.dashed {
        scene.paint.dash_message.clone()
    } else {
        None
    };
    let line_attrs = |extra: Vec<(&'static str, Option<Value>)>| {
        let mut v = vec![
            ("class", s(class)),
            ("fill", s("none")),
            ("stroke", s(&line_color)),
            ("stroke-width", n(MESSAGE_STROKE)),
            ("stroke-dasharray", dash.as_deref().and_then(s)),
        ];
        v.extend(extra);
        v
    };
    scene.w.open(
        "g",
        &[
            (
                "class",
                Some(Value::Str(format!(
                    "zenuml-message zenuml-message-{}",
                    msg.kind
                ))),
            ),
            ("data-id", s(&msg.ast)),
            ("data-ast", s(&msg.ast)),
        ],
    );
    if !msg.label.is_empty() {
        scene.w.label(
            &msg.label_box,
            msg.label_x,
            msg.label_y,
            &[
                ("class", s("zenuml-message-label")),
                ("data-id", s(&msg.ast)),
                ("fill", s(&text_color)),
            ],
        );
    }
    match msg.self_loop {
        Some(sl) => {
            let corner = jsnum_min3(
                6.0,
                (sl.bottom - msg.y) / 3.0,
                (sl.right - msg.from_x) / 3.0,
            );
            let d = PathBuilder::new()
                .move_to(msg.from_x, msg.y)
                .line_to(sl.right - corner, msg.y)
                .quad_to(sl.right, msg.y, sl.right, msg.y + corner)
                .line_to(sl.right, sl.bottom - corner)
                .quad_to(sl.right, sl.bottom, sl.right - corner, sl.bottom)
                .line_to(msg.to_x, sl.bottom)
                .done();
            let attrs = line_attrs(vec![("d", s(&d))]);
            scene.w.leaf("path", &attrs);
            draw_arrowhead(
                scene,
                msg.arrow_head,
                (msg.to_x, sl.bottom),
                std::f64::consts::PI,
                &line_color,
            );
        }
        None => {
            let ltr = msg.to_x >= msg.from_x;
            let trim = if msg.arrow_head == ArrowHead::Filled {
                scene.m.arrow_gap
            } else {
                0.0
            };
            let stop_x = if ltr {
                msg.to_x - trim
            } else {
                msg.to_x + trim
            };
            let attrs = line_attrs(vec![
                ("x1", n(msg.from_x)),
                ("y1", n(msg.y)),
                ("x2", n(stop_x)),
                ("y2", n(msg.y)),
            ]);
            scene.w.leaf("line", &attrs);
            let angle = if ltr { 0.0 } else { std::f64::consts::PI };
            draw_arrowhead(scene, msg.arrow_head, (msg.to_x, msg.y), angle, &line_color);
        }
    }
    draw_sequence_number(scene, msg);
    scene.w.close();
}

/// `Math.min` of three numbers.
fn jsnum_min3(a: f64, b: f64, c: f64) -> f64 {
    naiad_core::jsnum::min(naiad_core::jsnum::min(a, b), c)
}
