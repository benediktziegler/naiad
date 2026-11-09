// Draws what mermaid 12.3.0's `src/diagrams/packet/renderer.ts` draws, with the colours and
// font sizes of `src/diagrams/packet/styles.ts`, in Mermaid 13's SVG style
// (`@mermaid-js/core` 13.0.0-alpha.1 root, theme aliases and typed writer).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a laid-out packet. Mermaid 13 has no packet diagram yet, so
//! this output is naiad's own: the geometry is Mermaid 12's, the look is Mermaid 13's.

use naiad_core::svg::{Root, SvgWriter, Value, open_root};
use naiad_core::theme::Theme;

use crate::config::PacketConfig;
use crate::layout::PacketLayout;
use crate::model::PacketModel;

/// The bit numbers' font size (`byteFontSize`).
pub const BIT_FONT_SIZE: f64 = 10.0;
/// The labels' font size (`labelFontSize`).
pub const LABEL_FONT_SIZE: f64 = 12.0;
/// The title's font size (`titleFontSize`).
pub const TITLE_FONT_SIZE: f64 = 14.0;

fn s(v: impl Into<String>) -> Option<Value> {
    Some(Value::Str(v.into()))
}

fn n(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

/// Writes the packet as an SVG document.
pub fn render_packet(
    model: &PacketModel,
    layout: &PacketLayout,
    config: &PacketConfig,
    theme: &Theme,
    id: &str,
) -> String {
    let var = |name: &str, fallback: &str| format!("var(--mermaid-{name},{fallback})");
    // v12's themes set every packet colour to `primaryTextColor` but the fill, which is
    // `mainBkg` (forest) or `background` (dark); redux-color sets none.
    let text = theme.color("primaryTextColor");
    let start_color = var("packetStartByteColor", &text);
    let end_color = var("packetEndByteColor", &text);
    let label_color = var("packetLabelColor", &text);
    let title_color = var("packetTitleColor", &text);
    let stroke = var("packetBlockStrokeColor", &text);
    let fill = var("packetBlockFillColor", &theme.color("mainBkg"));
    let font = theme.font();
    let mut w = SvgWriter::new();
    open_root(
        &mut w,
        &Root {
            class: "mermaid-packet",
            roledescription: "packet",
            view_box: [0.0, 0.0, layout.width, layout.height],
            use_max_width: config.use_max_width,
            id,
            title: naiad_core::preprocess::js_trim(&model.acc_title),
            desc: naiad_core::preprocess::js_trim(&model.acc_descr),
            theme,
            font_family: &font,
            font_size: None,
        },
    );
    for word in &layout.words {
        w.open("g", &[]);
        for b in word {
            w.leaf(
                "rect",
                &[
                    ("x", n(b.x)),
                    ("y", n(b.y)),
                    ("width", n(b.width)),
                    ("height", n(b.height)),
                    ("class", s("packetBlock")),
                    ("fill", s(&fill)),
                    ("stroke", s(&stroke)),
                    ("stroke-width", n(1.0)),
                ],
            );
            w.open(
                "text",
                &[
                    ("x", n(b.label_at.0)),
                    ("y", n(b.label_at.1)),
                    ("class", s("packetLabel")),
                    ("dominant-baseline", s("middle")),
                    ("text-anchor", s("middle")),
                    ("fill", s(&label_color)),
                    ("font-size", n(LABEL_FONT_SIZE)),
                ],
            );
            w.text(&b.label);
            w.close();
            for bit in &b.bits {
                w.open(
                    "text",
                    &[
                        ("x", n(bit.x)),
                        ("y", n(bit.y)),
                        (
                            "class",
                            s(if bit.first {
                                "packetByte start"
                            } else {
                                "packetByte end"
                            }),
                        ),
                        ("dominant-baseline", s("auto")),
                        ("text-anchor", s(bit.anchor)),
                        ("fill", s(if bit.first { &start_color } else { &end_color })),
                        ("font-size", n(BIT_FONT_SIZE)),
                    ],
                );
                w.text(&bit.text);
                w.close();
            }
        }
        w.close();
    }
    w.open(
        "text",
        &[
            ("x", n(layout.title_at.0)),
            ("y", n(layout.title_at.1)),
            ("dominant-baseline", s("middle")),
            ("text-anchor", s("middle")),
            ("class", s("packetTitle")),
            ("fill", s(&title_color)),
            ("font-size", n(TITLE_FONT_SIZE)),
        ],
    );
    w.text(&model.title);
    w.close();
    w.close();
    w.finish()
}
