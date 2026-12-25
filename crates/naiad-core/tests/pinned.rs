//! What naiad's own `pinned` layout promises, on generated graphs: pinned nodes are exactly where
//! their pins put them, no other box lies on another, groups hold what is in them, and a route
//! runs through no box unless the layout says so.

use naiad_core::layout::pinned::{PIN_OVERLAP, layout_pinned};
use naiad_core::layout::{
    LayoutEdge, LayoutGraph, LayoutGroup, LayoutModel, LayoutNode, LayoutSpacing, Padding, Point,
    RoutePoint, Side, Size, layout,
};

/// xorshift: the same graphs on every run.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

fn graph(rng: &mut Rng) -> LayoutGraph {
    let groups = rng.below(4);
    let nodes = 1 + rng.below(14);
    let mut g = LayoutGraph {
        spacing: LayoutSpacing {
            node: 50.0,
            rank: 50.0,
            edge: 20.0,
        },
        diagram_padding: Some(8.0),
        ..LayoutGraph::default()
    };
    for k in 0..groups {
        g.groups.push(LayoutGroup {
            id: format!("g{k}"),
            parent: (k > 0 && rng.below(2) == 0).then(|| format!("g{}", rng.below(k))),
            padding: Padding {
                top: 8.0,
                right: 8.0,
                bottom: 8.0,
                left: 8.0,
            },
            title: (rng.below(3) > 0).then_some(Size {
                width: 60.0,
                height: 20.0,
            }),
            ..LayoutGroup::default()
        });
    }
    for k in 0..nodes {
        let (width, height) = (40.0 + rng.below(120) as f64, 30.0 + rng.below(60) as f64);
        g.nodes.push(LayoutNode {
            id: format!("n{k}"),
            width,
            height,
            parent: (groups > 0 && rng.below(2) == 0).then(|| format!("g{}", rng.below(groups))),
            pin: (rng.below(3) == 0).then(|| Point {
                x: rng.below(600) as f64 - 100.0 + width / 2.0,
                y: rng.below(500) as f64 - 100.0 + height / 2.0,
            }),
            ..LayoutNode::default()
        });
    }
    for k in 0..rng.below(2 * nodes) {
        g.edges.push(LayoutEdge {
            id: format!("e{k}"),
            source: format!("n{}", rng.below(nodes)),
            target: format!("n{}", rng.below(nodes)),
            label: (rng.below(3) == 0).then_some(Size {
                width: 40.0,
                height: 20.0,
            }),
            ..LayoutEdge::default()
        });
    }
    g
}

type Box4 = (f64, f64, f64, f64);

fn around(x: f64, y: f64, w: f64, h: f64) -> Box4 {
    (x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0)
}

fn over(a: Box4, b: Box4) -> bool {
    let e = 1e-6;
    a.0 + e < b.2 && b.0 + e < a.2 && a.1 + e < b.3 && b.1 + e < a.3
}

fn holds(a: Box4, b: Box4) -> bool {
    let e = 1e-6;
    a.0 <= b.0 + e && a.1 <= b.1 + e && a.2 + e >= b.2 && a.3 + e >= b.3
}

