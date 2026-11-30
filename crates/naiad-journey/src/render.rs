// Ported from @mermaid-js/diagram-journey 13.0.0-alpha.2, `src/render/render.ts` and
// `src/render/paint.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a laid-out journey: the legend, the section bands, the
//! tasks, the title and the activity arrow, in v12's paint order.

use std::collections::BTreeMap;

use naiad_core::preprocess::js_trim;
use naiad_core::svg::{Attrs, SvgWriter, Value, check_color, check_css_color};
use naiad_core::text::{Font, LabelBox};
use naiad_core::theme::Theme;
use naiad_core::{Diagnostic, Range, jsnum};
use serde_json::Value as Json;

use crate::config::JourneyConfig;
use crate::layout::{Dot, JourneyLayout, Mouth, Placed, SECTION_SLOTS, TaskBox, safe_family};
use crate::model::JourneyModel;

/// v12's `journey.actorColours` default, used while the config has none.
const V12_ACTOR_COLOURS: [&str; 6] = [
    "#8FBC8F", "#7CFC00", "#00FFFF", "#20B2AA", "#B0E0E6", "#FFFFE0",
];

/// A variable no theme spec gives a value resolves to this.
const UNSET: &str = "currentColor";

fn s(v: impl Into<String>) -> Value {
    Value::Str(v.into())
}

fn n(v: f64) -> Value {
    Value::Num(v)
}

fn fixed(c: &str) -> String {
    check_color(c).unwrap_or_default()
}

/// v12's fixed greys and black: constants in every theme.
struct FixedColors {
    box_: String,
    feature: String,
    face: String,
    dot: String,
}

impl FixedColors {
    fn new() -> Self {
        Self {
            box_: fixed("#666"),
            feature: fixed("#666"),
            face: fixed("#999"),
            dot: fixed("#000"),
        }
    }
}

struct Paint {
    text: String,
    fills: BTreeMap<usize, String>,
    section_colours: Vec<Option<String>>,
    actors: BTreeMap<usize, String>,
    face: String,
    title: String,
    task_font: Attrs,
    legend_font: Attrs,
    title_font: Attrs,
}

impl Paint {
    fn fill_of(&self, slot: usize) -> String {
        self.fills
            .get(&slot)
            .cloned()
            .unwrap_or_else(|| self.text.clone())
    }

    fn label_of(&self, band: Option<usize>) -> String {
        let c = &self.section_colours;
        band.filter(|_| !c.is_empty())
            .and_then(|b| c[b % c.len()].clone())
            .unwrap_or_else(|| self.text.clone())
    }

    fn actor_of(&self, slot: usize) -> String {
        self.actors
            .get(&slot)
            .cloned()
            .unwrap_or_else(|| self.text.clone())
    }
}

/// Font attributes for labels measured in `f`; empty where the root's font applies.
fn font_attrs(f: &Font, family: &str, size: f64) -> Attrs {
    Attrs::new()
        .with(
            "font-family",
            (f.family != family)
                .then(|| safe_family(&f.family))
                .flatten()
                .map(Value::Str),
        )
        .with("font-size", (f.size != size).then_some(n(f.size)))
        .with(
            "font-weight",
            (f.weight != 400).then(|| s(f.weight.to_string())),
        )
}

fn dropped(warnings: &mut Vec<Diagnostic>, key: &str, value: &Json) {
    let text = match value {
        Json::String(s) => s.clone(),
        Json::Number(n) => n.as_f64().map_or_else(|| n.to_string(), jsnum::to_string),
        Json::Bool(b) => b.to_string(),
        Json::Null => "null".to_owned(),
        Json::Array(a) => a
            .iter()
            .map(|v| match v {
                Json::Null => String::new(),
                Json::String(s) => s.clone(),
                v => v.to_string(),
            })
            .collect::<Vec<_>>()
            .join(","),
        Json::Object(_) => "[object Object]".to_owned(),
    };
    let units: Vec<u16> = text.encode_utf16().take(60).collect();
    let cut = String::from_utf16_lossy(&units);
    warnings.push(Diagnostic::warning(
        "STYLE_VALUE_DROPPED",
        format!(
            "Dropped journey.{key} value {}: it is not a CSS colour Mermaid allows",
            jsnum::json_string(&cut)
        ),
        Range::default(),
    ));
}

