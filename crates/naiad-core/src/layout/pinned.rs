//! The `pinned` engine, naiad's own (Mermaid has none; see "naiad's own layouts" in AGENTS.md):
//! `layered` lays the graph out, every node the author pinned (`A@{ x: 40, y: 120 }`, Mermaid's
//! own syntax) goes exactly where the pin says, a box a pinned one lands on moves aside, groups
//! grow round what is in them, and the grid engine's router draws the edges round the boxes, by
//! the sides and through the points the author gives them (`e@{ from: right, via: [[200, 40]] }`).
//!
//! A pin names the top left corner. At the top level it counts from the corner of the drawing's
//! content; in a group, from the corner of the room for the group's content. The drawing starts
//! at the diagram padding whatever the pins are, so only where they are to each other matters.

use std::collections::{HashMap, HashSet};

use super::grid::{
    Nesting, Placed, PlacedBoxes, Rect, by_depth, draw_placed, group_title_centre, nesting,
};
use super::{
    EdgeSides, LayoutEdge, LayoutError, LayoutGraph, LayoutModel, Point, Size, layout, title_low,
};
use crate::jsnum::{cmp, max, min, sort_by};
use crate::{Diagnostic, Range};

/// Two pinned nodes that lie on each other.
pub const PIN_OVERLAP: &str = "PINNED_NODES_OVERLAP";

/// The least and the most room between a pinned box and one that moves out of its way: enough
/// for a line between them, and no more than what the layout leaves between ranks.
const GAP: (f64, f64) = (24.0, 48.0);
/// The least padding of a group that is laid out again, so that lines run clear of its border.
const PADDING: f64 = 16.0;

/// A box that a container holds, in the container's coordinates.
#[derive(Debug, Clone, Copy)]
struct Item {
    /// A node, or a group past the last node.
    at: usize,
    rect: Rect,
    pinned: bool,
    /// Whether it is a group that is no longer as `layered` made it.
    grown: bool,
}

/// A group laid out: its box about the corner of its content, and its title's centre from the
/// box's corner.
#[derive(Debug, Clone, Copy)]
struct Group {
    rect: Rect,
    title: Point,
    /// Whether it differs from what `layered` made of it.
    changed: bool,
}

fn moved(r: Rect, by: Point) -> Rect {
    Rect {
        x0: r.x0 + by.x,
        y0: r.y0 + by.y,
        x1: r.x1 + by.x,
        y1: r.y1 + by.y,
    }
}

fn box_at(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        x0: x - width / 2.0,
        y0: y - height / 2.0,
        x1: x + width / 2.0,
        y1: y + height / 2.0,
    }
}

/// The box around both.
fn around(a: Rect, b: Rect) -> Rect {
    Rect {
        x0: min(a.x0, b.x0),
        y0: min(a.y0, b.y0),
        x1: max(a.x1, b.x1),
        y1: max(a.y1, b.y1),
    }
}

/// Whether two boxes are closer than `gap` on both axes.
fn clash(a: &Rect, b: &Rect, gap: f64) -> bool {
    a.x0 < b.x1 + gap && b.x0 < a.x1 + gap && a.y0 < b.y1 + gap && b.y0 < a.y1 + gap
}

/// The smallest move of `r` to the right, down, left or up that takes it `gap` clear of every
/// box in `placed`.
fn aside(r: &Rect, placed: &[Item], gap: f64) -> Point {
    let mut best: Option<(f64, Point)> = None;
    for (level, back) in [(true, false), (false, false), (true, true), (false, true)] {
        // The boxes in the way, as spans along the move with the way ahead growing.
        let span = |b: &Rect| {
            let (lo, hi) = if level { (b.x0, b.x1) } else { (b.y0, b.y1) };
            if back { (-hi, -lo) } else { (lo, hi) }
        };
        let mut spans: Vec<(f64, f64)> = placed
            .iter()
            .filter(|p| {
                let b = &p.rect;
                if level {
                    r.y0 < b.y1 + gap && b.y0 < r.y1 + gap
                } else {
                    r.x0 < b.x1 + gap && b.x0 < r.x1 + gap
                }
            })
            .map(|p| span(&p.rect))
            .collect();
        sort_by(&mut spans, |a, b| cmp(a.0 - b.0));
        let (from, to) = span(r);
        let mut by = 0.0;
        for (lo, hi) in spans {
            if lo >= to + by + gap {
                break;
            }
            if hi + gap > from + by {
                by = hi + gap - from;
            }
        }
        if best.is_none_or(|(least, _)| by < least) {
            let by_signed = if back { -by } else { by };
            let step = if level {
                Point {
                    x: by_signed,
                    y: 0.0,
                }
            } else {
                Point {
                    x: 0.0,
                    y: by_signed,
                }
            };
            best = Some((by, step));
        }
    }
    best.map_or_else(Point::default, |(_, step)| step)
}