fn check(g: &LayoutGraph, m: &LayoutModel, seed: u64) {
    let warned = |code: &str| m.warnings.iter().any(|w| w.code == code);
    let node = |k: usize| {
        let n = &m.nodes[k];
        around(n.x, n.y, n.width, n.height)
    };
    let group = |k: usize| {
        let n = &m.groups[k];
        around(n.x, n.y, n.width, n.height)
    };
    let index = |id: &Option<String>| {
        id.as_ref()
            .and_then(|id| g.groups.iter().position(|g| g.id == *id))
    };
    // Pins of one container are as far from each other as the author put them.
    for (a, p) in g.nodes.iter().enumerate() {
        for (b, q) in g.nodes.iter().enumerate().skip(a + 1) {
            if p.parent != q.parent {
                continue;
            }
            if let (Some(u), Some(v)) = (p.pin, q.pin) {
                let dx = (m.nodes[b].x - m.nodes[a].x) - (v.x - u.x);
                let dy = (m.nodes[b].y - m.nodes[a].y) - (v.y - u.y);
                assert!(dx.abs() < 1e-6 && dy.abs() < 1e-6, "seed {seed}: {a} {b}");
            } else {
                assert!(!over(node(a), node(b)), "seed {seed}: n{a} is on n{b}");
            }
        }
        for (k, h) in g.groups.iter().enumerate() {
            if h.parent == p.parent {
                assert!(!over(node(a), group(k)), "seed {seed}: n{a} is on g{k}");
            }
        }
        if let Some(k) = index(&p.parent) {
            assert!(holds(group(k), node(a)), "seed {seed}: n{a} is out of g{k}");
        }
    }
    for (k, h) in g.groups.iter().enumerate() {
        if let Some(up) = index(&h.parent) {
            assert!(holds(group(up), group(k)), "seed {seed}: g{k}");
        }
    }
    if warned(PIN_OVERLAP) || warned("PINNED_ROUTE_DIRECT") {
        return;
    }
    for (e, r) in g.edges.iter().zip(&m.edges) {
        assert!(r.points.len() > 1, "seed {seed}: {} has no route", e.id);
        if e.source == e.target {
            continue;
        }
        for p in r.points.windows(2) {
            assert!(
                (p[0].x - p[1].x).abs() < 1e-6 || (p[0].y - p[1].y).abs() < 1e-6,
                "seed {seed}: {} is slanted",
                e.id
            );
            let run = (
                p[0].x.min(p[1].x),
                p[0].y.min(p[1].y),
                p[0].x.max(p[1].x),
                p[0].y.max(p[1].y),
            );
            for k in 0..g.nodes.len() {
                let b = node(k);
                let through = run.0 < b.2 - 1e-6
                    && b.0 + 1e-6 < run.2
                    && run.1 < b.3 - 1e-6
                    && b.1 + 1e-6 < run.3;
                assert!(!through, "seed {seed}: {} runs through n{k}", e.id);
            }
        }
    }
}

/// How many pairs of edges between different nodes run on top of each other for a stretch.
fn shared_lines(g: &LayoutGraph, m: &LayoutModel) -> usize {
    let runs: Vec<(usize, bool, f64, f64, f64)> = m
        .edges
        .iter()
        .enumerate()
        .flat_map(|(k, e)| {
            e.points.windows(2).map(move |p| {
                let level = (p[0].y - p[1].y).abs() < 1e-6;
                let (at, u, v) = if level {
                    (p[0].y, p[0].x, p[1].x)
                } else {
                    (p[0].x, p[0].y, p[1].y)
                };
                (k, level, at, u.min(v), u.max(v))
            })
        })
        .collect();
    let apart = |a: usize, b: usize| {
        let (a, b) = (&g.edges[a], &g.edges[b]);
        [&a.source, &a.target]
            .iter()
            .all(|e| **e != b.source && **e != b.target)
    };
    let mut pairs = std::collections::BTreeSet::new();
    for (i, a) in runs.iter().enumerate() {
        for b in &runs[i + 1..] {
            if a.1 == b.1
                && (a.2 - b.2).abs() < 0.5
                && a.4.min(b.4) - a.3.max(b.3) > 1.0
                && a.0 != b.0
                && apart(a.0, b.0)
            {
                pairs.insert((a.0, b.0));
            }
        }
    }
    pairs.len()
}

#[test]
fn generated_graphs_keep_the_promises() {
    let mut clear = 0;
    let (mut shared, mut edges) = (0, 0);
    for seed in 1..=600u64 {
        let g = graph(&mut Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15)));
        let m = layout_pinned(&g).unwrap();
        if g.nodes.iter().any(|n| n.pin.is_some()) {
            check(&g, &m, seed);
            if m.warnings.is_empty() {
                clear += 1;
                edges += g.edges.len();
                shared += shared_lines(&g, &m);
            }
        }
        assert_eq!(m, layout_pinned(&g).unwrap());
    }
    // Random pins often lie on each other; enough of the rest must be drawn without a warning.
    assert!(clear > 150, "{clear}");
    assert!(edges > 1_000, "{edges}");
    assert_eq!(shared, 0, "lines of unrelated edges lie on each other");
}

