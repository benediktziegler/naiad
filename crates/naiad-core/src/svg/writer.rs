// Ported from @mermaid-js/core 13.0.0-alpha.2, `src/svg/writer.ts`, `src/svg/encode.ts` and
// `src/svg/style.ts` (the streaming backing only).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! A streaming SVG writer.
//!
//! Not ported yet: the element and attribute allow-list checks, the tree backing used for
//! `postRender` hooks, outlines and labels with inline boxes.

use super::escape::{esc, esc_attr_into, esc_into, num_into};
use crate::text::{LabelBox, Run, Style};

/// An attribute value.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// A number, written with [`num`].
    Num(f64),
    /// Text, escaped.
    Str(String),
    /// A number list such as a `viewBox`, space separated.
    Nums(Vec<f64>),
    /// A `points` list: pairs joined with commas, pairs separated by spaces.
    Points(Vec<f64>),
}

impl From<f64> for Value {
    fn from(v: f64) -> Self {
        Value::Num(v)
    }
}

impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Value::Str(v.to_owned())
    }
}

impl From<String> for Value {
    fn from(v: String) -> Self {
        Value::Str(v)
    }
}

impl From<&String> for Value {
    fn from(v: &String) -> Self {
        Value::Str(v.clone())
    }
}

/// One attribute; `None` values are skipped, as upstream skips `undefined`.
pub type Attr = (&'static str, Option<Value>);

/// Attributes in order, with JavaScript object semantics: setting a name already present
/// replaces its value in place, so `{...a, ...b}` is `a.extend(&b)`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Attrs(pub Vec<Attr>);

impl Attrs {
    /// No attributes.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets `name` (in place when present).
    pub fn set(&mut self, name: &'static str, value: impl Into<Option<Value>>) -> &mut Self {
        let value = value.into();
        match self.0.iter_mut().find(|(n, _)| *n == name) {
            Some(slot) => slot.1 = value,
            None => self.0.push((name, value)),
        }
        self
    }

    /// `set`, builder style.
    pub fn with(mut self, name: &'static str, value: impl Into<Option<Value>>) -> Self {
        self.set(name, value);
        self
    }

    /// Spreads `other` over these attributes.
    pub fn extend(&mut self, other: &Attrs) -> &mut Self {
        for (n, v) in &other.0 {
            self.set(n, v.clone());
        }
        self
    }

    /// `extend`, builder style.
    pub fn spread(mut self, other: &Attrs) -> Self {
        self.extend(other);
        self
    }

    /// The value of `name`, if set and defined.
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.0
            .iter()
            .find(|(n, _)| *n == name)
            .and_then(|(_, v)| v.as_ref())
    }

    /// The text of `name`, if set to text.
    pub fn str(&self, name: &str) -> Option<&str> {
        match self.get(name) {
            Some(Value::Str(s)) => Some(s),
            _ => None,
        }
    }

    /// Whether no attribute is set.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl std::ops::Deref for Attrs {
    type Target = [Attr];
    fn deref(&self) -> &[Attr] {
        &self.0
    }
}

/// Writes SVG markup into a string.
#[derive(Debug, Default)]
pub struct SvgWriter {
    out: String,
    stack: Vec<&'static str>,
    pending: bool,
    /// The theme's gradient, and `url(#id)`, the value of an outline that refers to it.
    gradient: Option<(crate::theme::Gradient, String)>,
    referred: bool,
}

impl SvgWriter {
    /// An empty writer.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the theme's gradient. When a `fill` or `stroke` refers to it, [`finish`](Self::finish)
    /// writes its `<defs>` as the root's first child.
    pub fn set_gradient(&mut self, gradient: Option<crate::theme::Gradient>) {
        self.gradient = gradient.map(|g| {
            let r = format!("url(#{})", g.id);
            (g, r)
        });
    }

