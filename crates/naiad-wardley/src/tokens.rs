// Ported from @mermaid-js/diagram-wardley 13.0.0-alpha.1, `src/parser/tokens.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Wardley token kinds. They mirror the terminals and keywords of v12's Langium
//! `wardley.langium` (with `common.langium`).

use naiad_core::parser_kit::{FIRST_DIAGRAM_KIND, KindSet, kind};

const F: u16 = FIRST_DIAGRAM_KIND;

/// `[`.
pub const LBRACKET: u16 = F;
/// `,`.
pub const COMMA: u16 = F + 1;
/// `]`.
pub const RBRACKET: u16 = F + 2;
/// `@`.
pub const AT: u16 = F + 3;
/// `/`.
pub const SLASH: u16 = F + 4;
/// `(`.
pub const LPAREN: u16 = F + 5;
/// `)`.
pub const RPAREN: u16 = F + 6;
/// A `-` that starts no `->`, `-->`, `-.->` or YAML block (label offsets: `[-60, 35]`).
pub const DASH: u16 = F + 7;
/// `{`.
pub const LBRACE: u16 = F + 8;
/// `}`.
pub const RBRACE: u16 = F + 9;
/// `[0-9]+\.[0-9]+`: a decimal, never an integer.
pub const DECIMAL: u16 = F + 10;
/// `->`.
pub const ARROW: u16 = F + 11;
/// `+<>`, `+>` or `+<`.
pub const LINK_PORT: u16 = F + 12;
/// `-->`, `-.->`, `>`, or `+'…'` then `<>`, `<` or `>`.
pub const LINK_ARROW: u16 = F + 13;
/// `;` and the rest of the line (at least one character).
pub const LINK_LABEL: u16 = F + 14;
/// `build`, `buy`, `outsource` or `market`, even at the start of a longer name.
pub const STRATEGY: u16 = F + 15;
/// The `wardley-beta` header keyword. Like every keyword below, it has no word boundary.
pub const WARDLEY_BETA: u16 = F + 16;
/// `size`.
pub const SIZE: u16 = F + 17;
/// `evolution`.
pub const EVOLUTION: u16 = F + 18;
/// `anchor`.
pub const ANCHOR: u16 = F + 19;
/// `component`.
pub const COMPONENT: u16 = F + 20;
/// `label`.
pub const LABEL: u16 = F + 21;
/// `inertia`.
pub const INERTIA: u16 = F + 22;
/// `evolve`.
pub const EVOLVE: u16 = F + 23;
/// `pipeline`.
pub const PIPELINE: u16 = F + 24;
/// `note`.
pub const NOTE: u16 = F + 25;
/// `annotations`.
pub const ANNOTATIONS: u16 = F + 26;
/// `annotation`.
pub const ANNOTATION: u16 = F + 27;
/// `accelerator`.
pub const ACCELERATOR: u16 = F + 28;
/// `deaccelerator`.
pub const DEACCELERATOR: u16 = F + 29;
/// A name of letters, digits, `_()&`, `-` not before `>`, and inner blank runs.
pub const NAME: u16 = F + 30;
/// `accDescr: …` to `%%` or the line end, or `accDescr {…}`.
pub const ACC_DESCR: u16 = F + 31;
/// `accTitle: …` to `%%` or the line end.
pub const ACC_TITLE: u16 = F + 32;
/// `title …` to `%%` or the line end, or `title` before a line break.
pub const TITLE: u16 = F + 33;
/// `0`, or `[1-9][0-9]*` not followed by `.`.
pub const INT: u16 = F + 34;
/// A `"…"` or `'…'` string; `\` escapes any character but a line end.
pub const STRING: u16 = F + 35;
/// `[\w]([-\w]*\w)?`, ASCII only: reached only where `Name` and `Int` are not.
pub const ID: u16 = F + 36;
/// A `---` … `---` block in the body: trivia, like comments.
pub const YAML: u16 = F + 37;

/// The keywords after the header, in Chevrotain's order: the first that starts the text wins.
pub const KEYWORDS: [(&str, u16); 13] = [
    ("size", SIZE),
    ("evolution", EVOLUTION),
    ("anchor", ANCHOR),
    ("component", COMPONENT),
    ("label", LABEL),
    ("inertia", INERTIA),
    ("evolve", EVOLVE),
    ("pipeline", PIPELINE),
    ("note", NOTE),
    ("annotations", ANNOTATIONS),
    ("annotation", ANNOTATION),
    ("accelerator", ACCELERATOR),
    ("deaccelerator", DEACCELERATOR),
];

/// The STRATEGY terminal's words, in its alternation's order.
pub const STRATEGIES: [&str; 4] = ["build", "buy", "outsource", "market"];

/// Trivia for the parser: comments, directives, blanks and YAML blocks.
pub const TRIVIA: KindSet = KindSet::of(&[kind::COMMENT, kind::DIRECTIVE, kind::SPACE, YAML]);
