// Ported from @mermaid-js/core 13.0.0-alpha.1, `src/svg/writer.ts`, `src/svg/encode.ts` and
// `src/svg/style.ts` (the streaming backing only).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! A streaming SVG writer.
//!
//! Not ported yet: the element and attribute allow-list checks, the tree backing used for
//! `postRender` hooks, gradients, outlines and labels with inline boxes.

use super::escape::{esc, esc_attr, num};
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

/// Writes SVG markup into a string.
#[derive(Debug, Default)]
pub struct SvgWriter {
    out: String,
    stack: Vec<&'static str>,
    pending: bool,
}

impl SvgWriter {
    /// An empty writer.
    pub fn new() -> Self {
        Self::default()
    }

    fn attrs(attrs: &[Attr]) -> String {
        let mut s = String::new();
        for (name, value) in attrs {
            let Some(value) = value else { continue };
            s.push(' ');
            s.push_str(name);
            s.push_str("=\"");
            match value {
                Value::Num(n) => s.push_str(&num(*n)),
                Value::Nums(ns) => {
                    s.push_str(&ns.iter().map(|n| num(*n)).collect::<Vec<_>>().join(" "))
                }
                Value::Str(v) => s.push_str(&esc_attr(v)),
            }
            s.push('"');
        }
        s
    }

    fn flush(&mut self) {
        if self.pending {
            self.out.push('>');
            self.pending = false;
        }
    }

    /// Opens `<tag …>`; written as `<tag …/>` if closed with nothing inside.
    pub fn open(&mut self, tag: &'static str, attrs: &[Attr]) {
        let a = Self::attrs(attrs);
        self.flush();
        self.out.push('<');
        self.out.push_str(tag);
        self.out.push_str(&a);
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
        let a = Self::attrs(attrs);
        self.flush();
        self.out.push('<');
        self.out.push_str(tag);
        self.out.push_str(&a);
        self.out.push_str("/>");
    }

    /// Writes escaped text into the open element.
    pub fn text(&mut self, content: &str) {
        let e = esc(content);
        if e.is_empty() {
            return;
        }
        self.flush();
        self.out.push_str(&e);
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
        self.out.push_str(&esc(css));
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
        self.out
    }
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
    num(value) + "px"
}

/// Declarations joined as a `style` attribute value, then `tail` (already checked) appended.
pub fn style_text(declarations: &[(&str, String)], tail: &str) -> String {
    let mut out = declarations
        .iter()
        .map(|(p, v)| format!("{p}:{v}"))
        .collect::<Vec<_>>()
        .join(";");
    if !tail.is_empty() {
        if !out.is_empty() {
            out.push(';');
        }
        out.push_str(tail);
    }
    out
}
