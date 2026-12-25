// Ported from @mermaid-js/layout-grid 13.0.0, `src/placements.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! An author's placements (D879): the only code that knows the syntax. A diagram reads a node's
//! `@{ row, column, … }` into a [`LayoutPlacement`]; `resolve` adds the `grid.placements` map and
//! reports what it ignores.

use std::collections::HashMap;

use serde_json::Value;

use crate::layout::{LayoutError, LayoutGraph};
use crate::{Diagnostic, Range};

/// Where an item sits across its cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum HorizontalAlign {
    Left,
    Center,
    Right,
}

impl HorizontalAlign {
    /// The alignment `name` names, or `None`.
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "left" => Self::Left,
            "center" => Self::Center,
            "right" => Self::Right,
            _ => return None,
        })
    }

    pub(super) fn factor(self) -> f64 {
        match self {
            Self::Left => 0.0,
            Self::Center => 0.5,
            Self::Right => 1.0,
        }
    }
}

/// Where the items of a cell sit down its row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum VerticalAlign {
    Top,
    Center,
    Bottom,
}

impl VerticalAlign {
    /// The alignment `name` names, or `None`.
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "top" => Self::Top,
            "center" => Self::Center,
            "bottom" => Self::Bottom,
            _ => return None,
        })
    }

    /// The name as written.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Center => "center",
            Self::Bottom => "bottom",
        }
    }

    pub(super) fn factor(self) -> f64 {
        match self {
            Self::Top => 0.0,
            Self::Center => 0.5,
            Self::Bottom => 1.0,
        }
    }
}

/// A `row` or `column` as written: a track, or how the error shows a value that is none
/// (`"2" (string)`), which only the `grid` engine reports.
pub type Coordinate = Result<i64, String>;

/// Where an author placed a node or group for the `grid` engine (D879). Every other engine
/// ignores it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LayoutPlacement {
    /// The row track: any safe integer. Tracks are ordered, not offsets.
    pub row: Option<Coordinate>,
    /// The column track, as `row`.
    pub column: Option<Coordinate>,
    /// Where the item sits across its cell.
    pub horizontal_align: Option<HorizontalAlign>,
    /// Where the item's cell sits down its row.
    pub vertical_align: Option<VerticalAlign>,
    /// The id an author writes for the item, which keys `grid.placements`; `None`: its own id.
    pub key: Option<String>,
}

/// A number as a coordinate: safe integers only, without rounding.
fn number(n: f64) -> Coordinate {
    const MAX_SAFE: f64 = 9_007_199_254_740_991.0;
    if n.fract() == 0.0 && n.abs() <= MAX_SAFE {
        Ok(n as i64)
    } else if n.is_nan() {
        Err("null (null)".into())
    } else {
        Err(format!("{} (number)", crate::jsnum::to_string(n)))
    }
}

fn text(s: &str) -> Coordinate {
    Err(format!("{} (string)", crate::jsnum::json_string(s)))
}

fn yaml_coordinate(v: &crate::yaml::YamlValue) -> Coordinate {
    use crate::yaml::YamlValue as Y;
    match v {
        Y::Number(n) => number(*n),
        Y::String(s) => text(s),
        Y::Bool(b) => Err(format!("{b} (boolean)")),
        Y::Null => Err("null (null)".into()),
        Y::Seq(_) => Err("[array] (object)".into()),
        Y::Map(_) => Err("[object] (object)".into()),
    }
}

fn json_coordinate(v: &Value) -> Coordinate {
    match v {
        Value::Number(n) => number(n.as_f64().unwrap_or(f64::NAN)),
        Value::String(s) => text(s),
        Value::Bool(b) => Err(format!("{b} (boolean)")),
        Value::Null => Err("null (null)".into()),
        Value::Array(_) => Err("[array] (object)".into()),
        Value::Object(_) => Err("[object] (object)".into()),
    }
}

impl LayoutPlacement {
    /// The placement keys of a node's shape data (`@{ … }`); `None` when it has none.
    pub fn from_shape_data(data: &crate::yaml::YamlMap) -> Option<Self> {
        let get = |key: &str| crate::yaml::get(data, key);
        let name = |key: &str| match get(key) {
            Some(crate::yaml::YamlValue::String(s)) => Some(s.as_str()),
            _ => None,
        };
        let placement = Self {
            row: get("row").map(yaml_coordinate),
            column: get("column").map(yaml_coordinate),
            horizontal_align: name("horizontalAlign").and_then(HorizontalAlign::parse),
            vertical_align: name("verticalAlign").and_then(VerticalAlign::parse),
            key: None,
        };
        (placement != Self::default()).then_some(placement)
    }

    fn from_config(entry: &Value) -> Self {
        let name = |key: &str| entry.get(key).and_then(Value::as_str);
        Self {
            row: entry.get("row").map(json_coordinate),
            column: entry.get("column").map(json_coordinate),
            horizontal_align: name("horizontalAlign").and_then(HorizontalAlign::parse),
            vertical_align: name("verticalAlign").and_then(VerticalAlign::parse),
            key: None,
        }
    }
}

