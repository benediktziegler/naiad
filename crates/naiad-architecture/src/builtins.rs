// Ported from @mermaid-js/diagram-architecture 13.0.0-alpha.1, `src/render/builtins.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Architecture's seven built-in icons: v12's `architectureIcons.ts` (`#087ebf` squares with
//! white strokes, the same in every theme) and its `unknownIcon`, each element as v12 wrote
//! it, drawn in v12's 80 px square and scaled to the document's `iconSize`.

use naiad_core::svg::{Attr, SvgWriter, Value};

/// v12's pack, whose names a name without one resolves in.
pub const BUILTIN_PACK: &str = "mermaid-architecture";
/// The square v12's icons are drawn in.
pub const ART_SIZE: f64 = 80.0;
/// v12's icon square.
const BLUE: &str = "#087ebf";
/// The strokes, and text icons.
pub const WHITE: &str = "#fff";

/// The built-in names.
const NAMES: [&str; 7] = [
    "database", "server", "disk", "internet", "cloud", "unknown", "blank",
];

/// The built-in `name` names, written bare or with v12's own pack.
pub fn builtin(name: &str) -> Option<&'static str> {
    let bare = name
        .strip_prefix(BUILTIN_PACK)
        .and_then(|r| r.strip_prefix(':'))
        .unwrap_or(name);
    NAMES.iter().copied().find(|n| *n == bare)
}

