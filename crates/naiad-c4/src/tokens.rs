// Ported from @mermaid-js/diagram-c4 13.0.0-alpha.1, `src/parser/tokens.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! C4 token kinds. They mirror the terminals of v12's `c4Diagram.jison`; a run of line breaks is
//! the shared `Kind::Newline`, a `%%` comment and skipped blanks are `Comment` and `Space`.

use naiad_core::parser_kit::FIRST_DIAGRAM_KIND;

const F: u16 = FIRST_DIAGRAM_KIND;

/// `.*direction\s+TB[^\n]*`, tried first in INITIAL: from the token start through the last
/// `direction TB` on the line (its blanks may span line breaks) to the next line break.
#[allow(clippy::identity_op)]
pub const DIRECTION_TB: u16 = F + 0;
/// `.*direction\s+BT[^\n]*`.
pub const DIRECTION_BT: u16 = F + 1;
/// `.*direction\s+RL[^\n]*`.
pub const DIRECTION_RL: u16 = F + 2;
/// `.*direction\s+LR[^\n]*`.
pub const DIRECTION_LR: u16 = F + 3;
/// `title\s[^#\n;]+` (the `\s` is not a line break), or `title` right before one.
pub const TITLE: u16 = F + 4;
/// `accDescription\s[^#\n;]+`.
pub const ACC_DESCRIPTION: u16 = F + 5;
/// `accTitle\s*:\s*` (the blanks may span line breaks).
pub const ACC_TITLE: u16 = F + 6;
/// `[^\n]*` after `accTitle:`: the rest of the line, maybe empty.
pub const ACC_TITLE_VALUE: u16 = F + 7;
/// `accDescr\s*:\s*`.
pub const ACC_DESCR: u16 = F + 8;
/// `[^\n]*` after `accDescr:`.
pub const ACC_DESCR_VALUE: u16 = F + 9;
/// `accDescr\s*\{\s*` (jison returns no token for it).
pub const ACC_DESCR_BLOCK_START: u16 = F + 10;
/// `[^\}]*` inside `accDescr {`, line breaks included; also its empty match at the end.
pub const ACC_DESCR_BLOCK_VALUE: u16 = F + 11;
/// The `}` closing `accDescr {` (jison returns no token for it).
pub const ACC_DESCR_BLOCK_END: u16 = F + 12;
/// The `C4_CONTEXT` keyword (word-bounded).
pub const C4_CONTEXT: u16 = F + 13;
/// The `C4_CONTAINER` keyword (word-bounded).
pub const C4_CONTAINER: u16 = F + 14;
/// The `C4_COMPONENT` keyword (word-bounded).
pub const C4_COMPONENT: u16 = F + 15;
/// The `C4_DYNAMIC` keyword (word-bounded).
pub const C4_DYNAMIC: u16 = F + 16;
/// The `C4_DEPLOYMENT` keyword (word-bounded).
pub const C4_DEPLOYMENT: u16 = F + 17;
/// The `PERSON_EXT` keyword (word-bounded).
pub const PERSON_EXT: u16 = F + 18;
/// The `PERSON` keyword (word-bounded).
pub const PERSON: u16 = F + 19;
/// The `SYSTEM_QUEUE_EXT` keyword (word-bounded).
pub const SYSTEM_QUEUE_EXT: u16 = F + 20;
/// The `SYSTEM_DB_EXT` keyword (word-bounded).
pub const SYSTEM_DB_EXT: u16 = F + 21;
/// The `SYSTEM_EXT` keyword (word-bounded).
pub const SYSTEM_EXT: u16 = F + 22;
/// The `SYSTEM_QUEUE` keyword (word-bounded).
pub const SYSTEM_QUEUE: u16 = F + 23;
/// The `SYSTEM_DB` keyword (word-bounded).
pub const SYSTEM_DB: u16 = F + 24;
/// The `SYSTEM` keyword (word-bounded).
pub const SYSTEM: u16 = F + 25;
/// The `BOUNDARY` keyword (word-bounded).
pub const BOUNDARY: u16 = F + 26;
/// The `ENTERPRISE_BOUNDARY` keyword (word-bounded).
pub const ENTERPRISE_BOUNDARY: u16 = F + 27;
/// The `SYSTEM_BOUNDARY` keyword (word-bounded).
pub const SYSTEM_BOUNDARY: u16 = F + 28;
/// The `CONTAINER_QUEUE_EXT` keyword (word-bounded).
pub const CONTAINER_QUEUE_EXT: u16 = F + 29;
/// The `CONTAINER_DB_EXT` keyword (word-bounded).
pub const CONTAINER_DB_EXT: u16 = F + 30;
/// The `CONTAINER_EXT` keyword (word-bounded).
pub const CONTAINER_EXT: u16 = F + 31;
/// The `CONTAINER_QUEUE` keyword (word-bounded).
pub const CONTAINER_QUEUE: u16 = F + 32;
/// The `CONTAINER_DB` keyword (word-bounded).
pub const CONTAINER_DB: u16 = F + 33;
/// The `CONTAINER` keyword (word-bounded).
pub const CONTAINER: u16 = F + 34;
/// The `CONTAINER_BOUNDARY` keyword (word-bounded).
pub const CONTAINER_BOUNDARY: u16 = F + 35;
/// The `COMPONENT_QUEUE_EXT` keyword (word-bounded).
pub const COMPONENT_QUEUE_EXT: u16 = F + 36;
/// The `COMPONENT_DB_EXT` keyword (word-bounded).
pub const COMPONENT_DB_EXT: u16 = F + 37;
/// The `COMPONENT_EXT` keyword (word-bounded).
pub const COMPONENT_EXT: u16 = F + 38;
/// The `COMPONENT_QUEUE` keyword (word-bounded).
pub const COMPONENT_QUEUE: u16 = F + 39;
/// The `COMPONENT_DB` keyword (word-bounded).
pub const COMPONENT_DB: u16 = F + 40;
/// The `COMPONENT` keyword (word-bounded).
pub const COMPONENT: u16 = F + 41;
/// `Deployment_Node` or `Node`.
pub const NODE: u16 = F + 42;
/// The `NODE_L` keyword (word-bounded).
pub const NODE_L: u16 = F + 43;
/// The `NODE_R` keyword (word-bounded).
pub const NODE_R: u16 = F + 44;
/// The `REL` keyword (word-bounded).
pub const REL: u16 = F + 45;
/// The `BI_REL` keyword (word-bounded).
pub const BI_REL: u16 = F + 46;
/// `Rel_Up` or `Rel_U`.
pub const REL_U: u16 = F + 47;
/// `Rel_Down` or `Rel_D`.
pub const REL_D: u16 = F + 48;
/// `Rel_Left` or `Rel_L`.
pub const REL_L: u16 = F + 49;
/// `Rel_Right` or `Rel_R`.
pub const REL_R: u16 = F + 50;
/// `Rel_Back`.
pub const REL_B: u16 = F + 51;
/// The `REL_INDEX` keyword (word-bounded).
pub const REL_INDEX: u16 = F + 52;
/// The `UPDATE_ELEMENT_STYLE` keyword (word-bounded).
pub const UPDATE_ELEMENT_STYLE: u16 = F + 53;
/// The `UPDATE_REL_STYLE` keyword (word-bounded).
pub const UPDATE_REL_STYLE: u16 = F + 54;
/// The `UPDATE_LAYOUT_CONFIG` keyword (word-bounded).
pub const UPDATE_LAYOUT_CONFIG: u16 = F + 55;
/// `<<EOF>>` right after a macro keyword: never reached, as in v12.
pub const EOF_IN_STRUCT: u16 = F + 56;
/// An empty argument: `(`, blanks and `,` opening the arguments; `,,`; or blanks and `""`.
pub const ATTRIBUTE_EMPTY: u16 = F + 57;
/// An argument's text: inside quotes (`[^"]*`), or unquoted (`[^,)\n]+`, with its leading blanks).
/// Also the empty match of a quoted argument left open at the end of the text.
pub const STR: u16 = F + 58;
/// `[^=]*` after `$`: a named argument's name, up to the next `=` (maybe empty).
pub const STR_KEY: u16 = F + 59;
/// `[^"]+` inside `$name="…"`.
pub const STR_VALUE: u16 = F + 60;
/// `{` in INITIAL.
pub const LBRACE: u16 = F + 61;
/// `}` in INITIAL.
pub const RBRACE: u16 = F + 62;
/// jison's `<<EOF>>`: zero-width, at the end of the text, in INITIAL only.
pub const EOF: u16 = F + 63;
/// `(` opening the arguments.
pub const ARGS_OPEN: u16 = F + 64;
/// `)` closing a macro.
pub const ARGS_CLOSE: u16 = F + 65;
/// `,` between arguments.
pub const COMMA: u16 = F + 66;
/// Blanks and the `"` opening a quoted argument.
pub const QUOTE_OPEN: u16 = F + 67;
/// The `"` closing a quoted argument.
pub const QUOTE_CLOSE: u16 = F + 68;
/// Blanks and the `$` starting a named argument.
pub const KEY_START: u16 = F + 69;
/// `=`, blanks and `"` after a named argument's name.
pub const KEY_EQUALS: u16 = F + 70;
/// The `"` closing a named argument's value.
pub const VALUE_CLOSE: u16 = F + 71;

