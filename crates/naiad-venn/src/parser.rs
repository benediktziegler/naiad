// Ported from mermaid 12.3.0, `src/diagrams/venn/parser/venn.jison` (its grammar actions),
// `src/diagrams/venn/vennDB.ts` and `vennDetector.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The venn parser: v12's jison tables (`tables.rs`) driven by [`naiad_core::v12::jison`],
//! with the grammar's actions calling v12's DB. Like jison it stops at the first error.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;

use naiad_core::preprocess::{Preprocessed, diagram_start, js_trim, preprocess};
use naiad_core::v12::jison::{Stop, Tables, parse as run};
use naiad_core::v12::{clean, encode_entities};
use naiad_core::{Diagnostic, Range};

use crate::lexer::{Lexer, Token};
use crate::model::{StyleEntry, Subset, TextNode, VennModel, js_sort};
use crate::tables;

/// The most statements (sets, unions, text nodes and styles together) naiad reads (Mermaid
/// 12 has no limit).
pub const NODE_LIMIT: usize = 1_000;

/// The most names a `union`, `text` or `style` statement may list (Mermaid 12 has no limit).
pub const NAME_LIMIT: usize = 100;

const TABLES: Tables = Tables {
    symbols: tables::SYMBOLS,
    productions: tables::PRODUCTIONS,
    table: tables::TABLE,
    defaults: tables::DEFAULTS,
};

/// Whether `src` is a venn diagram, as v12's detector sees it (`/^\s*venn-beta/`).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("venn-beta")
}

/// A value on the parser's stack.
#[derive(Debug, Clone, Default)]
enum V {
    #[default]
    None,
    Str(String),
    List(Vec<String>),
    Pair(String, String),
    Pairs(Vec<(String, String)>),
}

impl V {
    fn text(self) -> String {
        match self {
            V::Str(s) => s,
            _ => String::new(),
        }
    }

    fn list(self) -> Vec<String> {
        match self {
            V::List(l) => l,
            V::Str(s) => vec![s],
            _ => Vec::new(),
        }
    }
}

/// `normalizeText`: trimmed, and the quotes of a quoted string dropped.
fn normalize(text: &str) -> String {
    let t = js_trim(text);
    if t.encode_utf16().count() >= 2 && t.starts_with('"') && t.ends_with('"') {
        t[1..t.len() - 1].to_owned()
    } else {
        t.to_owned()
    }
}

fn normalized_sorted(list: &[String]) -> Vec<String> {
    let mut sets: Vec<String> = list.iter().map(|s| normalize(s)).collect();
    js_sort(&mut sets);
    sets
}

/// v12's venn DB.
#[derive(Default)]
struct Db {
    model: VennModel,
    known: HashSet<String>,
    current: Option<Vec<String>>,
}

impl Db {
    fn statements(&self) -> usize {
        self.model.subsets.len() + self.model.text_nodes.len() + self.model.styles.len()
    }

    fn check(&self, names: usize, at: Range) -> Result<(), Diagnostic> {
        if self.statements() >= NODE_LIMIT {
            return Err(Diagnostic::error(
                "NODE_LIMIT",
                format!(
                    "A venn diagram has at most {NODE_LIMIT} sets, unions, text nodes and styles."
                ),
                at,
            ));
        }
        if names > NAME_LIMIT {
            return Err(Diagnostic::error(
                "NODE_LIMIT",
                format!("A venn statement names at most {NAME_LIMIT} sets."),
                at,
            ));
        }
        Ok(())
    }

    /// `addSubsetData`.
    fn add_subset(
        &mut self,
        list: &[String],
        label: Option<&str>,
        size: Option<&str>,
        at: Range,
    ) -> Result<(), Diagnostic> {
        self.check(list.len(), at)?;
        let sets = normalized_sorted(list);
        let size = match size {
            Some(s) => s.parse().unwrap_or(f64::NAN),
            None => {
                let n = list.len() as f64;
                10.0 / (n * n)
            }
        };
        self.current = Some(sets.clone());
        if let [only] = sets.as_slice() {
            self.known.insert(only.clone());
        }
        self.model.subsets.push(Subset {
            sets,
            size,
            label: label.filter(|l| !l.is_empty()).map(normalize),
        });
        Ok(())
    }