/// A config colour list, checked; empty when unset. A refused entry warns and is `None`, so
/// the entries after it keep their places (D690).
fn colour_list(
    raw: Option<&Vec<Json>>,
    key: &str,
    warnings: &mut Vec<Diagnostic>,
) -> Vec<Option<String>> {
    let Some(raw) = raw else {
        return Vec::new();
    };
    raw.iter()
        .map(|c| {
            let safe = c.as_str().and_then(check_css_color);
            if safe.is_none() {
                dropped(warnings, key, c);
            }
            safe
        })
        .collect()
}

/// The author's `actor<slot>`, when set; else the renderer uses `actorColours`.
fn author_actor(theme: &Theme, slot: usize) -> Option<String> {
    if slot > 5 {
        return None;
    }
    let name = format!("actor{slot}");
    if theme.value(&name) == UNSET {
        return None;
    }
    Some(theme.color(&name))
}

/// Every colour and font the body uses; parts the layout does not draw read nothing.
fn paints(
    theme: &Theme,
    config: &JourneyConfig,
    l: &JourneyLayout,
    warnings: &mut Vec<Diagnostic>,
) -> Paint {
    let text = theme.color("textColor");
    let mut fills = BTreeMap::new();
    for slot in l
        .bands
        .iter()
        .map(|b| b.slot)
        .chain(l.tasks.iter().map(|t| t.slot))
    {
        fills
            .entry(slot)
            .or_insert_with(|| theme.color(&format!("fillType{}", slot % SECTION_SLOTS)));
    }
    let section_colours = colour_list(config.section_colours.as_ref(), "sectionColours", warnings);
    let configured = colour_list(config.actor_colours.as_ref(), "actorColours", warnings);
    let actor_colour = |slot: usize| {
        (!configured.is_empty())
            .then(|| configured[slot % configured.len()].clone())
            .flatten()
            .unwrap_or_else(|| fixed(V12_ACTOR_COLOURS[slot % V12_ACTOR_COLOURS.len()]))
    };
    let mut actors = BTreeMap::new();
    let dots = l
        .legend
        .iter()
        .map(|e| &e.dot)
        .chain(l.tasks.iter().flat_map(|t| t.dots.iter()));
    for dot in dots {
        actors.entry(dot.slot).or_insert_with(|| {
            author_actor(theme, dot.slot).unwrap_or_else(|| actor_colour(dot.slot))
        });
    }
    let mut title = text.clone();
    if l.title.is_some()
        && let Some(tc) = &config.title_color
        && !js_trim(tc).is_empty()
    {
        match check_css_color(tc) {
            Some(safe) => title = safe,
            None => dropped(warnings, "titleColor", &Json::String(tc.clone())),
        }
    }
    let face = if l.tasks.is_empty() {
        text.clone()
    } else {
        theme.color("faceColor")
    };
    let family = theme.value("fontFamily");
    let size = theme.number("fontSize");
    let f = &l.fonts;
    Paint {
        text,
        fills,
        section_colours,
        actors,
        face,
        title,
        task_font: font_attrs(&f.task, &family, size),
        legend_font: font_attrs(&f.legend, &family, size),
        title_font: font_attrs(&f.title, &family, size),
    }
}

/// How a render runs.
pub struct RenderContext<'a> {
    /// The theme the styles come from.
    pub theme: &'a Theme,
    /// The `journey` config section.
    pub config: &'a JourneyConfig,
    /// The SVG element's id, which scopes the styles.
    pub id: &'a str,
}

struct Scene<'b> {
    w: SvgWriter,
    layout: &'b JourneyLayout,
    model: &'b JourneyModel,
    paint: Paint,
    fixed: FixedColors,
}

