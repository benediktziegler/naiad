// Ported from @mermaid-js/diagram-zenuml 13.0.0, `src/parser/fragments.ts`.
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
            let prefix = self.leading_label_emoji();
            let name = self.read_string_token().name;
            return Ok(Some(
                [prefix, name]
                    .into_iter()
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join(" "),
            ));
        }
        if self.c.at(IDENT) {
            let prefix = self.leading_label_emoji();
            let start = self.c.start();
            let mut end = self.c.end();
            self.c.next();
            while self.c.at(IDENT) || self.c.at(NUMBER) {
                end = self.c.end();
                self.c.next();
            }
            let label = js_trim(&self.text_at(start, end)).to_owned();
            return Ok(Some(if prefix.is_empty() {
                label
            } else {
                format!("{prefix} {label}")
            }));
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
        block_kind: &str,
        start: usize,
    ) -> R<()> {
        let block = self.parse_block(
            ctx.caller.clone(),
            ctx.parent_caller.clone(),
            ctx.depth,
            block_kind,
            Some(start),
        )?;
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
        let start = self.c.start();
        self.c.next(); // if
        let cond = if self.c.at(LPAREN) {
            Some(
                self.read_paren_text_with("`if` condition", ctx.depth > 0)?
                    .text,
            )
        } else {
            None
        };
        // ZenUML needs `(` after `if`; only `if()` and `if(x)` may have their body still to come.
        if cond.is_none() && !self.c.at(LBRACE) {
            let f = self.found();
            self.error(
                format!("Expected `(` after `if`, got {f}."),
                self.c.span(),
                ZENUML_PARSE,
            );
        }
        self.skip_newlines();
        let mut sections = Vec::new();
        self.append_section(&mut sections, "if", cond.clone(), ctx, "if", start)?;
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
        let sec_start = self.c.start();
        self.c.next(); // else
        let is_else_if = self.c.eat(IF);
        let kind = if is_else_if { "else if" } else { "else" };
        let label = if is_else_if && self.c.at(LPAREN) {
            Some(self.read_paren_text("`else if` condition")?.text)
        } else {
            None
        };
        self.skip_newlines();
        self.append_section(sections, kind, label, ctx, kind, sec_start)?;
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
        let start = self.c.start();
        let fragment = if is_loop {
            "loop"
        } else {
            fragment_kind_of(self.c.kind())
        };
        let anonymous = self.c.at(LBRACE);
        let keyword = if anonymous {
            "section".to_owned()
        } else {
            self.cur_text()
        };
        if !anonymous {
            self.c.next();
        }
        let label = if anonymous {
            None
        } else {
            self.read_optional_fragment_label(&keyword)?
        };
        self.skip_newlines();
        let mut sections = Vec::new();
        self.append_section(&mut sections, &keyword, label.clone(), ctx, fragment, start)?;
        self.emit_fragment(out, fragment, label, comment, sections);
        Ok(())
    }

    /// A `try` fragment with its `catch` and `finally` sections.
    pub(crate) fn parse_try_fragment(&mut self, ctx: &Ctx, out: &mut Vec<Statement>) -> R<()> {
        let comment = self.take_comment();
        let start = self.c.start();
        self.c.next(); // try
        self.skip_newlines();
        let mut sections = Vec::new();
        self.append_section(&mut sections, "try", None, ctx, "try", start)?;
        loop {
            self.skip_newlines();
            if !self.c.at(CATCH) {
                break;
            }
            let sec_start = self.c.start();
            self.c.next();
            let label = if self.c.at(LPAREN) {
                Some(self.read_paren_text("`catch` parameter")?.text)
            } else {
                None
            };
            self.skip_newlines();
            self.append_section(&mut sections, "catch", label, ctx, "catch", sec_start)?;
        }
        self.skip_newlines();
        if self.c.at(FINALLY) {
            let sec_start = self.c.start();
            self.c.next();
            self.skip_newlines();
            self.append_section(&mut sections, "finally", None, ctx, "finally", sec_start)?;
        }
        self.emit_fragment(out, "try", None, comment, sections);
        Ok(())
    }

    fn read_ref_argument(&mut self, what: &str) -> R<crate::parser::Named> {
        if let Some(emoji) = self.emoji_before() {
            let f = format!("Expected {what} in `ref(...)`, got `{emoji}`.");
            return self.fail(f, self.c.span());
        }
        self.read_name_for(&format!("{what} in `ref(...)`"), false)
    }

    fn reject_ref_tail(&mut self) -> R<()> {
        if is_stmt_end(self.c.kind()) || (!self.c.at(STRING) && self.emoji_before().is_none()) {
            return Ok(());
        }
        // A caption is ambiguous with a bare self call only when it has no statement syntax.
        if matches!(
            self.c.peek_kind(1),
            DOT | LPAREN | LBRACE | ARROW | RETURN_ARROW | COLON | EQUALS | AS | COLOR | NUMBER
        ) {
            return Ok(());
        }
        self.fail(
            "Write the reference title as the first argument of `ref(...)`.",
            self.c.span(),
        )
    }

    /// A `ref(title, A, B)` statement.
    pub(crate) fn parse_ref_statement(&mut self, out: &mut Vec<Statement>) -> R<()> {
        let comment = self.take_comment();
        self.c.next(); // ref
        if !self.c.eat(LPAREN) {
            let f = self.found();
            return self.fail(format!("Expected `(` after `ref`, got {f}."), self.c.span());
        }
        self.skip_newlines();
        let label = self.read_ref_argument("a title")?.name;
        let mut covered = Vec::new();
        self.skip_newlines();
        while self.c.eat(COMMA) {
            self.skip_newlines();
            if self.c.at(RPAREN) {
                break;
            }
            covered.push(self.read_ref_argument("a participant name")?);
            self.skip_newlines();
        }
        if !self.c.at(RPAREN) {
            let f = self.found();
            return self.fail(
                format!("Expected `)` after `ref` arguments, got {f}."),
                self.c.span(),
            );
        }
        self.c.next();
        for read in &covered {
            self.ref_participant(&read.name, read.span);
        }
        let participants = covered.into_iter().map(|read| read.name).collect();
        let ast = self.ref_ast_id();
        out.push(Statement::Ref(Reference {
            ast,
            participants,
            label,
            comment,
        }));
        self.reject_ref_tail()
    }
}
