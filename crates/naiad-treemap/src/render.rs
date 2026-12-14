// Ported from @mermaid-js/diagram-treemap 13.0.0-beta.5, `src/render/render.ts` and
// `src/render/paint.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Writes the `<svg>` document for a laid-out treemap.

use std::collections::HashMap;

use naiad_core::Diagnostic;
use naiad_core::jsnum;
use naiad_core::preprocess::js_trim;
use naiad_core::svg::{Attrs, CheckedStyle, Root, SvgWriter, Value, check_style, open_root};
use naiad_core::theme::Theme;

use crate::layout::{Leaf, Placed, Section, Strokes, TreemapLayout, metrics as m};
use crate::model::TreemapModel;

/// `currentColor`: past the end of a palette.
const CURRENT_COLOR: &str = "currentColor";

/// v12's first fill and stroke colour, which the hidden root's `''` takes.
const TRANSPARENT: &str = "transparent";

/// The colour of each fill slot, `0` (the hidden root's) transparent, read once per slot.
type SlotColours = HashMap<usize, String>;

/// Every paint the treemap uses, read before the root is written so that it declares them.
struct Paints {
    scale: Vec<String>,
    labels: Vec<String>,
    peers: SlotColours,
    /// The section and leaf rects' fills and the leaf's stroke: v12's `cScale` slots (`plain`),
    /// or the tinted family's per-slot variables.
    rects: Rects,
    strokes: Strokes,
    section_fill_opacity: Option<f64>,
    section_stroke_opacity: Option<f64>,
    leaf_fill_opacity: Option<f64>,
    /// The section label and value ink, where a tinted family sets one.
    section_ink: Option<String>,
    leaf_inks: SlotColours,
    title: String,
}

/// Where a rect's colours come from.
enum Rects {
    /// v12's rects: the `cScale` slot's colour for the fill and the stroke.
    Plain,
    /// The tinted family: each slot's own section fill and leaf fill; a leaf's stroke is its
    /// slot's peer colour.
    Tinted {
        section_fill: SlotColours,
        leaf_fill: SlotColours,
    },
}

/// `Some(opacity)` unless it is 1, which the SVG leaves out.
fn opacity(theme: &Theme, name: &str) -> Option<f64> {
    let o = theme.number(name);
    (o != 1.0).then_some(o)
}

impl Paints {
    fn read(theme: &Theme, layout: &TreemapLayout<'_>) -> Self {
        let tinted = theme.value("treemapTinted") == "true";
        let scale = theme.palette("cScale");
        let labels = theme.palette("cScaleLabel");
        // `<name><slot - 1>` for each coloured fill slot of `fills`, read once.
        let per_slot = |fills: &[usize], name: &str, into: &mut SlotColours| {
            for &fill in fills {
                if fill > 0 && !into.contains_key(&fill) {
                    into.insert(fill, theme.color(&format!("{name}{}", fill - 1)));
                }
            }
        };
        let section_fills: Vec<usize> = layout.sections.iter().map(|s| s.fill).collect();
        let leaf_fills: Vec<usize> = layout.leaves.iter().map(|l| l.fill).collect();
        let mut peers = SlotColours::new();
        per_slot(&section_fills, "cScalePeer", &mut peers);
        let rects = if tinted {
            let mut section_fill = SlotColours::new();
            per_slot(&section_fills, "treemapSectionFill", &mut section_fill);
            let mut leaf_fill = SlotColours::new();
            per_slot(&leaf_fills, "treemapLeafFill", &mut leaf_fill);
            // A leaf's stroke is its slot's peer colour, read into the same table as the sections'.
            per_slot(&leaf_fills, "cScalePeer", &mut peers);
            Rects::Tinted {
                section_fill,
                leaf_fill,
            }
        } else {
            Rects::Plain
        };
        let section_ink = (tinted
            && layout
                .sections
                .iter()
                .any(|s| s.label.is_some() || s.value_text.is_some()))
        .then(|| theme.color("treemapSectionLabelColor"));
        // A leaf too small for text declares no ink: each one is a contrast rule in the CSS.
        let mut leaf_inks = SlotColours::new();
        for l in &layout.leaves {
            if (l.label.is_some() || l.value_text.is_some()) && !leaf_inks.contains_key(&l.fill) {
                leaf_inks.insert(
                    l.fill,
                    if l.fill == 0 {
                        theme.color("treemapLeafLabelColor")
                    } else {
                        theme.color(&format!("cScaleLeafLabel{}", l.fill - 1))
                    },
                );
            }
        }
        Self {
            scale,
            labels,
            peers,
            rects,
            strokes: layout.strokes,
            section_fill_opacity: opacity(theme, "treemapSectionFillOpacity"),
            section_stroke_opacity: opacity(theme, "treemapSectionStrokeOpacity"),
            leaf_fill_opacity: opacity(theme, "treemapLeafFillOpacity"),
            section_ink,
            leaf_inks,
            title: if layout.title.is_some() {
                theme.color("treemapTitleColor")
            } else {
                CURRENT_COLOR.into()
            },
        }
    }

