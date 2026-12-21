// Ported from @mermaid-js/diagram-zenuml 13.0.0, `src/render/symbols.ts` and
// `src/render/icons/participants.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
//
// Adapted from https://github.com/mermaid-js/zenuml-core (MIT). Copyright (c) 2022 Peng Xiao.

//! Participant shapes: the box or the figure, and the stacked labels (`@Annotator`,
//! `<<stereotype>>`, name). Branches only on `glyphBand > 0`, never on the theme name or the look.

use naiad_core::jsnum;
use naiad_core::svg::{Attrs, PathBuilder, SvgWriter, Value, translate};
use naiad_core::text::{LabelBox, Style};
use naiad_core::theme::color::parse_color;

use super::icons::{checked_path_data, draw_core_robustness_icon};
use super::ink::group_title_ink;
use super::{ActorPaint, Scene, n, resolve_author_color, s, val};
use crate::layout::{Metrics, PARTICIPANT_EMOJI_WIDTH, Participant, is_glyph_kind};

const FIGURE_STROKE: f64 = 1.0;
const STACK_OFFSET: f64 = 5.0;

/// A participant's geometry, which the icon drawers shift into a local box.
#[derive(Clone, Copy)]
struct Geo {
    x: f64,
    center_x: f64,
    width: f64,
    height: f64,
}

/// `participantPaint`: the colour an author set on a participant.
fn participant_paint(
    p: &Participant,
    actor: &ActorPaint,
    frame: Option<[f64; 4]>,
    warnings: &mut Vec<naiad_core::Diagnostic>,
) -> ActorPaint {
    let Some(color) = &p.color else {
        return actor.clone();
    };
    let fill = resolve_author_color(Some(color), &actor.fill, warnings);
    let rgb = if fill == actor.fill {
        None
    } else {
        parse_color(color)
    };
    let mut out = actor.clone();
    out.fill = fill;
    if let Some(rgb) = rgb {
        out.text = frame.map_or_else(
            || actor.text.clone(),
            |f| group_title_ink(rgb, f, &actor.text),
        );
    }
    out
}

fn glyph_band_height(p: &Participant, actor: &ActorPaint, m: &Metrics) -> f64 {
    p.glyph_band.unwrap_or(if actor.glyph_band > 0.0 {
        actor.glyph_band
    } else {
        m.glyph_classic_height
    })
}

fn box_attrs(actor: &ActorPaint) -> Attrs {
    Attrs::new()
        .with("class", val("zenuml-actor-box"))
        .with("fill", val(actor.fill.as_str()))
        .with("stroke", val(actor.stroke.as_str()))
        .with("stroke-width", val(actor.stroke_width.as_str()))
}

fn figure_attrs(actor: &ActorPaint) -> Attrs {
    Attrs::new()
        .with("fill", val(actor.fill.as_str()))
        .with("stroke", val(actor.stroke.as_str()))
        .with("stroke-width", val(FIGURE_STROKE))
}

fn draw_participant_box(w: &mut SvgWriter, g: Geo, y: f64, actor: &ActorPaint) {
    let r = actor.radius;
    w.leaf(
        "rect",
        &box_attrs(actor)
            .with("x", val(g.x + 0.5))
            .with("y", val(y + 0.5))
            .with("width", val(jsnum::max(0.0, g.width - 1.0)))
            .with("height", val(jsnum::max(0.0, g.height - 1.0)))
            .with("rx", val(r))
            .with("ry", val(r)),
    );
}

fn draw_collections(w: &mut SvgWriter, g: Geo, y: f64, actor: &ActorPaint) {
    let r = actor.radius;
    let h = jsnum::max(12.0, g.height - STACK_OFFSET);
    w.open("g", &[]);
    w.leaf(
        "rect",
        &box_attrs(actor)
            .with("x", val(g.x + STACK_OFFSET))
            .with("y", val(y))
            .with("width", val(g.width - STACK_OFFSET))
            .with("height", val(h))
            .with("rx", val(r))
            .with("ry", val(r)),
    );
    w.leaf(
        "rect",
        &box_attrs(actor)
            .with("x", val(g.x))
            .with("y", val(y + STACK_OFFSET))
            .with("width", val(g.width - STACK_OFFSET))
            .with("height", val(h))
            .with("rx", val(r))
            .with("ry", val(r)),
    );
    w.close();
}

