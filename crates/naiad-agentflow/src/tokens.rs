// Ported from @mermaid-js/diagram-agentflow 13.0.0-alpha.1, `src/parser/tokens.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Agentflow token kinds. They mirror the terminals of v12's `agentflow.jison` (flowchart's
//! `flow.jison` less `subgraph`, plus `flow`, `connector`, `global` and `COMMENT`).

#![allow(missing_docs)]

use naiad_core::parser_kit::FIRST_DIAGRAM_KIND as F;

pub const ACC_TITLE: u16 = F;
pub const ACC_TITLE_VALUE: u16 = F + 1;
pub const ACC_DESCR: u16 = F + 2;
pub const ACC_DESCR_VALUE: u16 = F + 3;
pub const ACC_DESCR_MULTILINE_VALUE: u16 = F + 4;
pub const SHAPE_DATA: u16 = F + 5;
pub const CALLBACK_NAME: u16 = F + 6;
pub const CALLBACK_ARGS: u16 = F + 7;
pub const MD_STR: u16 = F + 8;
pub const STR: u16 = F + 9;
pub const STYLE: u16 = F + 10;
pub const DEFAULT: u16 = F + 11;
pub const LINK_STYLE: u16 = F + 12;
pub const INTERPOLATE: u16 = F + 13;
pub const CLASS_DEF: u16 = F + 14;
pub const CLASS: u16 = F + 15;
pub const HREF: u16 = F + 16;
pub const CLICK: u16 = F + 17;
pub const GRAPH: u16 = F + 18;
pub const FLOW: u16 = F + 19;
pub const CONNECTOR: u16 = F + 20;
pub const GLOBAL: u16 = F + 21;
pub const END: u16 = F + 22;
pub const LINK_TARGET: u16 = F + 23;
pub const NO_DIR: u16 = F + 24;
pub const DIR: u16 = F + 25;
pub const DIRECTION_TB: u16 = F + 26;
pub const DIRECTION_BT: u16 = F + 27;
pub const DIRECTION_RL: u16 = F + 28;
pub const DIRECTION_LR: u16 = F + 29;
pub const DIRECTION_TD: u16 = F + 30;
pub const LINK_ID: u16 = F + 31;
pub const NUM: u16 = F + 32;
pub const BRKT: u16 = F + 33;
pub const STYLE_SEPARATOR: u16 = F + 34;
pub const COLON: u16 = F + 35;
pub const AMP: u16 = F + 36;
pub const SEMI: u16 = F + 37;
pub const COMMA: u16 = F + 38;
pub const MULT: u16 = F + 39;
pub const LINK: u16 = F + 40;
pub const START_LINK: u16 = F + 41;
pub const EDGE_TEXT: u16 = F + 42;
pub const ELLIPSE_END: u16 = F + 43;
pub const TEXT: u16 = F + 44;
pub const ELLIPSE_START: u16 = F + 45;
pub const STADIUM_END: u16 = F + 46;
pub const STADIUM_START: u16 = F + 47;
pub const SUBROUTINE_END: u16 = F + 48;
pub const SUBROUTINE_START: u16 = F + 49;
pub const VERTEX_WITH_PROPS_START: u16 = F + 50;
pub const TAG_END: u16 = F + 51;
pub const CYLINDER_END: u16 = F + 52;
pub const CYLINDER_START: u16 = F + 53;
pub const DOUBLE_CIRCLE_END: u16 = F + 54;
pub const DOUBLE_CIRCLE_START: u16 = F + 55;
pub const TRAP_END: u16 = F + 56;
pub const INV_TRAP_END: u16 = F + 57;
pub const TRAP_START: u16 = F + 58;
pub const INV_TRAP_START: u16 = F + 59;
pub const TAG_START: u16 = F + 60;
pub const UP: u16 = F + 61;
pub const SEP: u16 = F + 62;
pub const DOWN: u16 = F + 63;
pub const COMMENT: u16 = F + 64;
pub const NODE_STRING: u16 = F + 65;
pub const MINUS: u16 = F + 66;
pub const UNICODE_TEXT: u16 = F + 67;
pub const PIPE: u16 = F + 68;
pub const PE: u16 = F + 69;
pub const PS: u16 = F + 70;
pub const SQE: u16 = F + 71;
pub const SQS: u16 = F + 72;
pub const DIAMOND_STOP: u16 = F + 73;
pub const DIAMOND_START: u16 = F + 74;
pub const SPACE: u16 = F + 75;
pub const EOF: u16 = F + 76;
pub const SHAPE_DATA_END: u16 = F + 77;
pub const CLICK_KEYWORD: u16 = F + 78;
