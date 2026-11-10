// Ported from @mermaid-js/diagram-treemap 13.0.0-alpha.1, `src/layout/layout.ts`,
// `src/layout/text.ts`, `src/layout/metrics.ts` and `src/layout/types.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The treemap layout in px: v12's canvas tiled by [`crate::tiles`], each section's header
//! label and value, each leaf's label fitted as v12 fitted it, the title, and the bounds of
//! everything drawn.

use std::collections::HashMap;

use naiad_core::jsnum;
use naiad_core::preprocess::js_trim;
use naiad_core::text::{Font, Measurer, Style, entity_at, font_size_px};
use naiad_core::theme::Theme;

use crate::config::TreemapOptions;
use crate::format::ValueFormat;
use crate::model::{Node, TreemapModel};
use crate::tiles::{Tile, tile_treemap};

/// v12's fixed lengths, font sizes and fitting thresholds.
pub mod metrics {
    /// The canvas is ten times `nodeWidth` × `nodeHeight`.
    pub const CANVAS_SCALE: f64 = 10.0;
    /// The canvas width when `nodeWidth` is 0.
    pub const FALLBACK_WIDTH: f64 = 960.0;
    /// The canvas height when `nodeHeight` is 0.
    pub const FALLBACK_HEIGHT: f64 = 500.0;
    /// The band above the canvas when there is a title.
    pub const TITLE_BAND: f64 = 30.0;
    /// A section's header height.
    pub const SECTION_HEADER: f64 = 25.0;
    /// The left of a section's label.
    pub const SECTION_LABEL_X: f64 = 6.0;
    /// A section label's size.
    pub const SECTION_LABEL_SIZE: f64 = 12.0;
    /// How far left of a section's right edge its value ends.
    pub const SECTION_VALUE_INSET: f64 = 10.0;
    /// A section value's size.
    pub const SECTION_VALUE_SIZE: f64 = 10.0;
    /// The width v12 kept for a section's value.
    pub const SECTION_VALUE_ESTIMATE: f64 = 30.0;
    /// The gap between a section's label and its value.
    pub const SECTION_LABEL_GAP: f64 = 10.0;
    /// The space right of a section's label without a value.
    pub const SECTION_LABEL_RIGHT_PAD: f64 = 6.0;
    /// The least width a section label is truncated to.
    pub const SECTION_LABEL_MIN_WIDTH: f64 = 15.0;
    /// The space under a leaf's value.
    pub const LEAF_VALUE_BOTTOM_PAD: f64 = 4.0;
    /// A leaf value's size, in label sizes.
    pub const VALUE_SCALE: f64 = 0.6;
    /// More leaves than this make a complex treemap.
    pub const COMPLEX_LEAVES: usize = 20;
    /// A section rect's stroke width.
    pub const SECTION_STROKE: f64 = 2.0;
    /// A leaf rect's stroke width.
    pub const LEAF_STROKE: f64 = 3.0;
    /// A section rect's fill opacity.
    pub const SECTION_FILL_OPACITY: f64 = 0.6;
    /// A section rect's stroke opacity.
    pub const SECTION_STROKE_OPACITY: f64 = 0.4;
    /// A leaf rect's fill opacity.
    pub const LEAF_FILL_OPACITY: f64 = 0.3;
    /// A section header's fill opacity.
    pub const HEADER_FILL_OPACITY: f64 = 0.6;
    /// A section header's stroke width.
    pub const HEADER_STROKE: f64 = 0.6;
    /// CSS bold.
    pub const BOLD_WEIGHT: u16 = 700;
    /// CSS normal.
    pub const NORMAL_WEIGHT: u16 = 400;
    /// The largest CSS weight.
    pub const MAX_WEIGHT: f64 = 1000.0;
    /// v12's fills: `transparent`, then `cScale0…11`.
    pub const FILL_SLOTS: usize = 13;
    /// v12's label colours: `cScaleLabel0…11`.
    pub const LABEL_SLOTS: usize = 12;
}

