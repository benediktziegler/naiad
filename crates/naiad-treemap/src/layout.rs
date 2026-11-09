// Ported from mermaid 12.3.0, `src/diagrams/treemap/renderer.ts` (sizes, label fitting and
// the viewBox of `setupViewPortForSVG`), from d3-hierarchy 3.1.2, `src/hierarchy/index.js`,
// `src/hierarchy/sum.js`, `src/hierarchy/sort.js`, `src/hierarchy/iterator.js`,
// `src/treemap/index.js`, `src/treemap/squarify.js`, `src/treemap/dice.js`,
// `src/treemap/slice.js` and `src/treemap/round.js`, and from d3-scale 4.0.2, `src/ordinal.js`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
// d3: Copyright 2010-2026 Mike Bostock. ISC License (see THIRD_PARTY_NOTICES).

//! Lays a treemap out as Mermaid 12 does: d3's squarified treemap of the summed values, with
//! labels fitted to their boxes by measured width, and the viewBox around what is drawn.
//!
//! v12 measures with the browser (`getComputedTextLength`, `getBBox`); naiad measures a text
//! with the [`Measurer`] at the font size its style ends up with, bold where it asks for it,
//! and bounds it by its advance width (placed by its anchor) and its ascent plus descent
//! (placed by its baseline). The conformance generator gives v12 the same measurer.

use std::collections::HashMap;

use naiad_core::jsnum;
use naiad_core::text::{Font, Measurer, Style};
use naiad_core::v12::format::{Format, InvalidFormat};
use naiad_core::{Diagnostic, Range};

use crate::config::TreemapConfig;
use crate::model::TreemapModel;

/// A section's header height.
pub const SECTION_HEADER_HEIGHT: f64 = 25.0;
/// The padding inside a section, left, right and below.
pub const SECTION_INNER_PADDING: f64 = 10.0;
/// The title row's height.
pub const TITLE_HEIGHT: f64 = 30.0;
/// The section labels' font size.
pub const SECTION_LABEL_SIZE: f64 = 12.0;
/// The section values' font size.
pub const SECTION_VALUE_SIZE: f64 = 10.0;
/// The title's font size (`.treemapTitle`).
pub const TITLE_SIZE: f64 = 14.0;
/// More leaves than this make a "complex" treemap with smaller labels.
pub const COMPLEX_LEAVES: usize = 20;

/// d3-hierarchy's golden ratio, the squarified treemap's target aspect ratio.
fn phi() -> f64 {
    f64::midpoint(1.0, 5f64.sqrt())
}

/// v12's value formatter, built from `valueFormat` with its `$` forms.
#[derive(Debug, Clone)]
pub enum ValueFormat {
    /// `format(spec)`, or `format(",")` when `spec` does not read.
    Plain(Format),
    /// `"$" + format(spec)`; an error when `spec` does not read (v12 fails the render the
    /// first time it formats a value).
    Dollar(Result<Format, InvalidFormat>),
}

impl ValueFormat {
    /// The formatter for `valueFormat` (empty means `,`).
    pub fn new(spec: &str) -> Self {
        let spec = if spec.is_empty() { "," } else { spec };
        let comma = || Format::new(",").expect("`,` reads");
        if spec == "$0,0" {
            return ValueFormat::Dollar(Ok(comma()));
        }
        if let Some(rest) = spec.strip_prefix('$') {
            if spec.contains(',') {
                // `/\.\d+/`: the first dot with digits after it.
                let b = spec.as_bytes();
                let precision = (0..b.len())
                    .find(|&i| b[i] == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit))
                    .map(|i| {
                        let end = (i + 1..b.len())
                            .find(|&j| !b[j].is_ascii_digit())
                            .unwrap_or(b.len());
                        &spec[i..end]
                    })
                    .unwrap_or("");
                return ValueFormat::Dollar(Format::new(&format!(",{precision}")));
            }
            return ValueFormat::Dollar(Format::new(rest));
        }
        ValueFormat::Plain(Format::new(spec).unwrap_or_else(|_| comma()))
    }

    /// Formats `value`, keeping d3's `prefixExponent` in `state`.
    ///
    /// # Errors
    ///
    /// For a `$` format that does not read.
    pub fn format(&self, value: f64, state: &mut Option<i32>) -> Result<String, InvalidFormat> {
        match self {
            ValueFormat::Plain(f) => Ok(f.format(value, state)),
            ValueFormat::Dollar(Ok(f)) => Ok(format!("${}", f.format(value, state))),
            ValueFormat::Dollar(Err(e)) => Err(e.clone()),
        }
    }
}

