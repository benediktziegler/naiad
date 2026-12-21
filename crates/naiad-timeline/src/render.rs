// Ported from @mermaid-js/diagram-timeline 13.0.0, `src/render/render.ts` and
// `src/render/paint.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a laid-out timeline: the axis (TD), the section boxes, each
//! period with its connectors and events, the title, then the axis (LR).

use std::collections::{HashMap, HashSet};

use naiad_core::preprocess::js_trim;
use naiad_core::svg::{Attrs, PathBuilder, SvgWriter, Value, check_color, check_css_color};
use naiad_core::text::font_size_px;
use naiad_core::theme::Theme;
use naiad_core::{Diagnostic, Range};

/// Red, green and blue (0–255) and alpha (0–1).
type Rgba = [f64; 4];

use crate::config::TimelineConfig;
use crate::layout::{
    Connector, Line, NodeBox, TITLE_FONT_SIZE, TITLE_FONT_WEIGHT, TimelineLayout, box_strokes,
    scale_colors, weight_of,
};
use crate::model::{Direction, TimelineModel};

/// v12's colour classes per palette.
pub const PALETTE_SLOTS: usize = 12;

/// Warning: author-set `cScaleInv<n>` theme variables on a theme whose timeline draws no bottom
/// rule (`timelineScaleColors: false`, i.e. the indigo and outlined families). Author `cScale<n>`
/// and `cScaleLabel<n>` overrides apply in every theme, and `cScaleInv<n>` applies in every theme
/// that draws a bottom rule (D766, D949, #1326, #9377).
pub const TIMELINE_PALETTE_IGNORED: &str = "TIMELINE_PALETTE_IGNORED";

const SCALE_PALETTES: [&str; 3] = ["cScale", "cScaleInv", "cScaleLabel"];

/// The `cScale` palettes the paint does not read (D766, D949): only `cScaleInv`, and only on a
/// theme that draws no bottom rule.
fn unread_palettes(theme: &Theme) -> &'static [&'static str] {
    if scale_colors(theme) {
        &[]
    } else {
        &["cScaleInv"]
    }
}

/// An author's numbered `cScale` entry (`cScaleLabel3`), as core reads one (no leading zero):
/// its palette and slot. `^(cScale(?:Inv|Label)?)(0|[1-9]\d?)$`.
fn scale_slot(key: &str) -> Option<(&str, usize)> {
    let digits = key.find(|c: char| c.is_ascii_digit())?;
    let (palette, slot) = key.split_at(digits);
    if !SCALE_PALETTES.contains(&palette) {
        return None;
    }
    let ok = match slot.as_bytes() {
        [b'0'] => true,
        [a] | [a, _] => (b'1'..=b'9').contains(a) && slot.bytes().all(|c| c.is_ascii_digit()),
        _ => false,
    };
    ok.then(|| (palette, slot.parse().unwrap_or(usize::MAX)))
}

/// One `TIMELINE_PALETTE_IGNORED` warning per render naming any author `cScaleInv<n>` on a theme
/// whose timeline draws no bottom rule (D766, D949). `Theme` resolves an author's value but does
/// not say whose a value is, so this reads the author's colours (`themeVariables` holding a colour
/// the theme accepts, as venn does). A slot past the palette is not counted.
pub fn unread_palettes_warning(
    theme: &Theme,
    variables: Option<&serde_json::Map<String, serde_json::Value>>,
) -> Option<Diagnostic> {
    let unread = unread_palettes(theme);
    if unread.is_empty() {
        return None;
    }
    let keys: Vec<&str> = variables?
        .iter()
        .filter(|(_, v)| v.as_str().is_some_and(|v| check_css_color(v).is_some()))
        .map(|(k, _)| k.as_str())
        .filter(|k| scale_slot(k).is_some_and(|(p, n)| unread.contains(&p) && n < PALETTE_SLOTS))
        .collect();
    if keys.is_empty() {
        return None;
    }
    let them = if keys.len() == 1 { "it" } else { "them" };
    Some(Diagnostic::warning(
        TIMELINE_PALETTE_IGNORED,
        format!(
            "The active theme's timeline draws no bottom rule, so it ignores {}. \
             Set theme: classic to use {them}.",
            keys.join(", ")
        ),
        Range::default(),
    ))
}

