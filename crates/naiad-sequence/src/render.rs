// Ported from @mermaid-js/diagram-sequence 13.0.0, `src/render/render.ts`,
// `src/render/paint.ts`, `src/render/arrows.ts` and `src/render/symbols.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document of a laid-out sequence diagram.

use std::collections::HashMap;
use std::f64::consts::PI;

use naiad_core::svg::{Attr, PathBuilder, SvgWriter, Value, check_css_color, check_style};
use naiad_core::text::{Font, LabelBox};
use naiad_core::theme::Theme;
use naiad_core::{Diagnostic, Range, jsnum};

use crate::config::SequenceConfig;
use crate::layout::{
    MessageLayout, Metrics, ParticipantLayout, Rect, SequenceLayout, arrow_heads, fonts_of,
    reverse_arrow, sequence_metrics, weight_of,
};
use crate::model::SequenceModel;

/// What a render needs besides the model and layout.
pub struct RenderContext<'a> {
    /// The theme the styles come from.
    pub theme: &'a Theme,
    /// The `sequence` config section.
    pub config: &'a SequenceConfig,
    /// The SVG element's id, which prefixes the ids inside it.
    pub id: &'a str,
}

const FRAME_STROKE: f64 = 2.0;
const FRAME_DASH: &str = "2, 2";
const SECTION_DASH: &str = "3, 3";
const TAB_CUT: f64 = 7.0;
const TAB_SLANT: f64 = 1.2;
const LIFELINE_STROKE: f64 = 2.0;
const MESSAGE_STROKE: f64 = 1.5;
const DOTTED: &str = "3, 3";
const SELF_CURVE_C2_DROP: f64 = 1.5;
const FIGURE_STROKE: f64 = 2.0;

fn s(v: impl Into<String>) -> Option<Value> {
    Some(Value::Str(v.into()))
}

fn n(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

fn opt_s(v: &Option<String>) -> Option<Value> {
    v.clone().map(Value::Str)
}

// ---- paint -------------------------------------------------------------------------------

struct ActorPaint {
    fill: String,
    stroke: String,
    stroke_width: String,
    text: String,
    line: String,
    radius: f64,
}

struct Tint {
    id: String,
    stroke: String,
    fill: Option<String>,
}

#[derive(Clone, Default)]
struct FontAttrs {
    family: Option<String>,
    size: Option<f64>,
    weight: Option<String>,
}

impl FontAttrs {
    fn attrs(&self) -> [Attr; 3] {
        [
            ("font-family", opt_s(&self.family)),
            ("font-size", self.size.map(Value::Num)),
            ("font-weight", opt_s(&self.weight)),
        ]
    }
}

struct Paint {
    actor: ActorPaint,
    signal_line: String,
    signal_text: String,
    number: Option<(String, String)>,
    note: Option<(String, String, String)>,
    frame: Option<[String; 4]>,
    activation: Option<[String; 3]>,
    boxes: Option<[String; 2]>,
    rect: Option<String>,
    title: Option<String>,
    shadow: Option<String>,
    border: Vec<String>,
    bkg: Vec<String>,
    fonts: [FontAttrs; 3],
}

impl Paint {
    fn slot_of(&self, index: usize) -> Option<Tint> {
        if self.border.is_empty() {
            return None;
        }
        let slot = index % self.border.len();
        Some(Tint {
            id: format!("color-{slot}"),
            stroke: self.border[slot].clone(),
            fill: (!self.bkg.is_empty()).then(|| self.bkg[index % self.bkg.len()].to_owned()),
        })
    }
}

fn font_attrs(f: &Font, weight: Option<&str>, family: &str, size: f64) -> FontAttrs {
    let weight = weight_of(weight);
    FontAttrs {
        family: (f.family != family)
            .then(|| {
                check_style(&[format!("font-family:{}", f.family)], &mut Vec::new())
                    .text
                    .str("font-family")
                    .map(str::to_owned)
            })
            .flatten(),
        size: (f.size != size).then_some(f.size),
        weight: (weight != 400.0).then(|| jsnum::to_string(weight)),
    }
}

fn paints(ctx: &RenderContext<'_>, l: &SequenceLayout) -> Paint {
    let t = ctx.theme;
    let family = t.value("fontFamily");
    let size = t.number("fontSize");
    let f = fonts_of(ctx.config, t, None);
    let actor = ActorPaint {
        fill: t.color("actorBkg"),
        stroke: t.color("actorBorder"),
        stroke_width: t.length("strokeWidth"),
        text: t.color("actorTextColor"),
        line: t.color("actorLineColor"),
        radius: t.number("actorRadius"),
    };
    let signal_line = t.color("signalColor");
    let signal_text = t.color("signalTextColor");
    let number = l
        .messages
        .iter()
        .any(|m| m.number.is_some())
        .then(|| (t.color("signalColor"), t.color("sequenceNumberColor")));
    let note = (!l.notes.is_empty()).then(|| {
        (
            t.color("noteBkgColor"),
            t.color("noteBorderColor"),
            t.color("noteTextColor"),
        )
    });
    let frame = (!l.fragments.is_empty()).then(|| {
        [
            t.color("labelBoxBorderColor"),
            t.color("labelBoxBkgColor"),
            t.color("labelTextColor"),
            t.color("loopTextColor"),
        ]
    });
    let activation = (!l.activations.is_empty()).then(|| {
        [
            t.color("activationBkgColor"),
            t.color("activationBorderColor"),
            t.color("mainBkg"),
        ]
    });
    let boxes = (!l.boxes.is_empty()).then(|| [t.color("nodeBorder"), t.color("textColor")]);
    // Looked up only when a `rect` takes it: one with no colour, or a refused one.
    let rect = l
        .rects
        .iter()
        .any(|r| {
            naiad_core::preprocess::js_trim(&r.color).is_empty()
                || check_css_color(&r.color).is_none()
        })
        .then(|| t.color("rectBkgColor"));
    let title = l.title.as_ref().map(|_| t.color("textColor"));
    let shadow = (t.value("dropShadow") != "none").then(|| t.filter("dropShadow"));
    Paint {
        actor,
        signal_line,
        signal_text,
        number,
        note,
        frame,
        activation,
        boxes,
        rect,
        title,
        shadow,
        border: t.palette("borderColorArray"),
        bkg: t.palette("bkgColorArray"),
        fonts: [
            font_attrs(
                &f.actor,
                ctx.config.actor_font_weight.as_deref(),
                &family,
                size,
            ),
            font_attrs(
                &f.message,
                ctx.config.message_font_weight.as_deref(),
                &family,
                size,
            ),
            font_attrs(
                &f.note,
                ctx.config.note_font_weight.as_deref(),
                &family,
                size,
            ),
        ],
    }
}

// ---- the scene ---------------------------------------------------------------------------

struct Scene<'a> {
    w: SvgWriter,
    model: &'a SequenceModel,
    layout: &'a SequenceLayout,
    ctx: &'a RenderContext<'a>,
    paint: Paint,
    order: HashMap<&'a str, usize>,
    m: Metrics,
    warnings: &'a mut Vec<Diagnostic>,
}

