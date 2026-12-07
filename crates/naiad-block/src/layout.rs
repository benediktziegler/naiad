// Ported from @mermaid-js/diagram-block 13.0.0-beta.5, `src/layout/layout.ts`,
// `src/layout/grid.ts`, `src/layout/kinds.ts` and `src/layout/metrics.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The block layout in px: every label measured, every leaf at its natural size, then v12's
//! grid (sizes, then centres), then the edges, straight between the centres and clipped at the
//! outlines (a self-loop a cubic to the top right).
//!
//! The grid replays v12's `setBlockSizes`, which sizes a block at depth d 2^d times, but sizes
//! a block with children at most `MAX_SIZINGS` times, which keeps it linear.

use std::collections::HashMap;

use naiad_core::jsnum::{self, hypot};
use naiad_core::shared::arrowheads::arrowheads;
use naiad_core::svg::check_style;
use naiad_core::text::{Font, LabelBox, LabelOptions, Measurer, Style, layout_label_with};
use naiad_core::theme::Theme;

use crate::model::{Block, BlockEdge, BlockModel};
use crate::shapes::{
    Outline, Pads, Point, Shape, block_arrow_polygon, block_arrow_reach, block_arrow_size,
    clip_outline, keeps_size, leaf_outline, leaf_size, outline_extent, pads_of,
};

/// The CSS weight block text is measured and drawn at.
pub const NORMAL_WEIGHT: u16 = 400;
/// The most grid cells laid out (a naiad-only limit: spaces repeat a cell up to 100,000
/// times).
pub const MAX_GRID_CELLS: usize = 1_000_000;
/// The corner radius of a round block.
const ROUND_RADIUS: f64 = 5.0;
/// The room around the drawing.
const MARGIN: f64 = 5.0;
/// A self-loop's angle off the vertical and its reach.
const LOOP_ANGLE: f64 = 30.0;
const LOOP_REACH: f64 = 24.0;
/// The most times a block with children is sized.
const MAX_SIZINGS: usize = 16;

/// A rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[allow(missing_docs)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

fn rect_at(cx: f64, cy: f64, w: f64, h: f64) -> Rect {
    Rect {
        x: cx - w / 2.0,
        y: cy - h / 2.0,
        width: w,
        height: h,
    }
}

/// A label as placed: its lines and box.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedLabel {
    /// The laid-out text.
    pub text: LabelBox,
    /// Where it is drawn.
    pub rect: Rect,
}

/// One block as placed.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    /// The block's id (`<id>-<j>` for a space's j-th cell).
    pub id: String,
    /// The block's AST id.
    pub ast: String,
    /// The block's type.
    pub kind: String,
    /// The shape it is drawn as.
    pub shape: Shape,
    /// The item index of the composite it is in.
    pub parent: Option<usize>,
    /// Columns taken.
    pub span: f64,
    /// Its cell.
    pub cell: Rect,
    /// Its centre.
    pub centre: Point,
    /// A composite's palette slot.
    pub color_index: Option<usize>,
    /// The outline's box.
    pub bbox: Rect,
    /// The outline (none for a space).
    pub outline: Option<Outline>,
    /// The label.
    pub label: Option<PlacedLabel>,
}

/// One edge as placed.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedEdge {
    /// The model edge's index.
    pub edge: usize,
    /// Whether it is a self-loop (a cubic `[start, c1, c2, end]`), else a line
    /// `[start, middle, end]`.
    pub is_loop: bool,
    /// Its points.
    pub points: Vec<Point>,
    /// Its label.
    pub label: Option<PlacedLabel>,
}

/// A laid-out block diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockLayout {
    /// Every block in pre-order, a space once per cell.
    pub blocks: Vec<Placed>,
    /// The edges whose ends are drawn, in model order.
    pub edges: Vec<PlacedEdge>,
    /// The padding laid out at.
    pub padding: f64,
    /// Everything drawn, with the margin.
    pub bounds: Rect,
}

