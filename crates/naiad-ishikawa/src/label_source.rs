// Ported from @mermaid-js/diagram-ishikawa 13.0.0-beta.5, `src/label-source.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! How the effect, a cause or a sub-cause is read (#1368), in SVG and in text alike.

use naiad_core::text::LabelSource;
use naiad_core::theme::Theme;

/// The parser keeps each line as written, so the handler finds a line that is wholly a quoted
/// markdown string itself; with `markdownAlwaysOn` every line is markdown. A plain line that
/// holds an emphasis pair gives the render its `MARKDOWN_NOT_READ` warning.
pub fn ishikawa_label_source(text: &str, theme: &Theme) -> LabelSource {
    theme.read_label(text, false)
}
