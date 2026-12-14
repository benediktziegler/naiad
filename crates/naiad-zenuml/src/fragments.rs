// Ported from @mermaid-js/diagram-zenuml 13.0.0-beta.1, `src/parser/fragments.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Fragment (`if`/`else`, loops, `opt`, `par`, `try`/`catch`/`finally`, `critical`, `section`)
//! and `ref` statement parsers.

use naiad_core::preprocess::js_trim;

use crate::model::{Fragment, FragmentSection, Reference, Statement};
use crate::parser::{Ctx, Parser, R, ZENUML_PARSE, is_stmt_end};
use crate::tokens::*;

/// The fragment kind of a keyword token that is not a loop.
fn fragment_kind_of(token_kind: u16) -> &'static str {
    match token_kind {
        OPT => "opt",
        PAR => "par",
        CRITICAL => "critical",
        _ => "section",
    }
}

impl<'a> Parser<'a> {
    /// The label after a fragment keyword: a parenthesised text, a string or identifiers.
    fn read_optional_fragment_label(&mut self, keyword: &str) -> R<Option<String>> {
        if self.c.at(LPAREN) {
            return Ok(Some(
                self.read_paren_text(&format!("`{keyword}` label"))?.text,
            ));
        }
        if self.c.at(STRING) {
            return Ok(Some(self.read_string_token().name));
        }
        if self.c.at(IDENT) {
            let start = self.c.start();
            let mut end = self.c.end();
            self.c.next();
            while self.c.at(IDENT) || self.c.at(NUMBER) {
                end = self.c.end();
                self.c.next();
            }
            return Ok(Some(js_trim(&self.text_at(start, end)).to_owned()));
        }
        Ok(None)
    }

    /// Reads one section's block and appends it as a section (upstream's `appendSection`),
    /// returning where the block ends.
    fn append_section(
        &mut self,
        sections: &mut Vec<FragmentSection>,
        kind: &str,
        label: Option<String>,
        ctx: &Ctx,
    ) -> R<()> {
        let block = self.parse_block(ctx.caller.clone(), ctx.parent_caller.clone(), ctx.depth)?;
        let ast = self.stmt_ast_id();
        sections.push(FragmentSection {
            kind: kind.to_owned(),
            label,
            statements: block.statements,
            ast,
        });
        Ok(())
    }

    /// Pushes a fragment statement (upstream's `emitFragment`).
    fn emit_fragment(
        &mut self,
        out: &mut Vec<Statement>,
        fragment: &'static str,
        label: Option<String>,
        comment: Option<String>,
        sections: Vec<FragmentSection>,
    ) {
        let ast = self.fragment_ast_id(fragment);
        out.push(Statement::Fragment(Fragment {
            ast,
            fragment,
            label,
            comment,
            sections,
        }));
    }

    /// An `if` fragment with its `else if` and `else` branches.
    pub(crate) fn parse_if_fragment(&mut self, ctx: &Ctx, out: &mut Vec<Statement>) -> R<()> {
        let comment = self.take_comment();
        self.c.next(); // if
        let cond = if self.c.at(LPAREN) {
            Some(self.read_paren_text("`if` condition")?.text)
        } else {
            None
        };
        self.skip_newlines();
        let mut sections = Vec::new();
        self.append_section(&mut sections, "if", cond.clone(), ctx)?;
        // The first block was parsed with the `if` kind; the branches follow it.
        loop {
            self.skip_newlines();
            if !self.c.at(ELSE) {
                break;
            }
            let more = self.parse_else_branch(ctx, &mut sections)?;
            if !more {
                break;
            }
        }
        self.emit_fragment(out, "alt", cond, comment, sections);
        Ok(())
    }

    /// One `else` or `else if` branch; `true` when it was an `else if`.
    fn parse_else_branch(&mut self, ctx: &Ctx, sections: &mut Vec<FragmentSection>) -> R<bool> {
        self.c.next(); // else
        let is_else_if = self.c.eat(IF);
        let kind = if is_else_if { "else if" } else { "else" };
        let label = if is_else_if && self.c.at(LPAREN) {
            Some(self.read_paren_text("`else if` condition")?.text)
        } else {
            None
        };
        self.skip_newlines();
        self.append_section(sections, kind, label, ctx)?;
        Ok(is_else_if)
    }

