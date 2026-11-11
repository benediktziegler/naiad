// Ported from @mermaid-js/diagram-ishikawa 13.0.0-alpha.1, `src/model.ts` and
// `src/parser/ast-ids.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The ishikawa model: the effect and the tree of causes. The causes are kept flat, each with
//! the indices of its own causes, so no walk over them recurses (chains run thousands of
//! causes deep).

/// The effect's AST id.
pub const EFFECT_ID: &str = "effect";

/// The effect: the first line of text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Effect {
    /// Its AST id (`effect`).
    pub ast: String,
    /// The text, trimmed.
    pub text: String,
}

/// A cause.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cause {
    /// Its AST id: `cause:<i>.<j>…`, its 1-based position in the tree.
    pub ast: String,
    /// The text, trimmed.
    pub text: String,
    /// v12's level: `max(1, indent − baseline + 1)`.
    pub level: i64,
    /// Its own causes, as indices into [`IshikawaModel::causes`].
    pub causes: Vec<usize>,
}

/// A parsed ishikawa diagram.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IshikawaModel {
    /// The effect; none for an empty body.
    pub effect: Option<Effect>,
    /// Every cause, in source order.
    pub causes: Vec<Cause>,
    /// The top-level causes, as indices into [`causes`](Self::causes).
    pub roots: Vec<usize>,
    /// The front-matter `title`, when it has text.
    pub title: Option<String>,
}

/// The side of the spine the top-level cause at 0-based `index` is drawn on: even indices
/// above, odd ones below.
pub fn upper(index: usize) -> bool {
    index.is_multiple_of(2)
}

impl IshikawaModel {
    /// Visits every cause under `list`, at any depth, in source order (pre-order), with its
    /// depth (1 for a top-level cause) and whether it is the last of its siblings.
    pub fn each_cause(&self, list: &[usize], mut visit: impl FnMut(&Cause, usize, bool)) {
        let mut stack: Vec<(usize, usize, bool)> = Vec::new();
        let push = |stack: &mut Vec<(usize, usize, bool)>, nodes: &[usize], depth: usize| {
            for (i, &n) in nodes.iter().enumerate().rev() {
                stack.push((n, depth, i == nodes.len() - 1));
            }
        };
        push(&mut stack, list, 1);
        while let Some((c, depth, last)) = stack.pop() {
            let cause = &self.causes[c];
            visit(cause, depth, last);
            push(&mut stack, &cause.causes, depth + 1);
        }
    }

    /// The number of causes under `list`, at any depth.
    pub fn cause_count(&self, list: &[usize]) -> usize {
        let mut n = 0;
        self.each_cause(list, |_, _, _| n += 1);
        n
    }
}