    /// The union checks: at least two names, all of them declared sets.
    fn check_union(&self, list: &[String], at: Range) -> Result<(), Diagnostic> {
        if list.len() < 2 {
            return Err(Diagnostic::error(
                "VENN_UNION",
                "union requires multiple identifiers",
                at,
            ));
        }
        let unknown: Vec<String> = list
            .iter()
            .map(|s| normalize(s))
            .filter(|s| !self.known.contains(s))
            .collect();
        if !unknown.is_empty() {
            return Err(Diagnostic::error(
                "VENN_UNKNOWN_SET",
                format!("unknown set identifier: {}", unknown.join(", ")),
                at,
            ));
        }
        Ok(())
    }

    /// `addTextData`.
    fn add_text(
        &mut self,
        list: &[String],
        id: &str,
        label: Option<&str>,
        at: Range,
    ) -> Result<(), Diagnostic> {
        self.check(list.len(), at)?;
        self.model.text_nodes.push(TextNode {
            sets: normalized_sorted(list),
            id: normalize(id),
            label: label.filter(|l| !l.is_empty()).map(normalize),
        });
        Ok(())
    }

    /// An indented text node: of the sets of the last `set` or `union`.
    fn add_indented_text(
        &mut self,
        id: &str,
        label: Option<&str>,
        at: Range,
    ) -> Result<(), Diagnostic> {
        let Some(sets) = self.current.clone() else {
            return Err(Diagnostic::error("VENN_TEXT", "text requires set", at));
        };
        self.add_text(&sets, id, label, at)
    }

    /// `addStyleData`.
    fn add_style(
        &mut self,
        list: &[String],
        data: Vec<(String, String)>,
        at: Range,
    ) -> Result<(), Diagnostic> {
        self.check(list.len(), at)?;
        let mut styles: Vec<(String, String)> = Vec::new();
        for (key, value) in data {
            // Assigning a string to `__proto__` does nothing.
            if key == "__proto__" {
                continue;
            }
            let value = if value.is_empty() {
                value
            } else {
                normalize(&value)
            };
            match styles.iter_mut().find(|(k, _)| *k == key) {
                Some(slot) => slot.1 = value,
                None => styles.push((key, value)),
            }
        }
        self.model.styles.push(StyleEntry {
            targets: normalized_sorted(list),
            styles,
        });
        Ok(())
    }
}