/// The most entries an author's palette list may hold (D949).
const MAX_PALETTE: usize = 64;

/// Splits on top-level commas (outside parentheses), trims the parts and drops empty ones;
/// `None` on unbalanced parentheses (core's `splitTopLevel(raw, 'comma')`).
fn split_palette(raw: &str) -> Option<Vec<String>> {
    fn push(out: &mut Vec<String>, item: &str) {
        let item = item.trim();
        if !item.is_empty() {
            out.push(item.to_owned());
        }
    }
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut start = 0;
    for (i, ch) in raw.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.checked_sub(1)?,
            ',' if depth == 0 => {
                push(&mut out, &raw[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    if depth != 0 {
        return None;
    }
    push(&mut out, &raw[start..]);
    Some(out)
}

/// Whether `variables[name]` is a non-empty valid whole-list palette override (D949).
fn has_authored_list(
    variables: Option<&serde_json::Map<String, serde_json::Value>>,
    name: &str,
) -> bool {
    let Some(raw) = variables.and_then(|v| v.get(name)) else {
        return false;
    };
    let items: Option<Vec<String>> = match raw {
        serde_json::Value::Array(a) => a.iter().map(|v| v.as_str().map(str::to_owned)).collect(),
        serde_json::Value::String(s) => split_palette(s),
        _ => None,
    };
    items.is_some_and(|items| {
        !items.is_empty()
            && items.len() <= MAX_PALETTE
            && items.iter().all(|item| check_css_color(item).is_some())
    })
}

/// The author's `cScale`, `cScaleLabel` and `cScaleInv` overrides, read as upstream's
/// `scaleOverrides`: a whole list or a numbered entry (`cScale3`) that the theme's palette
/// holds (D949).
struct Overrides<'t> {
    theme: &'t Theme,
    variables: Option<&'t serde_json::Map<String, serde_json::Value>>,
    /// The `themeVariables` names whose value is a colour the theme accepts.
    authored: HashSet<String>,
}

impl Overrides<'_> {
    fn has(&self, name: &str, slot: usize) -> bool {
        !self.theme.palette(name).is_empty()
            && (has_authored_list(self.variables, name)
                || self
                    .authored
                    .contains(&format!("{name}{}", slot % PALETTE_SLOTS)))
    }

    fn color(&self, name: &str, slot: usize, bright: bool) -> Option<String> {
        if !self.has(name, slot) {
            return None;
        }
        let list = self.theme.palette(name);
        let i = (slot % PALETTE_SLOTS) % list.len();
        Some(if bright {
            brighter(&list[i], self.theme.palette_rgba(name)[i])
        } else {
            list[i].clone()
        })
    }
}

fn scale_overrides<'t>(
    theme: &'t Theme,
    variables: Option<&'t serde_json::Map<String, serde_json::Value>>,
) -> Overrides<'t> {
    let authored = variables
        .into_iter()
        .flatten()
        .filter(|(_, v)| v.as_str().is_some_and(|v| check_css_color(v).is_some()))
        .map(|(k, _)| k.clone())
        .collect();
    Overrides {
        theme,
        variables,
        authored,
    }
}

/// v12 `.eventWrapper { filter: brightness(120%) }`, computed into the colours.
const EVENT_BRIGHTNESS: f64 = 1.2;
/// v12 `svgDraw.js`: an event's label starts half its padding below the top, plus a shift.
const EVENT_OFFSET_SHARE: f64 = 0.5;
/// v12's connectors: `stroke-dasharray: 5,5`.
const DASH: &str = "5, 5";
/// v12 `svgDraw.js`: a label's first line is centred `1em` below its offset.
const FIRST_LINE_EM: f64 = 1.0;

