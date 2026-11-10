// Ported from mermaid 12.3.0, `src/diagrams/flowchart/parser/flow.jison` (its lexer, as jison
// generates it: the rules of the current start condition tried in order, the first match
// wins; the regular expressions as the generated parser has them, which differ from the
// grammar's text in a few places).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The flowchart lexer swimlane diagrams use: jison's start conditions and rules, one token
//! at a time, as the parser asks for them.

use std::cell::RefCell;

use naiad_core::preprocess::is_space;
use naiad_core::v12::jison::EOF;

/// Token numbers (the grammar's symbols).
pub mod sym {
    /// `;`.
    pub const SEMI: u16 = 8;
    /// One or more line breaks.
    pub const NEWLINE: u16 = 9;
    /// White space without line breaks.
    pub const SPACE: u16 = 10;
    /// The end of the text (before jison's own end of input).
    pub const EOF_TOKEN: u16 = 11;
    /// `graph`, `flowchart`, `flowchart-elk`, `swimlane-beta`.
    pub const GRAPH: u16 = 12;
    /// No direction after the keyword.
    pub const NODIR: u16 = 13;
    /// A direction after the keyword.
    pub const DIR: u16 = 14;
    /// `subgraph`.
    pub const SUBGRAPH: u16 = 27;
    /// `[`.
    pub const SQS: u16 = 29;
    /// `]`.
    pub const SQE: u16 = 31;
    /// `end`.
    pub const END: u16 = 32;
    /// `accTitle:`.
    pub const ACC_TITLE: u16 = 34;
    /// The accessible title.
    pub const ACC_TITLE_VALUE: u16 = 35;
    /// `accDescr:`.
    pub const ACC_DESCR: u16 = 36;
    /// The one-line accessible description.
    pub const ACC_DESCR_VALUE: u16 = 37;
    /// The `accDescr { … }` description.
    pub const ACC_DESCR_MULTILINE_VALUE: u16 = 38;
    /// A piece of `@{ … }` shape data.
    pub const SHAPE_DATA: u16 = 40;
    /// `&`.
    pub const AMP: u16 = 44;
    /// `:::`.
    pub const STYLE_SEPARATOR: u16 = 46;
    /// `(((`.
    pub const DOUBLECIRCLESTART: u16 = 48;
    /// `)))`.
    pub const DOUBLECIRCLEEND: u16 = 49;
    /// `(`.
    pub const PS: u16 = 50;
    /// `)`.
    pub const PE: u16 = 51;
    /// `(-`.
    pub const ELLIPSE_START: u16 = 52;
    /// `-)`.
    pub const ELLIPSE_END: u16 = 53;
    /// `([`.
    pub const STADIUMSTART: u16 = 54;
    /// `])`.
    pub const STADIUMEND: u16 = 55;
    /// `[[`.
    pub const SUBROUTINESTART: u16 = 56;
    /// `]]`.
    pub const SUBROUTINEEND: u16 = 57;
    /// `[|`.
    pub const VERTEX_WITH_PROPS_START: u16 = 58;
    /// `:`.
    pub const COLON: u16 = 60;
    /// `|`.
    pub const PIPE: u16 = 62;
    /// `[(`.
    pub const CYLINDERSTART: u16 = 63;
    /// `)]`.
    pub const CYLINDEREND: u16 = 64;
    /// `{`.
    pub const DIAMOND_START: u16 = 65;
    /// `}`.
    pub const DIAMOND_STOP: u16 = 66;
    /// `>`.
    pub const TAGEND: u16 = 67;
    /// `[/`.
    pub const TRAPSTART: u16 = 68;
    /// `\]` and the like.
    pub const TRAPEND: u16 = 69;
    /// `[\`.
    pub const INVTRAPSTART: u16 = 70;
    /// `/]`.
    pub const INVTRAPEND: u16 = 71;
    /// The start of a link with text (`--`, `==`, `-.`).
    pub const START_LINK: u16 = 75;
    /// A link.
    pub const LINK: u16 = 77;
    /// `id@` before a link.
    pub const LINK_ID: u16 = 78;
    /// A quoted string's content.
    pub const STR: u16 = 80;
    /// A markdown string's content.
    pub const MD_STR: u16 = 81;
    /// `style`.
    pub const STYLE: u16 = 84;
    /// `linkStyle`.
    pub const LINKSTYLE: u16 = 85;
    /// `classDef`.
    pub const CLASSDEF: u16 = 86;
    /// `class`.
    pub const CLASS: u16 = 87;
    /// The node id after `click`.
    pub const CLICK: u16 = 88;
    /// `v`.
    pub const DOWN: u16 = 89;
    /// `^`.
    pub const UP: u16 = 90;
    /// A callback's name.
    pub const CALLBACKNAME: u16 = 95;
    /// A callback's arguments.
    pub const CALLBACKARGS: u16 = 96;
    /// `href`.
    pub const HREF: u16 = 97;
    /// `_self`, `_blank`, `_parent`, `_top`.
    pub const LINK_TARGET: u16 = 98;
    /// `default`.
    pub const DEFAULT: u16 = 102;
    /// `interpolate`.
    pub const INTERPOLATE: u16 = 104;
    /// Digits.
    pub const NUM: u16 = 105;
    /// `,`.
    pub const COMMA: u16 = 106;
    /// A node id's characters.
    pub const NODE_STRING: u16 = 109;
    /// `#`.
    pub const BRKT: u16 = 111;
    /// `-`.
    pub const MINUS: u16 = 114;
    /// `*`.
    pub const MULT: u16 = 115;
    /// A letter outside ASCII.
    pub const UNICODE_TEXT: u16 = 116;
    /// Text in a shape or a link's label.
    pub const TEXT: u16 = 117;
    /// `<`.
    pub const TAGSTART: u16 = 118;
    /// A character of a link's text.
    pub const EDGE_TEXT: u16 = 119;
    /// `direction TB`.
    pub const DIRECTION_TB: u16 = 121;
    /// `direction BT`.
    pub const DIRECTION_BT: u16 = 122;
    /// `direction RL`.
    pub const DIRECTION_RL: u16 = 123;
    /// `direction LR`.
    pub const DIRECTION_LR: u16 = 124;
    /// `direction TD`.
    pub const DIRECTION_TD: u16 = 125;
}

/// A lexed token: the text it stands for (jison's `yytext`) and where it was matched.
#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    /// The token's text.
    pub text: String,
    /// Its start in the lexed text.
    pub start: usize,
    /// Its end in the lexed text.
    pub end: usize,
}