fn draw_queue(w: &mut SvgWriter, g: Geo, y: f64, actor: &ActorPaint) {
    let rx = jsnum::min(10.0, g.width / 6.0);
    let (left, right, top, bottom, ry) = (
        g.x + rx,
        g.x + g.width - rx,
        y,
        y + g.height,
        g.height / 2.0,
    );
    w.open("g", &box_attrs(actor));
    let shell = PathBuilder::new()
        .move_to(left, top)
        .arc_to(rx, ry, 0.0, false, false, left, bottom)
        .line_to(right, bottom)
        .arc_to(rx, ry, 0.0, false, false, right, top)
        .close()
        .done();
    w.leaf("path", &[("d", Some(Value::Str(shell)))]);
    let cap = PathBuilder::new()
        .move_to(right, top)
        .arc_to(rx, ry, 0.0, false, false, right, bottom)
        .done();
    w.leaf("path", &[("d", Some(Value::Str(cap)))]);
    w.close();
}

/// First-party redraw of Core `database.svg`.
fn draw_core_database(w: &mut SvgWriter, actor: &ActorPaint) {
    w.open(
        "g",
        &[
            ("fill", s("none")),
            ("stroke", s(&actor.text)),
            ("stroke-width", n(1.0)),
        ],
    );
    w.leaf(
        "ellipse",
        &[
            ("cx", n(12.0)),
            ("cy", n(4.5)),
            ("rx", n(9.75)),
            ("ry", n(2.75)),
        ],
    );
    let shell = PathBuilder::new()
        .move_to(2.25, 4.5)
        .line_to(2.25, 19.5)
        .arc_to(9.75, 2.75, 0.0, false, false, 21.75, 19.5)
        .line_to(21.75, 4.5)
        .done();
    w.leaf("path", &[("d", s(&shell))]);
    for y in [9.5, 14.5] {
        let d = PathBuilder::new()
            .move_to(2.25, y)
            .arc_to(9.75, 2.75, 0.0, false, false, 21.75, y)
            .done();
        w.leaf("path", &[("d", s(&d))]);
    }
    w.close();
}

fn draw_database(w: &mut SvgWriter, g: Geo, y: f64, actor: &ActorPaint, band: f64) {
    if band == 24.0 {
        draw_core_database(w, actor);
        return;
    }
    let cyl_w = jsnum::min(44.0, g.width * 0.5);
    let rx = cyl_w / 2.0;
    let ry = jsnum::min(7.0, band / 5.0);
    let h = jsnum::max(ry * 3.0, band - 4.0);
    let x0 = g.center_x - rx;
    let x1 = g.center_x + rx;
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
    w.leaf("path", &box_attrs(actor).with("d", val(d)));
}

/// Core `actor.svg`, kept in its authored local coordinates.
const CORE_ACTOR_PATHS: [&str; 2] = [
    "M15.5489 4.19771C15.5489 5.18773 15.1485 6.13721 14.4358 6.83726C13.7231 7.53731 12.7565 7.93058 11.7486 7.93058C10.7407 7.93058 9.77403 7.53731 9.06133 6.83726C8.34863 6.13721 7.94824 5.18773 7.94824 4.19771C7.94824 3.20768 8.34863 2.25822 9.06133 1.55818C9.77403 0.858126 10.7407 0.464844 11.7486 0.464844C12.7565 0.464844 13.7231 0.858126 14.4358 1.55818C15.1485 2.25822 15.5489 3.20768 15.5489 4.19771Z",
    "M6.54883 11.2152L17.2025 11.2073M11.7471 8.06641V19.5806V8.06641ZM11.7471 19.4385L6.79789 23.5738L11.7471 19.4385ZM11.7551 19.4385L17.1864 23.3055L11.7551 19.4385Z",
];

fn draw_core_actor_path(w: &mut SvgWriter) {
    for d in CORE_ACTOR_PATHS {
        w.leaf("path", &[("d", s(&checked_path_data(d)))]);
    }
}

