// Ported from @mermaid-js/diagram-packet 13.0.0-beta.5, `src/label-source.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! How a field label or the title is read (#1368), in SVG and in text alike.

use naiad_core::text::LabelSource;
use naiad_core::theme::Theme;

use crate::model::Field;

/// A field's label as the label rule reads it: a field the parser marked as a markdown string
/// is read as markdown without its backticks. A plain label with an emphasis pair gives the
/// render its `MARKDOWN_NOT_READ` warning.
pub fn field_source(field: &Field, theme: &Theme) -> LabelSource {
    if field.markdown {
        let inner = field
            .label
            .get(1..field.label.len().saturating_sub(1))
            .unwrap_or("");
        theme.read_label(inner, true)
    } else {
        theme.read_label(&field.label, false)
    }
}

/// The title as the label rule reads it: it keeps its quotes, so the handler finds a markdown
/// string in it itself.
pub fn title_source(title: &str, theme: &Theme) -> LabelSource {
    theme.read_label(title, false)
}
