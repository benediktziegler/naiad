// Ported from @mermaid-js/diagram-railroad 13.0.0, `src/model.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The railroad model: what the four parsers produce and the layout and renderer read. One model
//! for the four notations: each parser maps its notation onto v12's seven node kinds.

use serde::{Serialize, Serializer};

/// The notation a railroad diagram is written in (v12's diagram type for it).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Notation {
    /// `railroad-beta`, the function-call notation.
    #[serde(rename = "railroad")]
    Ir,
    /// `railroad-ebnf-beta`.
    #[serde(rename = "railroadEbnf")]
    Ebnf,
    /// `railroad-abnf-beta`.
    #[serde(rename = "railroadAbnf")]
    Abnf,
    /// `railroad-peg-beta`.
    #[serde(rename = "railroadPeg")]
    Peg,
}

impl Notation {
    /// The diagram id (`railroad`, `railroadEbnf`, …).
    pub fn id(self) -> &'static str {
        match self {
            Self::Ir => "railroad",
            Self::Ebnf => "railroadEbnf",
            Self::Abnf => "railroadAbnf",
            Self::Peg => "railroadPeg",
        }
    }

    /// The canonical header keyword (`railroad`, `railroad-ebnf`, …), which messages name.
    pub fn header(self) -> &'static str {
        match self {
            Self::Ir => "railroad",
            Self::Ebnf => "railroad-ebnf",
            Self::Abnf => "railroad-abnf",
            Self::Peg => "railroad-peg",
        }
    }

    /// The `-beta` header keyword (`railroad-beta`, …), which v12 wrote and v13 still accepts.
    pub fn beta_header(self) -> String {
        format!("{}-beta", self.header())
    }

    /// Every notation, in v12's detector order.
    pub const ALL: [Self; 4] = [Self::Ir, Self::Ebnf, Self::Abnf, Self::Peg];
}

fn infinite_as_null<S: Serializer>(v: &f64, s: S) -> Result<S::Ok, S::Error> {
    if v.is_finite() {
        s.serialize_f64(*v)
    } else {
        s.serialize_none()
    }
}

/// An expression node. Every node has its AST id: `<rule id>/<path>`, the definition being
/// child `0` (`rule:a/0`, its second element `rule:a/0/1`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Node {
    /// A literal: a quoted string (escapes decoded), an ABNF `%x…` value, or EBNF's `-`.
    #[serde(rename_all = "camelCase")]
    Terminal {
        /// The AST id.
        ast_id: String,
        /// The text.
        value: String,
    },
    /// A reference to a rule, by name.
    #[serde(rename_all = "camelCase")]
    Nonterminal {
        /// The AST id.
        ast_id: String,
        /// The rule's name.
        name: String,
    },
    /// Two or more elements in a row.
    #[serde(rename_all = "camelCase")]
    Sequence {
        /// The AST id.
        ast_id: String,
        /// The elements.
        elements: Vec<Node>,
    },
    /// Two or more alternatives.
    #[serde(rename_all = "camelCase")]
    Choice {
        /// The AST id.
        ast_id: String,
        /// The alternatives.
        alternatives: Vec<Node>,
    },
    /// An element that may be skipped.
    #[serde(rename_all = "camelCase")]
    Optional {
        /// The AST id.
        ast_id: String,
        /// The element.
        element: Box<Node>,
    },
    /// An element repeated `min` to `max` times (`max` infinite when unbounded); only
    /// `min == 0` changes the drawing.
    #[serde(rename_all = "camelCase")]
    Repetition {
        /// The AST id.
        ast_id: String,
        /// The element.
        element: Box<Node>,
        /// The least count.
        min: f64,
        /// The most count, infinite when unbounded.
        #[serde(serialize_with = "infinite_as_null")]
        max: f64,
    },
    /// Text drawn in a dashed box.
    #[serde(rename_all = "camelCase")]
    Special {
        /// The AST id.
        ast_id: String,
        /// The text.
        text: String,
        /// Made from tokens (PEG's `&X`, `!X` and `.`), so drawn as written (D710).
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        literal: bool,
    },
}

impl Node {
    /// The AST id.
    pub fn ast_id(&self) -> &str {
        match self {
            Self::Terminal { ast_id, .. }
            | Self::Nonterminal { ast_id, .. }
            | Self::Sequence { ast_id, .. }
            | Self::Choice { ast_id, .. }
            | Self::Optional { ast_id, .. }
            | Self::Repetition { ast_id, .. }
            | Self::Special { ast_id, .. } => ast_id,
        }
    }
}

/// One rule, `name = definition ;`, in source order.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    /// The rule's name as written.
    pub name: String,
    /// `rule:<name>`, `rule:<name>@2` for the second rule of that name.
    pub ast_id: String,
    /// The definition.
    pub definition: Node,
}

/// A parsed railroad diagram.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RailroadModel {
    /// The notation the text is written in.
    pub notation: Notation,
    /// Rules in source order; a rule defined twice is here twice.
    pub rules: Vec<Rule>,
    /// The in-text `title` if non-empty, else the front-matter `title`; never drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The `accTitle` text.
    pub acc_title: String,
    /// The `accDescr` text.
    pub acc_descr: String,
    /// Whether the source has an `accTitle` or `accDescr` statement (empty ones too).
    #[serde(skip)]
    pub has_acc: bool,
}
