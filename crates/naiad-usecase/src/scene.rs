// The box measurer and the geometry reader follow naiad's fixture generator
// (`conformance/experimental/tools/geometry/usecase.mjs` and `block.mjs`), which stand in for a
// browser's `getBBox` the way v12's renderer reads it.

//! The drawing, as v12's renderer builds it in the DOM: groups with their `translate`s and the
//! shapes and labels in them. The layout sizes nodes and the view box by the boxes of what it
//! draws, as v12 does with `getBBox`; the renderer writes the same tree as SVG.

use naiad_core::text::LabelBox;
use serde_json::{Value, json};

/// A label's `<foreignObject>`: its HTML and its box.
#[derive(Debug, Clone, PartialEq)]
pub struct Text {
    /// What the label's `<span>` holds.
    pub html: String,
    /// Its lines and size.
    pub label: LabelBox,
}

/// What an element draws.
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// A group.
    G,
    /// A rectangle.
    Rect {
        /// Left.
        x: f64,
        /// Top.
        y: f64,
        /// Width.
        w: f64,
        /// Height.
        h: f64,
    },
    /// An ellipse.
    Ellipse {
        /// Centre.
        cx: f64,
        /// Centre.
        cy: f64,
        /// Radius.
        rx: f64,
        /// Radius.
        ry: f64,
    },
    /// A circle.
    Circle {
        /// Centre.
        cx: f64,
        /// Centre.
        cy: f64,
        /// Radius.
        r: f64,
    },
    /// A path.
    Path(String),
    /// A label at (0, 0).
    Text(Box<Text>),
    /// An icon (v12's unknown icon) drawn into a box of `size` but measured as v12's DOM
    /// stand-in measures it, 80 by 80.
    Icon,
}

/// An element of the drawing.
#[derive(Debug, Clone, PartialEq)]
pub struct El {
    /// What it draws.
    pub kind: Kind,
    /// Its classes.
    pub class: String,
    /// Its `translate`.
    pub at: Option<(f64, f64)>,
    /// Its other attributes.
    pub attrs: Vec<(&'static str, String)>,
    /// Its children.
    pub children: Vec<El>,
}

impl El {
    /// An element.
    pub fn new(kind: Kind, class: impl Into<String>) -> Self {
        Self {
            kind,
            class: class.into(),
            at: None,
            attrs: Vec::new(),
            children: Vec::new(),
        }
    }

    /// A group.
    pub fn g(class: impl Into<String>) -> Self {
        Self::new(Kind::G, class)
    }

    /// With an attribute.
    pub fn attr(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.set(name, value);
        self
    }

    /// Sets an attribute.
    pub fn set(&mut self, name: &'static str, value: impl Into<String>) {
        let value = value.into();
        if let Some(a) = self.attrs.iter_mut().find(|a| a.0 == name) {
            a.1 = value;
        } else {
            self.attrs.push((name, value));
        }
    }

    /// An attribute.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|a| a.0 == name)
            .map(|a| a.1.as_str())
    }

    /// Whether `class` is one of its classes.
    pub fn has_class(&self, class: &str) -> bool {
        self.class.split_ascii_whitespace().any(|c| c == class)
    }

    /// `getBBox`: the union of what it and its children draw, through the children's
    /// `translate`s, as `[x0, y0, x1, y1]`.
    pub fn bbox(&self) -> Option<[f64; 4]> {
        match &self.kind {
            Kind::Rect { x, y, w, h } => (*w != 0.0 || *h != 0.0).then_some([*x, *y, x + w, y + h]),
            Kind::Text(t) => (t.label.width != 0.0 || t.label.height != 0.0).then_some([
                0.0,
                0.0,
                t.label.width,
                t.label.height,
            ]),
            Kind::Ellipse { cx, cy, rx, ry } => Some([cx - rx, cy - ry, cx + rx, cy + ry]),
            Kind::Circle { cx, cy, r } => Some([cx - r, cy - r, cx + r, cy + r]),
            Kind::Path(d) => path_box(d),
            Kind::Icon => Some([0.0, 0.0, 80.0, 80.0]),
            Kind::G => {
                let mut acc: Option<[f64; 4]> = None;
                for c in &self.children {
                    let Some(mut b) = c.bbox() else { continue };
                    if let Some((tx, ty)) = c.at {
                        b = [b[0] + tx, b[1] + ty, b[2] + tx, b[3] + ty];
                    }
                    acc = Some(match acc {
                        None => b,
                        Some(a) => [
                            naiad_core::jsnum::min(a[0], b[0]),
                            naiad_core::jsnum::min(a[1], b[1]),
                            naiad_core::jsnum::max(a[2], b[2]),
                            naiad_core::jsnum::max(a[3], b[3]),
                        ],
                    });
                }
                acc
            }
        }
    }

