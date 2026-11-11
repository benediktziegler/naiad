// Ported from @mermaid-js/diagram-eventmodeling 13.0.0-alpha.1, `src/parser/tokens.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Event modeling token kinds. They mirror the keywords and terminals of v12's Langium
//! `event-modeling.langium` (which does not import `common.langium`).

use naiad_core::parser_kit::{FIRST_DIAGRAM_KIND, KindSet, kind};

const F: u16 = FIRST_DIAGRAM_KIND;

/// `eventmodeling`, before `%%`, a `\s` character or the end (else it is an `ID`).
pub const HEADER: u16 = F;
/// `resetframe`.
pub const RESETFRAME: u16 = F + 1;
/// `readmodel`.
pub const READMODEL: u16 = F + 2;
/// `processor`.
pub const PROCESSOR: u16 = F + 3;
/// `timeframe`.
pub const TIMEFRAME: u16 = F + 4;
/// `command`.
pub const COMMAND: u16 = F + 5;
/// `entity`.
pub const ENTITY: u16 = F + 6;
/// `event`.
pub const EVENT: u16 = F + 7;
/// `jsobj`.
pub const JSOBJ: u16 = F + 8;
/// `figma`.
pub const FIGMA: u16 = F + 9;
/// `given`.
pub const GIVEN: u16 = F + 10;
/// `json`.
pub const JSON: u16 = F + 11;
/// `salt`.
pub const SALT: u16 = F + 12;
/// `html`.
pub const HTML: u16 = F + 13;
/// `text`.
pub const TEXT: u16 = F + 14;
/// `data`.
pub const DATA: u16 = F + 15;
/// `note`.
pub const NOTE: u16 = F + 16;
/// `when`.
pub const WHEN: u16 = F + 17;
/// `then`.
pub const THEN: u16 = F + 18;
/// `rmo`.
pub const RMO: u16 = F + 19;
/// `cmd`.
pub const CMD: u16 = F + 20;
/// `evt`.
pub const EVT: u16 = F + 21;
/// `pcr`.
pub const PCR: u16 = F + 22;
/// `uri`.
pub const URI: u16 = F + 23;
/// `->>`.
pub const ARROW: u16 = F + 24;
/// `gwt`.
pub const GWT: u16 = F + 25;
/// `ui`.
pub const UI: u16 = F + 26;
/// `md`.
pub const MD: u16 = F + 27;
/// `tf`.
pub const TF: u16 = F + 28;
/// `[[`.
pub const OPEN_REF: u16 = F + 29;
/// `]]`.
pub const CLOSE_REF: u16 = F + 30;
/// `rf`.
pub const RF: u16 = F + 31;
/// The backtick around a data type.
pub const BACKTICK: u16 = F + 32;
/// `.`.
pub const DOT: u16 = F + 33;
/// EM_ID: `[_a-zA-Z][\w_]*`, ASCII only.
pub const ID: u16 = F + 34;
/// EM_FID: one to three digits (`1234` is `123` then `4`).
pub const FRAME_ID: u16 = F + 35;
/// EM_DATA_INLINE: `{`, `"` or `'` to the last closer of its kind on its line.
pub const DATA_INLINE: u16 = F + 36;
/// EM_DATA_BLOCK: `{`, blanks, a line break, then up to a `}` that starts a line.
pub const DATA_BLOCK: u16 = F + 37;
/// `accDescr: …` or `accDescr {…}`, with the blanks before it.
pub const ACC_DESCR: u16 = F + 38;
/// `accTitle: …`, with the blanks before it.
pub const ACC_TITLE: u16 = F + 39;
/// `title …` (or `title` alone), with the blanks before it.
pub const TITLE: u16 = F + 40;
/// A `---` … `---` block in the body. Hidden in v12: trivia.
pub const YAML: u16 = F + 41;
/// `/* … */`. Hidden in v12: trivia.
pub const BLOCK_COMMENT: u16 = F + 42;
/// `//` to the line end. Hidden in v12: trivia.
pub const LINE_COMMENT: u16 = F + 43;

/// The word keywords: a word run that equals one is that keyword, any other is an `ID`.
pub const KEYWORDS: [(&str, u16); 28] = [
    ("resetframe", RESETFRAME),
    ("readmodel", READMODEL),
    ("processor", PROCESSOR),
    ("timeframe", TIMEFRAME),
    ("command", COMMAND),
    ("entity", ENTITY),
    ("event", EVENT),
    ("jsobj", JSOBJ),
    ("figma", FIGMA),
    ("given", GIVEN),
    ("json", JSON),
    ("salt", SALT),
    ("html", HTML),
    ("text", TEXT),
    ("data", DATA),
    ("note", NOTE),
    ("when", WHEN),
    ("then", THEN),
    ("rmo", RMO),
    ("cmd", CMD),
    ("evt", EVT),
    ("pcr", PCR),
    ("uri", URI),
    ("gwt", GWT),
    ("ui", UI),
    ("md", MD),
    ("tf", TF),
    ("rf", RF),
];

/// The keyword `word` is, if any.
pub fn keyword(word: &[u16]) -> Option<u16> {
    KEYWORDS
        .iter()
        .find(|(w, _)| {
            w.len() == word.len() && w.bytes().zip(word).all(|(a, &b)| u16::from(a) == b)
        })
        .map(|&(_, k)| k)
}

/// Whether `word` (a Rust string) is a keyword.
pub fn is_keyword(word: &str) -> bool {
    KEYWORDS.iter().any(|(w, _)| *w == word)
}

/// The short form of a kind keyword.
pub fn kind_of(k: u16) -> Option<&'static str> {
    Some(match k {
        UI => "ui",
        PCR | PROCESSOR => "pcr",
        CMD | COMMAND => "cmd",
        RMO | READMODEL => "rmo",
        EVT | EVENT => "evt",
        _ => return None,
    })
}

/// The kind keywords, short forms first.
pub const KIND_LIST: [u16; 9] = [UI, PCR, PROCESSOR, CMD, COMMAND, RMO, READMODEL, EVT, EVENT];

/// The data types, written between backticks.
pub const DATA_TYPES: [u16; 8] = [JSON, JSOBJ, FIGMA, SALT, URI, MD, HTML, TEXT];

/// Trivia: comments, directives, and the hidden YAML, `/* */` and `//` comments.
pub const TRIVIA: KindSet = KindSet::of(&[
    kind::COMMENT,
    kind::DIRECTIVE,
    YAML,
    BLOCK_COMMENT,
    LINE_COMMENT,
]);