fn centre_x(x: f64, w: f64) -> f64 {
    x + w / 2.0
}

/// Writes the whole `<svg>` document for a laid-out sequence diagram.
pub fn render_sequence(
    model: &SequenceModel,
    layout: &SequenceLayout,
    ctx: &RenderContext<'_>,
    warnings: &mut Vec<Diagnostic>,
) -> String {
    let paint = paints(ctx, layout);
    let mut sc = Scene {
        w: SvgWriter::new(),
        model,
        layout,
        ctx,
        paint,
        order: model
            .participants
            .iter()
            .enumerate()
            .map(|(i, p)| (p.id.as_str(), i))
            .collect(),
        m: sequence_metrics(
            &naiad_core::layout::units::PX_PROFILE,
            ctx.config,
            ctx.theme,
        ),
        warnings,
    };
    open_root(&mut sc);
    if !layout.boxes.is_empty() {
        draw_boxes(&mut sc);
    }
    if !layout.rects.is_empty() {
        draw_rects(&mut sc);
    }
    draw_participants(&mut sc);
    if !layout.activations.is_empty() {
        draw_activations(&mut sc);
    }
    if !layout.fragments.is_empty() {
        draw_fragments(&mut sc);
    }
    if !layout.notes.is_empty() {
        draw_notes(&mut sc);
    }
    draw_messages(&mut sc);
    if let (Some(t), Some(fill)) = (&layout.title, &sc.paint.title) {
        sc.w.label(
            &t.text,
            centre_x(t.x, t.width),
            centre_x(t.y, t.height),
            &[("class", s("sequenceTitle")), ("fill", s(fill))],
        );
    }
    sc.w.close();
    sc.w.finish()
}

fn open_root(sc: &mut Scene<'_>) {
    let theme = sc.ctx.theme;
    let b = sc.layout.bounds;
    let font = theme.font();
    let font_size = theme.length("fontSize");
    naiad_core::svg::open_root(
        &mut sc.w,
        &naiad_core::svg::Root {
            class: "mermaid-sequence",
            roledescription: "sequence",
            view_box: [b.x, b.y, b.width.ceil().max(1.0), b.height.ceil().max(1.0)],
            use_max_width: sc.ctx.config.use_max_width,
            id: sc.ctx.id,
            title: naiad_core::preprocess::js_trim(&sc.model.acc_title),
            desc: naiad_core::preprocess::js_trim(&sc.model.acc_descr),
            theme,
            font_family: &font,
            font_size: Some(&font_size),
        },
    );
}

/// An author colour (`rect`, `box`), checked; a refused one warns and takes `fallback`.
fn author_color(sc: &mut Scene<'_>, color: &str, fallback: &str) -> String {
    if naiad_core::preprocess::js_trim(color).is_empty() {
        return fallback.into();
    }
    if let Some(safe) = check_css_color(color) {
        return safe;
    }
    sc.warnings.push(Diagnostic::warning(
        "STYLE_VALUE_DROPPED",
        format!(
            "Dropped the colour {}: it is not a CSS colour Mermaid allows",
            jsnum::json_string(color)
        ),
        Range::default(),
    ));
    fallback.into()
}

fn draw_boxes(sc: &mut Scene<'_>) {
    let [stroke, text] = sc.paint.boxes.clone().expect("boxes are painted");
    sc.w.open("g", &[("class", s("boxes"))]);
    for b in &sc.layout.boxes {
        sc.w.open(
            "g",
            &[
                ("class", s("box")),
                ("data-id", s(&b.ast)),
                ("data-ast", s(&b.ast)),
            ],
        );
        let fill = match &b.color {
            None => "none".to_owned(),
            Some(c) => author_color(sc, c, "none"),
        };
        sc.w.leaf(
            "rect",
            &[
                ("class", s("rect")),
                ("x", n(b.rect.x)),
                ("y", n(b.rect.y)),
                ("width", n(b.rect.width)),
                ("height", n(b.rect.height)),
                ("fill", s(fill)),
                ("stroke", s(&stroke)),
                ("filter", opt_s(&sc.paint.shadow)),
            ],
        );
        if let Some(l) = &b.label {
            let mut a: Vec<Attr> = vec![
                ("class", s("text")),
                ("data-id", s(&b.ast)),
                ("fill", s(&text)),
            ];
            a.extend(sc.paint.fonts[1].attrs());
            sc.w.label(&l.text, centre_x(l.x, l.width), centre_x(l.y, l.height), &a);
        }
        sc.w.close();
    }
    sc.w.close();
}

