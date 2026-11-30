// Ported from @mermaid-js/diagram-treeview 13.0.0-alpha.1, `src/ascii.ts`,
// `src/ascii/draw.ts`, `src/ascii/names.ts`, `src/ascii/warnings.ts` and
// `src/parser/written.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The tree as text, `tree(1)` style from the first real row, with no `/` row. A node at the
//! top is a line of its own at column 0; a node under it hangs from its parent's column by
//! `├── ` (`└── ` for the last child), each ancestor below the top adding `│   ` while it has
//! siblings still to come, else four blanks. Directories keep their `/`. The descriptions sit
//! in one column, two cells past the longest line; a highlighted row is marked in a one-cell
//! gutter. `roomy` puts a line between rows that carries on the connectors. A name is written
//! bare, or in quotes, so that the drawing parses back to the same tree.

use std::collections::HashMap;

use naiad_core::ascii::{AsciiOptions, Charset, cell_width};
use naiad_core::preprocess::js_trim;
use naiad_core::{Diagnostic, Range};

use crate::config::TreeViewConfig;
use crate::convert::written_name;
use crate::icons::resolve_icon;
use crate::model::{TreeNode, TreeViewModel, highlighted};
use crate::parser::parse;

struct Glyphs {
    tee: &'static str,
    last: &'static str,
    bar: &'static str,
    blank: &'static str,
    mark: &'static str,
}

const UNICODE: Glyphs = Glyphs {
    tee: "├── ",
    last: "└── ",
    bar: "│   ",
    blank: "    ",
    mark: "▶",
};

const ASCII: Glyphs = Glyphs {
    tee: "|-- ",
    last: "`-- ",
    bar: "|   ",
    blank: "    ",
    mark: ">",
};

/// Cells between the longest line and the description column.
const DESCRIPTION_GAP: usize = 2;

/// Line breaks, tabs and other controls are one blank each.
fn plain(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_control() || c == '\u{2028}' || c == '\u{2029}' {
                ' '
            } else {
                c
            }
        })
        .collect()
}

/// Whether `w`, on a line of its own under the header (`top`) or after a branch, reads back
/// as a node named `name`.
fn reads_back(w: &str, name: &str, directory: bool, top: bool) -> bool {
    let (text, nodes) = if top {
        (format!("treeView-beta\n{w}\n└── x\n"), 2)
    } else {
        (format!("treeView-beta\n├── {w}\n"), 1)
    };
    let (model, diagnostics) = parse(&text, None);
    if !diagnostics.is_empty() || model.nodes.len() != nodes {
        return false;
    }
    let n = &model.nodes[0];
    n.name == name
        && n.directory == directory
        && n.depth == 0
        && n.children.len() == usize::from(top)
        && n.icon.is_none()
        && n.css_class.is_none()
        && n.description.is_none()
}

/// Whether the bare form `w` surely reads back on any line without asking the parser.
fn plainly_bare(w: &str) -> bool {
    if w.is_empty() {
        return false;
    }
    let space = |c: char| naiad_core::preprocess::is_space(c);
    if w.starts_with(space) || w.ends_with(space) || w.chars().any(|c| space(c) && c != ' ') {
        return false;
    }
    let prefix = |p: &str| w.get(..p.len()).is_some_and(|h| h.eq_ignore_ascii_case(p));
    if prefix("title") || prefix("acc") || prefix("treeView") {
        return false;
    }
    !(w.contains(":::")
        || w.contains("icon(")
        || w.contains([
            '"', '\'', '#', '%', '&', '<', '─', '━', '│', '┃', '└', '┗', '├', '┣',
        ]))
}

/// `name` written bare (`quote` empty) or in `quote`, if that form reads back.
fn name_form(name: &str, directory: bool, quote: &str, top: bool) -> Option<String> {
    if !quote.is_empty() && name.contains(quote) {
        return None;
    }
    let bare = written_name(name, directory);
    if quote.is_empty() && plainly_bare(&bare) {
        return Some(bare);
    }
    let w = format!("{quote}{bare}{quote}");
    reads_back(&w, name, directory, top).then_some(w)
}

