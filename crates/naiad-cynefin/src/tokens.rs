// Ported from @mermaid-js/diagram-cynefin 13.0.0-alpha.2, `src/parser/tokens.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Cynefin token kinds. They mirror the terminals of v12's Langium `cynefin.langium` (with
//! `common.langium`).

use naiad_core::parser_kit::{FIRST_DIAGRAM_KIND, KindSet, kind};

const F: u16 = FIRST_DIAGRAM_KIND;

/// The `cynefin-beta:` header, a plain literal: anything may follow it.
pub const HEADER_COLON: u16 = F;
/// The `cynefin-beta` header, followed by `%%`, a blank or the end.
pub const HEADER: u16 = F + 1;
/// `-->`.
pub const ARROW: u16 = F + 2;
/// `:`.
pub const COLON: u16 = F + 3;
/// `complex`, `complicated`, `clear`, `chaotic` or `confusion`, with no word boundary.
pub const DOMAIN_NAME: u16 = F + 4;
/// `accDescr: …` to `%%` or the line end, or `accDescr {…}`, with the blanks before it.
pub const ACC_DESCR: u16 = F + 5;
/// `accTitle: …` to `%%` or the line end, with the blanks before it.
pub const ACC_TITLE: u16 = F + 6;
/// `title …` to `%%` or the line end, with the blanks before it.
pub const TITLE: u16 = F + 7;
/// A `"…"` or `'…'` string; `\` escapes any character but a line end.
pub const STRING: u16 = F + 8;
/// A `---` … `---` block in the body: trivia, like comments.
pub const YAML: u16 = F + 9;

/// Trivia for the parser: comments, directives, blanks and YAML blocks.
pub const TRIVIA: KindSet = KindSet::of(&[kind::COMMENT, kind::DIRECTIVE, kind::SPACE, YAML]);
