// Ported from @mermaid-js/diagram-zenuml 13.0.0, `src/render/render.ts`, `paint.ts`,
// `core-group.ts`, `core-divider.ts`, `fragment-header.ts` and `frame-tab.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Draws a laid-out ZenUML diagram as SVG in ZenUML Core's drawing order: the frame, the title
//! tab, then the content: the groups, the lifelines, the participants, the occurrences, the
//! messages, the fragments, the dividers and the comments. Each drawn thing carries its id and
//! its AST id as `data-id` and `data-ast`.

mod icons;
mod ink;
mod messages;
mod symbols;

use naiad_core::Diagnostic;
use naiad_core::jsnum;
use naiad_core::preprocess::js_trim;
use naiad_core::svg::{
    Attrs, PathBuilder, Root, SvgWriter, Value, check_css_color, check_style, open_root_with,
    translate,
};
use naiad_core::text::Style;
use naiad_core::theme::Theme;
use naiad_core::theme::color::parse_color;

use crate::config::ZenumlConfig;
use crate::emoji::resolve_emoji;
use crate::layout::{
    COMMENT_FONT_ASCENT, CORE_FRAME_HEADER, Comment, CommentRun, DIVIDER_BOX_HEIGHT,
    DIVIDER_PADDING_X, Divider, FRAGMENT_TAB_HEIGHT, FRAME_STROKE, FRAME_TAB_CUT, FragmentFrame,
    GROUP_BORDER_HALF, LIFELINE_STROKE, Layout, Metrics, Rect, ref_body_offset,
};
use crate::model::ZenumlModel;
use ink::{GroupInk, NUMBER_BADGE_OPACITY, group_title_ink, ink_paint};

/// The participant colours.
#[derive(Clone)]
pub(crate) struct ActorPaint {
    pub fill: String,
    pub stroke: String,
    pub stroke_width: String,
    pub text: String,
    pub radius: f64,
    pub glyph_band: f64,
}

/// The group colours.
pub(crate) struct GroupPaint {
    pub fill: String,
    pub title_fill: String,
    pub stroke: String,
    pub text: String,
}

/// Every theme value the diagram draws with, read before the root is written.
pub(crate) struct Paint {
    pub actor: ActorPaint,
    pub lifeline: String,
    pub starter: String,
    pub message_line: String,
    pub message_text: String,
    pub message_font_size: f64,
    pub activation_fill: String,
    pub activation_stroke: String,
    pub sequence: String,
    pub fragment_fill: String,
    pub fragment_border: String,
    pub fragment_text: String,
    pub divider_fill: String,
    pub divider_border: String,
    pub divider_text: String,
    pub frame_fill: String,
    pub frame_border: String,
    pub comment: String,
    pub group: Option<GroupPaint>,
    pub title: Option<String>,
    pub font_family: String,
    pub font_size: String,
    pub dash_message: Option<String>,
    pub dash_lifeline: Option<String>,
}

/// `dashPattern`: a checked `stroke-dasharray`.
fn dash_pattern(value: &str) -> Option<String> {
    let mut warnings = Vec::new();
    let checked = check_style(&[format!("stroke-dasharray:{value}")], &mut warnings);
    checked.shape.str("stroke-dasharray").map(str::to_owned)
}

/// `resolveAuthorColor`: an author's colour when it is a CSS colour, else the fallback with a
/// warning.
pub(crate) fn resolve_author_color(
    raw: Option<&str>,
    fallback: &str,
    warnings: &mut Vec<Diagnostic>,
) -> String {
    let Some(raw) = raw else {
        return fallback.to_owned();
    };
    if js_trim(raw).is_empty() {
        return fallback.to_owned();
    }
    if let Some(checked) = check_css_color(raw) {
        return checked;
    }
    warnings.push(Diagnostic::warning(
        "STYLE_VALUE_DROPPED",
        format!(
            "Dropped the colour {}: it is not a CSS colour Mermaid allows",
            naiad_core::jsnum::json_string(raw)
        ),
        naiad_core::Range::default(),
    ));
    fallback.to_owned()
}