/// `node`'s name as the drawing writes it; `seen` keeps what the parser decided, by line kind
/// and name.
/// Entity codes are decoded first (D563), as the SVG draws them, and the form is chosen for
/// the decoded name.
fn written(node: &TreeNode, seen: &mut HashMap<(bool, String), String>) -> String {
    let name = naiad_core::text::decode_entities(&node.name);
    let bare = written_name(&name, node.directory);
    let shown = plain(&bare);
    if shown != bare {
        return shown;
    }
    let top = node.depth == 0;
    if let Some(w) = seen.get(&(top, bare.clone())) {
        return w.clone();
    }
    let w = ["", "\"", "'"]
        .iter()
        .find_map(|q| name_form(&name, node.directory, q, top))
        .unwrap_or_else(|| bare.clone());
    seen.insert((top, bare), w.clone());
    w
}

/// One line of the drawing: its node, its text, and the connector line above it.
struct TreeLine {
    node: usize,
    text: String,
    above: String,
}

/// The lines in preorder, each with its prefix.
fn tree_lines(model: &TreeViewModel, g: &Glyphs) -> Vec<TreeLine> {
    let mut out = Vec::new();
    let mut seen = HashMap::new();
    let mut todo: Vec<(usize, String, String, String)> = model
        .roots
        .iter()
        .rev()
        .map(|&r| (r, String::new(), String::new(), String::new()))
        .collect();
    let stem = g.bar.trim_end();
    while let Some((k, own, under, above)) = todo.pop() {
        let node = &model.nodes[k];
        out.push(TreeLine {
            node: k,
            text: own + &written(node, &mut seen),
            above,
        });
        let n = node.children.len();
        for (i, &c) in node.children.iter().enumerate().rev() {
            let last = i == n - 1;
            todo.push((
                c,
                format!("{under}{}", if last { g.last } else { g.tee }),
                format!("{under}{}", if last { g.blank } else { g.bar }),
                format!("{under}{stem}"),
            ));
        }
    }
    out
}

fn trim_spaces(line: &str) -> &str {
    line.trim_end_matches(' ')
}

/// The tree as text, and the warnings for what it drops.
pub fn ascii(
    model: &TreeViewModel,
    config: &TreeViewConfig,
    options: &AsciiOptions,
) -> (String, Vec<Diagnostic>) {
    let g = match options.charset {
        Charset::Unicode => &UNICODE,
        Charset::Ascii => &ASCII,
    };
    let rows = tree_lines(model, g);
    let marked = rows.iter().any(|r| highlighted(&model.nodes[r.node]));
    let gutter = |node: Option<usize>| -> &str {
        if !marked {
            ""
        } else if node.is_some_and(|k| highlighted(&model.nodes[k])) {
            g.mark
        } else {
            " "
        }
    };
    let widths: Vec<usize> = rows.iter().map(|r| cell_width(&r.text)).collect();
    let column = widths.iter().copied().max().unwrap_or(0) + DESCRIPTION_GAP;
    let lines: Vec<String> = rows
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let above = if options.roomy && i > 0 {
                format!("{}\n", trim_spaces(&format!("{}{}", gutter(None), r.above)))
            } else {
                String::new()
            };
            let tail = match &model.nodes[r.node].description {
                None => String::new(),
                Some(d) => format!(
                    "{}{}",
                    " ".repeat(column - widths[i]),
                    plain(&naiad_core::text::decode_entities(d))
                ),
            };
            let line = format!("{}{}{tail}", gutter(Some(r.node)), r.text);
            format!("{above}{}", trim_spaces(&line))
        })
        .collect();
    (lines.join("\n"), warnings(model, config))
}

/// The warnings for one drawing: icons, classes other than `highlight`, and the
/// accessibility statements.
fn warnings(model: &TreeViewModel, config: &TreeViewConfig) -> Vec<Diagnostic> {
    let options = config.options(None);
    let icons = model
        .nodes
        .iter()
        .any(|n| resolve_icon(&n.name, n.directory, n.icon.as_deref(), &options).is_some());
    let styles = model
        .nodes
        .iter()
        .any(|n| n.css_class.is_some() && !highlighted(n));
    let acc = model.acc_statements
        || !js_trim(&model.acc_title).is_empty()
        || !js_trim(&model.acc_descr).is_empty();
    [
        (icons, "icons (names kept)"),
        (styles, "classes other than highlight (:::name)"),
        (acc, "accTitle and accDescr"),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .map(|(_, what)| {
        Diagnostic::warning(
            "ASCII_DROPPED",
            format!("Text output has no {what}; dropped."),
            Range::default(),
        )
    })
    .collect()
}
