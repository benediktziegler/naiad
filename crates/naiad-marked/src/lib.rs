// Ported from marked 16.3.0 (`src/Lexer.ts`, `src/Tokenizer.ts`, `src/rules.ts`,
// `src/helpers.ts`), as mermaid 12.3.0 runs it, and from mermaid 12.3.0's
// `src/rendering-util/handle-markdown-text.ts` (`markdownToHTML`).
// marked: Copyright (c) 2018+, MarkedJS; Copyright (c) 2011-2018, Christopher Jeffrey. MIT
// License (see THIRD_PARTY_NOTICES).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Mermaid 12's markdown labels for naiad's experimental diagrams.
//!
//! Mermaid 12 turns the markdown of kanban, mindmap, block and architecture labels into HTML
//! with [marked](https://marked.js.org)'s lexer and its own `markdownToHTML`. This crate
//! ports both: [`Marked::lex`] gives marked's tokens, [`Marked::to_html`] the HTML Mermaid 12
//! writes into the label. marked's regular expressions are kept as marked writes them
//! (`src/rules.rs`, generated from marked by
//! `conformance/experimental/tools/marked-rules.mjs`) and run with fancy-regex.
//!
//! [`html`] cleans HTML as Mermaid 12's DOMPurify calls do, replaces icon codes, and reads the
//! HTML as a browser does, into naiad's label markup.
//!
//! Lexing is bounded: every regular expression gets a step limit, nesting a depth limit, and
//! a [`Marked`] a work budget; past them [`Marked::to_html`] returns `None`.
//!
//! Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. marked: Copyright (c)
//! 2018+, MarkedJS; Copyright (c) 2011-2018, Christopher Jeffrey, MIT License. See
//! `THIRD_PARTY_NOTICES` at the repository root.

pub mod html;
mod html_tables;
mod js;
mod lexer;
mod rules;

pub use lexer::{DEFAULT_BUDGET, Kind, MAX_MARKDOWN, Marked, Token};
pub use rules::VERSION;
