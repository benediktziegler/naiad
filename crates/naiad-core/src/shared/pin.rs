// Ported from @mermaid-js/shared 13.0.0, `src/layout/pin.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! An author's pins: `A@{ x: 40, y: 120 }` names where a node's top left corner goes (D784).

use crate::layout::{Point, Size};
use crate::yaml::{YamlMap, YamlValue, get};

/// The pin of a node's shape data: `None` when it has neither `x` nor `y`, and a problem to
/// report unless both are integers of at most 1,000,000,000 either way (`readPin`).
pub fn read_pin(data: &YamlMap) -> Option<Result<Point, &'static str>> {
    let (x, y) = (get(data, "x"), get(data, "y"));
    if x.is_none() && y.is_none() {
        return None;
    }
    let integer = |v: Option<&YamlValue>| match v {
        Some(YamlValue::Number(n)) if n.fract() == 0.0 && n.abs() <= 1e9 => Some(*n),
        _ => None,
    };
    Some(match (integer(x), integer(y)) {
        (Some(x), Some(y)) => Ok(Point { x, y }),
        _ => Err("x and y must both be integers from -1e9 to 1e9"),
    })
}

/// The centre of a node of measured `size` whose top left corner is pinned at `corner`
/// (`pinFor`).
pub fn pinned_centre(corner: Point, size: Size) -> Point {
    Point {
        x: corner.x + size.width / 2.0,
        y: corner.y + size.height / 2.0,
    }
}