/// `rect` background blocks (v12 `drawBackgroundRect`): filled, with no stroke and no shadow.
fn draw_rects(sc: &mut Scene<'_>) {
    let fill = sc.paint.rect.clone().unwrap_or_else(|| "none".to_owned());
    sc.w.open("g", &[("class", s("rects"))]);
    for r in &sc.layout.rects {
        let f = author_color(sc, &r.color, &fill);
        sc.w.leaf(
            "rect",
            &[
                ("class", s("rect")),
                ("data-id", s(&r.ast)),
                ("data-ast", s(&r.ast)),
                ("x", n(r.rect.x)),
                ("y", n(r.rect.y)),
                ("width", n(r.rect.width)),
                ("height", n(r.rect.height)),
                ("fill", s(f)),
            ],
        );
    }
    sc.w.close();
}

fn draw_participants(sc: &mut Scene<'_>) {
    let mut a: Vec<Attr> = vec![("class", s("participants"))];
    a.extend(sc.paint.fonts[0].attrs());
    sc.w.open("g", &a);
    for p in &sc.layout.participants {
        let tint = sc
            .paint
            .slot_of(sc.order.get(p.id.as_str()).copied().unwrap_or(0));
        sc.w.open(
            "g",
            &[
                ("class", s(format!("participant participant-{}", p.kind))),
                ("data-id", s(&p.id)),
                ("data-ast", s(&p.ast)),
                (
                    "data-color-id",
                    tint.as_ref().map(|t| Value::Str(t.id.clone())),
                ),
            ],
        );
        let l = p.lifeline;
        if l.y2 > l.y1 {
            sc.w.leaf(
                "line",
                &[
                    ("class", s("actor-line")),
                    ("data-id", s(&p.id)),
                    ("x1", n(l.x)),
                    ("y1", n(l.y1)),
                    ("x2", n(l.x)),
                    ("y2", n(l.y2)),
                    ("stroke", s(&sc.paint.actor.line)),
                    ("stroke-width", n(LIFELINE_STROKE)),
                ],
            );
        }
        let sym = Symbol {
            p,
            paint: &sc.paint.actor,
            tint: tint.as_ref(),
            shadow: sc.paint.shadow.as_deref(),
            m: &sc.m,
        };
        draw_symbol(&mut sc.w, &sym, p.top, false);
        if let Some(bottom) = p.bottom {
            draw_symbol(&mut sc.w, &sym, bottom, true);
        }
        sc.w.close();
    }
    sc.w.close();
}

fn draw_activations(sc: &mut Scene<'_>) {
    let [fill, stroke, opaque] = sc.paint.activation.clone().expect("bars are painted");
    sc.w.open("g", &[("class", s("activations"))]);
    for bar in &sc.layout.activations {
        let tint = sc
            .paint
            .slot_of(sc.order.get(bar.participant.as_str()).copied().unwrap_or(0));
        let id = bar
            .ast
            .clone()
            .or_else(|| bar.message.clone())
            .unwrap_or_else(|| bar.participant.clone());
        sc.w.leaf(
            "rect",
            &[
                ("class", s(format!("activation{}", bar.depth % 3))),
                ("data-id", s(id)),
                ("data-ast", opt_s(&bar.ast)),
                (
                    "data-color-id",
                    tint.as_ref().map(|t| Value::Str(t.id.clone())),
                ),
                ("x", n(bar.rect.x)),
                ("y", n(bar.rect.y)),
                ("width", n(bar.rect.width)),
                ("height", n(bar.rect.height)),
                (
                    "fill",
                    s(match &tint {
                        Some(t) => t.fill.clone().unwrap_or_else(|| opaque.clone()),
                        None => fill.clone(),
                    }),
                ),
                (
                    "stroke",
                    s(tint
                        .as_ref()
                        .map_or_else(|| stroke.clone(), |t| t.stroke.clone())),
                ),
            ],
        );
    }
    sc.w.close();
}

