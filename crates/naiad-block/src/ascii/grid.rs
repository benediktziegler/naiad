// Ported from @mermaid-js/diagram-block 13.0.0-beta.5, `src/ascii/grid.ts` and the grid
// constants of `src/ascii/metrics.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The block diagram's text grid: boxes on a character grid, laid out from the model in cells.
//! Each container's columns are one width, its widest child's per column (the widest label,
//! cut at [`LABEL_CAP`]), and its rows one height, as v12 sized its cells; children fill their
//! cells, composites are frames around their own grid, and spaces take their cells and draw
//! nothing. A frame grows to hold its widest row, so no box crosses a frame.

use std::collections::BTreeMap;

use naiad_core::ascii::{CellMeasurer, CellRect, cell_width, graphemes};
use naiad_core::text::{Font, LabelOptions, Style, layout_label_with};
use naiad_core::theme::Theme;

use crate::layout::{MAX_GRID_CELLS, TooLarge, grid_advance, grid_position};
use crate::model::{Block, BlockModel};
use crate::shapes::arrow_sides;

/// The widest a label is drawn, in cells; a longer one is cut with `…`.
pub const LABEL_CAP: i64 = 40;
/// The narrowest `ascii.maxWidth` may cut a label to, the mark included.
const MIN_LABEL: i64 = 2;
/// A composite's frame around its title: corner, rule and a blank either side.
pub const TITLE_FRAME: i64 = 6;

/// Cell spacing: `compact` or `roomy`.
#[derive(Debug, Clone, Copy)]
pub struct Spacing {
    pad_x: i64,
    pad_y: i64,
    gap_x: i64,
    gap_y: i64,
    margin_x: i64,
    margin_y: i64,
}

/// `compact` spacing.
pub const COMPACT: Spacing = Spacing {
    pad_x: 1,
    pad_y: 0,
    gap_x: 4,
    gap_y: 2,
    margin_x: 2,
    margin_y: 1,
};
/// `roomy` spacing.
pub const ROOMY: Spacing = Spacing {
    pad_x: 2,
    pad_y: 1,
    gap_x: 6,
    gap_y: 3,
    margin_x: 3,
    margin_y: 1,
};

/// A label in cells: its lines, its width, and whether it had bold or italic text.
#[derive(Debug, Clone, Default)]
pub struct TextLabel {
    /// The lines, trimmed.
    pub lines: Vec<String>,
    /// The widest line in cells.
    pub width: i64,
    /// Whether any run is bold or italic.
    pub emphasis: bool,
}

/// JavaScript's `\s`.
pub fn js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

/// A block's or an edge's label in cells, one line per explicit break, read by the label
/// handler as the px layout reads it (upstream `blockLabelSource`, #1368, #1401).
pub fn text_label((text, markdown): (&str, bool), theme: &Theme) -> TextLabel {
    if text.is_empty() {
        return TextLabel::default();
    }
    let source = theme.read_label(text, markdown);
    // The cell measurer ignores the font; one key serves every label.
    let font = Font {
        family: String::new(),
        size: 1.0,
        weight: 400,
    };
    let m = layout_label_with(
        &source.text,
        &font,
        f64::INFINITY,
        &CellMeasurer,
        LabelOptions {
            markup: source.markup,
            ..LabelOptions::default()
        },
    );
    let lines: Vec<String> = m
        .lines
        .iter()
        .map(|runs| {
            let line: String = runs.iter().map(|r| r.text.as_str()).collect();
            line.trim_matches(js_space).to_owned()
        })
        .collect();
    TextLabel {
        width: lines
            .iter()
            .map(|l| cell_width(l) as i64)
            .max()
            .unwrap_or(0),
        emphasis: m.lines.iter().any(|l| {
            l.iter()
                .any(|r| r.style.has(Style::BOLD) || r.style.has(Style::ITALIC))
        }),
        lines,
    }
}

