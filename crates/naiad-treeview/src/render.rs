// Ported from @mermaid-js/diagram-treeview 13.0.0-beta.4, `src/render/render.ts`,
// `src/render/paint.ts`, `src/render/glyphs.ts` and `src/render/assets.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Draws a laid-out treeView in v12's order: in `g.tree-view`, each row's `g` (the root row
//! `/` first, then the nodes in preorder) followed by its connector, and each parent's stem
//! after its subtree. A row's `g` holds the highlight box, the icon, the label and the
//! description. Names and descriptions are plain text that keeps its blank runs.
//!
//! The built-in `file` and `folder` glyphs are drawn here; naiad has no icons extension, so any
//! other icon gets v12's unknown-icon glyph in its slot and the render warns `ICON_NOT_RENDERED`
//! once.

use naiad_core::icons::Glyph;
use naiad_core::svg::{Attr, PathBuilder, Root, SvgWriter, Value, open_root, translate};
use naiad_core::text::Style;
use naiad_core::theme::Theme;
use naiad_core::{Diagnostic, Range};

use crate::icons::is_builtin_icon;
use crate::layout::{Icon, Line, LineKind, Row, Text, TreeViewLayout, metrics};
use crate::model::TreeViewModel;

/// Icons the render could not draw.
pub const ICON_NOT_RENDERED: &str = "ICON_NOT_RENDERED";

/// How many names the warning lists, and how long each may be.
const LISTED: usize = 8;
const LONGEST: usize = 60;

/// For a paint nothing in this layout draws with.
const UNUSED: &str = "currentColor";

