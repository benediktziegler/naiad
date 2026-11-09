// Ported from @mermaid-js/diagram-state 13.0.0-alpha.1, `src/parser/tokens.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! State token kinds. They mirror the terminals of v12's `stateDiagram.jison`; kinds for text
//! jison consumed without a terminal (the `state` keyword, quotes, markers, …) only widen the
//! ranges of their neighbours.

#![allow(missing_docs)]

use naiad_core::parser_kit::FIRST_DIAGRAM_KIND as F;

pub const SD: u16 = F;
pub const END_OF_INPUT: u16 = F + 1;
pub const CLICK: u16 = F + 2;
pub const HREF: u16 = F + 3;
pub const STRING: u16 = F + 4;
pub const DEFAULT: u16 = F + 5;
pub const DIRECTION_TB: u16 = F + 6;
pub const DIRECTION_BT: u16 = F + 7;
pub const DIRECTION_RL: u16 = F + 8;
pub const DIRECTION_LR: u16 = F + 9;
pub const SCALE: u16 = F + 10;
pub const WIDTH: u16 = F + 11;
pub const SCALE_WIDTH: u16 = F + 12;
pub const ACC_TITLE: u16 = F + 13;
pub const ACC_TITLE_VALUE: u16 = F + 14;
pub const ACC_DESCR: u16 = F + 15;
pub const ACC_DESCR_VALUE: u16 = F + 16;
pub const ACC_DESCR_OPEN: u16 = F + 17;
pub const ACC_DESCR_MULTILINE_VALUE: u16 = F + 18;
pub const ACC_DESCR_CLOSE: u16 = F + 19;
pub const CLASS_DEF: u16 = F + 20;
pub const DEFAULT_CLASS_DEF_ID: u16 = F + 21;
pub const CLASS_DEF_ID: u16 = F + 22;
pub const CLASS_DEF_STYLE_OPTS: u16 = F + 23;
pub const CLASS: u16 = F + 24;
pub const CLASS_ENTITY_IDS: u16 = F + 25;
pub const STYLE_CLASS: u16 = F + 26;
pub const STYLE: u16 = F + 27;
pub const STYLE_IDS: u16 = F + 28;
pub const STYLE_DEF_STYLE_OPTS: u16 = F + 29;
pub const STATE: u16 = F + 30;
pub const FORK: u16 = F + 31;
pub const JOIN: u16 = F + 32;
pub const CHOICE: u16 = F + 33;
pub const MARKER: u16 = F + 34;
pub const QUOTE: u16 = F + 35;
pub const AS: u16 = F + 36;
pub const ID: u16 = F + 37;
pub const STATE_DESCR: u16 = F + 38;
pub const COMPOSITE_STATE: u16 = F + 39;
pub const MULTI_WORD_STATE: u16 = F + 40;
pub const STRUCT_START: u16 = F + 41;
pub const STRUCT_STOP: u16 = F + 42;
pub const NOTE: u16 = F + 43;
pub const LEFT_OF: u16 = F + 44;
pub const RIGHT_OF: u16 = F + 45;
pub const NOTE_TEXT: u16 = F + 46;
pub const END_NOTE: u16 = F + 47;
pub const HIDE_EMPTY: u16 = F + 48;
pub const EDGE_STATE: u16 = F + 49;
pub const DESCR: u16 = F + 50;
pub const ARROW: u16 = F + 51;
pub const CONCURRENT: u16 = F + 52;
pub const STYLE_SEPARATOR: u16 = F + 53;
pub const INVALID: u16 = F + 54;
