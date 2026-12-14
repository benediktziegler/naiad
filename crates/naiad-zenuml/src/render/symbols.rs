// Ported from @mermaid-js/diagram-zenuml 13.0.0-beta.1, `src/render/symbols.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! A participant's shape and its stacked labels: a box, a stack of boxes, a queue, a cylinder,
//! an actor, a boundary, a control, an entity or a starter dot.

use naiad_core::jsnum;
use naiad_core::svg::{PathBuilder, Value};

use super::{Scene, n, opt, resolve_author_color, s};
use crate::layout::{GLYPH_KINDS, Participant};

/// The stroke of a figure's shapes.
const FIGURE_STROKE: f64 = 1.75;
/// The offset of a collection's stacked boxes.
const STACK_OFFSET: f64 = 5.0;

/// The fill of a participant: its colour, or the theme's actor fill.
fn box_fill(scene: &mut Scene<'_>, p: &Participant) -> String {
    let fallback = scene.paint.actor.fill.clone();
    resolve_author_color(p.color.as_deref(), &fallback, scene.warnings)
}

/// The attributes of a participant's box: class, fill, stroke and stroke width.
fn box_attrs(scene: &mut Scene<'_>, p: &Participant) -> Vec<(&'static str, Option<Value>)> {
    let fill = box_fill(scene, p);
    vec![
        ("class", s("zenuml-actor-box")),
        ("fill", s(&fill)),
        ("stroke", s(&scene.paint.actor.stroke)),
        ("stroke-width", s(&scene.paint.actor.stroke_width)),
    ]
}

/// The attributes of a figure: its fill, stroke, stroke width and shadow.
fn figure_attrs(scene: &mut Scene<'_>, p: &Participant) -> Vec<(&'static str, Option<Value>)> {
    let fill = box_fill(scene, p);
    vec![
        ("fill", s(&fill)),
        ("stroke", s(&scene.paint.actor.stroke)),
        ("stroke-width", n(FIGURE_STROKE)),
        ("filter", opt(scene.paint.shadow.as_ref())),
    ]
}

/// The glyph band's height: the participant's own, else the theme's, else the classic height.
fn glyph_band_height(scene: &Scene<'_>, p: &Participant) -> f64 {
    p.glyph_band
        .unwrap_or(if scene.paint.actor.glyph_band > 0.0 {
            scene.paint.actor.glyph_band
        } else {
            scene.m.glyph_classic_height
        })
}

