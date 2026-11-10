// Ported from @mermaid-js/diagram-quadrant 13.0.0-alpha.2, `src/parser/tokens.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Quadrant token kinds. They mirror the terminals of v12's `quadrant.jison`.

#![allow(missing_docs)]

use naiad_core::parser_kit::FIRST_DIAGRAM_KIND as F;

/// `quadrantChart`, with the spaces around it.
pub const QUADRANT: u16 = F;
/// `title` (a keyword: `title\b`).
pub const TITLE: u16 = F + 1;
/// The rest of the line after `title`, as written.
pub const TITLE_VALUE: u16 = F + 2;
/// `accTitle:` with the blanks around the colon.
pub const ACC_TITLE: u16 = F + 3;
pub const ACC_TITLE_VALUE: u16 = F + 4;
/// `accDescr:` with the blanks around the colon.
pub const ACC_DESCR: u16 = F + 5;
pub const ACC_DESCR_VALUE: u16 = F + 6;
/// `accDescr {` (jison returns no token for it).
pub const ACC_DESCR_MULTILINE: u16 = F + 7;
pub const ACC_DESCR_MULTILINE_VALUE: u16 = F + 8;
/// The `}` closing `accDescr {` (jison returns no token for it).
pub const ACC_DESCR_MULTILINE_END: u16 = F + 9;
/// `x-axis`, with the spaces around it.
pub const X_AXIS: u16 = F + 10;
/// `y-axis`, with the spaces around it.
pub const Y_AXIS: u16 = F + 11;
/// `-->` (two or more dashes), with the spaces around it.
pub const AXIS_TEXT_DELIMITER: u16 = F + 12;
pub const QUADRANT_1: u16 = F + 13;
pub const QUADRANT_2: u16 = F + 14;
pub const QUADRANT_3: u16 = F + 15;
pub const QUADRANT_4: u16 = F + 16;
/// `classDef` (a keyword: `classDef\b`).
pub const CLASS_DEF: u16 = F + 17;
/// The opening quote and backtick of a markdown string (no jison token).
pub const MD_STRING_START: u16 = F + 18;
pub const MD_STR: u16 = F + 19;
/// The closing backtick and quote of a markdown string (no jison token).
pub const MD_STRING_END: u16 = F + 20;
/// The opening `"` of a string (no jison token).
pub const STRING_START: u16 = F + 21;
pub const STR: u16 = F + 22;
/// The closing `"` of a string (no jison token).
pub const STRING_END: u16 = F + 23;
/// `:::` (no jison token).
pub const CLASS_MARKER: u16 = F + 24;
/// The class name after `:::` (`\w+`).
pub const CLASS_NAME: u16 = F + 25;
/// `:` and `[`, with the blanks (line breaks too) around them.
pub const POINT_START: u16 = F + 26;
/// The x coordinate, `(1)|(0(.\d+)?)` with the `.` unescaped.
pub const POINT_X: u16 = F + 27;
/// The `,` between the coordinates, with its blanks (no jison token).
pub const POINT_COMMA: u16 = F + 28;
pub const POINT_Y: u16 = F + 29;
/// The closing `]` and the blanks around it (no jison token).
pub const POINT_END: u16 = F + 30;
pub const ALPHA: u16 = F + 31;
/// A run of non-ASCII UTF-16 code units.
pub const UNICODE_TEXT: u16 = F + 32;
pub const COLON: u16 = F + 33;
pub const PLUS: u16 = F + 34;
pub const COMMA: u16 = F + 35;
pub const EQUALS: u16 = F + 36;
pub const MULT: u16 = F + 37;
/// `#` (jison's `BRKT`).
pub const BRKT: u16 = F + 38;
pub const UNDERSCORE: u16 = F + 39;
pub const DOT: u16 = F + 40;
pub const AMP: u16 = F + 41;
pub const MINUS: u16 = F + 42;
pub const NUM: u16 = F + 43;
/// One `\s` character that no earlier rule took.
pub const SPACE: u16 = F + 44;
pub const SEMI: u16 = F + 45;
pub const PUNCTUATION: u16 = F + 46;
/// jison's `<<EOF>>`: zero-width, at the end of the text.
pub const EOF: u16 = F + 47;
