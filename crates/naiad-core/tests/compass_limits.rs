//! Behaviour upstream does not define: `compass` lays out large graphs without quadratic
//! blow-ups or recursion, and non-finite lengths are errors, not hangs.

use naiad_core::layout::compass::layout_compass;
use naiad_core::layout::{
    Dir, EdgeSides, LayoutEdge, LayoutGraph, LayoutGroup, LayoutNode, Padding, Side, Size,
};
use std::time::Instant;

fn node(i: usize, parent: Option<String>) -> LayoutNode {
    LayoutNode {
        id: format!("n{i}"),
        width: 80.0,
        height: 100.0,
        parent,
        anchor_y: Some(40.0),
        ..Default::default()
    }
}

fn edge(k: usize, a: usize, b: usize, s: Side, t: Side) -> LayoutEdge {
    LayoutEdge {
        id: format!("e{k}"),
        source: format!("n{a}"),
        target: format!("n{b}"),
        min_len: 1.0,
        label: k.is_multiple_of(3).then_some(Size {
            width: 40.0,
            height: 16.0,
        }),
        sides: EdgeSides {
            source: Some(s),
            target: Some(t),
        },
        ..Default::default()
    }
}

#[test]
fn long_chains_and_stars_lay_out() {
    let started = Instant::now();
    let n = 3_000;
    let sides = [Side::Left, Side::Right, Side::Top, Side::Bottom];
    let graph = LayoutGraph {
        direction: Dir::LR,
        nodes: (0..n).map(|i| node(i, None)).collect(),
        edges: (1..n)
            .map(|i| {
                // A chain that turns, and every tenth node hung off the first one.
                let a = if i.is_multiple_of(10) { 0 } else { i - 1 };
                edge(i, a, i, sides[i % 4], sides[(i / 4) % 4])
            })
            .collect(),
        ..Default::default()
    };
    let model = layout_compass(&graph).unwrap();
    assert_eq!(model.nodes.len(), n);
    assert!(model.width.is_finite() && model.height.is_finite());
    assert!(started.elapsed().as_secs() < 30, "{:?}", started.elapsed());
}

#[test]
fn deeply_nested_groups_lay_out() {
    let started = Instant::now();
    let depth = 500;
    let groups = (0..depth)
        .map(|g| LayoutGroup {
            id: format!("g{g}"),
            parent: (g > 0).then(|| format!("g{}", g - 1)),
            padding: Padding {
                top: 40.0,
                right: 40.0,
                bottom: 40.0,
                left: 40.0,
            },
            title: Some(Size {
                width: 30.0,
                height: 16.0,
            }),
            ..Default::default()
        })
        .collect();
    let nodes = (0..depth).map(|i| node(i, Some(format!("g{i}")))).collect();
    let edges = (1..depth)
        .map(|i| edge(i, i - 1, i, Side::Right, Side::Left))
        .collect();
    let graph = LayoutGraph {
        nodes,
        edges,
        groups,
        ..Default::default()
    };
    let model = layout_compass(&graph).unwrap();
    assert_eq!(model.groups.len(), depth);
    assert!(started.elapsed().as_secs() < 30, "{:?}", started.elapsed());
}

#[test]
fn non_finite_lengths_are_errors() {
    let mut graph = LayoutGraph {
        nodes: vec![node(0, None), node(1, None)],
        edges: vec![edge(0, 0, 1, Side::Right, Side::Left)],
        ..Default::default()
    };
    graph.edges[0].label = Some(Size {
        width: f64::INFINITY,
        height: 1.0,
    });
    assert!(layout_compass(&graph).is_err());
    graph.edges[0].label = None;
    graph.nodes[0].anchor_y = Some(f64::NAN);
    assert!(layout_compass(&graph).is_err());
}
