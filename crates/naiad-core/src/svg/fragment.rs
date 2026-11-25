// Ported from @mermaid-js/core 13.0.0-alpha.3, `src/svg/writer.ts` (`SvgFragment`,
// `writeFragment`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! SVG fragments: small trees of allow-listed elements that an inline box or an icon glyph
//! draws, replayed into a [`SvgWriter`] through its primitives.

use super::writer::{Attrs, SvgWriter};

/// One element of a fragment, with its children.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Fragment {
    /// The element's tag.
    pub tag: &'static str,
    /// Its attributes, in order.
    pub attrs: Attrs,
    /// Its children: elements and text.
    pub children: Vec<Child>,
}

/// A child of a [`Fragment`].
#[derive(Debug, Clone, PartialEq)]
pub enum Child {
    /// Character data (inside `<text>` or `<tspan>`).
    Text(String),
    /// An element.
    Node(Fragment),
}

impl SvgWriter {
    /// Replays `node` (upstream's `writeFragment`): an element without children is a leaf.
    pub fn fragment(&mut self, node: &Fragment) {
        if node.children.is_empty() {
            self.leaf(node.tag, &node.attrs);
            return;
        }
        self.open(node.tag, &node.attrs);
        for child in &node.children {
            match child {
                Child::Text(t) => self.text(t),
                Child::Node(n) => self.fragment(n),
            }
        }
        self.close();
    }
}