fn s(v: impl Into<String>) -> Value {
    Value::Str(v.into())
}

fn n(v: f64) -> Value {
    Value::Num(v)
}

/// `Math.round(clamp(n, 0, 255))` as two hex digits.
fn byte(v: f64) -> String {
    let r = (v.clamp(0.0, 255.0) + 0.5).floor();
    format!("{:02x}", r as u8)
}

/// `rgba` at 120% brightness, as CSS `brightness()` computes it in sRGB, written as hex; `c`
/// when the colour's channels are unknown.
fn brighter(c: &str, rgba: Option<Rgba>) -> String {
    let Some(rgba) = rgba else {
        return c.to_owned();
    };
    let up = |v: f64| byte((v.clamp(0.0, 255.0) + 0.5).floor() * EVENT_BRIGHTNESS);
    let alpha = if rgba[3] >= 1.0 {
        String::new()
    } else {
        byte(rgba[3] * 255.0)
    };
    let alpha = if alpha == "ff" { String::new() } else { alpha };
    let hex = format!("#{}{}{}{alpha}", up(rgba[0]), up(rgba[1]), up(rgba[2]));
    check_color(&hex).unwrap_or_else(|| c.to_owned())
}

/// Whether boxes are "tint and outline" (`timelineTintedBoxes`, D909): only where they do not
/// take the `cScale` palettes, the theme colours per item and no gradient outlines them.
fn tinted(theme: &Theme) -> bool {
    theme.value("timelineTintedBoxes") == "true"
        && !theme.gradient()
        && !theme.palette("borderColorArray").is_empty()
}

/// One box's paint.
struct BoxPaint {
    fill: String,
    stroke: Option<String>,
    stroke_width: Option<Value>,
    text: String,
    rule: Option<(String, f64)>,
    color_id: Option<String>,
}

struct Paint<'t> {
    theme: &'t Theme,
    overrides: Overrides<'t>,
    scale: bool,
    gradient: bool,
    live: bool,
    outline: Option<String>,
    stroke_width: Option<String>,
    rule_width: f64,
    line: String,
    title: String,
    radius: f64,
    shift: f64,
    shadow: Option<String>,
    label_weight: Option<String>,
    /// "Tint and outline" boxes (D909): each slot reads its own fill and outline variables.
    tinted: bool,
    /// The number of border palette entries the tinted slots wrap at.
    tint_count: usize,
}

