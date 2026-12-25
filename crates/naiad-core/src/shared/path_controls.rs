//! Path controls, naiad's own edge data for its `pinned` layout (Mermaid reads the same source and
//! ignores them): `e1@{ from: right, to: top, via: [[300, 40], [300, 200]] }`.

use crate::layout::{EdgeSides, GraphEngine, LayoutGraph, Point, Side};
use crate::yaml::{YamlMap, YamlValue, get};
use crate::{Diagnostic, Range};

/// The most points one edge may run through.
const MOST: usize = 32;

/// How an author wants an edge to run.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PathControls {
    /// The sides it leaves (`from`) and reaches (`to`) its nodes by.
    pub sides: EdgeSides,
    /// The points it runs through, in order.
    pub via: Vec<Point>,
    /// What could not be read, each as the key and what it takes.
    problems: Vec<(&'static str, &'static str)>,
}

fn side(v: &YamlValue) -> Option<Side> {
    match v {
        YamlValue::String(s) => match s.as_str() {
            "left" => Some(Side::Left),
            "right" => Some(Side::Right),
            "top" => Some(Side::Top),
            "bottom" => Some(Side::Bottom),
            _ => None,
        },
        _ => None,
    }
}

fn point(v: &YamlValue) -> Option<Point> {
    let number = |v: &YamlValue| match v {
        YamlValue::Number(n) if n.abs() <= 1e9 => Some(*n),
        _ => None,
    };
    match v {
        YamlValue::Seq(xy) if xy.len() == 2 => Some(Point {
            x: number(&xy[0])?,
            y: number(&xy[1])?,
        }),
        _ => None,
    }
}

/// `[[x, y], …]`, or `[x, y]` for one point.
fn points(v: &YamlValue) -> Option<Vec<Point>> {
    if let Some(one) = point(v) {
        return Some(vec![one]);
    }
    match v {
        YamlValue::Seq(all) if all.len() <= MOST => all.iter().map(point).collect(),
        _ => None,
    }
}

impl PathControls {
    /// Reads the keys an edge's `@{ … }` block has; a later block replaces only its own keys.
    pub fn read(&mut self, data: &YamlMap) {
        for (key, end) in [
            ("from", &mut self.sides.source),
            ("to", &mut self.sides.target),
        ] {
            if let Some(v) = get(data, key) {
                match side(v) {
                    Some(s) => *end = Some(s),
                    None => self.problems.push((key, "left, right, top or bottom")),
                }
            }
        }
        if let Some(v) = get(data, "via") {
            match points(v) {
                Some(mut p) => {
                    p.dedup();
                    self.via = p;
                }
                None => self.problems.push((
                    "via",
                    "a list of at most 32 points, such as [[300, 40], [300, 200]]",
                )),
            }
        }
    }
}

/// Puts the controls of a diagram's edges, by edge id, on `graph` when `pinned` draws it, and
/// warns `EDGE_PATH_INVALID` for what could not be read. Any other layout ignores them without
/// a word, as Mermaid does.
pub fn apply_path_controls<'a>(
    graph: &mut LayoutGraph,
    engine: &GraphEngine,
    controls: impl Iterator<Item = (&'a str, &'a PathControls)>,
    warnings: &mut Vec<Diagnostic>,
) {
    if *engine != GraphEngine::Pinned {
        return;
    }
    let mut by_id = std::collections::HashMap::new();
    for (id, c) in controls.filter(|(_, c)| **c != PathControls::default()) {
        by_id.insert(id, c);
        for (key, want) in &c.problems {
            warnings.push(Diagnostic::warning(
                "EDGE_PATH_INVALID",
                format!("Edge \"{id}\": {key} must be {want}; it was ignored."),
                Range::default(),
            ));
        }
    }
    for e in &mut graph.edges {
        if let Some(c) = by_id.get(e.id.as_str()) {
            e.sides = c.sides;
            e.via.clone_from(&c.via);
        }
    }
}
