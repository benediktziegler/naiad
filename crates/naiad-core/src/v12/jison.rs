// Ported from jison 0.4 (https://github.com/zaach/jison), the `parse` function of the parsers
// it generates, as Mermaid 12's jison diagrams ship it.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// jison: Copyright (c) 2009-2014 Zachary Carter. MIT License (see THIRD_PARTY_NOTICES).

//! jison's LALR parser, driven by a grammar's tables as jison wrote them (an experimental
//! crate generates them with `conformance/experimental/tools/jison-tables.mjs`), so a Mermaid
//! 12 grammar parses exactly as it does there.

/// A table entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// Shift the token and go to this state.
    Shift(u16),
    /// Reduce by this production.
    Reduce(u16),
    /// Accept the input.
    Accept,
    /// After a reduction to this nonterminal, go to this state.
    Goto(u16),
}

/// A grammar's tables.
#[derive(Debug, Clone, Copy)]
pub struct Tables {
    /// The symbols, by number (jison's `symbols_`).
    pub symbols: &'static [&'static str],
    /// Each production's left-hand symbol and length (`productions_`).
    pub productions: &'static [(u16, u16)],
    /// The actions of each state, sorted by symbol (`table`).
    pub table: &'static [&'static [(u16, Act)]],
    /// States that reduce without reading a token (`defaultActions`).
    pub defaults: &'static [(u16, u16)],
}

/// jison's end of input symbol.
pub const EOF: u16 = 1;

impl Tables {
    fn action(&self, state: u16, symbol: u16) -> Option<Act> {
        let row = self.table.get(usize::from(state))?;
        row.binary_search_by_key(&symbol, |&(s, _)| s)
            .ok()
            .map(|i| row[i].1)
    }

    fn default(&self, state: u16) -> Option<u16> {
        self.defaults
            .iter()
            .find(|&&(s, _)| s == state)
            .map(|&(_, p)| p)
    }

    /// The terminals state `state` accepts, as jison lists them in its error message.
    pub fn expected(&self, state: u16) -> Vec<&'static str> {
        self.table
            .get(usize::from(state))
            .into_iter()
            .flat_map(|row| row.iter())
            .filter(|(s, a)| *s > 2 && !matches!(a, Act::Goto(_)))
            .filter_map(|&(s, _)| self.symbols.get(usize::from(s)).copied())
            .collect()
    }
}

/// Why a parse stopped.
#[derive(Debug, Clone, PartialEq)]
pub enum Stop<L, R> {
    /// The lexer failed.
    Lex(L),
    /// The token at this index (counted from 0) has no action, in the state given.
    Unexpected {
        /// The token's index.
        token: usize,
        /// The parser's state.
        state: u16,
    },
    /// A reduction's action failed.
    Action(R),
}

/// Parses with `tables`. `next` lexes one token at a time (`Ok(None)` is a token the grammar
/// does not know, which jison passes on as a string and then rejects); `shift` makes the value
/// of a token; `reduce` runs production `p`'s action on the values of its right-hand side and
/// returns the value of its left-hand side.
///
/// # Errors
///
/// The first lexer, parse or action error, as jison stops there.
pub fn parse<T, V, L, R>(
    tables: &Tables,
    mut next: impl FnMut() -> Result<(Option<u16>, T), L>,
    mut shift: impl FnMut(T) -> V,
    mut reduce: impl FnMut(u16, Vec<V>) -> Result<V, R>,
) -> Result<(), Stop<L, R>> {
    let mut states: Vec<u16> = vec![0];
    let mut values: Vec<V> = Vec::new();
    let mut lookahead: Option<(Option<u16>, T)> = None;
    let mut tokens = 0usize;
    loop {
        let state = *states.last().expect("never empty");
        let action = if let Some(p) = tables.default(state) {
            Some(Act::Reduce(p))
        } else {
            if lookahead.is_none() {
                lookahead = Some(next().map_err(Stop::Lex)?);
                tokens += 1;
            }
            let (symbol, _) = lookahead.as_ref().expect("just read");
            symbol.and_then(|s| tables.action(state, s))
        };
        match action {
            Some(Act::Shift(to)) => {
                let (_, token) = lookahead.take().expect("shift reads a token");
                values.push(shift(token));
                states.push(to);
            }
            Some(Act::Reduce(p)) => {
                let (lhs, len) = tables.productions[usize::from(p)];
                let len = usize::from(len);
                let rhs = values.split_off(values.len() - len);
                states.truncate(states.len() - len);
                let value = reduce(p, rhs).map_err(Stop::Action)?;
                values.push(value);
                let top = *states.last().expect("never empty");
                match tables.action(top, lhs) {
                    Some(Act::Goto(to)) => states.push(to),
                    // jison's tables have a goto after every reduction.
                    _ => {
                        return Err(Stop::Unexpected {
                            token: tokens.saturating_sub(1),
                            state: top,
                        });
                    }
                }
            }
            Some(Act::Accept) => return Ok(()),
            Some(Act::Goto(_)) | None => {
                return Err(Stop::Unexpected {
                    token: tokens.saturating_sub(1),
                    state,
                });
            }
        }
    }
}