/// Moves the boxes that no pin holds out of the way of the pinned ones, those `layered` put
/// first going first, and says which pinned nodes lie on each other.
fn settle(items: &mut [Item], gap: f64, overlaps: &mut Overlaps) {
    let mut order: Vec<usize> = (0..items.len()).collect();
    sort_by(&mut order, |&a, &b| {
        let (a, b) = (&items[a], &items[b]);
        b.pinned
            .cmp(&a.pinned)
            .then(cmp(a.rect.y0 - b.rect.y0))
            .then(cmp(a.rect.x0 - b.rect.x0))
    });
    // The pinned boxes, the moved ones and the groups that grew keep `gap` about them; the others are as far from each
    // other as `layered` put them.
    let mut firm: Vec<Item> = Vec::new();
    let mut kept: Vec<Item> = Vec::new();
    for k in order {
        let item = items[k];
        if item.pinned {
            for other in &firm {
                if clash(&item.rect, &other.rect, 0.0) {
                    overlaps.add(other.at, item.at);
                }
            }
            firm.push(item);
            continue;
        }
        let room = if item.grown { gap } else { 0.0 };
        if firm.iter().any(|f| clash(&item.rect, &f.rect, gap))
            || kept.iter().any(|f| clash(&item.rect, &f.rect, room))
        {
            let all: Vec<Item> = firm.iter().chain(&kept).copied().collect();
            items[k].rect = moved(item.rect, aside(&item.rect, &all, gap));
            firm.push(items[k]);
        } else if item.grown {
            firm.push(item);
        } else {
            kept.push(item);
        }
    }
}

/// Whether the author says how the route of `e` runs.
fn controlled(e: &LayoutEdge) -> bool {
    e.sides != EdgeSides::default() || !e.via.is_empty()
}

/// Lays `graph` out with its pins and path controls. A graph without any is what `layered`
/// makes of it; path controls alone move no box.
///
/// # Errors
///
/// [`LayoutError`] when the graph is malformed.
pub fn layout_pinned(graph: &LayoutGraph) -> Result<LayoutModel, LayoutError> {
    let paths = graph.edges.iter().any(controlled);
    let base = if paths {
        // `layered` would take the sides as hints and place boxes by them.
        let mut plain = graph.clone();
        for e in &mut plain.edges {
            e.sides = EdgeSides::default();
        }
        layout(&plain)?
    } else {
        layout(graph)?
    };
    if !paths && graph.nodes.iter().all(|n| n.pin.is_none()) {
        return Ok(base);
    }
    let nested = nesting(graph)?;
    let mut warnings = Vec::new();
    let (placed, starts) = place(graph, &base, &nested, &mut warnings);
    let via = points(graph, &nested, &starts);
    let mut model = draw_placed(graph, &placed, &nested.depth, &via, &mut warnings)?;
    model.warnings = warnings;
    Ok(model)
}