/// A node of d3's hierarchy.
#[derive(Debug, Clone)]
struct HNode {
    /// The model node (`None`: the unnamed root v12 adds).
    node: Option<usize>,
    depth: usize,
    value: f64,
    children: Vec<usize>,
    parent: Option<usize>,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

/// A box: left, top, right, bottom.
pub type Bounds = [f64; 4];

fn union(acc: Option<Bounds>, b: Bounds) -> Bounds {
    match acc {
        None => b,
        Some(a) => [
            jsnum::min(a[0], b[0]),
            jsnum::min(a[1], b[1]),
            jsnum::max(a[2], b[2]),
            jsnum::max(a[3], b[3]),
        ],
    }
}

fn shift(b: Bounds, x: f64, y: f64) -> Bounds {
    [b[0] + x, b[1] + y, b[2] + x, b[3] + y]
}

/// A section: a node with children (the root among them).
#[derive(Debug, Clone, PartialEq)]
pub struct SectionDraw {
    /// The model node (`None`: the root, which is not drawn).
    pub node: Option<usize>,
    /// Its depth (0: the root).
    pub depth: usize,
    /// Left and top.
    pub x: f64,
    /// Top.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
    /// The label, shortened with `...` to fit.
    pub label: String,
    /// The formatted value (empty for 0).
    pub value: String,
    /// The fill's index in `["transparent", cScale0, …, cScale11]`.
    pub fill: usize,
    /// The stroke's index in the same list (the `cScalePeer` colours in v12).
    pub peer: usize,
    /// The label colour's index in `cScaleLabel0` to `cScaleLabel11`.
    pub label_colour: usize,
    /// The label's font size (12, or its class's).
    pub label_size: f64,
    /// The value's font size (10, or its class's).
    pub value_size: f64,
}

/// A leaf: a node without children.
#[derive(Debug, Clone, PartialEq)]
pub struct LeafDraw {
    /// The model node (`None`: the root of an empty treemap).
    pub node: Option<usize>,
    /// Left.
    pub x: f64,
    /// Top.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
    /// The name.
    pub label: String,
    /// The formatted value (empty for 0).
    pub value: String,
    /// The fill's (and stroke's) index in `["transparent", cScale0, …]`, by the parent's name.
    pub fill: usize,
    /// The label colour's index in `cScaleLabel0` to `cScaleLabel11`.
    pub label_colour: usize,
    /// The label's final font size.
    pub label_size: f64,
    /// Whether the label is drawn.
    pub label_shown: bool,
    /// The value's final font size.
    pub value_size: f64,
    /// The value's baseline (hanging) position in the leaf.
    pub value_y: f64,
    /// Whether the value is drawn.
    pub value_shown: bool,
}

/// A laid-out treemap.
#[derive(Debug, Clone, PartialEq)]
pub struct TreemapLayout {
    /// The treemap's width.
    pub width: f64,
    /// The treemap's height, the title row included.
    pub height: f64,
    /// The title row's height (0 without a title).
    pub title_height: f64,
    /// The sections, in breadth-first order (the root first).
    pub sections: Vec<SectionDraw>,
    /// The leaves, in depth-first order.
    pub leaves: Vec<LeafDraw>,
    /// More than [`COMPLEX_LEAVES`] leaves.
    pub complex: bool,
    /// The viewBox: what is drawn, with `diagramPadding` around it.
    pub view_box: [f64; 4],
}

/// d3-scale's `ordinal()`: each new key takes the next slot, cycling through `len`.
struct Ordinal {
    seen: HashMap<String, usize>,
    len: usize,
}

impl Ordinal {
    fn new(len: usize) -> Self {
        Self {
            seen: HashMap::new(),
            len,
        }
    }