/// Writes the whole `<svg>` document for a laid-out journey; colour warnings go to `warnings`.
pub fn render_journey(
    model: &JourneyModel,
    layout: &JourneyLayout,
    ctx: &RenderContext<'_>,
    warnings: &mut Vec<Diagnostic>,
) -> String {
    let paint = paints(ctx.theme, ctx.config, layout, warnings);
    let mut sc = Scene {
        w: SvgWriter::new(),
        layout,
        model,
        paint,
        fixed: FixedColors::new(),
    };
    open_root(&mut sc, ctx);
    if !layout.legend.is_empty() {
        draw_legend(&mut sc);
    }
    draw_sections(&mut sc);
    if !layout.tasks.is_empty() {
        draw_tasks(&mut sc);
    }
    if let Some(t) = &layout.title {
        draw_title(&mut sc, t);
    }
    draw_activity(&mut sc);
    sc.w.close();
    sc.w.finish()
}

fn centre(p: &Placed) -> (f64, f64) {
    (
        p.rect.x + p.rect.width / 2.0,
        p.rect.y + p.rect.height / 2.0,
    )
}

/// Lines start at the label's left edge (v12 drew the legend and title `text-anchor: start`).
fn left_aligned(text: &LabelBox) -> LabelBox {
    let mut t = text.clone();
    t.left = true;
    t
}

fn open_root(sc: &mut Scene<'_>, ctx: &RenderContext<'_>) {
    let b = sc.layout.bounds;
    let width = b.width.ceil().max(1.0);
    let height = b.height.ceil().max(1.0);
    let font = ctx.theme.font();
    let font_size = ctx.theme.length("fontSize");
    naiad_core::svg::open_root(
        &mut sc.w,
        &naiad_core::svg::Root {
            class: "mermaid-journey",
            roledescription: "journey",
            view_box: [b.x, b.y, width, height],
            use_max_width: ctx.config.use_max_width,
            id: ctx.id,
            title: js_trim(&sc.model.acc_title),
            desc: js_trim(&sc.model.acc_descr),
            theme: ctx.theme,
            font_family: &font,
            font_size: Some(&font_size),
        },
    );
}

fn draw_legend(sc: &mut Scene<'_>) {
    let head = Attrs::new()
        .with("class", s("legend-entries"))
        .spread(&sc.paint.legend_font);
    sc.w.open("g", &head);
    for e in &sc.layout.legend {
        let id = format!("a:{}", e.actor);
        sc.w.open(
            "g",
            &Attrs::new()
                .with("class", s("legend-entry"))
                .with("data-id", s(id.clone())),
        );
        dot_attrs(sc, &e.dot, None, |w, a| w.leaf("circle", a));
        let (cx, cy) = centre(&e.label);
        sc.w.label(
            &left_aligned(&e.label.text),
            cx,
            cy,
            &Attrs::new()
                .with("class", s("legend"))
                .with("data-id", s(id))
                .with("fill", s(sc.paint.text.clone())),
        );
        sc.w.close();
    }
    sc.w.close();
}

/// A dot's circle, written by `write`; `ast` adds the task dot's ids.
fn dot_attrs(
    sc: &mut Scene<'_>,
    d: &Dot,
    ast: Option<Option<&str>>,
    write: impl FnOnce(&mut SvgWriter, &Attrs),
) {
    let mut a = Attrs::new().with("class", s(format!("actor-{}", d.slot)));
    if let Some(ast) = ast {
        a = a
            .with("data-id", s(format!("a:{}", d.actor)))
            .with("data-ast", ast.map(s));
    }
    let a = a
        .with("cx", n(d.circle.cx))
        .with("cy", n(d.circle.cy))
        .with("r", n(d.circle.r))
        .with("fill", s(sc.paint.actor_of(d.slot)))
        .with("stroke", s(sc.fixed.dot.clone()))
        .with("stroke-width", n(sc.layout.m.dot_stroke));
    write(&mut sc.w, &a);
}

