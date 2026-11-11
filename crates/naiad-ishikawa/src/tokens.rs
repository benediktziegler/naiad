// Ported from @mermaid-js/diagram-ishikawa 13.0.0-alpha.1, `src/parser/tokens.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Ishikawa token kinds. They mirror the terminals of v12's `ishikawa.jison`; a lone line
//! break is the shared `kind::NEWLINE` (jison's `NL`).

use naiad_core::parser_kit::FIRST_DIAGRAM_KIND;

const F: u16 = FIRST_DIAGRAM_KIND;

/// `ishikawa-beta` or `ishikawa` (case-insensitive, ASCII letters only, then `\b`), wherever
/// a token starts.
pub const ISHIKAWA: u16 = F;
/// `\s*%%.*`: a `%%` comment v12's comment removal left, with the blanks and line breaks
/// before it.
pub const COMMENT_LINE: u16 = F + 1;
/// `[\s]+[\n]`: a blank run through its last line break (a line break not first in it).
pub const SPACE_LINE: u16 = F + 2;
/// `[\s]+` with no line break: a line's indent, or the blanks after the keyword.
pub const SPACE_LIST: u16 = F + 3;
/// `[^\n]+`: the rest of the line.
pub const TEXT: u16 = F + 4;
/// jison's `<<EOF>>` `EOF`: zero-width, at the end of the text.
pub const EOF: u16 = F + 5;
