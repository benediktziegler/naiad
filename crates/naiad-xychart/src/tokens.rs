// Ported from @mermaid-js/diagram-xychart 13.0.0-alpha.2, `src/parser/tokens.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! XY chart token kinds. They mirror the terminals of v12's `xychart.jison`.

#![allow(missing_docs)]

use naiad_core::parser_kit::FIRST_DIAGRAM_KIND as F;

/// `xychart` or `xychart-beta` (keywords: a trailing `\b`).
pub const XY_CHART: u16 = F;
/// `vertical` or `horizontal`, with no `\b`: `verticalx` is this and `x`.
pub const CHART_ORIENTATION: u16 = F + 1;
/// `title` (a keyword: `title\b`). Its text is lexed as ordinary tokens.
pub const TITLE: u16 = F + 2;
/// `x-axis` (a keyword), which enters the `axis_data` state.
pub const X_AXIS: u16 = F + 3;
/// `y-axis` (a keyword), which enters the `axis_data` state.
pub const Y_AXIS: u16 = F + 4;
/// `line` (a keyword), which enters the `data` state.
pub const LINE: u16 = F + 5;
/// `bar` (a keyword), which enters the `data` state.
pub const BAR: u16 = F + 6;
/// `accTitle:` with the blanks around the colon.
pub const ACC_TITLE: u16 = F + 7;
/// The rest of the line after `accTitle:` (`;` and `#` included).
pub const ACC_TITLE_VALUE: u16 = F + 8;
/// `accDescr:` with the blanks around the colon.
pub const ACC_DESCR: u16 = F + 9;
pub const ACC_DESCR_VALUE: u16 = F + 10;
/// `accDescr {` with its blanks (jison returns no token for it).
pub const ACC_DESCR_MULTILINE: u16 = F + 11;
pub const ACC_DESCR_MULTILINE_VALUE: u16 = F + 12;
/// The `}` closing `accDescr {` (jison returns no token for it).
pub const ACC_DESCR_MULTILINE_END: u16 = F + 13;
/// `[` (in `axis_data` and `data` it also enters the bracket's state).
pub const SQUARE_BRACES_START: u16 = F + 14;
/// `]` (in `axis_band_data` and `data_inner` it also leaves the state).
pub const SQUARE_BRACES_END: u16 = F + 15;
/// `-->` (in `axis_data` only).
pub const ARROW_DELIMITER: u16 = F + 16;
/// `[+-]?(\d+(\.\d+)?|\.\d+)` (in `axis_data` and `data_inner` only).
pub const NUMBER_WITH_DECIMAL: u16 = F + 17;
/// The literal text of v12's broken `md_string` rules (jison returns no token for it).
pub const DEAD_MD_RULE: u16 = F + 18;
/// The opening `"` of a string (jison returns no token for it).
pub const STRING_START: u16 = F + 19;
/// The text of a string, `[^"]*`: line breaks included, possibly empty.
pub const STR: u16 = F + 20;
/// The closing `"` of a string (jison returns no token for it).
pub const STRING_END: u16 = F + 21;
pub const ALPHA: u16 = F + 22;
pub const COLON: u16 = F + 23;
pub const PLUS: u16 = F + 24;
pub const COMMA: u16 = F + 25;
pub const EQUALS: u16 = F + 26;
pub const MULT: u16 = F + 27;
/// `#` (jison's `BRKT`).
pub const BRKT: u16 = F + 28;
pub const UNDERSCORE: u16 = F + 29;
pub const DOT: u16 = F + 30;
pub const AMP: u16 = F + 31;
pub const MINUS: u16 = F + 32;
pub const NUM: u16 = F + 33;
/// A run of `\s` no earlier rule took, line breaks included (jison skips it).
pub const BLANKS: u16 = F + 34;
pub const SEMI: u16 = F + 35;
/// jison's `<<EOF>>` `EOF`: zero-width, at the end of the text.
pub const EOF: u16 = F + 36;