/// The points each edge is to run through, in the drawing: the author counts them from the
/// corner of the innermost group around both ends, as the pins in it.
fn points(graph: &LayoutGraph, nested: &Nesting, starts: &[Point]) -> Vec<Vec<Point>> {
    let top = graph.groups.len();
    if graph.edges.iter().all(|e| e.via.is_empty()) {
        return vec![Vec::new(); graph.edges.len()];
    }
    let holder: HashMap<&str, Option<usize>> = graph
        .nodes
        .iter()
        .map(|n| n.id.as_str())
        .zip(nested.nodes.iter().copied())
        .chain(
            graph
                .groups
                .iter()
                .map(|g| g.id.as_str())
                .zip(nested.groups.iter().copied()),
        )
        .collect();
    let around = |id: &str| {
        let first = holder.get(id).copied().flatten();
        std::iter::successors(first, |&g| nested.groups[g])
    };
    graph
        .edges
        .iter()
        .map(|e| {
            if e.via.is_empty() {
                return Vec::new();
            }
            let theirs: HashSet<usize> = around(&e.target).collect();
            let c = around(&e.source)
                .find(|g| theirs.contains(g))
                .unwrap_or(top);
            let at = |p: &Point| Point {
                x: starts[c].x + p.x,
                y: starts[c].y + p.y,
            };
            e.via.iter().map(at).collect()
        })
        .collect()
}

/// Every box at its final place, and where the content of each container starts (the top level
/// last).
fn place(
    graph: &LayoutGraph,
    base: &LayoutModel,
    nested: &Nesting,
    warnings: &mut Vec<Diagnostic>,
) -> (PlacedBoxes, Vec<Point>) {
    let nodes = graph.nodes.len();
    let top = graph.groups.len();
    let gap = min(graph.spacing.node, graph.spacing.rank).clamp(GAP.0, GAP.1);
    let mut held: Vec<Vec<usize>> = vec![Vec::new(); top + 1];
    for (k, c) in nested.nodes.iter().enumerate() {
        held[c.unwrap_or(top)].push(k);
    }
    for (k, c) in nested.groups.iter().enumerate() {
        held[c.unwrap_or(top)].push(nodes + k);
    }
    // What each container holds in what `layered` drew; pins count from its corner.
    let contents: Vec<Rect> = (0..=top)
        .map(|c| {
            let boxes = held[c].iter().map(|&at| match at.checked_sub(nodes) {
                None => {
                    let b = &base.nodes[at];
                    box_at(b.x, b.y, b.width, b.height)
                }
                Some(g) => {
                    let b = &base.groups[g];
                    box_at(b.x, b.y, b.width, b.height)
                }
            });
            boxes.reduce(around).unwrap_or_else(|| {
                let at = base.groups.get(c).map_or((0.0, 0.0), |b| (b.x, b.y));
                box_at(at.0, at.1, 0.0, 0.0)
            })
        })
        .collect();
    let corner_of = |c: usize| Point {
        x: contents[c].x0,
        y: contents[c].y0,
    };
    let mut groups: Vec<Option<Group>> = vec![None; top];
    let mut items: Vec<Vec<Item>> = vec![Vec::new(); top + 1];
    let mut overlaps = Overlaps::default();
    for c in by_depth(&nested.depth, true).into_iter().chain([top]) {
        let corner = corner_of(c);
        let local = |r: Rect| {
            moved(
                r,
                Point {
                    x: -corner.x,
                    y: -corner.y,
                },
            )
        };
        let mut changed = false;
        let mut inside: Vec<Item> = held[c]
            .iter()
            .map(|&at| {
                let mut grown = false;
                let (rect, pinned) = if at < nodes {
                    let (n, b) = (&graph.nodes[at], &base.nodes[at]);
                    match n.pin {
                        Some(p) => (box_at(p.x, p.y, n.width, n.height), true),
                        None => (local(box_at(b.x, b.y, n.width, n.height)), false),
                    }
                } else {
                    let g = groups[at - nodes].as_ref();
                    grown = g.is_some_and(|g| g.changed);
                    let rect = g.map_or_else(|| box_at(0.0, 0.0, 0.0, 0.0), |g| g.rect);
                    (local(moved(rect, corner_of(at - nodes))), false)
                };
                changed |= pinned || grown;
                Item {
                    at,
                    rect,
                    pinned,
                    grown,
                }
            })
            .collect();
        if changed {
            settle(&mut inside, gap, &mut overlaps);
        }
        if c < top {
            groups[c] = Some(if changed {
                grown(graph, base, c, contents[c], &inside)
            } else {
                let b = &base.groups[c];
                let rect = box_at(b.x, b.y, b.width, b.height);
                Group {
                    rect: local(rect),
                    title: Point {
                        x: b.title.x - rect.x0,
                        y: b.title.y - rect.y0,
                    },
                    changed: false,
                }
            });
        }
        items[c] = inside;
    }
    overlaps.warn(graph, warnings);

    let mut out = PlacedBoxes {
        nodes: vec![Placed::default(); nodes],
        groups: vec![Placed::default(); top],
    };
    // Where the content of each container starts in the drawing.
    let mut starts = vec![Point::default(); top + 1];
    for c in [top].into_iter().chain(by_depth(&nested.depth, false)) {
        for item in &items[c] {
            let r = moved(item.rect, starts[c]);
            let size = Size {
                width: r.x1 - r.x0,
                height: r.y1 - r.y0,
            };
            let at = Point {
                x: (r.x0 + r.x1) / 2.0,
                y: (r.y0 + r.y1) / 2.0,
            };
            if item.at < nodes {
                let n = &graph.nodes[item.at];
                out.nodes[item.at] = Placed {
                    at,
                    size: Size {
                        width: n.width,
                        height: n.height,
                    },
                    title: Point::default(),
                };
            } else if let Some(g) = &groups[item.at - nodes] {
                starts[item.at - nodes] = Point {
                    x: r.x0 - g.rect.x0,
                    y: r.y0 - g.rect.y0,
                };
                out.groups[item.at - nodes] = Placed {
                    at,
                    size,
                    title: Point {
                        x: r.x0 + g.title.x,
                        y: r.y0 + g.title.y,
                    },
                };
            }
        }
    }
    (out, starts)
}

