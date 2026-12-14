// Ported from @mermaid-js/diagram-treeview 13.0.0-beta.4, `src/layout/layout.ts`,
// `src/layout/metrics.ts` and `src/layout/extent.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The treeView layout: one row per node, stacked from y = 0 in preorder from v12's virtual
//! root row `/`, each indented by its depth; the connectors from each parent's stem; the
//! descriptions in one column; and the highlight boxes.

use naiad_core::jsnum::{max, min};
use naiad_core::text::{Font, LabelBox, LabelOptions, Measurer, Style, layout_label_with};
use naiad_core::theme::Theme;

use crate::config::TreeViewOptions;
use crate::icons::resolve_icon;
use crate::model::{TreeViewModel, highlighted};

/// v12 `renderer.ts`'s fixed lengths, in px.
pub mod metrics {
    /// The icon's side.
    pub const ICON: f64 = 14.0;
    /// The gap between the icon and the label.
    pub const ICON_GAP: f64 = 4.0;
    /// The gap between the widest label and the descriptions.
    pub const DESCRIPTION_GAP: f64 = 16.0;
    /// The highlight box's inset from its row's top and bottom.
    pub const HIGHLIGHT_INSET: f64 = 1.0;
    /// The highlight box's corner radius.
    pub const HIGHLIGHT_RADIUS: f64 = 3.0;
    /// How far a highlight box reaches past the width so far.
    pub const HIGHLIGHT_OVERHANG: f64 = 8.0;
    /// What a highlight box adds to the width past its own end.
    pub const HIGHLIGHT_SLACK: f64 = 2.0;
    /// The highlight box's stroke width.
    pub const HIGHLIGHT_STROKE: f64 = 1.0;
}

use metrics as m;

/// A rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    /// Left.
    pub x: f64,
    /// Top.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

/// A measured line of text, placed at its left end and vertical middle.
#[derive(Debug, Clone, PartialEq)]
pub struct Text {
    /// The text.
    pub text: String,
    /// Its font size.
    pub size: f64,
    /// Bold, italic or neither.
    pub style: Style,
    /// Left end.
    pub x: f64,
    /// Vertical middle.
    pub y: f64,
    /// Measured width.
    pub width: f64,
    /// Line height (0 for an empty text).
    pub height: f64,
    /// A label drawn as lines of runs: a name the label rule read something in.
    pub runs: Option<LabelBox>,
}

/// A row's icon: its qualified name and its box.
#[derive(Debug, Clone, PartialEq)]
pub struct Icon {
    /// `pack:name`.
    pub name: String,
    /// Its square.
    pub rect: Rect,
}

/// One row: the root row `/` (no node) or a node's.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// The node's index, `None` for the root row.
    pub node: Option<usize>,
    /// Its depth (the root row is 0).
    pub depth: usize,
    /// Whether it is a directory.
    pub directory: bool,
    /// The row's box.
    pub rect: Rect,
    /// The label.
    pub label: Text,
    /// The icon, if any.
    pub icon: Option<Icon>,
    /// The description, if any.
    pub description: Option<Text>,
    /// The highlight box, if any.
    pub highlight: Option<Rect>,
}

/// Whether a connector is a parent's stem or a row's branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    /// Down from a parent's row to its last child.
    Stem,
    /// Across into a row.
    Branch,
}

/// A connector, in v12's drawing order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    /// Stem or branch.
    pub kind: LineKind,
    /// The row it comes down from (a stem) or goes into (a branch).
    pub row: usize,
    /// Start x.
    pub x1: f64,
    /// Start y.
    pub y1: f64,
    /// End x.
    pub x2: f64,
    /// End y.
    pub y2: f64,
}

/// A laid-out treeView.
#[derive(Debug, Clone, PartialEq)]
pub struct TreeViewLayout {
    /// The rows: the root row first, then the nodes in preorder.
    pub rows: Vec<Row>,
    /// The connectors.
    pub lines: Vec<Line>,
    /// The connectors' width.
    pub line_thickness: f64,
    /// v12's width.
    pub width: f64,
    /// v12's height.
    pub height: f64,
    /// The view box: everything drawn.
    pub bounds: Rect,
}

struct Frame<'a> {
    options: &'a TreeViewOptions,
    theme: &'a Theme,
    measurer: &'a dyn Measurer,
    font: Font,
    bold: Font,
    line_height: f64,
}

