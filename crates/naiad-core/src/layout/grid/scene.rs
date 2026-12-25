// Ported from @mermaid-js/layout-grid 13.0.0, `src/scene.ts` and `src/title.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Every box a route has to mind, after placement: the nodes, the groups and the group titles,
//! with the group each is in.

use std::collections::HashMap;

use crate::jsnum::{cmp, max, min, sort_by};
use crate::layout::{LayoutGraph, LayoutGroup, Point, Size, title_align, title_low};

/// A box by its corners.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::layout) struct Rect {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

/// What a box of a [`Scene`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Node,
    Group,
    Title,
}

/// A box of the scene and the group around it (an index into [`Scene::boxes`]).
#[derive(Debug, Clone, Copy)]
pub(super) struct SceneBox {
    pub rect: Rect,
    pub kind: Kind,
    pub parent: Option<usize>,
}

/// The boxes of a placed graph: its groups, the outermost first, then their titles, then its
/// nodes.
#[derive(Debug, Default)]
pub(super) struct Scene<'a> {
    pub boxes: Vec<SceneBox>,
    /// The box of each node and group.
    pub at: HashMap<&'a str, usize>,
    /// The children of the top level, and then of each group box in order.
    pub children: Vec<(Option<usize>, Vec<usize>)>,
    /// The title box of each group box.
    pub titles: Vec<Option<usize>>,
}

/// A placed box: its centre and size, and a group's title centre.
#[derive(Debug, Clone, Copy, Default)]
pub(in crate::layout) struct Placed {
    pub at: Point,
    pub size: Size,
    pub title: Point,
}

/// The placed nodes and groups, in graph order.
#[derive(Debug, Default)]
pub(in crate::layout) struct PlacedBoxes {
    pub nodes: Vec<Placed>,
    pub groups: Vec<Placed>,
}

/// Centre of a group's title within a frame of `size`, `drop` from its band's edge and `inset`
/// from a side.
pub(in crate::layout) fn group_title_centre(
    g: &LayoutGroup,
    size: Size,
    drop: f64,
    inset: f64,
) -> Point {
    let reach = size.width / 2.0 - inset - g.title.map_or(0.0, |t| t.width) / 2.0;
    Point {
        x: size.width / 2.0 + title_align(g) * reach,
        y: if title_low(g) {
            size.height - drop
        } else {
            drop
        },
    }
}

/// The room a route keeps from a group's title (v12's label clearance).
const TITLE_ROOM: f64 = 6.0;

/// A group's title with [`TITLE_ROOM`] about it, as far as it is inside the group `g`.
fn title_wall(t: Rect, g: Rect) -> Rect {
    Rect {
        x0: max(g.x0, t.x0 - TITLE_ROOM),
        y0: max(g.y0, t.y0 - TITLE_ROOM),
        x1: min(g.x1, t.x1 + TITLE_ROOM),
        y1: min(g.y1, t.y1 + TITLE_ROOM),
    }
}

/// The box of size `s` about `p`.
pub(in crate::layout) fn rect_at(p: Point, s: Size) -> Rect {
    Rect {
        x0: p.x - s.width / 2.0,
        y0: p.y - s.height / 2.0,
        x1: p.x + s.width / 2.0,
        y1: p.y + s.height / 2.0,
    }
}

/// The indices of `depth` with the lowest (or, `inner`, the highest) depth first, stably.
pub(in crate::layout) fn by_depth(depth: &[usize], inner: bool) -> Vec<usize> {
    let mut order: Vec<usize> = (0..depth.len()).collect();
    if inner {
        order.sort_by_key(|&g| std::cmp::Reverse(depth[g]));
    } else {
        order.sort_by_key(|&g| depth[g]);
    }
    order
}

/// The scene of a placed graph; `depth` is each group's nesting depth, the outermost at 0.
pub(super) fn build_scene<'a>(
    graph: &'a LayoutGraph,
    placed: &PlacedBoxes,
    depth: &[usize],
) -> Scene<'a> {
    let mut s = Scene {
        children: vec![(None, Vec::new())],
        ..Scene::default()
    };
    let order = by_depth(depth, false);
    // A parent that is no group is the top level, as in placement. The groups come first in
    // `boxes`, so a group's children are at its index and one.
    let slot = |up: Option<usize>| up.map_or(0, |i| i + 1);
    for &k in &order {
        let (g, b) = (&graph.groups[k], &placed.groups[k]);
        let up = g.parent.as_deref().and_then(|p| s.at.get(p).copied());
        let i = s.boxes.len();
        s.at.insert(&g.id, i);
        s.children[slot(up)].1.push(i);
        s.children.push((Some(i), Vec::new()));
        s.boxes.push(SceneBox {
            rect: rect_at(b.at, b.size),
            kind: Kind::Group,
            parent: up,
        });
    }
    let groups = s.boxes.len();
    s.titles = vec![None; groups];
    for (i, &k) in order.iter().enumerate() {
        let Some(size) = graph.groups[k].title else {
            continue;
        };
        s.titles[i] = Some(s.boxes.len());
        s.boxes.push(SceneBox {
            rect: title_wall(rect_at(placed.groups[k].title, size), s.boxes[i].rect),
            kind: Kind::Title,
            parent: Some(i),
        });
    }
    for (n, b) in graph.nodes.iter().zip(&placed.nodes) {
        let up = n
            .parent
            .as_deref()
            .and_then(|p| s.at.get(p).copied())
            .filter(|&p| p < groups);
        let i = s.boxes.len();
        s.at.insert(&n.id, i);
        s.children[slot(up)].1.push(i);
        s.boxes.push(SceneBox {
            rect: rect_at(b.at, b.size),
            kind: Kind::Node,
            parent: up,
        });
    }
    s
}

impl Scene<'_> {
    /// The groups around box `i`, innermost first.
    pub fn around(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(self.boxes[i].parent, |&p| self.boxes[p].parent)
    }

    /// The title box of box `i`, when it is a group with a title.
    pub fn title(&self, i: usize) -> Option<usize> {
        self.titles.get(i).copied().flatten()
    }
}

/// Sorts numbers in order.
pub(super) fn sort_numbers(v: &mut [f64]) {
    sort_by(v, |a, b| cmp(a - b));
}
