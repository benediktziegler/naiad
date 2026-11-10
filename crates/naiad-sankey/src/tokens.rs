// Ported from @mermaid-js/diagram-sankey 13.0.0-alpha.1, `src/parser/tokens.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Sankey token kinds. They mirror the terminals of v12's `sankey.jison`. A line break (a run
//! of them, which v12 collapsed into one) is the shared `kind::NEWLINE`; `kind::ERROR` marks a
//! run of characters outside printable ASCII, where jison's rules matched the empty string
//! forever.

use naiad_core::parser_kit::{FIRST_DIAGRAM_KIND, KindSet, kind};

const F: u16 = FIRST_DIAGRAM_KIND;

/// `sankey-beta` or `sankey` (ASCII case-insensitive, word-bounded), in INITIAL only.
pub const SANKEY: u16 = F;
/// `,` outside a quoted field.
pub const COMMA: u16 = F + 1;
/// The `"` opening a quoted field.
pub const OPEN_QUOTE: u16 = F + 2;
/// The `"` closing a quoted field: one not followed by another `"`.
pub const CLOSE_QUOTE: u16 = F + 3;
/// `{TEXTDATA}+`: a field outside quotes, blanks included, up to a `,`, `"`, line break, or a
/// character outside printable ASCII.
pub const TEXT: u16 = F + 4;
/// The inside of a quoted field: `{TEXTDATA}`, `,`, line breaks and `""` pairs, as written.
/// Zero-width when the text ends inside the quotes.
pub const ESCAPED_TEXT: u16 = F + 5;
/// jison's `<<EOF>>` `EOF`: zero-width, at the end of the text, outside quotes.
pub const EOF: u16 = F + 6;

/// Trivia for the parser: comments, directives and dropped `;`.
pub const TRIVIA: KindSet = KindSet::of(&[kind::COMMENT, kind::DIRECTIVE, kind::SPACE]);