    /// `getBBox` as v12 reads it: `{x, y, width, height}`, zeros for nothing drawn.
    pub fn bbox_size(&self) -> (f64, f64, f64, f64) {
        let b = self.bbox().unwrap_or([0.0; 4]);
        (b[0], b[1], b[2] - b[0], b[3] - b[1])
    }
}

/// The numbers of a path's data, as the generator reads them.
pub fn numbers(d: &str) -> Vec<f64> {
    tokens(d)
        .into_iter()
        .filter_map(|t| match t {
            Tok::Num(n) => Some(n),
            Tok::Cmd(_) => None,
        })
        .collect()
}

enum Tok {
    Cmd(char),
    Num(f64),
}

/// `d.match(/[a-zA-Z]|-?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?/g)`, with `NaN` and `Infinity` read
/// as numbers.
fn tokens(d: &str) -> Vec<Tok> {
    let b = d.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if d[i..].starts_with("NaN") {
            out.push(Tok::Num(f64::NAN));
            i += 3;
            continue;
        }
        if d[i..].starts_with("Infinity") {
            out.push(Tok::Num(f64::INFINITY));
            i += 8;
            continue;
        }
        if d[i..].starts_with("-Infinity") {
            out.push(Tok::Num(f64::NEG_INFINITY));
            i += 9;
            continue;
        }
        let c = b[i];
        if c.is_ascii_alphabetic() {
            out.push(Tok::Cmd(c as char));
            i += 1;
            continue;
        }
        let start = i;
        let mut j = i;
        if b[j] == b'-' {
            j += 1;
        }
        let digits = |k: &mut usize| {
            let s = *k;
            while *k < b.len() && b[*k].is_ascii_digit() {
                *k += 1;
            }
            *k > s
        };
        let ok = if j < b.len() && b[j].is_ascii_digit() {
            digits(&mut j);
            if j < b.len() && b[j] == b'.' {
                j += 1;
                digits(&mut j);
            }
            true
        } else if j + 1 < b.len() && b[j] == b'.' && b[j + 1].is_ascii_digit() {
            j += 1;
            digits(&mut j);
            true
        } else {
            false
        };
        if !ok {
            i += 1;
            continue;
        }
        if j < b.len() && b[j] == b'e' {
            let mut k = j + 1;
            if k < b.len() && (b[k] == b'-' || b[k] == b'+') {
                k += 1;
            }
            if digits(&mut k) {
                j = k;
            }
        }
        out.push(Tok::Num(naiad_core::jsnum::parse_float(&d[start..j])));
        i = j;
    }
    out
}

fn extend(b: &mut [f64; 4], x: f64, y: f64) {
    b[0] = naiad_core::jsnum::min(b[0], x);
    b[1] = naiad_core::jsnum::min(b[1], y);
    b[2] = naiad_core::jsnum::max(b[2], x);
    b[3] = naiad_core::jsnum::max(b[3], y);
}

/// `pathBox` (`tools/geometry/block.mjs`): the box of a path's lines and Bézier curves, their
/// extremes included.
pub fn path_box(d: &str) -> Option<[f64; 4]> {
    let toks = tokens(d);
    let mut b = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    let mut i = 0;
    let mut cmd = ' ';
    let (mut x, mut y) = (0.0, 0.0);
    let n = |i: &mut usize| {
        let v = match toks.get(*i) {
            Some(Tok::Num(v)) => *v,
            _ => f64::NAN,
        };
        *i += 1;
        v
    };
    while i < toks.len() {
        if let Tok::Cmd(c) = toks[i] {
            cmd = c;
            i += 1;
        }
        let rel = cmd.is_ascii_lowercase();
        let (ox, oy) = if rel { (x, y) } else { (0.0, 0.0) };
        match cmd.to_ascii_uppercase() {
            'M' => {
                x = ox + n(&mut i);
                y = oy + n(&mut i);
                extend(&mut b, x, y);
                cmd = if rel { 'l' } else { 'L' };
            }
            'L' => {
                x = ox + n(&mut i);
                y = oy + n(&mut i);
                extend(&mut b, x, y);
            }
            'H' => {
                x = ox + n(&mut i);
                extend(&mut b, x, y);
            }
            'V' => {
                y = oy + n(&mut i);
                extend(&mut b, x, y);
            }
            'C' => {
                let x1 = ox + n(&mut i);
                let y1 = oy + n(&mut i);
                let x2 = ox + n(&mut i);
                let y2 = oy + n(&mut i);
                let ex = ox + n(&mut i);
                let ey = oy + n(&mut i);
                for v in cubic_extremes(x, x1, x2, ex) {
                    extend(&mut b, v, y);
                }
                for v in cubic_extremes(y, y1, y2, ey) {
                    extend(&mut b, x, v);
                }
                x = ex;
                y = ey;
                extend(&mut b, x, y);
            }
            'Z' => {}
            _ => {
                i += 1;
            }
        }
    }
    (b[0] <= b[2]).then_some(b)
}