impl BlockLayout {
    /// The first number that is not finite, for the facade's `Error::Internal`.
    pub fn first_non_finite(&self) -> Option<f64> {
        let mut all = vec![
            self.bounds.x,
            self.bounds.y,
            self.bounds.width,
            self.bounds.height,
        ];
        for b in &self.blocks {
            if b.outline.is_some() {
                all.extend([b.bbox.x, b.bbox.y, b.bbox.width, b.bbox.height]);
            }
        }
        for e in &self.edges {
            for p in &e.points {
                all.extend([p.x, p.y]);
            }
        }
        all.into_iter().find(|v| !v.is_finite())
    }
}

/// The drawing is too large to lay out (a naiad-only limit).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooLarge;

/// The fonts of a render: the base font and, per block, its label's.
struct Fonts<'a> {
    base: Font,
    class_defs: HashMap<&'a str, Vec<String>>,
    cache: HashMap<String, (Font, Style)>,
}

impl<'a> Fonts<'a> {
    fn new(model: &'a BlockModel, theme: &Theme) -> Self {
        let base = Font {
            family: theme.value("fontFamily"),
            size: theme.number("fontSize"),
            weight: NORMAL_WEIGHT,
        };
        let mut class_defs: HashMap<&str, Vec<String>> = HashMap::new();
        for c in &model.class_defs {
            class_defs
                .entry(&c.id)
                .or_insert_with(|| [c.styles.clone(), c.text_styles.clone()].concat());
        }
        Self {
            base,
            class_defs,
            cache: HashMap::new(),
        }
    }

    fn of(&mut self, block: &Block) -> (Font, Style) {
        let mut decls: Vec<String> = Vec::new();
        for name in &block.classes {
            if let Some(styles) = self.class_defs.get(name.as_str()) {
                decls.extend(styles.iter().cloned());
            }
        }
        decls.extend(block.styles.iter().cloned());
        let key = decls.join(";");
        if let Some(hit) = self.cache.get(&key) {
            return hit.clone();
        }
        let hit = naiad_core::shared::graph::text_style(
            &check_style(&decls, &mut Vec::new()),
            &self.base,
        );
        self.cache.insert(key, hit.clone());
        hit
    }
}

/// Measures a block's or an edge's label as upstream `blockLabelSource` reads it (#1368, #1401):
/// a markdown string the parser marked is markdown, any other label plain, unless
/// `markdownAlwaysOn` makes every label markdown.
fn measure(
    (text, markdown): (&str, bool),
    font: &Font,
    style: Style,
    measurer: &dyn Measurer,
    theme: &Theme,
) -> LabelBox {
    let source = theme.read_label(text, markdown);
    layout_label_with(
        &source.text,
        font,
        f64::INFINITY,
        measurer,
        LabelOptions {
            inline: Some(theme.inline()),
            markup: source.markup,
            style,
            ..LabelOptions::default()
        },
    )
}

/// A grid node: v12's block with its size and centre.
#[derive(Debug, Clone, Default)]
struct GNode {
    space: bool,
    span: f64,
    columns: Option<f64>,
    band: f64,
    children: Vec<usize>,
    w: f64,
    h: f64,
    x: f64,
    y: f64,
}

/// A block's natural size and label band.
#[derive(Debug, Clone, Copy, Default)]
struct Natural {
    w: f64,
    h: f64,
    dy: f64,
    band: f64,
}

/// One item of the grid: a block (or a space's cell) and its grid node.
struct Item<'a> {
    grid: usize,
    block: &'a Block,
    id: String,
    shape: Shape,
    parent: Option<usize>,
    label: Option<LabelBox>,
    natural: Natural,
}

/// The kind a block of `kind` is measured and drawn as.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Composite,
    BlockArrow,
    Leaf,
}

fn kind_of(kind: &str) -> Kind {
    if kind == "composite" {
        Kind::Composite
    } else if Shape::of(kind) == Shape::BlockArrow {
        Kind::BlockArrow
    } else {
        Kind::Leaf
    }
}

