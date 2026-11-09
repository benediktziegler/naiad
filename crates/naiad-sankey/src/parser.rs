// Ported from mermaid 12.3.0, `src/diagrams/sankey/parser/sankey.jison` (its grammar
// actions), `src/diagrams/sankey/sankeyDB.ts`, `src/diagrams/sankey/sankeyUtils.ts`
// (`prepareTextForParsing`) and `src/diagrams/sankey/sankeyDetector.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The sankey parser: v12's jison tables (`tables.rs`) driven by [`naiad_core::v12::jison`],
//! with the grammar's action adding links to the DB as v12's does. Like jison it stops at the
//! first error.

use std::collections::HashMap;

use naiad_core::jsnum::parse_float;
use naiad_core::preprocess::{Preprocessed, diagram_start, is_space, js_trim, preprocess};
use naiad_core::v12::jison::{Stop, Tables, parse as run};
use naiad_core::v12::{Cleaned, clean, encode_entities};
use naiad_core::{Diagnostic, Range};

use crate::lexer::{Lexer, Token};
use crate::model::{Link, SankeyModel};
use crate::tables;

/// The most links naiad reads (Mermaid 12 has no limit).
pub const EDGE_LIMIT: usize = 20_000;

const TABLES: Tables = Tables {
    symbols: tables::SYMBOLS,
    productions: tables::PRODUCTIONS,
    table: tables::TABLE,
    defaults: tables::DEFAULTS,
};

/// Whether `src` is a sankey diagram, as v12's detector sees it (`/^\s*sankey(-beta)?/`).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("sankey")
}

/// `prepareTextForParsing`: white space but line breaks cut from the start and end of the
/// text, runs of line breaks made one `\n`, then the text trimmed.
fn prepare(c: &Cleaned) -> Cleaned {
    // Each character with its byte offset in `c` (whose origins it keeps).
    let chars: Vec<(char, usize)> = c.text.char_indices().map(|(i, ch)| (ch, i)).collect();
    let blank = |ch: char| is_space(ch) && ch != '\n' && ch != '\r';
    let start = chars.iter().take_while(|(ch, _)| blank(*ch)).count();
    let end = chars.len()
        - chars[start..]
            .iter()
            .rev()
            .take_while(|(ch, _)| blank(*ch))
            .count();
    let mut out: Vec<(char, usize)> = Vec::with_capacity(end - start);
    let mut i = start;
    while i < end {
        let (ch, at) = chars[i];
        if ch == '\n' || ch == '\r' {
            while i < end && matches!(chars[i].0, '\n' | '\r') {
                i += 1;
            }
            out.push(('\n', at));
            continue;
        }
        out.push((ch, at));
        i += 1;
    }
    let first = out.iter().take_while(|(ch, _)| is_space(*ch)).count();
    let last = out.len()
        - out[first..]
            .iter()
            .rev()
            .take_while(|(ch, _)| is_space(*ch))
            .count();
    let mut p = Cleaned::default();
    for &(ch, at) in &out[first..last] {
        p.text.push(ch);
        p.origin
            .extend_from_slice(&c.origin[at..at + ch.len_utf8()]);
    }
    p.origin.push(c.at(usize::MAX));
    p
}

/// A value on jison's stack.
enum V {
    None,
    Str(String),
}

impl V {
    fn text(self) -> String {
        match self {
            V::Str(s) => s,
            V::None => String::new(),
        }
    }
}

/// v12's sankey DB.
#[derive(Default)]
struct Db {
    model: SankeyModel,
    ids: HashMap<String, usize>,
}

impl Db {
    /// `findOrCreateNode`. v12 keys nodes by their id after DOMPurify, which returns text
    /// without a `<` as it is; naiad keeps every id as written (it draws ids as text), so an id
    /// with HTML in it differs (a known gap).
    fn node(&mut self, id: &str) -> usize {
        let id = id.to_owned();
        if let Some(&i) = self.ids.get(&id) {
            return i;
        }
        let i = self.model.nodes.len();
        self.ids.insert(id.clone(), i);
        self.model.nodes.push(id);
        i
    }
}

/// A field's value as the action reads it: trimmed, `""` made `"`.
fn field(v: V) -> String {
    js_trim(&v.text()).replace("\"\"", "\"")
}

