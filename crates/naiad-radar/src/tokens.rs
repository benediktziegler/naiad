// Ported from @mermaid-js/diagram-radar 13.0.0, `src/parser/tokens.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Radar token kinds. They mirror the terminals and keywords of v12's Langium `radar.langium`
//! (with `common.langium`).

use naiad_core::parser_kit::{FIRST_DIAGRAM_KIND, KindSet, kind};

const F: u16 = FIRST_DIAGRAM_KIND;

/// The `radar-beta:` header keyword (no boundary).
pub const HEADER_COLON: u16 = F;
/// The `radar-beta` header keyword, followed by a blank, `%%` or the end.
pub const HEADER: u16 = F + 1;
/// `showLegend`. Like every word keyword, a longer name wins over it.
pub const SHOW_LEGEND: u16 = F + 2;
/// `graticule`.
pub const GRATICULE: u16 = F + 3;
/// `curve`.
pub const CURVE: u16 = F + 4;
/// `ticks`.
pub const TICKS: u16 = F + 5;
/// `axis`.
pub const AXIS: u16 = F + 6;
/// `max`.
pub const MAX: u16 = F + 7;
/// `min`.
pub const MIN: u16 = F + 8;
/// `:`.
pub const COLON: u16 = F + 9;
/// `,`.
pub const COMMA: u16 = F + 10;
/// `[`.
pub const LBRACKET: u16 = F + 11;
/// `]`.
pub const RBRACKET: u16 = F + 12;
/// `{`.
pub const LBRACE: u16 = F + 13;
/// `}`.
pub const RBRACE: u16 = F + 14;
/// `circle` or `polygon`, even at the start of a longer name.
pub const GRATICULE_VALUE: u16 = F + 15;
/// `true` or `false`, even at the start of a longer name.
pub const BOOLEAN: u16 = F + 16;
/// `accDescr: …` to `%%` or the line end, or `accDescr {…}`, with the blanks before it.
pub const ACC_DESCR: u16 = F + 17;
/// `accTitle: …` to `%%` or the line end, with the blanks before it.
pub const ACC_TITLE: u16 = F + 18;
/// `title …` to `%%` or the line end (or `title` alone), with the blanks before it.
pub const TITLE: u16 = F + 19;
/// `[0-9]+\.[0-9]+` not followed by `.`, or `0`, or `[1-9][0-9]*` not followed by `.`.
pub const NUMBER: u16 = F + 20;
/// A `"…"` or `'…'` string; `\` escapes any character but a line end.
pub const STRING: u16 = F + 21;
/// A name: `[\w]([-\w]*\w)?`, ASCII only.
pub const ID: u16 = F + 22;
/// A `---` … `---` block in the body: trivia, like comments.
pub const YAML: u16 = F + 23;
/// The bare `radar` header keyword at the diagram start (D946); an ID after it.
pub const RADAR: u16 = F + 24;

/// Trivia for the parser: comments, directives, blanks and YAML blocks.
pub const TRIVIA: KindSet = KindSet::of(&[kind::COMMENT, kind::DIRECTIVE, kind::SPACE, YAML]);