impl Paint<'_> {
    fn named(&self, name: &str, bright: bool) -> String {
        let r = self.theme.color(name);
        if bright && !self.live {
            brighter(&r, self.theme.rgba(name))
        } else {
            r
        }
    }

    /// Under `auto` a palette entry is literal, from the light theme, so text and rules drawn
    /// on it come from that same resolver; on a live fill they stay live.
    fn on(&self, literal: bool, name: &str, bright: bool) -> String {
        if !self.live || !literal {
            return self.named(name, bright);
        }
        let Some(c) = check_color(&self.theme.value(name)) else {
            return self.named(name, bright);
        };
        if bright {
            brighter(&c, self.theme.rgba(name))
        } else {
            c
        }
    }

    /// Slots wrap at v12's 12 classes first, then at a shorter palette.
    fn slotted(&self, name: &str, slot: usize, bright: bool) -> Option<String> {
        let list = self.theme.palette(name);
        if list.is_empty() {
            return None;
        }
        let i = (slot % PALETTE_SLOTS) % list.len();
        Some(if bright {
            brighter(&list[i], self.theme.palette_rgba(name)[i])
        } else {
            list[i].clone()
        })
    }

    fn paint_of(&self, slot: usize, bright: bool) -> BoxPaint {
        if self.tinted {
            // An event is painted as its period, and nothing is brightened. An author's `cScale`
            // / `cScaleLabel` override by slot replaces the period's colours (D949).
            let b = (slot % PALETTE_SLOTS) % self.tint_count;
            let custom_fill = self.overrides.color("cScale", slot, false);
            let custom_label = self.overrides.color("cScaleLabel", slot, false);
            let text = custom_label.unwrap_or_else(|| {
                if custom_fill.is_some() {
                    self.on(true, "textColor", false)
                } else {
                    self.named("textColor", false)
                }
            });
            return BoxPaint {
                fill: custom_fill
                    .clone()
                    .unwrap_or_else(|| self.named(&format!("timelineSlotFill{b}"), false)),
                stroke: Some(
                    custom_fill
                        .unwrap_or_else(|| self.named(&format!("timelineSlotBorder{b}"), false)),
                ),
                stroke_width: self.stroke_width.clone().map(Value::Str),
                text,
                rule: None,
                color_id: Some(format!("color-{b}")),
            };
        }
        if self.scale {
            let tint = if self.gradient {
                self.overrides.color("cScale", slot, bright)
            } else {
                self.slotted("cScale", slot, bright)
            };
            let lit = tint.is_some();
            let rule = if self.gradient {
                self.overrides
                    .color("cScaleInv", slot, bright)
                    .unwrap_or_else(|| self.named("nodeBorder", bright))
            } else {
                self.slotted("cScaleInv", slot, bright)
                    .unwrap_or_else(|| self.on(lit, "nodeBorder", bright))
            };
            return BoxPaint {
                text: self
                    .slotted("cScaleLabel", slot, bright)
                    .unwrap_or_else(|| self.on(lit, "nodeBorder", bright)),
                fill: tint.unwrap_or_else(|| self.named("mainBkg", bright)),
                stroke: self.outline.clone(),
                stroke_width: self.gradient.then(|| n(box_strokes(self.theme).outline)),
                rule: Some((rule, self.rule_width)),
                color_id: None,
            };
        }
        let border = self.theme.palette("borderColorArray");
        let solid = !self.theme.palette("bkgColorArray").is_empty();
        let custom = self.overrides.color("cScale", slot, bright);
        let tint = custom
            .clone()
            .or_else(|| self.slotted("borderColorArray", slot, bright));
        let solid_fill = custom.or_else(|| if solid { tint.clone() } else { None });
        BoxPaint {
            fill: solid_fill
                .clone()
                .unwrap_or_else(|| self.named("mainBkg", bright)),
            stroke: Some(tint.unwrap_or_else(|| {
                if self.gradient {
                    self.outline.clone().unwrap_or_default()
                } else {
                    self.named("nodeBorder", bright)
                }
            })),
            stroke_width: self.stroke_width.clone().map(Value::Str),
            text: self
                .overrides
                .color("cScaleLabel", slot, bright)
                .unwrap_or_else(|| self.on(solid_fill.is_some(), "nodeBorder", bright)),
            rule: None,
            color_id: (!border.is_empty())
                .then(|| format!("color-{}", (slot % PALETTE_SLOTS) % border.len())),
        }
    }
}

