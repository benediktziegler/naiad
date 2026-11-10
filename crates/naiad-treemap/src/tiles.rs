// Ported from @mermaid-js/diagram-treemap 13.0.0-alpha.1, `src/layout/tiles.ts` and
// `src/sum.ts`, which follow d3-hierarchy 3.1.2 (`hierarchy/index.js`, `hierarchy/sum.js`,
// `hierarchy/sort.js`, `treemap/index.js`, `treemap/squarify.js`, `treemap/dice.js`,
// `treemap/slice.js`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// d3: Copyright 2010-2026 Mike Bostock. ISC License (see THIRD_PARTY_NOTICES).

//! d3's `hierarchy` over a hidden root, then `sum`, `sort` and the squarified treemap with
//! v12's paddings. Tiles live in one arena, indexed from the root (0).

use naiad_core::{jsmath, jsnum};

use crate::model::Node;

/// d3's squarify ratio, the golden ratio.
fn golden_ratio() -> f64 {
    (1.0 + 5f64.sqrt()) / 2.0
}

/// The largest total weight tiled as it is: past it d3's arithmetic overflows, so the
/// weights are scaled down by a power of two (which changes no rectangle).
const MAX_TILE_WEIGHT_LOG2: f64 = 500.0;

/// v12's paddings: a node with children has a header band and a margin.
const PAD: f64 = 10.0;
const PAD_TOP: f64 = 25.0 + 10.0;

/// One node of d3's hierarchy.
#[derive(Debug, Clone)]
pub struct Tile<'m> {
    /// The model row (none for the hidden root).
    pub node: Option<&'m Node>,
    /// The depth: 0 for the hidden root.
    pub depth: usize,
    /// The parent tile.
    pub parent: Option<usize>,
    /// The child tiles, if any.
    pub children: Option<Vec<usize>>,
    /// d3's summed value.
    pub value: f64,
    /// The weight the tiling divides by.
    pub weight: f64,
    /// The rectangle.
    pub x0: f64,
    /// The rectangle.
    pub y0: f64,
    /// The rectangle.
    pub x1: f64,
    /// The rectangle.
    pub y1: f64,
}

/// The tiled hierarchy.
#[derive(Debug, Clone)]
pub struct Tiled<'m> {
    /// Every tile; 0 is the hidden root.
    pub tiles: Vec<Tile<'m>>,
    /// The tiles with children, breadth first.
    pub branches: Vec<usize>,
    /// The tiles without, in `eachBefore` order.
    pub leaves: Vec<usize>,
}

/// d3's `hierarchy`, `sum`, `sort` and `treemap` over `roots` on a `width` × `height` canvas.
pub fn tile_treemap(roots: &[Node], width: f64, height: f64, padding: f64) -> Tiled<'_> {
    let mut tiles = hierarchy(roots);
    let depth_first = each_before(&tiles, 0);
    sum(&mut tiles, &depth_first);
    for &t in &depth_first {
        if let Some(mut c) = tiles[t].children.take() {
            // Stable, descending by value (equal infinities compare equal).
            c.sort_by(|&a, &b| {
                tiles[b]
                    .value
                    .partial_cmp(&tiles[a].value)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            tiles[t].children = Some(c);
        }
    }
    let depth_first = each_before(&tiles, 0);
    position(&mut tiles, &depth_first, width, height, padding);
    let branches = breadth_first(&tiles)
        .into_iter()
        .filter(|&t| tiles[t].children.is_some())
        .collect();
    let leaves = depth_first
        .into_iter()
        .filter(|&t| tiles[t].children.is_none())
        .collect();
    Tiled {
        tiles,
        branches,
        leaves,
    }
}

fn tile<'m>(node: Option<&'m Node>, depth: usize, parent: Option<usize>) -> Tile<'m> {
    Tile {
        node,
        depth,
        parent,
        children: None,
        value: 0.0,
        weight: 0.0,
        x0: 0.0,
        y0: 0.0,
        x1: 0.0,
        y1: 0.0,
    }
}