/// `text` cut to `width` cells, ending in `mark` when it was cut.
pub fn cut(text: &str, width: i64, mark: &str) -> String {
    if cell_width(text) as i64 <= width {
        return text.to_owned();
    }
    if width <= 0 {
        return String::new();
    }
    let mut out = String::new();
    let mut used = 0i64;
    for g in graphemes(text) {
        if used + g.width as i64 > width - 1 {
            break;
        }
        out.push_str(g.text);
        used += g.width as i64;
    }
    out.push_str(mark);
    out
}

/// One placed box of the text grid.
#[derive(Debug, Clone)]
pub struct TextBox<'a> {
    /// The block's id.
    pub id: &'a str,
    /// The block type.
    pub kind: &'a str,
    /// Whether it is a composite's frame.
    pub frame: bool,
    /// The frame it is in.
    pub parent: Option<usize>,
    /// Its cells.
    pub rect: CellRect,
    /// Its label lines, cut to fit.
    pub lines: Vec<String>,
    /// Whether its label had bold or italic text.
    pub emphasis: bool,
    /// A block arrow's sides.
    pub directions: Vec<&'static str>,
}

/// The text grid: the boxes in pre-order and the grid's size.
#[derive(Debug, Clone)]
pub struct TextGrid<'a> {
    /// Frames before what is inside them.
    pub boxes: Vec<TextBox<'a>>,
    /// Columns.
    pub width: i64,
    /// Rows.
    pub height: i64,
}

#[derive(Debug, Clone, Default)]
struct Grid {
    columns: i64,
    rows: i64,
    cw: i64,
    rh: Vec<i64>,
    /// Each child's column and row (-1 for a space on no row).
    at: Vec<(i64, i64)>,
}

struct Node<'a> {
    block: &'a Block,
    space: bool,
    frame: bool,
    label: TextLabel,
    span: i64,
    cells: i64,
    children: Vec<usize>,
    w: i64,
    h: i64,
    bx: i64,
    grid: Option<Grid>,
}

fn node_of<'a>(block: &'a Block, theme: &Theme) -> Node<'a> {
    let space = block.kind == "space";
    Node {
        block,
        space,
        frame: !space && block.is_composite(),
        label: if space {
            TextLabel::default()
        } else {
            text_label((&block.label, block.markdown), theme)
        },
        span: if space { 1 } else { i64::from(block.span) },
        cells: if space {
            i64::from(block.cells.unwrap_or(1))
        } else {
            1
        },
        children: Vec::new(),
        w: 0,
        h: 0,
        bx: 0,
        grid: None,
    }
}

/// The text tree of the model: the nodes in pre-order (roots first in `roots`).
struct Tree<'a> {
    nodes: Vec<Node<'a>>,
    roots: Vec<usize>,
}

fn tree<'a>(blocks: &'a [Block], theme: &Theme) -> Result<Tree<'a>, TooLarge> {
    let mut nodes: Vec<Node<'_>> = Vec::new();
    let mut roots = Vec::new();
    let mut stack: Vec<(&Block, Option<usize>)> = blocks.iter().rev().map(|b| (b, None)).collect();
    let mut cells = 0usize;
    while let Some((block, parent)) = stack.pop() {
        let node = node_of(block, theme);
        // A naiad-only limit, as the px layout's: spaces repeat a cell up to 100,000 times.
        cells += node.cells.max(1) as usize;
        if cells > MAX_GRID_CELLS {
            return Err(TooLarge);
        }
        let index = nodes.len();
        nodes.push(node);
        match parent {
            Some(p) => nodes[p].children.push(index),
            None => roots.push(index),
        }
        for c in block.children.iter().rev() {
            stack.push((c, Some(index)));
        }
    }
    Ok(Tree { nodes, roots })
}

