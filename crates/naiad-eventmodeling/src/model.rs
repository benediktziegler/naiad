// Ported from @mermaid-js/parser 2.0.1 (the parser mermaid 12.3.0 uses),
// `src/language/eventmodeling/eventmodeling.langium` (the AST the grammar builds).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The event model as Mermaid 12's parser hands it to the DB: the Langium AST, with the
//! values as the tokens' text (Mermaid's value converter knows none of the grammar's
//! terminals), and the title and accessibility texts as `populateCommonDb` sets them.

use naiad_core::Range;

/// A time frame (`tf`) or reset frame (`rf`).
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    /// A reset frame (`rf`, `resetframe`).
    pub reset: bool,
    /// The frame's id: one to three digits, as written.
    pub name: String,
    /// The entity type keyword (`ui`, `cmd`, `readmodel`, …).
    pub entity_type: String,
    /// The entity's name, `.`-separated parts joined without the white space between them.
    pub entity: String,
    /// The ids after `->>`.
    pub sources: Vec<String>,
    /// The name in `[[…]]`.
    pub data_reference: Option<String>,
    /// The data type in backquotes before the inline data.
    pub data_type: Option<String>,
    /// The inline data token: `{…}`, `"…"` or `'…'`.
    pub data_inline: Option<String>,
    /// Where the frame's id is in the source.
    pub range: Range,
}

/// A `data` block.
#[derive(Debug, Clone, PartialEq)]
pub struct DataEntity {
    /// Its name.
    pub name: String,
    /// The data type in backquotes.
    pub data_type: Option<String>,
    /// The block token, from `{` to the line break after the closing `}`.
    pub block: String,
}

/// A `note`.
#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    /// The frame id it names.
    pub frame: String,
    /// The data type in backquotes.
    pub data_type: Option<String>,
    /// The block token.
    pub block: String,
}

/// A `gwt` (given, when, then) specification: the entity names of its statements.
#[derive(Debug, Clone, PartialEq)]
pub struct Gwt {
    /// The frame id it names.
    pub frame: String,
    /// The `given` statements' names.
    pub given: Vec<String>,
    /// The `when` statements' names.
    pub when: Vec<String>,
    /// The `then` statements' names.
    pub then: Vec<String>,
}

/// A parsed event model.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EventModel {
    /// The title (v12 does not draw it).
    pub title: String,
    /// The accessible title.
    pub acc_title: String,
    /// The accessible description.
    pub acc_descr: String,
    /// The frames, in order.
    pub frames: Vec<Frame>,
    /// The `entity` declarations' names.
    pub entities: Vec<String>,
    /// The `data` blocks.
    pub data: Vec<DataEntity>,
    /// The notes.
    pub notes: Vec<Note>,
    /// The `gwt` specifications.
    pub gwts: Vec<Gwt>,
}