fn draw_actor(w: &mut SvgWriter, g: Geo, y: f64, actor: &ActorPaint, band: f64) {
    if band == 24.0 {
        w.open(
            "g",
            &[
                ("fill", s("none")),
                ("stroke", s(&actor.text)),
                ("stroke-width", n(1.0)),
            ],
        );
        draw_core_actor_path(w);
        w.close();
        return;
    }
    let cx = g.center_x;
    let head_r = jsnum::min(8.0, band * 0.2);
    let head_cy = y + head_r + 2.0;
    let neck_y = head_cy + head_r;
    let arm_y = neck_y + band * 0.16;
    let hip_y = neck_y + band * 0.4;
    let foot_y = y + band - 2.0;
    let arm_span = head_r * 1.8;
    let leg_span = head_r * 1.4;
    w.open("g", &figure_attrs(actor));
    w.leaf(
        "circle",
        &[("cx", n(cx)), ("cy", n(head_cy)), ("r", n(head_r))],
    );
    let line = |x1: f64, y1: f64, x2: f64, y2: f64| {
        [("x1", n(x1)), ("y1", n(y1)), ("x2", n(x2)), ("y2", n(y2))]
    };
    w.leaf("line", &line(cx, neck_y, cx, hip_y));
    w.leaf("line", &line(cx - arm_span, arm_y, cx + arm_span, arm_y));
    w.leaf("line", &line(cx, hip_y, cx - leg_span, foot_y));
    w.leaf("line", &line(cx, hip_y, cx + leg_span, foot_y));
    w.close();
}

fn draw_boundary(w: &mut SvgWriter, g: Geo, y: f64, actor: &ActorPaint, band: f64) {
    if band == 24.0 {
        draw_core_robustness_icon(w, "boundary", &actor.text);
        return;
    }
    let r = jsnum::min(16.0, (band - 6.0) / 2.0);
    let cx = g.center_x + r * 0.35;
    let cy = y + band / 2.0;
    let bar_x = cx - r * 2.1;
    w.open("g", &figure_attrs(actor));
    w.leaf(
        "line",
        &[
            ("x1", n(bar_x)),
            ("y1", n(cy - r * 0.75)),
            ("x2", n(bar_x)),
            ("y2", n(cy + r * 0.75)),
        ],
    );
    w.leaf(
        "line",
        &[
            ("x1", n(bar_x)),
            ("y1", n(cy)),
            ("x2", n(cx - r)),
            ("y2", n(cy)),
        ],
    );
    w.leaf("circle", &[("cx", n(cx)), ("cy", n(cy)), ("r", n(r))]);
    w.close();
}