/// Every theme variable the drawing reads, in upstream's order, before the root is written.
/// `slots` lists the palette slot of every box drawn, so a tinted render declares only the
/// fills and outlines it uses.
fn paints<'t>(
    theme: &'t Theme,
    variables: Option<&'t serde_json::Map<String, serde_json::Value>>,
    titled: bool,
    slots: &[usize],
) -> Paint<'t> {
    let gradient = theme.gradient();
    let widths = box_strokes(theme);
    let weight = weight_of(&theme.value("fontWeight"));
    let label_weight = (weight != 400).then(|| weight.to_string());
    let scale = scale_colors(theme);
    let tints = !scale && tinted(theme);
    let mut p = Paint {
        theme,
        overrides: scale_overrides(theme, variables),
        scale,
        gradient,
        live: theme.auto_declarations().is_some(),
        outline: None,
        stroke_width: None,
        rule_width: widths.rule,
        line: String::new(),
        title: String::new(),
        radius: 0.0,
        shift: 0.0,
        shadow: None,
        label_weight,
        tinted: tints,
        tint_count: theme.palette("borderColorArray").len(),
    };
    if scale {
        let fill = theme.palette("cScale");
        let inv = theme.palette("cScaleInv");
        let text = theme.palette("cScaleLabel");
        // v12 repeats `.lineWrapper line` once per slot, so the last slot's colour wins.
        p.line = p
            .slotted("cScaleLabel", PALETTE_SLOTS - 1, false)
            .unwrap_or_else(|| p.named("nodeBorder", false));
        if gradient || fill.is_empty() {
            p.named("mainBkg", false);
        }
        if gradient || inv.is_empty() || text.is_empty() {
            p.named("nodeBorder", false);
        }
        p.outline = gradient.then(|| theme.outline("nodeBorder"));
    } else if tints {
        // D909, tint and outline: the line and text read the theme's own colours.
        p.line = p.named("lineColor", false);
        p.shadow = (theme.value("dropShadow") != "none").then(|| theme.filter("dropShadow"));
        p.stroke_width = Some(theme.length("strokeWidth"));
        p.named("textColor", false);
        // The slots in use, read now so the root declares them.
        for &slot in slots {
            p.paint_of(slot, false);
        }
    } else {
        let border = theme.palette("borderColorArray");
        let solid = !theme.palette("bkgColorArray").is_empty();
        p.line = p.named("nodeBorder", false);
        p.shadow = (theme.value("dropShadow") != "none").then(|| theme.filter("dropShadow"));
        p.outline = Some(theme.outline("nodeBorder"));
        p.stroke_width = Some(theme.length("strokeWidth"));
        if !solid || border.is_empty() {
            p.named("mainBkg", false);
        }
    }
    p.radius = theme.number("timelineRadius");
    p.shift = theme.number("timelineEventLabelShift");
    p.title = if titled {
        theme.color("textColor")
    } else {
        "none".into()
    };
    p
}

/// How a render runs.
pub struct RenderContext<'a> {
    /// The theme the styles come from.
    pub theme: &'a Theme,
    /// The `timeline` config section.
    pub config: &'a TimelineConfig,
    /// The SVG element's id, which scopes the styles.
    pub id: &'a str,
    /// The author's `themeVariables`, which the `cScale` overrides read (D949).
    pub variables: Option<&'a serde_json::Map<String, serde_json::Value>>,
}

struct Scene<'b> {
    w: SvgWriter,
    layout: &'b TimelineLayout,
    paint: Paint<'b>,
    font_size: f64,
}

/// Writes the whole `<svg>` document for a laid-out timeline.
pub fn render_timeline(
    model: &TimelineModel,
    layout: &TimelineLayout,
    ctx: &RenderContext<'_>,
) -> String {
    let slots: Vec<usize> = layout
        .sections
        .iter()
        .map(|s| s.node.slot)
        .chain(
            layout
                .periods
                .iter()
                .flat_map(|p| std::iter::once(p.node.slot).chain(p.events.iter().map(|e| e.slot))),
        )
        .collect();
    let paint = paints(ctx.theme, ctx.variables, layout.title.is_some(), &slots);
    let mut sc = Scene {
        w: SvgWriter::new(),
        layout,
        paint,
        font_size: ctx.theme.number("fontSize"),
    };
    open_root(&mut sc, ctx, model);
    if layout.direction == Direction::TD {
        draw_axis(&mut sc);
    }
    for sec in &layout.sections {
        let paint = sc.paint.paint_of(sec.node.slot, false);
        let offset = sc
            .paint
            .theme
            .padding("timelineLabelOffset", sec.node.padding);
        draw_node(&mut sc, &sec.node, &paint, offset, Some(&sec.node.ast));
    }
    draw_periods(&mut sc);
    draw_title(&mut sc);
    if layout.direction == Direction::LR {
        draw_axis(&mut sc);
    }
    sc.w.close();
    sc.w.finish()
}

