// Ported from mermaid 12.3.0, `src/diagrams/flowchart/parser/flow.jison` (its grammar
// actions), `src/diagrams/flowchart/parser/flowParser.ts` and
// `src/diagrams/swimlanes/detector.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The swimlane parser: v12's flowchart grammar (its jison tables, `tables.rs`) driven by
//! [`naiad_core::v12::jison`], with the grammar's actions calling the flowchart DB as v12's
//! do. Like jison it stops at the first error.

use naiad_core::preprocess::{Preprocessed, diagram_start, is_space, js_trim, preprocess};
use naiad_core::v12::jison::{Stop, Tables, parse as run};
use naiad_core::v12::{Cleaned, clean, drop_continuation_indents, encode_entities};
use naiad_core::{Diagnostic, Range};

use crate::config::SwimlaneConfig;
use crate::db::{Db, DbError, Item, LinkData, TextObj, sanitize};
use crate::lexer::{LexError, Lexer, Token};
use crate::model::{LabelType, SwimlaneModel};
use crate::tables;

const TABLES: Tables = Tables {
    symbols: tables::SYMBOLS,
    productions: tables::PRODUCTIONS,
    table: tables::TABLE,
    defaults: tables::DEFAULTS,
};

/// Whether `src` is a swimlane diagram, as v12's detector sees it
/// (`/^\s*swimlane-beta\b/`).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    let rest = &src[diagram_start(src, pre)..];
    rest.strip_prefix("swimlane-beta")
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

/// `destructStartLink`.
fn destruct_start(s: &str) -> (String, String) {
    let s = js_trim(s);
    let (kind, rest) = match s.chars().next() {
        Some('<') => ("arrow_point", &s[1..]),
        Some('x') => ("arrow_cross", &s[1..]),
        Some('o') => ("arrow_circle", &s[1..]),
        _ => ("arrow_open", s),
    };
    let mut stroke = "normal";
    if rest.contains('=') {
        stroke = "thick";
    }
    if rest.contains('.') {
        stroke = "dotted";
    }
    (kind.to_owned(), stroke.to_owned())
}

/// `destructEndLink`.
fn destruct_end(s: &str) -> (String, String, f64) {
    let s = js_trim(s);
    let last = s.chars().last();
    let mut line = match last {
        Some(c) => &s[..s.len() - c.len_utf8()],
        None => s,
    };
    let mut kind = "arrow_open".to_owned();
    let double = |kind: &str, line: &mut &str, opener: char| {
        if s.starts_with(opener) {
            *line = &line[opener.len_utf8().min(line.len())..];
            format!("double_{kind}")
        } else {
            kind.to_owned()
        }
    };
    match last {
        Some('x') => kind = double("arrow_cross", &mut line, 'x'),
        Some('>') => kind = double("arrow_point", &mut line, '<'),
        Some('o') => kind = double("arrow_circle", &mut line, 'o'),
        _ => {}
    }
    let mut stroke = "normal";
    let mut length = line.encode_utf16().count() as f64 - 1.0;
    if line.starts_with('=') {
        stroke = "thick";
    }
    if line.starts_with('~') {
        stroke = "invisible";
    }
    let dots = line.matches('.').count();
    if dots > 0 {
        stroke = "dotted";
        length = dots as f64;
    }
    (kind, stroke.to_owned(), length)
}

