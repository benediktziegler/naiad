// Ported from mermaid 12.3.0, `src/diagrams/ishikawa/parser/ishikawa.jison` (its grammar
// actions), `src/diagrams/ishikawa/ishikawaDb.ts` and `ishikawaDetector.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The ishikawa parser: v12's jison tables (`tables.rs`) driven by
//! [`naiad_core::v12::jison`], with the grammar's actions calling v12's DB. Like jison it
//! stops at the first error.

use naiad_core::preprocess::{Preprocessed, diagram_start, js_trim, preprocess};
use naiad_core::v12::jison::{Stop, Tables, parse as run};
use naiad_core::v12::{clean, encode_entities};
use naiad_core::{Diagnostic, Range};

use crate::lexer::{Lexer, Token};
use crate::model::{IshikawaModel, IshikawaNode};
use crate::tables;

/// The most nodes naiad reads (Mermaid 12 has no limit).
pub const NODE_LIMIT: usize = 10_000;

/// The deepest a node may sit under the root (Mermaid 12 has no limit).
pub const DEPTH_LIMIT: usize = 100;

const TABLES: Tables = Tables {
    symbols: tables::SYMBOLS,
    productions: tables::PRODUCTIONS,
    table: tables::TABLE,
    defaults: tables::DEFAULTS,
};

/// Whether `src` is an ishikawa diagram, as v12's detector sees it
/// (`/^\s*ishikawa(-beta)?\b/i`).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    let b = &src.as_bytes()[diagram_start(src, pre)..];
    ["ishikawa-beta", "ishikawa"].iter().any(|w| {
        b.len() >= w.len()
            && b[..w.len()].eq_ignore_ascii_case(w.as_bytes())
            && !b
                .get(w.len())
                .is_some_and(|&c| c.is_ascii_alphanumeric() || c == b'_')
    })
}

/// `sanitizeText` with the site config (HTML labels, strict security): DOMPurify.
fn sanitize(text: &str) -> String {
    naiad_marked::html::purify(text)
}

/// v12's ishikawa DB.
#[derive(Default)]
struct Db {
    nodes: Vec<IshikawaNode>,
    /// The open nodes: their level and index.
    stack: Vec<(usize, usize)>,
    base_level: Option<usize>,
}

impl Db {
    /// `addNode`.
    fn add(&mut self, raw_level: usize, text: &str, at: Range) -> Result<(), Diagnostic> {
        if self.nodes.len() >= NODE_LIMIT {
            return Err(Diagnostic::error(
                "NODE_LIMIT",
                format!("An ishikawa diagram has at most {NODE_LIMIT} nodes."),
                at,
            ));
        }
        let label = sanitize(text);
        if self.nodes.is_empty() {
            self.nodes.push(IshikawaNode {
                text: label,
                children: Vec::new(),
            });
            self.stack = vec![(0, 0)];
            return Ok(());
        }
        let base = *self.base_level.get_or_insert(raw_level);
        let level = (raw_level + 1).saturating_sub(base).max(1);
        while self.stack.len() > 1 && self.stack.last().is_some_and(|&(l, _)| l >= level) {
            self.stack.pop();
        }
        if self.stack.len() > DEPTH_LIMIT {
            return Err(Diagnostic::error(
                "DEPTH_LIMIT",
                format!("An ishikawa diagram nests at most {DEPTH_LIMIT} levels of causes."),
                at,
            ));
        }
        let parent = self.stack.last().map_or(0, |&(_, i)| i);
        let i = self.nodes.len();
        self.nodes.push(IshikawaNode {
            text: label,
            children: Vec::new(),
        });
        self.nodes[parent].children.push(i);
        self.stack.push((level, i));
        Ok(())
    }
}

/// Runs production `p`'s action. `at` is the range of the last token read, for errors.
fn action(db: &mut Db, p: u16, rhs: Vec<String>, at: Range) -> Result<String, Diagnostic> {
    match p {
        // `SPACELIST TEXT`.
        15 => db.add(rhs[0].encode_utf16().count(), js_trim(&rhs[1]), at)?,
        // `TEXT`.
        16 => db.add(0, js_trim(&rhs[0]), at)?,
        _ => {}
    }
    // jison's default: the value of the first symbol.
    Ok(rhs.into_iter().next().unwrap_or_default())
}

/// Parses an ishikawa diagram. Problems are error diagnostics; the model is `None` when there
/// is one. Without `pre`, the source is preprocessed here and the preprocessor's diagnostics
/// come first.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (Option<IshikawaModel>, Vec<Diagnostic>) {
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
            "An ishikawa diagram starts with `ishikawa`.",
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
    let mut db = Db::default();
    let mut lexer = Lexer::new(text);
    // Each token's span, to report errors.
    let spans = std::cell::RefCell::new(Vec::<(usize, usize)>::new());
    let result: Result<(), Stop<usize, Diagnostic>> = run(
        &TABLES,
        || {
            let (symbol, token) = lexer.next_token()?;
            spans.borrow_mut().push((token.start, token.end));
            Ok((symbol, token))
        },
        |t: Token| t.text,
        |p, rhs| {
            let last = spans.borrow().last().copied().unwrap_or_default();
            action(&mut db, p, rhs, cleaned.range(last.0, last.1))
        },
    );
    let spans = spans.into_inner();
    let stop = match result {
        Ok(()) => return (Some(IshikawaModel { nodes: db.nodes }), diagnostics),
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
                "Unexpected {:?}: no ishikawa token starts with it.",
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

    fn texts(m: &IshikawaModel, i: usize) -> Vec<&str> {
        m.nodes[i]
            .children
            .iter()
            .map(|&c| m.nodes[c].text.as_str())
            .collect()
    }

    #[test]
    fn builds_the_tree() {
        let (m, d) = parse(
            "ishikawa\nRoot\n    A\n      a1\n  B\n        b1\n      C\n",
            None,
        );
        assert!(d.is_empty(), "{d:?}");
        let m = m.unwrap();
        assert_eq!(m.root().unwrap().text, "Root");
        // The first cause sets the base level; shallower ones are causes too.
        assert_eq!(texts(&m, 0), ["A", "B"]);
        assert_eq!(texts(&m, 1), ["a1"]);
        assert_eq!(texts(&m, 3), ["b1", "C"]);
    }

    #[test]
    fn errors() {
        for src in [
            "ishikawa\nRoot\nishikawa\n",
            "ishikawas\n",
            "ishikawa\n\n\nRoot\n",
        ] {
            let (m, d) = parse(src, None);
            assert!(m.is_none() && !d.is_empty(), "{src:?}: {m:?}");
            let r = d.last().unwrap().range;
            assert!(r.start <= r.end && r.end <= src.len(), "{src:?}: {r:?}");
        }
        let deep: String = (0..=DEPTH_LIMIT + 1)
            .map(|i| format!("{}x\n", " ".repeat(i)))
            .collect();
        let (m, d) = parse(&format!("ishikawa\n{deep}"), None);
        assert!(m.is_none());
        assert_eq!(d.last().unwrap().code, "DEPTH_LIMIT");
    }
}