/// The section bands, then one empty group for each section line no band opened.
fn draw_sections(sc: &mut Scene<'_>) {
    let layout = sc.layout;
    let banded: std::collections::BTreeSet<usize> =
        layout.bands.iter().filter_map(|b| b.section).collect();
    let empty: Vec<&str> = sc
        .model
        .sections
        .iter()
        .enumerate()
        .filter(|(i, _)| !banded.contains(i))
        .map(|(_, s)| s.ast.as_str())
        .collect();
    if layout.bands.is_empty() && empty.is_empty() {
        return;
    }
    let head = Attrs::new()
        .with("class", s("sections"))
        .spread(&sc.paint.task_font);
    sc.w.open("g", &head);
    let m = layout.m;
    for (index, b) in layout.bands.iter().enumerate() {
        let ast = b.section.map(|_| s(b.ast.clone()));
        sc.w.open(
            "g",
            &Attrs::new()
                .with(
                    "class",
                    s(format!("journey-section section-type-{}", b.slot)),
                )
                .with("data-id", s(b.ast.clone()))
                .with("data-ast", ast),
        );
        sc.w.leaf(
            "rect",
            &Attrs::new()
                .with("x", n(b.rect.x))
                .with("y", n(b.rect.y))
                .with("width", n(b.rect.width))
                .with("height", n(b.rect.height))
                .with("rx", n(m.corner_radius))
                .with("ry", n(m.corner_radius))
                .with("fill", s(sc.paint.fill_of(b.slot)))
                .with("stroke", s(sc.fixed.box_.clone()))
                .with("stroke-width", n(m.box_stroke)),
        );
        if let Some(label) = &b.label {
            let fill = sc.paint.label_of(Some(index));
            draw_name(&mut sc.w, label, &b.ast, "section-label", fill);
        }
        sc.w.close();
    }
    for ast in empty {
        sc.w.leaf(
            "g",
            &Attrs::new()
                .with("class", s("journey-section empty"))
                .with("data-id", s(ast))
                .with("data-ast", s(ast)),
        );
    }
    sc.w.close();
}

fn draw_name(w: &mut SvgWriter, label: &Placed, id: &str, cls: &str, fill: String) {
    let (cx, cy) = centre(label);
    w.label(
        &label.text,
        cx,
        cy,
        &Attrs::new()
            .with("class", s(cls))
            .with("data-id", s(id))
            .with("fill", s(fill)),
    );
}

/// A measured label as plain text, its lines joined with a space.
fn plain_text(label: &LabelBox) -> String {
    label
        .lines
        .iter()
        .map(|line| line.iter().map(|r| r.text.as_str()).collect::<String>())
        .collect::<Vec<_>>()
        .join(" ")
}

fn draw_tasks(sc: &mut Scene<'_>) {
    let layout = sc.layout;
    let names: BTreeMap<&str, String> = layout
        .legend
        .iter()
        .map(|e| (e.actor.as_str(), plain_text(&e.label.text)))
        .collect();
    let head = Attrs::new()
        .with("class", s("tasks"))
        .spread(&sc.paint.task_font);
    sc.w.open("g", &head);
    for t in &layout.tasks {
        draw_task(sc, t, &names);
    }
    sc.w.close();
}