/// No rule matches at this offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LexError {
    /// The offset in the lexed text.
    pub at: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// The start conditions the rules enter (`shapeDataEndBracket`, `href` and `vertex` are
/// declared but never entered).
enum Cond {
    Initial,
    ShapeDataStr,
    ShapeData,
    CallbackArgs,
    CallbackName,
    Click,
    DottedEdgeText,
    ThickEdgeText,
    EdgeText,
    TrapText,
    EllipseText,
    Text,
    Dir,
    AccDescrMultiline,
    AccDescr,
    AccTitle,
    MdString,
    Str,
}

impl Cond {
    /// The rules of the condition, in order (jison's `conditions`).
    fn rules(self) -> &'static [u8] {
        match self {
            Cond::ShapeDataStr => &[
                9, 10, 21, 24, 79, 82, 84, 86, 90, 92, 96, 97, 110, 112, 114, 116,
            ],
            Cond::ShapeData => &[
                8, 11, 12, 21, 24, 79, 82, 84, 86, 90, 92, 96, 97, 110, 112, 114, 116,
            ],
            Cond::CallbackArgs => &[
                17, 18, 21, 24, 79, 82, 84, 86, 90, 92, 96, 97, 110, 112, 114, 116,
            ],
            Cond::CallbackName => &[
                14, 15, 16, 21, 24, 79, 82, 84, 86, 90, 92, 96, 97, 110, 112, 114, 116,
            ],
            Cond::Click => &[
                21, 24, 33, 34, 79, 82, 84, 86, 90, 92, 96, 97, 110, 112, 114, 116,
            ],
            Cond::DottedEdgeText => &[
                21, 24, 76, 78, 79, 82, 84, 86, 90, 92, 96, 97, 110, 112, 114, 116,
            ],
            Cond::ThickEdgeText => &[
                21, 24, 73, 75, 79, 82, 84, 86, 90, 92, 96, 97, 110, 112, 114, 116,
            ],
            Cond::EdgeText => &[
                21, 24, 70, 72, 79, 82, 84, 86, 90, 92, 96, 97, 110, 112, 114, 116,
            ],
            Cond::TrapText => &[
                21, 24, 79, 82, 84, 86, 90, 92, 93, 94, 95, 96, 97, 110, 112, 114, 116,
            ],
            Cond::EllipseText => &[
                21, 24, 79, 80, 81, 82, 84, 86, 90, 92, 96, 97, 110, 112, 114, 116,
            ],
            Cond::Text => &[
                21, 24, 79, 82, 83, 84, 85, 86, 89, 90, 91, 92, 96, 97, 109, 110, 111, 112, 113,
                114, 115, 116, 117,
            ],
            Cond::Dir => &[
                21, 24, 45, 46, 47, 48, 49, 50, 51, 52, 53, 54, 55, 79, 82, 84, 86, 90, 92, 96, 97,
                110, 112, 114, 116,
            ],
            Cond::AccDescrMultiline => &[
                5, 6, 21, 24, 79, 82, 84, 86, 90, 92, 96, 97, 110, 112, 114, 116,
            ],
            Cond::AccDescr => &[
                3, 21, 24, 79, 82, 84, 86, 90, 92, 96, 97, 110, 112, 114, 116,
            ],
            Cond::AccTitle => &[
                1, 21, 24, 79, 82, 84, 86, 90, 92, 96, 97, 110, 112, 114, 116,
            ],
            Cond::MdString => &[
                19, 20, 21, 24, 79, 82, 84, 86, 90, 92, 96, 97, 110, 112, 114, 116,
            ],
            Cond::Str => &[
                21, 22, 23, 24, 79, 82, 84, 86, 90, 92, 96, 97, 110, 112, 114, 116,
            ],
            Cond::Initial => &[
                0, 2, 4, 7, 13, 21, 24, 25, 26, 27, 28, 29, 30, 31, 32, 35, 36, 37, 38, 39, 40, 41,
                42, 43, 44, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 73, 74,
                76, 77, 79, 82, 84, 86, 87, 88, 90, 92, 96, 97, 98, 99, 100, 101, 102, 103, 104,
                105, 106, 107, 108, 110, 112, 114, 116, 118, 119, 120, 121,
            ],
        }
    }
}

/// What a rule does after it matches.
enum Effect {
    Skip,
    /// A token: the grammar's symbol, or `None` for a name jison passes on that the grammar
    /// does not have (`QUOTE`, `SEP`), which fails the parse.
    Token(Option<u16>),
}