/// v12's grid positions of `children`: each child's column and row; a space's run takes its
/// cells one column each.
fn positions(nodes: &[Node<'_>], children: &[usize], columns: f64) -> (Vec<(f64, f64)>, i64) {
    let mut at = Vec::with_capacity(children.len());
    let mut pos = 0.0;
    let mut widest = 0.0f64;
    for &c in children {
        let c = &nodes[c];
        at.push(grid_position(columns, pos));
        if c.space {
            // A run of one-column cells.
            for _ in 0..c.cells {
                widest = widest.max(grid_position(columns, pos).0 + 1.0);
                pos = grid_advance(columns, pos, 1.0);
            }
            continue;
        }
        widest = widest.max(grid_position(columns, pos).0 + c.span as f64);
        pos = grid_advance(columns, pos, c.span as f64);
    }
    (at, widest as i64)
}

/// The grid of `children`: one column width, the widest child's per column, and each row as
/// tall as its tallest child.
fn grid_of(nodes: &[Node<'_>], children: &[usize], columns: f64, s: Spacing) -> Grid {
    let (at, widest) = positions(nodes, children, columns);
    let mut cw = 0i64;
    for &c in children {
        let c = &nodes[c];
        if c.space {
            continue;
        }
        let w = (c.w - (c.span - 1) * s.gap_x) as f64 / c.span as f64;
        cw = cw.max(w.ceil() as i64);
    }
    // Rows that hold a box, in order; a row of spaces alone takes no room (v12).
    let mut index: BTreeMap<i64, i64> = BTreeMap::new();
    for (k, &c) in children.iter().enumerate() {
        if !nodes[c].space {
            index.insert(at[k].1 as i64, 0);
        }
    }
    for (i, v) in index.values_mut().enumerate() {
        *v = i as i64;
    }
    let mut rh = vec![0i64; index.len()];
    for (k, &c) in children.iter().enumerate() {
        let c = &nodes[c];
        if !c.space
            && let Some(&row) = index.get(&(at[k].1 as i64))
        {
            rh[row as usize] = rh[row as usize].max(c.h);
        }
    }
    Grid {
        columns: widest,
        rows: index.len() as i64,
        cw,
        rh,
        at: at
            .iter()
            .map(|&(px, py)| (px as i64, index.get(&(py as i64)).copied().unwrap_or(-1)))
            .collect(),
    }
}

fn inner(g: &Grid, s: Spacing) -> (i64, i64) {
    (
        if g.columns > 0 {
            g.columns * g.cw + (g.columns - 1) * s.gap_x
        } else {
            0
        },
        if g.rows > 0 {
            g.rh.iter().sum::<i64>() + (g.rows - 1) * s.gap_y
        } else {
            0
        },
    )
}

/// One node's natural size, from its children's (measured first).
fn measure(nodes: &mut [Node<'_>], i: usize, s: Spacing, cap: i64) {
    if nodes[i].space {
        return;
    }
    if !nodes[i].children.is_empty() {
        let columns = nodes[i].block.columns.unwrap_or(-1.0);
        let grid = grid_of(nodes, &nodes[i].children, columns, s);
        nodes[i].grid = Some(grid);
    }
    let inside = nodes[i].grid.as_ref().map_or((0, 0), |g| inner(g, s));
    let node = &mut nodes[i];
    if !node.frame {
        let t = node.label.width.min(cap).max(1);
        node.bx = (node.label.lines.len() as i64).max(1) + 2 * s.pad_y + 2;
        node.w = (t + 2 * s.pad_x + 2).max(inside.0);
        node.h = node.bx + if inside.1 > 0 { s.gap_y + inside.1 } else { 0 };
        return;
    }
    let title = if node.label.width > 0 {
        node.label.width.min(cap) + TITLE_FRAME
    } else {
        0
    };
    node.w = (inside.0 + 2 * s.margin_x + 2).max(title).max(4);
    node.h = inside.1 + 2 * s.margin_y + 2;
}

/// Stretches a grid over `area`: each drawn child and its cell, in order.
fn place(
    children: &[usize],
    g: &Grid,
    area: CellRect,
    s: Spacing,
    nodes: &[Node<'_>],
) -> Vec<(usize, CellRect)> {
    let cw = if g.columns > 0 {
        g.cw.max((area.width - (g.columns - 1) * s.gap_x).div_euclid(g.columns))
    } else {
        0
    };
    // Height to spare goes to the rows evenly, the remainder to the last.
    let spare = 0.max(area.height - inner(g, s).1);
    let rows = g.rows.max(1);
    let last = g.rh.len().saturating_sub(1);
    let mut top = Vec::with_capacity(g.rh.len());
    let mut rh = Vec::with_capacity(g.rh.len());
    let mut y = area.y;
    for (i, &h) in g.rh.iter().enumerate() {
        let h = h + spare / rows + if i == last { spare % rows } else { 0 };
        top.push(y);
        rh.push(h);
        y += h + s.gap_y;
    }
    let mut out = Vec::new();
    for (k, &c) in children.iter().enumerate() {
        let (px, row) = g.at[k];
        let node = &nodes[c];
        if node.space || row < 0 {
            continue;
        }
        let row = row as usize;
        out.push((
            c,
            CellRect {
                x: area.x + px * (cw + s.gap_x),
                y: top[row],
                width: node.span * cw + (node.span - 1) * s.gap_x,
                height: rh[row],
            },
        ));
    }
    out
}

/// Where a node's children go in its cell: inside a frame, or below a leaf's own box.
fn child_area(node: &Node<'_>, cell: CellRect, s: Spacing) -> CellRect {
    if !node.frame {
        let y = cell.y + node.bx + s.gap_y;
        return CellRect {
            x: cell.x,
            y,
            width: cell.width,
            height: cell.y + cell.height - y,
        };
    }
    CellRect {
        x: cell.x + 1 + s.margin_x,
        y: cell.y + 1 + s.margin_y,
        width: cell.width - 2 - 2 * s.margin_x,
        height: cell.height - 2 - 2 * s.margin_y,
    }
}

/// The grid of `model` in cells, labels cut at `cap`. Iterative: composites nest deep.
fn layout<'a>(
    model: &BlockModel,
    t: &mut Tree<'a>,
    s: Spacing,
    mark: &str,
    cap: i64,
) -> TextGrid<'a> {
    // Children before their parents: pre-order backwards.
    for i in (0..t.nodes.len()).rev() {
        measure(&mut t.nodes, i, s, cap);
    }
    let g = grid_of(&t.nodes, &t.roots, model.columns, s);
    let (w, h) = inner(&g, s);
    let mut boxes: Vec<TextBox<'a>> = Vec::new();
    let mut stack: Vec<(usize, CellRect, Option<usize>)> = Vec::new();
    let push = |stack: &mut Vec<(usize, CellRect, Option<usize>)>,
                cells: Vec<(usize, CellRect)>,
                parent| {
        for (node, cell) in cells.into_iter().rev() {
            stack.push((node, cell, parent));
        }
    };
    let area = CellRect {
        x: 0,
        y: 0,
        width: w,
        height: h,
    };
    push(&mut stack, place(&t.roots, &g, area, s, &t.nodes), None);
    while let Some((i, cell, parent)) = stack.pop() {
        let node = &t.nodes[i];
        let index = boxes.len();
        let rect = if node.frame || node.grid.is_none() {
            cell
        } else {
            CellRect {
                height: node.bx,
                ..cell
            }
        };
        let lines = if node.frame {
            if node.label.width > 0 {
                vec![cut(
                    &node.label.lines.join(" "),
                    cap.min(rect.width - TITLE_FRAME),
                    mark,
                )]
            } else {
                Vec::new()
            }
        } else {
            node.label
                .lines
                .iter()
                .map(|l| cut(l, cap.min(rect.width - 2 - 2 * s.pad_x), mark))
                .collect()
        };
        let block: &'a Block = node.block;
        boxes.push(TextBox {
            id: &block.id,
            kind: &block.kind,
            frame: node.frame,
            parent,
            rect,
            lines,
            emphasis: node.label.emphasis,
            directions: if block.kind == "block_arrow" {
                arrow_sides(block.directions.as_deref().unwrap_or_default())
            } else {
                Vec::new()
            },
        });
        // A leaf's children are not in it: they sit in the frame around it.
        if let Some(grid) = &node.grid {
            let cells = place(&node.children, grid, child_area(node, cell, s), s, &t.nodes);
            push(
                &mut stack,
                cells,
                if node.frame { Some(index) } else { parent },
            );
        }
    }
    TextGrid {
        boxes,
        width: w,
        height: h,
    }
}

/// Lays `model` out on the text grid. With `max_width`, labels are cut shorter, down to two
/// cells, until the drawing fits; one that still does not is drawn whole.
pub fn block_text_grid<'a>(
    model: &'a BlockModel,
    s: Spacing,
    mark: &str,
    max_width: Option<u32>,
    theme: &Theme,
) -> Result<TextGrid<'a>, TooLarge> {
    let mut t = tree(&model.blocks, theme)?;
    let full = layout(model, &mut t, s, mark, LABEL_CAP);
    let Some(max) = max_width.map(i64::from) else {
        return Ok(full);
    };
    if full.width <= max {
        return Ok(full);
    }
    // The widest cap that fits: the width only grows with the cap.
    let (mut lo, mut hi) = (MIN_LABEL, LABEL_CAP - 1);
    let mut best = None;
    while lo <= hi {
        let mid = (lo + hi) >> 1;
        let g = layout(model, &mut t, s, mark, mid);
        if g.width <= max {
            best = Some(g);
            lo = mid + 1;
        } else {
            hi = mid - 1;
        }
    }
    Ok(match best {
        Some(g) => g,
        None => layout(model, &mut t, s, mark, MIN_LABEL),
    })
}

