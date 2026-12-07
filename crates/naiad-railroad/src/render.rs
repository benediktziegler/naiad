// Ported from @mermaid-js/diagram-railroad 13.0.0-beta.5, `src/render/render.ts` and
// `src/render/paint.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a laid-out railroad diagram.

use naiad_core::preprocess::js_trim;
use naiad_core::svg::{Attr, PathBuilder, Root, SvgWriter, Value, num, open_root_with, translate};
use naiad_core::theme::Theme;

use crate::config::COLOUR_KEYS;
use crate::layout::{Placed, RailroadLayout, RuleLayout, Segment, Text, Track};
use crate::model::RailroadModel;

/// The colour keys of each boxed kind: fill, stroke and text.
fn box_paint(kind: &str) -> Option<[&'static str; 3]> {
    match kind {
        "terminal" => Some(["terminalFill", "terminalStroke", "terminalTextColor"]),
        "nonterminal" => Some([
            "nonTerminalFill",
            "nonTerminalStroke",
            "nonTerminalTextColor",
        ]),
        // v12's `.railroad-special text` is filled with the nonterminal text colour.
        "special" => Some(["specialFill", "specialStroke", "nonTerminalTextColor"]),
        _ => None,
    }
}

/// What every rule draws: its name, its markers and track.
const RULE_KEYS: [&str; 3] = ["ruleNameColor", "markerFill", "lineColor"];

