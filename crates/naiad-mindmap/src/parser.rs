// Ported from mermaid 12.3.0, `src/diagrams/mindmap/parser/mindmap.jison` (its grammar
// actions), `src/diagrams/mindmap/mindmapDb.ts` (`addNode`, `getParent`, `decorateNode`) and
// `src/diagrams/mindmap/detector.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The mindmap parser: v12's jison tables (`tables.rs`) driven by [`naiad_core::v12::jison`],
//! with the grammar's actions building the tree as v12's DB does. Like jison it stops at the
//! first error.

use naiad_core::preprocess::{Preprocessed, diagram_start, preprocess};
use naiad_core::v12::jison::{Stop, Tables, parse as run};
use naiad_core::v12::{clean, encode_entities};
use naiad_core::{Diagnostic, Range};

use crate::lexer::{Lexer, Token};
use crate::model::{MindmapModel, MindmapNode, NodeType};
use crate::tables;

/// v12's `sanitizeText` as the mindmap reaches it: `sanitizeMore` does nothing with SVG labels
/// or the default `strict` security level, so this is DOMPurify's cleaning
/// ([`naiad_marked::html::purify`]), which hands back text without `<` as it is.
pub(crate) fn purify(text: &str) -> String {
    naiad_marked::html::purify(text)
}

/// The most nodes naiad reads (Mermaid 12 has no limit; its layout is slow long before).
pub const NODE_LIMIT: usize = 500;

/// The deepest a node may sit below the root (Mermaid 12 has no limit).
pub const DEPTH_LIMIT: usize = 100;

const TABLES: Tables = Tables {
    symbols: tables::SYMBOLS,
    productions: tables::PRODUCTIONS,
    table: tables::TABLE,
    defaults: tables::DEFAULTS,
};

/// Whether `src` is a mindmap, as v12's detector sees it (`/^\s*mindmap/`).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("mindmap")
}

/// A value on jison's stack.
enum V {
    None,
    /// A token's text and its span in the cleaned text.
    Str(String, (usize, usize)),
    Node {
        id: String,
        descr: String,
        kind: NodeType,
        /// The node's tokens, for errors about it.
        span: (usize, usize),
    },
}

impl V {
    /// The span of a token.
    fn span(&self) -> Option<(usize, usize)> {
        match self {
            V::Str(_, span) | V::Node { span, .. } => Some(*span),
            V::None => None,
        }
    }

    fn text(self) -> String {
        match self {
            V::Str(s, _) => s,
            V::None | V::Node { .. } => String::new(),
        }
    }
}

/// v12's mindmap DB.
#[derive(Default)]
struct Db {
    model: MindmapModel,
    base_level: Option<i64>,
    /// Each node's depth below the root.
    depths: Vec<usize>,
}

impl Db {
    /// `addNode(level, id, descr, type)`.
    fn add_node(
        &mut self,
        level: i64,
        id: &str,
        descr: &str,
        kind: NodeType,
        at: Range,
    ) -> Result<(), Diagnostic> {
        let nodes = &self.model.nodes;
        let (level, is_root) = if nodes.is_empty() {
            self.base_level = Some(level);
            (0, true)
        } else {
            (level - self.base_level.unwrap_or(0), false)
        };
        if nodes.len() >= NODE_LIMIT {
            return Err(Diagnostic::error(
                "NODE_LIMIT",
                format!("A mindmap has at most {NODE_LIMIT} nodes."),
                at,
            ));
        }
        let node = MindmapNode {
            id: nodes.len(),
            node_id: purify(id),
            level,
            descr: purify(descr),
            kind,
            children: Vec::new(),
            icon: None,
            class: None,
        };
        // `getParent(level)`: the last node above this level.
        let parent = nodes.iter().rposition(|n| n.level < level);
        match parent {
            Some(p) => {
                let depth = self.depths[p] + 1;
                if depth > DEPTH_LIMIT {
                    return Err(Diagnostic::error(
                        "DEPTH_LIMIT",
                        format!("A mindmap's nodes sit at most {DEPTH_LIMIT} levels deep."),
                        at,
                    ));
                }
                self.model.nodes[p].children.push(node.id);
                self.depths.push(depth);
                self.model.nodes.push(node);
            }
            None if is_root => {
                self.depths.push(0);
                self.model.nodes.push(node);
            }
            None => {
                return Err(Diagnostic::error(
                    "MINDMAP_ROOT",
                    format!(
                        "There can be only one root. No parent could be found for (\"{}\")",
                        node.descr
                    ),
                    at,
                ));
            }
        }
        Ok(())
    }

