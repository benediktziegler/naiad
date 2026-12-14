// Ported from @mermaid-js/diagram-flowchart 13.0.0-beta.6, `src/render/shapes.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Flowchart's node shapes by name: the shared shapes (`naiad_core::shared::shapes`) under
//! their v12 names and aliases.

pub use naiad_core::shared::shapes::{Frame, Pads, Size};
use naiad_core::shared::shapes::{Shape, basic as b, extended as e};
use naiad_core::svg::{Attrs, SvgWriter};

use crate::names::SHAPE_GROUPS;

/// The shapes drawn by their own code, by name.
const SHAPES: &[(&str, Shape)] = &[
    ("rect", b::RECT),
    ("rounded", b::ROUNDED),
    ("stadium", b::STADIUM),
    ("fr-rect", b::FRAMED_RECT),
    ("cyl", b::CYLINDER),
    ("lin-cyl", e::LINED_CYLINDER),
    ("circle", b::CIRCLE),
    ("dbl-circ", b::DOUBLE_CIRCLE),
    ("ellipse", e::ELLIPSE),
    ("diam", b::DIAMOND),
    ("hex", b::HEXAGON),
    ("odd", b::ODD),
    ("text", e::TEXT),
    ("sm-circ", e::SMALL_CIRCLE),
    ("f-circ", e::FILLED_CIRCLE),
    ("fr-circ", e::FRAMED_CIRCLE),
    ("fork", e::FORK),
    ("hourglass", e::HOURGLASS),
    ("bolt", e::BOLT),
    ("cross-circ", e::CROSSED_CIRCLE),
    ("choice", e::CHOICE),
    ("anchor", e::ANCHOR),
    ("lean-r", b::LEAN_RIGHT),
    ("lean-l", b::LEAN_LEFT),
    ("trap-b", b::TRAPEZOID_BOTTOM),
    ("trap-t", b::TRAPEZOID_TOP),
    ("notch-rect", e::NOTCHED_RECT),
    ("notch-pent", e::NOTCHED_PENTAGON),
    ("lin-rect", e::LINED_RECT),
    ("div-rect", e::DIVIDED_RECT),
    ("win-pane", e::WINDOW_PANE),
    ("tag-rect", e::TAGGED_RECT),
    ("st-rect", e::STACKED_RECT),
    ("tri", e::TRIANGLE),
    ("flip-tri", e::FLIPPED_TRIANGLE),
    ("sl-rect", e::SLOPED_RECT),
    ("delay", e::DELAY),
    ("h-cyl", e::HORIZONTAL_CYLINDER),
    ("curv-trap", e::CURVED_TRAPEZOID),
    ("bow-rect", e::BOW_RECT),
    ("doc", e::DOC),
    ("tag-doc", e::TAGGED_DOCUMENT),
    ("lin-doc", b::LINED_DOCUMENT),
    ("docs", e::STACKED_DOCUMENT),
    ("flag", e::FLAG),
    ("brace", e::BRACE_LEFT),
    ("brace-r", e::BRACE_RIGHT),
    ("braces", e::BRACES),
    ("datastore", e::DATASTORE),
    ("folder", e::FOLDER),
    ("bucket", e::BUCKET),
    ("console", e::TERMINAL),
    ("browser", e::BROWSER),
    ("person", e::PERSON),
    ("bang", e::BANG),
    ("cloud", e::CLOUD),
    ("collapsedGroup", b::COLLAPSED_GROUP),
];

fn find(shape: &str) -> Option<&'static Shape> {
    SHAPES.iter().find(|(n, _)| *n == shape).map(|(_, s)| s)
}

fn def(shape: &str) -> &'static Shape {
    find(shape).unwrap_or(&SHAPES[0].1)
}

/// The shape drawn for a v12 vertex type or `@{ shape }` name; unknown names draw a rectangle.
pub fn canonical_shape(name: Option<&str>) -> String {
    let Some(name) = name else {
        return "rect".into();
    };
    match name {
        "square" => return "rect".into(),
        "round" => return "rounded".into(),
        _ => {}
    }
    if let Some(g) = SHAPE_GROUPS.iter().find(|g| g.contains(&name)) {
        return g[0].to_owned();
    }
    if find(name).is_some() {
        name.to_owned()
    } else {
        "rect".into()
    }
}