fn draw_fragments(sc: &mut Scene<'_>) {
    let [line, tab_fill, tab_text, title] = sc.paint.frame.clone().expect("frames are painted");
    let mut a: Vec<Attr> = vec![("class", s("fragments"))];
    a.extend(sc.paint.fonts[1].attrs());
    sc.w.open("g", &a);
    for f in &sc.layout.fragments {
        let r = f.rect;
        let x2 = r.x + r.width;
        let y2 = r.y + r.height;
        let stroke = |x1: f64, y1: f64, xx: f64, yy: f64, dash: &str| -> Vec<Attr> {
            vec![
                ("class", s("loopLine")),
                ("stroke", s(&line)),
                ("stroke-width", n(FRAME_STROKE)),
                ("stroke-dasharray", s(dash)),
                ("x1", n(x1)),
                ("y1", n(y1)),
                ("x2", n(xx)),
                ("y2", n(yy)),
            ]
        };
        sc.w.open(
            "g",
            &[
                ("class", s(format!("fragment fragment-{}", f.kind))),
                ("data-id", s(&f.ast)),
                ("data-ast", s(&f.ast)),
            ],
        );
        sc.w.leaf("line", &stroke(r.x, r.y, x2, r.y, FRAME_DASH));
        sc.w.leaf("line", &stroke(x2, r.y, x2, y2, FRAME_DASH));
        sc.w.leaf("line", &stroke(r.x, y2, x2, y2, FRAME_DASH));
        sc.w.leaf("line", &stroke(r.x, r.y, r.x, y2, FRAME_DASH));
        let t = f.tab.rect;
        let cut = TAB_CUT.min(t.height).min(t.width / TAB_SLANT);
        sc.w.leaf(
            "polygon",
            &[
                ("class", s("labelBox")),
                (
                    "points",
                    Some(Value::Points(vec![
                        t.x,
                        t.y,
                        t.x + t.width,
                        t.y,
                        t.x + t.width,
                        t.y + t.height - cut,
                        t.x + t.width - cut * TAB_SLANT,
                        t.y + t.height,
                        t.x,
                        t.y + t.height,
                    ])),
                ),
                ("fill", s(&tab_fill)),
                ("stroke", s(&line)),
                ("filter", opt_s(&sc.paint.shadow)),
            ],
        );
        sc.w.label(
            &f.tab.text,
            centre_x(t.x, t.width),
            centre_x(t.y, t.height),
            &[
                ("class", s("labelText")),
                ("data-id", s(&f.ast)),
                ("fill", s(&tab_text)),
            ],
        );
        if let Some(tl) = &f.title {
            sc.w.label(
                &tl.text,
                centre_x(tl.x, tl.width),
                centre_x(tl.y, tl.height),
                &[
                    ("class", s("loopText")),
                    ("data-id", s(&f.ast)),
                    ("fill", s(&title)),
                ],
            );
        }
        for section in &f.sections {
            let id = section.ast.clone().unwrap_or_else(|| f.ast.clone());
            sc.w.open(
                "g",
                &[
                    ("class", s("loopSection")),
                    ("data-id", s(&id)),
                    ("data-ast", opt_s(&section.ast)),
                ],
            );
            sc.w.leaf("line", &stroke(r.x, section.y, x2, section.y, SECTION_DASH));
            if let Some(l) = &section.label {
                sc.w.label(
                    &l.text,
                    centre_x(l.x, l.width),
                    centre_x(l.y, l.height),
                    &[
                        ("class", s("sectionTitle")),
                        ("data-id", s(&id)),
                        ("fill", s(&title)),
                    ],
                );
            }
            sc.w.close();
        }
        sc.w.close();
    }
    sc.w.close();
}

/// A multi-line label's lines at the edge `messageAlign` or `noteAlign` names, as v12 anchors
/// each line (`text-anchor` start or end, #1241): `left` starts every line at the box's left
/// edge, `right` ends every line at its right edge. Each line keeps its own indent (a bullet's
/// hang). `center`, and a one-line label, draw as measured.
fn aligned<'l>(text: &'l LabelBox, align: Option<&str>) -> std::borrow::Cow<'l, LabelBox> {
    use std::borrow::Cow;
    if text.lines.len() < 2 {
        return Cow::Borrowed(text);
    }
    match align {
        Some("left") => Cow::Owned(LabelBox {
            left: true,
            ..text.clone()
        }),
        Some("right") => Cow::Owned(LabelBox {
            left: true,
            // `widths` include each line's own indent: the text after it ends flush.
            indents: text
                .widths
                .iter()
                .enumerate()
                .map(|(i, w)| text.width - w + text.indents.get(i).copied().unwrap_or(0.0))
                .collect(),
            ..text.clone()
        }),
        _ => Cow::Borrowed(text),
    }
}

fn draw_notes(sc: &mut Scene<'_>) {
    let (fill, stroke, text) = sc.paint.note.clone().expect("notes are painted");
    let mut a: Vec<Attr> = vec![("class", s("notes"))];
    a.extend(sc.paint.fonts[2].attrs());
    sc.w.open("g", &a);
    for nt in &sc.layout.notes {
        sc.w.open(
            "g",
            &[
                ("class", s(format!("note-{}", nt.placement))),
                ("data-id", s(&nt.ast)),
                ("data-ast", s(&nt.ast)),
            ],
        );
        let r = nt.rect;
        sc.w.leaf(
            "rect",
            &[
                ("class", s("note")),
                ("x", n(r.x)),
                ("y", n(r.y)),
                ("width", n(r.width)),
                ("height", n(r.height)),
                ("fill", s(&fill)),
                ("stroke", s(&stroke)),
                ("filter", opt_s(&sc.paint.shadow)),
            ],
        );
        let l = &nt.label;
        sc.w.label(
            &aligned(&l.text, sc.ctx.config.note_align.as_deref()),
            centre_x(l.x, l.width),
            centre_x(l.y, l.height),
            &[
                ("class", s("noteText")),
                ("data-id", s(&nt.ast)),
                ("fill", s(&text)),
            ],
        );
        sc.w.close();
    }
    sc.w.close();
}

fn draw_messages(sc: &mut Scene<'_>) {
    let right_angles = sc.ctx.config.right_angles;
    let mut a: Vec<Attr> = vec![("class", s("messages"))];
    a.extend(sc.paint.fonts[1].attrs());
    sc.w.open("g", &a);
    let columns: HashMap<&str, &ParticipantLayout> = sc
        .layout
        .participants
        .iter()
        .map(|p| (p.id.as_str(), p))
        .collect();
    for msg in &sc.layout.messages {
        sc.w.open(
            "g",
            &[
                ("class", s("message")),
                ("data-id", s(&msg.ast)),
                ("data-ast", s(&msg.ast)),
            ],
        );
        if let Some(l) = &msg.label {
            sc.w.label(
                &aligned(&l.text, sc.ctx.config.message_align.as_deref()),
                centre_x(l.x, l.width),
                centre_x(l.y, l.height),
                &[
                    ("class", s("messageText")),
                    ("data-id", s(&msg.ast)),
                    ("fill", s(&sc.paint.signal_text)),
                ],
            );
        }
        draw_message_line(&mut sc.w, msg, right_angles, &sc.paint.signal_line, &sc.m);
        draw_central(&mut sc.w, msg, &columns, &sc.paint.signal_line, &sc.m);
        draw_number(&mut sc.w, msg, sc.paint.number.as_ref(), &sc.m);
        sc.w.close();
    }
    sc.w.close();
}

