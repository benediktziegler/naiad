// Ported from @mermaid-js/diagram-flowchart 13.0.0-alpha.1, `src/ascii/shapes.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The text form of each node shape.

use naiad_core::ascii::{BoxForm, BoxOptions, Charset, Glyphs, Marks};

/// The box options a shape is drawn with, or `None` when it has no text form of its own.
pub fn text_form(shape: &str, glyphs: &Glyphs) -> Option<BoxOptions> {
    let form = |form| BoxOptions {
        form,
        ..BoxOptions::default()
    };
    Some(match shape {
        "rect" | "img" | "icon" => BoxOptions::default(),
        "rounded" | "stadium" | "circle" | "ellipse" => form(BoxForm::Rounded),
        "diam" => {
            let mark = if glyphs.name == Charset::Unicode {
                "◇"
            } else {
                "*"
            };
            BoxOptions {
                marks: Marks {
                    top: Some(mark),
                    right: Some(mark),
                    bottom: Some(mark),
                    left: Some(mark),
                },
                ..BoxOptions::default()
            }
        }
        "hex" => BoxOptions {
            marks: Marks {
                left: Some("<"),
                right: Some(">"),
                ..Marks::default()
            },
            ..BoxOptions::default()
        },
        "fr-rect" => form(BoxForm::DoubleSide),
        "cyl" => form(BoxForm::Caps),
        "collapsedGroup" => BoxOptions {
            marker: Some("+"),
            ..BoxOptions::default()
        },
        _ => return None,
    })
}