use metrics as m;

/// A leaf's fitting thresholds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    /// The label's starting size.
    pub label_size: f64,
    /// The value's largest size.
    pub value_size: f64,
    /// The least label size.
    pub min_label_size: f64,
    /// The least value size.
    pub min_value_size: f64,
    /// The space inside the leaf.
    pub padding: f64,
    /// The least room for a label.
    pub min_box: f64,
    /// The gap between label and value.
    pub gap: f64,
}

/// Up to 20 leaves.
pub const SIMPLE: Fit = Fit {
    label_size: 38.0,
    value_size: 28.0,
    min_label_size: 8.0,
    min_value_size: 6.0,
    padding: 4.0,
    min_box: 10.0,
    gap: 2.0,
};

/// More than 20 leaves.
pub const COMPLEX: Fit = Fit {
    label_size: 16.0,
    value_size: 14.0,
    min_label_size: 4.0,
    min_value_size: 4.0,
    padding: 2.0,
    min_box: 8.0,
    gap: 1.0,
};

/// A rectangle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    /// Left.
    pub x: f64,
    /// Top.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

impl Rect {
    /// Grown by `by` on every side.
    pub fn grow(self, by: f64) -> Rect {
        Rect {
            x: self.x - by,
            y: self.y - by,
            width: self.width + 2.0 * by,
            height: self.height + 2.0 * by,
        }
    }

    fn contains(&self, inner: &Rect) -> bool {
        inner.x >= self.x
            && inner.y >= self.y
            && inner.x + inner.width <= self.x + self.width
            && inner.y + inner.height <= self.y + self.height
    }
}

/// A text's anchor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    /// `start`.
    Start,
    /// `middle`.
    Middle,
    /// `end`.
    End,
}

impl Anchor {
    /// The attribute value.
    pub fn as_str(self) -> &'static str {
        match self {
            Anchor::Start => "start",
            Anchor::Middle => "middle",
            Anchor::End => "end",
        }
    }

    fn shift(self) -> f64 {
        match self {
            Anchor::Start => 0.0,
            Anchor::Middle => 0.5,
            Anchor::End => 1.0,
        }
    }
}

/// A text's baseline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Baseline {
    /// `middle`.
    Middle,
    /// `hanging`.
    Hanging,
}

impl Baseline {
    /// The attribute value.
    pub fn as_str(self) -> &'static str {
        match self {
            Baseline::Middle => "middle",
            Baseline::Hanging => "hanging",
        }
    }
}

/// One line of text.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    /// The text.
    pub text: String,
    /// The font it is measured in.
    pub font: Font,
    /// The anchor point.
    pub x: f64,
    /// The anchor point.
    pub y: f64,
    /// `text-anchor`.
    pub anchor: Anchor,
    /// `dominant-baseline`.
    pub baseline: Baseline,
    /// Its box.
    pub rect: Rect,
}

/// A section: a row with rows under it.
#[derive(Debug, Clone, PartialEq)]
pub struct Section<'m> {
    /// Its index among the tiles with children (the hidden root is 0).
    pub index: usize,
    /// The row.
    pub node: &'m Node,
    /// Its value, d3's sum.
    pub value: f64,
    /// Its rectangle.
    pub rect: Rect,
    /// Its header band.
    pub header: Rect,
    /// Its fill slot.
    pub fill: usize,
    /// Its label colour slot.
    pub label_color: usize,
    /// Its label, when it fits.
    pub label: Option<Placed>,
    /// Its value, when shown and it fits.
    pub value_text: Option<Placed>,
}