    fn get(&mut self, key: &str) -> usize {
        let n = self.seen.len();
        *self.seen.entry(key.to_owned()).or_insert(n) % self.len
    }
}

/// The largest class `font-size` naiad honours, in px (larger ones are cut to it).
pub const MAX_FONT_SIZE: f64 = 100_000.0;

/// JavaScript's `a > b`, false when either is NaN (so `!gt` is v12's `!(a > b)`).
fn gt(a: f64, b: f64) -> bool {
    a > b
}

/// `while (!fits(fs) && fs > min) fs -= 1`, after a first failed check, by bisection: the
/// smallest step down that fits or reaches `min` (`fits` holds for all smaller sizes once it
/// holds for one).
fn step_down(fs: f64, min: f64, fits: impl Fn(f64) -> bool) -> f64 {
    if !gt(fs, min) {
        return fs;
    }
    let done = |k: f64| fs - k <= min || fits(fs - k);
    // `done(hi)` holds; find the smallest `k` in `1..=hi` for which it does.
    let (mut lo, mut hi) = (0.0, (fs - min).ceil());
    while hi - lo > 1.0 {
        let mid = ((lo + hi) / 2.0).floor();
        if done(mid) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    fs - hi
}

/// What a node's class does to its labels: a `font-size` in px and a bold `font-weight`
/// (`styles2String`'s label styles, as the browser reads them).
#[derive(Debug, Clone, Copy, Default)]
struct LabelStyle {
    size: Option<f64>,
    bold: bool,
}

fn label_style(styles: &[String]) -> LabelStyle {
    // `styles2Map`: the key before the first colon, the text up to the second, last one wins.
    let mut size = None;
    let mut weight = None;
    for s in styles {
        let mut parts = s.split(':');
        let key = naiad_core::preprocess::js_trim(parts.next().unwrap_or(""));
        let value = parts.next().map(naiad_core::preprocess::js_trim);
        match key {
            "font-size" => size = Some(value),
            "font-weight" => weight = Some(value),
            _ => {}
        }
    }
    let px = |v: &str| -> Option<f64> {
        let n = v.strip_suffix("px")?;
        let ok = !n.is_empty()
            && n.bytes().all(|b| b.is_ascii_digit() || b == b'.')
            && n.bytes().filter(|b| *b == b'.').count() <= 1
            && !n.ends_with('.');
        // naiad's own bound: v12 steps a leaf's size down 1px at a time from this size, which
        // never ends for an infinite one.
        ok.then(|| jsnum::parse_float(n).min(MAX_FONT_SIZE))
    };
    LabelStyle {
        size: size.flatten().and_then(px),
        bold: weight
            .flatten()
            .is_some_and(|w| w == "bold" || w == "bolder" || jsnum::parse_number(w) >= 600.0),
    }
}

struct Measure<'a> {
    measurer: &'a dyn Measurer,
    family: &'a str,
}

impl Measure<'_> {
    fn font(&self, size: f64, bold: bool) -> Font {
        Font {
            family: self.family.to_owned(),
            size,
            weight: if bold { 700 } else { 400 },
        }
    }

    fn width(&self, text: &str, size: f64, bold: bool) -> f64 {
        self.measurer
            .width(text, &self.font(size, bold), Style::NONE)
    }

    /// A `<text>`'s box, or `None` when it is empty.
    #[allow(clippy::too_many_arguments)]
    fn text_box(
        &self,
        text: &str,
        x: f64,
        y: f64,
        size: f64,
        bold: bool,
        anchor: &str,
        baseline: &str,
    ) -> Option<Bounds> {
        if text.is_empty() {
            return None;
        }
        let f = self.font(size, bold);
        let w = self.measurer.width(text, &f, Style::NONE);
        let m = self.measurer.metrics(&f);
        let left = match anchor {
            "middle" => x - w / 2.0,
            "end" => x - w,
            _ => x,
        };
        let top = match baseline {
            "middle" => y - (m.ascent + m.descent) / 2.0,
            "hanging" => y,
            _ => y - m.ascent,
        };
        Some([left, top, left + w, top + m.ascent + m.descent])
    }
}