/// `paints`: the diagram's colours, the font and the dash patterns, from the theme. The reads
/// happen in upstream's order, which is the order the root style declares them in.
pub(crate) fn paints(theme: &Theme, layout: &Layout) -> Paint {
    let font_family = theme.font_named("zenumlFontFamily");
    let font_size = theme.length("fontSize");
    let stroke_width = theme.length("zenumlActorStrokeWidth");
    // Read both geometry tokens explicitly so theme tracking records every ZenUML variable.
    let actor_radius = theme.number("zenumlActorRadius");
    let glyph_band = theme.number("zenumlGlyphBand");
    let actor = ActorPaint {
        fill: theme.color("zenumlActorBkg"),
        stroke: theme.color("zenumlActorBorder"),
        stroke_width,
        text: theme.color("zenumlActorTextColor"),
        radius: if actor_radius.is_finite() && actor_radius >= 0.0 {
            actor_radius
        } else {
            3.0
        },
        glyph_band: if glyph_band.is_finite() && glyph_band > 0.0 {
            glyph_band
        } else {
            0.0
        },
    };
    let lifeline = theme.color("zenumlLifelineColor");
    let starter = theme.color("zenumlStarterColor");
    let message_line = theme.color("zenumlMessageColor");
    let message_text = theme.color("zenumlMessageTextColor");
    let message_font_size = theme.number("fontSize") + 1.0;
    let activation_fill = theme.color("zenumlActivationBkg");
    let activation_stroke = theme.color("zenumlActivationBorder");
    let sequence = theme.color("zenumlSequenceColor");
    let fragment_text = theme.color("zenumlFragmentTextColor");
    let fragment_fill = theme.color("zenumlFragmentBkg");
    let fragment_border = theme.color("zenumlFragmentBorder");
    let divider_fill = theme.color("zenumlDividerBkg");
    let divider_border = theme.color("zenumlDividerBorder");
    let divider_text = theme.color("zenumlDividerTextColor");
    let frame_fill = theme.color("zenumlFrameBkg");
    let frame_border = theme.color("zenumlFrameBorder");
    let comment = theme.color("zenumlCommentColor");
    let group = (!layout.groups.is_empty()).then(|| GroupPaint {
        fill: "none".to_owned(),
        title_fill: frame_fill.clone(),
        stroke: frame_border.clone(),
        text: actor.text.clone(),
    });
    let title = layout.title.as_ref().map(|_| actor.text.clone());
    Paint {
        actor,
        lifeline,
        starter,
        message_line,
        message_text,
        message_font_size,
        activation_fill,
        activation_stroke,
        sequence,
        fragment_fill,
        fragment_border,
        fragment_text,
        divider_fill,
        divider_border,
        divider_text,
        frame_fill,
        frame_border,
        comment,
        group,
        title,
        font_family,
        font_size,
        dash_message: dash_pattern("6 4"),
        dash_lifeline: dash_pattern("5 5"),
    }
}

/// What every drawing function reads and writes.
pub(crate) struct Scene<'a> {
    pub w: &'a mut SvgWriter,
    pub paint: &'a Paint,
    pub layout: &'a Layout,
    pub metrics: &'a Metrics,
    pub theme: &'a Theme,
    pub ink: Option<&'a GroupInk>,
    pub warnings: &'a mut Vec<Diagnostic>,
}

/// An attribute value.
pub(crate) fn val(v: impl Into<Value>) -> Value {
    v.into()
}

/// A string attribute value.
pub(crate) fn s(v: &str) -> Option<Value> {
    Some(Value::Str(v.to_owned()))
}

