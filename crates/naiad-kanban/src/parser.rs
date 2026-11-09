// Ported from mermaid 12.3.0, `src/diagrams/kanban/parser/kanban.jison` (its grammar actions),
// `src/diagrams/kanban/kanbanDb.ts` and `src/diagrams/kanban/detector.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The kanban parser: v12's jison tables (`tables.rs`) driven by [`naiad_core::v12::jison`],
//! with the grammar's actions calling v12's DB. Like jison it stops at the first error.

use naiad_core::preprocess::{Preprocessed, diagram_start, preprocess};
use naiad_core::v12::jison::{Stop, Tables, parse as run};
use naiad_core::v12::{clean, encode_entities};
use naiad_core::yaml::{YamlValue, get, parse_yaml};
use naiad_core::{Diagnostic, Range};

use crate::lexer::{Lexer, Token};
use crate::model::{KanbanModel, KanbanNode};
use crate::tables;

/// The most nodes naiad reads, and the most it lays out (Mermaid 12 has no limit; sections
/// that share an id each list the items of all of them).
pub const NODE_LIMIT: usize = 5_000;

/// The most bytes of ids, labels and shape data naiad reads.
pub const TEXT_LIMIT: usize = 1_000_000;

/// The most bytes of labels, tickets and assignees naiad lists and draws in all. Sections that
/// share an id repeat items, so a diagram within [`TEXT_LIMIT`] can list the same text
/// thousands of times.
pub const DRAW_LIMIT: usize = 4 * TEXT_LIMIT;

/// The `NODE_LIMIT` error for a diagram whose repeated items pass [`DRAW_LIMIT`].
pub(crate) fn draw_limit(at: Range) -> Diagnostic {
    Diagnostic::error(
        "NODE_LIMIT",
        format!("A kanban diagram draws at most {DRAW_LIMIT} bytes of labels."),
        at,
    )
}

const TABLES: Tables = Tables {
    symbols: tables::SYMBOLS,
    productions: tables::PRODUCTIONS,
    table: tables::TABLE,
    defaults: tables::DEFAULTS,
};

/// Whether `src` is a kanban diagram, as v12's detector sees it (`/^\s*kanban/`).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("kanban")
}

/// A value on jison's stack.
enum V {
    None,
    Str(String),
    Node { id: String, descr: String },
}

impl V {
    fn text(self) -> String {
        match self {
            V::Str(s) => s,
            V::None | V::Node { .. } => String::new(),
        }
    }
}

/// `sanitizeText` with the site config (HTML labels, strict security): DOMPurify (twice,
/// which reads its own output back the same).
fn sanitize(text: &str) -> String {
    naiad_marked::html::purify(text)
}

/// A node as v12's DB keeps it.
#[derive(Default)]
struct Node {
    id: String,
    level: usize,
    label: String,
    parent: Option<String>,
    ticket: Option<String>,
    priority: Option<String>,
    assigned: Option<String>,
    icon: Option<String>,
}

/// v12's kanban DB.
#[derive(Default)]
struct Db {
    nodes: Vec<Node>,
    /// Indexes into `nodes`.
    sections: Vec<usize>,
    cnt: usize,
    bytes: usize,
}

fn error(code: &str, message: impl Into<String>, at: Range) -> Diagnostic {
    Diagnostic::error(code, message, at)
}

impl Db {
    /// `getSection`: the section a node at `level` goes into, or `None` for a new section.
    fn section(&self, level: usize, at: Range) -> Result<Option<usize>, Diagnostic> {
        let Some(first) = self.nodes.first() else {
            return Ok(None);
        };
        let section_level = first.level;
        let mut last = None;
        for (i, n) in self.nodes.iter().enumerate().rev() {
            if n.level == section_level && last.is_none() {
                last = Some(i);
            }
            if n.level < section_level {
                return Err(error(
                    "KANBAN_NO_SECTION",
                    format!(
                        "Items without section detected, found section (\"{}\").",
                        n.label
                    ),
                    at,
                ));
            }
        }
        Ok(match last {
            Some(i) if self.nodes[i].level == level => None,
            other => other,
        })
    }