fn with_extra(
    mut base: Vec<(&'static str, Option<Value>)>,
    extra: Vec<(&'static str, Option<Value>)>,
) -> Vec<(&'static str, Option<Value>)> {
    base.extend(extra);
    base
}

fn draw_participant_box(scene: &mut Scene<'_>, p: &Participant, y: f64) {
    let r = scene.paint.actor.radius;
    let attrs = with_extra(
        box_attrs(scene, p),
        vec![
            ("x", n(p.x)),
            ("y", n(y)),
            ("width", n(p.width)),
            ("height", n(p.height)),
            ("rx", n(r)),
            ("ry", n(r)),
            ("filter", opt(scene.paint.shadow.as_ref())),
        ],
    );
    scene.w.leaf("rect", &attrs);
}

fn draw_collections(scene: &mut Scene<'_>, p: &Participant, y: f64) {
    let r = scene.paint.actor.radius;
    let h = jsnum::max(12.0, p.height - STACK_OFFSET);
    let shadow = opt(scene.paint.shadow.as_ref());
    scene.w.open("g", &[("filter", shadow)]);
    let back = with_extra(
        box_attrs(scene, p),
        vec![
            ("x", n(p.x + STACK_OFFSET)),
            ("y", n(y)),
            ("width", n(p.width - STACK_OFFSET)),
            ("height", n(h)),
            ("rx", n(r)),
            ("ry", n(r)),
        ],
    );
    scene.w.leaf("rect", &back);
    let front = with_extra(
        box_attrs(scene, p),
        vec![
            ("x", n(p.x)),
            ("y", n(y + STACK_OFFSET)),
            ("width", n(p.width - STACK_OFFSET)),
            ("height", n(h)),
            ("rx", n(r)),
            ("ry", n(r)),
        ],
    );
    scene.w.leaf("rect", &front);
    scene.w.close();
}

/// The queue's shell: a rounded box with a cap on its right.
fn queue_shell(left: f64, right: f64, top: f64, bottom: f64, rx: f64, ry: f64) -> String {
    PathBuilder::new()
        .move_to(left, top)
        .arc_to(rx, ry, 0.0, false, false, left, bottom)
        .line_to(right, bottom)
        .arc_to(rx, ry, 0.0, false, false, right, top)
        .close()
        .done()
}

fn draw_queue(scene: &mut Scene<'_>, p: &Participant, y: f64) {
    let rx = jsnum::min(10.0, p.width / 6.0);
    let (left, right) = (p.x + rx, p.x + p.width - rx);
    let (top, bottom) = (y, y + p.height);
    let ry = p.height / 2.0;
    let shell = queue_shell(left, right, top, bottom, rx, ry);
    let cap = PathBuilder::new()
        .move_to(right, top)
        .arc_to(rx, ry, 0.0, false, false, right, bottom)
        .done();
    let attrs = with_extra(
        box_attrs(scene, p),
        vec![("filter", opt(scene.paint.shadow.as_ref()))],
    );
    scene.w.open("g", &attrs);
    scene.w.leaf("path", &[("d", s(&shell))]);
    scene.w.leaf("path", &[("d", s(&cap))]);
    scene.w.close();
}

fn draw_database(scene: &mut Scene<'_>, p: &Participant, y: f64) {
    let band = glyph_band_height(scene, p);
    let cyl_w = jsnum::min(44.0, p.width * 0.5);
    let rx = cyl_w / 2.0;
    let ry = jsnum::min(7.0, band / 5.0);
    let h = jsnum::max(ry * 3.0, band - 4.0);
    let cx = p.centre_x;
    let (x0, x1) = (cx - rx, cx + rx);
    let top_y = y + 2.0 + ry;
    let bot_y = y + 2.0 + h - ry;
    let d = PathBuilder::new()
        .move_to(x0, top_y)
        .arc_to(rx, ry, 0.0, false, false, x1, top_y)
        .arc_to(rx, ry, 0.0, false, false, x0, top_y)
        .line_to(x0, bot_y)
        .arc_to(rx, ry, 0.0, false, false, x1, bot_y)
        .line_to(x1, top_y)
        .done();
    let attrs = with_extra(
        box_attrs(scene, p),
        vec![("d", s(&d)), ("filter", opt(scene.paint.shadow.as_ref()))],
    );
    scene.w.leaf("path", &attrs);
}

/// The figure of a figure group with no filter of its own.
fn open_figure(scene: &mut Scene<'_>, p: &Participant, filter: Option<Value>) {
    let mut attrs = figure_attrs(scene, p);
    for (name, value) in &mut attrs {
        if *name == "filter" {
            *value = filter.clone();
        }
    }
    scene.w.open("g", &attrs);
}

fn draw_actor(scene: &mut Scene<'_>, p: &Participant, y: f64) {
    let band = glyph_band_height(scene, p);
    let cx = p.centre_x;
    let head_r = jsnum::min(8.0, band * 0.2);
    let head_cy = y + head_r + 2.0;
    let neck_y = head_cy + head_r;
    let arm_y = neck_y + band * 0.16;
    let hip_y = neck_y + band * 0.4;
    let foot_y = y + band - 2.0;
    let arm_span = head_r * 1.8;
    let leg_span = head_r * 1.4;
    open_figure(scene, p, None);
    scene.w.leaf(
        "circle",
        &[("cx", n(cx)), ("cy", n(head_cy)), ("r", n(head_r))],
    );
    scene.w.leaf(
        "line",
        &[
            ("x1", n(cx)),
            ("y1", n(neck_y)),
            ("x2", n(cx)),
            ("y2", n(hip_y)),
        ],
    );
    scene.w.leaf(
        "line",
        &[
            ("x1", n(cx - arm_span)),
            ("y1", n(arm_y)),
            ("x2", n(cx + arm_span)),
            ("y2", n(arm_y)),
        ],
    );
    scene.w.leaf(
        "line",
        &[
            ("x1", n(cx)),
            ("y1", n(hip_y)),
            ("x2", n(cx - leg_span)),
            ("y2", n(foot_y)),
        ],
    );
    scene.w.leaf(
        "line",
        &[
            ("x1", n(cx)),
            ("y1", n(hip_y)),
            ("x2", n(cx + leg_span)),
            ("y2", n(foot_y)),
        ],
    );
    scene.w.close();
}

fn draw_boundary(scene: &mut Scene<'_>, p: &Participant, y: f64) {
    let band = glyph_band_height(scene, p);
    let r = jsnum::min(16.0, (band - 6.0) / 2.0);
    let cx = p.centre_x + r * 0.35;
    let cy = y + band / 2.0;
    let bar_x = cx - r * 2.1;
    let shadow = opt(scene.paint.shadow.as_ref());
    open_figure(scene, p, shadow);
    scene.w.leaf(
        "line",
        &[
            ("x1", n(bar_x)),
            ("y1", n(cy - r * 0.75)),
            ("x2", n(bar_x)),
            ("y2", n(cy + r * 0.75)),
        ],
    );
    scene.w.leaf(
        "line",
        &[
            ("x1", n(bar_x)),
            ("y1", n(cy)),
            ("x2", n(cx - r)),
            ("y2", n(cy)),
        ],
    );
    scene
        .w
        .leaf("circle", &[("cx", n(cx)), ("cy", n(cy)), ("r", n(r))]);
    scene.w.close();
}

fn draw_control(scene: &mut Scene<'_>, p: &Participant, y: f64) {
    let band = glyph_band_height(scene, p);
    let r = jsnum::min(16.0, (band - 8.0) / 2.0);
    let cx = p.centre_x;
    let cy = y + band / 2.0 + 2.0;
    let tip_y = cy - r;
    let shadow = opt(scene.paint.shadow.as_ref());
    open_figure(scene, p, shadow);
    scene
        .w
        .leaf("circle", &[("cx", n(cx)), ("cy", n(cy)), ("r", n(r))]);
    scene.w.leaf(
        "polyline",
        &[
            (
                "points",
                Some(Value::Points(vec![
                    cx + 5.0,
                    tip_y - 5.0,
                    cx - 2.0,
                    tip_y,
                    cx + 5.0,
                    tip_y + 5.0,
                ])),
            ),
            ("fill", s("none")),
        ],
    );
    scene.w.close();
}

fn draw_entity(scene: &mut Scene<'_>, p: &Participant, y: f64) {
    let band = glyph_band_height(scene, p);
    let r = jsnum::min(16.0, (band - 6.0) / 2.0);
    let cy = y + band / 2.0;
    let shadow = opt(scene.paint.shadow.as_ref());
    open_figure(scene, p, shadow);
    let cx = p.centre_x;
    scene
        .w
        .leaf("circle", &[("cx", n(cx)), ("cy", n(cy)), ("r", n(r))]);
    scene.w.leaf(
        "line",
        &[
            ("x1", n(cx - r)),
            ("y1", n(cy + r)),
            ("x2", n(cx + r)),
            ("y2", n(cy + r)),
        ],
    );
    scene.w.close();
}

fn draw_starter(scene: &mut Scene<'_>, p: &Participant, y: f64) {
    let cx = p.centre_x;
    let cy = if p.is_implicit_starter {
        y + p.height / 2.0
    } else {
        y + glyph_band_height(scene, p) / 2.0
    };
    let r = scene.m.starter_radius;
    let fill = scene.paint.starter.clone();
    scene.w.leaf(
        "circle",
        &[
            ("class", s("zenuml-starter")),
            ("cx", n(cx)),
            ("cy", n(cy)),
            ("r", n(r)),
            ("fill", s(&fill)),
            ("stroke", s(&fill)),
        ],
    );
}

/// The shape a participant of `kind` is drawn with.
fn draw_shape(scene: &mut Scene<'_>, p: &Participant, y: f64) {
    match p.kind {
        "collections" => draw_collections(scene, p, y),
        "queue" => draw_queue(scene, p, y),
        "database" => draw_database(scene, p, y),
        "actor" => draw_actor(scene, p, y),
        "boundary" => draw_boundary(scene, p, y),
        "control" => draw_control(scene, p, y),
        "entity" => draw_entity(scene, p, y),
        "starter" => draw_starter(scene, p, y),
        _ => draw_participant_box(scene, p, y),
    }
}

/// Where the label stack of a participant starts.
fn label_stack_start_y(scene: &Scene<'_>, p: &Participant, y: f64, total_h: f64) -> f64 {
    if GLYPH_KINDS.contains(&p.kind) {
        return y + glyph_band_height(scene, p) + scene.m.glyph_label_gap;
    }
    if p.kind == "collections" {
        let box_h = jsnum::max(12.0, p.height - STACK_OFFSET);
        return y + STACK_OFFSET + (box_h - total_h) / 2.0;
    }
    y + (p.height - total_h) / 2.0
}

/// Draws a participant's labels, the badge and stereotype above the name.
fn draw_participant_labels(scene: &mut Scene<'_>, p: &Participant, y: f64) {
    if p.is_implicit_starter {
        return;
    }
    let cx = if p.kind == "collections" {
        p.x + (p.width - STACK_OFFSET) / 2.0
    } else {
        p.centre_x
    };
    // (box, small): the badge, the stereotype, then the name.
    let mut items: Vec<(&naiad_core::text::LabelBox, bool)> = Vec::new();
    if let Some(b) = &p.badge_box {
        items.push((b, true));
    }
    if let Some(b) = &p.stereotype_box {
        items.push((b, true));
    }
    items.push((&p.label_box, false));
    let gap = scene.m.participant_line_gap;
    let total_h: f64 =
        items.iter().map(|(b, _)| b.height).sum::<f64>() + (items.len() - 1) as f64 * gap;
    let mut cursor_y = label_stack_start_y(scene, p, y, total_h);
    let text_fill = scene.paint.actor.text.clone();
    for (lb, small) in items {
        scene.w.label(
            lb,
            cx,
            cursor_y + lb.height / 2.0,
            &[
                (
                    "class",
                    s(if small {
                        "zenuml-actor-meta"
                    } else {
                        "zenuml-actor-label"
                    }),
                ),
                ("data-id", s(&p.id)),
                ("fill", s(&text_fill)),
                ("font-weight", s(if small { "normal" } else { "bold" })),
            ],
        );
        cursor_y += lb.height + gap;
    }
}

/// Draws a participant's shape and labels, at the top (`position` `top`) or under the lifeline.
pub(crate) fn draw_participant_symbol(
    scene: &mut Scene<'_>,
    p: &Participant,
    y: f64,
    position: &str,
) {
    let class = format!(
        "zenuml-participant-box zenuml-participant-{position} zenuml-kind-{}",
        p.kind
    );
    scene.w.open(
        "g",
        &[("class", Some(Value::Str(class))), ("data-id", s(&p.id))],
    );
    draw_shape(scene, p, y);
    draw_participant_labels(scene, p, y);
    scene.w.close();
}
