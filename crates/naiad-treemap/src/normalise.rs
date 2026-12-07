// Ported from @mermaid-js/diagram-treemap 13.0.0-beta.5, `src/parser/normalise.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The model of a parse, resolved as v12's DB did: rows placed in the tree by their indents
//! (`buildHierarchy`), classes merged by name, and `TREEMAP_INVALID_VALUE` for values v12 read
//! as NaN or not as written.

use std::collections::HashMap;

use naiad_core::Severity;
use naiad_core::jsnum;

use crate::convert::is_plain_number;
use crate::model::{Class, Node, TreemapModel};
use crate::parser::Found;

/// A value v12 read as NaN, or not as written (`1_000`, `1,2,3`, `1.2.3`).
pub const TREEMAP_INVALID_VALUE: &str = "TREEMAP_INVALID_VALUE";

/// The most bytes of AST ids (name paths) a treemap may have (naiad's limit, `NODE_LIMIT`):
/// each id is written several times, and its length grows with the depth.
pub const MAX_PATH_BYTES: usize = 4_000_000;

/// A row as the parser read it.
#[derive(Debug, Clone)]
pub(crate) struct Row {
    pub leaf: bool,
    pub name: String,
    pub name_range: (usize, usize),
    /// The length of its indent.
    pub indent: usize,
    pub value: Option<f64>,
    pub value_text: String,
    pub value_range: (usize, usize),
    pub class_selector: Option<String>,
    /// The name is a markdown string.
    pub markdown: bool,
    /// The name to the value, or to the class when there is one.
    pub range: (usize, usize),
}

/// A `classDef` as the parser read it.
#[derive(Debug, Clone)]
pub(crate) struct ClassDefRow {
    pub name: String,
    pub ast_id: String,
    pub styles: Vec<String>,
    pub text_styles: Vec<String>,
}

/// What the parser collected.
pub(crate) struct Parts {
    pub rows: Vec<Row>,
    pub class_defs: Vec<ClassDefRow>,
    pub title: String,
    pub title_ast: Option<String>,
    pub acc_title: String,
    pub acc_descr: String,
    pub front_matter_title: Option<String>,
}

/// `%`, `/` and `@` percent-encoded, so a name path reads back one way.
fn escape_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        match c {
            '%' => out.push_str("%25"),
            '/' => out.push_str("%2F"),
            '@' => out.push_str("%40"),
            _ => out.push(c),
        }
    }
    out
}

/// Places the rows in the tree (v12 `buildHierarchy`): a section holds the rows after it up
/// to the first one indented no more than it. Returns the top rows.
fn build_tree(rows: &[Row], found: &mut Vec<Found>) -> Vec<Node> {
    // Each node as a flat entry with its parent, then assembled bottom-up.
    let mut flat: Vec<(Option<usize>, Node)> = Vec::with_capacity(rows.len());
    let mut stack: Vec<(usize, usize, String)> = Vec::new(); // (flat index, indent, path)
    let mut paths: HashMap<String, usize> = HashMap::new();
    let mut path_bytes = 0usize;
    for row in rows {
        while stack.last().is_some_and(|s| s.1 >= row.indent) {
            stack.pop();
        }
        let parent = stack.last();
        let path = match parent {
            Some(p) => format!("{}/{}", p.2, escape_name(&row.name)),
            None => escape_name(&row.name),
        };
        let n = paths.entry(path.clone()).or_insert(0);
        *n += 1;
        let ast_id = if *n == 1 {
            format!("node:{path}")
        } else {
            format!("node:{path}@{n}")
        };
        path_bytes += ast_id.len();
        if path_bytes > MAX_PATH_BYTES {
            found.push((
                "NODE_LIMIT",
                Severity::Error,
                format!(
                    "The rows are nested too deep or named too long: their name paths come to \
                     more than {MAX_PATH_BYTES} bytes."
                ),
                row.name_range,
            ));
            break;
        }
        let node = Node {
            leaf: row.leaf,
            name: row.name.clone(),
            depth: stack.len(),
            children: Vec::new(),
            ast_id,
            value: if row.leaf { row.value } else { None },
            class_selector: row.class_selector.clone(),
            markdown: row.markdown,
        };
        let parent_index = parent.map(|p| p.0);
        flat.push((parent_index, node));
        if !row.leaf {
            stack.push((flat.len() - 1, row.indent, path));
        }
    }
    // Children come after their parents: attach from the last to the first.
    let mut children: Vec<Vec<Node>> = vec![Vec::new(); flat.len()];
    let mut roots = Vec::new();
    for i in (0..flat.len()).rev() {
        let (parent, mut node) = std::mem::replace(
            &mut flat[i],
            (
                None,
                Node {
                    leaf: false,
                    name: String::new(),
                    depth: 0,
                    children: Vec::new(),
                    ast_id: String::new(),
                    value: None,
                    class_selector: None,
                    markdown: false,
                },
            ),
        );
        let mut own = std::mem::take(&mut children[i]);
        own.reverse();
        node.children = own;
        match parent {
            Some(p) => children[p].push(node),
            None => roots.push(node),
        }
    }
    roots.reverse();
    roots
}

/// v12's class map: every `classDef` in source order, a repeat appending to the first.
fn classes(defs: Vec<ClassDefRow>) -> Vec<Class> {
    let mut out: Vec<Class> = Vec::new();
    let mut by_name: HashMap<String, usize> = HashMap::new();
    for d in defs {
        let k = *by_name.entry(d.name.clone()).or_insert_with(|| {
            out.push(Class {
                name: d.name.clone(),
                styles: Vec::new(),
                text_styles: Vec::new(),
                ast_id: d.ast_id.clone(),
            });
            out.len() - 1
        });
        out[k].styles.extend(d.styles);
        out[k].text_styles.extend(d.text_styles);
    }
    out
}

fn show(n: f64) -> String {
    if n.is_nan() {
        "not a number".into()
    } else {
        jsnum::to_string(n)
    }
}

/// One warning per parse, at the first value that is not a plain number.
fn invalid_values(rows: &[Row], found: &mut Vec<Found>) {
    let bad: Vec<&Row> = rows
        .iter()
        .filter(|r| r.leaf && !is_plain_number(&r.value_text))
        .collect();
    let Some(first) = bad.first() else {
        return;
    };
    let mut listed: Vec<String> = bad
        .iter()
        .take(5)
        .map(|r| {
            format!(
                "`{}` (read as {})",
                r.value_text,
                show(r.value.unwrap_or(f64::NAN))
            )
        })
        .collect();
    if bad.len() > 5 {
        listed.push(format!("{} more", bad.len() - 5));
    }
    found.push((
        TREEMAP_INVALID_VALUE,
        Severity::Warning,
        format!(
            "Some values are not plain numbers: {}. Write digits, with `.` before the decimals \
             and `,` only between groups of three; a value that is not a number takes no area.",
            listed.join(", ")
        ),
        first.value_range,
    ));
}

/// The model of a parse.
pub(crate) fn normalise(parts: Parts, found: &mut Vec<Found>) -> TreemapModel {
    let roots = build_tree(&parts.rows, found);
    invalid_values(&parts.rows, found);
    let (title, title_ast_id) = if !parts.title.is_empty() {
        (Some(parts.title), parts.title_ast)
    } else {
        (parts.front_matter_title.filter(|t| !t.is_empty()), None)
    };
    let mut model = TreemapModel {
        roots,
        classes: classes(parts.class_defs),
        class_index: HashMap::new(),
        title,
        title_ast_id,
        acc_title: parts.acc_title,
        acc_descr: parts.acc_descr,
    };
    model.index_classes();
    model
}