    /// `addNode`.
    fn add(
        &mut self,
        level: usize,
        id: &str,
        descr: &str,
        shape_data: Option<&str>,
        at: Range,
    ) -> Result<(), Diagnostic> {
        if self.nodes.len() >= NODE_LIMIT {
            return Err(error(
                "NODE_LIMIT",
                format!("A kanban diagram has at most {NODE_LIMIT} nodes."),
                at,
            ));
        }
        self.bytes += id.len() + descr.len() + shape_data.map_or(0, str::len);
        if self.bytes > TEXT_LIMIT {
            return Err(error(
                "NODE_LIMIT",
                format!("A kanban diagram has at most {TEXT_LIMIT} bytes of text."),
                at,
            ));
        }
        let mut id = sanitize(id);
        if id.is_empty() {
            id = format!("kbn{}", self.cnt);
            self.cnt += 1;
        }
        let mut node = Node {
            id,
            level,
            label: sanitize(descr),
            ..Node::default()
        };
        if let Some(data) = shape_data {
            let yaml = if data.contains('\n') {
                format!("{data}\n")
            } else {
                format!("{{\n{data}\n}}")
            };
            let doc = parse_yaml(&yaml);
            if let Some(d) = doc
                .diagnostics
                .iter()
                .find(|d| d.severity == naiad_core::Severity::Error)
            {
                return Err(error("KANBAN_SHAPE_DATA", d.message.clone(), at));
            }
            let doc = doc.value;
            // `doc.shape` on `null` or `undefined` throws.
            if doc == YamlValue::Null {
                return Err(error("KANBAN_SHAPE_DATA", "The shape data is empty.", at));
            }
            let field = |key: &str| {
                doc.as_map()
                    .and_then(|m| get(m, key))
                    .filter(|v| v.truthy())
            };
            // A shape that is not a string has no `toLowerCase`, which throws too.
            if let Some(shape) = field("shape")
                && !matches!(shape, YamlValue::String(s) if s.to_lowercase() == *s && !s.contains('_'))
            {
                return Err(error(
                    "KANBAN_SHAPE",
                    format!(
                        "No such shape: {}. Shape names should be lowercase.",
                        shape.to_js_string()
                    ),
                    at,
                ));
            }
            if let Some(v) = field("label") {
                node.label = v.to_js_string();
            }
            node.icon = field("icon").map(YamlValue::to_js_string);
            node.assigned = field("assigned").map(YamlValue::to_js_string);
            node.ticket = field("ticket").map(YamlValue::to_js_string);
            node.priority = field("priority").map(YamlValue::to_js_string);
        }
        match self.section(level, at)? {
            Some(s) => node.parent = Some(self.nodes[s].id.clone()),
            None => self.sections.push(self.nodes.len()),
        }
        self.nodes.push(node);
        Ok(())
    }

    /// `decorateNode`: the last node's icon (classes are not drawn).
    fn decorate(&mut self, icon: Option<String>, at: Range) -> Result<(), Diagnostic> {
        let Some(node) = self.nodes.last_mut() else {
            return Err(error(
                "KANBAN_DECORATION",
                "An icon or a class needs a node before it.",
                at,
            ));
        };
        if let Some(icon) = icon {
            node.icon = Some(sanitize(&icon));
        }
        Ok(())
    }

    /// `getData`: each section, then the items whose section id is its id.
    fn data(&self, at: Range) -> Result<KanbanModel, Diagnostic> {
        let mut out = Vec::new();
        // Each node's label sanitized once, however often it is listed.
        let mut labels: Vec<Option<String>> = vec![None; self.nodes.len()];
        let mut bytes = 0;
        for &s in &self.sections {
            let section = &self.nodes[s];
            out.push(KanbanNode {
                id: section.id.clone(),
                label: labels[s]
                    .get_or_insert_with(|| sanitize(&section.label))
                    .clone(),
                section: true,
                level: section.level,
                ticket: section.ticket.clone(),
                ..KanbanNode::default()
            });
            for (i, item) in self.nodes.iter().enumerate() {
                if item.parent.as_deref() != Some(section.id.as_str()) {
                    continue;
                }
                if out.len() >= NODE_LIMIT {
                    return Err(error(
                        "NODE_LIMIT",
                        format!("A kanban diagram has at most {NODE_LIMIT} nodes."),
                        at,
                    ));
                }
                bytes += item.label.len()
                    + item.ticket.as_ref().map_or(0, String::len)
                    + item.assigned.as_ref().map_or(0, String::len);
                if bytes > DRAW_LIMIT {
                    return Err(draw_limit(at));
                }
                out.push(KanbanNode {
                    id: item.id.clone(),
                    label: labels[i]
                        .get_or_insert_with(|| sanitize(&item.label))
                        .clone(),
                    section: false,
                    parent: item.parent.clone(),
                    level: item.level,
                    ticket: item.ticket.clone(),
                    priority: item.priority.clone(),
                    assigned: item.assigned.clone(),
                    icon: item.icon.clone(),
                });
            }
        }
        Ok(KanbanModel { nodes: out })
    }
}

