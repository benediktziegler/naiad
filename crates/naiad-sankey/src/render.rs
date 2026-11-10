// Draws what mermaid 12.3.0's `src/diagrams/sankey/sankeyRenderer.ts` draws, with the look of
// `src/diagrams/sankey/styles.js`, in Mermaid 13's SVG style (`@mermaid-js/core`
// 13.0.0-alpha.2 root, theme aliases and typed writer).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a laid-out sankey diagram. Mermaid 13 has no sankey
//! diagram yet, so this output is naiad's own: the geometry is Mermaid 12's, the look is
//! Mermaid 13's.

use naiad_core::svg::{Root, SvgWriter, Value, num, open_root, style_scope};
use naiad_core::theme::Theme;
use naiad_core::v12::display_entities;

use crate::config::{LabelStyle, SankeyConfig};
use crate::layout::{LABEL_SIZE, SankeyLayout};

fn s(v: impl Into<String>) -> Option<Value> {
    Some(Value::Str(v.into()))
}

fn n(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

/// Writes the sankey diagram as an SVG document.
pub fn render_sankey(
    layout: &SankeyLayout,
    config: &SankeyConfig,
    theme: &Theme,
    id: &str,
) -> String {
    let text_color = theme.color("textColor");
    let halo = theme.color("mainBkg");
    let font = theme.font();
    let scope = style_scope(id);
    let mut w = SvgWriter::new();
    open_root(
        &mut w,
        &Root {
            class: "mermaid-sankey",
            roledescription: "sankey",
            view_box: layout.view_box,
            use_max_width: config.use_max_width,
            id,
            title: "",
            desc: "",
            theme,
            font_family: &font,
            font_size: None,
        },
    );

    w.open("g", &[("class", s("nodes"))]);
    for d in &layout.nodes {
        w.open(
            "g",
            &[
                ("class", s("node")),
                (
                    "transform",
                    s(format!("translate({},{})", num(d.x0), num(d.y0))),
                ),
            ],
        );
        w.leaf(
            "rect",
            &[
                ("height", n(d.y1 - d.y0)),
                ("width", n(d.x1 - d.x0)),
                ("fill", s(&d.color)),
                ("shape-rendering", s("crispEdges")),
            ],
        );
        w.close();
    }
    w.close();

    w.open(
        "g",
        &[
            ("class", s("node-labels")),
            ("font-size", n(LABEL_SIZE)),
            ("fill", s(&text_color)),
        ],
    );
    let dy = format!("{}em", layout.label_dy);
    let mut labels = |class: Option<&'static str>, outline: bool| {
        for d in &layout.nodes {
            let mut a = vec![
                ("x", n(d.label_x)),
                ("y", n(d.label_y)),
                ("dy", s(&dy)),
                ("text-anchor", s(d.label_anchor)),
            ];
            if let Some(c) = class {
                a.insert(0, ("class", s(c)));
            }
            if outline {
                a.extend([
                    ("stroke", s(&halo)),
                    ("stroke-width", n(4.0)),
                    ("stroke-linejoin", s("round")),
                    ("paint-order", s("stroke")),
                ]);
            }
            w.open("text", &a);
            w.text(&display_entities(&d.label));
            w.close();
        }
    };
    if config.label_style == LabelStyle::Outlined {
        labels(Some("sankey-label-bg"), true);
        labels(Some("sankey-label-fg"), false);
    } else {
        labels(None, false);
    }
    w.close();

    w.open(
        "g",
        &[
            ("class", s("links")),
            ("fill", s("none")),
            ("stroke-opacity", n(0.5)),
        ],
    );
    for (i, l) in layout.links.iter().enumerate() {
        w.open(
            "g",
            &[
                ("class", s("link")),
                ("style", s("mix-blend-mode:multiply")),
            ],
        );
        let stroke = match config.link_color.as_str() {
            "gradient" => {
                let gid = format!("{scope}-gradient-{i}");
                w.open(
                    "linearGradient",
                    &[
                        ("id", s(&gid)),
                        ("gradientUnits", s("userSpaceOnUse")),
                        ("x1", n(l.x0)),
                        ("x2", n(l.x1)),
                    ],
                );
                w.leaf(
                    "stop",
                    &[("offset", s("0%")), ("stop-color", s(&l.source_color))],
                );
                w.leaf(
                    "stop",
                    &[("offset", s("100%")), ("stop-color", s(&l.target_color))],
                );
                w.close();
                format!("url(#{gid})")
            }
            "source" => l.source_color.clone(),
            "target" => l.target_color.clone(),
            other => other.to_owned(),
        };
        w.leaf(
            "path",
            &[
                ("d", s(l.path())),
                ("stroke", s(stroke)),
                ("stroke-width", n(l.width)),
            ],
        );
        w.close();
    }
    w.close();
    // The root.
    w.close();
    w.finish()
}