fn draw_control(w: &mut SvgWriter, g: Geo, y: f64, actor: &ActorPaint, band: f64) {
    if band == 24.0 {
        draw_core_robustness_icon(w, "control", &actor.text);
        return;
    }
    let r = jsnum::min(16.0, (band - 8.0) / 2.0);
    let cx = g.center_x;
    let cy = y + band / 2.0 + 2.0;
    let tip_y = cy - r;
    w.open("g", &figure_attrs(actor));
    w.leaf("circle", &[("cx", n(cx)), ("cy", n(cy)), ("r", n(r))]);
    w.leaf(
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
    w.close();
}

fn draw_entity(w: &mut SvgWriter, g: Geo, y: f64, actor: &ActorPaint, band: f64) {
    if band == 24.0 {
        draw_core_robustness_icon(w, "entity", &actor.text);
        return;
    }
    let r = jsnum::min(16.0, (band - 6.0) / 2.0);
    let cy = y + band / 2.0;
    w.open("g", &figure_attrs(actor));
    w.leaf(
        "circle",
        &[("cx", n(g.center_x)), ("cy", n(cy)), ("r", n(r))],
    );
    w.leaf(
        "line",
        &[
            ("x1", n(g.center_x - r)),
            ("y1", n(cy + r)),
            ("x2", n(g.center_x + r)),
            ("y2", n(cy + r)),
        ],
    );
    w.close();
}

fn draw_starter(
    w: &mut SvgWriter,
    p: &Participant,
    g: Geo,
    y: f64,
    scene_starter: &str,
    actor: &ActorPaint,
) {
    draw_participant_box(w, g, y, actor);
    if !p.is_implicit_starter {
        return;
    }
    let x = g.center_x - 14.0;
    let top = y + (g.height - 24.0) / 2.0;
    w.open(
        "g",
        &[
            ("class", s("zenuml-starter")),
            ("transform", s(&translate(x, top))),
            ("fill", s("none")),
            ("stroke", s(scene_starter)),
        ],
    );
    draw_core_actor_path(w);
    w.close();
}

fn draw_shape(
    w: &mut SvgWriter,
    p: &Participant,
    g: Geo,
    y: f64,
    actor: &ActorPaint,
    starter: &str,
    band: f64,
) {
    match p.kind {
        "collections" => draw_collections(w, g, y, actor),
        "queue" => draw_queue(w, g, y, actor),
        "database" => draw_database(w, g, y, actor, band),
        "actor" => draw_actor(w, g, y, actor, band),
        "boundary" => draw_boundary(w, g, y, actor, band),
        "control" => draw_control(w, g, y, actor, band),
        "entity" => draw_entity(w, g, y, actor, band),
        "starter" => draw_starter(w, p, g, y, starter, actor),
        _ => draw_participant_box(w, g, y, actor),
    }
}

/// A label that is one run in the base style.
fn plain_label(b: Option<&LabelBox>) -> Option<String> {
    let b = b?;
    if b.lines.len() != 1 || b.lines[0].len() != 1 || b.lines[0][0].style != Style::NONE {
        return None;
    }
    Some(b.lines[0][0].text.clone())
}

fn draw_participant_emoji(w: &mut SvgWriter, emoji: Option<&str>, x: Option<f64>, baseline: f64) {
    if let (Some(emoji), Some(x)) = (emoji, x) {
        w.open(
            "text",
            &[
                ("class", s("zenuml-participant-emoji")),
                ("x", n(x)),
                ("y", n(baseline)),
                ("dominant-baseline", s("central")),
                ("font-size", n(14.0)),
            ],
        );
        w.text(emoji);
        w.close();
    }
}

/// The label and emoji have separate font baselines in Core's participant row.
fn draw_plain_participant_label(
    w: &mut SvgWriter,
    p: &Participant,
    y: f64,
    actor: &ActorPaint,
    text: &str,
    stereotype: Option<&str>,
) {
    let baseline = y + p.height / 2.0 - 0.25;
    let width = p.label_width;
    let has_icon = is_glyph_kind(p.kind) || p.reserved_icon;
    let emoji_width = if p.emoji.is_some() {
        PARTICIPANT_EMOJI_WIDTH
    } else {
        0.0
    };
    let icon_width = if has_icon { 28.0 } else { 0.0 };
    let row_width = emoji_width + width + 8.0;
    let row_x = p.center_x + (icon_width - row_width) / 2.0;
    let emoji_x = (emoji_width != 0.0).then_some(row_x);
    let label_x = if has_icon || emoji_width != 0.0 {
        row_x + emoji_width + 4.0
    } else {
        p.center_x
    };
    draw_participant_emoji(w, p.emoji.as_deref(), emoji_x, baseline);
    if let Some(stereotype) = stereotype.filter(|t| !t.is_empty()) {
        let x = if has_icon {
            label_x + width / 2.0
        } else {
            p.center_x
        };
        w.open(
            "text",
            &[
                ("class", s("zenuml-actor-meta")),
                ("data-id", s(&p.id)),
                ("x", n(x)),
                ("y", n(baseline - 8.0)),
                ("text-anchor", s("middle")),
                ("dominant-baseline", s("central")),
                ("fill", s(&actor.text)),
            ],
        );
        w.text(stereotype);
        w.close();
    }
    w.open(
        "text",
        &[
            ("class", s("zenuml-actor-label")),
            ("data-id", s(&p.id)),
            ("fill", s(&actor.text)),
            ("x", n(label_x)),
            (
                "y",
                n(baseline
                    + if stereotype.is_some_and(|t| !t.is_empty()) {
                        8.0
                    } else {
                        0.0
                    }),
            ),
            (
                "text-anchor",
                s(if emoji_x.is_none() && !has_icon {
                    "middle"
                } else {
                    "start"
                }),
            ),
            ("dominant-baseline", s("central")),
        ],
    );
    w.text(text);
    w.close();
}

fn draw_participant_labels(
    w: &mut SvgWriter,
    p: &Participant,
    y: f64,
    actor: &ActorPaint,
    m: &Metrics,
) {
    if p.is_implicit_starter {
        return;
    }
    let band = glyph_band_height(p, actor, m);
    let cx = if p.kind == "collections" {
        p.x + (p.width - STACK_OFFSET) / 2.0
    } else {
        p.center_x
            + if is_glyph_kind(p.kind) {
                (band + 4.0) / 2.0
            } else {
                0.0
            }
    };
    let mut items: Vec<(&LabelBox, bool)> = Vec::new();
    if let Some(b) = &p.badge_box {
        items.push((b, true));
    }
    if let Some(b) = &p.stereotype_box {
        items.push((b, true));
    }
    items.push((&p.label_box, false));
    let total_h = items.iter().map(|(b, _)| b.height).sum::<f64>()
        + (items.len() as f64 - 1.0) * m.participant_line_gap;
    let stereotype = plain_label(p.stereotype_box.as_ref());
    let has_emoji = p.emoji.as_deref().is_some_and(|e| !e.is_empty());
    let plain = p.badge_box.is_none()
        && (p.stereotype_box.is_none() || (stereotype.is_some() && !has_emoji));
    let label = if plain {
        plain_label(Some(&p.label_box))
    } else {
        None
    };
    if (p.kind == "starter" || p.kind == "participant" || (is_glyph_kind(p.kind) && band == 24.0))
        && let Some(label) = label
    {
        draw_plain_participant_label(w, p, y, actor, &label, stereotype.as_deref());
        return;
    }
    let mut cursor_y = if p.kind == "collections" {
        let box_h = jsnum::max(12.0, p.height - STACK_OFFSET);
        y + STACK_OFFSET + (box_h - total_h) / 2.0
    } else {
        y + (p.height - total_h) / 2.0
    };
    for (b, small) in items {
        w.label(
            b,
            cx,
            cursor_y + b.height / 2.0,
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
                ("fill", s(&actor.text)),
                ("font-weight", s("normal")),
            ],
        );
        cursor_y += b.height + m.participant_line_gap;
    }
}