fn n(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

fn s(v: &str) -> Option<Value> {
    Some(Value::Str(v.to_owned()))
}

/// `fill: none; stroke: #fff; stroke-miterlimit: 10; stroke-width: 2px`.
fn line_paint() -> [Attr; 4] {
    [
        ("fill", s("none")),
        ("stroke", s(WHITE)),
        ("stroke-miterlimit", n(10.0)),
        ("stroke-width", n(2.0)),
    ]
}

fn with(mut a: Vec<Attr>, paint: &[Attr]) -> Vec<Attr> {
    a.extend_from_slice(paint);
    a
}

fn path(w: &mut SvgWriter, d: &str, paint: &[Attr]) {
    w.leaf("path", &with(vec![("d", s(d))], paint));
}

fn line(w: &mut SvgWriter, x1: f64, y1: f64, x2: f64, y2: f64) {
    w.leaf(
        "line",
        &with(
            vec![("x1", n(x1)), ("y1", n(y1)), ("x2", n(x2)), ("y2", n(y2))],
            &line_paint(),
        ),
    );
}

fn ellipse(w: &mut SvgWriter, cx: f64, cy: f64, rx: f64, ry: f64, paint: &[Attr]) {
    w.leaf(
        "ellipse",
        &with(
            vec![("cx", n(cx)), ("cy", n(cy)), ("rx", n(rx)), ("ry", n(ry))],
            paint,
        ),
    );
}

/// The database's arcs.
fn arc(w: &mut SvgWriter, y: &str) {
    path(
        w,
        &format!("m20,{y}c0,3.94,8.95,7.14,20,7.14s20-3.2,20-7.14"),
        &line_paint(),
    );
}

fn solid() -> [Attr; 2] {
    [("fill", s(WHITE)), ("stroke-width", n(0.0))]
}

fn dot() -> [Attr; 3] {
    [
        ("fill", s(WHITE)),
        ("stroke", s(WHITE)),
        ("stroke-miterlimit", n(10.0)),
    ]
}

/// One of the server's three slots: its handle.
fn slot(w: &mut SvgWriter, y: f64) {
    let y = naiad_core::svg::num(y);
    let handle = format!(
        "m56.25,{y}c0,.27-.45.5-1,.5h-10.5c-.55,0-1-.23-1-.5s.45-.5,1-.5h10.5c.55,0,1,.23,1,.5Z"
    );
    w.open("g", &[]);
    path(w, &handle, &solid());
    path(
        w,
        &handle,
        &[
            ("fill", s("none")),
            ("stroke", s(WHITE)),
            ("stroke-miterlimit", n(10.0)),
        ],
    );
    w.close();
}

/// One of the server's three rows of lights.
fn lights(w: &mut SvgWriter, y: f64) {
    w.open("g", &[]);
    for cx in [32.5, 27.5, 22.5] {
        w.leaf(
            "circle",
            &with(vec![("cx", n(cx)), ("cy", n(y)), ("r", n(0.75))], &dot()),
        );
    }
    w.close();
}

/// Writes the built-in icon `name` (from [`builtin`]): v12's `wrapIcon` `g` with `transform`,
/// the blue square, then the glyph.
pub fn draw_builtin(w: &mut SvgWriter, name: &str, transform: Option<String>) {
    w.open("g", &[("transform", transform.map(Value::Str))]);
    w.leaf(
        "rect",
        &[
            ("width", n(ART_SIZE)),
            ("height", n(ART_SIZE)),
            ("fill", s(BLUE)),
            ("stroke-width", n(0.0)),
        ],
    );
    let lp = line_paint();
    match name {
        "database" => {
            arc(w, "57.86");
            arc(w, "45.95");
            arc(w, "34.05");
            ellipse(w, 40.0, 22.14, 20.0, 7.14, &lp);
            line(w, 20.0, 57.86, 20.0, 22.14);
            line(w, 60.0, 57.86, 60.0, 22.14);
        }
        "server" => {
            w.leaf(
                "rect",
                &with(
                    vec![
                        ("x", n(17.5)),
                        ("y", n(17.5)),
                        ("width", n(45.0)),
                        ("height", n(45.0)),
                        ("rx", n(2.0)),
                        ("ry", n(2.0)),
                    ],
                    &lp,
                ),
            );
            line(w, 17.5, 32.5, 62.5, 32.5);
            line(w, 17.5, 47.5, 62.5, 47.5);
            for y in [25.0, 40.0, 55.0] {
                slot(w, y);
            }
            for y in [25.0, 40.0, 55.0] {
                lights(w, y);
            }
        }
        "disk" => {
            w.leaf(
                "rect",
                &with(
                    vec![
                        ("x", n(20.0)),
                        ("y", n(15.0)),
                        ("width", n(40.0)),
                        ("height", n(50.0)),
                        ("rx", n(1.0)),
                        ("ry", n(1.0)),
                    ],
                    &lp,
                ),
            );
            ellipse(w, 24.0, 19.17, 0.8, 0.83, &lp);
            ellipse(w, 56.0, 19.17, 0.8, 0.83, &lp);
            ellipse(w, 24.0, 60.83, 0.8, 0.83, &lp);
            ellipse(w, 56.0, 60.83, 0.8, 0.83, &lp);
            ellipse(w, 40.0, 33.75, 14.0, 14.58, &lp);
            let mut d = dot().to_vec();
            d.push(("stroke-width", n(2.0)));
            ellipse(w, 40.0, 33.75, 4.0, 4.17, &d);
            path(
                w,
                "m37.51,42.52l-4.83,13.22c-.26.71-1.1,1.02-1.76.64l-4.18-2.42c-.66-.38-.81-1.26-.33-1.84l9.01-10.8c.88-1.05,2.56-.08,2.09,1.2Z",
                &solid(),
            );
        }
        "internet" => {
            w.leaf(
                "circle",
                &with(vec![("cx", n(40.0)), ("cy", n(40.0)), ("r", n(22.5))], &lp),
            );
            line(w, 40.0, 17.5, 40.0, 62.5);
            line(w, 17.5, 40.0, 62.5, 40.0);
            path(w, "m39.99,17.51c-15.28,11.1-15.28,33.88,0,44.98", &lp);
            path(w, "m40.01,17.51c15.28,11.1,15.28,33.88,0,44.98", &lp);
            line(w, 19.75, 30.1, 60.25, 30.1);
            line(w, 19.75, 49.9, 60.25, 49.9);
        }
        "cloud" => path(
            w,
            "m65,47.5c0,2.76-2.24,5-5,5H20c-2.76,0-5-2.24-5-5,0-1.87,1.03-3.51,2.56-4.36-.04-.21-.06-.42-.06-.64,0-2.6,2.48-4.74,5.65-4.97,1.65-4.51,6.34-7.76,11.85-7.76.86,0,1.69.08,2.5.23,2.09-1.57,4.69-2.5,7.5-2.5,6.1,0,11.19,4.38,12.28,10.17,2.14.56,3.72,2.51,3.72,4.83,0,.03,0,.07-.01.1,2.29.46,4.01,2.48,4.01,4.9Z",
            &lp,
        ),
        "unknown" => {
            // v12's `translate(21.16 64.67)` written as the text's position.
            w.open(
                "text",
                &[
                    ("x", n(21.16)),
                    ("y", n(64.67)),
                    ("fill", s(WHITE)),
                    ("font-family", s("ArialMT, Arial")),
                    ("font-size", s("67.75px")),
                ],
            );
            w.text("?");
            w.close();
        }
        _ => {}
    }
    w.close();
}
