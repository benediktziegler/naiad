// Ported from @mermaid-js/diagram-packet 13.0.0-alpha.1, `src/parser/tokens.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Packet token kinds. They mirror the token types of v12's Langium `packet.langium` (with
//! `common.langium`).

use naiad_core::parser_kit::{FIRST_DIAGRAM_KIND, KindSet, kind};

const F: u16 = FIRST_DIAGRAM_KIND;

/// The `packet-beta` keyword (no boundary after it in v12).
pub const PACKET_BETA: u16 = F;
/// The `packet` keyword, followed by `%%`, a blank or the end.
pub const PACKET: u16 = F + 1;
/// `-` between the two ends of a range.
pub const DASH: u16 = F + 2;
/// `+` before a bit count.
pub const PLUS: u16 = F + 3;
/// `:`.
pub const COLON: u16 = F + 4;
/// `accDescr: …` to `%%` or the line end, or `accDescr {…}`, with the blanks before it.
pub const ACC_DESCR: u16 = F + 5;
/// `accTitle: …` to `%%` or the line end, with the blanks before it.
pub const ACC_TITLE: u16 = F + 6;
/// `title …` to `%%` or the line end, with the blanks before it.
pub const TITLE: u16 = F + 7;
/// A bit number or count: `0`, or `[1-9][0-9]*` not followed by `.`.
pub const INT: u16 = F + 8;
/// A `"…"` or `'…'` string; `\` escapes any character but a line end.
pub const STRING: u16 = F + 9;
/// A `---` … `---` block in the body: trivia, like comments.
pub const YAML: u16 = F + 10;

/// Trivia for the parser: comments, directives, blanks and YAML blocks.
pub const TRIVIA: KindSet = KindSet::of(&[kind::COMMENT, kind::DIRECTIVE, kind::SPACE, YAML]);
