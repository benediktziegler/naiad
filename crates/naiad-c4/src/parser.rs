// Ported from mermaid 12.3.0, `src/diagrams/c4/parser/c4Diagram.jison` (its grammar
// actions), `src/diagrams/c4/c4Db.ts` (`setTitle`, `setC4Type`) and
// `src/diagrams/c4/c4Detector.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The C4 parser: v12's jison tables (`tables.rs`) driven by [`naiad_core::v12::jison`], with
//! the grammar's actions filling the DB as v12's do. Like jison it stops at the first error.

use naiad_core::preprocess::{Preprocessed, diagram_start, is_space, js_trim, preprocess};
use naiad_core::v12::jison::{Stop, Tables, parse as run};
use naiad_core::v12::{clean, drop_continuation_indents, encode_entities};
use naiad_core::{Diagnostic, Range};

use crate::lexer::{Lexer, Token};
use crate::model::{Arg, C4Model, Db, Val};
use crate::tables;
use crate::text::purify;

/// The most elements and boundaries naiad reads (Mermaid 12 has no limit).
pub const NODE_LIMIT: usize = 5_000;
/// The most relations naiad reads (Mermaid 12 has no limit).
pub const EDGE_LIMIT: usize = 10_000;
/// The longest attribute or title naiad reads, in bytes (Mermaid 12 has no limit). Wrapping
/// a text costs time in the square of its length.
pub const TEXT_LIMIT: usize = 2_000;

const TABLES: Tables = Tables {
    symbols: tables::SYMBOLS,
    productions: tables::PRODUCTIONS,
    table: tables::TABLE,
    defaults: tables::DEFAULTS,
};

/// Whether `src` is a C4 diagram, as v12's detector sees it:
/// `/^\s*C4Context|C4Container|C4Component|C4Dynamic|C4Deployment/` (only the first word is
/// anchored).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    let body = &src[diagram_start(src, pre)..];
    body.trim_start_matches(is_space).starts_with("C4Context")
        || ["C4Container", "C4Component", "C4Dynamic", "C4Deployment"]
            .iter()
            .any(|w| body.contains(w))
}

/// A value on jison's stack.
enum V {
    None,
    Str(String),
    Attr(Val),
    Attrs(Vec<Arg>),
}

impl V {
    fn text(self) -> String {
        match self {
            V::Str(s) => s,
            _ => String::new(),
        }
    }

    fn attrs(self) -> Vec<Arg> {
        match self {
            V::Attrs(a) => a,
            _ => Vec::new(),
        }
    }
}

/// `$$[$0].substring(n)` on a keyword token: the text after the keyword and one white space
/// character (one UTF-16 unit).
fn after_keyword(text: &str, keyword: usize) -> String {
    let rest = &text[keyword.min(text.len())..];
    let mut chars = rest.chars();
    chars.next();
    chars.as_str().to_owned()
}

fn too_long(text: &str, at: Range) -> Result<(), Diagnostic> {
    if text.len() > TEXT_LIMIT {
        return Err(Diagnostic::error(
            "TEXT_LIMIT",
            format!("A C4 diagram's texts have at most {TEXT_LIMIT} bytes."),
            at,
        ));
    }
    Ok(())
}