/// Core's inline features a label may hold (`text/inline.ts` `FEATURES`): text output draws
/// none of them and warns once per feature, in the order labels are read.
#[derive(Debug, Default)]
pub struct InlineScan {
    math: bool,
    icon: bool,
    /// The warnings, in the order given.
    pub warnings: Vec<naiad_core::Diagnostic>,
}

/// Whether `raw` has `$$…$$`.
fn has_math(raw: &str) -> bool {
    raw.find("$$")
        .is_some_and(|at| raw[at + 2..].contains("$$"))
}

/// Whether `raw` matches `/(fa[bdklrs]?):fa-([\w-]+)/`.
fn has_icon(raw: &str) -> bool {
    let b = raw.as_bytes();
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c == b'-';
    (0..b.len()).any(|i| {
        if !b[i..].starts_with(b"fa") {
            return false;
        }
        let mut j = i + 2;
        if b.get(j).is_some_and(|c| b"bdklrs".contains(c)) && b[j + 1..].starts_with(b":fa-") {
            j += 1;
        }
        b[j..].starts_with(b":fa-") && b.get(j + 4).copied().is_some_and(word)
    })
}

impl InlineScan {
    /// Reads one label (an empty one is never laid out).
    pub fn scan(&mut self, raw: &str) {
        if raw.is_empty() {
            return;
        }
        if !self.math && has_math(raw) {
            self.math = true;
            self.warnings.push(naiad_core::Diagnostic::warning(
                "ASCII_DROPPED",
                "Text output has no math ($$…$$): the TeX is shown as written.",
                naiad_core::Range::default(),
            ));
        }
        if !self.icon && has_icon(raw) {
            self.icon = true;
            self.warnings.push(naiad_core::Diagnostic::warning(
                "ASCII_DROPPED",
                "Text output has no icons (fa:fa-…): the text is shown as written.",
                naiad_core::Range::default(),
            ));
        }
    }

    /// Reads the blocks' labels in the order the text tree measures them: the top level, then
    /// each node's children as it is reached in pre-order.
    pub fn scan_blocks(&mut self, blocks: &[Block]) {
        fn label(b: &Block) -> &str {
            if b.kind == "space" { "" } else { &b.label }
        }
        for b in blocks {
            self.scan(label(b));
        }
        let mut stack: Vec<&Block> = blocks.iter().rev().collect();
        while let Some(b) = stack.pop() {
            for c in &b.children {
                self.scan(label(c));
            }
            stack.extend(b.children.iter().rev());
        }
    }
}