/// Whether the shape shows its label.
pub fn shape_has_label(shape: &str) -> bool {
    !def(shape).no_label
}

/// Whether the shape is filled.
pub fn shape_filled(shape: &str) -> bool {
    !def(shape).bare
}

/// Whether the shape's `line` paint is a colour, not the gradient.
pub fn uses_plain(shape: &str) -> bool {
    find(shape).is_some_and(|s| s.plain)
}

/// The shape's box for a label `tw` × `th`.
pub fn shape_size(shape: &str, tw: f64, th: f64, p: &Pads) -> Size {
    (def(shape).size)(tw, th, p)
}

/// Whether the shape is a solid symbol (a filled circle, a framed circle or a fork bar), which a
/// theme with `flowchartSymbolColor` draws in the edges' ink.
pub fn is_solid(shape: &str) -> bool {
    matches!(shape, "f-circ" | "fr-circ" | "fork")
}

/// How far along the flow the shape's straight middle runs (the engine's `span`).
pub fn shape_span(shape: &str, w: f64, h: f64, s: bool) -> f64 {
    def(shape).span_of(w, h, s)
}

/// How far inside the layout box the outline is on `side` (0 top, 1 right, 2 bottom, 3 left)
/// at `t` along that side from its middle.
///
/// Within the span the layout spreads ends along (`layered` keeps them there), the shape's own
/// inset, which may stop an end short of a notch on purpose (bang). Beyond it, where a layout
/// like TALA puts ends, the exact distance to the outline the shape gives (D785); a shape
/// without one keeps its own inset.
pub fn shape_inset(shape: &str, w: f64, h: f64, side: u8, t: f64, p: &Pads) -> f64 {
    let d = def(shape);
    let own = d.inset_at(w, h, side, t, p);
    let half = naiad_core::jsnum::max(0.0, d.span.map_or(0.0, |f| f(w, h, side & 1 == 1))) / 2.0;
    if t.abs() <= half {
        return own;
    }
    shape_outline(shape, w, h, p).map_or(own, |polygons| {
        naiad_core::shared::shapes::kit::outline_inset(&polygons, w, h, side, t)
    })
}

/// The drawn outline as closed polygons, where the shape gives it (`outline`, or `points`).
pub fn shape_outline(shape: &str, w: f64, h: f64, p: &Pads) -> Option<Vec<Vec<f64>>> {
    let d = def(shape);
    if let Some(outline) = d.outline {
        return Some(outline(w, h, p));
    }
    d.points.map(|points| vec![points(w, h, p)])
}

/// Whether the shape is a symbol of a fixed size, never drawn larger than measured (D785).
pub fn is_symbol(shape: &str) -> bool {
    find(shape).is_some_and(|d| d.symbol)
}

/// Draws `shape` centred on the origin in a `ww` × `hh` box. `a` paints the outline, `line`
/// the inner lines; `p` carries the frame the shape's size gave.
pub fn draw_shape(
    shape: &str,
    w: &mut SvgWriter,
    ww: f64,
    hh: f64,
    a: &Attrs,
    line: &Attrs,
    p: &Pads,
) {
    (def(shape).draw)(w, ww, hh, a, line, p);
}

#[cfg(test)]
mod tests {
    use super::*;
    use naiad_core::shared::shapes::Xy;
    use naiad_core::svg::Value;
    use serde_json::Value as Json;

    fn xy(v: &Json) -> Xy {
        Xy {
            x: v["x"].as_f64().unwrap(),
            y: v["y"].as_f64().unwrap(),
        }
    }

