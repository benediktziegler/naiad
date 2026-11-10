// Ported from mermaid 12.3.0, `src/diagrams/ishikawa/ishikawaDb.ts` and `ishikawaTypes.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The parse model: the tree v12's ishikawa DB hands its renderer, kept flat so that a deep
//! tree is never walked (or dropped) by recursion.

/// A node: the problem (the root), a cause, or a cause of a cause.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IshikawaNode {
    /// The label, sanitized as v12 sanitizes it (`<br>` breaks lines).
    pub text: String,
    /// The children, as indexes into [`IshikawaModel::nodes`], in source order.
    pub children: Vec<usize>,
}

/// A parsed ishikawa diagram.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IshikawaModel {
    /// The nodes; the first is the root (the problem). Empty when the diagram has none.
    pub nodes: Vec<IshikawaNode>,
}

impl IshikawaModel {
    /// The root, if the diagram has one.
    pub fn root(&self) -> Option<&IshikawaNode> {
        self.nodes.first()
    }
}