/// Runs production `p`'s action. `at` is the range of the last token read, for errors.
fn action(db: &mut Db, p: u16, rhs: Vec<V>, at: Range) -> Result<V, Diagnostic> {
    let len = rhs.len();
    let mut rhs: Vec<Option<V>> = rhs.into_iter().map(Some).collect();
    let mut take = |i: usize| rhs[i].take().unwrap_or(V::None);
    Ok(match p {
        7 => {
            if db.model.links.len() >= EDGE_LIMIT {
                return Err(Diagnostic::error(
                    "EDGE_LIMIT",
                    format!("A sankey diagram has at most {EDGE_LIMIT} links."),
                    at,
                ));
            }
            let source = db.node(&field(take(0)));
            let target = db.node(&field(take(2)));
            let value = parse_float(js_trim(&take(4).text()));
            db.model.links.push(Link {
                source,
                target,
                value,
            });
            V::None
        }
        // `escaped: DQUOTE ESCAPED_TEXT DQUOTE`.
        10 => take(1),
        // jison's default: the value of the first symbol.
        _ => {
            if len == 0 {
                V::None
            } else {
                take(0)
            }
        }
    })
}

/// Parses a sankey diagram. Problems are error diagnostics; the model is `None` when there is
/// one. Without `pre`, the source is preprocessed here and the preprocessor's diagnostics come
/// first.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (Option<SankeyModel>, Vec<Diagnostic>) {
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
            "A sankey diagram starts with `sankey`.",
            Range::new(at, at),
        ));
        return (None, diagnostics);
    }
    // v12 parses `encodeEntities(cleaned) + "\n"` after `prepareTextForParsing`.
    let mut encoded = encode_entities(&clean(src, pre));
    let end = encoded.at(usize::MAX);
    encoded.text.push('\n');
    encoded.origin.pop();
    encoded.origin.extend([end, end]);
    let cleaned = prepare(&encoded);
    let text = &cleaned.text;
    let mut db = Db::default();
    if let Some(title) = pre.front_matter.as_ref().and_then(|fm| fm.title.as_ref()) {
        db.model.title.clone_from(title);
    }
    let mut lexer = Lexer::new(text);
    // Each token's span, to report errors.
    let spans = std::cell::RefCell::new(Vec::<(usize, usize)>::new());
    let result: Result<(), Stop<(), Diagnostic>> = run(
        &TABLES,
        || {
            let (symbol, token) = lexer.next_token();
            spans.borrow_mut().push((token.start, token.end));
            Ok((symbol, token))
        },
        |t: Token| V::Str(t.text),
        |p, rhs| {
            let last = spans.borrow().last().copied().unwrap_or_default();
            action(&mut db, p, rhs, cleaned.range(last.0, last.1))
        },
    );
    let spans = spans.into_inner();
    match result {
        Ok(()) => (Some(db.model), diagnostics),
        Err(stop) => {
            diagnostics.push(match stop {
                Stop::Lex(()) => {
                    Diagnostic::error("UNEXPECTED", "The sankey lexer failed.", Range::default())
                }
                Stop::Unexpected { token, state } => {
                    let (start, end) = spans
                        .get(token.min(spans.len().saturating_sub(1)))
                        .copied()
                        .unwrap_or_default();
                    let t = &text[start..end];
                    let r = cleaned.range(start, end);
                    let found = if t.is_empty() {
                        match text[start..].chars().next() {
                            Some(c) => format!("{c:?}"),
                            None => "the end of the diagram".to_owned(),
                        }
                    } else {
                        format!("{t:?}")
                    };
                    let r = if t.is_empty()
                        && let Some(c) = text[start..].chars().next()
                    {
                        cleaned.range(start, start + c.len_utf8())
                    } else {
                        r
                    };
                    Diagnostic::error(
                        "UNEXPECTED",
                        format!(
                            "Unexpected {found}; expected one of {}.",
                            TABLES.expected(state).join(", ")
                        ),
                        r,
                    )
                }
                Stop::Action(d) => d,
            });
            (None, diagnostics)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_links() {
        let (m, d) = parse(
            "sankey-beta\n\n  A ,\"B, \"\"x\"\"\",1.5\nA,C,abc\n<b>A</b>,C,2\n",
            None,
        );
        assert!(d.is_empty(), "{d:?}");
        let m = m.unwrap();
        assert_eq!(m.nodes, ["A", "B, \"x\"", "C", "<b>A</b>"]);
        assert_eq!(m.links.len(), 3);
        assert_eq!(m.links[0].value, 1.5);
        assert!(m.links[1].value.is_nan());
        assert_eq!(m.links[2].source, 3);
    }

    #[test]
    fn errors() {
        for src in [
            "sankey-beta\n",
            "sankey-beta\nA,B\n",
            "sankey-beta\nÄ,B,1\n",
            "sankey-beta\nA,B,1\n\tB,C,1\n",
            "sankey-beta\n\"A,B,1\n",
            "sankeys\nA,B,1\n",
        ] {
            let (m, d) = parse(src, None);
            assert!(m.is_none() && !d.is_empty(), "{src}");
            let r = d.last().unwrap().range;
            assert!(r.start <= r.end && r.end <= src.len(), "{src}: {r:?}");
            assert!(
                src.is_char_boundary(r.start) && src.is_char_boundary(r.end),
                "{src:?}: {r:?}"
            );
        }
    }
}