    /// Writes the attributes into the markup.
    fn attrs(&mut self, tag: &str, attrs: &[Attr]) {
        let blank = tag == "a"
            && attrs
                .iter()
                .any(|(n, v)| *n == "target" && matches!(v, Some(Value::Str(t)) if t == "_blank"));
        let mut rel = false;
        let s = &mut self.out;
        for (name, value) in attrs {
            let Some(value) = value else { continue };
            if *name == "rel" && blank {
                s.push_str(" rel=\"noopener noreferrer\"");
                rel = true;
                continue;
            }
            s.push(' ');
            s.push_str(name);
            s.push_str("=\"");
            match value {
                Value::Num(n) => num_into(s, *n),
                Value::Nums(ns) => {
                    for (i, n) in ns.iter().enumerate() {
                        if i > 0 {
                            s.push(' ');
                        }
                        num_into(s, *n);
                    }
                }
                Value::Points(ns) => {
                    for (i, p) in ns.chunks_exact(2).enumerate() {
                        if i > 0 {
                            s.push(' ');
                        }
                        num_into(s, p[0]);
                        s.push(',');
                        num_into(s, p[1]);
                    }
                }
                Value::Str(v) => {
                    if let Some((_, r)) = &self.gradient
                        && v == r
                        && (*name == "stroke" || *name == "fill")
                    {
                        self.referred = true;
                    }
                    esc_attr_into(s, v);
                }
            }
            s.push('"');
        }
        if blank && !rel {
            s.push_str(" rel=\"noopener noreferrer\"");
        }
    }

    fn flush(&mut self) {
        if self.pending {
            self.out.push('>');
            self.pending = false;
        }
    }

    /// Opens `<tag …>`; written as `<tag …/>` if closed with nothing inside.
    pub fn open(&mut self, tag: &'static str, attrs: &[Attr]) {
        self.flush();
        self.out.push('<');
        self.out.push_str(tag);
        self.attrs(tag, attrs);
        self.pending = true;
        self.stack.push(tag);
    }

    /// Closes the innermost open element.
    ///
    /// # Panics
    ///
    /// Without a matching [`open`](Self::open).
    pub fn close(&mut self) {
        let tag = self.stack.pop().expect("close() without a matching open()");
        if self.pending {
            self.out.push_str("/>");
            self.pending = false;
        } else {
            self.out.push_str("</");
            self.out.push_str(tag);
            self.out.push('>');
        }
    }

    /// Writes an empty element `<tag …/>`.
    pub fn leaf(&mut self, tag: &'static str, attrs: &[Attr]) {
        self.flush();
        self.out.push('<');
        self.out.push_str(tag);
        self.attrs(tag, attrs);
        self.out.push_str("/>");
    }

    /// Writes an outline: a shape a host's outline drawer may replace (`role` names it), else
    /// the plain element. naiad has no outline drawers yet, so this is always the plain
    /// element; the call keeps upstream's call sites and their roles.
    pub fn outline(&mut self, role: &'static str, tag: &'static str, attrs: &[Attr]) {
        let _ = role;
        self.leaf(tag, attrs);
    }

    /// Writes escaped text into the open element.
    pub fn text(&mut self, content: &str) {
        // Flushing writes the pending `>`, which escaped text that is empty must not.
        if self.pending {
            let end = self.out.len();
            self.flush();
            esc_into(&mut self.out, content);
            if self.out.len() == end + 1 {
                self.out.truncate(end);
                self.pending = true;
            }
        } else {
            esc_into(&mut self.out, content);
        }
    }