fn draw_task(sc: &mut Scene<'_>, t: &TaskBox, names: &BTreeMap<&str, String>) {
    let m = sc.layout.m;
    sc.w.open(
        "g",
        &Attrs::new()
            .with("class", s(format!("task task-type-{}", t.slot)))
            .with("data-id", s(t.ast.clone()))
            .with("data-ast", s(t.ast.clone())),
    );
    let (x, y1, y2) = t.line;
    sc.w.leaf(
        "line",
        &Attrs::new()
            .with("class", s("task-line"))
            .with("x1", n(x))
            .with("y1", n(y1))
            .with("x2", n(x))
            .with("y2", n(y2))
            .with("stroke", s(sc.paint.text.clone()))
            .with("stroke-width", n(m.task_line_stroke))
            .with(
                "stroke-dasharray",
                s(format!(
                    "{} {}",
                    jsnum::to_string(m.task_dash),
                    jsnum::to_string(m.task_gap)
                )),
            ),
    );
    draw_face(sc, t);
    sc.w.leaf(
        "rect",
        &Attrs::new()
            .with("x", n(t.rect.x))
            .with("y", n(t.rect.y))
            .with("width", n(t.rect.width))
            .with("height", n(t.rect.height))
            .with("rx", n(m.corner_radius))
            .with("ry", n(m.corner_radius))
            .with("fill", s(sc.paint.fill_of(t.slot)))
            .with("stroke", s(sc.fixed.box_.clone()))
            .with("stroke-width", n(m.box_stroke)),
    );
    for d in &t.dots {
        let title = names
            .get(d.actor.as_str())
            .cloned()
            .unwrap_or_else(|| d.actor.clone());
        dot_attrs(sc, d, Some(d.ast.as_deref()), |w, a| {
            w.open("circle", a);
            w.open("title", &[]);
            w.text(&title);
            w.close();
            w.close();
        });
    }
    if let Some(label) = &t.label {
        let fill = sc.paint.label_of(t.band);
        draw_name(&mut sc.w, label, &t.ast, "task-label", fill);
    }
    sc.w.close();
}

fn draw_face(sc: &mut Scene<'_>, t: &TaskBox) {
    let m = sc.layout.m;
    let face = &t.face;
    sc.w.leaf(
        "circle",
        &Attrs::new()
            .with("class", s("face"))
            .with("cx", n(face.circle.cx))
            .with("cy", n(face.circle.cy))
            .with("r", n(face.circle.r))
            .with("fill", s(sc.paint.face.clone()))
            .with("stroke", s(sc.fixed.face.clone()))
            .with("stroke-width", n(m.face_stroke)),
    );
    for eye in &face.eyes {
        sc.w.leaf(
            "circle",
            &Attrs::new()
                .with("class", s("eye"))
                .with("cx", n(eye.cx))
                .with("cy", n(eye.cy))
                .with("r", n(eye.r))
                .with("fill", s(sc.fixed.feature.clone()))
                .with("stroke", s(sc.fixed.feature.clone()))
                .with("stroke-width", n(m.eye_stroke)),
        );
    }
    let fill = if face.mouth == Mouth::Flat {
        "none".to_owned()
    } else {
        sc.fixed.feature.clone()
    };
    sc.w.leaf(
        "path",
        &Attrs::new()
            .with("class", s(format!("mouth mouth-{}", face.mouth.name())))
            .with("d", s(face.mouth_path.clone()))
            .with("fill", s(fill))
            .with("stroke", s(sc.fixed.feature.clone()))
            .with("stroke-width", n(m.mouth_stroke)),
    );
}

fn draw_title(sc: &mut Scene<'_>, title: &Placed) {
    let (cx, cy) = centre(title);
    let attrs = Attrs::new()
        .with("class", s("journey-title"))
        .with("fill", s(sc.paint.title.clone()))
        .spread(&sc.paint.title_font);
    sc.w.label(&left_aligned(&title.text), cx, cy, &attrs);
}

fn draw_activity(sc: &mut Scene<'_>) {
    let a = &sc.layout.activity;
    sc.w.open("g", &Attrs::new().with("class", s("activity")));
    sc.w.leaf(
        "line",
        &Attrs::new()
            .with("class", s("activity-line"))
            .with("x1", n(a.x1))
            .with("y1", n(a.y))
            .with("x2", n(a.x2))
            .with("y2", n(a.y))
            .with("stroke", s(sc.paint.text.clone()))
            .with("stroke-width", n(a.stroke_width)),
    );
    sc.w.leaf(
        "path",
        &Attrs::new()
            .with("class", s("arrowhead"))
            .with("d", s(a.head.clone()))
            .with("fill", s(sc.paint.text.clone())),
    );
    sc.w.close();
}
