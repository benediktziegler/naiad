// Ported from @mermaid-js/diagram-treemap 13.0.0-alpha.1, `src/parser/tokens.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Treemap token kinds. They mirror the terminals of v12's Langium `treemap.langium` (which
//! does not import `common.langium`).

use naiad_core::parser_kit::{FIRST_DIAGRAM_KIND, KindSet, kind};

const F: u16 = FIRST_DIAGRAM_KIND;

/// `accDescr: …` to `%%` or the line end, or `accDescr {…}`, with the blanks before it.
pub const ACC_DESCR: u16 = F;
/// `accTitle: …` to `%%` or the line end, with the blanks before it.
pub const ACC_TITLE: u16 = F + 1;
/// `title …` to `%%` or the line end (or `title` alone), with the blanks before it.
pub const TITLE: u16 = F + 2;
/// `treemap-beta` or `treemap`, with no boundary (`treemapx` is the keyword, then `x`).
pub const TREEMAP_KEYWORD: u16 = F + 3;
/// `classDef`, blanks or line breaks, a name of two or more `[A-Za-z0-9_]` characters, then
/// optionally blanks or line breaks and the rest of that line up to `;`, and the `;`.
pub const CLASS_DEF: u16 = F + 4;
/// `:::`.
pub const STYLE_SEPARATOR: u16 = F + 5;
/// `:`.
pub const SEPARATOR: u16 = F + 6;
/// `,`.
pub const COMMA: u16 = F + 7;
/// A run of blanks (`[ \t]+`), anywhere.
pub const INDENTATION: u16 = F + 8;
/// A name: `[A-Za-z_][A-Za-z0-9_]*`.
pub const ID: u16 = F + 9;
/// `[0-9_.,]+`.
pub const NUMBER: u16 = F + 10;
/// `"…"` or `'…'`: no escapes, may span lines.
pub const STRING: u16 = F + 11;

/// Trivia for the parser: comments, directives and blanks. Line breaks are not trivia: the
/// parser reads them for its diagnostics.
pub const TRIVIA: KindSet = KindSet::of(&[kind::COMMENT, kind::DIRECTIVE, kind::SPACE]);
