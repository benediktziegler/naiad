// Ported from @mermaid-js/core 13.0.0, `src/svg/writer.ts`, `src/svg/encode.ts` and
// `src/svg/style.ts` (the streaming backing only), and `src/layout/hops/writer.ts` (the
// line-hop wrapper).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! A streaming SVG writer.
//!
//! Not ported yet: the element and attribute allow-list checks, the tree backing used for
//! `postRender` hooks (the icons extension's, the one naiad has, edits the written SVG
//! instead: [`crate::icons::post_render`]) and outlines.

use super::escape::{esc, esc_attr, esc_attr_into, esc_into, num_into};
use super::hops::HopStyle;
use std::rc::Rc;

use super::fragment::{Child, Fragment};
use crate::text::{LabelBox, Link, Run, Style};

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
    /// The render's user-space gradients, made on the first [`linear_gradient`](Self::linear_gradient).
    user: Option<UserGradients>,
    /// Line hops, when on: the style and what upstream's `hopWriter` tracks.
    hops: Option<Hops>,
}

/// What the line-hop wrapper (upstream's `hopWriter`) records while a render is written: the
/// coordinate frame of each open element and the edge lines, each with its frame.
#[derive(Debug)]
struct Hops {
    style: HopStyle,
    frames: Vec<usize>,
    next: usize,
    /// Each edge line: its path data, its frame and whether its `<g>` animates steps.
    lines: Vec<(String, usize, bool)>,
    /// The last edge line noted while its frame is still open, with that frame depth.
    current: Option<(usize, usize)>,
}

impl Hops {
    fn top(&self) -> usize {
        self.frames.last().copied().unwrap_or(0)
    }

    /// Notes that the current edge line animates steps when its `<g>` holds a highlight.
    fn mark_step(&mut self, tag: &str, attrs: &[Attr]) {
        if let Some((i, _)) = self.current
            && tag == "path"
            && attrs.iter().any(|(n, v)| {
                *n == "class" && matches!(v, Some(Value::Str(c)) if c == "edge-step-highlight")
            })
        {
            self.lines[i].2 = true;
        }
    }

    /// The frame of an element with `attrs`: its own when it has a `transform`.
    fn frame_of(&mut self, attrs: &[Attr]) -> usize {
        if attrs.iter().any(|(n, v)| *n == "transform" && v.is_some()) {
            self.next += 1;
            self.next
        } else {
            self.top()
        }
    }

    /// `svg` with the hopped lines' new path data. The lines are in the markup in drawing
    /// order: each is looked for after the one before.
    fn apply(self, svg: String) -> String {
        if self.lines.len() < 2 {
            return svg;
        }
        let mut hopped: Vec<Option<String>> = vec![None; self.lines.len()];
        let mut frames: Vec<(usize, Vec<usize>)> = Vec::new();
        for (i, (_, frame, _)) in self.lines.iter().enumerate() {
            match frames.iter_mut().find(|(f, _)| f == frame) {
                Some((_, list)) => list.push(i),
                None => frames.push((*frame, vec![i])),
            }
        }
        let mut any = false;
        for (_, list) in &frames {
            let paths: Vec<&str> = list.iter().map(|&i| self.lines[i].0.as_str()).collect();
            for (k, d) in super::hops::hop_paths(&paths, self.style)
                .into_iter()
                .enumerate()
            {
                if d.is_some() {
                    any = true;
                    hopped[list[k]] = d;
                }
            }
        }
        if !any {
            return svg;
        }
        let mut out = String::with_capacity(svg.len());
        let mut at = 0;
        for ((d, _, step), new) in self.lines.iter().zip(&hopped) {
            let written = format!(" d=\"{}\"", esc_attr(d));
            let Some(i) = svg[at..].find(&written).map(|i| i + at) else {
                continue;
            };
            out.push_str(&svg[at..i]);
            match new {
                Some(n) => {
                    out.push_str(" d=\"");
                    esc_attr_into(&mut out, n);
                    out.push('"');
                }
                None => out.push_str(&written),
            }
            at = i + written.len();
            // A step edge's highlight and `<animateMotion>` follow its line in its `<g>`
            // (upstream's `rewriteStepEdge`).
            if *step {
                let Some(end) = svg[at..].find("</g>").map(|e| e + at) else {
                    continue;
                };
                let chunk = &svg[at..end];
                match new {
                    Some(n) => out.push_str(&sync_step_marks(chunk, d, n)),
                    None => out.push_str(chunk),
                }
                at = end;
            }
        }
        out.push_str(&svg[at..]);
        out
    }
}