/// The extremes of one coordinate of a cubic Bézier inside it.
fn cubic_extremes(p0: f64, p1: f64, p2: f64, p3: f64) -> Vec<f64> {
    let a = -p0 + 3.0 * p1 - 3.0 * p2 + p3;
    let b = 2.0 * (p0 - 2.0 * p1 + p2);
    let c = p1 - p0;
    let at = |t: f64| {
        let u = 1.0 - t;
        u * u * u * p0 + 3.0 * u * u * t * p1 + 3.0 * u * t * t * p2 + t * t * t * p3
    };
    let mut roots = Vec::new();
    if a.abs() < 1e-12 {
        if b.abs() > 1e-12 {
            roots.push(-c / b);
        }
    } else {
        let d = b * b - 4.0 * a * c;
        if d >= 0.0 {
            let s = d.sqrt();
            roots.push((-b + s) / (2.0 * a));
            roots.push((-b - s) / (2.0 * a));
        }
    }
    roots
        .into_iter()
        .filter(|&t| t > 0.0 && t < 1.0)
        .map(at)
        .collect()
}

fn round(v: f64) -> f64 {
    naiad_core::jsnum::round(v * 1e6) / 1e6
}

fn num(v: f64) -> Value {
    serde_json::Number::from_f64(v).map_or(Value::Null, Value::Number)
}

/// The geometry the generator reads from v12's SVG (`geometry` in
/// `tools/geometry/usecase.mjs`), from the drawing's root group.
pub fn geometry(root: &El, view_box: &str, max_width: Option<&str>) -> Value {
    let mut nodes = Vec::new();
    let mut clusters = Vec::new();
    let mut edges = Vec::new();
    let mut edge_labels = Vec::new();
    walk(
        root,
        (0.0, 0.0),
        &mut |el, origin, parent_origin, parent| {
            if matches!(el.kind, Kind::G) && el.has_class("node") {
                let (x, y, w, h) = el.bbox_size();
                let mut labels = Vec::new();
                walk(el, origin, &mut |l, o, _, _| {
                    if matches!(l.kind, Kind::G) && l.has_class("label") {
                        labels.push(label(l, o));
                    }
                });
                nodes.push(json!({
                    "id": el.get("id"),
                    "kind": el.get("data-usecase-kind"),
                    "class": classes(&el.class),
                    "color": el.get("data-color-id"),
                    "at": [num(round(origin.0)), num(round(origin.1))],
                    "box": [num(round(x)), num(round(y)), num(round(w)), num(round(h))],
                    "labels": labels,
                }));
            }
            if matches!(el.kind, Kind::G) && el.has_class("cluster") {
                let rects: Vec<Value> = el
                    .children
                    .iter()
                    .filter_map(|c| match c.kind {
                        Kind::Rect { x, y, w, h } => Some(json!([num(x), num(y), num(w), num(h)])),
                        _ => None,
                    })
                    .collect();
                let mut title = Value::Null;
                walk(el, origin, &mut |l, o, _, _| {
                    if title.is_null() && matches!(l.kind, Kind::G) && l.has_class("cluster-label")
                    {
                        title = label(l, o);
                    }
                });
                clusters.push(json!({
                    "id": el.get("id"),
                    "class": classes(&el.class),
                    "color": el.get("data-color-id"),
                    "at": [num(round(origin.0)), num(round(origin.1))],
                    "rects": rects,
                    "title": title,
                }));
            }
            if let Kind::Path(d) = &el.kind
                && el.get("data-et") == Some("edge")
            {
                let points: Value = el
                    .get("data-points")
                    .and_then(|p| serde_json::from_str(p).ok())
                    .unwrap_or_else(|| json!([]));
                let commands: String = d.chars().filter(|c| c.is_ascii_alphabetic()).collect();
                edges.push(json!({
                    "id": el.get("data-id"),
                    "class": classes(&el.class),
                    "at": [num(round(parent_origin.0)), num(round(parent_origin.1))],
                    "points": points,
                    "commands": commands,
                    "d": numbers(d).into_iter().map(num).collect::<Vec<_>>(),
                    "markerStart": el.get("marker-start"),
                    "markerEnd": el.get("marker-end"),
                }));
            }
            if matches!(el.kind, Kind::G)
                && el.has_class("edgeLabel")
                && parent.is_some_and(|p| p.has_class("edgeLabels"))
            {
                let mut o = origin;
                for l in &el.children {
                    if matches!(l.kind, Kind::G) && l.has_class("label") {
                        if let Some(t) = l.at {
                            o = (origin.0 + t.0, origin.1 + t.1);
                        }
                        let mut v = label(l, o);
                        if let Value::Object(m) = &mut v {
                            let mut with_id = serde_json::Map::new();
                            with_id.insert("id".into(), json!(l.get("data-id")));
                            with_id.extend(std::mem::take(m));
                            *m = with_id;
                        }
                        edge_labels.push(v);
                    }
                }
            }
        },
    );
    json!({
        "viewBox": view_box,
        "maxWidth": max_width,
        "title": null,
        "nodes": nodes,
        "clusters": clusters,
        "edges": edges,
        "edgeLabels": edge_labels,
    })
}

