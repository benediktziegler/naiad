// Ported from @mermaid-js/diagram-requirement 13.0.0-alpha.1, `src/ascii/warnings.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The warnings of a text drawing: the features without a text form, one per kind.

use naiad_core::svg::CheckedStyle;
use naiad_core::text::{LabelBox, Style};
use naiad_core::{Diagnostic, Range};

use crate::layout::Prepared;
use crate::model::RequirementModel;
use naiad_core::shared::route::Curve;
use naiad_core::shared::route::curve_kind;

fn styled(s: &CheckedStyle) -> bool {
    !s.shape.0.is_empty() || !s.text.0.is_empty()
}

fn emphasised(label: &LabelBox) -> bool {
    label.lines.iter().any(|line| {
        line.iter()
            .any(|r| r.style.0 & (Style::BOLD.0 | Style::ITALIC.0) != 0)
    })
}

/// The warnings for one drawing, in upstream's order. `curve` is the `requirement.curve` or
/// `curve` the config sets: text lines are always square.
pub fn ascii_warnings(
    model: &RequirementModel,
    p: &Prepared<'_>,
    curve: Option<&str>,
) -> Vec<Diagnostic> {
    let style = model.has_style || p.boxes.iter().any(|b| styled(&b.style));
    let emphasis = p
        .boxes
        .iter()
        .any(|b| b.lines.iter().any(|l| emphasised(&l.label)))
        || p.relations.iter().any(|r| emphasised(&r.label));
    let curved = curve.is_some_and(|c| {
        !matches!(
            curve_kind(Some(c), None),
            Curve::Step | Curve::StepBefore | Curve::StepAfter
        )
    });
    let accessibility = model.has_acc || !model.acc_title.is_empty() || !model.acc_descr.is_empty();
    let mut out = Vec::new();
    for (found, what) in [
        (style, "colours and styles (style, classDef, class)"),
        (curved, "edge curves"),
        (emphasis, "bold and italic text"),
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