/// A leaf: a row with nothing under it.
#[derive(Debug, Clone, PartialEq)]
pub struct Leaf<'m> {
    /// Its index among the tiles without children.
    pub index: usize,
    /// The row.
    pub node: &'m Node,
    /// Its value.
    pub value: f64,
    /// Its rectangle.
    pub rect: Rect,
    /// Its fill slot (its parent's name).
    pub fill: usize,
    /// Its label colour slot.
    pub label_color: usize,
    /// Its label, when it fits.
    pub label: Option<Placed>,
    /// Its value, when shown and it fits.
    pub value_text: Option<Placed>,
}

/// A laid-out treemap.
#[derive(Debug, Clone, PartialEq)]
pub struct TreemapLayout<'m> {
    /// The canvas width.
    pub width: f64,
    /// The canvas height.
    pub height: f64,
    /// More than 20 leaves.
    pub complex: bool,
    /// The sections, breadth first.
    pub sections: Vec<Section<'m>>,
    /// The leaves, depth first.
    pub leaves: Vec<Leaf<'m>>,
    /// The title.
    pub title: Option<Placed>,
    /// Everything drawn, grown by `diagramPadding`.
    pub bounds: Rect,
}

impl TreemapLayout<'_> {
    /// The first number the SVG would carry that is not finite (upstream throws on it).
    pub fn first_non_finite(&self, use_max_width: bool) -> Option<f64> {
        let b = self.bounds;
        let width = jsnum::max(1.0, b.width.ceil());
        let height = jsnum::max(1.0, b.height.ceil());
        // The `max-width` style is formatted while the root's attributes are built, before
        // the `viewBox` is written.
        let mut nums: Vec<f64> = Vec::new();
        if use_max_width {
            nums.push(width);
        }
        nums.extend([b.x, b.y, width, height]);
        let text = |nums: &mut Vec<f64>, p: &Option<Placed>| {
            if let Some(p) = p {
                nums.extend([p.x, p.y, p.font.size]);
            }
        };
        text(&mut nums, &self.title);
        for s in &self.sections {
            for r in [s.header, s.rect] {
                nums.extend([r.x, r.y, r.width, r.height]);
            }
            text(&mut nums, &s.label);
            text(&mut nums, &s.value_text);
        }
        for l in &self.leaves {
            let r = l.rect;
            nums.extend([r.x, r.y, r.width, r.height]);
            text(&mut nums, &l.label);
            text(&mut nums, &l.value_text);
        }
        nums.into_iter().find(|v| !v.is_finite())
    }
}

/// A name as drawn: character references decoded, tags left as text.
pub fn plain_text(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        if text.as_bytes()[i] == b'&'
            && let Some((decoded, len)) = entity_at(text, i)
        {
            out.push_str(&decoded);
            i += len;
            continue;
        }
        let c = text[i..].chars().next().expect("in bounds");
        out.push(c);
        i += c.len_utf8();
    }
    out
}

/// CSS weights for a `font-weight` value.
fn weight_of(value: Option<&str>) -> Option<u16> {
    let v = value?.to_lowercase();
    match v.as_str() {
        "bold" | "bolder" => return Some(m::BOLD_WEIGHT),
        "normal" | "lighter" => return Some(m::NORMAL_WEIGHT),
        _ => {}
    }
    if v.is_empty() || !v.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n: f64 = v.parse().ok()?;
    // In 1..=1000, so an integer that fits.
    (1.0..=m::MAX_WEIGHT).contains(&n).then_some(n as u16)
}

/// The font a class's styles draw text in, from `base`: a class `font-size`, `font-weight` or
/// `font-family` wins; the last of a key counts.
pub fn class_font(styles: &[String], base: &Font) -> Font {
    let mut map: HashMap<&str, Option<&str>> = HashMap::new();
    for style in styles {
        let mut parts = style.split(':');
        let key = js_trim(parts.next().unwrap_or(""));
        let value = parts.next().map(js_trim);
        map.insert(key, value);
    }
    let get = |k: &str| map.get(k).copied().flatten();
    let size = get("font-size").and_then(|v| font_size_px(v, base.size));
    let family = get("font-family").filter(|f| !f.is_empty());
    Font {
        family: family.map_or_else(|| base.family.clone(), str::to_owned),
        size: match size {
            Some(s) if s > 0.0 => s,
            _ => base.size,
        },
        weight: weight_of(get("font-weight")).unwrap_or(base.weight),
    }
}

