// Draws what mermaid 12.3.0's `src/diagrams/treeView/renderer.ts` draws, with the presentation
// of `src/diagrams/treeView/styles.ts` and the icons of `icons.ts` (and `unknownIcon` from
// `src/rendering-util/icons.ts`), in Mermaid 13's SVG style (`@mermaid-js/core` 13.0.0-alpha.2
// root, theme aliases and typed writer).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a tree view. Mermaid 13 has no tree view yet, so this output
//! is naiad's own: the geometry is Mermaid 12's, the look is Mermaid 13's.

use naiad_core::svg::{Root, SvgWriter, Value, open_root};
use naiad_core::theme::Theme;
use naiad_core::v12::display_entities;

use crate::config::TreeViewConfig;
use crate::layout::{FONT_SIZE, ICON_PREFIX, ICON_SIZE, TreeViewLayout};
use crate::model::TreeViewModel;

fn s(v: impl Into<String>) -> Option<Value> {
    Some(Value::Str(v.into()))
}

fn n(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

/// The folder icon's path (`icons.ts`, a 24 by 24 box).
const FOLDER: &str = "M10.59 4.59A2 2 0 0 0 9.17 4H4a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h16a2 2 0 0 0 \
                      2-2V8a2 2 0 0 0-2-2h-7.17z";
/// The file icon's path (`icons.ts`, a 24 by 24 box).
const FILE: &str = "M6 2a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8.83a2 2 0 0 \
                    0-.59-1.42l-4.82-4.82A2 2 0 0 0 13.17 2H6Zm7.5 1.9l4.6 4.6h-3.6a1 1 0 0 \
                    1-1-1V3.9Z";

/// The colours v12's styles take from `themeVariables.treeView`, as CSS variables with naiad's
/// theme as the fallback (v12's labels and lines are black in every theme).
struct Paint {
    label: String,
    line: String,
    icon: String,
    description: String,
    highlight_fill: String,
    highlight_stroke: String,
}

impl Paint {
    fn new(theme: &Theme) -> Self {
        let var = |name: &str, fallback: &str| format!("var(--mermaid-treeView-{name},{fallback})");
        Self {
            label: var("labelColor", &theme.color("textColor")),
            line: var("lineColor", &theme.color("lineColor")),
            icon: var("iconColor", "#546e7a"),
            description: var("descriptionColor", "#6a9955"),
            highlight_fill: var("highlightBg", "rgba(255, 193, 7, 0.15)"),
            highlight_stroke: var("highlightStroke", "#ffc107"),
        }
    }
}

/// An icon at [`ICON_SIZE`]: the built-in folder and file, else v12's unknown icon (naiad has
/// no icon packs, and v12 draws the same for an icon of a pack it has not registered).
fn icon(w: &mut SvgWriter, name: &str, p: &Paint) {
    let path = match name
        .strip_prefix(ICON_PREFIX)
        .and_then(|r| r.strip_prefix(':'))
    {
        Some("folder") => Some((FOLDER, false)),
        Some("file") => Some((FILE, true)),
        _ => None,
    };
    let view_box = if path.is_some() {
        "0 0 24 24"
    } else {
        "0 0 80 80"
    };
    w.open(
        "svg",
        &[
            ("width", n(ICON_SIZE)),
            ("height", n(ICON_SIZE)),
            ("viewBox", s(view_box)),
        ],
    );
    match path {
        Some((d, evenodd)) => w.leaf(
            "path",
            &[
                ("fill", s(&p.icon)),
                ("fill-rule", evenodd.then(|| Value::Str("evenodd".into()))),
                ("d", s(d)),
                ("clip-rule", evenodd.then(|| Value::Str("evenodd".into()))),
            ],
        ),
        None => {
            w.open("g", &[]);
            w.leaf(
                "rect",
                &[
                    ("width", n(80.0)),
                    ("height", n(80.0)),
                    ("fill", s("#087ebf")),
                ],
            );
            w.open(
                "text",
                &[
                    ("transform", s("translate(21.16 64.67)")),
                    ("fill", s("#fff")),
                    ("font-family", s("ArialMT, Arial")),
                    ("font-size", n(67.75)),
                ],
            );
            w.text("?");
            w.close();
            w.close();
        }
    }
    w.close();
}

fn text(
    w: &mut SvgWriter,
    class: &str,
    x: f64,
    y: f64,
    extra: &[(&'static str, Option<Value>)],
    body: &str,
) {
    let mut attrs = vec![
        ("dominant-baseline", s("middle")),
        ("class", s(class)),
        ("x", n(x)),
        ("y", n(y)),
        ("font-size", n(FONT_SIZE)),
        ("xml:space", s("preserve")),
    ];
    attrs.extend_from_slice(extra);
    w.open("text", &attrs);
    w.text(&display_entities(body));
    w.close();
}

/// Writes the tree view as an SVG document.
pub fn render_tree_view(
    model: &TreeViewModel,
    layout: &TreeViewLayout,
    config: &TreeViewConfig,
    theme: &Theme,
    id: &str,
) -> String {
    // Every theme variable is referenced before the root writes their declarations.
    let p = Paint::new(theme);
    let font = theme.font();
    let mut w = SvgWriter::new();
    let lt = config.line_thickness;
    open_root(
        &mut w,
        &Root {
            class: "mermaid-treeView",
            roledescription: "treeView",
            view_box: [-lt / 2.0, 0.0, layout.width, layout.height],
            use_max_width: config.use_max_width,
            id,
            title: &model.acc_title,
            desc: &model.acc_descr,
            theme,
            font_family: &font,
            font_size: None,
        },
    );
    w.open("g", &[("class", s("tree-view"))]);
    // v12 appends each node's horizontal line after its row and a directory's vertical line
    // after its last child; the layout keeps them in that order, one horizontal line per row.
    let mut lines = layout.lines.iter();
    let mut line = |w: &mut SvgWriter| {
        if let Some(l) = lines.next() {
            w.leaf(
                "line",
                &[
                    ("x1", n(l.x1)),
                    ("y1", n(l.y1)),
                    ("x2", n(l.x2)),
                    ("y2", n(l.y2)),
                    ("stroke-width", n(lt)),
                    ("class", s("treeView-node-line")),
                    ("stroke", s(&p.line)),
                ],
            );
        }
    };
    // Before each row come the vertical lines of the directories that ended.
    let mut open: Vec<usize> = Vec::new(); // the depths of the open directories with children
    for row in &layout.rows {
        let node = &model.nodes[row.node];
        while open.last().is_some_and(|&d| d >= node.depth) {
            open.pop();
            line(&mut w);
        }
        w.open("g", &[]);
        if let Some([x, y, width, height]) = row.highlight {
            w.leaf(
                "rect",
                &[
                    ("x", n(x)),
                    ("y", n(y)),
                    ("width", n(width)),
                    ("height", n(height)),
                    ("rx", n(3.0)),
                    ("class", s("treeView-highlight-bg")),
                    ("fill", s(&p.highlight_fill)),
                    ("stroke", s(&p.highlight_stroke)),
                    ("stroke-width", n(1.0)),
                ],
            );
        }
        if let Some((name, x, y)) = &row.icon {
            w.open(
                "g",
                &[
                    ("class", s("treeView-node-icon")),
                    (
                        "transform",
                        s(format!(
                            "translate({},{})",
                            naiad_core::jsnum::to_string(*x),
                            naiad_core::jsnum::to_string(*y)
                        )),
                    ),
                ],
            );
            icon(&mut w, name, &p);
            w.close();
        }
        text(
            &mut w,
            &row.class,
            row.x,
            row.y,
            &[
                (
                    "font-weight",
                    node.directory.then(|| Value::Str("bold".into())),
                ),
                ("fill", s(&p.label)),
            ],
            &node.name,
        );
        if let (Some(x), Some(d)) = (row.description_x, &node.description) {
            text(
                &mut w,
                "treeView-node-description",
                x,
                row.y,
                &[("font-style", s("italic")), ("fill", s(&p.description))],
                d,
            );
        }
        w.close();
        line(&mut w);
        if !node.children.is_empty() {
            open.push(node.depth);
        }
    }
    while open.pop().is_some() {
        line(&mut w);
    }
    w.close();
    w.close();
    w.finish()
}