/// The INITIAL keywords by spelling: the five headers, then the macros in `c4Diagram.jison`'s order.
pub fn keyword(word: &str) -> Option<u16> {
    Some(match word {
        "C4Context" => C4_CONTEXT,
        "C4Container" => C4_CONTAINER,
        "C4Component" => C4_COMPONENT,
        "C4Dynamic" => C4_DYNAMIC,
        "C4Deployment" => C4_DEPLOYMENT,
        "Person_Ext" => PERSON_EXT,
        "Person" => PERSON,
        "SystemQueue_Ext" => SYSTEM_QUEUE_EXT,
        "SystemDb_Ext" => SYSTEM_DB_EXT,
        "System_Ext" => SYSTEM_EXT,
        "SystemQueue" => SYSTEM_QUEUE,
        "SystemDb" => SYSTEM_DB,
        "System" => SYSTEM,
        "Boundary" => BOUNDARY,
        "Enterprise_Boundary" => ENTERPRISE_BOUNDARY,
        "System_Boundary" => SYSTEM_BOUNDARY,
        "ContainerQueue_Ext" => CONTAINER_QUEUE_EXT,
        "ContainerDb_Ext" => CONTAINER_DB_EXT,
        "Container_Ext" => CONTAINER_EXT,
        "ContainerQueue" => CONTAINER_QUEUE,
        "ContainerDb" => CONTAINER_DB,
        "Container" => CONTAINER,
        "Container_Boundary" => CONTAINER_BOUNDARY,
        "ComponentQueue_Ext" => COMPONENT_QUEUE_EXT,
        "ComponentDb_Ext" => COMPONENT_DB_EXT,
        "Component_Ext" => COMPONENT_EXT,
        "ComponentQueue" => COMPONENT_QUEUE,
        "ComponentDb" => COMPONENT_DB,
        "Component" => COMPONENT,
        "Deployment_Node" => NODE,
        "Node" => NODE,
        "Node_L" => NODE_L,
        "Node_R" => NODE_R,
        "Rel" => REL,
        "BiRel" => BI_REL,
        "Rel_Up" => REL_U,
        "Rel_U" => REL_U,
        "Rel_Down" => REL_D,
        "Rel_D" => REL_D,
        "Rel_Left" => REL_L,
        "Rel_L" => REL_L,
        "Rel_Right" => REL_R,
        "Rel_R" => REL_R,
        "Rel_Back" => REL_B,
        "RelIndex" => REL_INDEX,
        "UpdateElementStyle" => UPDATE_ELEMENT_STYLE,
        "UpdateRelStyle" => UPDATE_REL_STYLE,
        "UpdateLayoutConfig" => UPDATE_LAYOUT_CONFIG,
        _ => return None,
    })
}

/// The header kinds (`C4Context` … `C4Deployment`): every other keyword opens a macro.
pub fn is_header(kind: u16) -> bool {
    (C4_CONTEXT..=C4_DEPLOYMENT).contains(&kind)
}

/// The longest keyword's length: a word run is read no further than one past it.
pub const KEYWORD_MAX: usize = 19;