/// Width of `text` in `font`.
pub fn text_width(measurer: &dyn Measurer, text: &str, font: &Font) -> f64 {
    if text.is_empty() {
        return 0.0;
    }
    let style = if font.weight >= m::BOLD_WEIGHT {
        Style::BOLD
    } else {
        Style::NONE
    };
    measurer.width(text, font, style)
}

const ELLIPSIS: &str = "...";

/// v12's header truncation: the whole text if it fits; else the longest start of it that fits
/// with `...` after it; else `...` alone; else nothing. Characters are code points.
pub fn truncate(measurer: &dyn Measurer, text: &str, font: &Font, space: f64) -> String {
    if text_width(measurer, text, font) <= space {
        return text.to_owned();
    }
    let ends: Vec<usize> = text.char_indices().map(|(i, _)| i).skip(1).collect();
    let cut = |n: usize| format!("{}{ELLIPSIS}", &text[..ends[n - 1]]);
    // The longest n in [1, length) whose cut fits, or 0.
    let mut lo = 0;
    let mut hi = ends.len();
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if text_width(measurer, &cut(mid), font) <= space {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    if lo > 0 {
        return cut(lo);
    }
    if text_width(measurer, ELLIPSIS, font) <= space {
        ELLIPSIS.to_owned()
    } else {
        String::new()
    }
}

/// d3's `scaleOrdinal` with an implicit domain: a key's slot is its first-lookup index mod n.
struct Ordinal<'k> {
    n: usize,
    index: HashMap<&'k str, usize>,
}

impl<'k> Ordinal<'k> {
    fn new(n: usize) -> Self {
        Self {
            n,
            index: HashMap::new(),
        }
    }

    fn slot(&mut self, key: &'k str) -> usize {
        let size = self.index.len();
        *self.index.entry(key).or_insert(size) % self.n
    }
}

/// The union of what is drawn.
struct Bounds {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Bounds {
    fn new() -> Self {
        Self {
            x0: f64::INFINITY,
            y0: f64::INFINITY,
            x1: f64::NEG_INFINITY,
            y1: f64::NEG_INFINITY,
        }
    }

    fn add(&mut self, r: &Rect) {
        self.x0 = jsnum::min(self.x0, r.x);
        self.y0 = jsnum::min(self.y0, r.y);
        self.x1 = jsnum::max(self.x1, r.x + r.width);
        self.y1 = jsnum::max(self.y1, r.y + r.height);
    }

    fn rect(&self) -> Rect {
        Rect {
            x: self.x0,
            y: self.y0,
            width: self.x1 - self.x0,
            height: self.y1 - self.y0,
        }
    }
}

/// What every part of the layout reads.
struct Frame<'a> {
    measurer: &'a dyn Measurer,
    family: String,
    options: &'a TreemapOptions,
    format: ValueFormat,
    model: &'a TreemapModel,
    band: f64,
}

impl Frame<'_> {
    /// Whether a value is printed: under `showValues`, and not when 0, NaN or not finite.
    fn shows(&self, value: f64) -> bool {
        self.options.show_values && value != 0.0 && value.is_finite()
    }

    fn font(&self, size: f64, weight: u16) -> Font {
        Font {
            family: self.family.clone(),
            size,
            weight,
        }
    }
}

