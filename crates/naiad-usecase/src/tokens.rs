// Ported from @mermaid-js/diagram-usecase 13.0.0-alpha.1, `src/parser/tokens.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Use case token kinds. They mirror the tokens of v12's Chevrotain lexer, one kind per token
//! type; v12's `NEWLINE` is the shared `Newline` and its `COMMENT` (a `%%` line v12's comment
//! removal left) is `Comment`.

#![allow(missing_docs)]

use naiad_core::parser_kit::{FIRST_DIAGRAM_KIND, KindSet};

const F: u16 = FIRST_DIAGRAM_KIND;

#[allow(clippy::identity_op)]
pub const MARKDOWN_STRING: u16 = F + 0;
pub const UNCLOSED_MARKDOWN_STRING: u16 = F + 1;
pub const ACC_DESCR_BLOCK: u16 = F + 2;
pub const ACC_TITLE_LINE: u16 = F + 3;
pub const ACC_DESCR_LINE: u16 = F + 4;
pub const JSON_DECLARATION_START: u16 = F + 5;
pub const JSON_OBJECT_LITERAL: u16 = F + 6;
pub const UNCLOSED_JSON_OBJECT_LITERAL: u16 = F + 7;
pub const USECASE: u16 = F + 8;
pub const ACTOR: u16 = F + 9;
pub const SYSTEM_BOUNDARY: u16 = F + 10;
pub const END: u16 = F + 11;
pub const DIRECTION: u16 = F + 12;
pub const TD: u16 = F + 13;
pub const TB: u16 = F + 14;
pub const BT: u16 = F + 15;
pub const LR: u16 = F + 16;
pub const RL: u16 = F + 17;
pub const NOTE: u16 = F + 18;
pub const FOR: u16 = F + 19;
pub const JSON: u16 = F + 20;
pub const CLASS_DEF: u16 = F + 21;
pub const CLASS: u16 = F + 22;
pub const STYLE: u16 = F + 23;
pub const INCLUDE: u16 = F + 24;
pub const EXTEND: u16 = F + 25;
pub const TRUE: u16 = F + 26;
pub const FALSE: u16 = F + 27;
pub const GENERALIZATION: u16 = F + 28;
pub const DEPENDENCY_ARROW: u16 = F + 29;
pub const STEREOTYPE_START: u16 = F + 30;
pub const STEREOTYPE_END: u16 = F + 31;
pub const STEREOTYPE_TEXT: u16 = F + 32;
pub const UNCLOSED_STEREOTYPE_TEXT: u16 = F + 33;
pub const CLASS_SEPARATOR: u16 = F + 34;
pub const FORWARD_SOLID: u16 = F + 35;
pub const BACKWARD_SOLID: u16 = F + 36;
pub const FORWARD_CIRCLE: u16 = F + 37;
pub const BACKWARD_CIRCLE: u16 = F + 38;
pub const FORWARD_CROSS: u16 = F + 39;
pub const BACKWARD_CROSS: u16 = F + 40;
pub const MARKERLESS_SOLID: u16 = F + 41;
pub const METADATA_START: u16 = F + 42;
pub const AT: u16 = F + 43;
pub const LBRACE: u16 = F + 44;
pub const RBRACE: u16 = F + 45;
pub const LBRACKET: u16 = F + 46;
pub const RBRACKET: u16 = F + 47;
pub const LPAREN: u16 = F + 48;
pub const RPAREN: u16 = F + 49;
pub const COMMA: u16 = F + 50;
pub const COLON: u16 = F + 51;
pub const HASH_COLOR: u16 = F + 52;
pub const PLAIN_STRING: u16 = F + 53;
pub const CSS_IDENTIFIER: u16 = F + 54;
pub const IDENTIFIER: u16 = F + 55;
pub const NUMBER: u16 = F + 56;
pub const CSS_ESCAPED_COMMA: u16 = F + 57;
pub const DASH: u16 = F + 58;
pub const DOT: u16 = F + 59;
pub const PERCENT: u16 = F + 60;
pub const CSS_PUNCTUATION: u16 = F + 61;
pub const LABEL_PUNCTUATION: u16 = F + 62;
pub const LABEL_SYMBOL: u16 = F + 63;

/// The keywords, in v12's order: the first that starts the text wins, then a longer `\w` run.
pub const KEYWORDS: [(&str, u16); 20] = [
    ("usecase-beta", USECASE),
    ("actor", ACTOR),
    ("systemBoundary", SYSTEM_BOUNDARY),
    ("end", END),
    ("direction", DIRECTION),
    ("TD", TD),
    ("TB", TB),
    ("BT", BT),
    ("LR", LR),
    ("RL", RL),
    ("note", NOTE),
    ("for", FOR),
    ("json", JSON),
    ("classDef", CLASS_DEF),
    ("class", CLASS),
    ("style", STYLE),
    ("include", INCLUDE),
    ("extend", EXTEND),
    ("true", TRUE),
    ("false", FALSE),
];

/// The keyword kinds.
pub const KEYWORD_KINDS: [u16; 20] = [
    USECASE,
    ACTOR,
    SYSTEM_BOUNDARY,
    END,
    DIRECTION,
    TD,
    TB,
    BT,
    LR,
    RL,
    NOTE,
    FOR,
    JSON,
    CLASS_DEF,
    CLASS,
    STYLE,
    INCLUDE,
    EXTEND,
    TRUE,
    FALSE,
];

/// v12's `WORD` category: the keywords and `IDENTIFIER`.
pub const WORD: KindSet = KindSet(KindSet::of(&KEYWORD_KINDS).0 | KindSet::of(&[IDENTIFIER]).0);

/// v12's `LABEL_TEXT` category: what an unquoted label may hold.
pub const LABEL_TEXT: KindSet = KindSet(
    WORD.0
        | KindSet::of(&[
            NUMBER,
            AT,
            COMMA,
            COLON,
            HASH_COLOR,
            CSS_IDENTIFIER,
            CSS_ESCAPED_COMMA,
            DASH,
            DOT,
            PERCENT,
            CSS_PUNCTUATION,
            LABEL_PUNCTUATION,
            LABEL_SYMBOL,
        ])
        .0,
);