    /// A section rect's fill.
    fn section_fill(&self, slot: usize) -> &str {
        match &self.rects {
            Rects::Plain => self.plain_fill(slot),
            Rects::Tinted { section_fill, .. } => of(section_fill, slot),
        }
    }

    /// A leaf rect's fill.
    fn leaf_fill(&self, slot: usize) -> &str {
        match &self.rects {
            Rects::Plain => self.plain_fill(slot),
            Rects::Tinted { leaf_fill, .. } => of(leaf_fill, slot),
        }
    }

    /// A leaf rect's stroke.
    fn leaf_stroke(&self, slot: usize) -> &str {
        match &self.rects {
            Rects::Plain => self.plain_fill(slot),
            Rects::Tinted { .. } => of(&self.peers, slot),
        }
    }

    fn plain_fill(&self, slot: usize) -> &str {
        if slot == 0 {
            return TRANSPARENT;
        }
        self.scale
            .get(slot - 1)
            .map_or(CURRENT_COLOR, String::as_str)
    }

    fn peer(&self, slot: usize) -> &str {
        of(&self.peers, slot)
    }

    fn label(&self, slot: usize) -> &str {
        match &self.section_ink {
            Some(ink) => ink,
            None => self.labels.get(slot).map_or(CURRENT_COLOR, String::as_str),
        }
    }

    fn leaf_label(&self, slot: usize) -> &str {
        self.leaf_inks
            .get(&slot)
            .map_or(CURRENT_COLOR, String::as_str)
    }
}

/// A slot's colour in `colours`: transparent for the hidden root's slot 0, `currentColor` past
/// the table.
fn of(colours: &SlotColours, slot: usize) -> &str {
    if slot == 0 {
        return TRANSPARENT;
    }
    colours.get(&slot).map_or(CURRENT_COLOR, String::as_str)
}

/// A class's checked styles, once per class and render (so a dropped style warns once).
struct StyleCache<'a> {
    model: &'a TreemapModel,
    cache: HashMap<String, CheckedStyle>,
}

impl StyleCache<'_> {
    fn get(&mut self, name: Option<&str>, warnings: &mut Vec<Diagnostic>) -> CheckedStyle {
        let key = name.unwrap_or("");
        if let Some(c) = self.cache.get(key) {
            return c.clone();
        }
        let checked = check_style(self.model.class_styles(name), warnings);
        self.cache.insert(key.to_owned(), checked.clone());
        checked
    }
}

fn s(v: &str) -> Option<Value> {
    Some(Value::Str(v.to_owned()))
}

fn n(v: f64) -> Option<Value> {
    Some(Value::Num(v))
}