/// One line at (`x`, `y`): its box from the anchor, the baseline and the font size.
fn placed(
    text: String,
    font: Font,
    measurer: &dyn Measurer,
    x: f64,
    y: f64,
    anchor: Anchor,
    baseline: Baseline,
) -> Placed {
    let width = text_width(measurer, &text, &font);
    let shift = anchor.shift() * width;
    let top = if baseline == Baseline::Middle {
        y - font.size / 2.0
    } else {
        y
    };
    let rect = Rect {
        x: x - shift,
        y: top,
        width,
        height: font.size,
    };
    Placed {
        text,
        font,
        x,
        y,
        anchor,
        baseline,
        rect,
    }
}

/// d3's rectangle of `t`, moved down by the title band.
fn rect_of(t: &Tile<'_>, band: f64) -> Rect {
    Rect {
        x: t.x0,
        y: t.y0 + band,
        width: t.x1 - t.x0,
        height: t.y1 - t.y0,
    }
}

/// Lays out a treemap in px.
pub fn layout_treemap<'m>(
    model: &'m TreemapModel,
    options: &TreemapOptions,
    theme: &Theme,
    measurer: &dyn Measurer,
) -> TreemapLayout<'m> {
    let width = if options.node_width != 0.0 {
        options.node_width * m::CANVAS_SCALE
    } else {
        m::FALLBACK_WIDTH
    };
    let height = if options.node_height != 0.0 {
        options.node_height * m::CANVAS_SCALE
    } else {
        m::FALLBACK_HEIGHT
    };
    let band = if model.title.is_some() {
        m::TITLE_BAND
    } else {
        0.0
    };
    let frame = Frame {
        measurer,
        family: theme.value("fontFamily"),
        options,
        format: ValueFormat::new(&options.value_format),
        model,
        band,
    };
    let tree = tile_treemap(&model.roots, width, height, options.padding);
    let complex = tree.leaves.len() > m::COMPLEX_LEAVES;
    let fit = if complex { COMPLEX } else { SIMPLE };
    let name = |t: usize| tree.tiles[t].node.map_or("", |n| n.name.as_str());
    let mut fills = Ordinal::new(m::FILL_SLOTS);
    let mut labels = Ordinal::new(m::LABEL_SLOTS);
    for &t in &tree.branches {
        fills.slot(name(t));
    }
    for &t in tree.branches.iter().chain(&tree.leaves) {
        if tree.tiles[t].node.is_some() {
            labels.slot(name(t));
        }
    }
    let mut sections = Vec::new();
    for (index, &t) in tree.branches.iter().enumerate() {
        if let Some(node) = tree.tiles[t].node {
            let fill = fills.slot(&node.name);
            let label_color = labels.slot(&node.name);
            sections.push(section_of(
                &tree.tiles[t],
                node,
                index,
                &frame,
                fill,
                label_color,
            ));
        }
    }
    let mut leaves = Vec::new();
    for (index, &t) in tree.leaves.iter().enumerate() {
        let tile = &tree.tiles[t];
        if let Some(node) = tile.node {
            let key = tile.parent.map_or("", name);
            let rect = rect_of(tile, band);
            let (label, value_text) = fit_leaf(tile, node, rect, &frame, &fit, complex);
            leaves.push(Leaf {
                index,
                node,
                value: tile.value,
                rect,
                fill: fills.slot(key),
                label_color: labels.slot(&node.name),
                label,
                value_text,
            });
        }
    }
    let title = model.title.as_deref().map(|t| {
        placed(
            plain_text(t),
            frame.font(theme.number("treemapTitleFontSize"), m::NORMAL_WEIGHT),
            measurer,
            width / 2.0,
            band / 2.0,
            Anchor::Middle,
            Baseline::Middle,
        )
    });
    let mut bounds = Bounds::new();
    for s in &sections {
        bounds.add(&s.rect.grow(m::SECTION_STROKE / 2.0));
        bounds.add(&s.header);
        for p in [&s.label, &s.value_text].into_iter().flatten() {
            bounds.add(&p.rect);
        }
    }
    for l in &leaves {
        bounds.add(&l.rect.grow(m::LEAF_STROKE / 2.0));
        for p in [&l.label, &l.value_text].into_iter().flatten() {
            bounds.add(&p.rect);
        }
    }
    // With no rows v12 drew the hidden root as one transparent leaf over the canvas.
    if sections.is_empty() && leaves.is_empty() {
        bounds.add(&Rect {
            x: 0.0,
            y: 0.0,
            width,
            height: height + band,
        });
    }
    if let Some(t) = &title {
        bounds.add(&t.rect);
    }
    TreemapLayout {
        width,
        height,
        complex,
        sections,
        leaves,
        title,
        bounds: bounds.rect().grow(options.diagram_padding),
    }
}

