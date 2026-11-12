// Ported from @mermaid-js/diagram-block 13.0.0-alpha.1, `src/parser/tokens.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Block token kinds. They mirror the terminals of v12's `block.jison`; the kinds jison returns
//! no token for (the quotes of a string, `]>(` before a block arrow's directions, `accDescr {`
//! and its `}`) are kinds of their own.

use naiad_core::parser_kit::FIRST_DIAGRAM_KIND;

const F: u16 = FIRST_DIAGRAM_KIND;

/// `block-beta` or `block` (each then `\b`): the header, or an anonymous composite.
pub const BLOCK: u16 = F;
/// `block:` (no `\b`): a composite with an id.
pub const ID_BLOCK: u16 = F + 1;
/// `columns\s+auto\b` or `columns\s+\d+`; its text is the digits, or `-1` for `auto`.
pub const COLUMNS: u16 = F + 2;
/// `space:\d+` (text: the digits) or `space\b` (text: `1`).
pub const SPACE_BLOCK: u16 = F + 3;
/// `default\b` (no grammar rule takes it).
pub const DEFAULT: u16 = F + 4;
/// `linkStyle\b` (no grammar rule takes it).
pub const LINK_STYLE: u16 = F + 5;
/// `interpolate\b` (no grammar rule takes it).
pub const INTERPOLATE: u16 = F + 6;
/// `classDef\s+`.
pub const CLASS_DEF: u16 = F + 7;
/// `DEFAULT\s+` after `classDef`.
pub const DEFAULT_CLASS_DEF_ID: u16 = F + 8;
/// `\w+\s+` after `classDef`.
pub const CLASS_DEF_ID: u16 = F + 9;
/// The rest of a class definition's line.
pub const CLASS_DEF_STYLE_OPTS: u16 = F + 10;
/// `class\s+`.
pub const CLASS: u16 = F + 11;
/// `\w+(,\s*\w+)*` after `class`.
pub const CLASS_ENTITY_IDS: u16 = F + 12;
/// The rest of a `class` line.
pub const STYLE_CLASS: u16 = F + 13;
/// `style\s+`.
pub const STYLE: u16 = F + 14;
/// `\w+(,\s*\w+)*` after `style`.
pub const STYLE_ENTITY_IDS: u16 = F + 15;
/// The rest of a `style` line.
pub const STYLE_DEFINITION_DATA: u16 = F + 16;
/// `accTitle\s*:\s*`.
pub const ACC_TITLE: u16 = F + 17;
/// The rest of the line after `accTitle:`.
pub const ACC_TITLE_VALUE: u16 = F + 18;
/// `accDescr\s*:\s*`.
pub const ACC_DESCR: u16 = F + 19;
/// The rest of the line after `accDescr:`.
pub const ACC_DESCR_VALUE: u16 = F + 20;
/// `accDescr\s*{\s*` (jison returns no token for it).
pub const ACC_DESCR_MULTILINE: u16 = F + 21;
/// `[^}]*` after `accDescr {`.
pub const ACC_DESCR_MULTILINE_VALUE: u16 = F + 22;
/// The `}` closing `accDescr {`.
pub const ACC_DESCR_MULTILINE_END: u16 = F + 23;
/// `end\b\s*`.
pub const END: u16 = F + 24;
/// A shape opener.
pub const NODE_DSTART: u16 = F + 25;
/// A shape closer.
pub const NODE_DEND: u16 = F + 26;
/// `<[`, opening a block arrow.
pub const BLOCK_ARROW_START: u16 = F + 27;
/// `]>\s*(` in a block arrow (jison returns no token for it).
pub const ARROW_DIR_START: u16 = F + 28;
/// `,?\s*(right|left|x|y|up|down)\s*`.
pub const DIR: u16 = F + 29;
/// `)\s*` closing a block arrow's directions; its text is `]>`.
pub const BLOCK_ARROW_END: u16 = F + 30;
/// `[^\(\[\n\-\)\{\}\s\<\>:=]+`: an id.
pub const NODE_ID: u16 = F + 31;
/// jison's `<<EOF>>`: zero-width, at the end of the text, in INITIAL only.
pub const EOF: u16 = F + 32;
/// A quote opening a string.
pub const STRING_START: u16 = F + 33;
/// `[^"]*` in a string.
pub const STR: u16 = F + 34;
/// A quote closing a string.
pub const STRING_END: u16 = F + 35;
/// A quote then a backtick, opening a markdown string.
pub const MD_STRING_START: u16 = F + 36;
/// Text in a markdown string.
pub const MD_STR: u16 = F + 37;
/// A backtick then a quote, closing a markdown string.
pub const MD_STRING_END: u16 = F + 38;
/// An edge, with the blanks after it.
pub const LINK: u16 = F + 39;
/// `[xo<]?--`, `[xo<]?==` or `[xo<]?-.` and the blanks after it: an edge with a label.
pub const START_LINK: u16 = F + 40;
/// The quote opening the label of a [`START_LINK`].
pub const LINK_LABEL: u16 = F + 41;
/// `:\d+`: a span; its text is the digits.
pub const SIZE: u16 = F + 42;

/// v12 `typeStr2Type`: a shape's opener and closer; any other pair (or none) is `na`.
pub fn shape_type(type_str: Option<&str>) -> &'static str {
    match type_str.unwrap_or("") {
        "[]" => "square",
        "()" => "round",
        "(())" => "circle",
        ">]" => "rect_left_inv_arrow",
        "{}" => "diamond",
        "{{}}" => "hexagon",
        "([])" => "stadium",
        "[[]]" => "subroutine",
        "[()]" => "cylinder",
        "((()))" => "doublecircle",
        "[//]" => "lean_right",
        "[\\\\]" => "lean_left",
        "[/\\]" => "trapezoid",
        "[\\/]" => "inv_trapezoid",
        "<[]>" => "block_arrow",
        _ => "na",
    }
}