fn num(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

fn st(v: &str) -> Option<Value> {
    Some(Value::Str(v.to_owned()))
}

/// Every paint the treeView uses, read before the root is written so that it declares them.
struct Paints {
    label: String,
    dir_label: String,
    line: String,
    icon: String,
    description: String,
    highlight_bg: String,
    highlight_stroke: String,
}

impl Paints {
    fn of(theme: &Theme, layout: &TreeViewLayout) -> Self {
        let has = |f: fn(&Row) -> bool| layout.rows.iter().any(f);
        let highlight = has(|r| r.highlight.is_some());
        let pick = |used: bool, name: &str| {
            if used {
                theme.color(name)
            } else {
                UNUSED.to_owned()
            }
        };
        let label = theme.color("treeViewLabelColor");
        let line = pick(!layout.lines.is_empty(), "treeViewLineColor");
        let icon = pick(has(|r| r.icon.is_some()), "treeViewIconColor");
        let description = pick(has(|r| r.description.is_some()), "treeViewDescriptionColor");
        let highlight_bg = pick(highlight, "treeViewHighlightBg");
        let highlight_stroke = pick(highlight, "treeViewHighlightStroke");
        // The label's paint where a directory resolves to the same ink, so a theme with no
        // directory ink of its own declares and reads one variable, as before directories had
        // their own.
        let own_dir = has(|r| r.directory)
            && theme.value("treeViewDirLabelColor") != theme.value("treeViewLabelColor");
        let dir_label = if own_dir {
            theme.color("treeViewDirLabelColor")
        } else {
            label.clone()
        };
        Self {
            label,
            dir_label,
            line,
            icon,
            description,
            highlight_bg,
            highlight_stroke,
        }
    }
}

/// Writes the whole `<svg>` document for a laid-out treeView; the warnings it adds go to
/// `warnings`.
pub fn render_tree_view(
    model: &TreeViewModel,
    layout: &TreeViewLayout,
    theme: &Theme,
    use_max_width: bool,
    id: &str,
    warnings: &mut Vec<Diagnostic>,
) -> String {
    let paint = Paints::of(theme, layout);
    let mut w = SvgWriter::with_line_hops(theme.line_hops());
    let b = layout.bounds;
    let title = naiad_core::preprocess::js_trim(&model.acc_title);
    let desc = naiad_core::preprocess::js_trim(&model.acc_descr);
    let font = theme.font();
    open_root(
        &mut w,
        &Root {
            class: "mermaid-treeView",
            roledescription: "treeView",
            view_box: [b.x, b.y, b.width, b.height],
            use_max_width,
            id,
            title,
            desc,
            theme,
            font_family: &font,
            font_size: None,
        },
    );
    w.open("g", &[("class", st("tree-view"))]);
    let mut missed: Vec<String> = Vec::new();
    let mut next = 0;
    for (i, row) in layout.rows.iter().enumerate() {
        let ast = row.node.map(|k| model.nodes[k].ast_id.as_str());
        draw_row(&mut w, model, row, ast, &paint, theme, &mut missed);
        while let Some(l) = layout.lines.get(next) {
            if !(l.kind == LineKind::Stem || l.row < i + 1) {
                break;
            }
            draw_line(&mut w, model, l, layout, &paint);
            next += 1;
        }
    }
    w.close();
    w.close();
    if !missed.is_empty() {
        let mut names: Vec<String> = Vec::new();
        for m in missed {
            if !names.contains(&m) {
                names.push(m);
            }
        }
        warnings.push(icons_not_rendered(&names, theme.inline().icons().is_some()));
    }
    w.finish()
}

/// The render's one `ICON_NOT_RENDERED`, for the icons it could not draw and no icons extension
/// warned about (`extension`: whether the render has one).
fn icons_not_rendered(names: &[String], extension: bool) -> Diagnostic {
    let quoted: Vec<String> = names
        .iter()
        .take(LISTED)
        .map(|n| naiad_core::jsnum::json_string_prefix(n, LONGEST))
        .collect();
    let more = if names.len() > LISTED {
        format!(" and {} more", names.len() - LISTED)
    } else {
        String::new()
    };
    Diagnostic::warning(
        ICON_NOT_RENDERED,
        if extension {
            format!(
                "Icons not rendered: {}{more}. No icons extension draws them; treeView draws only its own file and folder icons, and a \"?\" square in their place.",
                quoted.join(", ")
            )
        } else {
            format!(
                "Icons are not rendered without an icons extension: {}{more}. TreeView draws only its own file and folder icons, and a \"?\" square in their place.",
                quoted.join(", ")
            )
        },
        Range::default(),
    )
}

/// A row: highlight box, icon, label, then its description.
fn draw_row(
    w: &mut SvgWriter,
    model: &TreeViewModel,
    row: &Row,
    ast: Option<&str>,
    paint: &Paints,
    theme: &Theme,
    missed: &mut Vec<String>,
) {
    let id = ast.map(|a| Value::Str(a.to_owned()));
    w.open("g", &[("data-id", id.clone()), ("data-ast", id.clone())]);
    if let Some(h) = &row.highlight {
        w.leaf(
            "rect",
            &[
                ("class", st("treeView-highlight-bg")),
                ("data-id", id.clone()),
                ("x", num(h.x)),
                ("y", num(h.y)),
                ("width", num(h.width)),
                ("height", num(h.height)),
                ("rx", num(metrics::HIGHLIGHT_RADIUS)),
                ("fill", st(&paint.highlight_bg)),
                ("stroke", st(&paint.highlight_stroke)),
                ("stroke-width", num(metrics::HIGHLIGHT_STROKE)),
            ],
        );
    }
    if let Some(icon) = &row.icon
        && !draw_icon(w, icon, id.clone(), &paint.icon, theme)
    {
        missed.push(icon.name.clone());
    }
    let class = row.node.and_then(|k| model.nodes[k].css_class.as_deref());
    let class = format!(
        "treeView-node-label{}{}",
        if row.directory {
            " treeView-node-dir"
        } else {
            ""
        },
        class.map(|c| format!(" {c}")).unwrap_or_default()
    );
    text(
        w,
        &row.label,
        &[
            ("class", Some(Value::Str(class))),
            ("data-id", id.clone()),
            (
                "fill",
                st(if row.directory {
                    &paint.dir_label
                } else {
                    &paint.label
                }),
            ),
        ],
    );
    if let Some(d) = &row.description {
        text(
            w,
            d,
            &[
                ("class", st("treeView-node-description")),
                ("data-id", id),
                ("fill", st(&paint.description)),
            ],
        );
    }
    w.close();
}

/// One line of plain text at the layout's point, size and style, its blank runs kept.
fn text(w: &mut SvgWriter, t: &Text, attrs: &[Attr]) {
    if let Some(runs) = &t.runs {
        let mut a: Vec<Attr> = attrs.to_vec();
        a.push(("font-size", num(t.size)));
        a.push((
            "font-weight",
            t.style.has(Style::BOLD).then(|| Value::Str("bold".into())),
        ));
        let box_ = naiad_core::text::LabelBox {
            height: t.height,
            left: true,
            ..runs.clone()
        };
        w.label(&box_, t.x + t.width / 2.0, t.y, &a);
        return;
    }
    let mut all: Vec<Attr> = attrs.to_vec();
    all.extend([
        ("x", num(t.x)),
        ("y", num(t.y)),
        ("dominant-baseline", st("middle")),
        ("font-size", num(t.size)),
        (
            "font-weight",
            t.style.has(Style::BOLD).then(|| Value::Str("bold".into())),
        ),
        (
            "font-style",
            t.style
                .has(Style::ITALIC)
                .then(|| Value::Str("italic".into())),
        ),
        ("xml:space", st("preserve")),
    ]);
    w.open("text", &all);
    w.text(&t.text);
    w.close();
}

/// A connector, `data-id` of the node it goes into or comes down from.
fn draw_line(
    w: &mut SvgWriter,
    model: &TreeViewModel,
    l: &Line,
    layout: &TreeViewLayout,
    paint: &Paints,
) {
    let id = layout.rows[l.row]
        .node
        .map(|k| Value::Str(model.nodes[k].ast_id.clone()));
    w.leaf(
        "line",
        &[
            ("class", st("treeView-node-line")),
            ("data-id", id),
            ("x1", num(l.x1)),
            ("y1", num(l.y1)),
            ("x2", num(l.x2)),
            ("y2", num(l.y2)),
            ("stroke", st(&paint.line)),
            ("stroke-width", num(layout.line_thickness)),
        ],
    );
}

/// Draws a row's icon: a built-in glyph, or one of the icons extension's, in the icon's square
/// and painted with the icon colour. False when it is not drawn and no extension warned about
/// it (there is none).
fn draw_icon(
    w: &mut SvgWriter,
    icon: &Icon,
    id: Option<Value>,
    paint: &str,
    theme: &Theme,
) -> bool {
    let size = icon.rect.width;
    let builtin = is_builtin_icon(&icon.name);
    // An icon that cannot be drawn gets v12's unknown-icon glyph in its slot; `drawn` says
    // whether it was drawn or an extension warned about it itself.
    let (glyph, drawn) = if builtin {
        (None, true)
    } else {
        match theme.icon(&icon.name, size, None, Some(paint)) {
            Glyph::None => (None, false),
            Glyph::Unresolved => (None, true),
            Glyph::Drawn(g) => (Some(g), true),
        }
    };
    w.open(
        "g",
        &[
            ("class", st("treeView-node-icon")),
            ("data-id", id),
            (
                "transform",
                Some(Value::Str(translate(icon.rect.x, icon.rect.y))),
            ),
            ("color", st(paint)),
        ],
    );
    if builtin {
        if icon.name.ends_with(":folder") {
            w.leaf(
                "path",
                &[
                    ("d", Some(Value::Str(scaled(&FOLDER, size)))),
                    ("fill", st("currentColor")),
                ],
            );
        } else {
            w.leaf(
                "path",
                &[
                    ("d", Some(Value::Str(scaled(&FILE, size)))),
                    ("fill", st("currentColor")),
                    ("fill-rule", st("evenodd")),
                    ("clip-rule", st("evenodd")),
                ],
            );
        }
    } else if let Some(g) = glyph {
        w.fragment(&g);
    } else {
        unknown_icon(w, size);
    }
    w.close();
    drawn
}

/// The side of the square v12's unknown icon is drawn in.
const UNKNOWN_ICON_SIZE: f64 = 80.0;

/// v12's unknown-icon glyph (`rendering-util/icons.ts`): a `#087ebf` square with a white `?`,
/// the same in every theme, scaled from its 80 px square to `size`.
fn unknown_icon(w: &mut SvgWriter, size: f64) {
    let k = size / UNKNOWN_ICON_SIZE;
    w.open(
        "g",
        &[("transform", Some(Value::Str(naiad_core::svg::scale(k, k))))],
    );
    w.leaf(
        "rect",
        &[
            ("width", num(UNKNOWN_ICON_SIZE)),
            ("height", num(UNKNOWN_ICON_SIZE)),
            ("fill", st("#087ebf")),
            ("stroke-width", num(0.0)),
        ],
    );
    w.open(
        "text",
        &[
            ("x", num(21.16)),
            ("y", num(64.67)),
            ("fill", st("#fff")),
            ("font-family", st("ArialMT, Arial")),
            ("font-size", st("67.75px")),
        ],
    );
    w.text("?");
    w.close();
    w.close();
}

/// A path command of v12's 24 × 24 glyphs, made absolute.
enum Cmd {
    M(f64, f64),
    L(f64, f64),
    /// rx, ry, rotation, large, sweep, x, y.
    A(f64, f64, f64, bool, bool, f64, f64),
    Z,
}

/// The side of v12's glyph view box.
const VIEW: f64 = 24.0;

/// v12 `folder`.
const FOLDER: [Cmd; 12] = [
    Cmd::M(10.59, 4.59),
    Cmd::A(2.0, 2.0, 0.0, false, false, 9.17, 4.0),
    Cmd::L(4.0, 4.0),
    Cmd::A(2.0, 2.0, 0.0, false, false, 2.0, 6.0),
    Cmd::L(2.0, 18.0),
    Cmd::A(2.0, 2.0, 0.0, false, false, 4.0, 20.0),
    Cmd::L(20.0, 20.0),
    Cmd::A(2.0, 2.0, 0.0, false, false, 22.0, 18.0),
    Cmd::L(22.0, 8.0),
    Cmd::A(2.0, 2.0, 0.0, false, false, 20.0, 6.0),
    Cmd::L(12.83, 6.0),
    Cmd::Z,
];

/// v12 `file`: even-odd, the folded corner cut out.
const FILE: [Cmd; 18] = [
    Cmd::M(6.0, 2.0),
    Cmd::A(2.0, 2.0, 0.0, false, false, 4.0, 4.0),
    Cmd::L(4.0, 20.0),
    Cmd::A(2.0, 2.0, 0.0, false, false, 6.0, 22.0),
    Cmd::L(18.0, 22.0),
    Cmd::A(2.0, 2.0, 0.0, false, false, 20.0, 20.0),
    Cmd::L(20.0, 8.83),
    Cmd::A(2.0, 2.0, 0.0, false, false, 19.41, 7.41),
    Cmd::L(14.59, 2.59),
    Cmd::A(2.0, 2.0, 0.0, false, false, 13.17, 2.0),
    Cmd::L(6.0, 2.0),
    Cmd::Z,
    Cmd::M(13.5, 3.9),
    Cmd::L(18.1, 8.5),
    Cmd::L(14.5, 8.5),
    Cmd::A(1.0, 1.0, 0.0, false, true, 13.5, 7.5),
    Cmd::L(13.5, 3.9),
    Cmd::Z,
];

/// `commands` scaled from v12's 24-unit box into a `size` square at the origin.
fn scaled(commands: &[Cmd], size: f64) -> String {
    let s = size / VIEW;
    let mut p = PathBuilder::new();
    for c in commands {
        p = match *c {
            Cmd::Z => p.close(),
            Cmd::A(rx, ry, rot, large, sweep, x, y) => {
                p.arc_to(rx * s, ry * s, rot, large, sweep, x * s, y * s)
            }
            Cmd::M(x, y) => p.move_to(x * s, y * s),
            Cmd::L(x, y) => p.line_to(x * s, y * s),
        };
    }
    p.done()
}