/// A class's text styles as v12 wrote them on labels: not `opacity` nor `font-size`.
fn text_styles(checked: &CheckedStyle) -> Attrs {
    Attrs(
        checked
            .text
            .0
            .iter()
            .filter(|(k, _)| *k != "opacity" && *k != "font-size")
            .cloned()
            .collect(),
    )
}

/// One line of text at the layout's point, anchor, baseline and size.
fn text(w: &mut SvgWriter, t: &Placed, attrs: Attrs) {
    if let Some(block) = &t.block {
        let b = t.rect;
        let attrs = attrs.with("font-size", Value::from(t.font.size));
        w.label(block, b.x + b.width / 2.0, b.y + b.height / 2.0, &attrs);
        return;
    }
    let attrs = attrs
        .with("x", Value::from(t.x))
        .with("y", Value::from(t.y))
        .with("text-anchor", Value::from(t.anchor.as_str()))
        .with("dominant-baseline", Value::from(t.baseline.as_str()))
        .with("font-size", Value::from(t.font.size));
    w.open("text", &attrs);
    w.text(&t.text);
    w.close();
}

/// Writes the treemap as an SVG document; dropped class styles warn into `warnings`.
pub fn render_treemap(
    model: &TreemapModel,
    layout: &TreemapLayout<'_>,
    theme: &Theme,
    use_max_width: bool,
    id: &str,
    warnings: &mut Vec<Diagnostic>,
) -> String {
    let paint = Paints::read(theme, layout);
    let mut styles = StyleCache {
        model,
        cache: HashMap::new(),
    };
    let b = layout.bounds;
    let width = jsnum::max(1.0, b.width.ceil());
    let height = jsnum::max(1.0, b.height.ceil());
    // Read before the root style is written, so it declares its alias.
    let font = theme.font();
    let mut w = SvgWriter::new();
    open_root(
        &mut w,
        &Root {
            class: "mermaid-treemap",
            roledescription: "treemap",
            view_box: [b.x, b.y, width, height],
            use_max_width,
            id,
            title: js_trim(&model.acc_title),
            desc: js_trim(&model.acc_descr),
            theme,
            font_family: &font,
            font_size: None,
        },
    );
    if let Some(t) = &layout.title {
        let ast = model.title_ast_id.as_deref();
        text(
            &mut w,
            t,
            Attrs::new()
                .with("class", Value::from("treemapTitle"))
                .with("data-id", ast.and_then(s))
                .with("data-ast", ast.and_then(s))
                .with("fill", Value::from(paint.title.as_str())),
        );
    }
    if !layout.sections.is_empty() || !layout.leaves.is_empty() {
        w.open("g", &[("class", s("treemapContainer"))]);
        for sec in &layout.sections {
            let checked = styles.get(sec.node.class_selector.as_deref(), warnings);
            draw_section(&mut w, sec, &paint, &checked);
        }
        for leaf in &layout.leaves {
            let checked = styles.get(leaf.node.class_selector.as_deref(), warnings);
            draw_leaf(&mut w, leaf, &paint, &checked);
        }
        w.close();
    }
    w.close();
    w.finish()
}