/// Sets `placement.key` on every node and group whose authored id `key_of` gives and differs
/// from its layout id, so that `grid.placements` names items as the author wrote them
/// (upstream's `withPlacementKeys` of `@mermaid-js/shared`). Only the grid engine reads keys, so
/// nothing is done for another.
pub fn set_placement_keys(
    graph: &mut LayoutGraph,
    engine: &crate::layout::GraphEngine,
    key_of: impl Fn(&str) -> Option<String>,
) {
    if !matches!(engine, crate::layout::GraphEngine::Grid(_)) {
        return;
    }
    let keyed = |id: &str, placement: &mut Option<LayoutPlacement>| {
        if let Some(key) = key_of(id).filter(|key| key != id) {
            placement.get_or_insert_default().key = Some(key);
        }
    };
    for n in &mut graph.nodes {
        keyed(&n.id, &mut n.placement);
    }
    for g in &mut graph.groups {
        keyed(&g.id, &mut g.placement);
    }
}

/// A placement after [`resolve`]: checked, with the map's entry merged in.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct GridPlacement {
    pub row: Option<i64>,
    pub column: Option<i64>,
    pub horizontal_align: Option<HorizontalAlign>,
    pub vertical_align: Option<VerticalAlign>,
}

impl GridPlacement {
    fn over(self, below: Self) -> Self {
        Self {
            row: self.row.or(below.row),
            column: self.column.or(below.column),
            horizontal_align: self.horizontal_align.or(below.horizontal_align),
            vertical_align: self.vertical_align.or(below.vertical_align),
        }
    }
}

/// The checked placement; a coordinate that is no safe integer is `GRID_INVALID_COORDINATE`.
fn checked(id: &str, p: &LayoutPlacement) -> Result<GridPlacement, LayoutError> {
    let track = |field: &str, given: &Option<Coordinate>| match given {
        None => Ok(None),
        Some(Ok(n)) => Ok(Some(*n)),
        Some(Err(shown)) => Err(LayoutError::semantic(
            "GRID_INVALID_COORDINATE",
            format!(
                "Invalid {field} for placement \"{id}\": expected a safe integer; received {shown}."
            ),
        )),
    };
    Ok(GridPlacement {
        row: track("row", &p.row)?,
        column: track("column", &p.column)?,
        horizontal_align: p.horizontal_align,
        vertical_align: p.vertical_align,
    })
}

/// The placements of the graph's nodes and of its groups, in graph order: each item's inline
/// values over its `grid.placements` entry. An id that occurs more than once takes the array's
/// entries in graph order (nodes, then groups).
pub(super) fn resolve(
    graph: &LayoutGraph,
    section: &Value,
    warnings: &mut Vec<Diagnostic>,
) -> Result<(Vec<GridPlacement>, Vec<GridPlacement>), LayoutError> {
    let mut map: Vec<(&str, Vec<GridPlacement>)> = Vec::new();
    if let Some(Value::Object(placements)) = section.get("placements") {
        for (key, value) in crate::jsnum::js_entries(placements) {
            // As v12's config sanitiser dropped them.
            if key.starts_with("__") {
                continue;
            }
            let list = match value {
                Value::Array(list) => list
                    .iter()
                    .enumerate()
                    .map(|(i, entry)| {
                        checked(&format!("{key}[{i}]"), &LayoutPlacement::from_config(entry))
                    })
                    .collect::<Result<_, _>>()?,
                entry => vec![checked(key, &LayoutPlacement::from_config(entry))?],
            };
            map.push((key, list));
        }
    }
    let at: HashMap<&str, usize> = map.iter().enumerate().map(|(i, (k, _))| (*k, i)).collect();
    let mut seen = vec![0usize; map.len()];
    let mut place = |id: &str, own: &Option<LayoutPlacement>| {
        let key = own.as_ref().and_then(|p| p.key.as_deref()).unwrap_or(id);
        let below = at.get(key).and_then(|&i| {
            seen[i] += 1;
            map[i].1.get(seen[i] - 1).copied()
        });
        let inline = match own {
            Some(p) => checked(id, p)?,
            None => GridPlacement::default(),
        };
        Ok(inline.over(below.unwrap_or_default()))
    };
    let nodes = graph
        .nodes
        .iter()
        .map(|n| place(&n.id, &n.placement))
        .collect::<Result<_, LayoutError>>()?;
    let groups = graph
        .groups
        .iter()
        .map(|g| place(&g.id, &g.placement))
        .collect::<Result<_, LayoutError>>()?;
    for ((key, list), n) in map.iter().zip(seen) {
        if n == 0 {
            warnings.push(Diagnostic::warning(
                "GRID_PLACEMENT_UNKNOWN_ID",
                format!(
                    "grid.placements names \"{key}\", which is no node or group of this diagram; ignored."
                ),
                Range::default(),
            ));
        } else if list.len() > n {
            warnings.push(Diagnostic::warning(
                "GRID_PLACEMENT_EXTRA",
                format!(
                    "grid.placements has {} entries for \"{key}\", which occurs {n} time(s); the last {} are ignored.",
                    list.len(),
                    list.len() - n
                ),
                Range::default(),
            ));
        }
    }
    Ok((nodes, groups))
}