/// Draws a participant shape and its stacked labels.
fn draw_participant_symbol(
    scene: &mut Scene<'_>,
    p: &Participant,
    y: f64,
    position: &str,
    actor: &ActorPaint,
    m: &Metrics,
) {
    let starter = scene.paint.starter.clone();
    let w = &mut *scene.w;
    let class = format!(
        "zenuml-participant-box zenuml-participant-{position} zenuml-kind-{}",
        p.kind
    );
    w.open("g", &[("class", s(&class)), ("data-id", s(&p.id))]);
    let geo = Geo {
        x: p.x,
        center_x: p.center_x,
        width: p.width,
        height: p.height,
    };
    let band = glyph_band_height(p, actor, m);
    if is_glyph_kind(p.kind) {
        draw_participant_box(w, geo, y, actor);
        // The icon origin.
        let origin_x = if band == 24.0 {
            p.center_x
                - (44.0
                    + if p.emoji.is_none() {
                        0.0
                    } else {
                        PARTICIPANT_EMOJI_WIDTH
                    }
                    + p.label_width)
                    / 2.0
                + 4.0
        } else {
            p.x + 4.0
        };
        let origin_y = y
            + (p.height - band) / 2.0
            + if p.kind == "boundary" && band == 24.0 {
                2.75
            } else {
                0.0
            };
        w.open(
            "g",
            &[
                ("class", s("zenuml-participant-icon")),
                ("transform", s(&translate(origin_x, origin_y))),
            ],
        );
        let local = Geo {
            x: 0.0,
            center_x: band / 2.0,
            width: band,
            height: band,
        };
        draw_shape(w, p, local, 0.0, actor, &starter, band);
        w.close();
    } else {
        draw_shape(w, p, geo, y, actor, &starter, band);
    }
    draw_participant_labels(w, p, y, actor, m);
    w.close();
}

/// Draws the participants whose boxes are at the top (`created` false) or created by a message.
pub(crate) fn draw_participants(scene: &mut Scene<'_>, created: bool) {
    let layout = scene.layout;
    let participants: Vec<&Participant> = layout
        .participants
        .iter()
        .filter(|p| p.created_y.is_some() == created)
        .collect();
    if participants.is_empty() {
        return;
    }
    let m: &Metrics = scene.metrics;
    let frame = scene.theme.rgba("zenumlFrameBkg");
    scene.w.open("g", &[("class", s("zenuml-participants"))]);
    for p in participants {
        let class = format!("zenuml-participant zenuml-participant-{}", p.kind);
        scene.w.open(
            "g",
            &[
                ("class", s(&class)),
                ("data-id", s(&p.id)),
                (
                    "data-ast",
                    if p.is_implicit_starter {
                        None
                    } else {
                        s(&p.ast)
                    },
                ),
            ],
        );
        let actor = participant_paint(p, &scene.paint.actor, frame, scene.warnings);
        draw_participant_symbol(scene, p, p.top_y, "top", &actor, m);
        if layout.mirror_actors && !p.is_implicit_starter {
            draw_participant_symbol(scene, p, p.bottom_y, "bottom", &actor, m);
        }
        scene.w.close();
    }
    scene.w.close();
}