fn natural(block: &Block, label: Option<(f64, f64)>, padding: f64, pads: &Pads) -> Natural {
    let (lw, lh) = label.unwrap_or((0.0, 0.0));
    match kind_of(&block.kind) {
        Kind::Composite => match label {
            None => Natural::default(),
            Some((w, h)) => {
                let band = padding + h;
                Natural {
                    w,
                    h: band + padding,
                    dy: 0.0,
                    band,
                }
            }
        },
        Kind::BlockArrow => {
            let directions = block.directions.clone().unwrap_or_default();
            let s = block_arrow_size(&directions, lw, lh, padding);
            Natural {
                w: s.w,
                h: s.h,
                dy: 0.0,
                band: 0.0,
            }
        }
        Kind::Leaf => {
            let s = leaf_size(Shape::of(&block.kind), lw, lh, pads);
            Natural {
                w: s.w,
                h: s.h,
                dy: s.dy,
                band: 0.0,
            }
        }
    }
}

/// The measured grid: v12's root block and its tree, and the items in pre-order.
fn measure_grid<'a>(
    model: &'a BlockModel,
    fonts: &mut Fonts<'_>,
    measurer: &dyn Measurer,
    theme: &Theme,
    padding: f64,
    pads: &Pads,
) -> Result<(Vec<GNode>, Vec<Item<'a>>), TooLarge> {
    let mut nodes = vec![GNode {
        span: 1.0,
        columns: Some(model.columns),
        ..GNode::default()
    }];
    let mut items: Vec<Item<'a>> = Vec::new();
    let mut stack: Vec<(&'a Block, usize, Option<usize>)> = Vec::new();
    for b in model.blocks.iter().rev() {
        stack.push((b, 0, None));
    }
    while let Some((block, into, parent)) = stack.pop() {
        if block.kind == "space" {
            let cells = block.cells.unwrap_or(1) as usize;
            if nodes.len() + cells > MAX_GRID_CELLS {
                return Err(TooLarge);
            }
            for j in 0..cells {
                let g = nodes.len();
                nodes.push(GNode {
                    space: true,
                    span: 1.0,
                    ..GNode::default()
                });
                nodes[into].children.push(g);
                items.push(Item {
                    grid: g,
                    block,
                    id: format!("{}-{j}", block.id),
                    shape: Shape::Space,
                    parent,
                    label: None,
                    natural: Natural::default(),
                });
            }
            continue;
        }
        if nodes.len() >= MAX_GRID_CELLS {
            return Err(TooLarge);
        }
        let text = if block.is_composite() && block.label.is_empty() {
            None
        } else {
            let (f, bits) = fonts.of(block);
            Some(measure(
                (&block.label, block.markdown),
                &f,
                bits,
                measurer,
                theme,
            ))
        };
        let nat = natural(
            block,
            text.as_ref().map(|t| (t.width, t.height)),
            padding,
            pads,
        );
        let g = nodes.len();
        nodes.push(GNode {
            space: false,
            span: f64::from(block.span),
            columns: block.columns,
            band: nat.band,
            children: Vec::new(),
            w: nat.w,
            h: nat.h,
            x: 0.0,
            y: 0.0,
        });
        nodes[into].children.push(g);
        let index = items.len();
        items.push(Item {
            grid: g,
            block,
            id: block.id.clone(),
            shape: Shape::of(&block.kind),
            parent,
            label: text,
            natural: nat,
        });
        for c in block.children.iter().rev() {
            stack.push((c, g, Some(index)));
        }
    }
    Ok((nodes, items))
}

// ---- the grid ---------------------------------------------------------------------------

/// v12 `calculateBlockPosition`: the column and row of grid position `position`.
pub fn grid_position(columns: f64, position: f64) -> (f64, f64) {
    if columns <= 0.0 {
        return (position, 0.0);
    }
    if columns == 1.0 {
        return (0.0, position);
    }
    (position % columns, (position / columns).floor())
}

/// The grid position after a child of `span` columns at `position`.
pub fn grid_advance(columns: f64, position: f64, span: f64) -> f64 {
    position
        + if columns > 0.0 {
            jsnum::min(span, columns - position % columns)
        } else {
            span
        }
}

fn falsy(v: f64) -> bool {
    v == 0.0 || v.is_nan()
}

fn max_child_size(nodes: &[GNode], node: usize) -> (f64, f64) {
    let (mut mw, mut mh) = (0.0, 0.0);
    for &c in &nodes[node].children {
        let child = &nodes[c];
        if child.space {
            continue;
        }
        let per_column = child.w / child.span;
        if per_column > mw {
            mw = per_column;
        }
        if child.h > mh {
            mh = child.h;
        }
    }
    (mw, mh)
}

fn set_cells(nodes: &mut [GNode], node: usize, mw: f64, mh: f64, padding: f64) {
    let kids = nodes[node].children.clone();
    for c in kids {
        let child = &mut nodes[c];
        child.w = mw * child.span + padding * (child.span - 1.0);
        child.h = mh;
    }
}

fn finish(nodes: &mut [GNode], node: usize, max: (f64, f64), sibling: (f64, f64), padding: f64) {
    let (mw, mh) = max;
    let (sw, sh) = sibling;
    let columns = nodes[node].columns.unwrap_or(-1.0);
    let kids = nodes[node].children.clone();
    let num_items: f64 = kids.iter().map(|&c| nodes[c].span).sum();
    let count = kids.len() as f64;
    let x_size = if columns > 0.0 && columns < num_items {
        columns
    } else {
        count
    };
    let y_size = (num_items / x_size).ceil();
    let band = nodes[node].band;
    let mut width = x_size * (mw + padding) + padding;
    let mut height = y_size * (mh + padding) + padding + band;
    // Stretched independently to the sibling width and height (D817, #1194), the children
    // evened out along each stretched axis.
    if width < sw {
        width = sw;
        let cw = (sw - x_size * padding - padding) / x_size;
        for &c in &kids {
            nodes[c].w = cw;
        }
    }
    if height < sh {
        height = sh;
        // Never below 0 (D445): a label band (D444) taller than the sibling height leaves no
        // room.
        let ch = jsnum::max(0.0, (sh - band - y_size * padding - padding) / y_size);
        for &c in &kids {
            nodes[c].h = ch;
        }
    }
    let own = if falsy(nodes[node].w) {
        0.0
    } else {
        nodes[node].w
    };
    if width < own {
        width = own;
        let num = if columns > 0.0 {
            jsnum::min(count, columns)
        } else {
            count
        };
        let cw = (width - num * padding - padding) / num;
        for &c in &kids {
            nodes[c].w = cw;
        }
    }
    nodes[node].w = width;
    nodes[node].h = height;
}

struct Frame {
    node: usize,
    sibling: (f64, f64),
    next: usize,
    second: bool,
    max: (f64, f64),
}

/// Sizes every block of the tree: v12's `setBlockSizes(root)`, call for call, except that a
/// block with children is sized at most [`MAX_SIZINGS`] times.
fn size_grid(nodes: &mut [GNode], padding: f64) {
    let mut sizings = vec![0usize; nodes.len()];
    let mut stack: Vec<Frame> = Vec::new();
    let call = |nodes: &mut [GNode],
                sizings: &mut [usize],
                stack: &mut Vec<Frame>,
                node: usize,
                sibling: (f64, f64)| {
        let has_kids = !nodes[node].children.is_empty();
        if has_kids {
            if sizings[node] >= MAX_SIZINGS {
                return;
            }
            sizings[node] += 1;
        }
        if falsy(nodes[node].w) {
            nodes[node].w = sibling.0;
            nodes[node].h = sibling.1;
        }
        if has_kids {
            stack.push(Frame {
                node,
                sibling,
                next: 0,
                second: false,
                max: (0.0, 0.0),
            });
        }
    };
    nodes[0].w = 0.0;
    call(nodes, &mut sizings, &mut stack, 0, (0.0, 0.0));
    while let Some(top) = stack.last_mut() {
        let node = top.node;
        let len = nodes[node].children.len();
        if top.next < len {
            let kid = nodes[node].children[top.next];
            top.next += 1;
            let sibling = if top.second { top.max } else { (0.0, 0.0) };
            call(nodes, &mut sizings, &mut stack, kid, sibling);
        } else if !top.second {
            let max = max_child_size(nodes, node);
            top.max = max;
            top.second = true;
            top.next = 0;
            set_cells(nodes, node, max.0, max.1, padding);
        } else {
            let f = stack.pop().expect("a frame");
            finish(nodes, f.node, f.max, f.sibling, padding);
        }
    }
}

/// v12 `layoutBlocks(root)`: every block's centre, from the sizes, top down.
fn place_grid(nodes: &mut [GNode], padding: f64) {
    nodes[0].x = 0.0;
    nodes[0].y = 0.0;
    let mut order = Vec::with_capacity(nodes.len());
    let mut stack = vec![0usize];
    while let Some(n) = stack.pop() {
        order.push(n);
        for &c in nodes[n].children.iter().rev() {
            stack.push(c);
        }
    }
    for node in order {
        if nodes[node].children.is_empty() {
            continue;
        }
        let columns = nodes[node].columns.unwrap_or(-1.0);
        let kids = nodes[node].children.clone();
        let mut row_heights: Vec<Option<f64>> = Vec::new();
        let mut pos = 0.0;
        for &c in &kids {
            let (_, py) = grid_position(columns, pos);
            let py = py as usize;
            if row_heights.len() <= py {
                row_heights.resize(py + 1, None);
            }
            if nodes[c].h > row_heights[py].unwrap_or(0.0) {
                row_heights[py] = Some(nodes[c].h);
            }
            pos = grid_advance(columns, pos, nodes[c].span);
        }
        let mut row_offsets: Vec<Option<f64>> = vec![None; row_heights.len()];
        let mut offset = 0.0;
        for (row, h) in row_heights.iter().enumerate() {
            let Some(h) = h else { continue };
            row_offsets[row] = Some(offset);
            offset += h + padding;
        }
        let (nx, ny, nw, nh, band) = {
            let n = &nodes[node];
            (n.x, n.y, n.w, n.h, n.band)
        };
        let left = || {
            if falsy(nx) {
                -padding
            } else {
                let half = -nw / 2.0;
                nx + if falsy(half) { 0.0 } else { half }
            }
        };
        let mut start_x = left();
        let mut row_pos = 0.0;
        pos = 0.0;
        for &c in &kids {
            let (_, py) = grid_position(columns, pos);
            if py != row_pos {
                row_pos = py;
                start_x = left();
            }
            let pyi = py as usize;
            let child = &mut nodes[c];
            child.x = start_x + padding + child.w / 2.0;
            start_x = child.x + child.w / 2.0;
            let row_height = row_heights.get(pyi).copied().flatten().unwrap_or(child.h);
            let off = row_offsets.get(pyi).copied().flatten().unwrap_or(0.0);
            child.y = ny - nh / 2.0 + band + off + row_height / 2.0 + padding;
            pos = grid_advance(columns, pos, child.span);
        }
    }
}

// ---- placing ----------------------------------------------------------------------------

fn placed_block(item: &Item<'_>, nodes: &[GNode], padding: f64, pads: &Pads) -> Placed {
    let grid = &nodes[item.grid];
    let block = item.block;
    let cell = rect_at(grid.x, grid.y, grid.w, grid.h);
    let centre = Point {
        x: grid.x,
        y: grid.y,
    };
    let mut placed = Placed {
        id: item.id.clone(),
        ast: block.ast.clone(),
        kind: block.kind.clone(),
        shape: item.shape,
        parent: item.parent,
        span: grid.span,
        cell,
        centre,
        color_index: if block.is_composite() {
            block.color_index
        } else {
            None
        },
        bbox: cell,
        outline: None,
        label: None,
    };
    if block.kind == "space" {
        return placed;
    }
    let nat = item.natural;
    let (lw, lh) = item
        .label
        .as_ref()
        .map_or((0.0, 0.0), |l| (l.width, l.height));
    let (outline, offset) = match kind_of(&block.kind) {
        Kind::Composite => (
            Outline::Rect {
                width: grid.w,
                height: grid.h,
                rx: 0.0,
            },
            if item.label.is_some() {
                Point {
                    x: 0.0,
                    y: -grid.h / 2.0 + padding + lh / 2.0,
                }
            } else {
                Point { x: 0.0, y: 0.0 }
            },
        ),
        Kind::BlockArrow => {
            // v12 stretched the arrow to its cell only when it spans and the cell is wider. The
            // natural size holds the polygon's reach past its body (#1193); the body is drawn
            // without it.
            let directions = block.directions.clone().unwrap_or_default();
            let reach = 2.0 * block_arrow_reach(&directions, lw, lh, padding).0;
            let width = if f64::from(block.span) > 1.0 && grid.w > nat.w {
                grid.w - reach
            } else {
                nat.w - reach
            };
            (
                block_arrow_polygon(&directions, lw, lh, padding, width),
                Point { x: 0.0, y: 0.0 },
            )
        }
        Kind::Leaf => {
            let shape = Shape::of(&block.kind);
            let keep = keeps_size(shape);
            let w = if keep {
                nat.w
            } else {
                jsnum::max(nat.w, grid.w)
            };
            let h = if keep {
                nat.h
            } else {
                jsnum::max(nat.h, grid.h)
            };
            let rx = if block.kind == "round" {
                ROUND_RADIUS
            } else {
                0.0
            };
            (
                leaf_outline(shape, w, h, pads, rx),
                Point { x: 0.0, y: nat.dy },
            )
        }
    };
    let [x0, y0, x1, y1] = outline_extent(&outline);
    placed.bbox = Rect {
        x: grid.x + x0,
        y: grid.y + y0,
        width: x1 - x0,
        height: y1 - y0,
    };
    placed.outline = Some(outline);
    placed.label = item.label.as_ref().map(|l| PlacedLabel {
        text: l.clone(),
        rect: rect_at(grid.x + offset.x, grid.y + offset.y, l.width, l.height),
    });
    placed
}

fn clip_at(b: &Placed, dx: f64, dy: f64) -> Point {
    match &b.outline {
        Some(o) => {
            let p = clip_outline(o, dx, dy);
            Point {
                x: b.centre.x + p.x,
                y: b.centre.y + p.y,
            }
        }
        None => b.centre,
    }
}

fn edges_of(
    edges: &[BlockEdge],
    blocks: &[Placed],
    mut measure_label: impl FnMut(&BlockEdge) -> LabelBox,
) -> Vec<PlacedEdge> {
    let mut by_id: HashMap<&str, usize> = HashMap::new();
    for (i, b) in blocks.iter().enumerate() {
        if b.shape != Shape::Space {
            by_id.entry(b.id.as_str()).or_insert(i);
        }
    }
    let angle = (LOOP_ANGLE * std::f64::consts::PI) / 180.0;
    let mut out = Vec::new();
    for (k, e) in edges.iter().enumerate() {
        let (Some(&ai), Some(&bi)) = (by_id.get(e.start.as_str()), by_id.get(e.end.as_str()))
        else {
            continue;
        };
        let (a, b) = (&blocks[ai], &blocks[bi]);
        let (is_loop, points, middle) = if ai == bi {
            let u1 = Point {
                x: angle.sin(),
                y: -angle.cos(),
            };
            let u2 = Point {
                x: angle.cos(),
                y: -angle.sin(),
            };
            let s = clip_at(a, u1.x, u1.y);
            let t = clip_at(a, u2.x, u2.y);
            let c1 = Point {
                x: s.x + LOOP_REACH * u1.x,
                y: s.y + LOOP_REACH * u1.y,
            };
            let c2 = Point {
                x: t.x + LOOP_REACH * u2.x,
                y: t.y + LOOP_REACH * u2.y,
            };
            let (end, control) = (1.0 / 8.0, 3.0 / 8.0);
            let middle = Point {
                x: end * (s.x + t.x) + control * (c1.x + c2.x),
                y: end * (s.y + t.y) + control * (c1.y + c2.y),
            };
            (true, vec![s, c1, c2, t], middle)
        } else {
            let mut dx = b.centre.x - a.centre.x;
            let mut dy = b.centre.y - a.centre.y;
            // Not above 0, NaN included.
            let same = hypot(dx, dy).partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater);
            if same {
                dx = 0.0;
                dy = 1.0;
            }
            let s = clip_at(a, dx, dy);
            let t = if same {
                clip_at(b, dx, dy)
            } else {
                clip_at(b, -dx, -dy)
            };
            let mut middle = Point {
                x: (a.centre.x + b.centre.x) / 2.0,
                y: (a.centre.y + b.centre.y) / 2.0,
            };
            let along = |p: Point| (p.x - a.centre.x) * dx + (p.y - a.centre.y) * dy;
            let (ls, lm, lt) = (along(s), along(middle), along(t));
            if !(jsnum::min(ls, lt) <= lm && lm <= jsnum::max(ls, lt)) {
                middle = Point {
                    x: (s.x + t.x) / 2.0,
                    y: (s.y + t.y) / 2.0,
                };
            }
            (false, vec![s, middle, t], middle)
        };
        // The text plus the px profile's `labelPatch`, as the tag is drawn; a blank label draws
        // no tag and takes no room.
        let label = if e.label.is_empty() {
            None
        } else {
            let text = measure_label(e);
            (!naiad_core::shared::graph::blank(&text)).then(|| {
                let (px, py) = naiad_core::layout::units::PX_BUILDER.label_patch;
                let rect = rect_at(middle.x, middle.y, text.width + px, text.height + py);
                PlacedLabel { text, rect }
            })
        };
        out.push(PlacedEdge {
            edge: k,
            is_loop,
            points,
            label,
        });
    }
    out
}

