// Ported from @mermaid-js/diagram-agentflow 13.0.0-alpha.1, `src/ascii/warnings.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The warnings of a text drawing: one `ASCII_DROPPED` per feature kind without a text form.

use naiad_core::svg::CheckedStyle;
use naiad_core::text::{LabelBox, Style};
use naiad_core::{Diagnostic, Range};
use serde_json::Value;

use crate::config::{AgentflowConfig, defaults, numeric_value};
use crate::layout::Prepared;
use crate::layout::prepare::emphasis_bits;
use crate::model::AgentflowModel;

const WHAT: [(&str, &str); 7] = [
    (
        "style",
        "colours and styles (style, classDef, class, linkStyle)",
    ),
    ("curve", "edge curves"),
    ("emphasis", "bold and italic text"),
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

/// Whether the label has bold or italic beyond what its style asked for.
fn emphasised(label: &LabelBox, style: &CheckedStyle) -> bool {
    let mask = (Style::BOLD.0 | Style::ITALIC.0) & !emphasis_bits(style).0;
    label
        .lines
        .iter()
        .any(|line| line.iter().any(|run| run.style.0 & mask != 0))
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