fn open_root(sc: &mut Scene<'_>, ctx: &RenderContext<'_>, model: &TimelineModel) {
    let b = sc.layout.bounds;
    let font = ctx.theme.font();
    let font_size = ctx.theme.length("fontSize");
    naiad_core::svg::open_root(
        &mut sc.w,
        &naiad_core::svg::Root {
            class: "mermaid-timeline",
            roledescription: "timeline",
            view_box: [b.x, b.y, b.width.ceil().max(1.0), b.height.ceil().max(1.0)],
            use_max_width: ctx.config.use_max_width,
            id: ctx.id,
            title: js_trim(&model.acc_title),
            desc: js_trim(&model.acc_descr),
            theme: ctx.theme,
            font_family: &font,
            font_size: Some(&font_size),
        },
    );
}

/// v12's class for slot `slot`: `section-<slot mod 12 − 1>`, so slot 0 is `section--1`.
fn section_class(slot: usize) -> i64 {
    (slot % PALETTE_SLOTS) as i64 - 1
}

/// One box (v12 `drawNode`): the background path, the rule under it where the theme draws
/// one, and the label `offset` below its top.
fn draw_node(sc: &mut Scene<'_>, b: &NodeBox, paint: &BoxPaint, offset: f64, ast: Option<&str>) {
    let k = section_class(b.slot);
    sc.w.open(
        "g",
        &Attrs::new()
            .with("class", s(format!("timeline-node section-{k}")))
            .with("data-id", s(b.ast.clone()))
            .with("data-ast", ast.map(s))
            .with("data-color-id", paint.color_id.clone().map(Value::Str)),
    );
    let shadow = paint.stroke.as_ref().and(sc.paint.shadow.clone());
    sc.w.leaf(
        "path",
        &Attrs::new()
            .with("class", s("node-bkg"))
            .with("d", s(box_path(sc.paint.radius, b)))
            .with("fill", s(paint.fill.clone()))
            .with("stroke", paint.stroke.clone().map(Value::Str))
            .with("stroke-width", paint.stroke_width.clone())
            .with("filter", shadow.map(Value::Str)),
    );
    let r = b.rect;
    let bottom = r.y + r.height;
    if let Some((stroke, width)) = &paint.rule {
        sc.w.leaf(
            "line",
            &Attrs::new()
                .with("class", s(format!("node-line-{k}")))
                .with("x1", n(r.x))
                .with("y1", n(bottom))
                .with("x2", n(r.x + r.width))
                .with("y2", n(bottom))
                .with("stroke", s(stroke.clone()))
                .with("stroke-width", n(*width)),
        );
    }
    let label = &b.label;
    let lead = sc.font_size * FIRST_LINE_EM;
    let top = r.y + offset + lead - label.line_height / 2.0;
    sc.w.label(
        label,
        r.x + r.width / 2.0,
        top + label.height / 2.0,
        &Attrs::new()
            .with("data-id", s(b.ast.clone()))
            .with("fill", s(paint.text.clone()))
            .with("font-weight", sc.paint.label_weight.clone().map(Value::Str)),
    );
    sc.w.close();
}

/// v12 `defaultBkg`: the top corners rounded by `timelineRadius`, the bottom square.
fn box_path(radius: f64, b: &NodeBox) -> String {
    let r = b.rect;
    let rad = radius.min(r.width / 2.0).min(r.height / 2.0).max(0.0);
    let x2 = r.x + r.width;
    let y2 = r.y + r.height;
    let mut p = PathBuilder::new().move_to(r.x, y2);
    if rad > 0.0 {
        p = p
            .line_to(r.x, r.y + rad)
            .quad_to(r.x, r.y, r.x + rad, r.y)
            .line_to(x2 - rad, r.y)
            .quad_to(x2, r.y, x2, r.y + rad);
    } else {
        p = p.line_to(r.x, r.y).line_to(x2, r.y);
    }
    p.line_to(x2, y2).close().done()
}

