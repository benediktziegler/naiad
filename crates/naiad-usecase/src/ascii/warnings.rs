// Ported from @mermaid-js/diagram-usecase 13.0.0, `src/ascii/warnings.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The warnings of a text drawing: the features without a text form, one per kind.

use naiad_core::svg::CheckedStyle;
use naiad_core::text::{LabelBox, Style};
use naiad_core::{Diagnostic, Range};

use crate::config::UsecaseConfig;
use crate::layout::{EdgeKind, NodeKind, Prepared};
use crate::model::UsecaseModel;

/// `usecase` keys with no text form.
const UNDRAWN: [&str; 9] = [
    "actorFontSize",
    "actorFontWeight",
    "actorFontFamily",
    "usecaseFontSize",
    "usecaseFontWeight",
    "usecaseFontFamily",
    "colorScheme",
    "useMaxWidth",
    "diagramPadding",
];

fn styled(s: &CheckedStyle) -> bool {
    !s.shape.0.is_empty() || !s.text.0.is_empty()
}

fn emphasised(label: Option<&LabelBox>) -> bool {
    label.is_some_and(|l| {
        l.lines.iter().any(|line| {
            line.iter()
                .any(|r| r.style.0 & (Style::BOLD.0 | Style::ITALIC.0) != 0)
        })
    })
}

/// The warnings for one drawing, in upstream's order.
pub fn ascii_warnings(
    model: &UsecaseModel,
    p: &Prepared<'_>,
    config: &UsecaseConfig,
    root_curve: Option<&str>,
) -> Vec<Diagnostic> {
    let mut style = model.has_style;
    let mut emphasis = false;
    let mut glyph = false;
    let mut animation = false;
    for v in &p.nodes {
        style |= styled(&v.style);
        let (labels, dropped): (Vec<Option<&LabelBox>>, bool) = match &v.kind {
            NodeKind::Actor(a) => (
                vec![Some(&a.label), a.stereotype.as_ref()],
                a.actor.business || a.actor.kind != "normal",
            ),
            NodeKind::UseCase(u) => (
                vec![Some(&u.label), u.stereotype.as_ref()],
                u.use_case.business,
            ),
            NodeKind::Note(n) => (vec![Some(&n.label)], false),
            NodeKind::Json(j) => {
                let mut l = vec![Some(&j.title)];
                for r in &j.rows {
                    l.push(Some(&r.key));
                    l.push(Some(&r.value));
                }
                (l, false)
            }
        };
        emphasis |= labels.into_iter().any(emphasised);
        glyph |= dropped;
    }
    for b in &p.boundaries {
        style |= styled(&b.style);
        emphasis |= emphasised(Some(&b.label));
    }
    for e in &p.edges {
        let EdgeKind::Relation(r) = e.kind else {
            continue;
        };
        style |= styled(&e.style);
        emphasis |= emphasised(e.label.as_ref());
        animation |= r.animate || r.animation.is_some();
    }
    // The `usecase.curve` or `curve` the config sets: text lines are always square (D760).
    let curve = config.curve.is_some() || root_curve.is_some();
    let undrawn: Vec<&str> = UNDRAWN
        .iter()
        .copied()
        .filter(|k| p.config.set.contains(k))
        .collect();
    let accessibility = model.has_acc || !model.acc_title.is_empty() || !model.acc_descr.is_empty();
    let config_text = format!(
        "usecase fonts, colorScheme, useMaxWidth or diagramPadding ({})",
        undrawn.join(", ")
    );
    let mut out = Vec::new();
    for (found, what) in [
        (style, "colours and styles (style, classDef, class)"),
        (emphasis, "bold and italic text"),
        (
            glyph,
            "business marks, icons and the hollow and awesome actor figures",
        ),
        (animation, "edge animation"),
        (curve, "edge curves"),
        (!undrawn.is_empty(), config_text.as_str()),
        (accessibility, "accTitle and accDescr"),
    ] {
        if found {
            out.push(Diagnostic::warning(
                "ASCII_DROPPED",
                format!("Text output has no {what}; dropped."),
                Range::default(),
            ));
        }
    }
    out
}