/// d3's `squarifyRatio(phi, …)` with `dice` and `slice`: tiles `children` of a node of
/// `value` into the box.
#[allow(clippy::too_many_arguments)]
fn squarify(nodes: &mut [HNode], children: &[usize], value: f64, b: Bounds) {
    let [mut x0, mut y0, x1, y1] = b;
    let ratio = phi();
    let mut value = value;
    let n = children.len();
    let (mut i0, mut i1) = (0, 0);
    let truthy = |v: f64| v != 0.0 && !v.is_nan();
    while i0 < n {
        let dx = x1 - x0;
        let dy = y1 - y0;
        let mut sum_value;
        loop {
            sum_value = nodes[children[i1]].value;
            i1 += 1;
            if truthy(sum_value) || i1 >= n {
                break;
            }
        }
        let mut min_value = sum_value;
        let mut max_value = sum_value;
        let alpha = jsnum::max(dy / dx, dx / dy) / (value * ratio);
        let mut beta = sum_value * sum_value * alpha;
        let mut min_ratio = jsnum::max(max_value / beta, beta / min_value);
        while i1 < n {
            let node_value = nodes[children[i1]].value;
            sum_value += node_value;
            if node_value < min_value {
                min_value = node_value;
            }
            if node_value > max_value {
                max_value = node_value;
            }
            beta = sum_value * sum_value * alpha;
            let new_ratio = jsnum::max(max_value / beta, beta / min_value);
            if new_ratio > min_ratio {
                sum_value -= node_value;
                break;
            }
            min_ratio = new_ratio;
            i1 += 1;
        }
        let row = &children[i0..i1];
        // `k = parent.value && (extent) / parent.value`: 0 or NaN stays as it is.
        let k = |extent: f64| {
            if truthy(sum_value) {
                extent / sum_value
            } else {
                sum_value
            }
        };
        if dx < dy {
            let top = y0;
            let bottom = if truthy(value) {
                y0 += dy * sum_value / value;
                y0
            } else {
                y1
            };
            // dice
            let k = k(x1 - x0);
            let mut x = x0;
            for &c in row {
                let node = &mut nodes[c];
                node.y0 = top;
                node.y1 = bottom;
                node.x0 = x;
                x += node.value * k;
                node.x1 = x;
            }
        } else {
            let left = x0;
            let right = if truthy(value) {
                x0 += dx * sum_value / value;
                x0
            } else {
                x1
            };
            // slice
            let k = k(y1 - y0);
            let mut y = y0;
            for &c in row {
                let node = &mut nodes[c];
                node.x0 = left;
                node.x1 = right;
                node.y0 = y;
                y += node.value * k;
                node.y1 = y;
            }
        }
        value -= sum_value;
        i0 = i1;
    }
}

