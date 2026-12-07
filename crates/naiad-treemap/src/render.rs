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

use crate::layout::{Leaf, Placed, Section, TreemapLayout, metrics as m};
use crate::model::TreemapModel;

/// `currentColor`: past the end of a palette.
const CURRENT_COLOR: &str = "currentColor";

/// v12's first fill and stroke colour, which the hidden root's `''` takes.
const TRANSPARENT: &str = "transparent";

/// Every paint the treemap uses, read before the root is written so that it declares them.
struct Paints {
    scale: Vec<String>,
    labels: Vec<String>,
    peers: HashMap<usize, String>,
    title: String,
}

impl Paints {
    fn read(theme: &Theme, layout: &TreemapLayout<'_>) -> Self {
        let scale = theme.palette("cScale");
        let labels = theme.palette("cScaleLabel");
        let mut peers = HashMap::new();
        for s in &layout.sections {
            if s.fill > 0 && !peers.contains_key(&s.fill) {
                peers.insert(s.fill, theme.color(&format!("cScalePeer{}", s.fill - 1)));
            }
        }
        Self {
            scale,
            labels,
            peers,
            title: if layout.title.is_some() {
                theme.color("treemapTitleColor")
            } else {
                CURRENT_COLOR.into()
            },
        }
    }

    fn fill(&self, slot: usize) -> &str {
        if slot == 0 {
            return TRANSPARENT;
        }
        self.scale
            .get(slot - 1)
            .map_or(CURRENT_COLOR, String::as_str)
    }

    fn peer(&self, slot: usize) -> &str {
        if slot == 0 {
            return TRANSPARENT;
        }
        self.peers.get(&slot).map_or(CURRENT_COLOR, String::as_str)
    }

    fn label(&self, slot: usize) -> &str {
        self.labels.get(slot).map_or(CURRENT_COLOR, String::as_str)
    }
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
        .with("fill", Value::from(paint.fill(sec.fill)))
        .with("fill-opacity", Value::from(m::SECTION_FILL_OPACITY))
        .with("stroke", Value::from(paint.peer(sec.fill)))
        .with("stroke-width", Value::from(m::SECTION_STROKE))
        .with("stroke-opacity", Value::from(m::SECTION_STROKE_OPACITY))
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
    let colour = paint.fill(leaf.fill);
    let r = leaf.rect;
    let rect = Attrs::new()
        .with("class", Value::from("treemapLeaf"))
        .with("data-id", Value::from(id))
        .with("x", Value::from(r.x))
        .with("y", Value::from(r.y))
        .with("width", Value::from(r.width))
        .with("height", Value::from(r.height))
        .with("fill", Value::from(colour))
        .with("fill-opacity", Value::from(m::LEAF_FILL_OPACITY))
        .with("stroke", Value::from(colour))
        .with("stroke-width", Value::from(m::LEAF_STROKE))
        .spread(&checked.shape);
    w.leaf("rect", &rect);
    let ink = Attrs::new()
        .with("data-id", Value::from(id))
        .with("fill", Value::from(paint.label(leaf.label_color)))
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
    w.close();
}
