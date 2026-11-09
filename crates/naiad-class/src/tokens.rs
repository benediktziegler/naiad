// Ported from @mermaid-js/diagram-class 13.0.0-alpha.1, `src/parser/tokens.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Class token kinds. They mirror the terminals of v12's `classDiagram.jison`.

#![allow(missing_docs)]

use naiad_core::parser_kit::FIRST_DIAGRAM_KIND as F;

pub const DIRECTION_TB: u16 = F;
pub const DIRECTION_BT: u16 = F + 1;
pub const DIRECTION_RL: u16 = F + 2;
pub const DIRECTION_LR: u16 = F + 3;
pub const ACC_TITLE: u16 = F + 4;
pub const ACC_TITLE_VALUE: u16 = F + 5;
pub const ACC_DESCR: u16 = F + 6;
pub const ACC_DESCR_VALUE: u16 = F + 7;
pub const ACC_DESCR_MULTILINE_VALUE: u16 = F + 8;
pub const CLASS_DIAGRAM: u16 = F + 9;
pub const EDGE_STATE: u16 = F + 10;
pub const CALLBACK_NAME: u16 = F + 11;
pub const CALLBACK_ARGS: u16 = F + 12;
pub const STR: u16 = F + 13;
pub const STYLE: u16 = F + 14;
pub const CLASS_DEF: u16 = F + 15;
pub const NAMESPACE: u16 = F + 16;
pub const STRUCT_START: u16 = F + 17;
pub const STRUCT_STOP: u16 = F + 18;
pub const EOF_IN_STRUCT: u16 = F + 19;
pub const CLASS: u16 = F + 20;
pub const OPEN_IN_STRUCT: u16 = F + 21;
pub const MEMBER: u16 = F + 22;
pub const CSS_CLASS: u16 = F + 23;
pub const CALLBACK: u16 = F + 24;
pub const LINK: u16 = F + 25;
pub const CLICK: u16 = F + 26;
pub const NOTE_FOR: u16 = F + 27;
pub const NOTE: u16 = F + 28;
pub const ANNOTATION_START: u16 = F + 29;
pub const ANNOTATION_END: u16 = F + 30;
pub const HREF: u16 = F + 31;
pub const GENERIC_TYPE: u16 = F + 32;
pub const BQUOTE_STR: u16 = F + 33;
pub const LINK_TARGET: u16 = F + 34;
pub const EXTENSION: u16 = F + 35;
pub const DEPENDENCY: u16 = F + 36;
pub const COMPOSITION: u16 = F + 37;
pub const AGGREGATION: u16 = F + 38;
pub const LOLLIPOP: u16 = F + 39;
pub const LINE: u16 = F + 40;
pub const DOTTED_LINE: u16 = F + 41;
pub const LABEL: u16 = F + 42;
pub const STYLE_SEPARATOR: u16 = F + 43;
pub const MINUS: u16 = F + 44;
pub const DOT: u16 = F + 45;
pub const PLUS: u16 = F + 46;
pub const COLON: u16 = F + 47;
pub const COMMA: u16 = F + 48;
pub const BRKT: u16 = F + 49;
pub const PCT: u16 = F + 50;
pub const EQUALS: u16 = F + 51;
pub const ALPHA: u16 = F + 52;
pub const SQS: u16 = F + 53;
pub const SQE: u16 = F + 54;
pub const PUNCTUATION: u16 = F + 55;
pub const NUM: u16 = F + 56;
pub const UNICODE_TEXT: u16 = F + 57;
pub const SPACE: u16 = F + 58;
pub const EOF: u16 = F + 59;