    /// Writes a laid-out label centred on (`cx`, `cy`), or starting at its left edge when the
    /// box is left-aligned. `attrs` go on the `<text>` element.
    pub fn label(&mut self, label: &LabelBox, cx: f64, cy: f64, attrs: &[Attr]) {
        let lines = &label.lines;
        if lines.is_empty() {
            return;
        }
        let top = cy - label.height / 2.0;
        let left = label.left.then(|| cx - label.width / 2.0);
        let anchor = if left.is_none() { "middle" } else { "start" };
        let x_of = |i: usize| left.map_or(cx, |l| l + label.indents.get(i).copied().unwrap_or(0.0));
        let only = (lines.len() == 1 && lines[0].len() == 1).then(|| &lines[0][0]);
        if let Some(run) = only.filter(|r| r.style == Style::NONE) {
            let mut a = attrs.to_vec();
            a.push(("x", Some(x_of(0).into())));
            a.push(("y", Some((top + label.baseline).into())));
            a.push(("text-anchor", Some(anchor.into())));
            self.open("text", &a);
            self.text(&run.text);
            self.close();
            return;
        }
        let mut a = attrs.to_vec();
        a.push(("text-anchor", Some(anchor.into())));
        a.push(("xml:space", Some("preserve".into())));
        self.open("text", &a);
        for (i, line) in lines.iter().enumerate() {
            let y = top + i as f64 * label.line_height + label.baseline;
            let x = x_of(i);
            if line.is_empty() {
                self.open("tspan", &[("x", Some(x.into())), ("y", Some(y.into()))]);
                self.text(" ");
                self.close();
                continue;
            }
            for (j, run) in line.iter().enumerate() {
                let pos = if j == 0 { Some((x, y)) } else { None };
                self.open("tspan", &span_attrs(run, pos));
                self.text(&run.text);
                self.close();
            }
        }
        self.close();
    }

    /// Writes a `<style>` element.
    pub fn style_sheet(&mut self, css: &str) {
        self.flush();
        self.out.push_str("<style>");
        esc_into(&mut self.out, css);
        self.out.push_str("</style>");
    }

    /// The markup.
    ///
    /// # Panics
    ///
    /// With an element still open.
    pub fn finish(self) -> String {
        assert!(
            self.stack.is_empty(),
            "finish() with <{}> still open",
            self.stack.last().unwrap_or(&"")
        );
        match self.gradient {
            Some((g, _)) if self.referred => with_gradient(&self.out, &g),
            _ => self.out,
        }
    }
}

/// `svg` with the gradient's `<defs>` as the root's first child.
fn with_gradient(svg: &str, g: &crate::theme::Gradient) -> String {
    let end = svg
        .find('>')
        .expect("the gradient is referred to by an empty root");
    let stop = |offset: u8, color: &str| {
        format!("<stop offset=\"{offset}\" stop-color=\"{}\"/>", esc(color))
    };
    format!(
        "{}<defs><linearGradient id=\"{}\" gradientUnits=\"objectBoundingBox\" x1=\"0\" y1=\"0\" x2=\"1\" y2=\"0\">{}{}</linearGradient></defs>{}",
        &svg[..=end],
        esc(&g.id),
        stop(0, &g.start),
        stop(1, &g.stop),
        &svg[end + 1..]
    )
}

fn span_attrs(run: &Run, pos: Option<(f64, f64)>) -> Vec<Attr> {
    let mut a: Vec<Attr> = Vec::new();
    if let Some((x, y)) = pos {
        a.push(("x", Some(x.into())));
        a.push(("y", Some(y.into())));
    }
    let s = run.style;
    if s.has(Style::MONO) {
        a.push(("font-family", Some("monospace".into())));
    }
    if s.has(Style::BOLD) {
        a.push(("font-weight", Some("bold".into())));
    }
    if s.has(Style::ITALIC) {
        a.push(("font-style", Some("italic".into())));
    }
    if s.has(Style::UNDERLINE) {
        a.push(("text-decoration", Some("underline".into())));
    }
    a
}

/// A length in px, as `12.5px`.
pub fn px(value: f64) -> String {
    let mut out = String::new();
    num_into(&mut out, value);
    out.push_str("px");
    out
}

/// Declarations joined as a `style` attribute value, then `tail` (already checked) appended.
pub fn style_text(declarations: &[(&str, String)], tail: &str) -> String {
    let mut out = String::new();
    for (i, (p, v)) in declarations.iter().enumerate() {
        if i > 0 {
            out.push(';');
        }
        out.push_str(p);
        out.push(':');
        out.push_str(v);
    }
    if !tail.is_empty() {
        if !out.is_empty() {
            out.push(';');
        }
        out.push_str(tail);
    }
    out
}
