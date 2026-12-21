// Ported from @mermaid-js/diagram-block 13.0.0, `src/ascii/warnings.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The warnings of a text drawing: once per feature kind it drops.

use naiad_core::theme::Theme;
use naiad_core::{Diagnostic, Range};

use super::draw::{Drawn, has_text_form};
use super::grid::text_label;
use crate::model::{Block, BlockModel};

fn any_block(blocks: &[Block], test: impl Fn(&Block) -> bool) -> bool {
    let mut stack: Vec<&Block> = blocks.iter().collect();
    while let Some(b) = stack.pop() {
        if test(b) {
            return true;
        }
        stack.extend(b.children.iter());
    }
    false
}

/// The warnings for one drawing, in upstream's order.
pub fn ascii_warnings(model: &BlockModel, drawn: &mut Drawn<'_>, theme: &Theme) -> Vec<Diagnostic> {
    for e in &model.edges {
        drawn.inline.scan(&e.label);
    }
    let mut out = std::mem::take(&mut drawn.inline.warnings);
    let dropped = |out: &mut Vec<Diagnostic>, what: &str| {
        out.push(Diagnostic::warning(
            "ASCII_DROPPED",
            format!("Text output has no {what}; dropped."),
            Range::default(),
        ));
    };
    if model.style_statements
        || any_block(&model.blocks, |b| {
            !b.classes.is_empty() || !b.styles.is_empty()
        })
    {
        dropped(&mut out, "colours and styles (style, classDef, class)");
    }
    let emphasis = drawn.grid.boxes.iter().any(|b| b.emphasis)
        || model
            .edges
            .iter()
            .any(|e| !e.label.is_empty() && text_label((&e.label, e.markdown), theme).emphasis);
    if emphasis {
        dropped(&mut out, "bold and italic text");
    }
    let mut shapes: Vec<&str> = Vec::new();
    for b in &drawn.grid.boxes {
        if b.frame || has_text_form(b.kind) {
            continue;
        }
        if !shapes.contains(&b.kind) {
            shapes.push(b.kind);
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
    if !drawn.forced.is_empty() {
        out.push(Diagnostic::warning(
            "ASCII_ROUTE",
            format!(
                "No free route for edges {}; their lines cross other lines or boxes.",
                drawn.forced.join(", ")
            ),
            Range::default(),
        ));
    }
    out
}
