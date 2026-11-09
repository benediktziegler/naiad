// Ported from mermaid 12.3.0, `src/diagrams/cynefin/cynefinDb.ts` and `types.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The parse model of a cynefin diagram.

/// One of the five Cynefin domains.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DomainName {
    /// `complex`: top left.
    Complex,
    /// `complicated`: top right.
    Complicated,
    /// `clear`: bottom right.
    Clear,
    /// `chaotic`: bottom left.
    Chaotic,
    /// `confusion`: the ellipse in the middle.
    Confusion,
}

impl DomainName {
    /// The domains in the order v12 draws their items.
    pub const DRAW_ORDER: [DomainName; 5] = [
        DomainName::Complex,
        DomainName::Complicated,
        DomainName::Chaotic,
        DomainName::Clear,
        DomainName::Confusion,
    ];

    /// The name as written in the source.
    pub fn as_str(self) -> &'static str {
        match self {
            DomainName::Complex => "complex",
            DomainName::Complicated => "complicated",
            DomainName::Clear => "clear",
            DomainName::Chaotic => "chaotic",
            DomainName::Confusion => "confusion",
        }
    }

    /// The domain a `DOMAIN_NAME` token names.
    pub fn parse(s: &str) -> Option<DomainName> {
        Some(match s {
            "complex" => DomainName::Complex,
            "complicated" => DomainName::Complicated,
            "clear" => DomainName::Clear,
            "chaotic" => DomainName::Chaotic,
            "confusion" => DomainName::Confusion,
            _ => return None,
        })
    }
}

/// A domain block: the domain and the labels of its items.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Domain {
    /// The domain.
    pub name: DomainName,
    /// The items' labels, in order.
    pub items: Vec<String>,
}

/// A transition between two different domains.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transition {
    /// Where it starts.
    pub from: DomainName,
    /// Where it ends.
    pub to: DomainName,
    /// Its label, if it has a non-empty one.
    pub label: Option<String>,
}

/// A cynefin diagram, as v12's DB holds it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CynefinModel {
    /// The title (`title`, or the front matter's).
    pub title: String,
    /// The accessible title.
    pub acc_title: String,
    /// The accessible description.
    pub acc_descr: String,
    /// The domains, in the order the DB's map keeps them: a domain written again replaces
    /// its items and keeps its place.
    pub domains: Vec<Domain>,
    /// The transitions, without self-loops (v12 drops them with a warning).
    pub transitions: Vec<Transition>,
}

impl CynefinModel {
    /// The domain block of `name`, if the source has one.
    pub fn domain(&self, name: DomainName) -> Option<&Domain> {
        self.domains.iter().find(|d| d.name == name)
    }
}
