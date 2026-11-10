// Ported from @mermaid-js/diagram-info 13.0.0-alpha.1, `src/parser/tokens.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Info token kinds. They mirror the terminals of v12's Langium `info.langium` (with
//! `common.langium`).

use naiad_core::parser_kit::{FIRST_DIAGRAM_KIND, KindSet, kind};

const F: u16 = FIRST_DIAGRAM_KIND;

/// The `showInfo` keyword.
pub const SHOW_INFO: u16 = F;
/// The `info` keyword.
pub const INFO: u16 = F + 1;
/// `accDescr: …` to `%%` or the line end, or `accDescr {…}`, with the blanks before it.
pub const ACC_DESCR: u16 = F + 2;
/// `accTitle: …` to `%%` or the line end, with the blanks before it.
pub const ACC_TITLE: u16 = F + 3;
/// `title …` to `%%` or the line end, with the blanks before it.
pub const TITLE: u16 = F + 4;
/// A `---` … `---` block in the body: trivia, like comments.
pub const YAML: u16 = F + 5;

/// Trivia for the parser: comments, directives, blanks and YAML blocks.
pub const TRIVIA: KindSet = KindSet::of(&[kind::COMMENT, kind::DIRECTIVE, kind::SPACE, YAML]);
