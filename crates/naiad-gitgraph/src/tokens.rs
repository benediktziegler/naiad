// Ported from @mermaid-js/diagram-gitgraph 13.0.0-alpha.1, `src/parser/tokens.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! gitGraph token kinds. They mirror the terminals of v12's Langium `gitGraph.langium` (with
//! `common.langium` and `reference.langium`), listed in Chevrotain's match order.

use naiad_core::parser_kit::{FIRST_DIAGRAM_KIND, KindSet, kind};

const F: u16 = FIRST_DIAGRAM_KIND;

/// The `cherry-pick` keyword.
pub const CHERRY_PICK: u16 = F;
/// `gitGraph:`, one token (no boundary after it).
pub const GIT_GRAPH_COLON: u16 = F + 1;
/// `HIGHLIGHT`.
pub const HIGHLIGHT: u16 = F + 2;
/// The `gitGraph` keyword: only before a blank, `%%` or the end.
pub const GIT_GRAPH: u16 = F + 3;
/// `checkout`.
pub const CHECKOUT: u16 = F + 4;
/// `REVERSE`.
pub const REVERSE: u16 = F + 5;
/// `parent:`.
pub const PARENT: u16 = F + 6;
/// `commit`.
pub const COMMIT: u16 = F + 7;
/// `NORMAL`.
pub const NORMAL: u16 = F + 8;
/// `branch`.
pub const BRANCH: u16 = F + 9;
/// `order:`.
pub const ORDER: u16 = F + 10;
/// `switch`.
pub const SWITCH: u16 = F + 11;
/// `type:`.
pub const TYPE: u16 = F + 12;
/// `merge`.
pub const MERGE: u16 = F + 13;
/// `msg:`.
pub const MSG: u16 = F + 14;
/// `tag:`.
pub const TAG: u16 = F + 15;
/// `id:`.
pub const ID: u16 = F + 16;
/// `LR`.
pub const LR: u16 = F + 17;
/// `TB`.
pub const TB: u16 = F + 18;
/// `BT`.
pub const BT: u16 = F + 19;
/// `:`.
pub const COLON: u16 = F + 20;
/// `accDescr: …` to `%%` or the line end, or `accDescr {…}`, with the blanks before it.
pub const ACC_DESCR: u16 = F + 21;
/// `accTitle: …` to `%%` or the line end, with the blanks before it.
pub const ACC_TITLE: u16 = F + 22;
/// `title`, then a blank and the line to `%%` or its end, with the blanks before it.
pub const TITLE: u16 = F + 23;
/// `0`, or `[1-9][0-9]*` not followed by `.`.
pub const INT: u16 = F + 24;
/// A `"…"` or `'…'` string; `\` escapes any character but a line end.
pub const STRING: u16 = F + 25;
/// A `---` … `---` block in the body. Hidden in v12: trivia, like comments.
pub const YAML: u16 = F + 26;
/// A name: `\w([-./\w]*[-\w])?`. A word keyword yields to it where it is longer.
pub const REFERENCE: u16 = F + 27;

/// Trivia for the parser: the shared trivia kinds and [`YAML`].
pub const TRIVIA: KindSet = KindSet::of(&[kind::COMMENT, kind::DIRECTIVE, kind::SPACE, YAML]);