/// Runs production `p`'s action. `at` is the range of the last token read, for errors.
fn action(db: &mut Db, p: u16, rhs: Vec<V>, at: Range) -> Result<V, Diagnostic> {
    let len = rhs.len();
    let mut rhs: Vec<Option<V>> = rhs.into_iter().map(Some).collect();
    let mut take = |i: usize| rhs[i].take().unwrap_or(V::None);
    let node = |v: V| match v {
        V::Node { id, descr } => (id, descr),
        _ => (String::new(), String::new()),
    };
    Ok(match p {
        // `SPACELIST node shapeData`, `SPACELIST node`, `node shapeData`, `node`.
        15 | 16 | 20 | 21 => {
            let (level, n, data) = match p {
                15 => (take(0).text(), take(1), Some(take(2).text())),
                16 => (take(0).text(), take(1), None),
                20 => (String::new(), take(0), Some(take(1).text())),
                _ => (String::new(), take(0), None),
            };
            let (id, descr) = node(n);
            let level = level.encode_utf16().count();
            db.add(level, &id, &descr, data.as_deref(), at)?;
            V::None
        }
        // `SPACELIST ICON`, `ICON`.
        17 | 22 => {
            let icon = take(len - 1).text();
            db.decorate(Some(icon), at)?;
            V::None
        }
        // `SPACELIST CLASS`, `CLASS`.
        18 | 23 => {
            db.decorate(None, at)?;
            V::None
        }
        // `NODE_DSTART NODE_DESCR NODE_DEND`.
        27 => {
            let descr = take(1).text();
            V::Node {
                id: descr.clone(),
                descr,
            }
        }
        // `NODE_ID`.
        28 => {
            let id = take(0).text();
            V::Node {
                id: id.clone(),
                descr: id,
            }
        }
        // `NODE_ID NODE_DSTART NODE_DESCR NODE_DEND`.
        29 => V::Node {
            id: take(0).text(),
            descr: take(2).text(),
        },
        // `shapeData SHAPE_DATA`.
        30 => {
            let mut a = take(0).text();
            a.push_str(&take(1).text());
            V::Str(a)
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

/// Parses a kanban diagram. Problems are error diagnostics; the model is `None` when there is
/// one. Without `pre`, the source is preprocessed here and the preprocessor's diagnostics come
/// first.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (Option<KanbanModel>, Vec<Diagnostic>) {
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
            "A kanban diagram starts with `kanban`.",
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
        |t: Token| V::Str(t.text),
        |p, rhs| {
            let last = spans.borrow().last().copied().unwrap_or_default();
            action(&mut db, p, rhs, cleaned.range(last.0, last.1))
        },
    );
    let spans = spans.into_inner();
    let char_at = |at: usize| {
        let end = text[at..].chars().next().map_or(at, |c| at + c.len_utf8());
        cleaned.range(at, end)
    };
    let stop = match result {
        Ok(()) => {
            return match db.data(cleaned.range(text.len(), text.len())) {
                Ok(model) => (Some(model), diagnostics),
                Err(d) => {
                    diagnostics.push(d);
                    (None, diagnostics)
                }
            };
        }
        Err(stop) => stop,
    };
    diagnostics.push(match stop {
        Stop::Lex(at) => Diagnostic::error(
            "UNEXPECTED",
            format!(
                "Unexpected {:?}: no kanban token starts with it.",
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
            let (found, r) = if t.is_empty() {
                match text[start..].chars().next() {
                    Some(c) => (format!("{c:?}"), char_at(start)),
                    None => (
                        "the end of the diagram".to_owned(),
                        cleaned.range(start, end),
                    ),
                }
            } else {
                (format!("{t:?}"), cleaned.range(start, end))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sections_and_items() {
        let (m, d) = parse(
            "kanban\n  Todo\n    [Write **docs**]\n    id2[Ship]@{ ticket: 42, priority: 'High', assigned: knsv }\n  done[Done]\n    id3[Party]\n",
            None,
        );
        assert!(d.is_empty(), "{d:?}");
        let m = m.unwrap();
        let ids: Vec<&str> = m.nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids, ["Todo", "Write **docs**", "id2", "done", "id3"]);
        assert!(m.nodes[0].section && !m.nodes[1].section);
        assert_eq!(m.nodes[2].ticket.as_deref(), Some("42"));
        assert_eq!(m.nodes[2].priority.as_deref(), Some("High"));
        assert_eq!(m.nodes[2].assigned.as_deref(), Some("knsv"));
        assert_eq!(m.nodes[3].label, "Done");
        assert_eq!(m.nodes[4].parent.as_deref(), Some("done"));
    }

    #[test]
    fn errors() {
        for src in [
            "kanban\n  a\n b\n  c\n",
            "kanban\n  a[x]@{ shape: 3 }\n",
            "kanban\n  a\n    b@{\n}\n",
            "kanban\n::icon(x)\n  a\n",
            "kanban\n  a[x]@{ shape: Rect }\n",
            "kanban\n  a[x]@{ a: [ }\n",
            "kanban\n  a}\n",
            "kanbans\n  a\n",
            "kanban\n  a[é\n",
        ] {
            let (m, d) = parse(src, None);
            assert!(m.is_none() && !d.is_empty(), "{src:?}: {m:?}");
            let r = d.last().unwrap().range;
            assert!(r.start <= r.end && r.end <= src.len(), "{src:?}: {r:?}");
            assert!(
                src.is_char_boundary(r.start) && src.is_char_boundary(r.end),
                "{src:?}: {r:?}"
            );
        }
    }
}
