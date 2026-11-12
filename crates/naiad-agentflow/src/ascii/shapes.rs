// Ported from @mermaid-js/diagram-agentflow 13.0.0-alpha.1, `src/ascii/shapes.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The text form of each shape: a task a rounded box, a tool double sides, an input a slant,
//! a decision a diamond, a refdoc a folded corner, an action a hexagon, a collapsed flow a box
//! marked `+`.

use naiad_core::ascii::{BoxForm, BoxOptions, Charset, Glyphs, Marks};

/// The box options a shape is drawn with, and the glyph of its folded corner, if any.
pub fn text_form(shape: &str, glyphs: &Glyphs) -> (BoxOptions, Option<&'static str>) {
    let unicode = glyphs.name == Charset::Unicode;
    let form = |form| BoxOptions {
        form,
        ..BoxOptions::default()
    };
    let marks = |marks| BoxOptions {
        marks,
        ..BoxOptions::default()
    };
    match shape {
        "fr-rect" => (form(BoxForm::DoubleSide), None),
        "lean-r" => (
            marks(Marks {
                left: Some("/"),
                right: Some("/"),
                ..Marks::default()
            }),
            None,
        ),
        "diam" => {
            let mark = Some(if unicode { "◇" } else { "*" });
            (
                marks(Marks {
                    top: mark,
                    right: mark,
                    bottom: mark,
                    left: mark,
                }),
                None,
            )
        }
        "lin-doc" => (
            BoxOptions::default(),
            Some(if unicode { "╲" } else { "\\" }),
        ),
        "hex" => (
            marks(Marks {
                left: Some("<"),
                right: Some(">"),
                ..Marks::default()
            }),
            None,
        ),
        "collapsedGroup" => (
            BoxOptions {
                marker: Some("+"),
                ..BoxOptions::default()
            },
            None,
        ),
        _ => (form(BoxForm::Rounded), None),
    }
}
