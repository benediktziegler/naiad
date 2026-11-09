// Ported from @mermaid-js/diagram-er 13.0.0-alpha.1, `src/parser/tokens.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! ER token kinds. They mirror the terminals of v12's `erDiagram.jison`; where jison returns one
//! terminal from several rules (`ONE_OR_MORE` from `1+`, `|{`, `one or more`, …) there is one
//! kind, and the text tells the spellings apart.

#![allow(missing_docs)]

use naiad_core::parser_kit::FIRST_DIAGRAM_KIND as F;

pub const ACC_TITLE: u16 = F;
pub const ACC_TITLE_VALUE: u16 = F + 1;
pub const ACC_DESCR: u16 = F + 2;
pub const ACC_DESCR_VALUE: u16 = F + 3;
pub const ACC_DESCR_MULTILINE_VALUE: u16 = F + 4;
pub const DIRECTION_TB: u16 = F + 5;
pub const DIRECTION_BT: u16 = F + 6;
pub const DIRECTION_RL: u16 = F + 7;
pub const DIRECTION_LR: u16 = F + 8;
/// `"…"` without `%`, `\`, CR, LF, VT or BS, and not empty.
pub const ENTITY_NAME: u16 = F + 9;
/// Any other `"…"`, line breaks included.
pub const WORD: u16 = F + 10;
pub const ER_DIAGRAM: u16 = F + 11;
pub const BLOCK_START: u16 = F + 12;
pub const BLOCK_STOP: u16 = F + 13;
pub const BRKT: u16 = F + 14;
pub const COMMA: u16 = F + 15;
pub const STYLE_SEPARATOR: u16 = F + 16;
pub const COLON: u16 = F + 17;
pub const ATTRIBUTE_KEY: u16 = F + 18;
pub const ATTRIBUTE_WORD: u16 = F + 19;
/// An attribute's `"…"` comment.
pub const ATTRIBUTE_COMMENT: u16 = F + 20;
pub const SQS: u16 = F + 21;
pub const SQE: u16 = F + 22;
pub const STYLE: u16 = F + 23;
pub const CLASS_DEF: u16 = F + 24;
pub const CLASS: u16 = F + 25;
pub const SUBGRAPH: u16 = F + 26;
/// `end` with the blanks and line breaks after it.
pub const END: u16 = F + 27;
pub const ZERO_OR_ONE: u16 = F + 28;
pub const ONE_OR_MORE: u16 = F + 29;
pub const ZERO_OR_MORE: u16 = F + 30;
pub const ONLY_ONE: u16 = F + 31;
pub const DECIMAL_NUM: u16 = F + 32;
/// A `1` that is an entity name, not a cardinality.
pub const ENTITY_ONE: u16 = F + 33;
pub const NUM: u16 = F + 34;
pub const MD_PARENT: u16 = F + 35;
pub const NON_IDENTIFYING: u16 = F + 36;
pub const IDENTIFYING: u16 = F + 37;
pub const STYLE_TEXT: u16 = F + 38;
pub const SEMI: u16 = F + 39;
pub const UNICODE_TEXT: u16 = F + 40;
/// One character jison's `.` rules return as itself.
pub const CHAR: u16 = F + 41;
/// jison's `EOF` token: the end of the text, reached in the initial state. Zero-width.
pub const END_OF_INPUT: u16 = F + 42;
