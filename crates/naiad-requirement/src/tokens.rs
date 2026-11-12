// Ported from @mermaid-js/diagram-requirement 13.0.0-alpha.1, `src/parser/tokens.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Requirement token kinds. They mirror the terminals of v12's `requirementDiagram.jison`;
//! keywords are case-insensitive and end in `\b`.

use naiad_core::parser_kit::FIRST_DIAGRAM_KIND;

const F: u16 = FIRST_DIAGRAM_KIND;

/// `title`, one `\s`, then `[^#\n;]+`: the whole token. No rule takes it.
pub const TITLE: u16 = F;
/// `accTitle\s*:\s*`.
pub const ACC_TITLE: u16 = F + 1;
/// `[^\n]*` after [`ACC_TITLE`], untrimmed (possibly empty).
pub const ACC_TITLE_VALUE: u16 = F + 2;
/// `accDescr\s*:\s*`.
pub const ACC_DESCR: u16 = F + 3;
/// `[^\n]*` after [`ACC_DESCR`], untrimmed (possibly empty).
pub const ACC_DESCR_VALUE: u16 = F + 4;
/// `accDescr\s*\{\s*` (jison returns no token for it).
pub const ACC_DESCR_OPEN: u16 = F + 5;
/// `[^\}]*` inside `accDescr { … }`, line breaks included.
pub const ACC_DESCR_MULTILINE_VALUE: u16 = F + 6;
/// The `}` closing `accDescr { … }` (jison returns no token for it).
pub const ACC_DESCR_CLOSE: u16 = F + 7;
/// The `DirectionTB` token.
pub const DIRECTION_TB: u16 = F + 8;
/// The `DirectionBT` token.
pub const DIRECTION_BT: u16 = F + 9;
/// The `DirectionRL` token.
pub const DIRECTION_RL: u16 = F + 10;
/// The `DirectionLR` token.
pub const DIRECTION_LR: u16 = F + 11;
/// A run of line breaks right after a blank run that follows other text on its line (D431).
pub const NEWLINE_AFTER_BLANK: u16 = F + 12;
/// jison's `<<EOF>>`: zero-width, at the end of the text in the initial state.
pub const EOF: u16 = F + 13;
/// The `Rd` token.
pub const RD: u16 = F + 14;
/// The `StructStart` token.
pub const STRUCT_START: u16 = F + 15;
/// The `StructStop` token.
pub const STRUCT_STOP: u16 = F + 16;
/// `:::`.
pub const STYLE_SEPARATOR: u16 = F + 17;
/// `:` outside a style statement.
pub const COLON_SEP: u16 = F + 18;
/// The `Id` token.
pub const ID: u16 = F + 19;
/// The `Text` token.
pub const TEXT: u16 = F + 20;
/// The `Risk` token.
pub const RISK: u16 = F + 21;
/// The `VerifyMethod` token.
pub const VERIFY_METHOD: u16 = F + 22;
/// The `Requirement` token.
pub const REQUIREMENT: u16 = F + 23;
/// The `FunctionalRequirement` token.
pub const FUNCTIONAL_REQUIREMENT: u16 = F + 24;
/// The `InterfaceRequirement` token.
pub const INTERFACE_REQUIREMENT: u16 = F + 25;
/// The `PerformanceRequirement` token.
pub const PERFORMANCE_REQUIREMENT: u16 = F + 26;
/// The `PhysicalRequirement` token.
pub const PHYSICAL_REQUIREMENT: u16 = F + 27;
/// The `DesignConstraint` token.
pub const DESIGN_CONSTRAINT: u16 = F + 28;
/// The `LowRisk` token.
pub const LOW_RISK: u16 = F + 29;
/// The `MedRisk` token.
pub const MED_RISK: u16 = F + 30;
/// The `HighRisk` token.
pub const HIGH_RISK: u16 = F + 31;
/// The `VerifyAnalysis` token.
pub const VERIFY_ANALYSIS: u16 = F + 32;
/// The `VerifyDemonstration` token.
pub const VERIFY_DEMONSTRATION: u16 = F + 33;
/// The `VerifyInspection` token.
pub const VERIFY_INSPECTION: u16 = F + 34;
/// The `VerifyTest` token.
pub const VERIFY_TEST: u16 = F + 35;
/// The `Element` token.
pub const ELEMENT: u16 = F + 36;
/// The `Contains` token.
pub const CONTAINS: u16 = F + 37;
/// The `Copies` token.
pub const COPIES: u16 = F + 38;
/// The `Derives` token.
pub const DERIVES: u16 = F + 39;
/// The `Satisfies` token.
pub const SATISFIES: u16 = F + 40;
/// The `Verifies` token.
pub const VERIFIES: u16 = F + 41;
/// The `Refines` token.
pub const REFINES: u16 = F + 42;
/// The `Traces` token.
pub const TRACES: u16 = F + 43;
/// The `Type` token.
pub const TYPE: u16 = F + 44;
/// The `DocRef` token.
pub const DOC_REF: u16 = F + 45;
/// The `Style` token.
pub const STYLE: u16 = F + 46;
/// The `ClassDef` token.
pub const CLASS_DEF: u16 = F + 47;
/// The `Class` token.
pub const CLASS: u16 = F + 48;
/// The `EndArrowL` token.
pub const END_ARROW_L: u16 = F + 49;
/// The `EndArrowR` token.
pub const END_ARROW_R: u16 = F + 50;
/// The `Line` token.
pub const LINE: u16 = F + 51;
/// A `"` that opens or closes a quoted string.
pub const QUOTE: u16 = F + 52;
/// `[^"]*` inside quotes, line breaks included.
pub const Q_STRING: u16 = F + 53;
/// `[\w][^:,\r\n\{\<\>\-\=]*`; its range is trimmed.
pub const UNQ_STRING: u16 = F + 54;
/// `\w+` in a style statement.
pub const ALPHA: u16 = F + 55;
/// The `Comma` token.
pub const COMMA: u16 = F + 56;
/// `:` in a style statement.
pub const COLON: u16 = F + 57;
/// The `Semicolon` token.
pub const SEMICOLON: u16 = F + 58;
/// `%` in a style statement.
pub const PERCENT: u16 = F + 59;
/// The `Minus` token.
pub const MINUS: u16 = F + 60;
/// `#` in a style statement.
pub const BRKT: u16 = F + 61;
/// The line break that ends a style statement.
pub const STYLE_END: u16 = F + 62;