/// Runs production `p`'s action. `at` is the range of the last token read, for errors.
#[allow(clippy::too_many_lines)]
fn action(db: &mut Db, p: u16, rhs: Vec<V>, at: Range) -> Result<V, Diagnostic> {
    let len = rhs.len();
    let mut rhs: Vec<Option<V>> = rhs.into_iter().map(Some).collect();
    let mut take = |i: usize| rhs[i].take().unwrap_or(V::None);
    let limit = |db: &Db| -> Result<(), Diagnostic> {
        if db.model.shapes.len() + db.model.boundaries.len() > NODE_LIMIT {
            return Err(Diagnostic::error(
                "NODE_LIMIT",
                format!("A C4 diagram has at most {NODE_LIMIT} elements and boundaries."),
                at,
            ));
        }
        if db.model.rels.len() > EDGE_LIMIT {
            return Err(Diagnostic::error(
                "EDGE_LIMIT",
                format!("A C4 diagram has at most {EDGE_LIMIT} relations."),
                at,
            ));
        }
        Ok(())
    };
    let v = match p {
        // `direction`: v12's C4 DB has no `setDirection`, so the action throws.
        3..=6 => {
            return Err(Diagnostic::error(
                "UNEXPECTED",
                "C4 diagrams have no direction.",
                at,
            ));
        }
        8..=12 => {
            db.model.c4_type = Some(purify(&take(0).text()));
            V::None
        }
        19 => {
            let t = after_keyword(&take(0).text(), 5);
            too_long(&t, at)?;
            db.model.title = purify(&t);
            V::None
        }
        20 => {
            let t = after_keyword(&take(0).text(), 14);
            too_long(&t, at)?;
            db.model.acc_descr = drop_continuation_indents(&t);
            V::None
        }
        // `accTitle: …` sets the title in v12's C4 grammar.
        21 => {
            let t = js_trim(&take(1).text()).to_owned();
            too_long(&t, at)?;
            db.model.title = purify(&t);
            V::None
        }
        22 | 23 => {
            let t = js_trim(&take(len - 1).text()).to_owned();
            too_long(&t, at)?;
            db.model.acc_descr = drop_continuation_indents(&t);
            V::None
        }
        28 | 29 | 31 => {
            let mut a = take(1).attrs();
            let t = match p {
                28 => "ENTERPRISE",
                29 => "SYSTEM",
                _ => "CONTAINER",
            };
            a.insert(2.min(a.len()), Some(Val::Str(t.to_owned())));
            if p == 31 {
                db.add_boundary("container", &a);
            } else {
                db.add_boundary("system", &a);
            }
            limit(db)?;
            V::None
        }
        30 => {
            db.add_boundary("system", &take(1).attrs());
            limit(db)?;
            V::None
        }
        32..=34 => {
            let kind = match p {
                32 => "node",
                33 => "nodeL",
                _ => "nodeR",
            };
            db.add_deployment_node(kind, &take(1).attrs());
            limit(db)?;
            V::None
        }
        35 => {
            db.pop_boundary();
            V::None
        }
        39..=46 => {
            let kind = [
                "person",
                "external_person",
                "system",
                "system_db",
                "system_queue",
                "external_system",
                "external_system_db",
                "external_system_queue",
            ][usize::from(p - 39)];
            db.add_person_or_system(kind, &take(1).attrs());
            limit(db)?;
            V::None
        }
        47..=58 => {
            let kind = [
                "container",
                "container_db",
                "container_queue",
                "external_container",
                "external_container_db",
                "external_container_queue",
                "component",
                "component_db",
                "component_queue",
                "external_component",
                "external_component_db",
                "external_component_queue",
            ][usize::from(p - 47)];
            db.add_container(kind, &take(1).attrs());
            limit(db)?;
            V::None
        }
        60..=66 => {
            let kind =
                ["rel", "birel", "rel_u", "rel_d", "rel_l", "rel_r", "rel_b"][usize::from(p - 60)];
            db.add_rel(kind, &take(1).attrs());
            limit(db)?;
            V::None
        }
        67 => {
            let mut a = take(1).attrs();
            if !a.is_empty() {
                a.remove(0);
            }
            db.add_rel("rel", &a);
            limit(db)?;
            V::None
        }
        68 => {
            db.update_el_style(&take(1).attrs());
            V::None
        }
        69 => {
            db.update_rel_style(&take(1).attrs());
            V::None
        }
        70 => {
            db.update_layout_config(&take(1).attrs());
            V::None
        }
        71 => match take(0) {
            V::Attr(a) => V::Attrs(vec![Some(a)]),
            _ => V::Attrs(vec![None]),
        },
        72 => {
            let first = take(0);
            let mut rest = take(1).attrs();
            rest.insert(
                0,
                match first {
                    V::Attr(a) => Some(a),
                    _ => None,
                },
            );
            V::Attrs(rest)
        }
        73 | 75 => {
            let t = js_trim(&take(0).text()).to_owned();
            too_long(&t, at)?;
            V::Attr(Val::Str(t))
        }
        74 => {
            let key = js_trim(&take(0).text()).to_owned();
            let value = js_trim(&take(1).text()).to_owned();
            too_long(&key, at)?;
            too_long(&value, at)?;
            db.kv_count += 1;
            V::Attr(Val::Kv {
                key,
                value,
                id: db.kv_count,
            })
        }
        76 => V::Attr(Val::Str(String::new())),
        // jison's default: the value of the first symbol.
        _ => {
            if len == 0 {
                V::None
            } else {
                take(0)
            }
        }
    };
    Ok(v)
}

/// Parses a C4 diagram. `wrap` is the root config's `wrap`, which v12 records on every
/// element. Problems are error diagnostics; the model is `None` when there is one. Without
/// `pre`, the source is preprocessed here and the preprocessor's diagnostics come first.
pub fn parse(
    src: &str,
    pre: Option<&Preprocessed>,
    wrap: Option<bool>,
) -> (Option<C4Model>, Vec<Diagnostic>) {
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
            "A C4 diagram starts with `C4Context`, `C4Container`, `C4Component`, `C4Dynamic` \
             or `C4Deployment`.",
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
    let mut db = Db::new(wrap);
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
                Stop::Lex(at) => {
                    let c = text[at..].chars().next();
                    let r = cleaned.range(at, at + c.map_or(0, char::len_utf8));
                    Diagnostic::error(
                        "UNEXPECTED",
                        format!(
                            "Unrecognized text {}.",
                            c.map_or_else(|| "at the end".to_owned(), |c| format!("{c:?}"))
                        ),
                        r,
                    )
                }
                Stop::Unexpected { token, state } => {
                    let (start, end) = spans
                        .get(token.min(spans.len().saturating_sub(1)))
                        .copied()
                        .unwrap_or_default();
                    let t = &text[start..end];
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
                        cleaned.range(start, end)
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
    fn parses_elements() {
        let (m, d) = parse(
            "C4Context\ntitle T\nPerson(a, \"A\", $descr=\"d\")\nSystem_Boundary(b, \"B\") {\n  System(s, \"S\")\n}\nRel(a, s, \"uses\")\n",
            None,
            None,
        );
        assert!(d.is_empty(), "{d:?}");
        let m = m.unwrap();
        assert_eq!(m.title, "T");
        assert_eq!(m.shapes.len(), 2);
        assert_eq!(m.boundaries.len(), 2);
        assert_eq!(m.shapes[1].string("parentBoundary"), Some("b"));
        assert_eq!(m.boundaries[1].text_str("type"), "SYSTEM");
        assert_eq!(m.rels.len(), 1);
    }

    #[test]
    fn errors() {
        for src in [
            "C4Context\nfoo\n",
            "C4Context\nPerson(a\n",
            "C4Context\ndirection TB\n",
            "C4Context\nPerson (a)\n",
            "C4Context\nPerson($x",
            "C4Context\nÄ",
        ] {
            let (m, d) = parse(src, None, None);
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