    /// `decorateNode`: sets the last node's icon or class.
    fn decorate(
        &mut self,
        icon: Option<String>,
        class: Option<String>,
        at: Range,
    ) -> Result<(), Diagnostic> {
        let Some(node) = self.model.nodes.last_mut() else {
            return Err(Diagnostic::error(
                "MINDMAP_NO_NODE",
                "An icon or a class needs a node before it.",
                at,
            ));
        };
        if let Some(icon) = icon {
            node.icon = Some(purify(&icon));
        }
        if let Some(class) = class {
            node.class = Some(purify(&class));
        }
        Ok(())
    }
}

/// Runs production `p`'s action. `range` maps a span of the cleaned text to the source, for
/// errors, which point at the production's tokens.
fn action(
    db: &mut Db,
    p: u16,
    rhs: Vec<V>,
    range: &dyn Fn(usize, usize) -> Range,
) -> Result<V, Diagnostic> {
    let len = rhs.len();
    let spans: Vec<(usize, usize)> = rhs.iter().filter_map(V::span).collect();
    // The production's tokens, for the node it builds.
    let span = match (spans.first(), spans.last()) {
        (Some(a), Some(b)) => (a.0, b.1),
        _ => (0, 0),
    };
    // What an error points at: the node, or the icon or class (not the indentation before).
    let blame = rhs
        .iter()
        .find_map(|v| match v {
            V::Node { span, .. } => Some(*span),
            _ => None,
        })
        .or_else(|| spans.last().copied())
        .unwrap_or_default();
    let at = range(blame.0, blame.1);
    let mut rhs: Vec<Option<V>> = rhs.into_iter().map(Some).collect();
    let mut take = |i: usize| rhs[i].take().unwrap_or(V::None);
    Ok(match p {
        // statement: SPACELIST node
        15 => {
            let indent = take(0).text();
            if let V::Node {
                id, descr, kind, ..
            } = take(1)
            {
                let level = indent.encode_utf16().count() as i64;
                db.add_node(level, &id, &descr, kind, at)?;
            }
            V::None
        }
        // statement: SPACELIST ICON | ICON
        16 => {
            db.decorate(Some(take(1).text()), None, at)?;
            V::None
        }
        20 => {
            db.decorate(Some(take(0).text()), None, at)?;
            V::None
        }
        // statement: SPACELIST CLASS | CLASS
        17 => {
            db.decorate(None, Some(take(1).text()), at)?;
            V::None
        }
        21 => {
            db.decorate(None, Some(take(0).text()), at)?;
            V::None
        }
        // statement: node
        19 => {
            if let V::Node {
                id, descr, kind, ..
            } = take(0)
            {
                db.add_node(0, &id, &descr, kind, at)?;
            }
            V::None
        }
        // nodeWithoutId: NODE_DSTART NODE_DESCR NODE_DEND
        25 => {
            let start = take(0).text();
            let descr = take(1).text();
            let end = take(2).text();
            V::Node {
                id: descr.clone(),
                descr,
                kind: NodeType::from_brackets(&start, &end),
                span,
            }
        }
        // nodeWithId: NODE_ID
        26 => {
            let id = take(0).text();
            V::Node {
                descr: id.clone(),
                id,
                kind: NodeType::Default,
                span,
            }
        }
        // nodeWithId: NODE_ID NODE_DSTART NODE_DESCR NODE_DEND
        27 => {
            let id = take(0).text();
            let start = take(1).text();
            let descr = take(2).text();
            let end = take(3).text();
            V::Node {
                id,
                descr,
                kind: NodeType::from_brackets(&start, &end),
                span,
            }
        }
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

/// Parses a mindmap. Problems are error diagnostics; the model is `None` when there is one.
/// Without `pre`, the source is preprocessed here and the preprocessor's diagnostics come
/// first.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (Option<MindmapModel>, Vec<Diagnostic>) {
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
            "A mindmap starts with `mindmap`.",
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
    let result: Result<(), Stop<crate::lexer::LexError, Diagnostic>> = run(
        &TABLES,
        || {
            let (symbol, token) = lexer.next_token()?;
            spans.borrow_mut().push((token.start, token.end));
            Ok((symbol, token))
        },
        |t: Token| V::Str(t.text, (t.start, t.end)),
        |p, rhs| action(&mut db, p, rhs, &|a, b| cleaned.range(a, b)),
    );
    let spans = spans.into_inner();
    match result {
        Ok(()) => (Some(db.model), diagnostics),
        Err(stop) => {
            diagnostics.push(match stop {
                Stop::Lex(e) => {
                    let c = text[e.0..].chars().next().map_or(0, char::len_utf8);
                    Diagnostic::error(
                        "UNEXPECTED",
                        format!(
                            "Unexpected {:?}: no mindmap token starts here.",
                            &text[e.0..e.0 + c]
                        ),
                        cleaned.range(e.0, e.0 + c),
                    )
                }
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_the_tree() {
        let (m, d) = parse(
            "mindmap\n  root((Root))\n    A[Square]\n    ::icon(fa fa-book)\n      B(Round)\n    C))Bang((\n    :::urgent big\n    D)Cloud(\n    E{{Hex}}\n    F\n",
            None,
        );
        assert!(d.is_empty(), "{d:?}");
        let m = m.unwrap();
        let kinds: Vec<NodeType> = m.nodes.iter().map(|n| n.kind).collect();
        use NodeType::*;
        assert_eq!(
            kinds,
            [Circle, Rect, RoundedRect, Bang, Cloud, Hexagon, Default]
        );
        assert_eq!(m.nodes[0].children, [1, 3, 4, 5, 6]);
        assert_eq!(m.nodes[1].children, [2]);
        assert_eq!(m.nodes[1].icon.as_deref(), Some("fa fa-book"));
        assert_eq!(m.nodes[3].class.as_deref(), Some("urgent big"));
        assert_eq!(m.nodes[2].level, 4);
        assert_eq!(m.nodes[6].descr, "F");
    }

    #[test]
    fn errors() {
        for src in [
            "mindmap\nA\nB\n",
            "mindmap\n  A\n B\n",
            "mindmap\n::icon(x)\n",
            "mindmap\nA(\n",
            "mindmaps\nA\n",
        ] {
            let (m, d) = parse(src, None);
            assert!(m.is_none() && !d.is_empty(), "{src}");
            let r = d.last().unwrap().range;
            assert!(r.start <= r.end && r.end <= src.len(), "{src}: {r:?}");
        }
    }

    #[test]
    fn errors_point_at_the_node() {
        for (src, want) in [
            ("mindmap\n    root\n  a\n", "a"),
            ("mindmap\n  (a)\n  b\n", "b"),
            ("mindmap\n  a\nb[B]\n", "b[B]"),
            ("mindmap\n  ::icon(x)\n", "x"),
        ] {
            let (_, d) = parse(src, None);
            let r = d.last().unwrap().range;
            assert_eq!(&src[r.start..r.end], want, "{src}");
        }
    }
}