/// Group `c` about its new content: everything in it, and the corner its pins count from. `was`
/// is its content in `base`, which shows the room its title needs.
fn grown(graph: &LayoutGraph, base: &LayoutModel, c: usize, was: Rect, inside: &[Item]) -> Group {
    let (g, b) = (&graph.groups[c], &base.groups[c]);
    let mut r = box_at(0.0, 0.0, 0.0, 0.0);
    for item in inside {
        r = around(r, item.rect);
    }
    let (left, right) = (max(g.padding.left, PADDING), max(g.padding.right, PADDING));
    let above = max(was.y0 - (b.y - b.height / 2.0), PADDING);
    let below = max(b.y + b.height / 2.0 - was.y1, PADDING);
    let title = g.title.map_or(0.0, |t| t.width) + left + right;
    r = Rect {
        x0: r.x0 - left,
        y0: r.y0 - above,
        x1: max(r.x1 + right, r.x0 - left + title),
        y1: r.y1 + below,
    };
    let size = Size {
        width: r.x1 - r.x0,
        height: r.y1 - r.y0,
    };
    // As far from the border of its side as `layered` put it.
    let drop = if title_low(g) {
        b.y + b.height / 2.0 - b.title.y
    } else {
        b.title.y - (b.y - b.height / 2.0)
    };
    Group {
        rect: r,
        title: group_title_centre(g, size, drop, left),
        changed: true,
    }
}

/// The pinned pairs that lie on each other: how many, and the first by their place in the graph.
#[derive(Debug, Default)]
struct Overlaps {
    count: usize,
    first: Option<(usize, usize)>,
}

impl Overlaps {
    fn add(&mut self, a: usize, b: usize) {
        let pair = (a.min(b), a.max(b));
        self.count += 1;
        self.first = Some(self.first.map_or(pair, |f| f.min(pair)));
    }

    fn warn(&self, graph: &LayoutGraph, warnings: &mut Vec<Diagnostic>) {
        let Some((a, b)) = self.first else { return };
        let more = match self.count - 1 {
            0 => String::new(),
            1 => ", and so does 1 more pair".to_owned(),
            n => format!(", and so do {n} more pairs"),
        };
        warnings.push(Diagnostic::warning(
            PIN_OVERLAP,
            format!(
                "The pinned nodes \"{}\" and \"{}\" lie on each other{more}. They stay where their x and y put them.",
                graph.nodes[a].id, graph.nodes[b].id
            ),
            Range::default(),
        ));
    }
}
