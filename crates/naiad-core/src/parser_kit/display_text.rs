// Ported from @mermaid-js/shared 13.0.0-beta.5, `src/parser/display-text.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The text of a source range as v12 drew it, for the diagrams whose renderer turned
//! `#name;` / `#123;` codes into characters and wrote every other text as is.

use super::{SourceView, cook, string};

const AMP: u16 = b'&' as u16;
const HASH: u16 = b'#' as u16;

/// An `&` the author wrote, held back while the codes are decoded: U+FDD0, a code point
/// Unicode keeps out of text, so no reference starts at it.
const TYPED_AMP: char = '\u{FDD0}';

/// The text of the source range `[start, end)` as v12 drew it: v12's lexer's text (`cook()`),
/// with each `#name;` / `#123;` code written as its character. v12 turned a code into a
/// placeholder, wrote the text with `.text()` and turned the placeholders into `&name;` in the
/// SVG markup, so the page showed the character; an `&name;` the author wrote was escaped by
/// `.text()` and shows as written. `cook()` gives both as `&name;`, so each `&` the author
/// wrote is held back while the references `cook()` made are decoded. A name core does not
/// know (`#y;`) stays as written.
///
/// `convert` is the token's value conversion (unquoting, `\n`). It runs on the cooked text
/// before the codes are decoded, as v12 ran it on its placeholders, so a `#bsol;` or a
/// `#quot;` is a character of the value, never an escape or a closing quote.
pub fn display_text(
    src: &[u16],
    start: usize,
    end: usize,
    view: &SourceView,
    convert: impl Fn(&str) -> String,
) -> String {
    let end = end.min(src.len());
    let start = start.min(end);
    let piece = |a: usize, b: usize| string(&cook(src, a, b, view));
    if !src[start..end].contains(&HASH) {
        return convert(&piece(start, end));
    }
    let mut out = String::new();
    let mut from = start;
    for (p, &unit) in src.iter().enumerate().take(end).skip(start) {
        if unit != AMP {
            continue;
        }
        // The `&` itself through cook(), which drops it inside a removed span.
        out.push_str(&piece(from, p));
        out.push_str(&piece(p, p + 1).replacen('&', &TYPED_AMP.to_string(), 1));
        from = p + 1;
    }
    out.push_str(&piece(from, end));
    crate::text::decode_entities(&convert(&out)).replace(TYPED_AMP, "&")
}