    /// A fragment with one section: `while`, `for`, `forEach`, `loop`, `opt`, `par`,
    /// `critical` and `section`.
    pub(crate) fn parse_single_section_fragment(
        &mut self,
        ctx: &Ctx,
        out: &mut Vec<Statement>,
        is_loop: bool,
    ) -> R<()> {
        let comment = self.take_comment();
        let fragment = if is_loop {
            "loop"
        } else {
            fragment_kind_of(self.c.kind())
        };
        let keyword = self.cur_text();
        self.c.next();
        let label = self.read_optional_fragment_label(&keyword)?;
        self.skip_newlines();
        let mut sections = Vec::new();
        self.append_section(&mut sections, &keyword, label.clone(), ctx)?;
        self.emit_fragment(out, fragment, label, comment, sections);
        Ok(())
    }

    /// A `try` fragment with its `catch` and `finally` sections.
    pub(crate) fn parse_try_fragment(&mut self, ctx: &Ctx, out: &mut Vec<Statement>) -> R<()> {
        let comment = self.take_comment();
        self.c.next(); // try
        self.skip_newlines();
        let mut sections = Vec::new();
        self.append_section(&mut sections, "try", None, ctx)?;
        loop {
            self.skip_newlines();
            if !self.c.at(CATCH) {
                break;
            }
            self.c.next();
            let label = if self.c.at(LPAREN) {
                Some(self.read_paren_text("`catch` parameter")?.text)
            } else {
                None
            };
            self.skip_newlines();
            self.append_section(&mut sections, "catch", label, ctx)?;
        }
        self.skip_newlines();
        if self.c.at(FINALLY) {
            self.c.next();
            self.skip_newlines();
            self.append_section(&mut sections, "finally", None, ctx)?;
        }
        self.emit_fragment(out, "try", None, comment, sections);
        Ok(())
    }

    /// The `(A, B)` participants of a `ref`, each one referenced; returns them with the end.
    fn read_ref_participants(&mut self, initial_end: usize) -> R<(Vec<String>, usize)> {
        let mut participants = Vec::new();
        if !self.c.eat(LPAREN) {
            return Ok((participants, initial_end));
        }
        while !self.c.at(RPAREN) && !self.c.at(naiad_core::parser_kit::kind::EOF) {
            let read = self.read_name("a participant name in `ref(...)`")?;
            self.ref_participant(&read.name, read.span);
            participants.push(read.name);
            if !self.c.eat(COMMA) {
                break;
            }
        }
        if self.c.at(RPAREN) {
            let end = self.c.end();
            self.c.next();
            return Ok((participants, end));
        }
        let f = self.found();
        self.error(
            format!("Expected `)` after `ref` participants, got {f}."),
            self.c.span(),
            ZENUML_PARSE,
        );
        Ok((participants, initial_end))
    }

    /// The label of a `ref`: a string, or the text up to the end of the statement.
    fn read_ref_label(&mut self, initial_end: usize) -> (String, usize) {
        if self.c.at(STRING) {
            let s = self.read_string_token();
            return (s.name, s.span.end);
        }
        if is_stmt_end(self.c.kind()) {
            return (String::new(), initial_end);
        }
        let label_start = self.c.start();
        let mut end = initial_end;
        let mut label_end = label_start;
        while !is_stmt_end(self.c.kind()) {
            label_end = self.c.end();
            end = self.c.end();
            self.c.next();
        }
        (
            js_trim(&self.text_at(label_start, label_end)).to_owned(),
            end,
        )
    }

    /// A `ref(…) label` statement.
    pub(crate) fn parse_ref_statement(&mut self, out: &mut Vec<Statement>) -> R<()> {
        let comment = self.take_comment();
        let init_end = self.c.end();
        self.c.next(); // ref
        let (participants, part_end) = self.read_ref_participants(init_end)?;
        let (label, _end) = self.read_ref_label(part_end);
        let ast = self.ref_ast_id();
        out.push(Statement::Ref(Reference {
            ast,
            participants,
            label,
            comment,
        }));
        Ok(())
    }
}
