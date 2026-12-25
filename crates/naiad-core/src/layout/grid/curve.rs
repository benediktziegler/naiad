// Ported from @mermaid-js/layout-grid 13.0.0, `src/curve.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The curve and corner radius the `grid` section asks for on every edge.

use serde_json::Value;

use crate::layout::LayoutModel;
use crate::shared::route::{Curve, DEFAULT_CURVE, curve_kind};
use crate::{Diagnostic, Range};

/// v12's `grid.edgeCornerRadius` default.
const RADIUS: f64 = 5.0;

/// The curve `grid.curve` names, `rounded` when it is unset. Any other value draws `rounded`
/// and warns `CURVE_UNKNOWN`.
fn grid_curve(value: Option<&Value>, warnings: &mut Vec<Diagnostic>) -> Curve {
    let Some(value) = value else {
        return DEFAULT_CURVE;
    };
    let mut unknown = false;
    let curve = match value.as_str() {
        Some(name) => curve_kind(Some(name), Some(&mut |_| unknown = true)),
        None => {
            unknown = true;
            DEFAULT_CURVE
        }
    };
    if unknown {
        let shown = value
            .as_str()
            .map_or_else(|| crate::jsnum::json_stringify(value), str::to_owned);
        warnings.push(Diagnostic::warning(
            "CURVE_UNKNOWN",
            format!(
                "Unknown curve \"{shown}\" in grid.curve: edges are drawn with the default curve (curve: rounded)"
            ),
            Range::default(),
        ));
    }
    curve
}

/// Sets the curve and the corner radius `section` asks for on every edge of `model`.
pub(super) fn draw_with(model: &mut LayoutModel, section: &Value, warnings: &mut Vec<Diagnostic>) {
    let curve = grid_curve(section.get("curve"), warnings);
    let radius = section
        .get("edgeCornerRadius")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && *v >= 0.0)
        .unwrap_or(RADIUS);
    for edge in &mut model.edges {
        edge.curve = Some(curve);
        edge.radius = Some(radius);
    }
}
