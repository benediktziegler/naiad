// Ported from @mermaid-js/diagram-agentflow 13.0.0, `src/ascii/warnings.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The warnings of a text drawing: one `ASCII_DROPPED` per feature kind without a text form.

use naiad_core::ascii::CellMeasurer;
use naiad_core::svg::CheckedStyle;
use naiad_core::text::{Font, LabelBox, LabelOptions, Style, layout_label_with};
use naiad_core::theme::Theme;
use naiad_core::{Diagnostic, Range};
use serde_json::Value;

use crate::config::{AgentflowConfig, defaults, numeric_value};
use crate::layout::Prepared;
use crate::layout::prepare::emphasis_bits;
use crate::model::AgentflowModel;

/// The message of the emphasis warning (`asciiDropped('emphasis', …)`).
const EMPHASIS_MESSAGE: &str = "Text output has no support for some inline label styles; dropped.";

const WHAT: [(&str, &str); 7] = [
    (
        "style",
        "colours and styles (style, classDef, class, linkStyle)",
    ),
    ("curve", "edge curves"),
    ("emphasis", "support for some inline label styles"),
    ("animation", "edge animation"),
    ("link", "links, tooltips and callbacks"),
    ("config", "options that only shape the SVG"),
    ("accessibility", "accTitle and accDescr"),
];

/// The config keys set off their default that text output cannot honour, as paths.
pub fn undrawn_config(config: &AgentflowConfig) -> Vec<&'static str> {
    let mut out = Vec::new();
    let a = &config.section;
    let off = |v: &Option<Value>, d: f64| v.as_ref().is_some_and(|v| numeric_value(v) != Some(d));
    if a.use_max_width
        .as_ref()
        .is_some_and(|v| *v != Value::Bool(true))
    {
        out.push("agentflow.useMaxWidth");
    }
    if off(&a.diagram_padding, defaults::DIAGRAM_PADDING) {
        out.push("agentflow.diagramPadding");
    }
    if off(&a.min_node_width, defaults::MIN_NODE_WIDTH) {
        out.push("agentflow.minNodeWidth");
    }
    if off(&a.title_top_margin, defaults::TITLE_TOP_MARGIN) {
        out.push("agentflow.titleTopMargin");
    }
    if config.padding.is_some() {
        out.push("flowchart.padding");
    }
    if ["top", "bottom"]
        .iter()
        .any(|side| off(&config.title_margin_side(side), 0.0))
    {
        out.push("flowchart.subGraphTitleMargin");
    }
    out
}

fn styled(s: &CheckedStyle) -> bool {
    !s.shape.0.is_empty() || !s.text.0.is_empty()
}

/// Formatting text output drops from a label (`graphStyleDrops` in plain text): a sub-, super-,
/// strike or underline run, and bold or italic beyond what the style asked for.
fn emphasised(label: &LabelBox, style: &CheckedStyle) -> bool {
    let bits = (Style::BOLD.0 | Style::ITALIC.0) & !emphasis_bits(style).0;
    let lost = Style::SUB.0 | Style::SUP.0 | Style::STRIKE.0 | Style::UNDERLINE.0;
    label
        .lines
        .iter()
        .any(|line| line.iter().any(|run| run.style.0 & (bits | lost) != 0))
}

/// The emphasis warning of a front-matter title (`prepareTextTitle`, D82): a title whose text
/// keeps formatting text output drops warns once, unless a diagram warning already did.
pub fn title_emphasis(
    title: Option<&str>,
    theme: &Theme,
    warnings: &[Diagnostic],
) -> Option<Diagnostic> {
    let text = title?.trim();
    if text.is_empty() {
        return None;
    }
    let source = theme.read_label(text, false);
    let font = Font {
        family: "monospace".to_owned(),
        size: 1.0,
        weight: 400,
    };
    let label = layout_label_with(
        &source.text,
        &font,
        f64::INFINITY,
        &CellMeasurer,
        LabelOptions {
            markup: source.markup,
            ..LabelOptions::default()
        },
    );
    let lost = Style::BOLD.0
        | Style::ITALIC.0
        | Style::SUB.0
        | Style::SUP.0
        | Style::STRIKE.0
        | Style::UNDERLINE.0;
    let lost_in_title = label
        .lines
        .iter()
        .any(|line| line.iter().any(|run| run.style.0 & lost != 0));
    let warned = warnings.iter().any(|w| w.message == EMPHASIS_MESSAGE);
    (lost_in_title && !warned)
        .then(|| Diagnostic::warning("ASCII_DROPPED", EMPHASIS_MESSAGE, Range::default()))
}

/// The warnings for one drawing, in upstream's order.
pub fn ascii_warnings(
    model: &AgentflowModel,
    prepared: &Prepared<'_>,
    config: &AgentflowConfig,
    root_curve: Option<&str>,
) -> Vec<Diagnostic> {
    let mut found = [false; 7];
    let mut add = |feature: &str| {
        if let Some(i) = WHAT.iter().position(|(f, _)| *f == feature) {
            found[i] = true;
        }
    };
    for (style, label) in prepared
        .groups
        .iter()
        .map(|g| (&g.style, &g.label))
        .chain(prepared.nodes.iter().map(|v| (&v.style, &v.label)))
    {
        if styled(style) {
            add("style");
        }
        if emphasised(label, style) {
            add("emphasis");
        }
    }
    for e in &prepared.edges {
        if styled(&e.style) {
            add("style");
        }
        if emphasised(&e.label, &e.style) {
            add("emphasis");
        }
        if e.edge.interpolate.is_some() || model.default_interpolate.is_some() {
            add("curve");
        }
        if e.edge.animate == Some(true) || e.edge.animation.is_some() {
            add("animation");
        }
    }
    // A curve set in config draws every edge with it in SVG.
    if config.section.curve.is_some() || root_curve.is_some() {
        add("curve");
    }
    if model.vertices.iter().any(|v| v.link.is_some())
        || !model.tooltips.is_empty()
        || !model.callbacks.is_empty()
    {
        add("link");
    }
    let undrawn = undrawn_config(config);
    if !undrawn.is_empty() {
        add("config");
    }
    if !model.acc_title.is_empty() || !model.acc_descr.is_empty() {
        add("accessibility");
    }
    let mut out = Vec::new();
    for (i, (feature, what)) in WHAT.iter().enumerate() {
        if !found[i] {
            continue;
        }
        let keys = if *feature == "config" {
            format!(" ({})", undrawn.join(", "))
        } else {
            String::new()
        };
        out.push(Diagnostic::warning(
            "ASCII_DROPPED",
            format!("Text output has no {what}{keys}; dropped."),
            Range::default(),
        ));
    }
    out
}
