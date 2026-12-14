// Ported from @mermaid-js/diagram-zenuml 13.0.0-beta.1, `src/render/render.ts` and
// `src/render/paint.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Draws a laid-out ZenUML diagram as SVG: the groups, the lifelines, the activations, the
//! fragments, the refs, the dividers, the comments, the messages and the participants, then the
//! title. Each drawn thing carries its id and its AST id as `data-id` and `data-ast`.

mod arrows;
mod symbols;

use naiad_core::Diagnostic;
use naiad_core::jsnum;
use naiad_core::preprocess::js_trim;
use naiad_core::svg::{Root, SvgWriter, Value, check_css_color, check_style, open_root_with};
use naiad_core::theme::Theme;

use crate::config::ZenumlConfig;
use crate::layout::{Layout, Metrics, Participant, Rect};
use crate::model::ZenumlModel;

use arrows::draw_message;
use symbols::draw_participant_symbol;

/// The lifeline's stroke width.
const LIFELINE_STROKE: f64 = 1.25;
/// The fragment frame's stroke width.
const FRAME_STROKE: f64 = 1.5;
/// The corner cut of a fragment's tab.
const TAB_CUT: f64 = 7.0;

/// The participant colours.
pub(crate) struct ActorPaint {
    pub fill: String,
    pub stroke: String,
    pub stroke_width: String,
    pub text: String,
    pub radius: f64,
    pub glyph_band: f64,
}

/// A fill and a stroke.
pub(crate) struct Pair {
    pub fill: String,
    pub stroke: String,
}

/// The fragment colours.
pub(crate) struct FragmentPaint {
    pub fill: String,
    pub border: String,
    pub text: String,
}

