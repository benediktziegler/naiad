// Ported from @mermaid-js/diagram-mindmap 13.0.0-alpha.1, `src/parser/tokens.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Mindmap token kinds. They mirror the terminals of v12's `mindmap.jison`; the kinds jison
//! returns no token for (`:::`, `::icon(`, the quotes of a string, …) are kinds of their own.

use naiad_core::parser_kit::FIRST_DIAGRAM_KIND;

const F: u16 = FIRST_DIAGRAM_KIND;

/// `mindmap` (case-insensitive, word-bounded).
pub const MINDMAP: u16 = F;
/// `\s*%%.*`, or `[\s]+[\n]`: blanks up to the last line break of their run.
pub const SPACE_LINE: u16 = F + 1;
/// `[\s]+` holding no line break: the indent before a node.
pub const SPACE_LIST: u16 = F + 2;
/// `[^\(\[\n\)\{\}]+`: a node id.
pub const NODE_ID: u16 = F + 3;
/// A shape opener: `-)`, `(-`, `))`, `)`, `((`, `{{`, `(` or `[`.
pub const NODE_DSTART: u16 = F + 4;
/// A node's text.
pub const NODE_DESCR: u16 = F + 5;
/// A shape closer: `))`, `)`, `]`, `}}`, `(-`, `-)`, `((` or `(`.
pub const NODE_DEND: u16 = F + 6;
/// `::icon(`.
pub const ICON_START: u16 = F + 7;
/// `[^\)]+` after `::icon(`.
pub const ICON: u16 = F + 8;
/// The `)` closing `::icon(`.
pub const ICON_END: u16 = F + 9;
/// `:::`.
pub const CLASS_START: u16 = F + 10;
/// `.+` after `:::`.
pub const CLASS: u16 = F + 11;
/// The line break right after a bare `:::`.
pub const CLASS_END: u16 = F + 12;
/// `"` opening a string in a shape.
pub const STRING_START: u16 = F + 13;
/// `"` closing it.
pub const STRING_END: u16 = F + 14;
/// A quote then a backtick, opening a markdown string in a shape.
pub const MD_STRING_START: u16 = F + 15;
/// A backtick then a quote, closing it.
pub const MD_STRING_END: u16 = F + 16;
/// jison's `<<EOF>>` `EOF`: zero-width, at the end of the text, outside a shape.
pub const EOF: u16 = F + 17;