/// Builds d3's hierarchy of the model (under an unnamed root), sums and sorts it, and tiles
/// it into `width` by `height` with v12's paddings, rounded.
fn hierarchy(model: &TreemapModel, width: f64, height: f64, padding: f64) -> Vec<HNode> {
    let mut nodes = vec![HNode {
        node: None,
        depth: 0,
        value: 0.0,
        children: Vec::new(),
        parent: None,
        x0: 0.0,
        y0: 0.0,
        x1: width,
        y1: height,
    }];
    // Children in the model's order; a section without children is a leaf.
    let mut stack = vec![0usize];
    while let Some(h) = stack.pop() {
        let kids: Vec<usize> = match nodes[h].node {
            None => model.roots.clone(),
            Some(i) => model.nodes[i].children.clone(),
        };
        for k in kids {
            let id = nodes.len();
            nodes.push(HNode {
                node: Some(k),
                depth: nodes[h].depth + 1,
                value: 0.0,
                children: Vec::new(),
                parent: Some(h),
                x0: 0.0,
                y0: 0.0,
                x1: 0.0,
                y1: 0.0,
            });
            nodes[h].children.push(id);
            stack.push(id);
        }
    }
    // `sum(d => d.value ?? 0)`, children added from the last.
    for h in (0..nodes.len()).rev() {
        let own = nodes[h]
            .node
            .and_then(|i| model.nodes[i].value)
            .filter(|v| !v.is_nan())
            .unwrap_or(0.0);
        let mut sum = own;
        for &c in nodes[h].children.iter().rev() {
            sum += nodes[c].value;
        }
        nodes[h].value = sum;
    }
    // `sort((a, b) => b.value - a.value)`, stable.
    for h in 0..nodes.len() {
        let mut kids = std::mem::take(&mut nodes[h].children);
        jsnum::sort_by(&mut kids, |&a, &b| {
            jsnum::cmp(nodes[b].value - nodes[a].value)
        });
        nodes[h].children = kids;
    }
    // `treemap()`: each node before its children, paddings by depth.
    let inner = padding / 2.0;
    let mut order = vec![0usize];
    while let Some(h) = order.pop() {
        let p = if nodes[h].depth == 0 { 0.0 } else { inner };
        let (mut x0, mut y0, mut x1, mut y1) = (
            nodes[h].x0 + p,
            nodes[h].y0 + p,
            nodes[h].x1 - p,
            nodes[h].y1 - p,
        );
        if x1 < x0 {
            x0 = f64::midpoint(x0, x1);
            x1 = x0;
        }
        if y1 < y0 {
            y0 = f64::midpoint(y0, y1);
            y1 = y0;
        }
        let n = &mut nodes[h];
        n.x0 = x0;
        n.y0 = y0;
        n.x1 = x1;
        n.y1 = y1;
        if !n.children.is_empty() {
            let p = inner;
            x0 += SECTION_INNER_PADDING - p;
            y0 += SECTION_HEADER_HEIGHT + SECTION_INNER_PADDING - p;
            x1 -= SECTION_INNER_PADDING - p;
            y1 -= SECTION_INNER_PADDING - p;
            if x1 < x0 {
                x0 = f64::midpoint(x0, x1);
                x1 = x0;
            }
            if y1 < y0 {
                y0 = f64::midpoint(y0, y1);
                y1 = y0;
            }
            let kids = n.children.clone();
            let value = n.value;
            squarify(&mut nodes, &kids, value, [x0, y0, x1, y1]);
            for &c in kids.iter().rev() {
                order.push(c);
            }
        }
    }
    for n in &mut nodes {
        n.x0 = jsnum::round(n.x0);
        n.y0 = jsnum::round(n.y0);
        n.x1 = jsnum::round(n.x1);
        n.y1 = jsnum::round(n.y1);
    }
    nodes
}

