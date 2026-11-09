// Ported from @mermaid-js/diagram-journey 13.0.0-alpha.1, `src/parser/tokens.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Journey token kinds. They mirror the terminals of v12's `journey.jison`.

#![allow(missing_docs)]

use naiad_core::parser_kit::FIRST_DIAGRAM_KIND as F;

/// The `journey` keyword.
pub const JOURNEY: u16 = F;
/// `title\s[^#\n;]+`: the keyword and its text, one token.
pub const TITLE: u16 = F + 1;
pub const ACC_TITLE: u16 = F + 2;
pub const ACC_TITLE_VALUE: u16 = F + 3;
pub const ACC_DESCR: u16 = F + 4;
pub const ACC_DESCR_VALUE: u16 = F + 5;
/// `accDescr\s*{` (jison returns no token for it).
pub const ACC_DESCR_MULTILINE: u16 = F + 6;
pub const ACC_DESCR_MULTILINE_VALUE: u16 = F + 7;
/// The `}` closing a multi-line description (jison returns no token).
pub const ACC_DESCR_MULTILINE_END: u16 = F + 8;
/// `section\s[^#:\n;]+`: the keyword and its name, one token.
pub const SECTION: u16 = F + 9;
/// `[^#:\n;]+`.
pub const TASK_NAME: u16 = F + 10;
/// `:[^#\n;]+`.
pub const TASK_DATA: u16 = F + 11;
/// A `:` with nothing after it on the line.
pub const COLON: u16 = F + 12;
/// jison's `<<EOF>>` terminal, zero-width at the end of the source.
pub const EOF: u16 = F + 13;
/// jison's `INVALID` (`.`, in practice a `;`).
pub const INVALID: u16 = F + 14;
