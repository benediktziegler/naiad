// Ported from mermaid 12.3.0, `src/diagrams/agentflow/parser/agentflow.jison` (its grammar
// actions), `src/diagrams/agentflow/parser/agentflowParser.ts` and
// `src/diagrams/agentflow/afDetector.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The agentflow parser: v12's agentflow grammar, a fork of the flowchart grammar (its jison
//! tables, `tables.rs`), driven by [`naiad_core::v12::jison`], with the grammar's actions
//! calling the agentflow DB as v12's do. Like jison it stops at the first error.

use naiad_core::preprocess::{Preprocessed, diagram_start, is_space, js_trim, preprocess};
use naiad_core::v12::jison::{Stop, Tables, parse as run};
use naiad_core::v12::{
    Cleaned, clean_keeping_comments, drop_continuation_indents, encode_entities,
};
use naiad_core::{Diagnostic, Range};

use crate::config::AgentflowConfig;
use crate::db::{Db, DbError, Item, LinkData, TextObj, sanitize};
use crate::lexer::{LexError, Lexer, Token};
use crate::model::{AgentflowModel, LabelType};
use crate::tables;

const TABLES: Tables = Tables {
    symbols: tables::SYMBOLS,
    productions: tables::PRODUCTIONS,
    table: tables::TABLE,
    defaults: tables::DEFAULTS,
};

/// Whether `src` is an agentflow diagram, as v12's detector sees it
/// (`/^\s*agentflow-beta\b/`).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    let rest = &src[diagram_start(src, pre)..];
    rest.strip_prefix("agentflow-beta")
        .is_some_and(|r| !r.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_'))
}

/// A value on jison's stack.
#[derive(Debug, Clone)]
enum V {
    /// `undefined`.
    None,
    /// A token's text, or a string an action built.
    Str(String),
    /// A label.
    Text(TextObj),
    /// A link.
    Link(LinkData),
    /// Node ids, numbers or styles.
    List(Vec<String>),
    /// A vertex statement: the last node group and every node of the statement.
    Stmt {
        stmt: Vec<String>,
        nodes: Vec<String>,
    },
    /// A document: what its lines left.
    Doc(Vec<Item>),
    /// A `direction` statement.
    Dir(String),
}

impl V {
    fn text(self) -> String {
        match self {
            V::Str(s) => s,
            V::Text(t) => t.text,
            _ => String::new(),
        }
    }

    fn list(self) -> Vec<String> {
        match self {
            V::List(l) => l,
            V::Stmt { stmt, .. } => stmt,
            _ => Vec::new(),
        }
    }

    fn text_obj(self) -> Option<TextObj> {
        match self {
            V::Text(t) => Some(t),
            _ => None,
        }
    }

    fn link(self) -> LinkData {
        match self {
            V::Link(l) => l,
            _ => LinkData::default(),
        }
    }
}

/// An action's failure.
enum Fail {
    Db(DbError),
}

impl From<DbError> for Fail {
    fn from(e: DbError) -> Self {
        Fail::Db(e)
    }
}

/// The `{text, type}` of a label production.
fn text(t: String, kind: LabelType) -> V {
    V::Text(TextObj { text: t, kind })
}

/// A label extended by a token (`{text: $1.text + $2, type: $1.type}`).
fn extend(a: V, b: V) -> V {
    match a {
        V::Text(mut t) => {
            t.text.push_str(&b.text());
            V::Text(t)
        }
        a => text(a.text() + &b.text(), LabelType::Text),
    }
}