/// Lays out `model`. `family` is the font family text is measured in.
///
/// # Errors
///
/// `TREEMAP_VALUE_FORMAT` when a value must be formatted with a `$` format that does not
/// read (v12's render fails then), and `TREEMAP_VALUE` when the values add up to more than a
/// JavaScript number holds (v12 draws `NaN` coordinates).
pub fn layout_treemap(
    model: &TreemapModel,
    config: &TreemapConfig,
    measurer: &dyn Measurer,
    family: &str,
) -> Result<TreemapLayout, Diagnostic> {
    let m = Measure { measurer, family };
    let width = if config.node_width != 0.0 {
        config.node_width * SECTION_INNER_PADDING
    } else {
        960.0
    };
    let height = if config.node_height != 0.0 {
        config.node_height * SECTION_INNER_PADDING
    } else {
        500.0
    };
    let title_height = if model.title.is_empty() {
        0.0
    } else {
        TITLE_HEIGHT
    };
    let format = ValueFormat::new(&config.value_format);
    let mut format_state = None;
    let nodes = hierarchy(model, width, height, config.padding);
    if !nodes[0].value.is_finite() {
        return Err(Diagnostic::error(
            "TREEMAP_VALUE",
            "The treemap's values add up to more than a JavaScript number holds.",
            Range::default(),
        ));
    }
    let format_error = |e: InvalidFormat| {
        Diagnostic::error(
            "TREEMAP_VALUE_FORMAT",
            format!("The valueFormat does not read: {e}."),
            Range::default(),
        )
    };
    let name = |h: &HNode| h.node.map_or("", |i| model.nodes[i].name.as_str());
    let styles = |h: &HNode| -> &[String] { h.node.map_or(&[], |i| &model.nodes[i].styles) };

    // descendants(): breadth first.
    let mut bfs = Vec::with_capacity(nodes.len());
    let mut level = vec![0usize];
    while !level.is_empty() {
        let mut next = Vec::new();
        for &h in &level {
            bfs.push(h);
            next.extend(nodes[h].children.iter().copied());
        }
        level = next;
    }
    // leaves(): depth first.
    let mut leaves_order = Vec::new();
    let mut stack = vec![0usize];
    while let Some(h) = stack.pop() {
        if nodes[h].children.is_empty() {
            leaves_order.push(h);
        }
        stack.extend(nodes[h].children.iter().rev().copied());
    }
    let branches: Vec<usize> = bfs
        .into_iter()
        .filter(|&h| !nodes[h].children.is_empty())
        .collect();

    // The colour scales, keyed by name in the order v12 asks them.
    let mut fill = Ordinal::new(13);
    let mut peer = Ordinal::new(13);
    let mut label_scale = Ordinal::new(12);
    let section_fill: Vec<usize> = branches
        .iter()
        .map(|&h| fill.get(name(&nodes[h])))
        .collect();
    let section_peer: Vec<usize> = branches
        .iter()
        .map(|&h| peer.get(name(&nodes[h])))
        .collect();
    let section_label: Vec<usize> = branches
        .iter()
        .map(|&h| {
            if nodes[h].depth == 0 {
                0
            } else {
                label_scale.get(name(&nodes[h]))
            }
        })
        .collect();

    let truthy = |v: f64| v != 0.0 && !v.is_nan();
    let mut sections = Vec::with_capacity(branches.len());
    for (i, &h) in branches.iter().enumerate() {
        let n = &nodes[h];
        let w = n.x1 - n.x0;
        let style = label_style(styles(n));
        let label_size = style.size.unwrap_or(SECTION_LABEL_SIZE);
        let value = if config.show_values && truthy(n.value) {
            format
                .format(n.value, &mut format_state)
                .map_err(format_error)?
        } else {
            String::new()
        };
        let mut label = String::new();
        if n.depth > 0 {
            label = fit_section_label(
                &m,
                name(n),
                w,
                label_size,
                config.show_values && truthy(n.value),
            );
        }
        sections.push(SectionDraw {
            node: n.node,
            depth: n.depth,
            x: n.x0,
            y: n.y0,
            width: w,
            height: n.y1 - n.y0,
            label,
            value,
            fill: section_fill[i],
            peer: section_peer[i],
            label_colour: section_label[i],
            label_size,
            value_size: style.size.unwrap_or(SECTION_VALUE_SIZE),
        });
    }

    let complex = leaves_order.len() > COMPLEX_LEAVES;
    let (base_label, base_value, min_label, min_value, label_padding, min_display, spacing) =
        if complex {
            (16.0, 14.0, 4.0, 4.0, 2.0, 8.0, 1.0)
        } else {
            (38.0, 28.0, 8.0, 6.0, 4.0, 10.0, 2.0)
        };
    let leaf_fill: Vec<usize> = leaves_order
        .iter()
        .map(|&h| {
            let n = &nodes[h];
            match n.parent {
                Some(p) => fill.get(name(&nodes[p])),
                None => fill.get(name(n)),
            }
        })
        .collect();
    let leaf_label: Vec<usize> = leaves_order
        .iter()
        .map(|&h| label_scale.get(name(&nodes[h])))
        .collect();
    let value_size_of =
        |label: f64| jsnum::max(min_value, jsnum::min(base_value, jsnum::round(label * 0.6)));
    let mut leaves = Vec::with_capacity(leaves_order.len());
    for (i, &h) in leaves_order.iter().enumerate() {
        let n = &nodes[h];
        let w = n.x1 - n.x0;
        let ht = n.y1 - n.y0;
        let style = label_style(styles(n));
        let text = name(n);
        let available_width = w - 2.0 * label_padding;
        let available_height = ht - 2.0 * label_padding;
        let mut label_size = style.size.unwrap_or(base_label);
        let label_shown;
        if available_width < min_display || available_height < min_display {
            label_shown = false;
        } else {
            // `parseInt` of the style's size; the first measure is at the style's size.
            let fits = |size: f64| !gt(m.width(text, size, style.bold), available_width);
            let mut fs = label_size.trunc();
            if !fits(label_size) {
                fs = step_down(fs, min_label, fits);
            }
            // v12 also stops when the value size drops below its minimum at `min_label`,
            // which `value_size_of` never lets happen.
            let fits_height =
                |size: f64| !gt(size + spacing + value_size_of(size), available_height);
            if !fits_height(fs) {
                fs = step_down(fs, min_label, fits_height);
            }
            label_size = fs;
            label_shown = if complex {
                !(fs < min_label || available_height < min_label)
            } else {
                !(m.width(text, fs, style.bold) > available_width
                    || fs < min_label
                    || available_height < fs)
            };
        }
        let value = if config.show_values && truthy(n.value) {
            format
                .format(n.value, &mut format_state)
                .map_err(format_error)?
        } else {
            String::new()
        };
        let mut value_size = style.size.unwrap_or(base_value);
        let mut value_y = ht / 2.0;
        let mut value_shown = false;
        if config.show_values && label_shown {
            value_size = value_size_of(label_size);
            value_y = ht / 2.0 + label_size / 2.0 + spacing;
            value_shown = !(m.width(&value, value_size, style.bold) > available_width
                || value_y + value_size > ht - 4.0
                || value_size < min_value);
        }
        leaves.push(LeafDraw {
            node: n.node,
            x: n.x0,
            y: n.y0,
            width: w,
            height: ht,
            label: text.to_owned(),
            value,
            fill: leaf_fill[i],
            label_colour: leaf_label[i],
            label_size,
            label_shown,
            value_size,
            value_y,
            value_shown,
        });
    }

    // `setupViewPortForSVG`: the box of everything drawn, then the padding.
    let mut inner: Option<Bounds> = None;
    for s in &sections {
        let mut b: Option<Bounds> = None;
        if s.depth > 0 {
            b = Some(union(b, [0.0, 0.0, s.width, SECTION_HEADER_HEIGHT]));
            b = Some(union(b, [0.0, 0.0, s.width, s.height]));
            let style = s
                .node
                .map(|i| label_style(&model.nodes[i].styles))
                .unwrap_or_default();
            if let Some(t) = m.text_box(&s.label, 6.0, 12.5, s.label_size, true, "", "middle") {
                b = Some(union(b, t));
            }
            if config.show_values
                && let Some(t) = m.text_box(
                    &s.value,
                    s.width - 10.0,
                    12.5,
                    s.value_size,
                    style.bold,
                    "end",
                    "middle",
                )
            {
                b = Some(union(b, t));
            }
        }
        if let Some(b) = b {
            inner = Some(union(inner, shift(b, s.x, s.y)));
        }
    }
    for l in &leaves {
        let style = l
            .node
            .map(|i| label_style(&model.nodes[i].styles))
            .unwrap_or_default();
        let mut b = [0.0, 0.0, l.width, l.height];
        if l.label_shown
            && let Some(t) = m.text_box(
                &l.label,
                l.width / 2.0,
                l.height / 2.0,
                l.label_size,
                style.bold,
                "middle",
                "middle",
            )
        {
            b = union(Some(b), t);
        }
        if l.value_shown
            && let Some(t) = m.text_box(
                &l.value,
                l.width / 2.0,
                l.value_y,
                l.value_size,
                style.bold,
                "middle",
                "hanging",
            )
        {
            b = union(Some(b), t);
        }
        inner = Some(union(inner, shift(b, l.x, l.y)));
    }
    let mut all: Option<Bounds> = None;
    if title_height > 0.0
        && let Some(t) = m.text_box(
            &model.title,
            width / 2.0,
            title_height / 2.0,
            TITLE_SIZE,
            false,
            "middle",
            "middle",
        )
    {
        all = Some(t);
    }
    if let Some(b) = inner {
        all = Some(union(all, shift(b, 0.0, title_height)));
    }
    let b = all.unwrap_or([0.0; 4]);
    let pad = config.diagram_padding;
    let view_box = [
        b[0] - pad,
        b[1] - pad,
        (b[2] - b[0]) + pad * 2.0,
        (b[3] - b[1]) + pad * 2.0,
    ];
    Ok(TreemapLayout {
        width,
        height: height + title_height,
        title_height,
        sections,
        leaves,
        complex,
        view_box,
    })
}

