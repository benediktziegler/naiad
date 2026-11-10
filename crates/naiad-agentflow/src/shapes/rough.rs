// Ported from roughjs 4.6.6 (`bin/renderer.js`, `bin/generator.js`), as far as the agentflow
// shapes call it at roughness 0 (as `naiad-swimlane` ports it).
// roughjs: Copyright (c) 2019 Preet Shihn. MIT License (see THIRD_PARTY_NOTICES).

//! The outlines roughjs draws at roughness 0, the roughness v12 gives every look but
//! `handDrawn`: each side of a polygon on its own (`M` before each), as roughjs draws it.

use naiad_core::jsnum::to_string as num;

/// What roughjs draws for `polygon(points)`: its sides.
pub fn polygon(points: &[(f64, f64)]) -> String {
    let mut out = String::new();
    for (i, a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        if points.len() <= 2 && i + 1 == points.len() {
            break;
        }
        out.push_str(&format!(
            "M{} {} L{} {} ",
            num(a.0),
            num(a.1),
            num(b.0),
            num(b.1)
        ));
    }
    out.trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_each_side() {
        assert_eq!(
            polygon(&[(0.0, 0.0), (2.0, 0.0), (1.0, 1.0)]),
            "M0 0 L2 0 M2 0 L1 1 M1 1 L0 0"
        );
    }
}