fn bounds_of(blocks: &[Placed], edges: &[PlacedEdge]) -> Rect {
    let (mut x0, mut y0, mut x1, mut y1) = (
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    let mut add = |r: Rect| {
        x0 = jsnum::min(x0, r.x);
        y0 = jsnum::min(y0, r.y);
        x1 = jsnum::max(x1, r.x + r.width);
        y1 = jsnum::max(y1, r.y + r.height);
    };
    for b in blocks {
        if b.outline.is_none() {
            continue;
        }
        add(b.bbox);
        if let Some(l) = &b.label {
            add(l.rect);
        }
    }
    for e in edges {
        for p in &e.points {
            add(Rect {
                x: p.x,
                y: p.y,
                width: 0.0,
                height: 0.0,
            });
        }
        if let Some(l) = &e.label {
            add(l.rect);
        }
    }
    if x0 > x1 {
        (x0, y0, x1, y1) = (0.0, 0.0, 0.0, 0.0);
    }
    Rect {
        x: x0 - MARGIN,
        y: y0 - MARGIN,
        width: x1 - x0 + 2.0 * MARGIN,
        height: y1 - y0 + 2.0 * MARGIN,
    }
}

/// Lays out a block diagram in px at `padding` (already checked).
///
/// # Errors
///
/// [`TooLarge`] when the grid would have more than [`MAX_GRID_CELLS`] cells.
pub fn layout_block(
    model: &BlockModel,
    theme: &Theme,
    padding: f64,
    measurer: &dyn Measurer,
) -> Result<BlockLayout, TooLarge> {
    let pads = pads_of(theme, padding);
    let mut fonts = Fonts::new(model, theme);
    let (mut nodes, items) = measure_grid(model, &mut fonts, measurer, theme, padding, &pads)?;
    size_grid(&mut nodes, padding);
    place_grid(&mut nodes, padding);
    let blocks: Vec<Placed> = items
        .iter()
        .map(|item| placed_block(item, &nodes, padding, &pads))
        .collect();
    let base = fonts.base.clone();
    let mut edges = edges_of(&model.edges, &blocks, |e| {
        measure(
            (&e.label, e.markdown),
            &base,
            Style::default(),
            measurer,
            theme,
        )
    });
    crate::edge_label::clear_tags(&mut edges, &model.edges, &blocks, &arrowheads(theme));
    let bounds = bounds_of(&blocks, &edges);
    Ok(BlockLayout {
        blocks,
        edges,
        padding,
        bounds,
    })
}