/// A word character, for `\b`.
fn word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// What `.` matches.
fn dot(c: char) -> bool {
    !matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// The letters rule 108 (`UNICODE_TEXT`) matches, as ranges.
const UNICODE_LETTERS: &[(u16, u16)] = &[
    (0x00AA, 0x00AA),
    (0x00B5, 0x00B5),
    (0x00BA, 0x00BA),
    (0x00C0, 0x00D6),
    (0x00D8, 0x00F6),
    (0x00F8, 0x02C1),
    (0x02C6, 0x02D1),
    (0x02E0, 0x02E4),
    (0x02EC, 0x02EC),
    (0x02EE, 0x02EE),
    (0x0370, 0x0374),
    (0x0376, 0x0377),
    (0x037A, 0x037D),
    (0x0386, 0x0386),
    (0x0388, 0x038A),
    (0x038C, 0x038C),
    (0x038E, 0x03A1),
    (0x03A3, 0x03F5),
    (0x03F7, 0x0481),
    (0x048A, 0x0527),
    (0x0531, 0x0556),
    (0x0559, 0x0559),
    (0x0561, 0x0587),
    (0x05D0, 0x05EA),
    (0x05F0, 0x05F2),
    (0x0620, 0x064A),
    (0x066E, 0x066F),
    (0x0671, 0x06D3),
    (0x06D5, 0x06D5),
    (0x06E5, 0x06E6),
    (0x06EE, 0x06EF),
    (0x06FA, 0x06FC),
    (0x06FF, 0x06FF),
    (0x0710, 0x0710),
    (0x0712, 0x072F),
    (0x074D, 0x07A5),
    (0x07B1, 0x07B1),
    (0x07CA, 0x07EA),
    (0x07F4, 0x07F5),
    (0x07FA, 0x07FA),
    (0x0800, 0x0815),
    (0x081A, 0x081A),
    (0x0824, 0x0824),
    (0x0828, 0x0828),
    (0x0840, 0x0858),
    (0x08A0, 0x08A0),
    (0x08A2, 0x08AC),
    (0x0904, 0x0939),
    (0x093D, 0x093D),
    (0x0950, 0x0950),
    (0x0958, 0x0961),
    (0x0971, 0x0977),
    (0x0979, 0x097F),
    (0x0985, 0x098C),
    (0x098F, 0x0990),
    (0x0993, 0x09A8),
    (0x09AA, 0x09B0),
    (0x09B2, 0x09B2),
    (0x09B6, 0x09B9),
    (0x09BD, 0x09BD),
    (0x09CE, 0x09CE),
    (0x09DC, 0x09DD),
    (0x09DF, 0x09E1),
    (0x09F0, 0x09F1),
    (0x0A05, 0x0A0A),
    (0x0A0F, 0x0A10),
    (0x0A13, 0x0A28),
    (0x0A2A, 0x0A30),
    (0x0A32, 0x0A33),
    (0x0A35, 0x0A36),
    (0x0A38, 0x0A39),
    (0x0A59, 0x0A5C),
    (0x0A5E, 0x0A5E),
    (0x0A72, 0x0A74),
    (0x0A85, 0x0A8D),
    (0x0A8F, 0x0A91),
    (0x0A93, 0x0AA8),
    (0x0AAA, 0x0AB0),
    (0x0AB2, 0x0AB3),
    (0x0AB5, 0x0AB9),
    (0x0ABD, 0x0ABD),
    (0x0AD0, 0x0AD0),
    (0x0AE0, 0x0AE1),
    (0x0B05, 0x0B0C),
    (0x0B0F, 0x0B10),
    (0x0B13, 0x0B28),
    (0x0B2A, 0x0B30),
    (0x0B32, 0x0B33),
    (0x0B35, 0x0B39),
    (0x0B3D, 0x0B3D),
    (0x0B5C, 0x0B5D),
    (0x0B5F, 0x0B61),
    (0x0B71, 0x0B71),
    (0x0B83, 0x0B83),
    (0x0B85, 0x0B8A),
    (0x0B8E, 0x0B90),
    (0x0B92, 0x0B95),
    (0x0B99, 0x0B9A),
    (0x0B9C, 0x0B9C),
    (0x0B9E, 0x0B9F),
    (0x0BA3, 0x0BA4),
    (0x0BA8, 0x0BAA),
    (0x0BAE, 0x0BB9),
    (0x0BD0, 0x0BD0),
    (0x0C05, 0x0C0C),
    (0x0C0E, 0x0C10),
    (0x0C12, 0x0C28),
    (0x0C2A, 0x0C33),
    (0x0C35, 0x0C39),
    (0x0C3D, 0x0C3D),
    (0x0C58, 0x0C59),
    (0x0C60, 0x0C61),
    (0x0C85, 0x0C8C),
    (0x0C8E, 0x0C90),
    (0x0C92, 0x0CA8),
    (0x0CAA, 0x0CB3),
    (0x0CB5, 0x0CB9),
    (0x0CBD, 0x0CBD),
    (0x0CDE, 0x0CDE),
    (0x0CE0, 0x0CE1),
    (0x0CF1, 0x0CF2),
    (0x0D05, 0x0D0C),
    (0x0D0E, 0x0D10),
    (0x0D12, 0x0D3A),
    (0x0D3D, 0x0D3D),
    (0x0D4E, 0x0D4E),
    (0x0D60, 0x0D61),
    (0x0D7A, 0x0D7F),
    (0x0D85, 0x0D96),
    (0x0D9A, 0x0DB1),
    (0x0DB3, 0x0DBB),
    (0x0DBD, 0x0DBD),
    (0x0DC0, 0x0DC6),
    (0x0E01, 0x0E30),
    (0x0E32, 0x0E33),
    (0x0E40, 0x0E46),
    (0x0E81, 0x0E82),
    (0x0E84, 0x0E84),
    (0x0E87, 0x0E88),
    (0x0E8A, 0x0E8A),
    (0x0E8D, 0x0E8D),
    (0x0E94, 0x0E97),
    (0x0E99, 0x0E9F),
    (0x0EA1, 0x0EA3),
    (0x0EA5, 0x0EA5),
    (0x0EA7, 0x0EA7),
    (0x0EAA, 0x0EAB),
    (0x0EAD, 0x0EB0),
    (0x0EB2, 0x0EB3),
    (0x0EBD, 0x0EBD),
    (0x0EC0, 0x0EC4),
    (0x0EC6, 0x0EC6),
    (0x0EDC, 0x0EDF),
    (0x0F00, 0x0F00),
    (0x0F40, 0x0F47),
    (0x0F49, 0x0F6C),
    (0x0F88, 0x0F8C),
    (0x1000, 0x102A),
    (0x103F, 0x103F),
    (0x1050, 0x1055),
    (0x105A, 0x105D),
    (0x1061, 0x1061),
    (0x1065, 0x1066),
    (0x106E, 0x1070),
    (0x1075, 0x1081),
    (0x108E, 0x108E),
    (0x10A0, 0x10C5),
    (0x10C7, 0x10C7),
    (0x10CD, 0x10CD),
    (0x10D0, 0x10FA),
    (0x10FC, 0x1248),
    (0x124A, 0x124D),
    (0x1250, 0x1256),
    (0x1258, 0x1258),
    (0x125A, 0x125D),
    (0x1260, 0x1288),
    (0x128A, 0x128D),
    (0x1290, 0x12B0),
    (0x12B2, 0x12B5),
    (0x12B8, 0x12BE),
    (0x12C0, 0x12C0),
    (0x12C2, 0x12C5),
    (0x12C8, 0x12D6),
    (0x12D8, 0x1310),
    (0x1312, 0x1315),
    (0x1318, 0x135A),
    (0x1380, 0x138F),
    (0x13A0, 0x13F4),
    (0x1401, 0x166C),
    (0x166F, 0x167F),
    (0x1681, 0x169A),
    (0x16A0, 0x16EA),
    (0x1700, 0x170C),
    (0x170E, 0x1711),
    (0x1720, 0x1731),
    (0x1740, 0x1751),
    (0x1760, 0x176C),
    (0x176E, 0x1770),
    (0x1780, 0x17B3),
    (0x17D7, 0x17D7),
    (0x17DC, 0x17DC),
    (0x1820, 0x1877),
    (0x1880, 0x18A8),
    (0x18AA, 0x18AA),
    (0x18B0, 0x18F5),
    (0x1900, 0x191C),
    (0x1950, 0x196D),
    (0x1970, 0x1974),
    (0x1980, 0x19AB),
    (0x19C1, 0x19C7),
    (0x1A00, 0x1A16),
    (0x1A20, 0x1A54),
    (0x1AA7, 0x1AA7),
    (0x1B05, 0x1B33),
    (0x1B45, 0x1B4B),
    (0x1B83, 0x1BA0),
    (0x1BAE, 0x1BAF),
    (0x1BBA, 0x1BE5),
    (0x1C00, 0x1C23),
    (0x1C4D, 0x1C4F),
    (0x1C5A, 0x1C7D),
    (0x1CE9, 0x1CEC),
    (0x1CEE, 0x1CF1),
    (0x1CF5, 0x1CF6),
    (0x1D00, 0x1DBF),
    (0x1E00, 0x1F15),
    (0x1F18, 0x1F1D),
    (0x1F20, 0x1F45),
    (0x1F48, 0x1F4D),
    (0x1F50, 0x1F57),
    (0x1F59, 0x1F59),
    (0x1F5B, 0x1F5B),
    (0x1F5D, 0x1F5D),
    (0x1F5F, 0x1F7D),
    (0x1F80, 0x1FB4),
    (0x1FB6, 0x1FBC),
    (0x1FBE, 0x1FBE),
    (0x1FC2, 0x1FC4),
    (0x1FC6, 0x1FCC),
    (0x1FD0, 0x1FD3),
    (0x1FD6, 0x1FDB),
    (0x1FE0, 0x1FEC),
    (0x1FF2, 0x1FF4),
    (0x1FF6, 0x1FFC),
    (0x2071, 0x2071),
    (0x207F, 0x207F),
    (0x2090, 0x209C),
    (0x2102, 0x2102),
    (0x2107, 0x2107),
    (0x210A, 0x2113),
    (0x2115, 0x2115),
    (0x2119, 0x211D),
    (0x2124, 0x2124),
    (0x2126, 0x2126),
    (0x2128, 0x2128),
    (0x212A, 0x212D),
    (0x212F, 0x2139),
    (0x213C, 0x213F),
    (0x2145, 0x2149),
    (0x214E, 0x214E),
    (0x2183, 0x2184),
    (0x2C00, 0x2C2E),
    (0x2C30, 0x2C5E),
    (0x2C60, 0x2CE4),
    (0x2CEB, 0x2CEE),
    (0x2CF2, 0x2CF3),
    (0x2D00, 0x2D25),
    (0x2D27, 0x2D27),
    (0x2D2D, 0x2D2D),
    (0x2D30, 0x2D67),
    (0x2D6F, 0x2D6F),
    (0x2D80, 0x2D96),
    (0x2DA0, 0x2DA6),
    (0x2DA8, 0x2DAE),
    (0x2DB0, 0x2DB6),
    (0x2DB8, 0x2DBE),
    (0x2DC0, 0x2DC6),
    (0x2DC8, 0x2DCE),
    (0x2DD0, 0x2DD6),
    (0x2DD8, 0x2DDE),
    (0x2E2F, 0x2E2F),
    (0x3005, 0x3006),
    (0x3031, 0x3035),
    (0x303B, 0x303C),
    (0x3041, 0x3096),
    (0x309D, 0x309F),
    (0x30A1, 0x30FA),
    (0x30FC, 0x30FF),
    (0x3105, 0x312D),
    (0x3131, 0x318E),
    (0x31A0, 0x31BA),
    (0x31F0, 0x31FF),
    (0x3400, 0x4DB5),
    (0x4E00, 0x9FCC),
    (0xA000, 0xA48C),
    (0xA4D0, 0xA4FD),
    (0xA500, 0xA60C),
    (0xA610, 0xA61F),
    (0xA62A, 0xA62B),
    (0xA640, 0xA66E),
    (0xA67F, 0xA697),
    (0xA6A0, 0xA6E5),
    (0xA717, 0xA71F),
    (0xA722, 0xA788),
    (0xA78B, 0xA78E),
    (0xA790, 0xA793),
    (0xA7A0, 0xA7AA),
    (0xA7F8, 0xA801),
    (0xA803, 0xA805),
    (0xA807, 0xA80A),
    (0xA80C, 0xA822),
    (0xA840, 0xA873),
    (0xA882, 0xA8B3),
    (0xA8F2, 0xA8F7),
    (0xA8FB, 0xA8FB),
    (0xA90A, 0xA925),
    (0xA930, 0xA946),
    (0xA960, 0xA97C),
    (0xA984, 0xA9B2),
    (0xA9CF, 0xA9CF),
    (0xAA00, 0xAA28),
    (0xAA40, 0xAA42),
    (0xAA44, 0xAA4B),
    (0xAA60, 0xAA76),
    (0xAA7A, 0xAA7A),
    (0xAA80, 0xAAAF),
    (0xAAB1, 0xAAB1),
    (0xAAB5, 0xAAB6),
    (0xAAB9, 0xAABD),
    (0xAAC0, 0xAAC0),
    (0xAAC2, 0xAAC2),
    (0xAADB, 0xAADD),
    (0xAAE0, 0xAAEA),
    (0xAAF2, 0xAAF4),
    (0xAB01, 0xAB06),
    (0xAB09, 0xAB0E),
    (0xAB11, 0xAB16),
    (0xAB20, 0xAB26),
    (0xAB28, 0xAB2E),
    (0xABC0, 0xABE2),
    (0xAC00, 0xD7A3),
    (0xD7B0, 0xD7C6),
    (0xD7CB, 0xD7FB),
    (0xF900, 0xFA6D),
    (0xFA70, 0xFAD9),
    (0xFB00, 0xFB06),
    (0xFB13, 0xFB17),
    (0xFB1D, 0xFB1D),
    (0xFB1F, 0xFB28),
    (0xFB2A, 0xFB36),
    (0xFB38, 0xFB3C),
    (0xFB3E, 0xFB3E),
    (0xFB40, 0xFB41),
    (0xFB43, 0xFB44),
    (0xFB46, 0xFBB1),
    (0xFBD3, 0xFD3D),
    (0xFD50, 0xFD8F),
    (0xFD92, 0xFDC7),
    (0xFDF0, 0xFDFB),
    (0xFE70, 0xFE74),
    (0xFE76, 0xFEFC),
    (0xFF21, 0xFF3A),
    (0xFF41, 0xFF5A),
    (0xFF66, 0xFFBE),
    (0xFFC2, 0xFFC7),
    (0xFFCA, 0xFFCF),
    (0xFFD2, 0xFFD7),
    (0xFFDA, 0xFFDC),
];

fn unicode_letter(c: char) -> bool {
    let Ok(u) = u16::try_from(u32::from(c)) else {
        return false;
    };
    UNICODE_LETTERS
        .binary_search_by(|&(lo, hi)| {
            if hi < u {
                std::cmp::Ordering::Less
            } else if lo > u {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// A character of `NODE_STRING`'s class `[A-Za-z0-9!"\#$%&'*+\.`?\\_\/]`.
fn node_char(c: char) -> bool {
    c.is_ascii_alphanumeric()
        || matches!(
            c,
            '!' | '"'
                | '#'
                | '$'
                | '%'
                | '&'
                | '\''
                | '*'
                | '+'
                | '.'
                | '`'
                | '?'
                | '\\'
                | '_'
                | '/'
        )
}

/// jison's lexer over `text`.
pub struct Lexer<'a> {
    text: &'a str,
    pos: usize,
    stack: Vec<Cond>,
    done: bool,
    /// The DB's `firstGraph` flag, which only the lexer reads.
    first_graph: bool,
    /// The `direction` matches of the current line.
    lines: RefCell<Option<Lines>>,
    /// The `@`s of the current run of id characters.
    runs: RefCell<Option<Runs>>,
}

/// The `direction <dir>` matches of a line: where each starts, its direction and the end of
/// its line.
struct Lines {
    start: usize,
    end: usize,
    matches: Vec<(usize, String, usize)>,
}

/// The `@`s of a run of `LINK_ID` characters that a character other than `{` or `"` follows.
struct Runs {
    start: usize,
    end: usize,
    ats: Vec<usize>,
}

impl<'a> Lexer<'a> {
    /// A lexer at the start of `text`.
    pub fn new(text: &'a str) -> Self {
        Self {
            text,
            pos: 0,
            stack: vec![Cond::Initial],
            done: false,
            first_graph: true,
            lines: RefCell::new(None),
            runs: RefCell::new(None),
        }
    }

    fn rest(&self) -> &'a str {
        &self.text[self.pos..]
    }

    /// The character at byte `i` of the rest.
    fn at(&self, i: usize) -> Option<char> {
        self.rest().get(i..).and_then(|s| s.chars().next())
    }

    /// `s` at the start of the rest.
    fn literal(&self, s: &str) -> Option<usize> {
        self.rest().starts_with(s).then_some(s.len())
    }

    /// `s\b` at the start of the rest (`s` ends with a word character).
    fn keyword(&self, s: &str) -> Option<usize> {
        let n = self.literal(s)?;
        (!self.at(n).is_some_and(word)).then_some(n)
    }

    /// The end of the run of characters from `i` that `f` accepts.
    fn run(&self, i: usize, f: impl Fn(char) -> bool) -> usize {
        let r = self.rest();
        r[i..]
            .char_indices()
            .find(|&(_, c)| !f(c))
            .map_or(r.len(), |(k, _)| i + k)
    }

    /// `\s*` from `i`.
    fn spaces(&self, i: usize) -> usize {
        self.run(i, is_space)
    }

    /// A run of at least one character `f` accepts, from the start.
    fn some(&self, f: impl Fn(char) -> bool) -> Option<usize> {
        let n = self.run(0, f);
        (n > 0).then_some(n)
    }

    /// One character `f` accepts.
    fn one(&self, f: impl Fn(char) -> bool) -> Option<usize> {
        self.at(0).filter(|&c| f(c)).map(char::len_utf8)
    }

    /// `<kw>\s*<c>\s*`.
    fn label(&self, kw: &str, c: char) -> Option<usize> {
        let n = self.literal(kw)?;
        let i = self.spaces(n);
        (self.at(i) == Some(c)).then(|| self.spaces(i + 1))
    }

    /// `\s*[xo<]?` from the start, then `body` at the position it reaches, then `\s*`.
    fn link(&self, opener: &[char], body: impl Fn(usize) -> Option<usize>) -> Option<usize> {
        let i = self.spaces(0);
        if let Some(c) = self.at(i)
            && opener.contains(&c)
            && let Some(j) = body(i + 1)
        {
            return Some(self.spaces(j));
        }
        body(i).map(|j| self.spaces(j))
    }

    /// `X X+ [X…]` (`--+[-xo>]`, `==+[=xo>]`) from `i`: the end.
    fn long_link(&self, i: usize, x: char) -> Option<usize> {
        let end = self.run(i, |c| c == x);
        let n = end - i;
        match self.at(end) {
            Some(c) if n >= 2 && (c == 'x' || c == 'o' || c == '>') => Some(end + 1),
            _ if n >= 3 => Some(end),
            _ => None,
        }
    }

    /// `.*direction\s+<d>[^\n]*`. The line's matches are found once and kept, as every
    /// token of the line tries the rule.
    fn direction(&self, d: &str) -> Option<usize> {
        let mut cache = self.lines.borrow_mut();
        if !cache
            .as_ref()
            .is_some_and(|c| c.start <= self.pos && self.pos <= c.end)
        {
            let end = self.pos + self.run(0, dot);
            let line = &self.text[self.pos..end];
            let mut matches = Vec::new();
            let mut from = 0;
            while let Some(k) = line[from..].find("direction") {
                let q = from + k;
                let s = self.pos + q + "direction".len();
                let e = s + self.text[s..]
                    .char_indices()
                    .find(|&(_, c)| !is_space(c))
                    .map_or(self.text.len() - s, |(n, _)| n);
                if e > s {
                    let dir = self.text[e..].get(..2).unwrap_or("").to_owned();
                    let tail = e + dir.len();
                    let last = tail
                        + self.text[tail..]
                            .find('\n')
                            .unwrap_or(self.text.len() - tail);
                    matches.push((self.pos + q, dir, last));
                }
                from = q + 1;
            }
            *cache = Some(Lines {
                start: self.pos,
                end,
                matches,
            });
        }
        let c = cache.as_ref().expect("just set");
        // `.*` is greedy: the last start that matches wins.
        c.matches
            .iter()
            .rev()
            .take_while(|(q, _, _)| *q >= self.pos)
            .find(|(_, dir, _)| dir == d)
            .map(|&(_, _, last)| last - self.pos)
    }

    /// `[^\s\"\[\]\(\)\{\}\|]+@(?=[^\{\"])`. The run's `@`s are found once and kept, as
    /// every token of the run tries the rule.
    fn link_id(&self) -> Option<usize> {
        let in_run =
            |c: char| !is_space(c) && !matches!(c, '"' | '[' | ']' | '(' | ')' | '{' | '}' | '|');
        if !self.at(0).is_some_and(in_run) {
            return None;
        }
        let mut cache = self.runs.borrow_mut();
        if !cache
            .as_ref()
            .is_some_and(|c| c.start <= self.pos && self.pos < c.end)
        {
            let end = self.pos + self.run(0, in_run);
            let ats = self.text[self.pos..end]
                .char_indices()
                .filter(|&(k, c)| {
                    c == '@'
                        && self.text[self.pos + k + 1..]
                            .chars()
                            .next()
                            .is_some_and(|n| n != '{' && n != '"')
                })
                .map(|(k, _)| self.pos + k)
                .collect();
            *cache = Some(Runs {
                start: self.pos,
                end,
                ats,
            });
        }
        let c = cache.as_ref().expect("just set");
        c.ats
            .last()
            .filter(|&&k| k > self.pos)
            .map(|&k| k + 1 - self.pos)
    }

    /// The length rule `rule` matches at the current position, if it does.
    #[allow(clippy::too_many_lines)]
    fn try_rule(&self, rule: u8) -> Option<usize> {
        let r = self.rest();
        let first = self.at(0);
        let is = |c: char| (first == Some(c)).then_some(1);
        match rule {
            0 => self.label("accTitle", ':'),
            // `(?!\n||)*[^\n]*`: the lookahead never matches, so this is `[^\n]*`.
            1 | 3 => Some(self.run(0, |c| c != '\n')),
            2 => self.label("accDescr", ':'),
            4 => self.label("accDescr", '{'),
            5 | 12 => is('}'),
            6 => Some(self.run(0, |c| c != '}')),
            7 => self.literal("@{"),
            8 | 9 | 23 | 24 | 118 => is('"'),
            10 => self.some(|c| c != '"'),
            11 => self.some(|c| !matches!(c, '}' | '^' | '"')),
            13 => {
                let n = self.literal("call")?;
                let e = self.spaces(n);
                (e > n).then_some(e)
            }
            14 => {
                let n = self.literal("(")?;
                let e = self.spaces(n);
                (self.at(e) == Some(')')).then_some(e + 1)
            }
            15 => is('('),
            16 => Some(self.run(0, |c| c != '(')),
            17 => is(')'),
            18 => Some(self.run(0, |c| c != ')')),
            19 => self.some(|c| c != '`' && c != '"'),
            20 => self.literal("`\""),
            21 => self.literal("\"`"),
            22 => self.some(|c| c != '"'),
            25 => self.keyword("style"),
            26 => self.keyword("default"),
            27 => self.keyword("linkStyle"),
            28 => self.keyword("interpolate"),
            29 => self.keyword("classDef"),
            30 => self.keyword("class"),
            31 => {
                let n = self.literal("href")?;
                self.at(n)
                    .filter(|&c| is_space(c))
                    .map(|c| n + c.len_utf8())
            }
            32 => {
                let n = self.literal("click")?;
                let e = self.spaces(n);
                (e > n).then_some(e)
            }
            33 => self.one(is_space),
            34 => Some(self.run(0, |c| !is_space(c))),
            35 => self.keyword("flowchart-elk"),
            36 => self.keyword("swimlane-beta"),
            37 => self.keyword("graph"),
            38 => self.keyword("flowchart"),
            39 => self.keyword("subgraph"),
            40 => self.keyword("end").map(|n| self.spaces(n)),
            41 => self.keyword("_self"),
            42 => self.keyword("_blank"),
            43 => self.keyword("_parent"),
            44 => self.keyword("_top"),
            // `(\r?\n)*\s*\n`: white space up to its last line break.
            45 => {
                let end = self.spaces(0);
                r[..end].rfind('\n').map(|k| k + 1)
            }
            46..=51 => {
                let d = ["LR", "RL", "TB", "BT", "TD", "BR"][usize::from(rule - 46)];
                let i = self.spaces(0);
                (r[i..].starts_with(d) && !self.at(i + 2).is_some_and(word)).then_some(i + 2)
            }
            52..=54 => {
                let c = ['<', '>', '^'][usize::from(rule - 52)];
                let i = self.spaces(0);
                (self.at(i) == Some(c)).then_some(i + 1)
            }
            55 => {
                let i = self.spaces(0);
                (self.at(i) == Some('v') && !self.at(i + 1).is_some_and(word)).then_some(i + 1)
            }
            56..=60 => self.direction(["TB", "BT", "RL", "LR", "TD"][usize::from(rule - 56)]),
            // `[^\s\"\[\]\(\)\{\}\|]+@(?=[^\{\"])`
            61 => self.link_id(),
            62 => self.some(|c| c.is_ascii_digit()),
            63 | 104 => is('#'),
            64 => self.literal(":::"),
            65 => is(':'),
            66 | 105 => is('&'),
            67 => is(';'),
            68 => is(','),
            69 | 103 => is('*'),
            70 => self.link(&['x', 'o', '<'], |i| self.long_link(i, '-')),
            71 => self.link(&['x', 'o', '<'], |i| {
                self.rest()[i..].starts_with("--").then_some(i + 2)
            }),
            // `[^-]|-(?!-)+`
            72 => {
                let c = first?;
                (c != '-' || self.at(1) != Some('-')).then_some(c.len_utf8())
            }
            73 => self.link(&['x', 'o', '<'], |i| self.long_link(i, '=')),
            74 => self.link(&['x', 'o', '<'], |i| {
                self.rest()[i..].starts_with("==").then_some(i + 2)
            }),
            // `[^=]|=(?!)`
            75 => self.one(|c| c != '='),
            // `-?\.+-[xo>]?`
            76 => self.link(&['x', 'o', '<'], |i| {
                let i = if self.at(i) == Some('-') { i + 1 } else { i };
                let e = self.run(i, |c| c == '.');
                if e == i || self.at(e) != Some('-') {
                    return None;
                }
                Some(match self.at(e + 1) {
                    Some('x' | 'o' | '>') => e + 2,
                    _ => e + 1,
                })
            }),
            77 => self.link(&['x', 'o', '<'], |i| {
                self.rest()[i..].starts_with("-.").then_some(i + 2)
            }),
            // `[^\.]|\.(?!)`
            78 => self.one(|c| c != '.'),
            // `\s*~~[\~]+\s*`
            79 => {
                let i = self.spaces(0);
                let e = self.run(i, |c| c == '~');
                (e - i >= 3).then(|| self.spaces(e))
            }
            80 => (matches!(first, Some('-' | '/' | ')')) && self.at(1) == Some(')')).then_some(2),
            // `[^\(\)\[\]\{\}]|!\)+`: the first alternative takes the `!` too.
            81 => self.one(|c| !matches!(c, '(' | ')' | '[' | ']' | '{' | '}')),
            82 => self.literal("(-"),
            83 => self.literal("])"),
            84 => self.literal("(["),
            85 => self.literal("]]"),
            86 => self.literal("[["),
            87 => self.literal("[|"),
            88 | 99 => is('>'),
            89 => self.literal(")]"),
            90 => self.literal("[("),
            91 => self.literal(")))"),
            92 => self.literal("((("),
            // `[\\(?=\])][\]]`
            93 => (matches!(first, Some('\\' | '(' | '?' | '=' | ']' | ')'))
                && self.at(1) == Some(']'))
            .then_some(2),
            94 => self.literal("/]"),
            // `\/(?!\])|\\(?!\])|[^\\\[\]\(\)\{\}\/]+`
            95 => match first? {
                '/' | '\\' => (self.at(1) != Some(']')).then_some(1),
                _ => self.some(|c| !matches!(c, '\\' | '[' | ']' | '(' | ')' | '{' | '}' | '/')),
            },
            96 => self.literal("[/"),
            97 => self.literal("[\\"),
            98 => is('<'),
            100 => is('^'),
            101 => self.literal("\\|"),
            102 => self.keyword("v"),
            // `([A-Za-z0-9!"\#$%&'*+\.`?\\_\/]|-(?=[^\>\-\.])|(?!))+`
            106 => {
                let mut i = 0;
                while let Some(c) = self.at(i) {
                    let ok = node_char(c)
                        || (c == '-'
                            && self
                                .at(i + 1)
                                .is_some_and(|n| !matches!(n, '>' | '-' | '.')));
                    if !ok {
                        break;
                    }
                    i += c.len_utf8();
                }
                (i > 0).then_some(i)
            }
            107 => is('-'),
            108 => self.one(unicode_letter),
            109 | 110 => is('|'),
            111 => is(')'),
            112 => is('('),
            113 => is(']'),
            114 => is('['),
            115 => is('}'),
            116 => is('{'),
            117 => self.some(|c| !matches!(c, '[' | ']' | '(' | ')' | '{' | '}' | '|' | '"')),
            // `(\r?\n)+`
            119 => {
                let mut i = 0;
                loop {
                    if r[i..].starts_with('\n') {
                        i += 1;
                    } else if r[i..].starts_with("\r\n") {
                        i += 2;
                    } else {
                        break;
                    }
                }
                (i > 0).then_some(i)
            }
            120 => self.some(|c| c != '\n' && c != '\r' && is_space(c)),
            121 => r.is_empty().then_some(0),
            _ => None,
        }
    }

    fn push(&mut self, c: Cond) {
        self.stack.push(c);
    }

    fn pop(&mut self) {
        if self.stack.len() > 1 {
            self.stack.pop();
        }
    }

    /// The rule's action; it may change the token's text.
    #[allow(clippy::too_many_lines)]
    fn act(&mut self, rule: u8, text: &mut String) -> Effect {
        use Effect::{Skip, Token as T};
        use sym::*;
        let t = |s: u16| T(Some(s));
        match rule {
            0 => {
                self.push(Cond::AccTitle);
                t(ACC_TITLE)
            }
            1 => {
                self.pop();
                t(ACC_TITLE_VALUE)
            }
            2 => {
                self.push(Cond::AccDescr);
                t(ACC_DESCR)
            }
            3 => {
                self.pop();
                t(ACC_DESCR_VALUE)
            }
            4 => {
                self.push(Cond::AccDescrMultiline);
                Skip
            }
            5 | 12 | 14 | 17 | 20 | 23 | 33 => {
                self.pop();
                Skip
            }
            6 => t(ACC_DESCR_MULTILINE_VALUE),
            7 => {
                self.push(Cond::ShapeData);
                text.clear();
                t(SHAPE_DATA)
            }
            8 => {
                self.push(Cond::ShapeDataStr);
                t(SHAPE_DATA)
            }
            9 => {
                self.pop();
                t(SHAPE_DATA)
            }
            10 => {
                *text = br_lines(text);
                t(SHAPE_DATA)
            }
            11 => t(SHAPE_DATA),
            13 => {
                self.push(Cond::CallbackName);
                Skip
            }
            15 => {
                self.pop();
                self.push(Cond::CallbackArgs);
                Skip
            }
            16 => t(CALLBACKNAME),
            18 => t(CALLBACKARGS),
            19 => t(MD_STR),
            21 => {
                self.push(Cond::MdString);
                Skip
            }
            22 => t(STR),
            24 => {
                self.push(Cond::Str);
                Skip
            }
            25 => t(STYLE),
            26 => t(DEFAULT),
            27 => t(LINKSTYLE),
            28 => t(INTERPOLATE),
            29 => t(CLASSDEF),
            30 => t(CLASS),
            31 => t(HREF),
            32 => {
                self.push(Cond::Click);
                Skip
            }
            34 => t(CLICK),
            35..=38 => {
                if self.first_graph {
                    self.first_graph = false;
                    self.push(Cond::Dir);
                }
                t(GRAPH)
            }
            39 => t(SUBGRAPH),
            40 => t(END),
            41..=44 => t(LINK_TARGET),
            45 => {
                self.pop();
                t(NODIR)
            }
            46..=55 => {
                self.pop();
                t(DIR)
            }
            56 => t(DIRECTION_TB),
            57 => t(DIRECTION_BT),
            58 => t(DIRECTION_RL),
            59 => t(DIRECTION_LR),
            60 => t(DIRECTION_TD),
            61 => t(LINK_ID),
            62 => t(NUM),
            63 | 104 => t(BRKT),
            64 => t(STYLE_SEPARATOR),
            65 => t(COLON),
            66 | 105 => t(AMP),
            67 => t(SEMI),
            68 => t(COMMA),
            69 | 103 => t(MULT),
            70 | 73 | 76 => {
                self.pop();
                t(LINK)
            }
            71 => {
                self.push(Cond::EdgeText);
                t(START_LINK)
            }
            74 => {
                self.push(Cond::ThickEdgeText);
                t(START_LINK)
            }
            77 => {
                self.push(Cond::DottedEdgeText);
                t(START_LINK)
            }
            72 | 75 | 78 => t(EDGE_TEXT),
            79 => t(LINK),
            80 => {
                self.pop();
                t(ELLIPSE_END)
            }
            81 | 95 | 117 => t(TEXT),
            82 => {
                self.push(Cond::EllipseText);
                t(ELLIPSE_START)
            }
            83 => {
                self.pop();
                t(STADIUMEND)
            }
            84 => {
                self.push(Cond::Text);
                t(STADIUMSTART)
            }
            85 => {
                self.pop();
                t(SUBROUTINEEND)
            }
            86 => {
                self.push(Cond::Text);
                t(SUBROUTINESTART)
            }
            87 => t(VERTEX_WITH_PROPS_START),
            88 => {
                self.push(Cond::Text);
                t(TAGEND)
            }
            89 => {
                self.pop();
                t(CYLINDEREND)
            }
            90 => {
                self.push(Cond::Text);
                t(CYLINDERSTART)
            }
            91 => {
                self.pop();
                t(DOUBLECIRCLEEND)
            }
            92 => {
                self.push(Cond::Text);
                t(DOUBLECIRCLESTART)
            }
            93 => {
                self.pop();
                t(TRAPEND)
            }
            94 => {
                self.pop();
                t(INVTRAPEND)
            }
            96 => {
                self.push(Cond::TrapText);
                t(TRAPSTART)
            }
            97 => {
                self.push(Cond::TrapText);
                t(INVTRAPSTART)
            }
            98 => t(TAGSTART),
            99 => t(TAGEND),
            100 => t(UP),
            // `SEP` and `QUOTE` are not symbols of the grammar.
            101 | 118 => T(None),
            102 => t(DOWN),
            106 => t(NODE_STRING),
            107 => t(MINUS),
            108 => t(UNICODE_TEXT),
            109 => {
                self.pop();
                t(PIPE)
            }
            110 => {
                self.push(Cond::Text);
                t(PIPE)
            }
            111 => {
                self.pop();
                t(PE)
            }
            112 => {
                self.push(Cond::Text);
                t(PS)
            }
            113 => {
                self.pop();
                t(SQE)
            }
            114 => {
                self.push(Cond::Text);
                t(SQS)
            }
            115 => {
                self.pop();
                t(DIAMOND_STOP)
            }
            116 => {
                self.push(Cond::Text);
                t(DIAMOND_START)
            }
            119 => t(NEWLINE),
            120 => t(SPACE),
            121 => t(EOF_TOKEN),
            _ => Skip,
        }
    }

    /// The next token: its symbol (`None` for one the grammar does not know) and text.
    ///
    /// # Errors
    ///
    /// No rule matches.
    pub fn next_token(&mut self) -> Result<(Option<u16>, Token), LexError> {
        loop {
            if self.done {
                let at = self.text.len();
                return Ok((
                    Some(EOF),
                    Token {
                        text: String::new(),
                        start: at,
                        end: at,
                    },
                ));
            }
            if self.rest().is_empty() {
                self.done = true;
            }
            let cond = *self.stack.last().expect("never empty");
            let found = cond
                .rules()
                .iter()
                .find_map(|&rule| self.try_rule(rule).map(|n| (rule, n)));
            let Some((rule, n)) = found else {
                if self.rest().is_empty() {
                    continue;
                }
                return Err(LexError { at: self.pos });
            };
            let start = self.pos;
            self.pos += n;
            let mut text = self.text[start..self.pos].to_owned();
            if let Effect::Token(symbol) = self.act(rule, &mut text) {
                return Ok((
                    symbol,
                    Token {
                        text,
                        start,
                        end: self.pos,
                    },
                ));
            }
        }
    }
}

/// `yytext.replace(/\n\s*/g, "<br/>")`.
fn br_lines(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\n' {
            while chars.peek().is_some_and(|&c| is_space(c)) {
                chars.next();
            }
            out.push_str("<br/>");
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::sym::*;
    use super::*;

    fn tokens(text: &str) -> Vec<(Option<u16>, String)> {
        let mut l = Lexer::new(text);
        let mut out = Vec::new();
        loop {
            let (s, t) = l.next_token().unwrap();
            out.push((s, t.text));
            if s == Some(EOF) {
                return out;
            }
        }
    }

    fn symbols(text: &str) -> Vec<Option<u16>> {
        tokens(text).into_iter().map(|(s, _)| s).collect()
    }

    #[test]
    fn graph_and_direction() {
        assert_eq!(
            symbols("swimlane-beta LR\nA-->B\n"),
            [
                Some(GRAPH),
                Some(DIR),
                Some(NEWLINE),
                Some(NODE_STRING),
                Some(LINK),
                Some(NODE_STRING),
                Some(NEWLINE),
                Some(EOF_TOKEN),
                Some(EOF)
            ]
        );
        assert_eq!(
            symbols("swimlane-beta\n"),
            [Some(GRAPH), Some(NODIR), Some(EOF_TOKEN), Some(EOF)]
        );
    }

    #[test]
    fn links_with_text() {
        let t = tokens("A-- hi -->B");
        assert_eq!(t[1], (Some(START_LINK), "-- ".to_owned()));
        assert_eq!(t[2].0, Some(EDGE_TEXT));
        assert_eq!(t[4], (Some(LINK), " -->".to_owned()));
        assert_eq!(tokens("A-.->B")[1], (Some(LINK), "-.->".to_owned()));
        assert_eq!(tokens("A ~~~ B")[1], (Some(LINK), " ~~~ ".to_owned()));
        assert_eq!(tokens("A---B")[1], (Some(LINK), "---".to_owned()));
        assert_eq!(tokens("e1@-->B")[0], (Some(LINK_ID), "e1@".to_owned()));
    }

    #[test]
    fn shapes_and_text() {
        assert_eq!(
            symbols("A[a b](c)"),
            [
                Some(NODE_STRING),
                Some(SQS),
                Some(TEXT),
                Some(SQE),
                Some(PS),
                Some(TEXT),
                Some(PE),
                Some(EOF_TOKEN),
                Some(EOF)
            ]
        );
        let t = tokens("A@{ shape: \"x\ny\" }");
        assert_eq!(t[1], (Some(SHAPE_DATA), String::new()));
        assert!(t.iter().any(|(_, s)| s == "x<br/>y"));
        assert!(Lexer::new("A[\u{1F600}]").next_token().is_ok());
        assert!(Lexer::new("\u{1F600}").next_token().is_err());
    }

    #[test]
    fn direction_statements() {
        assert_eq!(tokens(" direction LR x\n")[0].0, Some(DIRECTION_LR));
        assert_eq!(symbols("click A")[0], Some(CLICK));
    }
}