/// A section: the header band, the rect with the class's shape styles, the bold label and
/// the italic value.
fn draw_section(w: &mut SvgWriter, sec: &Section<'_>, paint: &Paints, checked: &CheckedStyle) {
    let id = sec.node.ast_id.as_str();
    w.open(
        "g",
        &[
            ("class", s("treemapSection")),
            ("data-id", s(id)),
            ("data-ast", s(id)),
        ],
    );
    let h = sec.header;
    w.leaf(
        "rect",
        &[
            ("class", s("treemapSectionHeader")),
            ("data-id", s(id)),
            ("x", n(h.x)),
            ("y", n(h.y)),
            ("width", n(h.width)),
            ("height", n(h.height)),
            ("fill", s("none")),
            ("fill-opacity", n(m::HEADER_FILL_OPACITY)),
            ("stroke-width", n(m::HEADER_STROKE)),
        ],
    );
    let r = sec.rect;
    let rect = Attrs::new()
        .with(
            "class",
            Value::from(format!("treemapSection section{}", sec.index)),
        )
        .with("data-id", Value::from(id))
        .with("x", Value::from(r.x))
        .with("y", Value::from(r.y))
        .with("width", Value::from(r.width))
        .with("height", Value::from(r.height))
        .with("fill", Value::from(paint.section_fill(sec.fill)))
        .with("fill-opacity", paint.section_fill_opacity.map(Value::from))
        .with("stroke", Value::from(paint.peer(sec.fill)))
        .with("stroke-width", Value::from(paint.strokes.section))
        .with(
            "stroke-opacity",
            paint.section_stroke_opacity.map(Value::from),
        )
        .spread(&checked.shape);
    w.leaf("rect", &rect);
    let ink = Attrs::new()
        .with("data-id", Value::from(id))
        .with("fill", Value::from(paint.label(sec.label_color)))
        .spread(&text_styles(checked));
    if let Some(l) = &sec.label {
        let weight = checked
            .text
            .get("font-weight")
            .cloned()
            .unwrap_or_else(|| Value::Str("bold".into()));
        let attrs = Attrs::new()
            .with("class", Value::from("treemapSectionLabel"))
            .spread(&ink)
            .with("font-weight", weight);
        text(w, l, attrs);
    }
    if let Some(v) = &sec.value_text {
        let style = checked
            .text
            .get("font-style")
            .cloned()
            .unwrap_or_else(|| Value::Str("italic".into()));
        let attrs = Attrs::new()
            .with("class", Value::from("treemapSectionValue"))
            .spread(&ink)
            .with("font-style", style);
        text(w, v, attrs);
    }
    w.close();
}

/// A leaf: the rect filled and stroked with its parent's colour and the class's shape styles,
/// the label and the value.
fn draw_leaf(w: &mut SvgWriter, leaf: &Leaf<'_>, paint: &Paints, checked: &CheckedStyle) {
    let id = leaf.node.ast_id.as_str();
    let class = match &leaf.node.class_selector {
        Some(c) if !c.is_empty() => {
            format!("treemapNode treemapLeafGroup leaf{} {c}", leaf.index)
        }
        _ => format!("treemapNode treemapLeafGroup leaf{}", leaf.index),
    };
    w.open(
        "g",
        &[
            ("class", s(&class)),
            ("data-id", s(id)),
            ("data-ast", s(id)),
        ],
    );
    let r = leaf.rect;
    let rect = Attrs::new()
        .with("class", Value::from("treemapLeaf"))
        .with("data-id", Value::from(id))
        .with("x", Value::from(r.x))
        .with("y", Value::from(r.y))
        .with("width", Value::from(r.width))
        .with("height", Value::from(r.height))
        .with("fill", Value::from(paint.leaf_fill(leaf.fill)))
        .with("fill-opacity", paint.leaf_fill_opacity.map(Value::from))
        .with("stroke", Value::from(paint.leaf_stroke(leaf.fill)))
        .with("stroke-width", Value::from(paint.strokes.leaf))
        .spread(&checked.shape);
    w.leaf("rect", &rect);
    if leaf.label.is_some() || leaf.value_text.is_some() {
        // The label and the value share the leaf's ink (D898).
        let ink = Attrs::new()
            .with("data-id", Value::from(id))
            .with("fill", Value::from(paint.leaf_label(leaf.fill)))
            .spread(&text_styles(checked));
        if let Some(l) = &leaf.label {
            text(
                w,
                l,
                Attrs::new()
                    .with("class", Value::from("treemapLabel"))
                    .spread(&ink),
            );
        }
        if let Some(v) = &leaf.value_text {
            text(
                w,
                v,
                Attrs::new()
                    .with("class", Value::from("treemapValue"))
                    .spread(&ink),
            );
        }
    }
    w.close();
}
