// Ported from @mermaid-js/diagram-sequence 13.0.0, `src/ascii/warnings.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! What a sequence diagram's text drawing leaves out: one `ASCII_DROPPED` warning per kind of
//! feature, and one `ASCII_SHAPE` for the participant symbols drawn as plain boxes and the
//! half heads ASCII draws as full ones.

use naiad_core::ascii::{Charset, Glyphs};
use naiad_core::text::{LabelBox, Style};
use naiad_core::{Diagnostic, Range, jsnum};

use super::symbol_form;
use crate::config::SequenceConfig;
use crate::layout::SequenceLayout;
use crate::model::{SequenceModel, Statement};

const WHAT: [(&str, &str); 4] = [
    ("style", "colours (box colours, rect highlighting)"),
    ("emphasis", "support for some inline label styles"),
    ("link", "actor menus (links, properties, details)"),
    ("accessibility", "accTitle and accDescr"),
];

fn has_rect(statements: &[Statement]) -> bool {
    statements.iter().any(|s| match s {
        Statement::Rect { .. } => true,
        Statement::Fragment { sections, .. } => sections.iter().any(|s| has_rect(&s.statements)),
        _ => false,
    })
}

/// The styles text output cannot show (upstream's `losesLabelStyle` with `styled` off): bold,
/// italic, subscript, superscript, underline and strike-through. Monospace is native to text.
const LOST_STYLES: [Style; 6] = [
    Style::BOLD,
    Style::ITALIC,
    Style::SUB,
    Style::SUP,
    Style::UNDERLINE,
    Style::STRIKE,
];

fn emphasised(label: Option<&LabelBox>) -> bool {
    label.is_some_and(|l| {
        l.lines.iter().any(|line| {
            line.iter()
                .any(|r| LOST_STYLES.iter().any(|s| r.style.has(*s)))
        })
    })
}

/// `sequence.*FontWeight` set bold, which text cannot show either.
fn bold(v: Option<&str>) -> bool {
    v.is_some_and(|v| v == "bold" || v == "bolder" || jsnum::parse_number(v) >= 600.0)
}

fn any_emphasis(layout: &SequenceLayout) -> bool {
    layout
        .participants
        .iter()
        .any(|p| emphasised(Some(&p.label)))
        || layout
            .messages
            .iter()
            .any(|m| emphasised(m.label.as_ref().map(|l| &l.text)))
        || layout.notes.iter().any(|n| emphasised(Some(&n.label.text)))
        || layout.fragments.iter().any(|f| {
            emphasised(f.title.as_ref().map(|t| &t.text))
                || f.sections
                    .iter()
                    .any(|s| emphasised(s.label.as_ref().map(|l| &l.text)))
        })
        || layout
            .boxes
            .iter()
            .any(|b| emphasised(b.label.as_ref().map(|l| &l.text)))
        || emphasised(layout.title.as_ref().map(|t| &t.text))
}

/// The warnings for one drawing of `model`.
pub fn ascii_warnings(
    model: &SequenceModel,
    layout: &SequenceLayout,
    glyphs: &Glyphs,
    config: &SequenceConfig,
) -> Vec<Diagnostic> {
    let shown = |id: &str| layout.participants.iter().any(|p| p.id == id);
    let mut found = [false; 4];
    if model.boxes.iter().any(|b| b.color.is_some()) || has_rect(&model.statements) {
        found[0] = true;
    }
    if any_emphasis(layout)
        || [
            &config.actor_font_weight,
            &config.message_font_weight,
            &config.note_font_weight,
        ]
        .iter()
        .any(|w| bold(w.as_deref()))
    {
        found[1] = true;
    }
    // A menu statement still carrying its menu, or a drawn participant with one: a later
    // redeclaration drops both.
    if model
        .participants
        .iter()
        .any(|p| p.links.is_some() || p.properties.is_some())
    {
        found[2] = true;
    }
    // Any `accTitle`/`accDescr` statement, even an empty one.
    if model.has_acc {
        found[3] = true;
    }
    let mut out = Vec::new();
    for (i, (_, what)) in WHAT.iter().enumerate() {
        if found[i] {
            out.push(Diagnostic::warning(
                "ASCII_DROPPED",
                format!("Text output has no {what}; dropped."),
                Range::default(),
            ));
        }
    }
    let mut shapes: Vec<&str> = Vec::new();
    for p in &model.participants {
        if !shown(&p.id) || symbol_form(&p.kind).is_some() {
            continue;
        }
        if !shapes.contains(&p.kind.as_str()) {
            shapes.push(&p.kind);
        }
    }
    // ASCII has no half arrowheads: `-|\` and friends are drawn as `>` and `<`.
    let half = layout
        .messages
        .iter()
        .any(|m| m.arrow.contains("_top") || m.arrow.contains("_bottom"));
    if glyphs.name == Charset::Ascii && half {
        shapes.push("half-arrowhead");
    }
    if !shapes.is_empty() {
        out.push(Diagnostic::warning(
            "ASCII_SHAPE",
            format!(
                "Text output draws these as plain boxes or full heads: {}.",
                shapes.join(", ")
            ),
            Range::default(),
        ));
    }
    out
}