/// `destructLink`: agentflow's links are `-->`, `--x` and `-.-` (with `--` and the end of a
/// link around a label), so there are no double or thick links.
fn destruct_link(end: &str, start: Option<&str>) -> LinkData {
    // `destructEndLink`.
    let s = js_trim(end);
    let last = s.chars().last();
    let mut line = match last {
        Some(c) => &s[..s.len() - c.len_utf8()],
        None => s,
    };
    let kind = match last {
        Some('x') => "arrow_cross",
        Some('>') => "arrow_point",
        Some('-' | '.') => {
            line = s;
            "arrow_open"
        }
        _ => "arrow_open",
    };
    let mut stroke = "normal";
    let mut length = line.encode_utf16().count() as f64 - 1.0;
    let dots = line.matches('.').count();
    if dots > 0 {
        stroke = "dotted";
        length = dots as f64;
    }
    // `destructStartLink`: `--` is open and normal; a stroke that differs is invalid.
    if let Some(start) = start {
        let start_stroke = if js_trim(start).contains('.') {
            "dotted"
        } else {
            "normal"
        };
        if start_stroke != stroke {
            return LinkData {
                kind: "INVALID".into(),
                stroke: "INVALID".into(),
                ..LinkData::default()
            };
        }
    }
    LinkData {
        kind: kind.into(),
        stroke: stroke.into(),
        length: Some(length),
        ..LinkData::default()
    }
}

/// A statement's value as a document line.
fn push_line(doc: &mut Vec<Item>, line: V) {
    match line {
        V::List(l) => doc.extend(l.into_iter().map(Item::Str)),
        V::Stmt { nodes, .. } => doc.extend(nodes.into_iter().map(Item::Str)),
        V::Dir(d) => doc.push(Item::Dir(d)),
        V::Str(s) => doc.push(Item::Str(s)),
        V::Text(t) => doc.push(Item::Str(t.text)),
        V::None | V::Link(_) | V::Doc(_) => {}
    }
}

/// The `{text: "", type: "text"}` title of a flow or connector written without one.
fn no_title() -> TextObj {
    TextObj {
        text: String::new(),
        kind: LabelType::Text,
    }
}

