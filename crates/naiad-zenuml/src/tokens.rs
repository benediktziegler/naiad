// Ported from @mermaid-js/diagram-zenuml 13.0.0, `src/parser/tokens.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The ZenUML token kinds, numbered from `FIRST_DIAGRAM_KIND` as upstream numbers them.

use naiad_core::parser_kit::{FIRST_DIAGRAM_KIND, KindSet, TokenStream, kind};

const F: u16 = FIRST_DIAGRAM_KIND;

/// The `zenuml` header.
pub const HEADER: u16 = F;
/// `title` starting a diagram title line.
pub const TITLE: u16 = F + 1;
/// The text following `title` to the end of the line.
pub const TITLE_TEXT: u16 = F + 2;
/// `accTitle: …` to the end of the line or a `%%` comment.
pub const ACC_TITLE: u16 = F + 3;
/// `accDescr: …` or `accDescr { … }`.
pub const ACC_DESCR: u16 = F + 4;
/// `// …` ZenUML comment.
pub const ZEN_COMMENT: u16 = F + 5;
/// `== …` divider line.
pub const DIVIDER: u16 = F + 6;
/// `<<…>>` stereotype annotation on a participant.
pub const STEREOTYPE: u16 = F + 7;
/// Ignored PlantUML wrapper (`@startuml`, `@enduml`, `@startzenuml`, `@endzenuml`).
pub const WRAPPER: u16 = F + 8;
/// `@Actor`, `@Database`, `@Starter`, `@return`, `@reply`, `@EC2`, …
pub const ANNOTATOR: u16 = F + 9;
/// `#HEX` or `#name` colour on a participant or group.
pub const COLOR: u16 = F + 10;
/// `as` keyword in participant alias declarations.
pub const AS: u16 = F + 11;
/// `group` keyword.
pub const GROUP: u16 = F + 12;
/// `new` keyword in creation messages.
pub const NEW: u16 = F + 13;
/// `return` keyword in reply messages.
pub const RETURN: u16 = F + 14;
/// `if` keyword.
pub const IF: u16 = F + 15;
/// `else` keyword.
pub const ELSE: u16 = F + 16;
/// `while` keyword.
pub const WHILE: u16 = F + 17;
/// `for` keyword.
pub const FOR: u16 = F + 18;
/// `forEach` or `foreach` keyword.
pub const FOR_EACH: u16 = F + 19;
/// `loop` keyword.
pub const LOOP: u16 = F + 20;
/// `opt` keyword.
pub const OPT: u16 = F + 21;
/// `par` keyword.
pub const PAR: u16 = F + 22;
/// `try` keyword.
pub const TRY: u16 = F + 23;
/// `catch` keyword.
pub const CATCH: u16 = F + 24;
/// `finally` keyword.
pub const FINALLY: u16 = F + 25;
/// `critical` keyword.
pub const CRITICAL: u16 = F + 26;
/// `section` or `frame` keyword.
pub const SECTION: u16 = F + 27;
/// `ref` keyword.
pub const REF: u16 = F + 28;
/// `const`, `readonly`, `static`, `await`.
pub const MODIFIER: u16 = F + 29;
/// `true`, `false`, `null`, `nil`.
pub const LITERAL: u16 = F + 30;
/// `-->` dashed return arrow.
pub const RETURN_ARROW: u16 = F + 31;
/// `->` async or explicit-sender arrow.
pub const ARROW: u16 = F + 32;
/// Expression operator.
pub const OP: u16 = F + 33;
/// `=` assignment operator.
pub const EQUALS: u16 = F + 34;
/// `{`.
pub const LBRACE: u16 = F + 35;
/// `}`.
pub const RBRACE: u16 = F + 36;
/// `(`.
pub const LPAREN: u16 = F + 37;
/// `)`.
pub const RPAREN: u16 = F + 38;
/// `.`.
pub const DOT: u16 = F + 39;
/// `,`.
pub const COMMA: u16 = F + 40;
/// `:`.
pub const COLON: u16 = F + 41;
/// `;`.
pub const SEMI: u16 = F + 42;
/// Async message text after `:` to the end of the line.
pub const ASYNC_TEXT: u16 = F + 43;
/// `"…"` quoted string.
pub const STRING: u16 = F + 44;
/// Numeric literal.
pub const NUMBER: u16 = F + 45;
/// Identifier (participant, method, variable, type).
pub const IDENT: u16 = F + 46;
/// `[rocket]` emoji shortcode before a name (skipped as trivia; the parser looks it up).
pub const EMOJI: u16 = F + 47;

/// Trivia skipped by the parser: `%%` comments, directives, spaces and emoji shortcodes.
pub const TRIVIA: KindSet = KindSet::of(&[kind::COMMENT, kind::DIRECTIVE, kind::SPACE, EMOJI]);

/// Unpaired braces and exception boundaries from `start` on, excluding tokens inside arguments
/// (`unmatchedClosingBraces`): a `catch`, `finally` or `}` outside every open `{`.
pub fn unmatched_closing_braces(tokens: &TokenStream, start: usize) -> Vec<usize> {
    let mut closers = Vec::new();
    let (mut depth, mut parens) = (0usize, 0usize);
    for (index, &k) in tokens
        .kind
        .iter()
        .enumerate()
        .take(tokens.len())
        .skip(start)
    {
        if k == LPAREN {
            parens += 1;
        }
        if parens > 0 {
            if k == RPAREN {
                parens -= 1;
            }
            continue;
        }
        if depth == 0 && matches!(k, CATCH | FINALLY | RBRACE) {
            closers.push(index);
            continue;
        }
        if k == LBRACE {
            depth += 1;
        }
        if k == RBRACE {
            depth = depth.saturating_sub(1);
        }
    }
    closers
}
