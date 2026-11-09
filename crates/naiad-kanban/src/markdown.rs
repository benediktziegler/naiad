// Ported from mermaid 12.3.0, the label part of `src/rendering-util/createText.ts`
// (`createText` with HTML labels, `addHtmlSpan`) and `shapes/util.ts` (`labelHelper`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! A kanban label, as the HTML v12 draws for it, in naiad's label syntax.

use naiad_core::v12::decode_entities;
use naiad_marked::{Marked, html};

/// The label a browser shows for a node's label (as the DB keeps it): for items,
/// `labelHelper`'s `sanitizeText(decodeEntities(label))` (sections, drawn by
/// `kanbanSection`, pass the label as it is), then `markdownToHTML`, `decodeEntities`,
/// `replaceIconSubstring` and `addHtmlSpan`'s `sanitizeText`, read as the browser reads the
/// span. Labels marked cannot read within its limits are drawn as plain paragraphs.
pub fn to_label(label: &str, section: bool, marked: &mut Marked) -> String {
    let text = if section {
        label.to_owned()
    } else {
        html::purify(&decode_entities(label))
    };
    let markup = marked
        .to_html(&text, true)
        .unwrap_or_else(|| plain_paragraph(&text));
    let markup = html::replace_icons(&decode_entities(&markup));
    html::to_label(&html::purify(&markup))
}

/// A paragraph of `text` with its line breaks, as `markdownToHTML` writes plain text.
fn plain_paragraph(text: &str) -> String {
    let mut out = String::from("<p>");
    let mut rest = text.trim_matches('\n');
    while let Some(i) = rest.find('\n') {
        out.push_str(&rest[..i]);
        out.push_str("<br/>");
        rest = rest[i + 1..].trim_start_matches(' ');
    }
    out.push_str(rest);
    out.push_str("</p>");
    out
}