/// `hierarchy(root)`: a node's children are its model children; an empty list is none.
fn hierarchy(roots: &[Node]) -> Vec<Tile<'_>> {
    let mut tiles = vec![tile(None, 0, None)];
    let mut stack: Vec<(usize, &[Node])> = vec![(0, roots)];
    while let Some((parent, rows)) = stack.pop() {
        if rows.is_empty() {
            continue;
        }
        let depth = tiles[parent].depth + 1;
        let mut children = Vec::with_capacity(rows.len());
        for row in rows {
            tiles.push(tile(Some(row), depth, Some(parent)));
            let child = tiles.len() - 1;
            stack.push((child, &row.children));
            children.push(child);
        }
        tiles[parent].children = Some(children);
    }
    tiles
}

/// d3's `eachBefore` order: a node, then each child's subtree in order.
fn each_before(tiles: &[Tile<'_>], root: usize) -> Vec<usize> {
    let mut out = Vec::with_capacity(tiles.len());
    let mut stack = vec![root];
    while let Some(t) = stack.pop() {
        out.push(t);
        if let Some(c) = &tiles[t].children {
            stack.extend(c.iter().rev());
        }
    }
    out
}

/// d3's node iterator (`descendants()`): level by level.
fn breadth_first(tiles: &[Tile<'_>]) -> Vec<usize> {
    let mut out = vec![0];
    let mut i = 0;
    while i < out.len() {
        if let Some(c) = &tiles[out[i]].children {
            out.extend(c.iter().copied());
        }
        i += 1;
    }
    out
}

/// d3's `+value || 0`.
fn js_number_or_zero(v: Option<f64>) -> f64 {
    match v {
        Some(x) if !x.is_nan() && x != 0.0 => x,
        _ => 0.0,
    }
}

/// `sum(d => d.value ?? 0)`: `+value || 0` plus the children's, last child first. The
/// weights add up the same way; past `2^500` every leaf weight is scaled by one power of two.
fn sum(tiles: &mut [Tile<'_>], depth_first: &[usize]) {
    let mut leaves = 0usize;
    let mut largest: f64 = 0.0;
    for &t in depth_first.iter().rev() {
        let own = js_number_or_zero(tiles[t].node.and_then(|n| n.value));
        let (value, weight) = match tiles[t].children.as_deref() {
            Some(c) => {
                let mut value = own;
                let mut weight = 0.0;
                for &k in c.iter().rev() {
                    value += tiles[k].value;
                    weight += tiles[k].weight;
                }
                (value, weight)
            }
            None => {
                let w = if own.is_finite() && own > 0.0 {
                    own
                } else {
                    0.0
                };
                largest = jsnum::max(largest, w);
                leaves += 1;
                (own, w)
            }
        };
        tiles[t].value = value;
        tiles[t].weight = weight;
    }
    if tiles[depth_first[0]].weight <= jsmath::pow(2.0, MAX_TILE_WEIGHT_LOG2) {
        return;
    }
    let exponent = MAX_TILE_WEIGHT_LOG2 - largest.log2().ceil() - (leaves as f64).log2().ceil();
    let scale = jsmath::pow(2.0, exponent);
    for &t in depth_first.iter().rev() {
        tiles[t].weight = match tiles[t].children.as_deref() {
            Some(c) => c.iter().fold(0.0, |s, &k| s + tiles[k].weight),
            None => tiles[t].weight * scale,
        };
    }
}

/// An area being tiled.
#[derive(Debug, Clone, Copy)]
struct Area {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

/// d3's `treemap(root)`: each node positioned in `eachBefore` order, then rounded.
fn position(tiles: &mut [Tile<'_>], depth_first: &[usize], width: f64, height: f64, padding: f64) {
    let root = depth_first[0];
    tiles[root].x0 = 0.0;
    tiles[root].y0 = 0.0;
    tiles[root].x1 = width;
    tiles[root].y1 = height;
    let inner = padding / 2.0;
    for &t in depth_first {
        let p = if tiles[t].depth == 0 { 0.0 } else { inner };
        let mut x0 = tiles[t].x0 + p;
        let mut y0 = tiles[t].y0 + p;
        let mut x1 = tiles[t].x1 - p;
        let mut y1 = tiles[t].y1 - p;
        if x1 < x0 {
            x0 = (x0 + x1) / 2.0;
            x1 = x0;
        }
        if y1 < y0 {
            y0 = (y0 + y1) / 2.0;
            y1 = y0;
        }
        tiles[t].x0 = x0;
        tiles[t].y0 = y0;
        tiles[t].x1 = x1;
        tiles[t].y1 = y1;
        if tiles[t].children.is_some() {
            let mut area = Area {
                x0: x0 + (PAD - inner),
                y0: y0 + (PAD_TOP - inner),
                x1: x1 - (PAD - inner),
                y1: y1 - (PAD - inner),
            };
            if area.x1 < area.x0 {
                area.x0 = (area.x0 + area.x1) / 2.0;
                area.x1 = area.x0;
            }
            if area.y1 < area.y0 {
                area.y0 = (area.y0 + area.y1) / 2.0;
                area.y1 = area.y0;
            }
            squarify(tiles, t, area);
        }
    }
    for &t in depth_first {
        let r = &mut tiles[t];
        r.x0 = jsnum::round(r.x0);
        r.y0 = jsnum::round(r.y0);
        r.x1 = jsnum::round(r.x1);
        r.y1 = jsnum::round(r.y1);
    }
}

/// `squarifyRatio(φ, parent, x0, y0, x1, y1)`, over `area`, which it uses up.
fn squarify(tiles: &mut [Tile<'_>], parent: usize, mut area: Area) {
    let nodes = tiles[parent].children.clone().unwrap_or_default();
    let n = nodes.len();
    let mut value = tiles[parent].weight;
    let ratio = golden_ratio();
    let mut i0 = 0;
    let mut i1 = 0;
    while i0 < n {
        let dx = area.x1 - area.x0;
        let dy = area.y1 - area.y0;
        // Find the next non-empty node.
        let mut sum_value;
        loop {
            sum_value = tiles[nodes[i1]].weight;
            i1 += 1;
            if !(sum_value == 0.0 || sum_value.is_nan()) || i1 >= n {
                break;
            }
        }
        let mut min_value = sum_value;
        let mut max_value = sum_value;
        let alpha = jsnum::max(dy / dx, dx / dy) / (value * ratio);
        let mut beta = sum_value * sum_value * alpha;
        let mut min_ratio = jsnum::max(max_value / beta, beta / min_value);
        // Keep adding nodes while the aspect ratio holds or improves.
        while i1 < n {
            let node_value = tiles[nodes[i1]].weight;
            sum_value += node_value;
            if node_value < min_value {
                min_value = node_value;
            }
            if node_value > max_value {
                max_value = node_value;
            }
            beta = sum_value * sum_value * alpha;
            let new_ratio = jsnum::max(max_value / beta, beta / min_value);
            if new_ratio > min_ratio {
                sum_value -= node_value;
                break;
            }
            min_ratio = new_ratio;
            i1 += 1;
        }
        let truthy = value != 0.0 && !value.is_nan();
        if dx < dy {
            let end = if truthy {
                area.y0 + (dy * sum_value) / value
            } else {
                area.y1
            };
            dice(tiles, &nodes[i0..i1], sum_value, Area { y1: end, ..area });
            if truthy {
                area.y0 = end;
            }
        } else {
            let end = if truthy {
                area.x0 + (dx * sum_value) / value
            } else {
                area.x1
            };
            slice(tiles, &nodes[i0..i1], sum_value, Area { x1: end, ..area });
            if truthy {
                area.x0 = end;
            }
        }
        value -= sum_value;
        i0 = i1;
    }
}

/// `row.value && (span / row.value)`.
fn per_unit(value: f64, span: f64) -> f64 {
    if value == 0.0 || value.is_nan() {
        value
    } else {
        span / value
    }
}

/// `treemapDice`: the row side by side in x.
fn dice(tiles: &mut [Tile<'_>], row: &[usize], value: f64, span: Area) {
    let k = per_unit(value, span.x1 - span.x0);
    let mut x = span.x0;
    for &t in row {
        tiles[t].y0 = span.y0;
        tiles[t].y1 = span.y1;
        tiles[t].x0 = x;
        x += tiles[t].weight * k;
        tiles[t].x1 = x;
    }
}

/// `treemapSlice`: the row stacked in y.
fn slice(tiles: &mut [Tile<'_>], row: &[usize], value: f64, span: Area) {
    let k = per_unit(value, span.y1 - span.y0);
    let mut y = span.y0;
    for &t in row {
        tiles[t].x0 = span.x0;
        tiles[t].x1 = span.x1;
        tiles[t].y0 = y;
        y += tiles[t].weight * k;
        tiles[t].y1 = y;
    }
}
