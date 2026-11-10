// Ported from mermaid 12.3.0, `src/diagrams/railroad/railroadTypes.ts` and `railroadDb.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The railroad diagram model: rules, each a name and an expression tree.

use serde::Serialize;

use crate::lexer::Dialect;

/// An expression, as v12's `ASTNode`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Expr {
    /// A terminal (a rounded box).
    Terminal {
        /// Its text.
        value: String,
    },
    /// A non-terminal (a box).
    #[serde(rename = "nonterminal")]
    NonTerminal {
        /// The rule it names.
        name: String,
    },
    /// Elements one after the other.
    Sequence {
        /// The elements.
        elements: Vec<Expr>,
    },
    /// Alternatives stacked, one of which is taken.
    Choice {
        /// The alternatives.
        alternatives: Vec<Expr>,
    },
    /// An element that may be skipped.
    Optional {
        /// The element.
        element: Box<Expr>,
    },
    /// An element repeated. Only `min == 0` changes the drawing (a bypass).
    Repetition {
        /// The element.
        element: Box<Expr>,
        /// The fewest repetitions.
        min: f64,
        /// The most, `None` for no limit.
        max: Option<f64>,
    },
    /// A special sequence (a dashed box), drawn as `? text ?`.
    Special {
        /// Its text.
        text: String,
    },
}

/// A rule: `name = definition`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Rule {
    /// The rule's name.
    pub name: String,
    /// What it expands to.
    pub definition: Expr,
}

/// A parsed railroad diagram.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RailroadModel {
    /// The dialect it was written in.
    #[serde(skip)]
    pub dialect: Dialect,
    /// The title (not drawn, as in v12).
    pub title: String,
    /// The accessible title.
    pub acc_title: String,
    /// The accessible description.
    pub acc_descr: String,
    /// The rules, in source order (a name defined twice is drawn twice).
    pub rules: Vec<Rule>,
}