#[test]
fn routes_keep_to_their_sides_and_points() {
    const SIDES: [Side; 4] = [Side::Left, Side::Right, Side::Top, Side::Bottom];
    let (mut sides, mut points, mut ignored) = (0, 0, 0);
    for seed in 1..=400u64 {
        let rng = &mut Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut g = graph(rng);
        // Pins that never lie on each other, on a grid of cells larger than any node.
        for (k, n) in g.nodes.iter_mut().enumerate() {
            n.pin = n.pin.map(|_| Point {
                x: 260.0 * (k % 4) as f64 + n.width / 2.0,
                y: 200.0 * (k / 4) as f64 + n.height / 2.0,
            });
        }
        let boxes_only = layout_pinned(&g).unwrap();
        for e in &mut g.edges {
            if rng.below(3) == 0 {
                e.sides.source = Some(SIDES[rng.below(4)]);
            }
            if rng.below(3) == 0 {
                e.sides.target = Some(SIDES[rng.below(4)]);
            }
            for _ in 0..rng.below(5).saturating_sub(2) {
                e.via.push(Point {
                    x: rng.below(1_000) as f64 - 60.0,
                    y: rng.below(800) as f64 - 60.0,
                });
            }
        }
        let m = layout_pinned(&g).unwrap();
        assert_eq!(m, layout_pinned(&g).unwrap());
        for k in 0..g.nodes.len() {
            let from = |m: &LayoutModel| (m.nodes[k].x - m.nodes[0].x, m.nodes[k].y - m.nodes[0].y);
            let (a, b) = (from(&m), from(&boxes_only));
            assert!(
                (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6,
                "seed {seed}: the paths moved n{k}"
            );
        }
        if m.warnings.iter().any(|w| w.code.starts_with("PINNED_")) {
            ignored += 1;
            continue;
        }
        check(&g, &m, seed);
        // Where the top level starts, from any node pinned there.
        let top = g.nodes.iter().zip(&m.nodes).find_map(|(n, at)| {
            let pin = n.pin.filter(|_| n.parent.is_none())?;
            Some((at.x - pin.x, at.y - pin.y))
        });
        let on = |k: usize, p: RoutePoint, side: Side| {
            let n = &m.nodes[k];
            let b = around(n.x, n.y, n.width, n.height);
            let off = match side {
                Side::Left => p.x - b.0,
                Side::Right => p.x - b.2,
                Side::Top => p.y - b.1,
                Side::Bottom => p.y - b.3,
            };
            off.abs() < 1e-6
        };
        let index = |id: &str| g.nodes.iter().position(|n| n.id == id).unwrap();
        for (e, r) in g.edges.iter().zip(&m.edges) {
            let (s, t) = (index(&e.source), index(&e.target));
            if let Some(side) = e.sides.source {
                assert!(on(s, r.points[0], side), "seed {seed}: {} {side:?}", e.id);
                sides += 1;
            }
            if let Some(side) = e.sides.target {
                let last = r.points[r.points.len() - 1];
                assert!(on(t, last, side), "seed {seed}: {} {side:?}", e.id);
                sides += 1;
            }
            let Some(start) =
                top.filter(|_| g.nodes[s].parent.is_none() || g.nodes[t].parent.is_none())
            else {
                continue;
            };
            for v in &e.via {
                let p = (start.0 + v.x, start.1 + v.y);
                let met = r.points.windows(2).any(|w| {
                    p.0 >= w[0].x.min(w[1].x) - 1e-6
                        && p.0 <= w[0].x.max(w[1].x) + 1e-6
                        && p.1 >= w[0].y.min(w[1].y) - 1e-6
                        && p.1 <= w[0].y.max(w[1].y) + 1e-6
                });
                assert!(met, "seed {seed}: {} misses {p:?}: {:?}", e.id, r.points);
                points += 1;
            }
        }
    }
    println!("sides {sides}, points {points}, ignored {ignored}");
    assert!(sides > 200 && points > 30, "{sides} {points}");
}

#[test]
fn a_graph_without_pins_is_what_layered_draws() {
    for seed in 1..=50u64 {
        let mut g = graph(&mut Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15)));
        for n in &mut g.nodes {
            n.pin = None;
        }
        assert_eq!(layout_pinned(&g).unwrap(), layout(&g).unwrap());
    }
}

#[test]
fn many_pins_on_one_spot_do_not_take_long() {
    let mut g = LayoutGraph::default();
    for k in 0..3_000 {
        g.nodes.push(LayoutNode {
            id: format!("n{k}"),
            width: 40.0,
            height: 30.0,
            pin: (k % 2 == 0).then(Point::default),
            ..LayoutNode::default()
        });
    }
    let start = std::time::Instant::now();
    layout_pinned(&g).unwrap();
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
}
