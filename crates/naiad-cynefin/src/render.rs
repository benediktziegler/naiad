// Draws what mermaid 12.3.0's `src/diagrams/cynefin/cynefinRenderer.ts` draws, with the
// presentation of `src/diagrams/cynefin/styles.ts` and the theme's `cynefin` block
// (`src/themes/theme-base.js`, `theme-dark.js`), in Mermaid 13's SVG style (`@mermaid-js/core`
// 13.0.0-alpha.2 root, theme aliases and typed writer).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a cynefin diagram. Mermaid 13 has no cynefin diagram yet,
//! so this output is naiad's own: the geometry is Mermaid 12's, the look is Mermaid 13's.

use naiad_core::jsnum::to_string as js;
use naiad_core::svg::{Root, SvgWriter, Value, open_root};
use naiad_core::theme::Theme;
use naiad_core::v12::display_entities;

use crate::config::CynefinConfig;
use crate::layout::{CynefinLayout, DOMAIN_FONT_SIZE, ITEM_FONT_SIZE, ITEM_HEIGHT, Label};
use crate::model::{CynefinModel, DomainName};

fn s(v: impl Into<String>) -> Option<Value> {
    Some(Value::Str(v.into()))
}

fn n(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

/// The colours, as CSS variables named after v12's theme variables (`cynefin.complexBg` is
/// `--mermaid-cynefin-complexBg`) with the v12 theme's value as the fallback. The sizes and
/// stroke widths are the themes' defaults (all v12 themes share them).
struct Colours {
    bg: [String; 5],
    boundary: String,
    cliff: String,
    arrow: String,
    text: String,
    label: String,
}

impl Colours {
    fn new(theme: &Theme) -> Self {
        let var = |name: &str, fallback: &str| format!("var(--mermaid-cynefin-{name},{fallback})");
        // v12's themes: forest has its own block, dark themes theme-dark's, the others
        // theme-base's. Order: complex, complicated, clear, chaotic, confusion, cliff.
        let block: [&str; 6] = if theme.name() == "forest" {
            [
                "#C8E6C9", "#DCEDC8", "#FFF9C4", "#FFE0B2", "#D7CCC8", "#8B4513",
            ]
        } else if theme.dark() {
            [
                "#1B5E20", "#0D47A1", "#F57F17", "#BF360C", "#4A148C", "#FF6B6B",
            ]
        } else {
            [
                "#E8F5E9", "#E3F2FD", "#FFF8E1", "#FBE9E7", "#F3E5F5", "#8B0000",
            ]
        };
        let line = theme.color("lineColor");
        Self {
            bg: [
                var("complexBg", block[0]),
                var("complicatedBg", block[1]),
                var("clearBg", block[2]),
                var("chaoticBg", block[3]),
                var("confusionBg", block[4]),
            ],
            boundary: var("boundaryColor", &line),
            cliff: var("cliffColor", block[5]),
            arrow: var("arrowColor", &line),
            text: var("textColor", &theme.color("textColor")),
            label: var("labelColor", &theme.color("primaryTextColor")),
        }
    }

    fn bg(&self, d: DomainName) -> &str {
        &self.bg[match d {
            DomainName::Complex => 0,
            DomainName::Complicated => 1,
            DomainName::Clear => 2,
            DomainName::Chaotic => 3,
            DomainName::Confusion => 4,
        }]
    }
}

fn text(
    w: &mut SvgWriter,
    l: &Label,
    class: &str,
    baseline: &str,
    style: &[(&'static str, Option<Value>)],
) {
    let mut a = vec![
        ("class", s(class)),
        ("x", n(l.x)),
        ("y", n(l.y)),
        ("text-anchor", s("middle")),
        ("dominant-baseline", s(baseline)),
    ];
    a.extend(style.iter().cloned());
    w.open("text", &a);
    w.text(&display_entities(&l.text));
    w.close();
}

/// Writes the cynefin diagram as an SVG document.
pub fn render_cynefin(
    model: &CynefinModel,
    layout: &CynefinLayout,
    config: &CynefinConfig,
    theme: &Theme,
    id: &str,
) -> String {
    // Every theme variable is referenced before the root writes their declarations.
    let c = Colours::new(theme);
    let font = theme.font();
    let mut w = SvgWriter::new();
    open_root(
        &mut w,
        &Root {
            class: "mermaid-cynefin",
            roledescription: "cynefin",
            view_box: [0.0, 0.0, layout.total_width, layout.total_height],
            use_max_width: config.use_max_width,
            id,
            title: naiad_core::preprocess::js_trim(&model.acc_title),
            desc: naiad_core::preprocess::js_trim(&model.acc_descr),
            theme,
            font_family: &font,
            font_size: None,
        },
    );
    w.open(
        "g",
        &[(
            "transform",
            s(format!(
                "translate({}, {})",
                js(layout.padding),
                js(layout.padding)
            )),
        )],
    );

    w.open("g", &[("class", s("cynefin-backgrounds"))]);
    for (d, r) in &layout.quadrants {
        w.leaf(
            "rect",
            &[
                ("class", s("cynefinDomain")),
                ("x", n(r.x)),
                ("y", n(r.y)),
                ("width", n(r.w)),
                ("height", n(r.h)),
                ("fill", s(c.bg(*d))),
                ("fill-opacity", n(0.4)),
                ("stroke", s("none")),
            ],
        );
    }
    w.close();

    w.open("g", &[("class", s("cynefin-boundaries"))]);
    for d in &layout.boundaries {
        w.leaf(
            "path",
            &[
                ("class", s("cynefinBoundary")),
                ("d", s(d)),
                ("fill", s("none")),
                ("stroke", s(&c.boundary)),
                ("stroke-width", n(2.0)),
                ("stroke-dasharray", s("6 3")),
            ],
        );
    }
    w.leaf(
        "path",
        &[
            ("class", s("cynefinCliff")),
            ("d", s(&layout.cliff)),
            ("fill", s("none")),
            ("stroke", s(&c.cliff)),
            ("stroke-width", n(4.0)),
        ],
    );
    w.close();

    w.leaf(
        "path",
        &[
            ("class", s("cynefinConfusion")),
            ("d", s(&layout.confusion)),
            ("fill", s(c.bg(DomainName::Confusion))),
            ("fill-opacity", n(0.5)),
            ("stroke", s(&c.boundary)),
            ("stroke-width", n(1.5)),
            ("stroke-dasharray", s("4 2")),
        ],
    );

    let name_style = [
        ("font-size", n(DOMAIN_FONT_SIZE)),
        ("font-weight", s("bold")),
        ("fill", s(&c.label)),
    ];
    w.open("g", &[("class", s("cynefin-labels"))]);
    for l in &layout.names {
        text(&mut w, l, "cynefinDomainLabel", "middle", &name_style);
    }
    w.close();

    let small = [("font-size", n(ITEM_FONT_SIZE - 1.0)), ("fill", s(&c.text))];
    if !layout.subtitles.is_empty() {
        let mut style = small.to_vec();
        style.push(("font-style", s("italic")));
        w.open("g", &[("class", s("cynefin-subtitles"))]);
        for l in &layout.subtitles {
            text(&mut w, l, "cynefinSubtitle", "middle", &style);
        }
        w.close();
    }

    w.open("g", &[("class", s("cynefin-items"))]);
    for b in &layout.badges {
        w.open(
            "g",
            &[(
                "transform",
                s(format!("translate({}, {})", js(b.x), js(b.y))),
            )],
        );
        let mut rect = vec![
            (
                "class",
                s(if b.overflow {
                    "cynefinItemOverflow"
                } else {
                    "cynefinItem"
                }),
            ),
            ("x", n(0.0)),
            ("y", n(0.0)),
            ("width", n(b.width)),
            ("height", n(ITEM_HEIGHT)),
            ("rx", n(4.0)),
            ("ry", n(4.0)),
            ("fill", s(c.bg(b.domain))),
            ("fill-opacity", n(if b.overflow { 0.6 } else { 0.95 })),
            ("stroke", s(&c.boundary)),
            ("stroke-width", n(1.0)),
        ];
        if b.overflow {
            rect.push(("stroke-dasharray", s("3 2")));
        }
        w.leaf("rect", &rect);
        text(
            &mut w,
            &Label {
                x: b.width / 2.0,
                y: ITEM_HEIGHT / 2.0,
                text: b.text.clone(),
            },
            "cynefinItemText",
            "central",
            &[("font-size", n(ITEM_FONT_SIZE)), ("fill", s(&c.text))],
        );
        w.close();
    }
    w.close();

    let marker = format!("cynefin-arrow-{id}");
    if !layout.arrows.is_empty() {
        w.open("g", &[("class", s("cynefin-arrows"))]);
        for a in &layout.arrows {
            w.leaf(
                "path",
                &[
                    ("class", s("cynefinArrowLine")),
                    ("d", s(&a.d)),
                    ("fill", s("none")),
                    ("marker-end", s(format!("url(#{marker})"))),
                    ("stroke", s(&c.arrow)),
                    ("stroke-width", n(2.0)),
                ],
            );
            if let Some(l) = &a.label {
                text(&mut w, l, "cynefinArrowLabel", "auto", &small);
            }
        }
        w.close();
    }

    if let Some(t) = &layout.title {
        text(
            &mut w,
            t,
            "cynefinTitle",
            "middle",
            &[
                ("font-size", n(DOMAIN_FONT_SIZE + 2.0)),
                ("font-weight", s("bold")),
                ("fill", s(&c.label)),
            ],
        );
    }
    w.close();

    if !layout.arrows.is_empty() {
        w.open("defs", &[]);
        w.open(
            "marker",
            &[
                ("id", s(&marker)),
                ("viewBox", s("0 0 10 10")),
                ("refX", n(9.0)),
                ("refY", n(5.0)),
                ("markerWidth", n(6.0)),
                ("markerHeight", n(6.0)),
                ("orient", s("auto-start-reverse")),
            ],
        );
        w.leaf(
            "path",
            &[
                ("d", s("M 0 0 L 10 5 L 0 10 z")),
                ("class", s("cynefinArrowHead")),
                ("fill", s(&c.arrow)),
                ("stroke", s("none")),
            ],
        );
        w.close();
        w.close();
    }
    w.close();
    w.finish()
}