// ---- arrows ------------------------------------------------------------------------------

struct Head {
    paths: &'static [&'static [(f64, f64)]],
    reference: (f64, f64),
    scale: f64,
    stroked: bool,
    stroke_width: Option<f64>,
}

fn head(name: &str) -> Head {
    match name {
        "arrow" => Head {
            paths: &[&[(0.0, 0.0), (10.0, 5.0), (0.0, 10.0)]],
            reference: (7.9, 5.0),
            scale: 1.0,
            stroked: false,
            stroke_width: Some(1.0),
        },
        "open" => Head {
            paths: &[&[(18.0, 7.0), (9.0, 13.0), (14.0, 7.0), (9.0, 1.0)]],
            reference: (15.5, 7.0),
            scale: MESSAGE_STROKE,
            stroked: false,
            stroke_width: None,
        },
        "cross" => Head {
            paths: &[&[(1.0, 2.0), (6.0, 7.0)], &[(6.0, 2.0), (1.0, 7.0)]],
            reference: (4.0, 4.5),
            scale: MESSAGE_STROKE,
            stroked: true,
            stroke_width: Some((4.0 / 3.0) * MESSAGE_STROKE),
        },
        "solidTop" => Head {
            paths: &[&[(0.0, 0.0), (10.0, 8.0), (0.0, 8.0)]],
            reference: (7.9, 7.25),
            scale: 1.0,
            stroked: false,
            stroke_width: None,
        },
        "solidBottom" => Head {
            paths: &[&[(0.0, 0.0), (10.0, 0.0), (0.0, 8.0)]],
            reference: (7.9, 0.75),
            scale: 1.0,
            stroked: false,
            stroke_width: None,
        },
        "stickTop" => Head {
            paths: &[&[(0.0, 0.0), (7.0, 7.0)]],
            reference: (7.5, 7.0),
            scale: 1.0,
            stroked: true,
            stroke_width: Some(1.5),
        },
        _ => Head {
            paths: &[&[(0.0, 7.0), (7.0, 0.0)]],
            reference: (7.5, 0.0),
            scale: 1.0,
            stroked: true,
            stroke_width: Some(1.5),
        },
    }
}

/// `points` in a marker's units, placed with `reference` on `at` and turned by `angle`.
fn place_points(
    points: &[(f64, f64)],
    reference: (f64, f64),
    scale: f64,
    at: (f64, f64),
    angle: f64,
) -> Vec<f64> {
    let (cos, sin) = (angle.cos(), angle.sin());
    let mut out = Vec::with_capacity(points.len() * 2);
    for &(px, py) in points {
        let dx = (px - reference.0) * scale;
        let dy = (py - reference.1) * scale;
        out.push(at.0 + dx * cos - dy * sin);
        out.push(at.1 + dx * sin + dy * cos);
    }
    out
}

fn draw_head(w: &mut SvgWriter, name: &str, at: (f64, f64), angle: f64, paint: &str) {
    let h = head(name);
    for path in h.paths {
        let points = place_points(path, h.reference, h.scale, at, angle);
        if h.stroked {
            w.leaf(
                "polyline",
                &[
                    ("class", s("arrowhead")),
                    ("points", Some(Value::Points(points))),
                    ("fill", s("none")),
                    ("stroke", s(paint)),
                    ("stroke-width", h.stroke_width.map(Value::Num)),
                ],
            );
        } else {
            w.leaf(
                "polygon",
                &[
                    ("class", s("arrowhead")),
                    ("points", Some(Value::Points(points))),
                    ("fill", s(paint)),
                    ("stroke", h.stroke_width.map(|_| Value::Str(paint.into()))),
                    ("stroke-width", h.stroke_width.map(Value::Num)),
                ],
            );
        }
    }
}

fn is_dotted(arrow: &str) -> bool {
    arrow.contains("dotted")
}

fn is_bidirectional(arrow: &str) -> bool {
    arrow.starts_with("bidirectional")
}

/// The x a line starts and ends at, moved clear of a sequence number.
fn line_ends(m: &MessageLayout, d: &Metrics) -> (f64, f64) {
    let mut x1 = m.start_x;
    let mut x2 = m.stop_x;
    if m.number.is_none() || m.self_loop.is_some() {
        return (x1, x2);
    }
    let from_circle = matches!(m.central, Some("from" | "both"));
    if is_bidirectional(m.arrow) {
        if x1 < x2 {
            x1 += 2.0 * d.number_shift;
        } else {
            x1 -= d.number_shift
                + if m.central.is_some() {
                    d.number_central_shift
                } else {
                    0.0
                };
            if from_circle {
                x1 -= d.number_central_from_shift;
            }
        }
    } else if reverse_arrow(m.arrow) {
        if x2 > x1 {
            x2 -= 2.0 * d.number_shift;
        } else {
            x2 -= d.number_shift;
            if from_circle {
                x1 -= d.number_central_from_shift;
            }
        }
        if m.central.is_some() {
            x2 += d.number_central_reverse_shift;
        }
    } else if let Some((_, x)) = m.number {
        x1 = x;
    }
    (x1, x2)
}