/// Each period, then (LR) its connector and its events, each (TD) with its connector.
fn draw_periods(sc: &mut Scene<'_>) {
    let layout = sc.layout;
    let mut by_period: HashMap<usize, Vec<&Connector>> = HashMap::new();
    for c in &layout.connectors {
        by_period.entry(c.period).or_default().push(c);
    }
    for (i, p) in layout.periods.iter().enumerate() {
        let connectors = by_period.remove(&i).unwrap_or_default();
        sc.w.open(
            "g",
            &Attrs::new()
                .with("class", s("taskWrapper"))
                .with("data-id", s(p.node.ast.clone()))
                .with("data-ast", s(p.node.ast.clone())),
        );
        let paint = sc.paint.paint_of(p.node.slot, false);
        let offset = sc
            .paint
            .theme
            .padding("timelineLabelOffset", p.node.padding);
        draw_node(sc, &p.node, &paint, offset, None);
        sc.w.close();
        let mut by_event: HashMap<usize, Vec<&Connector>> = HashMap::new();
        if layout.direction == Direction::LR {
            for c in &connectors {
                draw_connector(sc, &c.line, &p.node.ast);
            }
        } else {
            for c in &connectors {
                by_event
                    .entry(c.event.unwrap_or(usize::MAX))
                    .or_default()
                    .push(c);
            }
        }
        for (k, e) in p.events.iter().enumerate() {
            sc.w.open(
                "g",
                &Attrs::new()
                    .with("class", s("eventWrapper"))
                    .with("data-id", s(e.ast.clone()))
                    .with("data-ast", s(e.ast.clone())),
            );
            let paint = sc.paint.paint_of(e.slot, true);
            let offset = e.padding * EVENT_OFFSET_SHARE + sc.paint.shift;
            draw_node(sc, e, &paint, offset, None);
            sc.w.close();
            for c in by_event.remove(&k).unwrap_or_default() {
                draw_connector(sc, &c.line, &e.ast);
            }
        }
    }
}

fn draw_connector(sc: &mut Scene<'_>, l: &Line, id: &str) {
    sc.w.open(
        "g",
        &Attrs::new()
            .with("class", s("lineWrapper"))
            .with("data-id", s(id)),
    );
    draw_line(sc, l, true);
    sc.w.close();
}

/// A line and its inline arrowhead, in the theme's line paint.
fn draw_line(sc: &mut Scene<'_>, l: &Line, dashed: bool) {
    let stroke = sc.paint.line.clone();
    sc.w.leaf(
        "line",
        &Attrs::new()
            .with("x1", n(l.x1))
            .with("y1", n(l.y1))
            .with("x2", n(l.x2))
            .with("y2", n(l.y2))
            .with("stroke", s(stroke.clone()))
            .with("stroke-width", n(l.width))
            .with("stroke-dasharray", dashed.then(|| s(DASH))),
    );
    let a = l.arrow;
    let d = PathBuilder::new()
        .move_to(a.left.x, a.left.y)
        .line_to(a.tip.x, a.tip.y)
        .line_to(a.right.x, a.right.y)
        .close()
        .done();
    sc.w.leaf(
        "path",
        &Attrs::new()
            .with("class", s("arrowhead"))
            .with("d", s(d))
            .with("fill", s(stroke)),
    );
}

fn draw_axis(sc: &mut Scene<'_>) {
    sc.w.open("g", &Attrs::new().with("class", s("lineWrapper")));
    let axis = sc.layout.axis;
    draw_line(sc, &axis, false);
    sc.w.close();
}

/// The title: bold, `4ex`, left-aligned where the layout put it.
fn draw_title(sc: &mut Scene<'_>) {
    let Some(t) = &sc.layout.title else {
        return;
    };
    let size = font_size_px(TITLE_FONT_SIZE, sc.font_size).unwrap_or(sc.font_size);
    let mut text = t.text.clone();
    text.left = true;
    sc.w.label(
        &text,
        t.rect.x + t.text.width / 2.0,
        t.rect.y + t.rect.height / 2.0,
        &Attrs::new()
            .with("class", s("timeline-title"))
            .with("fill", s(sc.paint.title.clone()))
            .with("font-size", n(size))
            .with("font-weight", s(TITLE_FONT_WEIGHT.to_string())),
    );
}
