// Ported from @mermaid-js/diagram-venn 13.0.0-alpha.2, `src/parser/tokens.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Venn token kinds. They mirror the terminals of v12's `venn.jison`; the `text` after an
//! indent, which jison returns no token for, is a kind of its own.

use naiad_core::parser_kit::FIRST_DIAGRAM_KIND;

const F: u16 = FIRST_DIAGRAM_KIND;

/// `venn-beta` (case-insensitive, then `\b`).
pub const VENN: u16 = F;
/// `title`, one `\s` (a line break too), then `[^#\n;]+`: the whole token, keyword included.
pub const TITLE: u16 = F + 1;
/// `set` (case-insensitive, then `\b`).
pub const SET: u16 = F + 2;
/// `union` (case-insensitive, then `\b`).
pub const UNION: u16 = F + 3;
/// `text` (case-insensitive, then `\b`) that does not follow an [`INDENT_TEXT`].
pub const TEXT: u16 = F + 4;
/// `style` (case-insensitive, then `\b`).
pub const STYLE: u16 = F + 5;
/// The blanks at a line start before `text` while indent mode is on.
pub const INDENT_TEXT: u16 = F + 6;
/// The `text` right after an [`INDENT_TEXT`] (jison returns no token for it).
pub const INDENT_TEXT_KEYWORD: u16 = F + 7;
/// `["…"]`; its text is the inside.
pub const QUOTED_LABEL: u16 = F + 8;
/// `[…]`; its text is the inside, trimmed.
pub const LABEL: u16 = F + 9;
/// `[+-]?(\d+(\.\d+)?|\.\d+)`.
pub const NUMERIC: u16 = F + 10;
/// `#` and three to eight hex digits.
pub const HEX_COLOR: u16 = F + 11;
/// `rgba(` four numbers `)`.
pub const RGBA_COLOR: u16 = F + 12;
/// `rgb(` three numbers `)`.
pub const RGB_COLOR: u16 = F + 13;
/// `[A-Za-z_][A-Za-z0-9\-_]*`.
pub const IDENTIFIER: u16 = F + 14;
/// `"[^"]*"`, quotes kept.
pub const STRING: u16 = F + 15;
/// `,`.
pub const COMMA: u16 = F + 16;
/// `:`.
pub const COLON: u16 = F + 17;
/// jison's `<<EOF>>`: zero-width, at the end of the text.
pub const EOF: u16 = F + 18;