/// Runs production `p`'s action. `at` is the range of the last token read, for errors.
fn action(db: &mut Db, p: u16, rhs: Vec<V>, at: Range) -> Result<V, Diagnostic> {
    let mut rhs = rhs.into_iter();
    let mut take = || rhs.next().unwrap_or_default();
    Ok(match p {
        // `TITLE`: the text after `title` and one white space character.
        8 => {
            let t = take().text();
            let title: String = t.chars().skip(6).collect();
            db.model.title = naiad_marked::html::purify(&title);
            V::Str(title)
        }
        // `SET identifier [BRACKET_LABEL] [COLON NUMERIC]`.
        9..=12 => {
            let _ = take();
            let id = take().text();
            let (label, size) = match p {
                9 => (None, None),
                10 => (Some(take().text()), None),
                11 => {
                    let _ = take();
                    (None, Some(take().text()))
                }
                _ => {
                    let label = take().text();
                    let _ = take();
                    (Some(label), Some(take().text()))
                }
            };
            db.add_subset(&[id], label.as_deref(), size.as_deref(), at)?;
            V::None
        }
        // `UNION identifierList [BRACKET_LABEL] [COLON NUMERIC]`.
        13..=16 => {
            let _ = take();
            let list = take().list();
            let (label, size) = match p {
                13 => (None, None),
                14 => (Some(take().text()), None),
                15 => {
                    let _ = take();
                    (None, Some(take().text()))
                }
                _ => {
                    let label = take().text();
                    let _ = take();
                    (Some(label), Some(take().text()))
                }
            };
            db.check_union(&list, at)?;
            db.add_subset(&list, label.as_deref(), size.as_deref(), at)?;
            V::None
        }
        // `TEXT identifierList (IDENTIFIER | STRING | NUMERIC) [BRACKET_LABEL]`.
        17..=21 => {
            let _ = take();
            let list = take().list();
            let id = take().text();
            let label = (p >= 20).then(|| take().text());
            db.add_text(&list, &id, label.as_deref(), at)?;
            V::None
        }
        // `INDENT_TEXT indentedTextTail`.
        22 => {
            let _ = take();
            take()
        }
        // `STYLE identifierList stylesOpt`.
        23 => {
            let _ = take();
            let list = take().list();
            let data = match take() {
                V::Pairs(p) => p,
                _ => Vec::new(),
            };
            db.add_style(&list, data, at)?;
            V::None
        }
        // `indentedTextTail`: `(IDENTIFIER | STRING | NUMERIC) [BRACKET_LABEL]`.
        24..=28 => {
            let id = take().text();
            let label = (p >= 27).then(|| take().text());
            db.add_indented_text(&id, label.as_deref(), at)?;
            V::None
        }
        // `stylesOpt`.
        29 => match take() {
            V::Pair(k, v) => V::Pairs(vec![(k, v)]),
            _ => V::Pairs(Vec::new()),
        },
        30 => {
            let mut list = match take() {
                V::Pairs(p) => p,
                _ => Vec::new(),
            };
            let _ = take();
            if let V::Pair(k, v) = take() {
                list.push((k, v));
            }
            V::Pairs(list)
        }
        // `styleField`: `IDENTIFIER COLON styleValue`.
        31 => {
            let k = take().text();
            let _ = take();
            V::Pair(k, take().text())
        }
        // `styleValue: valueTokens`, joined with spaces.
        33 => V::Str(take().list().join(" ")),
        // `valueTokens`.
        34 | 41 => V::List(vec![take().text()]),
        35 => {
            let mut list = take().list();
            list.push(take().text());
            V::List(list)
        }
        42 => {
            let mut list = take().list();
            let _ = take();
            if list.len() >= NAME_LIMIT {
                return Err(Diagnostic::error(
                    "NODE_LIMIT",
                    format!("A venn statement names at most {NAME_LIMIT} sets."),
                    at,
                ));
            }
            list.push(take().text());
            V::List(list)
        }
        // jison's default: the value of the first symbol.
        _ => take(),
    })
}

