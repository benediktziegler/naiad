// Ported from @mermaid-js/diagram-railroad 13.0.0-alpha.1, `src/parser/tokens.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Railroad token kinds, one set shared by the four notations (IR, EBNF, ABNF, PEG). They mirror
//! the terminals and keywords of v12's four Langium grammars.

use naiad_core::parser_kit::{FIRST_DIAGRAM_KIND, KindSet, kind};

const F: u16 = FIRST_DIAGRAM_KIND;

/// The notation's header keyword (`railroad-beta`, …), followed by `%%`, a blank or the end.
pub const HEADER: u16 = F;
/// `title`, then a blank and the line to `%%` or its end; or `title` alone.
pub const TITLE: u16 = F + 1;
/// `accTitle`, blanks, `:` and the line to `%%` or its end.
pub const ACC_TITLE: u16 = F + 2;
/// `accDescr` with `:` and the line, or `accDescr {…}`.
pub const ACC_DESCR: u16 = F + 3;
/// A name: `[A-Z_a-z][\w-]*`, or ABNF's `[A-Za-z][A-Za-z0-9-]*`.
pub const ID: u16 = F + 4;
/// `"…"` or `'…'` with `\` escapes, or ABNF's `"[^"]*"`.
pub const STRING: u16 = F + 5;
/// `=`.
pub const EQUALS: u16 = F + 6;
/// `;`.
pub const SEMI: u16 = F + 7;
/// `(`.
pub const LPAREN: u16 = F + 8;
/// `)`.
pub const RPAREN: u16 = F + 9;
/// `,`.
pub const COMMA: u16 = F + 10;
/// IR `nonterminal`.
pub const KW_NONTERMINAL: u16 = F + 11;
/// IR `zeroOrMore`.
pub const KW_ZERO_OR_MORE: u16 = F + 12;
/// IR `oneOrMore`.
pub const KW_ONE_OR_MORE: u16 = F + 13;
/// IR `sequence`.
pub const KW_SEQUENCE: u16 = F + 14;
/// IR `optional`.
pub const KW_OPTIONAL: u16 = F + 15;
/// IR `terminal`.
pub const KW_TERMINAL: u16 = F + 16;
/// IR `special`.
pub const KW_SPECIAL: u16 = F + 17;
/// IR `choice`.
pub const KW_CHOICE: u16 = F + 18;
/// EBNF `::=`.
pub const DEFINE: u16 = F + 19;
/// `|`.
pub const PIPE: u16 = F + 20;
/// `[`.
pub const LBRACKET: u16 = F + 21;
/// `]`.
pub const RBRACKET: u16 = F + 22;
/// `{`.
pub const LBRACE: u16 = F + 23;
/// `}`.
pub const RBRACE: u16 = F + 24;
/// `?`.
pub const QUESTION: u16 = F + 25;
/// `*`.
pub const STAR: u16 = F + 26;
/// `+`.
pub const PLUS: u16 = F + 27;
/// EBNF `-`.
pub const MINUS: u16 = F + 28;
/// EBNF `? … ?`.
pub const SPECIAL: u16 = F + 29;
/// `/`.
pub const SLASH: u16 = F + 30;
/// ABNF `%x41`, `%d65-90`, `%b1.0.1`.
pub const NUM_VAL: u16 = F + 31;
/// ABNF `[0-9]*\*[0-9]*`.
pub const REPEAT: u16 = F + 32;
/// ABNF `[0-9]+` not followed by `*`.
pub const EXACT_REPEAT: u16 = F + 33;
/// PEG `<-`.
pub const ARROW: u16 = F + 34;
/// PEG `&`.
pub const AMP: u16 = F + 35;
/// PEG `!`.
pub const BANG: u16 = F + 36;
/// PEG `.`.
pub const DOT: u16 = F + 37;
/// A `---` … `---` block in the body (trivia).
pub const YAML: u16 = F + 38;
/// `/* … */` (IR, EBNF; trivia).
pub const BLOCK_COMMENT: u16 = F + 39;
/// EBNF `(* … *)` (trivia).
pub const ISO_COMMENT: u16 = F + 40;
/// ABNF `;` and more to the line end (trivia).
pub const SEMI_COMMENT: u16 = F + 41;
/// PEG `#` to the line end (trivia).
pub const HASH_COMMENT: u16 = F + 42;

/// Trivia for the parsers: comments, directives, blanks and every hidden comment kind.
pub const TRIVIA: KindSet = KindSet::of(&[
    kind::COMMENT,
    kind::DIRECTIVE,
    kind::SPACE,
    YAML,
    BLOCK_COMMENT,
    ISO_COMMENT,
    SEMI_COMMENT,
    HASH_COMMENT,
]);