/// The paints a render draws with: the config's colour where usable, else the theme's.
struct Paints(Vec<(&'static str, String)>);

impl Paints {
    fn read(theme: &Theme, layout: &RailroadLayout) -> Self {
        let mut keys: Vec<&'static str> = Vec::new();
        let add = |k: &'static str, keys: &mut Vec<&'static str>| {
            if !keys.contains(&k) {
                keys.push(k);
            }
        };
        if !layout.rules.is_empty() {
            for k in RULE_KEYS {
                add(k, &mut keys);
            }
        }
        let mut stack: Vec<&Placed> = layout.rules.iter().map(|r| &r.definition).collect();
        while let Some(e) = stack.pop() {
            if let Some(b) = box_paint(e.kind) {
                for k in b {
                    add(k, &mut keys);
                }
            }
            stack.extend(e.children.iter());
        }
        let config = &layout.config;
        Self(
            keys.into_iter()
                .map(|k| {
                    let paint = config.colour(k).map_or_else(
                        || {
                            let var = COLOUR_KEYS
                                .iter()
                                .find(|(c, _)| *c == k)
                                .map_or("", |(_, v)| v);
                            theme.color(var)
                        },
                        str::to_owned,
                    );
                    (k, paint)
                })
                .collect(),
        )
    }

    fn get(&self, key: &str) -> Option<Value> {
        self.0
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| Value::Str(v.clone()))
    }
}

fn s(v: &str) -> Option<Value> {
    Some(Value::Str(v.to_owned()))
}

fn n(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

/// Writes the railroad diagram as an SVG document.
pub fn render_railroad(
    model: &RailroadModel,
    layout: &RailroadLayout,
    theme: &Theme,
    id: &str,
) -> String {
    let paints = Paints::read(theme, layout);
    let mut w = SvgWriter::new();
    open(model, layout, theme, id, &mut w);
    for rule in &layout.rules {
        draw_rule(&paints, &mut w, rule);
    }
    w.close();
    w.finish()
}

fn draw_rule(paints: &Paints, w: &mut SvgWriter, rule: &RuleLayout) {
    w.open(
        "g",
        &[
            ("class", s("railroad-rule")),
            ("data-id", s(&rule.ast)),
            ("data-ast", s(&rule.ast)),
            ("transform", s(&translate(rule.origin.x, rule.origin.y))),
        ],
    );
    let def = &rule.definition;
    w.open("g", &[("transform", s(&translate(def.x, def.y)))]);
    draw_expression(paints, w, def, false);
    w.close();
    w.open("g", &[("class", s("railroad-rule-name-group"))]);
    draw_text(
        w,
        &rule.label,
        &rule.ast,
        &[
            ("class", s("railroad-rule-name")),
            ("font-weight", s("bold")),
            ("fill", paints.get("ruleNameColor")),
        ],
    );
    w.close();
    for (class, m) in [("railroad-start", rule.start), ("railroad-end", rule.end)] {
        w.open("g", &[("class", s(class))]);
        w.leaf(
            "circle",
            &[
                ("cx", n(m.cx)),
                ("cy", n(m.cy)),
                ("r", n(m.r)),
                ("fill", paints.get("markerFill")),
            ],
        );
        w.close();
    }
    draw_track(paints, w, &rule.lead_in);
    draw_track(paints, w, &rule.lead_out);
    w.close();
}

fn draw_expression(paints: &Paints, w: &mut SvgWriter, e: &Placed, translated: bool) {
    w.open(
        "g",
        &[
            ("class", Some(Value::Str(format!("railroad-{}", e.kind)))),
            ("data-id", s(&e.ast)),
            ("data-ast", s(&e.ast)),
            (
                "transform",
                translated.then(|| Value::Str(translate(e.x, e.y))),
            ),
        ],
    );
    let mut next = 0;
    for (i, c) in e.children.iter().enumerate() {
        draw_expression(paints, w, c, true);
        let end = next + e.paths_after.get(i).copied().unwrap_or(0);
        while next < end && next < e.paths.len() {
            draw_track(paints, w, &e.paths[next]);
            next += 1;
        }
    }
    for p in &e.paths[next.min(e.paths.len())..] {
        draw_track(paints, w, p);
    }
    if let (Some(b), Some(t), Some([fill, stroke, text])) = (&e.leaf, &e.text, box_paint(e.kind)) {
        let rounded = b.corner_radius > 0.0;
        let attrs: Vec<Attr> = vec![
            ("x", n(b.rect.x)),
            ("y", n(b.rect.y)),
            ("width", n(b.rect.width)),
            ("height", n(b.rect.height)),
            ("rx", rounded.then_some(Value::Num(b.corner_radius))),
            ("ry", rounded.then_some(Value::Num(b.corner_radius))),
            ("fill", paints.get(fill)),
            ("stroke", paints.get(stroke)),
            (
                "stroke-dasharray",
                b.dash
                    .map(|d| Value::Str(format!("{},{}", num(d[0]), num(d[1])))),
            ),
        ];
        w.leaf("rect", &attrs);
        let literal = e.kind == "terminal" && crate::layout::keeps_spaces(&t.text);
        draw_text(
            w,
            t,
            &e.ast,
            &[
                ("fill", paints.get(text)),
                ("xml:space", s("preserve").filter(|_| literal)),
            ],
        );
    }
    w.close();
}

/// A text on its anchor: a box's centred both ways (v12's CSS), a rule name on its baseline.
/// A special that draws formatting (D710) is drawn from its laid-out lines, centred on the
/// anchor.
fn draw_text(w: &mut SvgWriter, t: &Text, id: &str, attrs: &[Attr]) {
    let mut all: Vec<Attr> = attrs.to_vec();
    if let Some(label) = &t.label {
        all.push(("data-id", s(id)));
        w.label(label, t.x, t.y, &all);
        return;
    }
    all.extend([
        ("data-id", s(id)),
        ("x", n(t.x)),
        ("y", n(t.y)),
        (
            "text-anchor",
            t.centred.then(|| Value::Str("middle".into())),
        ),
        (
            "dominant-baseline",
            t.centred.then(|| Value::Str("middle".into())),
        ),
    ]);
    w.open("text", &all);
    w.text(&t.text);
    w.close();
}

fn draw_track(paints: &Paints, w: &mut SvgWriter, track: &Track) {
    let mut d = PathBuilder::new().move_to(track.start.x, track.start.y);
    for seg in &track.segments {
        d = match *seg {
            Segment::Line(p) => d.line_to(p.x, p.y),
            Segment::Arc { radius, sweep, to } => {
                d.arc_to(radius, radius, 0.0, false, sweep, to.x, to.y)
            }
        };
    }
    w.leaf(
        "path",
        &[
            ("class", s("railroad-line")),
            ("d", Some(Value::Str(d.done()))),
            ("fill", s("none")),
            ("stroke", paints.get("lineColor")),
        ],
    );
}

fn open(
    model: &RailroadModel,
    layout: &RailroadLayout,
    theme: &Theme,
    id: &str,
    w: &mut SvgWriter,
) {
    let c = &layout.config;
    let b = layout.bounds;
    let family = c.family.clone().unwrap_or_else(|| theme.font());
    let size = c.size.map_or_else(|| theme.length("fontSize"), num);
    open_root_with(
        w,
        &Root {
            class: "mermaid-railroad railroad-diagram",
            roledescription: model.notation.id(),
            view_box: [b.x, b.y, b.width, b.height],
            use_max_width: c.use_max_width,
            id,
            title: js_trim(&model.acc_title),
            desc: js_trim(&model.acc_descr),
            theme,
            font_family: &family,
            font_size: Some(&size),
        },
        &[("stroke-width", n(c.lengths.stroke_width))],
    );
}