fn classes(c: &str) -> String {
    c.split_ascii_whitespace().collect::<Vec<_>>().join(" ")
}

/// A label: where its box is, its size and its HTML.
fn label(g: &El, origin: (f64, f64)) -> Value {
    let mut fo: Option<&Text> = None;
    find_text(g, &mut fo);
    json!({
        "at": [num(round(origin.0)), num(round(origin.1))],
        "width": fo.map(|t| num(t.label.width)),
        "height": fo.map(|t| num(t.label.height)),
        "html": fo.map(|t| t.html.clone()),
        "class": classes(&g.class),
    })
}

fn find_text<'a>(el: &'a El, out: &mut Option<&'a Text>) {
    for c in &el.children {
        if out.is_some() {
            return;
        }
        if let Kind::Text(t) = &c.kind {
            *out = Some(t);
            return;
        }
        find_text(c, out);
    }
}

/// A visitor: an element, its origin, its parent's origin and its parent.
type Visit<'a, 'f> = dyn FnMut(&'a El, (f64, f64), (f64, f64), Option<&'a El>) + 'f;

/// Visits `el` and its descendants in document order with their origins (the sum of the
/// `translate`s down to them, theirs included), their parents' origins and their parents.
fn walk<'a>(el: &'a El, parent_origin: (f64, f64), f: &mut Visit<'a, '_>) {
    fn go<'a>(
        el: &'a El,
        parent: Option<&'a El>,
        parent_origin: (f64, f64),
        f: &mut Visit<'a, '_>,
    ) {
        let origin = match el.at {
            Some((x, y)) => (parent_origin.0 + x, parent_origin.1 + y),
            None => parent_origin,
        };
        f(el, origin, parent_origin, parent);
        for c in &el.children {
            go(c, Some(el), origin, f);
        }
    }
    // `el`'s own translate is already in `parent_origin` for the inner walks.
    let start = match el.at {
        Some((x, y)) => (parent_origin.0 - x, parent_origin.1 - y),
        None => parent_origin,
    };
    go(el, None, start, f);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_paths() {
        assert_eq!(
            path_box("M 0 -12 V 8 M -17 -5 H 17"),
            Some([-17.0, -12.0, 17.0, 8.0])
        );
        assert_eq!(numbers("M1,2L3.5,-4e2"), [1.0, 2.0, 3.5, -400.0]);
        let mut g = El::g("x");
        let mut r = El::new(
            Kind::Rect {
                x: 0.0,
                y: 0.0,
                w: 2.0,
                h: 2.0,
            },
            "",
        );
        r.at = Some((5.0, 5.0));
        g.children.push(r);
        assert_eq!(g.bbox(), Some([5.0, 5.0, 7.0, 7.0]));
    }
}
