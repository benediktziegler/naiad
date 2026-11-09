// Ported from @mermaid-js/diagram-er 13.0.0-alpha.1, `src/ascii/warnings.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The warnings of a text drawing: the features without a text form, one per kind.

use naiad_core::svg::CheckedStyle;
use naiad_core::{Diagnostic, Range};

use crate::layout::Prepared;
use crate::model::ErModel;

fn styled(s: &CheckedStyle) -> bool {
    !s.shape.0.is_empty() || !s.text.0.is_empty()
}

/// The warnings for one drawing, in upstream's order. A `style`, `classDef` or `class`
/// statement alone is enough: a `classDef` no entity uses still has no text form.
pub fn ascii_warnings(model: &ErModel, er: &Prepared<'_>) -> Vec<Diagnostic> {
    let style = model.has_style
        || er.groups.iter().any(|g| styled(&g.style))
        || er.entities.iter().any(|e| styled(&e.style));
    let accessibility = model.has_acc || !model.acc_title.is_empty() || !model.acc_descr.is_empty();
    let mut out = Vec::new();
    for (found, what) in [
        (style, "colours and styles (style, classDef, class)"),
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
