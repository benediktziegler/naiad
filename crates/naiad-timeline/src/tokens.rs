// Ported from @mermaid-js/diagram-timeline 13.0.0-alpha.1, `src/parser/tokens.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Timeline token kinds. They mirror the terminals of v12's `timeline.jison`.

#![allow(missing_docs)]

use naiad_core::parser_kit::FIRST_DIAGRAM_KIND as F;

/// `timeline` with no direction.
pub const TIMELINE: u16 = F;
/// `timeline LR` (blanks and tabs between, one token).
pub const TIMELINE_LR: u16 = F + 1;
/// `timeline TD`.
pub const TIMELINE_TD: u16 = F + 2;
/// `title`, one `\s` and the rest of the line, one token.
pub const TITLE: u16 = F + 3;
pub const ACC_TITLE: u16 = F + 4;
pub const ACC_TITLE_VALUE: u16 = F + 5;
pub const ACC_DESCR: u16 = F + 6;
pub const ACC_DESCR_VALUE: u16 = F + 7;
/// `accDescr {` and the blanks after it (jison returns no token for it).
pub const ACC_DESCR_MULTILINE: u16 = F + 8;
pub const ACC_DESCR_MULTILINE_VALUE: u16 = F + 9;
/// The `}` closing `accDescr {` (jison returns no token for it).
pub const ACC_DESCR_MULTILINE_END: u16 = F + 10;
/// `section`, one `\s` and the text up to a `:` or the line end, one token.
pub const SECTION: u16 = F + 11;
/// `:`, one `\s` and the event text: up to a `:` that a blank follows, or the line end.
pub const EVENT: u16 = F + 12;
/// A run of `[^#:\n]`: the period text, trailing blanks kept.
pub const PERIOD: u16 = F + 13;
/// jison's `INVALID` (a `:` no event starts at).
pub const INVALID: u16 = F + 14;
/// jison's `<<EOF>>` `EOF`: zero-width, at the end of the text.
pub const EOF: u16 = F + 15;
