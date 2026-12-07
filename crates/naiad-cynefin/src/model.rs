// Ported from @mermaid-js/diagram-cynefin 13.0.0-beta.5, `src/model.ts` and `src/domains.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The parsed cynefin diagram.

/// One of the five fixed domains.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DomainName {
    /// Probe, sense, respond.
    Complex,
    /// Sense, analyse, respond.
    Complicated,
    /// Sense, categorise, respond.
    Clear,
    /// Act, sense, respond.
    Chaotic,
    /// Disorder, in the middle.
    Confusion,
}

/// The domains in the order of v12's `DOMAIN_NAME` terminal (none is a prefix of another).
pub const DOMAIN_NAMES: [DomainName; 5] = [
    DomainName::Complex,
    DomainName::Complicated,
    DomainName::Clear,
    DomainName::Chaotic,
    DomainName::Confusion,
];

impl DomainName {
    /// The name as written: `complex`, …
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Complex => "complex",
            Self::Complicated => "complicated",
            Self::Clear => "clear",
            Self::Chaotic => "chaotic",
            Self::Confusion => "confusion",
        }
    }

    /// The drawn name: `Complex`, …
    pub fn title(self) -> &'static str {
        match self {
            Self::Complex => "Complex",
            Self::Complicated => "Complicated",
            Self::Clear => "Clear",
            Self::Chaotic => "Chaotic",
            Self::Confusion => "Confusion",
        }
    }

    /// The domain's decision model and practice, drawn under its name.
    pub fn meta(self) -> (&'static str, &'static str) {
        match self {
            Self::Complex => ("Probe → Sense → Respond", "Emergent Practices"),
            Self::Complicated => ("Sense → Analyse → Respond", "Good Practices"),
            Self::Clear => ("Sense → Categorise → Respond", "Best Practices"),
            Self::Chaotic => ("Act → Sense → Respond", "Novel Practices"),
            Self::Confusion => ("", "Disorder"),
        }
    }
}

/// An item of a domain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// The label, unquoted and unescaped.
    pub label: String,
    /// The label is a markdown string, its backticks kept (#1368).
    pub markdown: bool,
    /// Its AST id: `i:complex/Probe`, then `@2`, … for a repeat.
    pub ast: String,
}

/// A domain's last block, with its items.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Domain {
    /// The domain.
    pub name: DomainName,
    /// The AST id of its last block: `d:complex`, `d:complex@2`, …
    pub ast: String,
    /// The last block's items.
    pub items: Vec<Item>,
}

/// A transition between two different domains.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transition {
    /// Where it starts.
    pub from: DomainName,
    /// Where it ends.
    pub to: DomainName,
    /// Its AST id: `t:complex>clear`, then `#2`, … for a parallel repeat.
    pub ast: String,
    /// Its label; an empty one is none.
    pub label: Option<String>,
    /// The label is a markdown string, its backticks kept (#1368).
    pub markdown: bool,
}

/// A parsed cynefin diagram.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CynefinModel {
    /// The declared domains, in the order of each one's first block.
    pub domains: Vec<Domain>,
    /// The transitions, without self-loops.
    pub transitions: Vec<Transition>,
    /// The in-text title if non-empty, else the front matter's.
    pub title: Option<String>,
    /// `accTitle`.
    pub acc_title: String,
    /// `accDescr`.
    pub acc_descr: String,
}