/// Every keyword rule of v12's `requirementDiagram.jison`, in its rule order, lower case.
pub const KEYWORDS: &[(&str, u16)] = &[
    ("requirementdiagram", RD),
    ("id", ID),
    ("text", TEXT),
    ("risk", RISK),
    ("verifymethod", VERIFY_METHOD),
    ("requirement", REQUIREMENT),
    ("functionalrequirement", FUNCTIONAL_REQUIREMENT),
    ("interfacerequirement", INTERFACE_REQUIREMENT),
    ("performancerequirement", PERFORMANCE_REQUIREMENT),
    ("physicalrequirement", PHYSICAL_REQUIREMENT),
    ("designconstraint", DESIGN_CONSTRAINT),
    ("low", LOW_RISK),
    ("medium", MED_RISK),
    ("high", HIGH_RISK),
    ("analysis", VERIFY_ANALYSIS),
    ("demonstration", VERIFY_DEMONSTRATION),
    ("inspection", VERIFY_INSPECTION),
    ("test", VERIFY_TEST),
    ("element", ELEMENT),
    ("contains", CONTAINS),
    ("copies", COPIES),
    ("derives", DERIVES),
    ("satisfies", SATISFIES),
    ("verifies", VERIFIES),
    ("refines", REFINES),
    ("traces", TRACES),
    ("type", TYPE),
    ("docref", DOC_REF),
    ("style", STYLE),
    ("classdef", CLASS_DEF),
    ("class", CLASS),
];