/// Production `p`'s action (jison's `performAction`), on the values of its right-hand side.
#[allow(clippy::too_many_lines)]
fn action(db: &mut Db, p: u16, mut rhs: Vec<V>) -> Result<V, Fail> {
    let len = rhs.len();
    let mut take = |i: usize| std::mem::replace(&mut rhs[i], V::None);
    Ok(match p {
        2 => V::Doc(Vec::new()),
        3 => {
            let line = take(1);
            let mut doc = match take(0) {
                V::Doc(d) => d,
                _ => Vec::new(),
            };
            // An empty array is not pushed; everything else is (whitespace too).
            push_line(&mut doc, line);
            V::Doc(doc)
        }
        4 | 198 => take(0),
        5 | 33..=37 => V::List(Vec::new()),
        13 => {
            db.set_direction("TB");
            V::Str("TB".into())
        }
        14 => {
            let d = take(1).text();
            db.set_direction(&d);
            V::Str(d)
        }
        32 => match take(0) {
            V::Stmt { nodes, .. } => V::List(nodes),
            _ => V::List(Vec::new()),
        },
        // `flow <id>["title"] … end`, with shape data or without.
        38 | 39 => {
            let id = take(2).text_obj();
            let title = take(4).text_obj();
            let (data, doc) = if p == 39 {
                (Some(take(6).text()), doc_of(take(8)))
            } else {
                (None, doc_of(take(7)))
            };
            let id = db.add_sub_graph(id.as_ref(), &doc, title.as_ref())?;
            if let Some(data) = data {
                db.add_vertex(&id, None, None, None, Some(&data))?;
            }
            V::Str(id)
        }
        // `flow <id> … end`.
        40 | 41 => {
            let id = take(2).text_obj();
            let (data, doc) = if p == 41 {
                (Some(take(3).text()), doc_of(take(5)))
            } else {
                (None, doc_of(take(4)))
            };
            let id = db.add_sub_graph(id.as_ref(), &doc, Some(&no_title()))?;
            if let Some(data) = data {
                db.add_vertex(&id, None, None, None, Some(&data))?;
            }
            V::Str(id)
        }
        // `flow … end`.
        42 => {
            let doc = doc_of(take(2));
            V::Str(db.add_sub_graph(None, &doc, None)?)
        }
        // `global … end`.
        43 => {
            db.add_global(&doc_of(take(2)));
            V::List(Vec::new())
        }
        // `connector <id>["title"]`.
        44 | 45 => {
            let id = take(2).text_obj();
            let title = take(4).text_obj();
            let id = db.add_connector(id.as_ref(), title.as_ref())?;
            if p == 45 {
                let data = take(6).text();
                db.add_vertex(&id, None, None, None, Some(&data))?;
            }
            V::Str(id)
        }
        // `connector <id>`.
        46 | 47 => {
            let id = take(2).text_obj();
            let id = db.add_connector(id.as_ref(), Some(&no_title()))?;
            if p == 47 {
                let data = take(3).text();
                db.add_vertex(&id, None, None, None, Some(&data))?;
            }
            V::Str(id)
        }
        49 => {
            let t = js_trim(&take(1).text()).to_owned();
            db.set_acc_title(&t);
            V::Str(t)
        }
        50 => {
            let t = js_trim(&take(1).text()).to_owned();
            db.set_acc_descr(&t);
            V::Str(t)
        }
        51 => {
            let t = js_trim(&take(0).text()).to_owned();
            db.set_acc_descr(&t);
            V::Str(t)
        }
        56 => {
            let a = take(0).text();
            V::Str(a + &take(1).text())
        }
        57 => V::Str(take(0).text()),
        58 => {
            let data = take(3).text();
            let node = take(2).list();
            let link = take(1).link();
            let stmt = take(0);
            if let Some(last) = node.last() {
                db.add_vertex(last, None, None, None, Some(&data))?;
            }
            let V::Stmt { stmt: prev, nodes } = stmt else {
                return Ok(V::None);
            };
            db.add_link(&prev, &node, &link)?;
            let mut all = node.clone();
            all.extend(nodes);
            V::Stmt {
                stmt: node,
                nodes: all,
            }
        }
        59 | 60 => {
            let node = take(2).list();
            let link = take(1).link();
            let V::Stmt { stmt: prev, nodes } = take(0) else {
                return Ok(V::None);
            };
            db.add_link(&prev, &node, &link)?;
            let mut all = node.clone();
            all.extend(nodes);
            V::Stmt {
                stmt: node,
                nodes: all,
            }
        }
        61 | 63 => {
            let node = take(0).list();
            V::Stmt {
                stmt: node.clone(),
                nodes: node,
            }
        }
        62 => {
            let data = take(1).text();
            let node = take(0).list();
            if let Some(last) = node.last() {
                db.add_vertex(last, None, None, None, Some(&data))?;
            }
            V::Stmt {
                stmt: node.clone(),
                nodes: node,
            }
        }
        64 => V::List(vec![take(0).text()]),
        65 => {
            let v = take(5).text();
            let data = take(1).text();
            let mut node = take(0).list();
            if let Some(last) = node.last() {
                db.add_vertex(last, None, None, None, Some(&data))?;
            }
            node.push(v);
            V::List(node)
        }
        66 => {
            let v = take(4).text();
            let mut node = take(0).list();
            node.push(v);
            V::List(node)
        }
        67 => take(0),
        68 => {
            let class = take(2).text();
            let v = take(0).text();
            db.set_class(&v, &class);
            V::Str(v)
        }
        69..=74 | 76..=84 => {
            let (shape, t) = match p {
                69 => ("square", 2),
                70 => ("doublecircle", 2),
                71 => ("circle", 3),
                72 => ("ellipse", 2),
                73 => ("stadium", 2),
                74 => ("subroutine", 2),
                76 => ("cylinder", 2),
                77 => ("round", 2),
                78 => ("diamond", 2),
                79 => ("hexagon", 3),
                80 => ("odd", 2),
                81 => ("trapezoid", 2),
                82 => ("inv_trapezoid", 2),
                83 => ("lean_right", 2),
                _ => ("lean_left", 2),
            };
            let label = take(t).text_obj();
            let id = take(0).text();
            db.add_vertex(&id, label.as_ref(), Some(shape), None, None)?;
            V::Str(id)
        }
        75 => {
            // `NODE_STRING[field]` is a symbol the lexer never returns: unreachable.
            let label = take(6).text_obj();
            let id = take(0).text();
            db.add_vertex(&id, label.as_ref(), Some("rect"), None, None)?;
            V::Str(id)
        }
        85 => {
            let id = take(0).text();
            db.add_vertex(&id, None, None, None, None)?;
            V::Str(id)
        }
        86..=88 => {
            let t = take(1).text_obj();
            let mut l = take(0).link();
            l.text = t;
            V::Link(l)
        }
        89 => take(0),
        90 => {
            let end = take(2).text();
            let t = take(1).text_obj();
            let start = take(0).text();
            let mut l = destruct_link(&end, Some(&start));
            l.text = t;
            V::Link(l)
        }
        91 => {
            let end = take(3).text();
            let t = take(2).text_obj();
            let start = take(1).text();
            let id = take(0).text();
            let mut l = destruct_link(&end, Some(&start));
            l.text = t;
            l.id = Some(id);
            V::Link(l)
        }
        92 | 99 | 116 | 118 => text(take(0).text(), LabelType::Text),
        93 | 100 | 117 => {
            let b = take(1);
            extend(take(0), b)
        }
        94 | 101 => text(take(0).text(), LabelType::String),
        95 | 102 | 119 => text(take(0).text(), LabelType::Markdown),
        96 => V::Link(destruct_link(&take(0).text(), None)),
        97 => {
            let end = take(1).text();
            let mut l = destruct_link(&end, None);
            l.id = Some(take(0).text());
            V::Link(l)
        }
        98 => take(1),
        120 => {
            let styles = take(4).list();
            let ids = take(2).text();
            db.add_class(&ids, &styles);
            take(0)
        }
        121 => {
            let class = take(4).text();
            let ids = take(2).text();
            db.set_class(&ids, &class);
            take(0)
        }
        122 | 130 => {
            let click = take(0).text();
            db.set_click_event(&click);
            V::Str(click)
        }
        123 | 131 => {
            let tip = take(3).text();
            let click = take(0).text();
            db.set_click_event(&click);
            db.set_tooltip(&click, &tip);
            V::Str(click)
        }
        124 => {
            let click = take(0).text();
            db.set_click_event(&click);
            V::Str(click)
        }
        125 => {
            let tip = take(4).text();
            let click = take(0).text();
            db.set_click_event(&click);
            db.set_tooltip(&click, &tip);
            V::Str(click)
        }
        126 => {
            let link = take(2).text();
            let click = take(0).text();
            db.set_link(&click, &link, None);
            V::Str(click)
        }
        127 => {
            let tip = take(4).text();
            let link = take(2).text();
            let click = take(0).text();
            db.set_link(&click, &link, None);
            db.set_tooltip(&click, &tip);
            V::Str(click)
        }
        128 => {
            let target = take(4).text();
            let link = take(2).text();
            let click = take(0).text();
            db.set_link(&click, &link, Some(&target));
            V::Str(click)
        }
        129 => {
            let target = take(6).text();
            let tip = take(4).text();
            let link = take(2).text();
            let click = take(0).text();
            db.set_link(&click, &link, Some(&target));
            db.set_tooltip(&click, &tip);
            V::Str(click)
        }
        132 => {
            let link = take(1).text();
            let click = take(0).text();
            db.set_link(&click, &link, None);
            V::Str(click)
        }
        133 => {
            let tip = take(3).text();
            let link = take(1).text();
            let click = take(0).text();
            db.set_link(&click, &link, None);
            db.set_tooltip(&click, &tip);
            V::Str(click)
        }
        134 => {
            let target = take(3).text();
            let link = take(1).text();
            let click = take(0).text();
            db.set_link(&click, &link, Some(&target));
            V::Str(click)
        }
        135 => {
            let target = take(5).text();
            let tip = take(3).text();
            let link = take(1).text();
            let click = take(0).text();
            db.set_link(&click, &link, Some(&target));
            db.set_tooltip(&click, &tip);
            V::Str(click)
        }
        136 => {
            let styles = take(4).list();
            let id = take(2).text();
            db.add_vertex(&id, None, None, Some(&styles), None)?;
            take(0)
        }
        137 | 138 => {
            let styles = take(4).list();
            let positions = if p == 137 {
                vec![take(2).text()]
            } else {
                take(2).list()
            };
            db.update_link(&positions, &styles)?;
            take(0)
        }
        139 | 140 => {
            let styles = take(8).list();
            let curve = take(6).text();
            let positions = if p == 139 {
                vec![take(2).text()]
            } else {
                take(2).list()
            };
            db.update_link_interpolate(&positions, &curve)?;
            db.update_link(&positions, &styles)?;
            take(0)
        }
        141 | 142 => {
            let curve = take(6).text();
            let positions = if p == 141 {
                vec![take(2).text()]
            } else {
                take(2).list()
            };
            db.update_link_interpolate(&positions, &curve)?;
            take(0)
        }
        143 | 145 => V::List(vec![take(0).text()]),
        144 | 146 => {
            let item = take(2).text();
            let mut l = take(0).list();
            l.push(item);
            V::List(l)
        }
        148 | 197 | 199 => {
            let a = take(0).text();
            V::Str(a + &take(1).text())
        }
        196 => take(0),
        200 => V::Dir("TB".into()),
        201 => V::Dir("BT".into()),
        202 => V::Dir("RL".into()),
        203 => V::Dir("LR".into()),
        204 => V::Dir("TD".into()),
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

fn doc_of(v: V) -> Vec<Item> {
    match v {
        V::Doc(d) => d,
        _ => Vec::new(),
    }
}

/// `src.replace(/}[^\S\n]*\n/g, "}\n")`, keeping the map to the source.
fn join_braces(c: &Cleaned) -> Cleaned {
    let text = &c.text;
    let mut out = Cleaned::default();
    let push = |out: &mut Cleaned, from: usize, to: usize| {
        out.text.push_str(&text[from..to]);
        out.origin.extend_from_slice(&c.origin[from..to]);
    };
    let mut copied = 0;
    let mut i = 0;
    while let Some(k) = text[i..].find('}') {
        let at = i + k;
        let ws_end = at
            + 1
            + text[at + 1..]
                .char_indices()
                .find(|&(_, ch)| ch == '\n' || !is_space(ch))
                .map_or(text.len() - at - 1, |(n, _)| n);
        if text[ws_end..].starts_with('\n') {
            push(&mut out, copied, at + 1);
            copied = ws_end;
            i = ws_end + 1;
        } else {
            i = at + 1;
        }
    }
    push(&mut out, copied, text.len());
    out.origin.push(c.at(usize::MAX));
    out
}

/// Parses an agentflow diagram. Problems are error diagnostics; the model is `None` when
/// there is one. Without `pre`, the source is preprocessed here and the preprocessor's
/// diagnostics come first.
pub fn parse(
    src: &str,
    pre: Option<&Preprocessed>,
    config: &AgentflowConfig,
) -> (Option<AgentflowModel>, Vec<Diagnostic>) {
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
            "An agentflow diagram starts with `agentflow-beta`.",
            Range::new(at, at),
        ));
        return (None, diagnostics);
    }
    // v12 parses `encodeEntities(withComments) + "\n"` (the source with its `%%` comments,
    // which the agentflow grammar reads), which the parser joins after closing braces.
    let mut cleaned = encode_entities(&clean_keeping_comments(src, pre));
    let end = cleaned.at(usize::MAX);
    cleaned.text.push('\n');
    cleaned.origin.pop();
    cleaned.origin.extend([end, end]);
    let cleaned = join_braces(&cleaned);
    let text = cleaned.text.as_str();
    let mut db = Db::new(config);
    let mut lexer = Lexer::new(text);
    let mut tokens: Vec<Token> = Vec::new();
    let result: Result<(), Stop<LexError, Fail>> = run(
        &TABLES,
        || {
            let (symbol, token) = lexer.next_token()?;
            tokens.push(token.clone());
            Ok((symbol, token))
        },
        |t: Token| V::Str(t.text),
        |p, rhs| action(&mut db, p, rhs),
    );
    if let Err(stop) = result {
        diagnostics.push(match stop {
            Stop::Lex(e) => {
                let c = text[e.at..].chars().next().unwrap_or(' ');
                Diagnostic::error(
                    "UNEXPECTED_CHARACTER",
                    format!("Unexpected character {c:?}."),
                    cleaned.range(e.at, e.at + c.len_utf8()),
                )
            }
            Stop::Unexpected { token, state } => {
                let t = &tokens[token.min(tokens.len().saturating_sub(1))];
                let expected = TABLES.expected(state);
                let found = if t.start >= text.len() {
                    "the end of the diagram".to_owned()
                } else {
                    format!("{:?}", &text[t.start..t.end])
                };
                Diagnostic::error(
                    "UNEXPECTED",
                    format!(
                        "Unexpected {found}; expected one of {}.",
                        expected.join(", ")
                    ),
                    cleaned.range(t.start, t.end),
                )
            }
            Stop::Action(Fail::Db(e)) => Diagnostic::error(e.code, e.message, Range::default()),
        });
        return (None, diagnostics);
    }
    let title = pre
        .front_matter
        .as_ref()
        .and_then(|fm| fm.title.clone())
        .unwrap_or_default();
    let mut model = db.into_model(title);
    // `setAccTitle` and `setAccDescription` sanitize.
    model.acc_title = sanitize(&model.acc_title)
        .trim_start_matches(is_space)
        .to_owned();
    model.acc_descr = drop_continuation_indents(&sanitize(&model.acc_descr));
    (Some(model), diagnostics)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(src: &str) -> AgentflowModel {
        let (m, d) = parse(src, None, &AgentflowConfig::default());
        assert!(d.is_empty(), "{d:?}");
        m.unwrap()
    }

    #[test]
    fn flows_nodes_and_edges() {
        let m = model(
            "agentflow-beta LR\n  flow main[\"Main\"]\n    a[\"Plan\"] --> b{\"Ok?\"}\n    b -->|yes| t@{ shape: tool }\n  end\n  connector gh[\"GitHub\"]\n  main --> gh\n",
        );
        assert_eq!(m.direction, "LR");
        let ids: Vec<&str> = m.data.nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids, ["main", "a", "b", "t", "gh"]);
        assert_eq!(m.data.nodes[0].shape, "flowGroup");
        assert_eq!(m.data.nodes[0].color_index, Some(7));
        assert_eq!(m.data.nodes[1].parent_id.as_deref(), Some("main"));
        assert_eq!(m.data.nodes[2].css_classes, "default af-kind-decision");
        assert_eq!(m.data.nodes[3].shape, "subroutine");
        assert_eq!(m.data.nodes[4].css_classes, "default af-kind-connector");
        assert_eq!(m.data.edges.len(), 3);
        assert_eq!(m.data.edges[1].label, "yes");
        assert_eq!(m.data.connectors.len(), 1);
    }

    #[test]
    fn removed_shapes_are_diagnostics() {
        let m = model("agentflow-beta\nA([stadium])\n");
        assert_eq!(m.data.nodes[0].shape, "roundedRect");
        assert_eq!(m.diagnostics[0].id, "SHAPE_REMOVED");
    }

    #[test]
    fn errors() {
        for src in [
            "agentflow-beta\nA[\n",
            "agentflow-beta\nA ==> B\n",
            "agentflow-beta\nA@{ shape: nope }\n",
            "agentflow-beta\nA-->B\nlinkStyle 3 color:red\n",
        ] {
            let (m, d) = parse(src, None, &AgentflowConfig::default());
            assert!(m.is_none() && !d.is_empty(), "{src}");
        }
    }
}