/// Every theme value the diagram draws with, read before the root is written.
pub(crate) struct Paint {
    pub actor: ActorPaint,
    pub lifeline: String,
    pub starter: String,
    pub message_line: String,
    pub message_text: String,
    pub activation: Pair,
    pub fragment: FragmentPaint,
    pub divider: Pair,
    pub note: Option<(String, String, String)>,
    pub group: Option<(String, String, String)>,
    pub title: Option<String>,
    pub shadow: Option<String>,
    pub font_size: String,
    pub dash_message: Option<String>,
    pub dash_lifeline: Option<String>,
    pub dash_section: Option<String>,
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
    if raw.trim().is_empty() {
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
    // Read here so the root style declares the font alias in upstream order.
    theme.font();
    let font_size = theme.length("fontSize");
    let stroke_width = theme.length("strokeWidth");
    let actor_radius = theme.number("zenumlActorRadius");
    let glyph_band = theme.number("zenumlGlyphBand");
    let actor = ActorPaint {
        fill: theme.color("actorBkg"),
        stroke: theme.color("actorBorder"),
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
    let activation = Pair {
        fill: theme.color("zenumlActivationBkg"),
        stroke: theme.color("zenumlActivationBorder"),
    };
    let fragment = FragmentPaint {
        fill: theme.color("zenumlFragmentBkg"),
        border: theme.color("zenumlFragmentBorder"),
        text: theme.color("zenumlFragmentTextColor"),
    };
    let divider = Pair {
        fill: theme.color("zenumlDividerBkg"),
        stroke: theme.color("zenumlDividerBorder"),
    };
    let note = (!layout.comments.is_empty()).then(|| {
        (
            theme.color("noteBkgColor"),
            theme.color("noteBorderColor"),
            theme.color("noteTextColor"),
        )
    });
    let group = (!layout.groups.is_empty()).then(|| {
        (
            theme.color("clusterBkg"),
            theme.color("clusterBorder"),
            actor.text.clone(),
        )
    });
    let title = layout.title.as_ref().map(|_| theme.color("titleColor"));
    let shadow = (theme.value("dropShadow") != "none").then(|| theme.filter("dropShadow"));
    Paint {
        actor,
        lifeline,
        starter,
        message_line,
        message_text,
        activation,
        fragment,
        divider,
        note,
        group,
        title,
        shadow,
        font_size,
        dash_message: dash_pattern("4 4"),
        dash_lifeline: dash_pattern("4 4"),
        dash_section: dash_pattern("4 3"),
    }
}

/// What every drawing function reads and writes.
pub(crate) struct Scene<'a> {
    pub w: &'a mut SvgWriter,
    pub paint: &'a Paint,
    pub m: &'a Metrics,
    pub warnings: &'a mut Vec<Diagnostic>,
}

/// A string attribute value.
pub(crate) fn s(v: &str) -> Option<Value> {
    Some(Value::Str(v.to_owned()))
}

/// A number attribute value.
pub(crate) fn n(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

/// An optional string attribute value.
pub(crate) fn opt(v: Option<&String>) -> Option<Value> {
    v.map(|v| Value::Str(v.clone()))
}

fn draw_groups(scene: &mut Scene<'_>, layout: &Layout) {
    let Some(gp) = scene.paint.group.clone() else {
        return;
    };
    if layout.groups.is_empty() {
        return;
    }
    scene.w.open("g", &[("class", s("zenuml-groups"))]);
    for g in &layout.groups {
        let fill = resolve_author_color(g.color.as_deref(), &gp.0, scene.warnings);
        scene.w.open(
            "g",
            &[
                ("class", s("zenuml-group")),
                ("data-id", s(&g.id)),
                ("data-ast", s(&g.ast)),
            ],
        );
        let r = scene.paint.actor.radius;
        scene.w.leaf(
            "rect",
            &[
                ("class", s("zenuml-group-rect")),
                ("x", n(g.rect.x)),
                ("y", n(g.rect.y)),
                ("width", n(g.rect.width)),
                ("height", n(g.rect.height)),
                ("rx", n(r)),
                ("ry", n(r)),
                ("fill", s(&fill)),
                ("fill-opacity", n(0.35)),
                ("stroke", s(&gp.1)),
                ("stroke-width", n(1.25)),
            ],
        );
        if let Some(lb) = &g.label_box {
            scene.w.label(
                lb,
                g.rect.x + g.rect.width / 2.0,
                g.rect.y + scene.m.group_pad_top + lb.height / 2.0,
                &[
                    ("class", s("zenuml-group-label")),
                    ("data-id", s(&g.id)),
                    ("fill", s(&gp.2)),
                    ("font-weight", s("bold")),
                ],
            );
        }
        scene.w.close();
    }
    scene.w.close();
}

fn draw_lifelines(scene: &mut Scene<'_>, layout: &Layout) {
    if layout.participants.is_empty() {
        return;
    }
    scene.w.open("g", &[("class", s("zenuml-lifelines"))]);
    for p in &layout.participants {
        if p.bottom_y <= p.lifeline_top_y {
            continue;
        }
        scene.w.leaf(
            "line",
            &[
                ("class", s("zenuml-lifeline")),
                ("data-id", s(&p.id)),
                ("x1", n(p.centre_x)),
                ("y1", n(p.lifeline_top_y)),
                ("x2", n(p.centre_x)),
                ("y2", n(p.bottom_y)),
                ("stroke", s(&scene.paint.lifeline)),
                ("stroke-width", n(LIFELINE_STROKE)),
                ("stroke-dasharray", opt_str(&scene.paint.dash_lifeline)),
            ],
        );
    }
    scene.w.close();
}

/// An optional string as an attribute value.
pub(crate) fn opt_str(v: &Option<String>) -> Option<Value> {
    v.as_deref().and_then(s)
}

fn draw_activations(scene: &mut Scene<'_>, layout: &Layout) {
    if layout.activations.is_empty() {
        return;
    }
    scene.w.open("g", &[("class", s("zenuml-activations"))]);
    for act in &layout.activations {
        let class = format!("zenuml-activation zenuml-activation-{}", act.depth % 3);
        scene.w.leaf(
            "rect",
            &[
                ("class", Some(Value::Str(class))),
                ("data-id", s(&act.ast)),
                ("data-ast", s(&act.ast)),
                ("x", n(act.rect.x)),
                ("y", n(act.rect.y)),
                ("width", n(act.rect.width)),
                ("height", n(act.rect.height)),
                ("rx", n(2.0)),
                ("ry", n(2.0)),
                ("fill", s(&scene.paint.activation.fill)),
                ("stroke", s(&scene.paint.activation.stroke)),
                ("stroke-width", n(1.0)),
            ],
        );
    }
    scene.w.close();
}

/// A fragment's tab: a rectangle with its bottom-right corner cut.
fn draw_tab_polygon(scene: &mut Scene<'_>, r: Rect) {
    let cut = jsnum::min(jsnum::min(TAB_CUT, r.height), r.width / 2.0);
    let points = vec![
        r.x,
        r.y,
        r.x + r.width,
        r.y,
        r.x + r.width,
        r.y + r.height - cut,
        r.x + r.width - cut,
        r.y + r.height,
        r.x,
        r.y + r.height,
    ];
    scene.w.leaf(
        "polygon",
        &[
            ("class", s("zenuml-fragment-tab")),
            ("points", Some(Value::Points(points))),
            ("fill", s(&scene.paint.fragment.fill)),
            ("stroke", s(&scene.paint.fragment.border)),
            ("stroke-width", n(1.0)),
        ],
    );
}

fn draw_fragments(scene: &mut Scene<'_>, layout: &Layout) {
    if layout.fragments.is_empty() {
        return;
    }
    scene.w.open("g", &[("class", s("zenuml-fragments"))]);
    for f in &layout.fragments {
        draw_fragment(scene, f);
    }
    scene.w.close();
}

fn draw_fragment(scene: &mut Scene<'_>, f: &crate::layout::Fragment) {
    let class = format!("zenuml-fragment zenuml-fragment-{}", f.fragment);
    scene.w.open(
        "g",
        &[
            ("class", Some(Value::Str(class))),
            ("data-id", s(&f.ast)),
            ("data-ast", s(&f.ast)),
        ],
    );
    scene.w.leaf(
        "rect",
        &[
            ("class", s("zenuml-fragment-frame")),
            ("x", n(f.rect.x)),
            ("y", n(f.rect.y)),
            ("width", n(f.rect.width)),
            ("height", n(f.rect.height)),
            ("rx", n(3.0)),
            ("ry", n(3.0)),
            ("fill", s("none")),
            ("stroke", s(&scene.paint.fragment.border)),
            ("stroke-width", n(FRAME_STROKE)),
        ],
    );
    draw_tab_polygon(scene, f.tab_rect);
    scene.w.label(
        &f.tab_box,
        f.tab_rect.x + f.tab_rect.width / 2.0,
        f.tab_rect.y + f.tab_rect.height / 2.0,
        &[
            ("class", s("zenuml-fragment-tab-label")),
            ("data-id", s(&f.ast)),
            ("fill", s(&scene.paint.fragment.text)),
            ("font-weight", s("bold")),
        ],
    );
    if let Some(g) = &f.guard {
        scene.w.label(
            &g.label_box,
            g.x,
            g.y,
            &[
                ("class", s("zenuml-fragment-guard")),
                ("data-id", s(&f.ast)),
                ("fill", s(&scene.paint.fragment.text)),
            ],
        );
    }
    for sec in &f.sections {
        scene.w.open(
            "g",
            &[
                ("class", s("zenuml-fragment-section")),
                ("data-id", s(&sec.ast)),
                ("data-ast", s(&sec.ast)),
            ],
        );
        scene.w.leaf(
            "line",
            &[
                ("class", s("zenuml-fragment-divider")),
                ("x1", n(f.rect.x)),
                ("y1", n(sec.y)),
                ("x2", n(f.rect.x + f.rect.width)),
                ("y2", n(sec.y)),
                ("stroke", s(&scene.paint.fragment.border)),
                ("stroke-width", n(1.0)),
                ("stroke-dasharray", opt_str(&scene.paint.dash_section)),
            ],
        );
        if let Some(lb) = &sec.label_box {
            scene.w.label(
                lb,
                sec.label_x,
                sec.label_y,
                &[
                    ("class", s("zenuml-fragment-section-label")),
                    ("data-id", s(&sec.ast)),
                    ("fill", s(&scene.paint.fragment.text)),
                ],
            );
        }
        scene.w.close();
    }
    scene.w.close();
}

fn draw_refs(scene: &mut Scene<'_>, layout: &Layout) {
    if layout.refs.is_empty() {
        return;
    }
    scene.w.open("g", &[("class", s("zenuml-refs"))]);
    for r in &layout.refs {
        scene.w.open(
            "g",
            &[
                ("class", s("zenuml-ref")),
                ("data-id", s(&r.ast)),
                ("data-ast", s(&r.ast)),
            ],
        );
        scene.w.leaf(
            "rect",
            &[
                ("class", s("zenuml-ref-frame")),
                ("x", n(r.rect.x)),
                ("y", n(r.rect.y)),
                ("width", n(r.rect.width)),
                ("height", n(r.rect.height)),
                ("rx", n(3.0)),
                ("ry", n(3.0)),
                ("fill", s(&scene.paint.fragment.fill)),
                ("stroke", s(&scene.paint.fragment.border)),
                ("stroke-width", n(FRAME_STROKE)),
                ("filter", opt(scene.paint.shadow.as_ref())),
            ],
        );
        draw_tab_polygon(scene, r.tab_rect);
        scene.w.label(
            &r.tab_box,
            r.tab_rect.x + r.tab_rect.width / 2.0,
            r.tab_rect.y + r.tab_rect.height / 2.0,
            &[
                ("class", s("zenuml-ref-tab-label")),
                ("data-id", s(&r.ast)),
                ("fill", s(&scene.paint.fragment.text)),
                ("font-weight", s("bold")),
            ],
        );
        scene.w.label(
            &r.label_box,
            r.rect.x + r.rect.width / 2.0,
            r.rect.y + r.tab_rect.height + (r.rect.height - r.tab_rect.height) / 2.0,
            &[
                ("class", s("zenuml-ref-label")),
                ("data-id", s(&r.ast)),
                ("fill", s(&scene.paint.fragment.text)),
            ],
        );
        scene.w.close();
    }
    scene.w.close();
}

fn draw_dividers(scene: &mut Scene<'_>, layout: &Layout) {
    if layout.dividers.is_empty() {
        return;
    }
    scene.w.open("g", &[("class", s("zenuml-dividers"))]);
    for d in &layout.dividers {
        scene.w.open(
            "g",
            &[
                ("class", s("zenuml-divider")),
                ("data-id", s(&d.ast)),
                ("data-ast", s(&d.ast)),
            ],
        );
        scene.w.leaf(
            "line",
            &[
                ("class", s("zenuml-divider-line")),
                ("x1", n(d.x1)),
                ("y1", n(d.y)),
                ("x2", n(d.x2)),
                ("y2", n(d.y)),
                ("stroke", s(&scene.paint.divider.stroke)),
                ("stroke-width", n(1.5)),
            ],
        );
        let lr = d.label_rect;
        scene.w.leaf(
            "rect",
            &[
                ("class", s("zenuml-divider-box")),
                ("x", n(lr.x)),
                ("y", n(lr.y)),
                ("width", n(lr.width)),
                ("height", n(lr.height)),
                ("rx", n(4.0)),
                ("ry", n(4.0)),
                ("fill", s(&scene.paint.divider.fill)),
                ("stroke", s(&scene.paint.divider.stroke)),
                ("stroke-width", n(1.0)),
            ],
        );
        scene.w.label(
            &d.label_box,
            lr.x + lr.width / 2.0,
            lr.y + lr.height / 2.0,
            &[
                ("class", s("zenuml-divider-label")),
                ("data-id", s(&d.ast)),
                ("fill", s(&scene.paint.fragment.text)),
                ("font-weight", s("bold")),
            ],
        );
        scene.w.close();
    }
    scene.w.close();
}

fn draw_comments(scene: &mut Scene<'_>, layout: &Layout) {
    let Some((fill, stroke, text)) = scene.paint.note.clone() else {
        return;
    };
    if layout.comments.is_empty() {
        return;
    }
    scene.w.open("g", &[("class", s("zenuml-comments"))]);
    for c in &layout.comments {
        scene.w.open(
            "g",
            &[
                ("class", s("zenuml-comment")),
                ("data-id", s(&c.ast)),
                ("data-ast", s(&c.ast)),
            ],
        );
        let r: Rect = c.rect;
        scene.w.leaf(
            "rect",
            &[
                ("class", s("zenuml-comment-box")),
                ("x", n(r.x)),
                ("y", n(r.y)),
                ("width", n(r.width)),
                ("height", n(r.height)),
                ("rx", n(3.0)),
                ("ry", n(3.0)),
                ("fill", s(&fill)),
                ("stroke", s(&stroke)),
                ("stroke-width", n(1.0)),
                ("filter", opt(scene.paint.shadow.as_ref())),
            ],
        );
        scene.w.label(
            &c.label_box,
            r.x + r.width / 2.0,
            r.y + r.height / 2.0,
            &[
                ("class", s("zenuml-comment-text")),
                ("data-id", s(&c.ast)),
                ("fill", s(&text)),
            ],
        );
        scene.w.close();
    }
    scene.w.close();
}

fn draw_messages(scene: &mut Scene<'_>, layout: &Layout) {
    if layout.messages.is_empty() {
        return;
    }
    scene.w.open("g", &[("class", s("zenuml-messages"))]);
    for msg in &layout.messages {
        draw_message(scene, msg);
    }
    scene.w.close();
}

fn draw_participants(scene: &mut Scene<'_>, layout: &Layout) {
    if layout.participants.is_empty() {
        return;
    }
    scene.w.open("g", &[("class", s("zenuml-participants"))]);
    for p in &layout.participants {
        draw_participant(scene, p, layout.mirror_actors);
    }
    scene.w.close();
}

fn draw_participant(scene: &mut Scene<'_>, p: &Participant, mirror: bool) {
    let class = format!("zenuml-participant zenuml-participant-{}", p.kind);
    let data_ast = if p.is_implicit_starter {
        None
    } else {
        s(&p.ast)
    };
    scene.w.open(
        "g",
        &[
            ("class", Some(Value::Str(class))),
            ("data-id", s(&p.id)),
            ("data-ast", data_ast),
        ],
    );
    draw_participant_symbol(scene, p, p.top_y, "top");
    if mirror && !p.is_implicit_starter {
        draw_participant_symbol(scene, p, p.bottom_y, "bottom");
    }
    scene.w.close();
}

fn draw_title(scene: &mut Scene<'_>, layout: &Layout) {
    let (Some(t), Some(fill)) = (&layout.title, &scene.paint.title) else {
        return;
    };
    scene.w.label(
        &t.label_box,
        t.x,
        t.y,
        &[
            ("class", s("zenuml-title")),
            ("fill", s(fill)),
            ("font-weight", s("bold")),
        ],
    );
}

/// Writes the complete `<svg>` document of a laid-out ZenUML diagram.
pub(crate) fn render(
    model: &ZenumlModel,
    layout: &Layout,
    config: &ZenumlConfig,
    theme: &Theme,
    m: &Metrics,
    id: &str,
    warnings: &mut Vec<Diagnostic>,
) -> String {
    let paint = paints(theme, layout);
    // Read before the root style is written, so it declares its aliases.
    let font = theme.font();
    let mut w = SvgWriter::new();
    let b = layout.bounds;
    let title = js_trim(model.acc_title.as_deref().unwrap_or(""));
    let desc = js_trim(model.acc_descr.as_deref().unwrap_or(""));
    let width = jsnum::max(1.0, b.width.ceil());
    let height = jsnum::max(1.0, b.height.ceil());
    open_root_with(
        &mut w,
        &Root {
            class: "mermaid-zenuml",
            roledescription: "zenuml",
            view_box: [b.x, b.y, width, height],
            use_max_width: config.use_max_width(),
            id,
            title,
            desc,
            theme,
            font_family: &font,
            font_size: Some(&paint.font_size),
        },
        &[],
    );
    let mut scene = Scene {
        w: &mut w,
        paint: &paint,
        m,
        warnings,
    };
    draw_groups(&mut scene, layout);
    draw_lifelines(&mut scene, layout);
    draw_activations(&mut scene, layout);
    draw_fragments(&mut scene, layout);
    draw_refs(&mut scene, layout);
    draw_dividers(&mut scene, layout);
    draw_comments(&mut scene, layout);
    draw_messages(&mut scene, layout);
    draw_participants(&mut scene, layout);
    draw_title(&mut scene, layout);
    w.close();
    w.finish()
}