fn draw_message_line(
    w: &mut SvgWriter,
    m: &MessageLayout,
    right_angles: bool,
    paint: &str,
    d: &Metrics,
) {
    let dotted = is_dotted(m.arrow);
    let line_attrs: Vec<Attr> = vec![
        (
            "class",
            s(if dotted {
                "messageLine1"
            } else {
                "messageLine0"
            }),
        ),
        ("fill", s("none")),
        ("stroke", s(paint)),
        ("stroke-width", n(MESSAGE_STROKE)),
        (
            "stroke-dasharray",
            dotted.then(|| Value::Str(DOTTED.into())),
        ),
    ];
    let (start, end) = arrow_heads(m.arrow);
    if let Some(sl) = m.self_loop {
        let y = m.y;
        let x = m.start_x;
        let x0 = x + if m.number.is_some() && (start.is_some() || is_bidirectional(m.arrow)) {
            d.number_self_shift
        } else {
            0.0
        };
        let (right, bottom) = (sl.right, sl.bottom);
        let mut p = PathBuilder::new().move_to(x0, y);
        let (end_angle, start_angle);
        if right_angles {
            p = p
                .line_to(right, y)
                .line_to(right, bottom)
                .line_to(x, bottom);
            end_angle = PI;
            start_angle = PI;
        } else {
            let drop = bottom - y;
            let c1 = (x0 + (right - x), y - drop / 2.0);
            let c2 = (right, y + drop * SELF_CURVE_C2_DROP);
            p = p.curve_to(c1.0, c1.1, c2.0, c2.1, x, bottom);
            end_angle = (bottom - c2.1).atan2(x - c2.0);
            start_angle = (c1.1 - y).atan2(c1.0 - x0) + PI;
        }
        let mut a = line_attrs;
        a.push(("d", s(p.done())));
        w.leaf("path", &a);
        if let Some(e) = end {
            draw_head(w, e, (x, bottom), end_angle, paint);
        }
        if let Some(st) = start {
            draw_head(w, st, (x0, y), start_angle, paint);
        }
        return;
    }
    let (x1, x2) = line_ends(m, d);
    let mut a = line_attrs;
    a.extend([("x1", n(x1)), ("y1", n(m.y)), ("x2", n(x2)), ("y2", n(m.y))]);
    w.leaf("line", &a);
    let angle = if x2 >= x1 { 0.0 } else { PI };
    if let Some(e) = end {
        draw_head(w, e, (x2, m.y), angle, paint);
    }
    if let Some(st) = start {
        draw_head(w, st, (x1, m.y), angle + PI, paint);
    }
}

fn draw_central(
    w: &mut SvgWriter,
    m: &MessageLayout,
    columns: &HashMap<&str, &ParticipantLayout>,
    fill: &str,
    d: &Metrics,
) {
    let Some(central) = m.central else { return };
    let (Some(from), Some(to)) = (columns.get(m.from.as_str()), columns.get(m.to.as_str())) else {
        return;
    };
    let mut from_x = from.lifeline.x;
    let mut to_x = to.lifeline.x;
    let ltr = from_x <= to_x;
    let reverse = reverse_arrow(m.arrow);
    let offset = if ltr {
        d.central_number_offset
    } else {
        -d.central_number_offset
    };
    if m.number.is_some() {
        if central == "to" && reverse {
            to_x -= offset;
        }
        if central == "from" && !reverse {
            from_x += offset;
        }
        if central == "both" {
            if reverse {
                to_x -= offset;
            } else {
                from_x += offset;
            }
        }
    }
    let mut circle = |cx: f64| {
        w.leaf(
            "circle",
            &[
                ("class", s("centralConnection")),
                ("cx", n(cx)),
                ("cy", n(m.y)),
                ("r", n(d.central_radius)),
                ("fill", s(fill)),
            ],
        );
    };
    if central == "from" || central == "both" {
        circle(from_x);
    }
    if central == "to" || central == "both" {
        circle(to_x);
    }
}

fn draw_number(
    w: &mut SvgWriter,
    m: &MessageLayout,
    paint: Option<&(String, String)>,
    d: &Metrics,
) {
    let (Some((value, x)), Some((fill, text_fill))) = (m.number, paint) else {
        return;
    };
    let text = jsnum::to_string(value);
    let len = text.encode_utf16().count();
    let [short, medium, long] = d.number_font_sizes;
    let size = if len > 5 {
        long
    } else if len > 3 {
        medium
    } else {
        short
    };
    w.leaf(
        "circle",
        &[
            ("class", s("sequenceNumberCircle")),
            ("cx", n(x)),
            ("cy", n(m.y)),
            ("r", n(d.number_radius)),
            ("fill", s(fill)),
        ],
    );
    w.open(
        "text",
        &[
            ("class", s("sequenceNumber")),
            ("x", n(x)),
            ("y", n(m.y + d.number_baseline)),
            ("font-size", n(size)),
            ("text-anchor", s("middle")),
            ("fill", s(text_fill)),
        ],
    );
    w.text(&text);
    w.close();
}

// ---- symbols -----------------------------------------------------------------------------

struct Symbol<'a> {
    p: &'a ParticipantLayout,
    paint: &'a ActorPaint,
    tint: Option<&'a Tint>,
    shadow: Option<&'a str>,
    m: &'a Metrics,
}

struct At {
    y: f64,
    glyph_bottom: Option<f64>,
}

impl Symbol<'_> {
    fn fill(&self) -> String {
        self.tint
            .and_then(|t| t.fill.clone())
            .unwrap_or_else(|| self.paint.fill.clone())
    }

    fn stroke(&self) -> String {
        self.tint
            .map_or_else(|| self.paint.stroke.clone(), |t| t.stroke.clone())
    }

    fn box_attrs(&self) -> Vec<Attr> {
        vec![
            ("class", s("actor")),
            ("fill", s(self.fill())),
            ("stroke", s(self.stroke())),
            ("stroke-width", s(&self.paint.stroke_width)),
        ]
    }

    fn figure_attrs(&self, shadow: bool) -> Vec<Attr> {
        vec![
            ("fill", s(self.fill())),
            ("stroke", s(self.stroke())),
            ("stroke-width", n(FIGURE_STROKE)),
            (
                "filter",
                if shadow {
                    self.shadow.map(Value::from)
                } else {
                    None
                },
            ),
        ]
    }
}