/// A section: its header label at `(6, 12.5)`, bold 12 px, truncated with `...`; its value
/// right-aligned at `w − 10`, 10 px. Either is hidden when it does not fit inside the section.
fn section_of<'m>(
    t: &Tile<'m>,
    node: &'m Node,
    index: usize,
    frame: &Frame<'_>,
    fill: usize,
    label_color: usize,
) -> Section<'m> {
    let rect = rect_of(t, frame.band);
    let styles = frame.model.class_styles(node.class_selector.as_deref());
    let header_y = rect.y + m::SECTION_HEADER / 2.0;
    let show_value = frame.shows(t.value);
    let label_font = class_font(styles, &frame.font(m::SECTION_LABEL_SIZE, m::BOLD_WEIGHT));
    let space = if show_value {
        rect.width
            - m::SECTION_VALUE_INSET
            - m::SECTION_VALUE_ESTIMATE
            - m::SECTION_LABEL_GAP
            - m::SECTION_LABEL_X
    } else {
        rect.width - m::SECTION_LABEL_X - m::SECTION_LABEL_RIGHT_PAD
    };
    let text = truncate(
        frame.measurer,
        &plain_text(&node.name),
        &label_font,
        jsnum::max(m::SECTION_LABEL_MIN_WIDTH, space),
    );
    let label = (!text.is_empty())
        .then(|| {
            placed(
                text,
                label_font,
                frame.measurer,
                rect.x + m::SECTION_LABEL_X,
                header_y,
                Anchor::Start,
                Baseline::Middle,
            )
        })
        .filter(|p| rect.contains(&p.rect));
    let value_text = show_value
        .then(|| {
            placed(
                frame.format.format(t.value),
                class_font(styles, &frame.font(m::SECTION_VALUE_SIZE, m::NORMAL_WEIGHT)),
                frame.measurer,
                rect.x + rect.width - m::SECTION_VALUE_INSET,
                header_y,
                Anchor::End,
                Baseline::Middle,
            )
        })
        .filter(|p| rect.contains(&p.rect));
    Section {
        index,
        node,
        value: t.value,
        rect,
        header: Rect {
            x: rect.x,
            y: rect.y,
            width: rect.width,
            height: m::SECTION_HEADER,
        },
        fill,
        label_color,
        label,
        value_text,
    }
}

