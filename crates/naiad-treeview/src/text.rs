// Ported from @mermaid-js/diagram-treeview 13.0.0-alpha.1, `src/parser/text.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Small text helpers the box pass and the lexer share: v12's entity syntax. Text is UTF-16.

use naiad_core::parser_kit::{cu, is_word};

const HASH: u32 = b'#' as u32;
const SEMI: u32 = b';' as u32;

/// The end (after the `;`) of the entity `#\w+;` at `i`, or `None`. v12 turned each into a
/// placeholder before its parser ran, and its renderer turned that into `&name;`.
pub fn entity_at(text: &[u16], i: usize) -> Option<usize> {
    if cu(text, i) != HASH {
        return None;
    }
    let mut j = i + 1;
    while j < text.len() && is_word(cu(text, j)) {
        j += 1;
    }
    (j > i + 1 && cu(text, j) == SEMI).then_some(j + 1)
}

/// Whether the entity `text[i, end)` names a number (`#123;`).
pub fn numeric_entity(text: &[u16], i: usize, end: usize) -> bool {
    text[i + 1..end - 1]
        .iter()
        .all(|&c| (u16::from(b'0')..=u16::from(b'9')).contains(&c))
}

/// `text` with each entity `#name;` / `#123;` written `&name;` / `&#123;`; a name core cannot
/// decode stays `#name;` (D561).
pub fn amp_entities(text: &[u16]) -> Vec<u16> {
    if !text.contains(&(HASH as u16)) {
        return text.to_vec();
    }
    let mut out = Vec::with_capacity(text.len());
    let mut from = 0;
    let mut i = 0;
    while i < text.len() {
        if text[i] != HASH as u16 || i < from {
            i += 1;
            continue;
        }
        let Some(end) = entity_at(text, i) else {
            i += 1;
            continue;
        };
        let numeric = numeric_entity(text, i, end);
        // A name core cannot decode stays `#name;`, as the author wrote it (D561).
        if !numeric && !naiad_core::parser_kit::named_entity_known(&text[i + 1..end - 1]) {
            i = end;
            continue;
        }
        out.extend_from_slice(&text[from..i]);
        out.push(u16::from(b'&'));
        if numeric {
            out.push(HASH as u16);
        }
        out.extend_from_slice(&text[i + 1..end]);
        from = end;
        i = end;
    }
    out.extend_from_slice(&text[from..]);
    out
}