const STICK_HEAD: f64 = 10.0;
const STICK_HEAD_RADIUS: f64 = 15.0;
const STICK_NECK: f64 = 25.0;
const STICK_HIP: f64 = 45.0;
const STICK_ARMS: f64 = 33.0;
const STICK_FEET: f64 = 60.0;
const STICK_HALF_SPAN: f64 = 18.0;
const STICK_RIGHT_FOOT: f64 = 16.0;
const CONTROL_CY: f64 = 32.0;
const ENTITY_CY: f64 = 31.0;
const BOUNDARY_CY: f64 = 33.0;
const BOUNDARY_BAR_RADII: f64 = 2.5;
const BOUNDARY_GAP: f64 = 15.0;
const BOUNDARY_TICK: f64 = 10.0;
const CYLINDER_PARTS: f64 = 3.0;
const CYLINDER_RY_BASE: f64 = 2.5;
const CYLINDER_RY_PER: f64 = 50.0;

fn participant_box(w: &mut SvgWriter, sy: &Symbol<'_>, at: &At) {
    let p = sy.p;
    let r = sy.paint.radius;
    let mut a = sy.box_attrs();
    a.extend([
        ("x", n(p.x)),
        ("y", n(at.y)),
        ("width", n(p.width)),
        ("height", n(p.height)),
        ("rx", n(r)),
        ("ry", n(r)),
        ("filter", sy.shadow.map(Value::from)),
    ]);
    w.leaf("rect", &a);
}

fn collections(w: &mut SvgWriter, sy: &Symbol<'_>, at: &At) {
    let p = sy.p;
    w.open("g", &[("filter", sy.shadow.map(Value::from))]);
    let h = p.height - p.stack_inset.unwrap_or(0.0);
    let off = sy.m.stack_offset;
    for (x, y) in [(p.x, at.y), (p.x - off, at.y + off)] {
        let mut a = sy.box_attrs();
        a.extend([
            ("width", n(p.width)),
            ("height", n(h)),
            ("x", n(x)),
            ("y", n(y)),
        ]);
        w.leaf("rect", &a);
    }
    w.close();
}

fn queue(w: &mut SvgWriter, sy: &Symbol<'_>, at: &At) {
    let p = sy.p;
    let y = at.y;
    let h = p.height;
    let ry = h / 2.0;
    let rx = ry / (CYLINDER_RY_BASE + h / CYLINDER_RY_PER);
    let left = p.x + rx;
    let right = p.x + p.width - rx;
    let body = PathBuilder::new()
        .move_to(left, y)
        .arc_to(rx, ry, 0.0, false, false, left, y + h)
        .line_to(right, y + h)
        .arc_to(rx, ry, 0.0, false, false, right, y)
        .close()
        .done();
    let cap = PathBuilder::new()
        .move_to(right, y)
        .arc_to(rx, ry, 0.0, false, false, right, y + h)
        .done();
    let mut a = sy.box_attrs();
    a.push(("filter", sy.shadow.map(Value::from)));
    w.open("g", &a);
    w.leaf("path", &[("d", s(body))]);
    w.leaf("path", &[("d", s(cap))]);
    w.close();
}

fn database(w: &mut SvgWriter, sy: &Symbol<'_>, at: &At) {
    let p = sy.p;
    let third = p.width / CYLINDER_PARTS;
    let rx = third / 2.0;
    let h = p.band.map_or(third, |b| b.height);
    let ry = (rx / (CYLINDER_RY_BASE + third / CYLINDER_RY_PER)).min(h / 2.0);
    let y0 = at.glyph_bottom.map_or(at.y, |g| g - h - ry);
    let x0 = p.x + third;
    let x1 = x0 + third;
    let top = y0 + 2.0 * ry;
    let d = PathBuilder::new()
        .move_to(x0, top)
        .arc_to(rx, ry, 0.0, false, false, x1, top)
        .arc_to(rx, ry, 0.0, false, false, x0, top)
        .line_to(x0, y0 + h)
        .arc_to(rx, ry, 0.0, false, false, x1, y0 + h)
        .line_to(x1, top)
        .done();
    let mut a = sy.box_attrs();
    a.extend([("d", s(d)), ("filter", sy.shadow.map(Value::from))]);
    w.leaf("path", &a);
}

fn actor(w: &mut SvgWriter, sy: &Symbol<'_>, at: &At) {
    let p = sy.p;
    let cx = p.x + p.width / 2.0;
    let k = match (p.band, at.glyph_bottom) {
        (Some(b), Some(_)) => b.height / sy.m.figure_label_height,
        _ => 1.0,
    };
    let gy = |o: f64| match at.glyph_bottom {
        Some(bottom) => bottom - (STICK_FEET - o) * k,
        None => at.y + o,
    };
    let gx = |o: f64| cx + o * k;
    w.open("g", &sy.figure_attrs(false));
    let line = |w: &mut SvgWriter, x1: f64, y1: f64, x2: f64, y2: f64| {
        w.leaf(
            "line",
            &[("x1", n(x1)), ("y1", n(y1)), ("x2", n(x2)), ("y2", n(y2))],
        );
    };
    line(w, cx, gy(STICK_NECK), cx, gy(STICK_HIP));
    line(
        w,
        gx(-STICK_HALF_SPAN),
        gy(STICK_ARMS),
        gx(STICK_HALF_SPAN),
        gy(STICK_ARMS),
    );
    line(w, gx(-STICK_HALF_SPAN), gy(STICK_FEET), cx, gy(STICK_HIP));
    line(w, cx, gy(STICK_HIP), gx(STICK_RIGHT_FOOT), gy(STICK_FEET));
    w.leaf(
        "circle",
        &[
            ("cx", n(cx)),
            ("cy", n(gy(STICK_HEAD))),
            ("r", n(STICK_HEAD_RADIUS * k)),
        ],
    );
    w.close();
}