/// One hopped step edge's `<g>` after its line: the highlight's `d` and the
/// `<animateMotion path>` follow the new path data (upstream's `syncStepMarks`).
fn sync_step_marks(chunk: &str, old: &str, new: &str) -> String {
    let updated = chunk.replacen(
        &format!(" d=\"{}\"", esc_attr(old)),
        &format!(" d=\"{}\"", esc_attr(new)),
        1,
    );
    const MOTION: &str = "<animateMotion path=\"";
    let Some(i) = updated.find(MOTION) else {
        return updated;
    };
    let from = i + MOTION.len();
    let Some(end) = updated[from..].find('"').map(|e| e + from) else {
        return updated;
    };
    format!(
        "{}{}{}",
        &updated[..from],
        esc_attr(&super::hops::to_origin_path(new)),
        &updated[end..]
    )
}

/// A user-space `<linearGradient>` along y = `y`, from `from` at `x1` to `to` at `x2`.
#[derive(Debug, Clone, Copy)]
pub struct LinearGradient<'a> {
    /// Where the gradient starts.
    pub x1: f64,
    /// Where it ends.
    pub x2: f64,
    /// Its height.
    pub y: f64,
    /// The colour at `x1`: a colour that passes [`check_color`](super::check_color).
    pub from: &'a str,
    /// The colour at `x2`.
    pub to: &'a str,
}

/// The render's user-space gradients, keyed by their written ends and stops, so equal ones
/// share an id. A hash that two different gradients share is hashed again, so ids stay unique.
#[derive(Debug, Default)]
struct UserGradients {
    ids: std::collections::HashMap<String, String>,
    taken: std::collections::HashSet<String>,
    markup: String,
}

/// A `<linearGradient>`'s two stops, `from` at 0 and `to` at 1, and its end tag.
fn stops_and_end(out: &mut String, from: &str, to: &str) {
    out.push_str("<stop offset=\"0\" stop-color=\"");
    esc_attr_into(out, from);
    out.push_str("\"/><stop offset=\"1\" stop-color=\"");
    esc_attr_into(out, to);
    out.push_str("\"/></linearGradient>");
}

impl SvgWriter {
    /// An empty writer.
    pub fn new() -> Self {
        Self::default()
    }

    /// An empty writer with line hops in `style` ([`set_line_hops`](Self::set_line_hops)).
    pub fn with_line_hops(style: Option<HopStyle>) -> Self {
        let mut w = Self::default();
        w.set_line_hops(style);
        w
    }

    /// Sets the theme's gradient. When a `fill` or `stroke` refers to it, [`finish`](Self::finish)
    /// writes its `<defs>` as the root's first child.
    pub fn set_gradient(&mut self, gradient: Option<crate::theme::Gradient>) {
        self.gradient = gradient.map(|g| {
            let r = format!("url(#{})", g.id);
            (g, r)
        });
    }

    /// Turns line hops on (upstream's `hopWriter`, D537) or off: edge lines written with
    /// [`outline`](Self::outline) (role `edge`, a `path` with string `d`) that cross another in
    /// the same coordinate frame (the space under the nearest element with a `transform`) hop
    /// over it in [`finish`](Self::finish). Call it before writing anything.
    pub fn set_line_hops(&mut self, style: Option<HopStyle>) {
        self.hops = style.map(|style| Hops {
            style,
            frames: vec![0],
            current: None,
            next: 0,
            lines: Vec::new(),
        });
    }