    /// Every shape against `conformance/shapes/flowchart.json` (`conformance/tools/shapes.mjs`).
    #[test]
    fn shapes_match_upstream() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../conformance/shapes/flowchart.json"
        );
        let fixture: Json = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let p = &fixture["pads"];
        let f = |k: &str| p[k].as_f64().unwrap();
        let pads = Pads {
            node: xy(&p["node"]),
            r: f("r"),
            pad: f("pad"),
            stadium: xy(&p["stadium"]),
            hexagon: xy(&p["hexagon"]),
            hexagon_slant: f("hexagonSlant"),
            subroutine: xy(&p["subroutine"]),
            cylinder: xy(&p["cylinder"]),
            lean: xy(&p["lean"]),
            odd: xy(&p["odd"]),
            ring_gap: f("ringGap"),
            ring_pad: f("ringPad"),
            circle_pad: f("circlePad"),
            circle_min: f("circleMin"),
            // The fixture predates `diamondRadius`: its diamonds are sharp.
            diamond_r: 0.0,
            frame: None,
        };
        let mut why = Vec::new();
        for (name, shape) in fixture["canonical"].as_object().unwrap() {
            let ours = canonical_shape(Some(name));
            if ours != shape.as_str().unwrap() {
                why.push(format!("canonical {name}: {ours} vs {shape}"));
            }
        }
        for c in fixture["cases"].as_array().unwrap() {
            let shape = c["shape"].as_str().unwrap();
            let mut bad = Vec::new();
            for (what, ours, theirs) in [
                ("label", shape_has_label(shape), &c["label"]),
                ("filled", shape_filled(shape), &c["filled"]),
                ("plain", uses_plain(shape), &c["plain"]),
            ] {
                if Some(ours) != theirs.as_bool() {
                    bad.push(format!("{what} {ours}"));
                }
            }
            for s in c["sizes"].as_array().unwrap() {
                let (tw, th) = (s[0].as_f64().unwrap(), s[1].as_f64().unwrap());
                let ours = shape_size(shape, tw, th, &pads);
                let t = &s[2];
                let frame = t.get("frame").map(|f| Frame {
                    w: f["w"].as_f64().unwrap(),
                    h: f["h"].as_f64().unwrap(),
                });
                let theirs = (
                    t["w"].as_f64().unwrap(),
                    t["h"].as_f64().unwrap(),
                    t["dy"].as_f64().unwrap(),
                    t.get("dx").map_or(0.0, |v| v.as_f64().unwrap()),
                    frame,
                );
                if (ours.w, ours.h, ours.dy, ours.dx, ours.frame) != theirs {
                    bad.push(format!("size {tw},{th}: {ours:?} vs {t}"));
                }
            }
            for b in c["boxes"].as_array().unwrap() {
                let (ww, hh) = (b["W"].as_f64().unwrap(), b["H"].as_f64().unwrap());
                for (k, sideways) in [false, true].into_iter().enumerate() {
                    let ours = shape_span(shape, ww, hh, sideways);
                    let theirs = b["span"][k].as_f64().unwrap();
                    if ours != theirs {
                        bad.push(format!("span {ww},{hh},{sideways}: {ours} vs {theirs}"));
                    }
                }
                for i in b["insets"].as_array().unwrap() {
                    let side = i[0].as_u64().unwrap() as u8;
                    let t = i[1].as_f64().unwrap();
                    let ours = shape_inset(shape, ww, hh, side, t, &pads);
                    let theirs = i[2].as_f64().unwrap();
                    if ours != theirs {
                        bad.push(format!(
                            "inset {ww},{hh} side {side} at {t}: {ours} vs {theirs}"
                        ));
                    }
                }
                let mut w = SvgWriter::new();
                w.open("g", &Attrs::new());
                let a = Attrs::new().with("fill", Value::from("F"));
                let line = Attrs::new().with("stroke", Value::from("S"));
                draw_shape(shape, &mut w, ww, hh, &a, &line, &pads);
                w.close();
                let ours = w.finish();
                let theirs = b["svg"].as_str().unwrap();
                if ours != theirs {
                    bad.push(format!("draw {ww},{hh}:\n    {ours}\n    {theirs}"));
                }
            }
            if !bad.is_empty() {
                why.push(format!(
                    "{shape} ({}): {}",
                    bad.len(),
                    bad[..bad.len().min(3)].join("; ")
                ));
            }
        }
        assert!(why.is_empty(), "{} differ:\n{}", why.len(), why.join("\n"));
    }
}