/// The largest size in `[low, high]` (whole numbers from `high` down) for which `fits` holds,
/// or `low` when none does above it: v12 shrank 1 px at a time while it did not fit. `fits`
/// grows false as the size grows, so long runs are searched by halves.
fn shrink(high: f64, low: f64, fits: impl Fn(f64) -> bool) -> f64 {
    let mut size = high;
    // Halve the run while it is long; then step as v12 did.
    while size - low > 64.0 && !fits(size) {
        let steps = ((size - low) / 2.0).floor();
        let mid = size - steps;
        if fits(mid) {
            // The answer lies in (mid, size): search above mid.
            let mut lo = mid; // fits
            let mut hi = size; // does not fit
            while hi - lo > 1.0 {
                let mid = lo + ((hi - lo) / 2.0).floor();
                if fits(mid) {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            return lo;
        }
        size = mid;
    }
    while !fits(size) && size > low {
        size -= 1.0;
    }
    size
}

/// v12's leaf label fitting and value placement, or nothing when the label is hidden.
fn fit_leaf(
    t: &Tile<'_>,
    node: &Node,
    rect: Rect,
    frame: &Frame<'_>,
    fit: &Fit,
    complex: bool,
) -> (Option<Placed>, Option<Placed>) {
    let measurer = frame.measurer;
    let available_width = rect.width - 2.0 * fit.padding;
    let available_height = rect.height - 2.0 * fit.padding;
    if available_width < fit.min_box || available_height < fit.min_box {
        return (None, None);
    }
    let start = class_font(
        frame.model.class_styles(node.class_selector.as_deref()),
        &frame.font(fit.label_size, m::NORMAL_WEIGHT),
    );
    let font = |size: f64| Font {
        size,
        ..start.clone()
    };
    let name = plain_text(&node.name);
    let value_size = |size: f64| {
        jsnum::max(
            fit.min_value_size,
            jsnum::min(fit.value_size, jsnum::round(size * m::VALUE_SCALE)),
        )
    };
    // v12 read the size back with `parseInt`. A size past any canvas would shrink for ever
    // (upstream does not finish): it is hidden.
    let first = start.size.trunc();
    if !first.is_finite() {
        return (None, None);
    }
    // 1. Shrink to the width.
    let size = shrink(first, fit.min_label_size, |s| {
        text_width(measurer, &name, &font(s)) <= available_width
    });
    // 2. Shrink until the label, the gap and the value fit the height.
    let size = shrink(size, fit.min_label_size, |s| {
        s + fit.gap + value_size(s) <= available_height
    });
    // 3. Hide what still does not fit; a complex treemap kept a too-wide label.
    if size < fit.min_label_size {
        return (None, None);
    }
    let mut text = name;
    if complex {
        if available_height < fit.min_label_size {
            return (None, None);
        }
        text = truncate(measurer, &text, &font(size), available_width);
        if text.is_empty() {
            return (None, None);
        }
    } else if text_width(measurer, &text, &font(size)) > available_width || available_height < size
    {
        return (None, None);
    }
    let cx = rect.x + rect.width / 2.0;
    let cy = rect.y + rect.height / 2.0;
    let label = placed(
        text,
        font(size),
        measurer,
        cx,
        cy,
        Anchor::Middle,
        Baseline::Middle,
    );
    if !frame.shows(t.value) {
        return (Some(label), None);
    }
    let value_font = font(value_size(size));
    let top = rect.height / 2.0 + size / 2.0 + fit.gap;
    let value_font_size = value_font.size;
    let value_text = placed(
        frame.format.format(t.value),
        value_font,
        measurer,
        cx,
        rect.y + top,
        Anchor::Middle,
        Baseline::Hanging,
    );
    let fits = value_text.rect.width <= available_width
        && top + value_font_size <= rect.height - m::LEAF_VALUE_BOTTOM_PAD
        && value_font_size >= fit.min_value_size;
    (Some(label), fits.then_some(value_text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrinks_as_v12() {
        for high in [5.0, 38.0, 100.0, 1000.0, 12345.0] {
            for limit in [0.0, 3.0, 8.0, 20.0, 37.0, 38.0, 500.0, 2000.0] {
                let fits = |s: f64| s <= limit;
                let mut want = high;
                while !fits(want) && want > 8.0 {
                    want -= 1.0;
                }
                assert_eq!(shrink(high, 8.0, fits), want, "{high} {limit}");
            }
        }
    }

    #[test]
    fn weights() {
        assert_eq!(weight_of(Some("Bold")), Some(700));
        assert_eq!(weight_of(Some("0")), None);
        assert_eq!(weight_of(Some("1000")), Some(1000));
        assert_eq!(weight_of(Some("300")), Some(300));
        assert_eq!(weight_of(Some("3e2")), None);
    }
}