    /// `url(#id)` of a user-space gradient (upstream's `linearGradient`), declared in the
    /// root's `<defs>` by [`finish`](Self::finish). `scope` is the render's style scope
    /// ([`Theme::scope`](crate::theme::Theme::scope)), the ids' prefix. Upstream throws on a
    /// stop colour that [`check_color`](super::check_color) would change, so callers pass only
    /// checked colours (debug builds and the fuzz targets assert it).
    pub fn linear_gradient(&mut self, scope: &str, g: &LinearGradient<'_>) -> String {
        debug_assert!(
            [g.from, g.to]
                .iter()
                .all(|c| super::check_color(c).as_deref() == Some(*c)),
            "unchecked gradient colour: {} or {}",
            g.from,
            g.to
        );
        let user = self.user.get_or_insert_with(UserGradients::default);
        let (mut x1, mut x2, mut y) = (String::new(), String::new(), String::new());
        num_into(&mut x1, g.x1);
        num_into(&mut x2, g.x2);
        num_into(&mut y, g.y);
        let ends = format!(" x1=\"{x1}\" y1=\"{y}\" x2=\"{x2}\" y2=\"{y}\"");
        let key = format!("{ends}{} {}", g.from, g.to);
        if let Some(id) = user.ids.get(&key) {
            return format!("url(#{id})");
        }
        let mut k = key.clone();
        let id = loop {
            let id = format!("{scope}-g-{}", super::style::hash36(&k));
            if !user.taken.contains(&id) {
                break id;
            }
            k.push(' ');
        };
        user.ids.insert(key, id.clone());
        user.taken.insert(id.clone());
        user.markup.push_str(&format!(
            "<linearGradient id=\"{id}\" gradientUnits=\"userSpaceOnUse\"{ends}>"
        ));
        stops_and_end(&mut user.markup, g.from, g.to);
        format!("url(#{id})")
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
                Value::Num(n) if *name == "dur" => s.push_str(&super::escape::format_duration(*n)),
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
                    for (i, p) in ns.as_chunks::<2>().0.iter().enumerate() {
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
        if let Some(h) = &mut self.hops {
            h.mark_step(tag, attrs);
            let f = h.frame_of(attrs);
            h.frames.push(f);
        }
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
        if let Some(h) = &mut self.hops {
            h.frames.pop();
            if h.current.is_some_and(|(_, depth)| h.frames.len() < depth) {
                h.current = None;
            }
        }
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
        if let Some(h) = &mut self.hops {
            h.mark_step(tag, attrs);
        }
        self.flush();
        self.out.push('<');
        self.out.push_str(tag);
        self.attrs(tag, attrs);
        self.out.push_str("/>");
    }

    /// Writes an outline: a shape a host's outline drawer may replace (`role` names it), else
    /// the plain element. naiad has no outline drawers yet, so this is always the plain
    /// element; the call keeps upstream's call sites and their roles. With line hops on
    /// ([`set_line_hops`](Self::set_line_hops)), an `edge` path is one of the lines that hop.
    pub fn outline(&mut self, role: &'static str, tag: &'static str, attrs: &[Attr]) {
        if let Some(h) = &mut self.hops
            && role == "edge"
            && tag == "path"
            && let Some((_, Some(Value::Str(d)))) = attrs.iter().find(|(n, _)| *n == "d")
        {
            let frame = h.frame_of(attrs);
            h.current = Some((h.lines.len(), h.frames.len()));
            h.lines.push((d.clone(), frame, false));
        }
        self.leaf(tag, attrs);
    }

    /// Writes an edge line drawn plain in every look (upstream's `plainEdge`): a `<path>` that,
    /// with line hops on, is one of the lines that hop.
    pub fn plain_edge(&mut self, attrs: &[Attr]) {
        self.outline("edge", "path", attrs);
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
    /// box is left-aligned. `attrs` go on the `<text>` element. Inside an open `<a>`, the
    /// label's own links are flattened and its `NESTED_LINK` warning given.
    pub fn label(&mut self, label: &LabelBox, cx: f64, cy: f64, attrs: &[Attr]) {
        let in_anchor = self.stack.contains(&"a");
        let lines = &label.lines;
        if lines.is_empty() {
            return;
        }
        let left = label.left.then_some(cx - label.width / 2.0);
        let anchor = if left.is_none() { "middle" } else { "start" };
        let x_of = |i: usize| left.map_or(cx, |l| l + label.indents.get(i).copied().unwrap_or(0.0));
        let only = (lines.len() == 1 && lines[0].len() == 1).then(|| &lines[0][0]);
        if let Some(run) = only.filter(|r| {
            !r.is_box() && span_attrs(r, None).is_empty() && (r.link.is_none() || in_anchor)
        }) {
            if run.link.is_some() {
                nested_link(label);
            }
            // As upstream spreads them over `attrs`: a key `attrs` has keeps its place.
            let mut a = Attrs(attrs.to_vec());
            a.set("x", Value::from(x_of(0)));
            a.set("y", Value::from(cy - label.height / 2.0 + label.baseline));
            a.set("text-anchor", Value::from(anchor));
            self.open("text", &a);
            self.text(&run.text);
            self.close();
            return;
        }
        if lines.iter().any(|l| l.iter().any(Run::is_box)) {
            self.label_boxed(label, cx, cy, attrs, in_anchor);
            return;
        }
        let top = cy - label.height / 2.0;
        let mut a = Attrs(attrs.to_vec());
        a.set("text-anchor", Value::from(anchor));
        a.set("xml:space", Value::from("preserve"));
        self.open("text", &a);
        let mut nested = false;
        for (i, line) in lines.iter().enumerate() {
            let y = top + i as f64 * label.line_height + label.baseline;
            let x = x_of(i);
            if line.is_empty() {
                self.open("tspan", &[("x", Some(x.into())), ("y", Some(y.into()))]);
                self.text(" ");
                self.close();
                continue;
            }
            let mut state = LinkState::default();
            for (j, run) in line.iter().enumerate() {
                let pos = if j == 0 { Some((x, y)) } else { None };
                self.linked_tspan(run, pos, in_anchor, &mut state);
            }
            if state.anchor.is_some() {
                self.close();
            }
            nested |= state.nested;
        }
        self.close();
        if nested {
            nested_link(label);
        }
    }

    /// Opens the inline `<a>` of `link` (upstream's `openLink`).
    fn open_link(&mut self, link: &Link, underline: bool) {
        self.open(
            "a",
            &[
                ("href", Some(link.href.as_str().into())),
                ("target", Some(link.target.as_str().into())),
                ("text-decoration", underline.then(|| "underline".into())),
                ("cursor", Some("pointer".into())),
            ],
        );
        if let Some(title) = &link.title {
            self.open("title", &[]);
            self.text(title);
            self.close();
        }
    }

    /// Switches the open inline `<a>` to `link` (upstream's `switchLink`).
    fn switch_link(&mut self, open: Option<Rc<Link>>, link: Option<&Rc<Link>>) -> Option<Rc<Link>> {
        if match (&open, link) {
            (None, None) => true,
            (Some(a), Some(b)) => Rc::ptr_eq(a, b) || **a == **b,
            _ => false,
        } {
            return open;
        }
        if open.is_some() {
            self.close();
        }
        if let Some(l) = link {
            self.open_link(l, true);
        }
        link.cloned()
    }

    /// A text run as a `<tspan>`, inside its link's `<a>` (upstream's `writeLinkedTspan`).
    fn linked_tspan(
        &mut self,
        run: &Run,
        pos: Option<(f64, f64)>,
        in_anchor: bool,
        state: &mut LinkState,
    ) {
        if in_anchor {
            state.nested |= run.link.is_some();
        } else {
            state.anchor = self.switch_link(state.anchor.take(), run.link.as_ref());
        }
        self.open("tspan", &span_attrs(run, pos));
        self.text(&run.text);
        self.close();
    }

    /// Replays `node`, dropping its `<a>` elements when `flatten` (upstream's
    /// `writeFragmentInner`): a dropped `<a>` keeps its other attributes on a `<tspan>` (in
    /// text) or `<g>`. Returns whether it dropped one.
    fn fragment_flat(&mut self, node: &Fragment, flatten: bool, in_text: bool) -> bool {
        let drop = flatten && node.tag == "a";
        if node.children.is_empty() {
            if !drop {
                self.leaf(node.tag, &node.attrs);
            }
            return drop;
        }
        let wrapped = if drop {
            let kept: Vec<Attr> = node
                .attrs
                .iter()
                .filter(|(k, v)| v.is_some() && !matches!(*k, "href" | "target" | "rel" | "cursor"))
                .cloned()
                .collect();
            if kept.is_empty() {
                false
            } else {
                self.open(if in_text { "tspan" } else { "g" }, &kept);
                true
            }
        } else {
            self.open(node.tag, &node.attrs);
            true
        };
        let in_text = in_text || matches!(node.tag, "text" | "tspan" | "title" | "desc");
        let mut nested = false;
        for child in &node.children {
            match child {
                Child::Text(t) => self.text(t),
                Child::Node(n) => nested |= self.fragment_flat(n, flatten, in_text),
            }
        }
        if wrapped {
            self.close();
        }
        drop || nested
    }

    /// A label with inline boxes: every line is placed from its measured widths, with
    /// `text-anchor: start`, so the text after a box starts where the box ends. Text runs and
    /// inline `<g>` boxes are interleaved in reading order (#9293): consecutive text runs without
    /// a box between them share one `<text>`, and each box is translated to its top-left corner,
    /// its baseline on the line's, carrying the label's paint, `data-id` and cursor.
    fn label_boxed(&mut self, label: &LabelBox, cx: f64, cy: f64, attrs: &[Attr], in_anchor: bool) {
        let top = cy - label.height / 2.0;
        let left = label.left.then_some(cx - label.width / 2.0);
        let mut text_attrs = Attrs(attrs.to_vec());
        text_attrs.set("text-anchor", Value::from("start"));
        text_attrs.set("xml:space", Value::from("preserve"));
        let mut open = false;
        let mut state = LinkState::default();
        for (i, line) in label.lines.iter().enumerate() {
            let y = top + label.baseline_of(i);
            let width: f64 = line.iter().map(|r| r.width).sum();
            let mut x = match left {
                None => cx - width / 2.0,
                Some(l) => l + label.indents.get(i).copied().unwrap_or(0.0),
            };
            let mut placed = false;
            state.anchor = None;
            for run in line {
                if let Some(b) = &run.inline {
                    state.anchor = self.switch_link(state.anchor.take(), None);
                    if open {
                        self.close();
                        open = false;
                    }
                    state.nested |= self.inline_box(x, y - b.baseline, run, attrs, in_anchor);
                    placed = false;
                    x += run.width;
                    continue;
                }
                if !open {
                    self.open("text", &text_attrs);
                    // Only the first `<text>` carries the label's id and AST reference.
                    text_attrs.set("id", None);
                    text_attrs.set("data-ast", None);
                    open = true;
                }
                self.linked_tspan(run, (!placed).then_some((x, y)), in_anchor, &mut state);
                placed = true;
                x += run.width;
            }
            if state.anchor.is_some() {
                self.close();
            }
        }
        if open {
            self.close();
        }
        if state.nested {
            nested_link(label);
        }
    }

    /// An inline box as a `<g>` at its top-left corner (upstream's `writeInlineBox`). Returns
    /// whether a link was flattened in it.
    fn inline_box(&mut self, x: f64, y: f64, run: &Run, attrs: &[Attr], in_anchor: bool) -> bool {
        let get = |name: &str| {
            attrs
                .iter()
                .find(|(n, _)| *n == name)
                .and_then(|(_, v)| v.clone())
        };
        let at = super::path::translate(x, y);
        let transform = match get("transform") {
            None => at,
            Some(Value::Str(t)) => super::path::transforms(&[&t, &at]),
            Some(_) => at,
        };
        self.open(
            "g",
            &[
                ("class", get("class")),
                ("fill", get("fill")),
                ("style", get("style")),
                ("data-id", get("data-id")),
                ("cursor", get("cursor")),
                ("transform", Some(Value::Str(transform))),
            ],
        );
        let linked = run.link.is_some() && !in_anchor;
        if let Some(l) = run.link.as_ref().filter(|_| linked) {
            self.open_link(l, false);
        }
        let node = &run.inline.as_ref().expect("a box run").node;
        let inner = self.fragment_flat(node, in_anchor || linked, false);
        if linked {
            self.close();
        }
        self.close();
        inner || (run.link.is_some() && in_anchor)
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
        let theme = match self.gradient {
            Some((g, _)) if self.referred => Some(g),
            _ => None,
        };
        let user = self.user.map(|u| u.markup);
        let svg = with_defs(self.out, theme.as_ref(), user.as_deref());
        match self.hops {
            Some(h) => h.apply(svg),
            None => svg,
        }
    }
}

/// `svg` with the gradients' `<defs>` as the root's first child: the theme's gradient when an
/// element refers to it, then the user-space ones. Attribute values escape `>`, so the first
/// `>` ends the root's start tag.
fn with_defs(svg: String, g: Option<&crate::theme::Gradient>, user: Option<&str>) -> String {
    if g.is_none() && user.is_none() {
        return svg;
    }
    let end = svg
        .find('>')
        .expect("the gradient is referred to by an empty root");
    let mut defs = String::from("<defs>");
    if let Some(g) = g {
        defs.push_str(&format!(
            "<linearGradient id=\"{}\" gradientUnits=\"objectBoundingBox\" x1=\"0\" y1=\"0\" x2=\"1\" y2=\"0\">",
            esc(&g.id)
        ));
        stops_and_end(&mut defs, &g.start, &g.stop);
    }
    defs.push_str(user.unwrap_or(""));
    defs.push_str("</defs>");
    format!("{}{defs}{}", &svg[..=end], &svg[end + 1..])
}

/// The open inline `<a>` of a line and whether a link was flattened.
#[derive(Default)]
struct LinkState {
    anchor: Option<Rc<Link>>,
    nested: bool,
}

/// Gives `label`'s `NESTED_LINK` warning, when it has one.
fn nested_link(label: &LabelBox) {
    if let Some(n) = &label.nested_link {
        n.warn();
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
    if let Some(size) = run.attrs.font_size {
        a.push(("font-size", Some(size.into())));
    }
    if let Some(dy) = run.attrs.dy {
        a.push(("dy", Some(dy.into())));
    }
    if s.has(Style::BOLD) {
        a.push(("font-weight", Some("bold".into())));
    }
    if s.has(Style::ITALIC) {
        a.push(("font-style", Some("italic".into())));
    }
    let decoration = match (s.has(Style::UNDERLINE), s.has(Style::STRIKE)) {
        (true, true) => Some("underline line-through"),
        (true, false) => Some("underline"),
        (false, true) => Some("line-through"),
        (false, false) => None,
    };
    if let Some(d) = decoration {
        a.push(("text-decoration", Some(d.into())));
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
