// Ported from @mermaid-js/diagram-flowchart 13.0.0, `src/ascii/warnings.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The warnings of a text drawing: features without a text form, one per kind, and shapes
//! drawn as plain boxes.

use naiad_core::ascii::Glyphs;
use naiad_core::svg::CheckedStyle;
use naiad_core::text::{LabelBox, Style};
use naiad_core::{Diagnostic, Range};

use super::shapes::text_form;
use crate::model::FlowModel;
use crate::render::Prepared;

/// The default `flowchart.curve`.
const DEFAULT_CURVE: &str = "rounded";

const WHAT: [(&str, &str); 7] = [
    ("style", "colours and styles (style, classDef, linkStyle)"),
    ("curve", "edge curves"),
    ("image", "images and icons (labels kept)"),
    ("emphasis", "support for some inline label styles"),
    ("link", "links, tooltips and callbacks"),
    ("animation", "edge animation"),
    ("accessibility", "accTitle and accDescr"),
];

/// The formatting a text drawing cannot show at all (`losesEmphasis`): subscript, superscript,
/// strikethrough and underline. Bold and italic are kept by the styled output only.
const UNSUPPORTED_EMPHASIS: u8 = Style::SUB.0 | Style::SUP.0 | Style::STRIKE.0 | Style::UNDERLINE.0;

fn styled(s: &CheckedStyle) -> bool {
    !s.shape.0.is_empty() || !s.text.0.is_empty()
}

/// Whether the label has formatting the text output drops: a run with an unsupported bit, or
/// bold or italic beyond what its style asked for (`losesEmphasis` or `addsEmphasis`).
fn emphasised(label: &LabelBox, style: &CheckedStyle) -> bool {
    if label.lines.iter().any(|line| {
        line.iter()
            .any(|run| run.style.0 & UNSUPPORTED_EMPHASIS != 0)
    }) {
        return true;
    }
    let weight = style.text.str("font-weight");
    let bold = matches!(weight, Some("bold" | "bolder"))
        || weight.is_some_and(|w| naiad_core::jsnum::parse_number(w) >= 600.0);
    let italic = style.text.str("font-style") == Some("italic");
    let base = (if bold { Style::BOLD.0 } else { 0 }) | (if italic { Style::ITALIC.0 } else { 0 });
    let mask = (Style::BOLD.0 | Style::ITALIC.0) & !base;
    label
        .lines
        .iter()
        .any(|line| line.iter().any(|run| run.style.0 & mask != 0))
}

/// The warnings for one drawing, in upstream's order.
pub fn ascii_warnings(
    model: &FlowModel,
    flow: &Prepared<'_>,
    glyphs: &Glyphs,
    curve: Option<&str>,
) -> Vec<Diagnostic> {
    let mut found = [false; 7];
    let mut add = |feature: &str| {
        if let Some(i) = WHAT.iter().position(|(f, _)| *f == feature) {
            found[i] = true;
        }
    };
    for v in flow.groups.iter().chain(flow.nodes.iter()) {
        if styled(&v.style) {
            add("style");
        }
        if emphasised(&v.label, &v.style) {
            add("emphasis");
        }
        if v.vertex
            .is_some_and(|x| x.img.is_some() || x.icon.is_some())
        {
            add("image");
        }
    }
    for e in &flow.edges {
        if styled(&e.style) {
            add("style");
        }
        if emphasised(&e.label, &e.style) {
            add("emphasis");
        }
        if e.edge.interpolate.is_some() || model.default_interpolate.is_some() {
            add("curve");
        }
        if e.edge.step.is_some() || e.edge.animate.is_some() || e.edge.animation.is_some() {
            add("animation");
        }
    }
    // A curve set in config draws every edge with it in SVG.
    if curve.is_some_and(|c| c != DEFAULT_CURVE) {
        add("curve");
    }
    if model.vertices.iter().any(|v| v.link.is_some())
        || !model.tooltips.is_empty()
        || !model.callbacks.is_empty()
    {
        add("link");
    }
    if !model.acc_title.is_empty() || !model.acc_descr.is_empty() {
        add("accessibility");
    }
    let mut out = Vec::new();
    for (i, (_, what)) in WHAT.iter().enumerate() {
        if found[i] {
            out.push(dropped(what));
        }
    }
    let mut shapes: Vec<&str> = Vec::new();
    for v in &flow.nodes {
        if text_form(&v.shape, glyphs).is_none() && !shapes.contains(&v.shape.as_str()) {
            shapes.push(&v.shape);
        }
    }
    if !shapes.is_empty() {
        out.push(Diagnostic::warning(
            "ASCII_SHAPE",
            format!(
                "Text output draws these shapes as plain boxes: {}.",
                shapes.join(", ")
            ),
            Range::default(),
        ));
    }
    out
}

/// An `ASCII_DROPPED` warning for a feature.
pub fn dropped(what: &str) -> Diagnostic {
    Diagnostic::warning(
        "ASCII_DROPPED",
        format!("Text output has no {what}; dropped."),
        Range::default(),
    )
}