/// Parses a venn diagram. Problems are error diagnostics; the model is `None` when there is
/// one. Without `pre`, the source is preprocessed here and the preprocessor's diagnostics
/// come first.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (Option<VennModel>, Vec<Diagnostic>) {
    let owned;
    let mut diagnostics = Vec::new();
    let pre = match pre {
        Some(p) => p,
        None => {
            owned = preprocess(src);
            diagnostics.extend(owned.diagnostics.iter().cloned());
            &owned
        }
    };
    if !detect(src, pre) {
        let at = diagram_start(src, pre);
        diagnostics.push(Diagnostic::error(
            "UNEXPECTED",
            "A venn diagram starts with `venn-beta`.",
            Range::new(at, at),
        ));
        return (None, diagnostics);
    }
    // v12 parses `encodeEntities(cleaned) + "\n"`.
    let mut cleaned = encode_entities(&clean(src, pre));
    let end = cleaned.at(usize::MAX);
    cleaned.text.push('\n');
    cleaned.origin.pop();
    cleaned.origin.extend([end, end]);
    let text = &cleaned.text;
    let db = RefCell::new(Db::default());
    let indent_mode = Cell::new(false);
    let mut lexer = Lexer::new(text, &indent_mode);
    // Each token's span, to report errors.
    let spans = RefCell::new(Vec::<(usize, usize)>::new());
    let result: Result<(), Stop<usize, Diagnostic>> = run(
        &TABLES,
        || {
            let (symbol, token) = lexer.next_token()?;
            spans.borrow_mut().push((token.start, token.end));
            Ok((symbol, token))
        },
        |t: Token| V::Str(t.text),
        |p, rhs| {
            let last = spans.borrow().last().copied().unwrap_or_default();
            let v = action(&mut db.borrow_mut(), p, rhs, cleaned.range(last.0, last.1))?;
            // `set` and `union` statements turn indent mode on.
            if (9..=16).contains(&p) {
                indent_mode.set(true);
            }
            Ok(v)
        },
    );
    let spans = spans.into_inner();
    let stop = match result {
        Ok(()) => return (Some(db.into_inner().model), diagnostics),
        Err(stop) => stop,
    };
    let char_at = |at: usize| {
        let end = text[at..].chars().next().map_or(at, |c| at + c.len_utf8());
        cleaned.range(at, end)
    };
    diagnostics.push(match stop {
        Stop::Lex(at) => Diagnostic::error(
            "UNEXPECTED",
            format!(
                "Unexpected {:?}: no venn token starts with it.",
                text[at..].chars().next().unwrap_or(' ')
            ),
            char_at(at),
        ),
        Stop::Unexpected { token, state } => {
            let (start, end) = spans
                .get(token.min(spans.len().saturating_sub(1)))
                .copied()
                .unwrap_or_default();
            let t = &text[start..end];
            let found = if t.is_empty() {
                "the end of the diagram".to_owned()
            } else {
                format!("{t:?}")
            };
            Diagnostic::error(
                "UNEXPECTED",
                format!(
                    "Unexpected {found}; expected one of {}.",
                    TABLES.expected(state).join(", ")
                ),
                cleaned.range(start, end),
            )
        }
        Stop::Action(d) => d,
    });
    (None, diagnostics)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_statements() {
        let (m, d) = parse(
            "venn-beta\ntitle Fruit\nset B\nset \"A\"[\" Apples \"]:10\n  text x[\"X\"]\nunion B, A:2\n\
             text A,B 7\nstyle A fill:#fff, color: red green, fill: \"blue\"\n",
            None,
        );
        assert!(d.is_empty(), "{d:?}");
        let m = m.unwrap();
        assert_eq!(m.title, "Fruit");
        assert_eq!(m.subsets.len(), 3);
        assert_eq!(m.subsets[0].size, 10.0);
        assert_eq!(m.subsets[1].label.as_deref(), Some("Apples"));
        assert_eq!(m.subsets[2].sets, ["A", "B"]);
        assert_eq!(m.subsets[2].size, 2.0);
        assert_eq!(m.text_nodes[0].sets, ["A"]);
        assert_eq!(m.text_nodes[0].label.as_deref(), Some("X"));
        assert_eq!(m.text_nodes[1].id, "7");
        assert_eq!(
            m.styles[0].styles,
            [
                ("fill".to_owned(), "blue".to_owned()),
                ("color".to_owned(), "red green".to_owned())
            ]
        );
    }

    #[test]
    fn errors() {
        for src in [
            "venn-beta\nunion A,B\n",
            "venn-beta\nset A\nunion A\n",
            "venn-beta\n  text x\n",
            "venn-beta\nset @\n",
            "venn-betax\n",
            "venn\n",
        ] {
            let (m, d) = parse(src, None);
            assert!(m.is_none() && !d.is_empty(), "{src:?}: {m:?}");
            let r = d.last().unwrap().range;
            assert!(r.start <= r.end && r.end <= src.len(), "{src:?}: {r:?}");
        }
    }
}
