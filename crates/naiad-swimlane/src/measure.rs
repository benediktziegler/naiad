// Ported from mermaid 12.3.0, `src/rendering-util/layout-algorithms/common/` (the
// `createGraphWithElements` step of the shared layout renderer: `insertMeasuredNode` and
// `resolveNodeDir`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Draws every node that is not a group, as v12 does before the layout, and sizes it by the
//! box of what it drew.

use std::collections::HashMap;

use naiad_core::text::Measurer;
use naiad_marked::Marked;

use crate::config::SwimlaneConfig;
use crate::layout::Layout;
use crate::model::{LabelType, NodeData, SwimlaneModel};
use crate::scene::El;
use crate::shapes::{self, Ctx, Intersect, N};

/// A layout node's direction: its own `dir` or its nearest ancestor's, else the diagram's.
fn resolve_dir(
    layout: &Layout,
    i: usize,
    dirs: &[Option<String>],
    index: &HashMap<String, usize>,
) -> String {
    let mut current = Some(i);
    let mut seen = std::collections::HashSet::new();
    while let Some(c) = current {
        if let Some(d) = &dirs[c] {
            return d.clone();
        }
        let Some(p) = layout.nodes[c].parent_id.as_ref() else {
            break;
        };
        if !seen.insert(p.clone()) {
            break;
        }
        current = index.get(p).copied();
    }
    layout.direction.clone()
}

/// The parse data an edge label node draws (v12's `createEdgeLabelNodes` node).
fn label_node(model: &SwimlaneModel, id: &str, edge: usize) -> NodeData {
    let e = &model.data.edges[edge];
    NodeData {
        id: id.to_owned(),
        label: e.label.clone(),
        label_type: LabelType::Text,
        label_style: e.label_style.first().cloned().unwrap_or_default(),
        shape: "labelRect".into(),
        ..NodeData::default()
    }
}

/// What a node drew, and where edges meet its outline.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawn {
    /// The node's group.
    pub el: El,
    /// `node.intersect` (`None` for a shape without one).
    pub intersect: Option<Intersect>,
}

/// Draws and sizes the nodes of `layout` that are not groups (after `prepare`), and returns
/// what each drew (`None` for groups).
///
/// # Errors
///
/// The shape name of a node whose shape v12 has no handler for, or fails to draw.
pub fn measure(
    layout: &mut Layout,
    model: &SwimlaneModel,
    config: &SwimlaneConfig,
    measurer: &dyn Measurer,
    family: &str,
) -> Result<Vec<Option<Drawn>>, String> {
    let index = layout.index();
    let data = &model.data.nodes;
    // Edge label nodes take their source's `dir`, which vertices never have.
    let dirs: Vec<Option<String>> = layout
        .nodes
        .iter()
        .map(|n| match (n.data, n.label_of) {
            (Some(i), _) => data[i].dir.clone(),
            _ => None,
        })
        .collect();
    let mut marked = Marked::default();
    let mut out = Vec::with_capacity(layout.nodes.len());
    for i in 0..layout.nodes.len() {
        let n = &layout.nodes[i];
        if n.is_group {
            out.push(None);
            continue;
        }
        let dir = resolve_dir(layout, i, &dirs, &index);
        let synthetic;
        let node = match (n.data, n.label_of) {
            (Some(d), _) => N::of(&data[d]),
            (None, Some(e)) => {
                synthetic = label_node(model, &n.id, e);
                let mut node = N::of(&synthetic);
                node.padding = None;
                node.width = Some(0.0);
                node.height = Some(0.0);
                node
            }
            (None, None) => {
                out.push(None);
                continue;
            }
        };
        let mut node = node;
        node.dir = Some(dir);
        let mut ctx = Ctx {
            family,
            measurer,
            marked: &mut marked,
            look: &config.look,
            wrapping_width: config.wrapping_width,
        };
        let el = shapes::draw(&mut ctx, &mut node)?;
        let (_, _, w, h) = el.bbox_size();
        let n = &mut layout.nodes[i];
        n.width = Some(w);
        n.height = Some(h);
        n.drawn = node.drawn;
        out.push(Some(Drawn {
            el,
            intersect: node.intersect,
        }));
    }
    Ok(out)
}