/// `destructLink`.
fn destruct_link(end: &str, start: Option<&str>) -> LinkData {
    let (kind, stroke, length) = destruct_end(end);
    let Some(start) = start else {
        return LinkData {
            kind,
            stroke,
            length: Some(length),
            ..LinkData::default()
        };
    };
    let (mut skind, sstroke) = destruct_start(start);
    let invalid = LinkData {
        kind: "INVALID".into(),
        stroke: "INVALID".into(),
        ..LinkData::default()
    };
    if sstroke != stroke {
        return invalid;
    }
    if skind == "arrow_open" {
        skind = kind;
    } else {
        if skind != kind {
            return invalid;
        }
        skind = format!("double_{skind}");
    }
    if skind == "double_arrow" {
        skind = "double_arrow_point".into();
    }
    LinkData {
        kind: skind,
        stroke: sstroke,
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
        4 | 185 => take(0),
        11 => {
            db.set_direction("TB");
            V::Str("TB".into())
        }
        12 => {
            let d = take(1).text();
            db.set_direction(&d);
            V::Str(d)
        }
        27 => match take(0) {
            V::Stmt { nodes, .. } => V::List(nodes),
            _ => V::List(Vec::new()),
        },
        28..=32 => V::List(Vec::new()),
        33 => {
            let id = take(2).text_obj();
            let title = take(4).text_obj();
            let doc = doc_of(take(7));
            V::Str(db.add_sub_graph(id.as_ref(), &doc, title.as_ref(), false)?)
        }
        34 => {
            let id = take(2).text_obj();
            let doc = doc_of(take(4));
            V::Str(db.add_sub_graph(id.as_ref(), &doc, id.as_ref(), true)?)
        }
        35 => {
            let doc = doc_of(take(2));
            V::Str(db.add_sub_graph(None, &doc, None, false)?)
        }
        37 => {
            let t = js_trim(&take(1).text()).to_owned();
            db.set_acc_title(&t);
            V::Str(t)
        }
        38 => {
            let t = js_trim(&take(1).text()).to_owned();
            db.set_acc_descr(&t);
            V::Str(t)
        }
        39 => {
            let t = js_trim(&take(0).text()).to_owned();
            db.set_acc_descr(&t);
            V::Str(t)
        }
        43 => {
            let a = take(0).text();
            V::Str(a + &take(1).text())
        }
        44 => V::Str(take(0).text()),
        45 | 46 => {
            let data = take(3).text();
            let node = take(2).list();
            let link = take(1).link();
            let stmt = take(0);
            if let Some(last) = node.last() {
                db.add_vertex(last, None, None, None, None, Some(&data))?;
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
        47 | 48 => {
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
        49 | 52 => {
            let node = take(0).list();
            V::Stmt {
                stmt: node.clone(),
                nodes: node,
            }
        }
        50 | 51 => {
            let data = take(1).text();
            let node = take(0).list();
            if let Some(last) = node.last() {
                db.add_vertex(last, None, None, None, None, Some(&data))?;
            }
            V::Stmt {
                stmt: node.clone(),
                nodes: node,
            }
        }
        53 => V::List(vec![take(0).text()]),
        54 => {
            let v = take(5).text();
            let data = take(1).text();
            let mut node = take(0).list();
            if let Some(last) = node.last() {
                db.add_vertex(last, None, None, None, None, Some(&data))?;
            }
            node.push(v);
            V::List(node)
        }
        55 => {
            let v = take(4).text();
            let mut node = take(0).list();
            node.push(v);
            V::List(node)
        }
        56 => take(0),
        57 => {
            let class = take(2).text();
            let v = take(0).text();
            db.set_class(&v, &class);
            V::Str(v)
        }
        58..=63 | 65..=73 => {
            let (shape, t) = match p {
                58 => ("square", 2),
                59 => ("doublecircle", 2),
                60 => ("circle", 3),
                61 => ("ellipse", 2),
                62 => ("stadium", 2),
                63 => ("subroutine", 2),
                65 => ("cylinder", 2),
                66 => ("round", 2),
                67 => ("diamond", 2),
                68 => ("hexagon", 3),
                69 => ("odd", 2),
                70 => ("trapezoid", 2),
                71 => ("inv_trapezoid", 2),
                72 => ("lean_right", 2),
                _ => ("lean_left", 2),
            };
            let label = take(t).text_obj();
            let id = take(0).text();
            db.add_vertex(&id, label.as_ref(), Some(shape), None, None, None)?;
            V::Str(id)
        }
        64 => {
            // `NODE_STRING[field]` is a symbol the lexer never returns: unreachable.
            let label = take(6).text_obj();
            let id = take(0).text();
            db.add_vertex(&id, label.as_ref(), Some("rect"), None, None, None)?;
            V::Str(id)
        }
        74 => {
            let id = take(0).text();
            db.add_vertex(&id, None, None, None, None, None)?;
            V::Str(id)
        }
        75 | 77 => {
            let t = take(1).text_obj();
            let mut l = take(0).link();
            l.text = t;
            V::Link(l)
        }
        76 => {
            let t = take(1);
            let mut l = take(0).link();
            l.text = t.text_obj();
            V::Link(l)
        }
        78 => take(0),
        79 => {
            let end = take(2).text();
            let t = take(1).text_obj();
            let start = take(0).text();
            let mut l = destruct_link(&end, Some(&start));
            l.text = t;
            V::Link(l)
        }
        80 => {
            let end = take(3).text();
            let t = take(2).text_obj();
            let start = take(1).text();
            let id = take(0).text();
            let mut l = destruct_link(&end, Some(&start));
            l.text = t;
            l.id = Some(id);
            V::Link(l)
        }
        81 | 88 | 103 | 105 => text(take(0).text(), LabelType::Text),
        82 | 89 | 104 => {
            let b = take(1);
            extend(take(0), b)
        }
        83 | 90 => text(take(0).text(), LabelType::String),
        84 | 91 | 106 => text(take(0).text(), LabelType::Markdown),
        85 => V::Link(destruct_link(&take(0).text(), None)),
        86 => {
            let end = take(1).text();
            let mut l = destruct_link(&end, None);
            l.id = Some(take(0).text());
            V::Link(l)
        }
        87 => take(1),
        107 => {
            let styles = take(4).list();
            let ids = take(2).text();
            db.add_class(&ids, &styles);
            take(0)
        }
        108 => {
            let class = take(4).text();
            let ids = take(2).text();
            db.set_class(&ids, &class);
            take(0)
        }
        109 | 117 => {
            let click = take(0).text();
            db.set_click_event(&click);
            V::Str(click)
        }
        110 | 118 => {
            let tip = take(3).text();
            let click = take(0).text();
            db.set_click_event(&click);
            db.set_tooltip(&click, &tip);
            V::Str(click)
        }
        111 => {
            let click = take(0).text();
            db.set_click_event(&click);
            V::Str(click)
        }
        112 => {
            let tip = take(4).text();
            let click = take(0).text();
            db.set_click_event(&click);
            db.set_tooltip(&click, &tip);
            V::Str(click)
        }
        113 => {
            let link = take(2).text();
            let click = take(0).text();
            db.set_link(&click, &link, None);
            V::Str(click)
        }
        114 => {
            let tip = take(4).text();
            let link = take(2).text();
            let click = take(0).text();
            db.set_link(&click, &link, None);
            db.set_tooltip(&click, &tip);
            V::Str(click)
        }
        115 => {
            let target = take(4).text();
            let link = take(2).text();
            let click = take(0).text();
            db.set_link(&click, &link, Some(&target));
            V::Str(click)
        }
        116 => {
            let target = take(6).text();
            let tip = take(4).text();
            let link = take(2).text();
            let click = take(0).text();
            db.set_link(&click, &link, Some(&target));
            db.set_tooltip(&click, &tip);
            V::Str(click)
        }
        119 => {
            let link = take(1).text();
            let click = take(0).text();
            db.set_link(&click, &link, None);
            V::Str(click)
        }
        120 => {
            let tip = take(3).text();
            let link = take(1).text();
            let click = take(0).text();
            db.set_link(&click, &link, None);
            db.set_tooltip(&click, &tip);
            V::Str(click)
        }
        121 => {
            let target = take(3).text();
            let link = take(1).text();
            let click = take(0).text();
            db.set_link(&click, &link, Some(&target));
            V::Str(click)
        }
        122 => {
            let target = take(5).text();
            let tip = take(3).text();
            let link = take(1).text();
            let click = take(0).text();
            db.set_link(&click, &link, Some(&target));
            db.set_tooltip(&click, &tip);
            V::Str(click)
        }
        123 => {
            let styles = take(4).list();
            let id = take(2).text();
            db.add_vertex(&id, None, None, Some(&styles), None, None)?;
            take(0)
        }
        124 | 125 => {
            let styles = take(4).list();
            let positions = if p == 124 {
                vec![take(2).text()]
            } else {
                take(2).list()
            };
            db.update_link(&positions, &styles)?;
            take(0)
        }
        126 | 127 => {
            let styles = take(8).list();
            let curve = take(6).text();
            let positions = if p == 126 {
                vec![take(2).text()]
            } else {
                take(2).list()
            };
            db.update_link_interpolate(&positions, &curve)?;
            db.update_link(&positions, &styles)?;
            take(0)
        }
        128 | 129 => {
            let curve = take(6).text();
            let positions = if p == 128 {
                vec![take(2).text()]
            } else {
                take(2).list()
            };
            db.update_link_interpolate(&positions, &curve)?;
            take(0)
        }
        130 | 132 => V::List(vec![take(0).text()]),
        131 | 133 => {
            let item = take(2).text();
            let mut l = take(0).list();
            l.push(item);
            V::List(l)
        }
        135 | 184 | 186 => {
            let a = take(0).text();
            V::Str(a + &take(1).text())
        }
        183 => take(0),
        187 => V::Dir("TB".into()),
        188 => V::Dir("BT".into()),
        189 => V::Dir("RL".into()),
        190 => V::Dir("LR".into()),
        191 => V::Dir("TD".into()),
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

/// `src.replace(/}\s*\n/g, "}\n")`, keeping the map to the source.
fn join_braces(c: &Cleaned) -> Cleaned {
    let text = &c.text;
    let mut out = Cleaned::default();
    let mut i = 0;
    let push = |out: &mut Cleaned, from: usize, to: usize| {
        out.text.push_str(&text[from..to]);
        out.origin.extend_from_slice(&c.origin[from..to]);
    };
    let mut copied = 0;
    while let Some(k) = text[i..].find('}') {
        let at = i + k;
        let ws_end = at
            + 1
            + text[at + 1..]
                .char_indices()
                .find(|&(_, ch)| !is_space(ch))
                .map_or(text.len() - at - 1, |(n, _)| n);
        match text[at + 1..ws_end].rfind('\n') {
            Some(nl) => {
                let nl = at + 1 + nl;
                push(&mut out, copied, at + 1);
                copied = nl;
                i = nl + 1;
            }
            None => i = at + 1,
        }
    }
    push(&mut out, copied, text.len());
    out.origin.push(c.at(usize::MAX));
    out
}

/// Parses a swimlane diagram. Problems are error diagnostics; the model is `None` when there
/// is one. Without `pre`, the source is preprocessed here and the preprocessor's diagnostics
/// come first.
pub fn parse(
    src: &str,
    pre: Option<&Preprocessed>,
    config: &SwimlaneConfig,
) -> (Option<SwimlaneModel>, Vec<Diagnostic>) {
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
            "A swimlane diagram starts with `swimlane-beta`.",
            Range::new(at, at),
        ));
        return (None, diagnostics);
    }
    // v12 parses `encodeEntities(cleaned) + "\n"`, which the flowchart parser joins after
    // closing braces.
    let mut cleaned = encode_entities(&clean(src, pre));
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

    fn model(src: &str) -> SwimlaneModel {
        let (m, d) = parse(src, None, &SwimlaneConfig::default());
        assert!(d.is_empty(), "{d:?}");
        m.unwrap()
    }

    #[test]
    fn lanes_nodes_and_edges() {
        let m = model(
            "swimlane-beta LR\n  subgraph Customer\n    A[Order] --> B(Pay)\n  end\n  subgraph Shop\n    C{Stock?} -->|yes| D[Ship]\n  end\n  B --> C\n",
        );
        assert_eq!(m.direction, "LR");
        let ids: Vec<&str> = m.data.nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids, ["Shop", "Customer", "A", "B", "C", "D"]);
        assert_eq!(m.data.nodes[2].parent_id.as_deref(), Some("Customer"));
        assert_eq!(m.data.nodes[4].shape, "diamond");
        assert_eq!(m.data.edges.len(), 3);
        assert_eq!(m.data.edges[1].label, "yes");
        assert_eq!(m.data.edges[2].id, "L_B_C_0");
    }

    #[test]
    fn errors() {
        for src in [
            "swimlane-beta\nA[\n",
            "swimlane-beta\nsubgraph\nA\nend\n",
            "swimlane-beta\nA@{ shape: nope }\n",
            "swimlane-beta\nA-->B\nlinkStyle 3 color:red\n",
        ] {
            let (m, d) = parse(src, None, &SwimlaneConfig::default());
            assert!(m.is_none() && !d.is_empty(), "{src}");
        }
    }
}
