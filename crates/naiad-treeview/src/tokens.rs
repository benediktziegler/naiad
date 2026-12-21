// Ported from @mermaid-js/diagram-treeview 13.0.0, `src/parser/tokens.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! TreeView token kinds. They mirror the terminals of v12's Langium `treeView.langium` and its
//! one keyword.

use naiad_core::parser_kit::FIRST_DIAGRAM_KIND;

const F: u16 = FIRST_DIAGRAM_KIND;

/// The header keyword (D946), and the line its box-drawing pass looks for.
pub const HEADER: &str = "treeView";
/// The backwards-compatible alias of [`HEADER`], v12's one keyword.
pub const HEADER_BETA: &str = "treeView-beta";
/// Both header keywords, the alias first.
pub const HEADERS: [&str; 2] = [HEADER_BETA, HEADER];

/// `treeView-beta` followed by `%%`, a `\s` character or the end (its longer alternative is
/// the bare name).
pub const TREEVIEW_BETA: u16 = F;
/// `accDescr: …` to `%%` or the line end, or `accDescr {…}`, with the blanks before it.
pub const ACC_DESCR: u16 = F + 1;
/// `accTitle: …` to `%%` or the line end, with the blanks before it.
pub const ACC_TITLE: u16 = F + 2;
/// `title …` to `%%` or the line end (or `title` alone), with the blanks before it.
pub const TITLE: u16 = F + 3;
/// Blanks, `:::`, blanks and a class name (`[A-Za-z_][\w-]*`).
pub const CLASS_ANNOTATION: u16 = F + 4;
/// Blanks and `icon(…)`: `[\w-]*`, optionally `:` and `[\w-]+`, then `)`.
pub const ICON_ANNOTATION: u16 = F + 5;
/// Blanks, `##` and the rest of the line.
pub const DESC_ANNOTATION: u16 = F + 6;
/// A run of blanks (`[ \t]+`), anywhere.
pub const INDENTATION: u16 = F + 7;
/// `"…"` or `'…'`: no escapes, may span lines.
pub const QUOTED_NAME: u16 = F + 8;
/// A name: everything up to the line end or a blank run before an annotation.
pub const BARE_NAME: u16 = F + 9;