/// A round symbol's centre, radius and scale.
fn round(sy: &Symbol<'_>, at: &At, classic_cy: f64) -> (f64, f64, f64, f64) {
    let cx = sy.p.x + sy.p.width / 2.0;
    let classic = sy.m.figure_radius;
    match (sy.p.band, at.glyph_bottom) {
        (Some(b), Some(bottom)) => {
            let r = b.height / 2.0;
            (cx, bottom - r, r, r / classic)
        }
        _ => (cx, at.y + classic_cy, classic, 1.0),
    }
}

fn control(w: &mut SvgWriter, sy: &Symbol<'_>, at: &At) {
    let (cx, cy, r, k) = round(sy, at, CONTROL_CY);
    w.open("g", &sy.figure_attrs(false));
    w.leaf(
        "circle",
        &[
            ("cx", n(cx)),
            ("cy", n(cy)),
            ("r", n(r)),
            ("filter", sy.shadow.map(Value::from)),
        ],
    );
    let points = place_points(
        &[(14.4, 5.6), (7.2, 10.4), (8.8, 5.6), (7.2, 0.8)],
        (11.0, 5.8),
        FIGURE_STROKE * k.min(1.0),
        (cx, cy - r),
        (172.5 * PI) / 180.0,
    );
    w.leaf(
        "polygon",
        &[
            ("points", Some(Value::Points(points))),
            ("stroke-width", n(1.2 * FIGURE_STROKE)),
        ],
    );
    w.close();
}

fn entity(w: &mut SvgWriter, sy: &Symbol<'_>, at: &At) {
    let (cx, cy, r, _) = round(sy, at, ENTITY_CY);
    w.open("g", &sy.figure_attrs(true));
    w.leaf("circle", &[("cx", n(cx)), ("cy", n(cy)), ("r", n(r))]);
    w.leaf(
        "line",
        &[
            ("x1", n(cx - r)),
            ("y1", n(cy + r)),
            ("x2", n(cx + r)),
            ("y2", n(cy + r)),
        ],
    );
    w.close();
}

fn boundary(w: &mut SvgWriter, sy: &Symbol<'_>, at: &At) {
    let (cx, cy, r, k) = round(sy, at, BOUNDARY_CY);
    let bar = cx - BOUNDARY_BAR_RADII * r;
    let tick = BOUNDARY_TICK * k;
    w.open("g", &sy.figure_attrs(true));
    w.leaf(
        "line",
        &[
            ("x1", n(bar)),
            ("y1", n(cy)),
            ("x2", n(cx - BOUNDARY_GAP * k)),
            ("y2", n(cy)),
        ],
    );
    w.leaf(
        "line",
        &[
            ("x1", n(bar)),
            ("y1", n(cy - tick)),
            ("x2", n(bar)),
            ("y2", n(cy + tick)),
        ],
    );
    w.leaf("circle", &[("cx", n(cx)), ("cy", n(cy)), ("r", n(r))]);
    w.close();
}

const FIGURES: [&str; 4] = ["actor", "control", "entity", "boundary"];

/// One participant symbol and its label, as a group classed like v12's.
fn draw_symbol(w: &mut SvgWriter, sy: &Symbol<'_>, y: f64, bottom: bool) {
    let p = sy.p;
    let figure = FIGURES.contains(&p.kind.as_str());
    let position = if bottom { "bottom" } else { "top" };
    let at = At {
        y,
        glyph_bottom: p.band.map(|b| y + if bottom { b.bottom } else { b.top }),
    };
    w.open(
        "g",
        &[
            (
                "class",
                s(format!(
                    "{}actor-{position}",
                    if figure { "actor-man " } else { "" }
                )),
            ),
            ("data-id", s(&p.id)),
        ],
    );
    match p.kind.as_str() {
        "collections" => collections(w, sy, &at),
        "queue" => queue(w, sy, &at),
        "database" => database(w, sy, &at),
        "actor" => actor(w, sy, &at),
        "control" => control(w, sy, &at),
        "entity" => entity(w, sy, &at),
        "boundary" => boundary(w, sy, &at),
        _ => participant_box(w, sy, &at),
    }
    let dx = if p.kind == "collections" {
        -sy.m.stack_offset
    } else {
        0.0
    };
    let label_y = if bottom {
        p.bottom_label_y.unwrap_or(p.label_y)
    } else {
        p.label_y
    };
    draw_label(
        w,
        &p.label,
        p.x + dx + p.width / 2.0,
        y + label_y,
        &[
            (
                "class",
                s(format!(
                    "actor {}",
                    if figure { "actor-man" } else { "actor-box" }
                )),
            ),
            ("data-id", s(&p.id)),
            ("fill", s(&sy.paint.text)),
        ],
    );
    w.close();
}

fn draw_label(w: &mut SvgWriter, label: &LabelBox, cx: f64, cy: f64, attrs: &[Attr]) {
    w.label(label, cx, cy, attrs);
}

/// The rectangle of a laid-out label, for tests.
#[allow(dead_code)]
fn rect_of(r: Rect) -> (f64, f64, f64, f64) {
    (r.x, r.y, r.width, r.height)
}