/// A number attribute value.
pub(crate) fn n(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

/// An optional string as an attribute value.
pub(crate) fn opt_str(v: &Option<String>) -> Option<Value> {
    v.as_deref().and_then(s)
}

fn centre_x(r: &Rect) -> f64 {
    r.x + r.width / 2.0
}

fn centre_y(r: &Rect) -> f64 {
    r.y + r.height / 2.0
}

fn draw_groups(scene: &mut Scene<'_>) {
    let Some(gp) = &scene.paint.group else {
        return;
    };
    if scene.layout.groups.is_empty() {
        return;
    }
    scene.w.open("g", &[("class", s("zenuml-groups"))]);
    let frame = scene.theme.rgba("zenumlFrameBkg");
    for g in &scene.layout.groups {
        let title_bar_height = 18.0;
        let sw = 1.0;
        let sw2 = GROUP_BORDER_HALF;
        let Rect {
            x,
            y,
            width,
            height,
        } = g.rect;
        let rect_y = y - sw - 1.0;
        let fill = resolve_author_color(g.color.as_deref(), &gp.fill, scene.warnings);
        let colored = fill != gp.fill;
        let rgb = if colored { parse_color(&fill) } else { None };
        let title_ink = match (rgb, frame) {
            (Some(rgb), Some(frame)) if frame[3] == 1.0 => group_title_ink(rgb, frame, &gp.text),
            _ => gp.text.clone(),
        };
        scene.w.open(
            "g",
            &[
                ("class", s("zenuml-group participant-group")),
                ("data-id", s(&g.id)),
                ("data-ast", s(&g.ast)),
            ],
        );
        scene.w.leaf(
            "rect",
            &[
                ("x", n(x - sw2)),
                ("y", n(rect_y)),
                ("width", n(width + sw)),
                ("height", n(height + sw + 0.5)),
                ("class", s("zenuml-group-rect group-outline")),
                ("fill", s(&fill)),
                ("stroke", s(&gp.stroke)),
                ("stroke-width", n(sw)),
                ("stroke-dasharray", dash_pattern("4 3").map(Value::Str)),
            ],
        );
        let label = g.label.as_deref().filter(|l| !l.is_empty());
        if let Some(label) = label {
            if !colored {
                scene.w.leaf(
                    "rect",
                    &[
                        ("x", n(x + sw2)),
                        ("y", n(rect_y + sw2)),
                        ("width", n(jsnum::max(0.0, width - sw))),
                        ("height", n(title_bar_height + 1.0 + sw2)),
                        ("class", s("group-title-bg")),
                        ("fill", s(&gp.title_fill)),
                    ],
                );
            }
            scene.w.open(
                "text",
                &[
                    ("x", n(x + width / 2.0)),
                    ("y", n(y + title_bar_height / 2.0 + 1.0)),
                    ("text-anchor", s("middle")),
                    ("dominant-baseline", s("middle")),
                    ("class", s("zenuml-group-label group-title-text")),
                    ("fill", s(&title_ink)),
                    ("font-size", n(13.0)),
                    ("font-weight", s("normal")),
                ],
            );
            scene.w.text(&resolve_emoji(label));
            scene.w.close();
        }
        scene.w.close();
    }
    scene.w.close();
}

fn draw_lifelines(scene: &mut Scene<'_>) {
    if scene.layout.participants.is_empty() {
        return;
    }
    scene.w.open("g", &[("class", s("zenuml-lifelines"))]);
    for p in &scene.layout.participants {
        if p.bottom_y <= p.lifeline_top_y {
            continue;
        }
        let x = p.center_x + 0.5;
        let change = scene
            .ink
            .and_then(|i| i.change(ink::Mark::Lifeline, x, x, false));
        let line = ink_paint(change, &scene.paint.lifeline);
        scene.w.leaf(
            "line",
            &[
                ("class", s("zenuml-lifeline")),
                ("data-id", s(&p.id)),
                ("x1", n(x)),
                ("y1", n(p.lifeline_top_y)),
                ("x2", n(x)),
                ("y2", n(p.bottom_y.ceil())),
                ("stroke", s(&line.color)),
                ("filter", line.filter.map(Value::Str)),
                ("stroke-width", n(LIFELINE_STROKE)),
                ("stroke-dasharray", opt_str(&scene.paint.dash_lifeline)),
                ("stroke-dashoffset", n(5.0)),
            ],
        );
    }
    scene.w.close();
}

fn draw_activations(scene: &mut Scene<'_>) {
    if scene.layout.activations.is_empty() {
        return;
    }
    // Rounded crisp-edge corners rasterise in the local coordinate system. Use Core's content
    // origin to preserve the same coverage where Chromium rounds those corners.
    scene.w.open(
        "g",
        &[
            ("class", s("zenuml-activations")),
            ("transform", s(&translate(0.0, CORE_FRAME_HEADER))),
        ],
    );
    let mut ordered: Vec<&crate::layout::Activation> = scene.layout.activations.iter().collect();
    ordered.sort_by(|a, b| {
        a.rect
            .y
            .partial_cmp(&b.rect.y)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    for act in ordered {
        let class = format!("zenuml-activation zenuml-activation-{}", act.depth % 3);
        scene.w.leaf(
            "rect",
            &[
                ("class", s(&class)),
                ("data-id", s(&act.ast)),
                ("data-ast", s(&act.ast)),
                ("x", n(act.rect.x + 0.5)),
                ("y", n(act.rect.y + 0.5 - CORE_FRAME_HEADER)),
                ("width", n(jsnum::max(0.0, act.rect.width - 1.0))),
                ("height", n(jsnum::max(0.0, act.rect.height - 1.0))),
                ("rx", n(1.5)),
                ("fill", s(&scene.paint.activation_fill)),
                ("stroke", s(&scene.paint.activation_stroke)),
                ("stroke-width", n(1.0)),
            ],
        );
    }
    scene.w.close();
}

/// `drawFrameTab`: a tab with its bottom-right corner cut.
fn draw_frame_tab(w: &mut SvgWriter, r: Rect, fill: Attrs, rule: Attrs, radius: f64) {
    let right = r.x + r.width;
    let bottom = r.y + r.height;
    let cut = FRAME_TAB_CUT;
    let mut shape = PathBuilder::new().move_to(r.x, r.y + radius);
    if radius != 0.0 {
        shape = shape.quad_to(r.x, r.y, r.x + radius, r.y);
    }
    let shape = shape
        .line_to(right, r.y)
        .line_to(right, bottom - cut)
        .line_to(right - cut, bottom)
        .line_to(r.x, bottom)
        .close();
    w.leaf("path", &fill.with("d", val(shape.done())));
    // The outer frame already supplies the top and left edges.
    let right_rule = right - 0.5;
    let bottom_rule = bottom - 0.5;
    let edge = PathBuilder::new()
        .move_to(right_rule, r.y)
        .line_to(right_rule, bottom_rule - cut)
        .line_to(right_rule - cut, bottom_rule)
        .line_to(r.x, bottom_rule);
    w.leaf(
        "path",
        &rule
            .with("d", val(edge.done()))
            .with("fill", val("none"))
            .with("stroke-width", val(1.0)),
    );
}

fn fragment_number_inset(f: &FragmentFrame) -> f64 {
    if f.number.is_none() {
        0.0
    } else {
        f.number_width + 14.0
    }
}

fn draw_guard(
    w: &mut SvgWriter,
    x: f64,
    baseline: f64,
    text: &str,
    paint: &Paint,
    keyword: Option<&crate::layout::FragmentText>,
) {
    w.open("g", &[("class", s("guard-row"))]);
    if let Some(keyword) = keyword {
        w.open(
            "text",
            &[
                ("x", n(x)),
                ("y", n(baseline)),
                ("fill", s(&paint.sequence)),
                ("font-size", n(keyword.font_size)),
                ("class", s("guard-keyword")),
            ],
        );
        w.text(&keyword.text);
        w.close();
    }
    if !text.is_empty() {
        w.open(
            "text",
            &[
                ("x", n(keyword.map_or(x, |k| x + k.width + 4.0))),
                ("y", n(baseline)),
                ("fill", s(&paint.message_text)),
                ("class", s("fragment-condition")),
            ],
        );
        w.text(&resolve_emoji(text));
        w.close();
    }
    w.close();
}

/// `drawCoreText`: Core text lives in the content coordinate system, below the frame header.
/// The browser reports an empty text element's bounding box at that system's origin.
pub(crate) fn draw_core_text(w: &mut SvgWriter, attrs: Attrs, text: &str) {
    if text.is_empty() {
        let y = match attrs.get("y") {
            Some(Value::Num(y)) => *y,
            _ => 0.0,
        };
        w.open(
            "text",
            &attrs
                .with("y", val(y - CORE_FRAME_HEADER))
                .with("transform", val(translate(0.0, CORE_FRAME_HEADER))),
        );
    } else {
        w.open("text", &attrs);
    }
    w.text(text);
    w.close();
}

fn draw_fragment_header(w: &mut SvgWriter, f: &FragmentFrame, paint: &Paint) {
    let Rect { x, y, .. } = f.tab_rect;
    draw_frame_tab(
        w,
        f.tab_rect,
        Attrs::new()
            .with("class", val("zenuml-fragment-header"))
            .with("fill", val(paint.fragment_fill.as_str()))
            .with("fill-opacity", val(1.0)),
        Attrs::new()
            .with("class", val("zenuml-fragment-header-rule"))
            .with("stroke", val(paint.fragment_border.as_str())),
        if f.fragment == "opt" { 0.0 } else { 3.0 },
    );
    let width_of_number = f.number_width;
    let number_inset = fragment_number_inset(f);
    let title_y = y + FRAGMENT_TAB_HEIGHT / 2.0 - 0.5;
    if let Some(number) = &f.number {
        w.leaf(
            "rect",
            &[
                ("class", s("zenuml-fragment-number-badge")),
                ("x", n(x + 4.0)),
                ("y", n(y + (FRAGMENT_TAB_HEIGHT - 17.0) / 2.0)),
                ("width", n(width_of_number + 8.0)),
                ("height", n(16.0)),
                ("rx", n(2.0)),
                ("fill", s(&paint.sequence)),
                ("fill-opacity", n(NUMBER_BADGE_OPACITY)),
            ],
        );
        w.open(
            "text",
            &[
                ("class", s("zenuml-fragment-number")),
                ("x", n(x + 8.0)),
                ("y", n(title_y - 0.5)),
                ("fill", s(&paint.fragment_text)),
                ("font-size", n(12.0)),
                ("dominant-baseline", s("central")),
            ],
        );
        w.text(number);
        w.close();
    }
    icons::draw_fragment_icon(
        w,
        f.fragment,
        x + 4.0 + number_inset,
        y,
        &paint.fragment_text,
    );
    let label = &f.svg_tab_label;
    w.open(
        "text",
        &[
            ("class", s("zenuml-fragment-tab-label")),
            ("data-id", s(&f.ast)),
            ("x", n(x + 26.0 + number_inset)),
            ("y", n(title_y - 1.5)),
            ("font-size", n(label.font_size)),
            ("fill", s(&paint.fragment_text)),
            ("dominant-baseline", s("central")),
        ],
    );
    w.text(&label.text);
    w.close();
}

fn draw_fragment_guard(w: &mut SvgWriter, f: &FragmentFrame, paint: &Paint) {
    let Some(condition) = f.guard_condition.as_deref().filter(|c| !c.is_empty()) else {
        return;
    };
    let baseline = f.header_y.unwrap_or(f.rect.y + 1.0) + FRAGMENT_TAB_HEIGHT + 19.0;
    draw_guard(
        w,
        f.rect.x + 5.0,
        baseline,
        condition,
        paint,
        f.guard_heading.as_ref(),
    );
}

fn draw_fragment_section(
    w: &mut SvgWriter,
    f: &FragmentFrame,
    section: &crate::layout::FragmentSectionLine,
    paint: &Paint,
) {
    let x = f.rect.x + 5.0;
    let y = section.y;
    w.leaf(
        "line",
        &[
            (
                "x1",
                n(f.rect.x + 1.0 + section.content_inset_left.unwrap_or(0.0)),
            ),
            ("y1", n(y + 0.5)),
            ("x2", n(f.rect.x + f.rect.width - 1.0)),
            ("y2", n(y + 0.5)),
            ("stroke", s(&paint.fragment_border)),
            ("stroke-width", n(1.0)),
            ("class", s("zenuml-fragment-divider fragment-separator")),
        ],
    );
    let keyword = section.keyword.as_ref();
    if f.fragment == "alt" {
        draw_guard(
            w,
            x,
            y + 20.0,
            section.condition.as_deref().unwrap_or(""),
            paint,
            keyword,
        );
        return;
    }
    let Some(keyword) = keyword else {
        return;
    };
    if section.kind != "catch" && section.kind != "finally" {
        return;
    }
    let width = keyword.width;
    w.open("g", &[("class", s("fragment-section-dim"))]);
    let condition = (section.kind == "catch").then(|| section.condition.as_deref().unwrap_or(""));
    let backdrop_width = width
        + match condition {
            None => 8.0,
            Some(_) => section.condition_width.unwrap_or(0.0) + 16.0,
        };
    w.leaf(
        "rect",
        &[
            ("x", n(x - 4.0)),
            ("y", n(y + 1.0)),
            ("width", n(backdrop_width)),
            ("height", n(20.0)),
            ("fill", s(&paint.frame_fill)),
        ],
    );
    w.open(
        "text",
        &[
            ("x", n(x)),
            ("y", n(y + 16.0)),
            ("fill", s(&paint.message_text)),
            ("font-size", n(keyword.font_size)),
            (
                "class",
                s("fragment-section-label fragment-section-keyword"),
            ),
        ],
    );
    w.text(&keyword.text);
    w.close();
    if let Some(condition) = condition {
        draw_core_text(
            w,
            Attrs::new()
                .with("x", val(x + width + 8.0))
                .with("y", val(y + 16.0))
                .with("fill", val(paint.message_text.as_str()))
                .with("class", val("fragment-section-label")),
            &resolve_emoji(condition),
        );
    }
    w.close();
}

fn draw_fragments(scene: &mut Scene<'_>) {
    if scene.layout.fragments.is_empty() {
        return;
    }
    let mut fragments: Vec<&FragmentFrame> = scene.layout.fragments.iter().collect();
    fragments.sort_by(|a, b| {
        a.rect
            .y
            .partial_cmp(&b.rect.y)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.depth.cmp(&b.depth))
    });
    let paint = scene.paint;
    let w = &mut *scene.w;
    w.open("g", &[("class", s("zenuml-fragments"))]);
    for f in fragments {
        let class = format!("zenuml-fragment zenuml-fragment-{}", f.fragment);
        w.open(
            "g",
            &[
                ("class", s(&class)),
                ("data-id", s(&f.ast)),
                ("data-ast", s(&f.ast)),
            ],
        );
        w.leaf(
            "rect",
            &[
                ("class", s("zenuml-fragment-frame")),
                ("x", n(f.rect.x + 0.5)),
                ("y", n(f.rect.y + 0.5)),
                ("width", n(f.rect.width - 1.0)),
                ("height", n(f.rect.height - 1.0)),
                ("rx", n(3.5)),
                (
                    "fill",
                    s(if f.ref_title.is_some() {
                        &paint.frame_fill
                    } else {
                        "none"
                    }),
                ),
                ("stroke", s(&paint.fragment_border)),
                ("stroke-width", n(FRAME_STROKE)),
            ],
        );
        draw_fragment_header(w, f, paint);
        if let Some(title) = &f.ref_title {
            // The body begins past the first covered lifeline and has 8px of right padding.
            let x = centre_x(&f.rect) + ref_body_offset(f.ref_content_inset);
            w.label(
                title,
                x,
                centre_y(&f.rect) + 2.0,
                &[
                    ("class", s("zenuml-ref-label")),
                    ("data-id", s(&f.ast)),
                    ("fill", s(&paint.message_text)),
                ],
            );
        }
        draw_fragment_guard(w, f, paint);
        for sec in &f.sections {
            let id = sec.ast.as_deref().unwrap_or(&f.ast);
            w.open(
                "g",
                &[
                    ("class", s("zenuml-fragment-section")),
                    ("data-id", s(id)),
                    ("data-ast", opt_str(&sec.ast)),
                ],
            );
            draw_fragment_section(w, f, sec, paint);
            w.close();
        }
        w.close();
    }
    w.close();
}

/// `dividerText`: strips delimiter runs only at the original endpoints, then trims the rest.
fn divider_text(label: &str) -> &str {
    js_trim(label.trim_start_matches('=').trim_end_matches('='))
}

fn draw_divider(w: &mut SvgWriter, d: &Divider, paint: &Paint) {
    let label = divider_text(&d.label);
    let centre = (d.x1 + d.x2) / 2.0;
    let border_width = 1.0;
    let total_width = d.label_width + DIVIDER_PADDING_X * 2.0 + border_width * 2.0;
    let inner_width = total_width - border_width;
    let inner_height = DIVIDER_BOX_HEIGHT - border_width;
    let box_x = centre - inner_width / 2.0;
    let box_y = d.y - inner_height / 2.0;
    let outer_left = box_x - border_width / 2.0;
    let outer_right = box_x + inner_width + border_width / 2.0;
    w.open(
        "g",
        &[
            ("class", s("zenuml-divider divider")),
            ("data-id", s(&d.ast)),
            ("data-ast", s(&d.ast)),
        ],
    );
    let line = |x1: f64, x2: f64| {
        [
            ("class", s("zenuml-divider-line divider-line")),
            ("y1", n(d.y)),
            ("y2", n(d.y)),
            ("stroke", s(&paint.divider_border)),
            ("x1", n(x1)),
            ("x2", n(x2)),
        ]
    };
    w.leaf("line", &line(d.x1, jsnum::max(d.x1, outer_left)));
    w.leaf("line", &line(jsnum::min(d.x2, outer_right), d.x2));
    w.leaf(
        "rect",
        &[
            ("x", n(box_x)),
            ("y", n(box_y)),
            ("width", n(inner_width)),
            ("height", n(inner_height)),
            ("rx", n(2.0)),
            ("class", s("zenuml-divider-box divider-bg")),
            ("fill", s(&paint.divider_fill)),
            ("stroke", s(&paint.divider_border)),
        ],
    );
    w.open(
        "text",
        &[
            ("x", n(centre)),
            ("y", n(d.y)),
            ("text-anchor", s("middle")),
            ("dominant-baseline", s("central")),
            ("class", s("zenuml-divider-label divider-label")),
            ("fill", s(&paint.divider_text)),
        ],
    );
    w.text(label);
    w.close();
    w.close();
}

fn draw_dividers(scene: &mut Scene<'_>) {
    if scene.layout.dividers.is_empty() {
        return;
    }
    scene.w.open("g", &[("class", s("zenuml-dividers"))]);
    for d in &scene.layout.dividers {
        draw_divider(scene.w, d, scene.paint);
    }
    scene.w.close();
}

fn draw_comment_span(w: &mut SvgWriter, span: &CommentRun, paint: &Paint) {
    let fill = span.isolated.then(|| paint.fragment_text.clone());
    let has_attrs = span.attrs.font_size.is_some() || span.attrs.dy.is_some();
    if has_attrs || span.isolated || span.dx != 0.0 {
        let mut attrs = Attrs::new();
        if let Some(size) = span.attrs.font_size {
            attrs.set("font-size", Value::Num(size));
        }
        if let Some(dy) = span.attrs.dy {
            attrs.set("dy", Value::Num(dy));
        }
        attrs.set("dx", Value::Num(span.dx));
        attrs.set("fill", fill.map(Value::Str));
        w.open("tspan", &attrs);
        w.text(&span.text);
        w.close();
    } else {
        w.text(&span.text);
    }
}

fn draw_comment(w: &mut SvgWriter, c: &Comment, paint: &Paint) {
    w.open(
        "g",
        &[
            ("class", s("zenuml-comment")),
            ("data-id", s(&c.ast)),
            ("data-ast", s(&c.ast)),
        ],
    );
    if !c.label_box.has_box {
        let baseline = c.baseline;
        let line_height = c.line_height;
        if let Some(boxes) = &c.label_box.code_boxes {
            for (index, line) in boxes.iter().enumerate() {
                for b in line {
                    w.leaf(
                        "rect",
                        &[
                            ("class", s("zenuml-comment-code")),
                            ("x", n(c.rect.x + b.x)),
                            (
                                "y",
                                n(baseline + index as f64 * line_height - COMMENT_FONT_ASCENT),
                            ),
                            ("width", n(b.width)),
                            ("height", n(line_height)),
                            ("rx", n(2.0)),
                            ("fill", s(&paint.fragment_fill)),
                        ],
                    );
                }
            }
        }
        w.open(
            "text",
            &[
                ("class", s("zenuml-comment-text comment-text")),
                ("fill", s(&paint.comment)),
            ],
        );
        for (index, line) in c.label_box.lines.iter().enumerate() {
            w.open(
                "tspan",
                &[
                    (
                        "x",
                        n(c.rect.x + c.label_box.indents.get(index).copied().unwrap_or(0.0)),
                    ),
                    ("y", n(baseline + index as f64 * line_height)),
                ],
            );
            if line.is_empty() {
                w.text(" ");
            }
            for span in line {
                draw_comment_span(w, span, paint);
            }
            w.close();
        }
        w.close();
    } else {
        w.label(
            &c.label_box.base,
            centre_x(&c.rect),
            centre_y(&c.rect),
            &[
                ("class", s("zenuml-comment-text")),
                ("data-id", s(&c.ast)),
                ("fill", s(&paint.comment)),
            ],
        );
    }
    w.close();
}

fn draw_comments(scene: &mut Scene<'_>) {
    if scene.layout.comments.is_empty() {
        return;
    }
    scene.w.open("g", &[("class", s("zenuml-comments"))]);
    for c in &scene.layout.comments {
        draw_comment(scene.w, c, scene.paint);
    }
    scene.w.close();
}

fn draw_frame(scene: &mut Scene<'_>) {
    let Rect { width, height, .. } = scene.layout.bounds;
    scene.w.leaf(
        "rect",
        &[
            ("class", s("zenuml-frame-outline")),
            ("x", n(0.0)),
            ("y", n(0.0)),
            ("width", n(width)),
            ("height", n(height)),
            ("rx", n(4.0)),
            ("fill", s(&scene.paint.frame_border)),
        ],
    );
    scene.w.leaf(
        "rect",
        &[
            ("class", s("zenuml-frame-background")),
            ("x", n(1.0)),
            ("y", n(1.0)),
            ("width", n(jsnum::max(0.0, width - 2.0))),
            ("height", n(jsnum::max(0.0, height - 2.0))),
            ("rx", n(3.0)),
            ("fill", s(&scene.paint.frame_fill)),
        ],
    );
}

fn draw_title(scene: &mut Scene<'_>) {
    let (Some(title), Some(fill)) = (&scene.layout.title, &scene.paint.title) else {
        return;
    };
    draw_frame_tab(
        scene.w,
        title.tab_rect,
        Attrs::new()
            .with("class", val("zenuml-frame-header-bg"))
            .with("fill", val(scene.paint.frame_fill.as_str())),
        Attrs::new()
            .with("class", val("zenuml-frame-header"))
            .with("stroke", val(scene.paint.frame_border.as_str())),
        3.0,
    );
    let resolved = resolve_emoji(&title.text);
    let b = &title.label_box;
    let plain = b.lines.len() == 1
        && b.lines[0].len() == 1
        && b.lines[0][0].text == resolved
        && b.lines[0][0].style == Style::NONE;
    let _ = plain;
    if b.lines.len() == 1 && b.lines[0].len() == 1 && b.lines[0][0].text == resolved {
        scene.w.open(
            "text",
            &[
                ("class", s("zenuml-title")),
                ("x", n(5.0)),
                ("y", n(title.y)),
                ("fill", s(fill)),
                ("dominant-baseline", s("central")),
            ],
        );
        scene.w.text(&resolved);
        scene.w.close();
    } else {
        scene.w.label(
            b,
            5.0 + b.width / 2.0,
            title.y,
            &[("class", s("zenuml-title")), ("fill", s(fill))],
        );
    }
}

/// Writes the complete `<svg>` document of a laid-out ZenUML diagram.
pub(crate) fn render(
    model: &ZenumlModel,
    layout: &Layout,
    metrics: &Metrics,
    config: &ZenumlConfig,
    theme: &Theme,
    id: &str,
    warnings: &mut Vec<Diagnostic>,
) -> String {
    let paint = paints(theme, layout);
    let ink = if layout.groups.iter().any(|g| g.color.is_some()) {
        GroupInk::new(theme, &layout.groups)
    } else {
        None
    };
    let mut w = SvgWriter::new();
    let b = layout.bounds;
    let title = js_trim(model.acc_title.as_deref().unwrap_or(""));
    let desc = js_trim(model.acc_descr.as_deref().unwrap_or(""));
    open_root_with(
        &mut w,
        &Root {
            class: "mermaid-zenuml",
            roledescription: "zenuml",
            view_box: [0.0, 0.0, b.width, b.height],
            use_max_width: config.use_max_width(),
            id,
            title,
            desc,
            theme,
            font_family: &paint.font_family,
            font_size: Some(&paint.font_size),
        },
        &[],
    );
    let mut scene = Scene {
        w: &mut w,
        paint: &paint,
        layout,
        metrics,
        theme,
        ink: ink.as_ref(),
        warnings,
    };
    draw_frame(&mut scene);
    draw_title(&mut scene);
    scene.w.open(
        "g",
        &[
            ("class", s("zenuml-content")),
            ("transform", s(&translate(-layout.bounds.x, 0.0))),
        ],
    );
    draw_groups(&mut scene);
    draw_lifelines(&mut scene);
    symbols::draw_participants(&mut scene, false);
    draw_activations(&mut scene);
    symbols::draw_participants(&mut scene, true);
    messages::draw_messages(&mut scene);
    draw_fragments(&mut scene);
    draw_dividers(&mut scene);
    draw_comments(&mut scene);
    w.close();
    w.close();
    w.finish()
}