impl Frame<'_> {
    /// Entity codes are decoded here (D563): a name is measured and drawn as its characters.
    fn measure(&self, written: &str, font: &Font, style: Style) -> Text {
        let text = naiad_core::text::decode_entities(written);
        let text = text.as_str();
        let empty = text.is_empty();
        Text {
            text: text.to_owned(),
            size: font.size,
            style,
            x: 0.0,
            y: 0.0,
            width: if empty {
                0.0
            } else {
                self.measurer.width(text, font, style)
            },
            height: if empty { 0.0 } else { self.line_height },
            runs: None,
        }
    }

    /// A node's name as it is drawn: as written when the label rule reads nothing in it, else
    /// the label the rule gives, drawn as lines of runs.
    fn label(&self, name: &str, directory: bool, markdown: bool) -> Text {
        let font = if directory { &self.bold } else { &self.font };
        let style = if directory { Style::BOLD } else { Style(0) };
        if !markdown && nothing_read(name) {
            return self.measure(name, font, style);
        }
        let written = if markdown && name.len() >= 2 {
            &name[1..name.len() - 1]
        } else {
            name
        };
        let source = self.theme.read_label(written, markdown);
        // A plain name with nothing the rule reads: as written, its blank runs kept.
        if source.markup == naiad_core::text::Markup::Plain && !reads(name) {
            return self.measure(name, font, style);
        }
        let laid = layout_label_with(
            &source.text,
            font,
            f64::INFINITY,
            self.measurer,
            LabelOptions {
                inline: Some(self.theme.inline()),
                markup: source.markup,
                style,
                ..LabelOptions::default()
            },
        );
        let text = naiad_core::text::decode_entities(name);
        match as_written(&laid, &text, style) {
            // As v12 drew it: its blank runs kept, measured once.
            Some(width) if collapsed(&text) == laid_text(&laid) && !text.is_empty() => Text {
                text: text.clone(),
                size: font.size,
                style,
                x: 0.0,
                y: 0.0,
                width,
                height: self.line_height,
                runs: None,
            },
            Some(_) => self.measure(name, font, style),
            None => self.runs_text(laid, font, style),
        }
    }

    /// A label drawn as lines of runs. Its first line is as high as a plain label, and each
    /// line after it adds the label layout's line height.
    fn runs_text(&self, laid: LabelBox, font: &Font, style: Style) -> Text {
        let lines = laid.lines.len();
        let height = if lines == 0 {
            0.0
        } else if laid.baselines.is_some() {
            laid.height
        } else {
            self.line_height + (lines - 1) as f64 * laid.line_height
        };
        Text {
            text: laid
                .lines
                .iter()
                .map(|l| l.iter().map(|r| r.text.as_str()).collect::<String>())
                .collect::<Vec<_>>()
                .join("\n"),
            size: font.size,
            style,
            x: 0.0,
            y: 0.0,
            width: laid.width,
            height,
            runs: Some(laid),
        }
    }
}

/// What the label rule may read in a plain name, besides markdown: a tag, a written `\n` (a
/// backslash), a line break. A plain name without them is drawn as written.
fn reads(name: &str) -> bool {
    name.contains(['<', '\\', '\n', '\r'])
}

/// A name the label rule reads nothing in, in either mode (when it also holds no `](`): no tag,
/// backslash or line break, no emphasis or code mark and no list marker at its start. It is drawn
/// as written without asking the handler (and gives no warning, which needs an emphasis or link).
fn nothing_read(name: &str) -> bool {
    if name.contains(['<', '\\', '\n', '\r', '*', '_', '`']) || name.contains("](") {
        return false;
    }
    // `^(?!\s*[-+*]\s)`: no list marker at its start.
    let rest = name.trim_start_matches(|c: char| c.is_whitespace());
    !(rest.starts_with(['-', '+', '*'])
        && rest[1..].chars().next().is_some_and(char::is_whitespace))
}

