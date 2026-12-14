// Ported from @mermaid-js/diagram-architecture 13.0.0-beta.4, `src/parser/tokens.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Architecture token kinds. They mirror the terminals and keywords of v12's Langium
//! `architecture.langium` (with `arch.langium` and `common.langium`).

use naiad_core::parser_kit::{FIRST_DIAGRAM_KIND, KindSet, kind};

const F: u16 = FIRST_DIAGRAM_KIND;

/// The `architecture-beta` header keyword. No boundary, but a longer ID wins over it.
pub const ARCHITECTURE_BETA: u16 = F;
/// The `junction` keyword. Like every word keyword, a longer ID wins over it.
pub const JUNCTION: u16 = F + 1;
/// `service`.
pub const SERVICE: u16 = F + 2;
/// `column`.
pub const COLUMN: u16 = F + 3;
/// `group`.
pub const GROUP: u16 = F + 4;
/// `align`.
pub const ALIGN: u16 = F + 5;
/// `row`.
pub const ROW: u16 = F + 6;
/// `--`, unless a YAML block starts there.
pub const DASH_DASH: u16 = F + 7;
/// `in`.
pub const IN: u16 = F + 8;
/// `:`.
pub const COLON: u16 = F + 9;
/// `-` that starts no `--` or YAML block (the ends of `-[label]-`).
pub const DASH: u16 = F + 10;
/// `L`, `R`, `T` or `B` (ARROW_DIRECTION), even at the start of a name (`Backend`).
pub const DIRECTION: u16 = F + 11;
/// `{group}` (ARROW_GROUP).
pub const ARROW_GROUP: u16 = F + 12;
/// `<` or `>` (ARROW_INTO).
pub const ARROW_INTO: u16 = F + 13;
/// `accDescr: …` to `%%` or the line end, or `accDescr {…}`, with the blanks before it.
pub const ACC_DESCR: u16 = F + 14;
/// `accTitle: …` to `%%` or the line end, with the blanks before it.
pub const ACC_TITLE: u16 = F + 15;
/// `title …` to `%%` or the line end (or `title` alone), with the blanks before it.
pub const TITLE: u16 = F + 16;
/// A `"…"` or `'…'` string; `\` escapes any character but a line end (a text icon).
pub const STRING: u16 = F + 17;
/// `[\w]([-\w]*\w)?`, ASCII only.
pub const ID: u16 = F + 18;
/// A `---` … `---` block in the body. Hidden in v12: trivia, like comments.
pub const YAML: u16 = F + 19;
/// `(` `[\w:-]+` `)` (ARCH_ICON).
pub const ICON: u16 = F + 20;
/// `[` a quoted string, or a run with no bracket or line break, `]` (ARCH_TITLE).
pub const LABEL: u16 = F + 21;
/// The `architecture` header keyword (D812), as the first word of the text only: after it the
/// word is an `ID` (D902). No boundary, but a longer ID wins over it.
pub const ARCHITECTURE: u16 = F + 22;

/// The word keywords, in longest-first order (`architecture-beta` before `architecture`); each
/// gives way to an ID that matches longer (`architectures`, `architecture-betax`, `services`,
/// `rows`, `inx`), never to one of equal length.
pub const KEYWORDS: [(&str, u16); 9] = [
    ("architecture-beta", ARCHITECTURE_BETA),
    ("architecture", ARCHITECTURE),
    ("junction", JUNCTION),
    ("service", SERVICE),
    ("column", COLUMN),
    ("group", GROUP),
    ("align", ALIGN),
    ("row", ROW),
    ("in", IN),
];

/// Trivia for the parser: comments, directives, blanks and YAML blocks.
pub const TRIVIA: KindSet = KindSet::of(&[kind::COMMENT, kind::DIRECTIVE, kind::SPACE, YAML]);
