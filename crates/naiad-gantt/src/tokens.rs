// Ported from @mermaid-js/diagram-gantt 13.0.0-alpha.2, `src/parser/tokens.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Gantt token kinds. They mirror the terminals of v12's `gantt.jison`, plus the openers and
//! closers of its start conditions, for which jison returns no token.

#![allow(missing_docs)]

use naiad_core::parser_kit::FIRST_DIAGRAM_KIND as F;

pub const GANTT: u16 = F;
pub const DATE_FORMAT: u16 = F + 1;
pub const INCLUSIVE_END_DATES: u16 = F + 2;
pub const TOP_AXIS: u16 = F + 3;
pub const AXIS_FORMAT: u16 = F + 4;
pub const TICK_INTERVAL: u16 = F + 5;
pub const INCLUDES: u16 = F + 6;
pub const EXCLUDES: u16 = F + 7;
pub const TODAY_MARKER: u16 = F + 8;
pub const WEEKDAY_MONDAY: u16 = F + 9;
pub const WEEKDAY_TUESDAY: u16 = F + 10;
pub const WEEKDAY_WEDNESDAY: u16 = F + 11;
pub const WEEKDAY_THURSDAY: u16 = F + 12;
pub const WEEKDAY_FRIDAY: u16 = F + 13;
pub const WEEKDAY_SATURDAY: u16 = F + 14;
pub const WEEKDAY_SUNDAY: u16 = F + 15;
pub const WEEKEND_FRIDAY: u16 = F + 16;
pub const WEEKEND_SATURDAY: u16 = F + 17;
pub const DATE: u16 = F + 18;
pub const TITLE: u16 = F + 19;
pub const ACC_TITLE: u16 = F + 20;
pub const ACC_TITLE_VALUE: u16 = F + 21;
pub const ACC_DESCR: u16 = F + 22;
pub const ACC_DESCR_VALUE: u16 = F + 23;
pub const ACC_DESCR_MULTILINE: u16 = F + 24;
pub const ACC_DESCR_MULTILINE_VALUE: u16 = F + 25;
pub const ACC_DESCR_MULTILINE_END: u16 = F + 26;
pub const ACC_DESCRIPTION: u16 = F + 27;
pub const SECTION: u16 = F + 28;
pub const TASK_TEXT: u16 = F + 29;
pub const TASK_DATA: u16 = F + 30;
pub const COLON: u16 = F + 31;
pub const CLICK_KEYWORD: u16 = F + 32;
pub const CLICK_ID: u16 = F + 33;
pub const CLICK_END: u16 = F + 34;
pub const HREF_KEYWORD: u16 = F + 35;
pub const HREF: u16 = F + 36;
pub const HREF_END: u16 = F + 37;
pub const CALL_KEYWORD: u16 = F + 38;
pub const CALLBACK_NAME: u16 = F + 39;
pub const CALLBACK_EMPTY_ARGS: u16 = F + 40;
pub const CALLBACK_ARGS_OPEN: u16 = F + 41;
pub const CALLBACK_ARGS: u16 = F + 42;
pub const CALLBACK_ARGS_CLOSE: u16 = F + 43;
pub const OPEN_DIRECTIVE: u16 = F + 44;
pub const EOF: u16 = F + 45;