/// The laid-out label's text, lines joined by a line break.
fn laid_text(laid: &LabelBox) -> String {
    laid.lines
        .iter()
        .map(|l| l.iter().map(|r| r.text.as_str()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

/// `text` with each run of blanks as one blank and none at its ends, as the label layout keeps
/// it.
fn collapsed(text: &str) -> String {
    let mut out = String::new();
    let mut blank = false;
    for c in text.chars() {
        if c == ' ' || c == '\t' {
            blank = true;
            continue;
        }
        if blank && !out.is_empty() {
            out.push(' ');
        }
        blank = false;
        out.push(c);
    }
    out
}

/// The width of the one run of `laid` when the label rule read nothing in `text` (the name, its
/// entities decoded): one line of one run in the base style. Else `None`: a tag, a markdown
/// string, a link or a line break changed what is drawn.
fn as_written(laid: &LabelBox, text: &str, style: Style) -> Option<f64> {
    if laid.lines.len() > 1 {
        return None;
    }
    let empty = Vec::new();
    let line = laid.lines.first().unwrap_or(&empty);
    if line.len() > 1 {
        return None;
    }
    match line.first() {
        Some(run) => {
            if run.style != style || run.is_box() || run.link.is_some() {
                return None;
            }
            (run.text == collapsed(text)).then_some(run.width)
        }
        None => (collapsed(text).is_empty()).then_some(0.0),
    }
}

/// Lays out a treeView in px: `family` and `size` are the label font.
pub fn layout_tree_view(
    model: &TreeViewModel,
    options: &TreeViewOptions,
    theme: &Theme,
    family: &str,
    size: f64,
    measurer: &dyn Measurer,
) -> TreeViewLayout {
    let font = Font {
        family: family.to_owned(),
        size,
        weight: 400,
    };
    let vm = measurer.metrics(&font);
    let frame = Frame {
        options,
        theme,
        measurer,
        bold: Font {
            weight: 700,
            ..font.clone()
        },
        font,
        line_height: vm.ascent + vm.descent,
    };
    let (mut rows, parents) = place_rows(model, &frame);
    let lines = connect(&rows, &parents, options);
    let mut width = 0.0;
    for r in &rows {
        width = max(width, r.rect.x + r.rect.width);
    }
    width = add_descriptions(model, &mut rows, &frame, width);
    width = add_highlights(model, &mut rows, width);
    let last = rows[rows.len() - 1].rect;
    let height = last.y + last.height;
    let bounds = bounds_of(&rows, &lines, options.line_thickness, width, height);
    TreeViewLayout {
        rows,
        lines,
        line_thickness: options.line_thickness,
        width,
        height,
        bounds,
    }
}

/// The rows, stacked from y = 0 in preorder from the root row.
fn place_rows(model: &TreeViewModel, frame: &Frame<'_>) -> (Vec<Row>, Vec<Option<usize>>) {
    let o = frame.options;
    let mut rows: Vec<Row> = Vec::new();
    let mut parents: Vec<Option<usize>> = Vec::new();
    let mut todo: Vec<(Option<usize>, Option<usize>)> = vec![(None, None)];
    let mut top = 0.0;
    while let Some((node, parent)) = todo.pop() {
        let (name, directory, icon) = match node {
            Some(k) => {
                let n = &model.nodes[k];
                (n.name.as_str(), n.directory, n.icon.as_deref())
            }
            None => ("/", true, None),
        };
        let depth = parent.map_or(0, |p| rows[p].depth + 1);
        let indent = depth as f64 * (o.row_indent + o.padding_x);
        let icon = resolve_icon(name, directory, icon, o);
        let slot = if icon.is_some() {
            m::ICON + m::ICON_GAP
        } else {
            0.0
        };
        let markdown = node.is_some_and(|k| model.nodes[k].markdown);
        let mut label = frame.label(name, directory, markdown);
        let height = label.height + 2.0 * o.padding_y;
        let index = rows.len();
        label.x = indent + o.padding_x + slot;
        label.y = top + height / 2.0;
        let rect = Rect {
            x: indent,
            y: top,
            width: label.width + 2.0 * o.padding_x + slot,
            height,
        };
        rows.push(Row {
            node,
            depth,
            directory,
            rect,
            label,
            icon: icon.map(|name| Icon {
                name,
                rect: Rect {
                    x: indent + o.padding_x,
                    y: top + o.padding_y,
                    width: m::ICON,
                    height: m::ICON,
                },
            }),
            description: None,
            highlight: None,
        });
        parents.push(parent);
        top += height;
        let children = match node {
            Some(k) => &model.nodes[k].children,
            None => &model.roots,
        };
        for &c in children.iter().rev() {
            todo.push((Some(c), Some(index)));
        }
    }
    (rows, parents)
}

/// The connectors in v12's drawing order: a row's branch as it is placed (none into the root
/// row); a parent's stem once its subtree is done.
fn connect(rows: &[Row], parents: &[Option<usize>], o: &TreeViewOptions) -> Vec<Line> {
    let mut last_child: Vec<Option<usize>> = vec![None; rows.len()];
    for (i, p) in parents.iter().enumerate() {
        if let Some(p) = p {
            last_child[*p] = Some(i);
        }
    }
    let mut lines = Vec::new();
    let stem = |p: usize, lines: &mut Vec<Line>| {
        let Some(last) = last_child[p] else { return };
        let parent = rows[p].rect;
        let child = rows[last].rect;
        let x = parent.x + o.padding_x;
        let y2 = child.y + child.height / 2.0 + o.line_thickness / 2.0;
        lines.push(Line {
            kind: LineKind::Stem,
            row: p,
            x1: x,
            y1: parent.y + parent.height,
            x2: x,
            y2,
        });
    };
    let mut open: Vec<usize> = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        while let Some(&top) = open.last() {
            if Some(top) == parents[i] {
                break;
            }
            open.pop();
            stem(top, &mut lines);
        }
        open.push(i);
        if i == 0 {
            continue;
        }
        let y = r.rect.y + r.rect.height / 2.0;
        lines.push(Line {
            kind: LineKind::Branch,
            row: i,
            x1: r.rect.x - o.row_indent,
            y1: y,
            x2: r.rect.x,
            y2: y,
        });
    }
    while let Some(p) = open.pop() {
        stem(p, &mut lines);
    }
    lines
}

/// The description column: `descriptionGap` past every label's right edge; each description
/// italic at its row's centre. Returns the width.
fn add_descriptions(model: &TreeViewModel, rows: &mut [Row], frame: &Frame<'_>, width: f64) -> f64 {
    let description = |r: &Row| r.node.and_then(|k| model.nodes[k].description.as_deref());
    if !rows.iter().any(|r| description(r).is_some()) {
        return width;
    }
    let mut right = f64::NEG_INFINITY;
    for r in rows.iter() {
        right = max(right, r.label.x + r.label.width);
    }
    let x = right + m::DESCRIPTION_GAP;
    let mut out = width;
    for r in rows.iter_mut() {
        let Some(text) = description(r) else { continue };
        let mut d = frame.measure(text, &frame.font, Style::ITALIC);
        d.x = x;
        d.y = r.label.y;
        out = max(out, x + d.width + frame.options.padding_x);
        r.description = Some(d);
    }
    out
}

/// The highlight boxes, in preorder: from the row's indent to `highlightOverhang` past the
/// width so far, which then covers the box plus `highlightSlack`. Returns the width.
fn add_highlights(model: &TreeViewModel, rows: &mut [Row], width: f64) -> f64 {
    let mut out = width;
    for r in rows.iter_mut() {
        if !r.node.is_some_and(|k| highlighted(&model.nodes[k])) {
            continue;
        }
        let w = out - r.rect.x + m::HIGHLIGHT_OVERHANG;
        let rect = Rect {
            x: r.rect.x,
            y: r.rect.y + m::HIGHLIGHT_INSET,
            width: w,
            height: max(0.0, r.rect.height - 2.0 * m::HIGHLIGHT_INSET),
        };
        out = max(out, rect.x + w + m::HIGHLIGHT_SLACK);
        r.highlight = Some(rect);
    }
    out
}

/// A text's extent: its width from its `x`, its height around its `y`.
fn text_box(t: &Text) -> Rect {
    Rect {
        x: t.x,
        y: t.y - t.height / 2.0,
        width: t.width,
        height: t.height,
    }
}

/// A line's extent with its stroke (butt caps).
fn line_box(l: &Line, thickness: f64) -> Rect {
    let half = thickness / 2.0;
    let x = min(l.x1, l.x2);
    let y = min(l.y1, l.y2);
    if l.y1 == l.y2 {
        Rect {
            x,
            y: y - half,
            width: (l.x2 - l.x1).abs(),
            height: thickness,
        }
    } else {
        Rect {
            x: x - half,
            y,
            width: thickness,
            height: (l.y2 - l.y1).abs(),
        }
    }
}

/// v12's viewBox, grown to cover everything drawn.
fn bounds_of(rows: &[Row], lines: &[Line], thickness: f64, width: f64, height: f64) -> Rect {
    let mut x0 = 0.0 - thickness / 2.0;
    let mut y0 = 0.0;
    let mut x1 = x0 + width;
    let mut y1 = height;
    let mut add = |r: Rect| {
        x0 = min(x0, r.x);
        y0 = min(y0, r.y);
        x1 = max(x1, r.x + r.width);
        y1 = max(y1, r.y + r.height);
    };
    let half = m::HIGHLIGHT_STROKE / 2.0;
    for r in rows {
        add(text_box(&r.label));
        if let Some(i) = &r.icon {
            add(i.rect);
        }
        if let Some(d) = &r.description {
            add(text_box(d));
        }
        if let Some(h) = &r.highlight {
            add(Rect {
                x: h.x - half,
                y: h.y - half,
                width: h.width + 2.0 * half,
                height: h.height + 2.0 * half,
            });
        }
    }
    for l in lines {
        add(line_box(l, thickness));
    }
    Rect {
        x: x0,
        y: y0,
        width: x1 - x0,
        height: y1 - y0,
    }
}
