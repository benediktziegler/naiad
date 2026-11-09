// Ported from @mermaid-js/core 13.0.0-alpha.1, `src/ascii/snap.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Edge routes from layout coordinates to cell polylines.

use crate::jsnum;
use crate::layout::{Axis, RoutePoint};

/// A cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub struct Cell {
    pub x: i64,
    pub y: i64,
}

/// Float noise below this is not a position.
const QUANTUM: f64 = 1e4;

fn cell(v: f64, grid: f64) -> i64 {
    jsnum::round(jsnum::round((v / grid) * QUANTUM) / QUANTUM) as i64
}

/// Turns a layout edge route into a cell polyline: the cell outside the source border, every
/// bend, then the arrowhead cell outside the target border. Consecutive points share a row or
/// a column. A diagonal pair gets a knee chosen by the later point's `axis`. Coordinates are
/// divided by `grid`, so the result is in cell indices.
pub fn snap_route(points: &[RoutePoint], grid: f64) -> Vec<Cell> {
    let mut out: Vec<Cell> = Vec::new();
    let push = |out: &mut Vec<Cell>, p: Cell| {
        // Pop collinear and backtracked points first, then check for a duplicate.
        while out.len() >= 2 {
            let last = out[out.len() - 1];
            let before = out[out.len() - 2];
            if (before.x == last.x) != (last.x == p.x) || (before.y == last.y) != (last.y == p.y) {
                break;
            }
            out.pop();
        }
        if out.last() == Some(&p) {
            return;
        }
        out.push(p);
    };
    for p in points {
        let next = Cell {
            x: cell(p.x, grid),
            y: cell(p.y, grid),
        };
        if let Some(&last) = out.last()
            && last.x != next.x
            && last.y != next.y
        {
            let knee = if p.axis == Axis::V {
                Cell {
                    x: next.x,
                    y: last.y,
                }
            } else {
                Cell {
                    x: last.x,
                    y: next.y,
                }
            };
            push(&mut out, knee);
        }
        push(&mut out, next);
    }
    out
}