/// v12's section label fitting: the name, or its longest prefix (in UTF-16 units) that fits
/// with `...`, or `...`, or nothing.
fn fit_section_label(
    m: &Measure<'_>,
    name: &str,
    width: f64,
    size: f64,
    with_value: bool,
) -> String {
    let space = if with_value {
        (width - 10.0) - 30.0 - 10.0 - 6.0
    } else {
        width - 6.0 - 6.0
    };
    let available = jsnum::max(15.0, space);
    // Not `<=`: a NaN width keeps the name, as in v12.
    if m.width(name, size, true).partial_cmp(&available) != Some(std::cmp::Ordering::Greater) {
        return name.to_owned();
    }
    // Prefix ends at char boundaries. A prefix that ends inside a surrogate pair measures as
    // the whole character (its high surrogate is one em, its low one nothing), so it is that
    // character here.
    let mut cuts: Vec<usize> = Vec::new();
    for (i, c) in name.char_indices() {
        let end = i + c.len_utf8();
        cuts.push(end);
        if c.len_utf16() == 2 {
            cuts.push(end);
        }
    }
    // `cuts[k - 1]` ends the prefix of k units; v12 tries k = len - 1 down to 1 and keeps the
    // first that fits, the longest (widths only grow with k).
    let fits = |k: usize| m.width(&format!("{}...", &name[..cuts[k - 1]]), size, true) <= available;
    let units = cuts.len();
    let (mut lo, mut hi) = (1usize, units.saturating_sub(1));
    if hi >= 1 && fits(lo) {
        while lo < hi {
            let mid = lo + (hi - lo).div_ceil(2);
            if fits(mid) {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        return format!("{}...", &name[..cuts[lo - 1]]);
    }
    if m.width("...", size, true) > available {
        String::new()
    } else {
        "...".to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_formats_follow_v12() {
        let f = |spec: &str, v: f64| ValueFormat::new(spec).format(v, &mut None);
        assert_eq!(f("$0,0", 1234.5).unwrap(), "$1,234.5");
        // v12 drops the type: `,.2` is two significant digits.
        assert_eq!(f("$,.2f", 1234.5).unwrap(), "$1.2e+3");
        assert_eq!(f("$.1f", 2.25).unwrap(), "$2.3");
        assert_eq!(f("", 1234.0).unwrap(), "1,234");
        assert_eq!(f("nope", 1234.0).unwrap(), "1,234");
        assert!(f("$zz", 1.0).is_err());
        assert_eq!(f("$", 0.5).unwrap(), "$0.5");
    }

    #[test]
    fn label_styles_read_px_sizes_and_bold() {
        let s = label_style(&[
            "fill:red".into(),
            " font-size: 20px".into(),
            "font-weight:bold".into(),
        ]);
        assert_eq!(s.size, Some(20.0));
        assert!(s.bold);
        assert_eq!(label_style(&["font-size:2em".into()]).size, None);
    }
}
