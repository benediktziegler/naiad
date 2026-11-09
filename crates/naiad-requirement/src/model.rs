// Ported from mermaid 12.3.0, `src/diagrams/requirement/requirementDb.ts` and `types.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! What the parser reads from a requirement diagram (v12's DB).

/// A requirement box.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Requirement {
    /// Its name (its id in relationships), as written (with v12's entity placeholders).
    pub name: String,
    /// Its kind as shown (`Requirement`, `Functional Requirement`, …).
    pub kind: String,
    /// `id:`.
    pub requirement_id: String,
    /// `text:`.
    pub text: String,
    /// `risk:` as shown (`Low`, `Medium`, `High`), or empty.
    pub risk: String,
    /// `verifyMethod:` as shown (`Analysis`, …), or empty.
    pub verify_method: String,
    /// Inline styles from `style`, `classDef` and `class`.
    pub css_styles: Vec<String>,
    /// Its classes, `default` first.
    pub classes: Vec<String>,
}

/// An element box.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Element {
    /// Its name.
    pub name: String,
    /// `type:`.
    pub kind: String,
    /// `docRef:`.
    pub doc_ref: String,
    /// Inline styles.
    pub css_styles: Vec<String>,
    /// Its classes, `default` first.
    pub classes: Vec<String>,
}

/// A relationship between two boxes, by name.
#[derive(Debug, Clone, PartialEq)]
pub struct Relation {
    /// `contains`, `copies`, `derives`, `satisfies`, `verifies`, `refines` or `traces`.
    pub kind: String,
    /// The source's name.
    pub src: String,
    /// The destination's name.
    pub dst: String,
}

/// A `classDef`.
#[derive(Debug, Clone, PartialEq)]
pub struct Class {
    /// Its name.
    pub id: String,
    /// Its styles.
    pub styles: Vec<String>,
    /// Its styles with `color` in them, `fill` made `bgFill`.
    pub text_styles: Vec<String>,
}

/// A parsed requirement diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct RequirementModel {
    /// The title from the front matter.
    pub title: String,
    /// `accTitle`.
    pub acc_title: String,
    /// `accDescr`.
    pub acc_descr: String,
    /// `TB`, `BT`, `LR` or `RL`.
    pub direction: String,
    /// The requirements, in the order they were first defined.
    pub requirements: Vec<Requirement>,
    /// The elements, in the order they were first defined.
    pub elements: Vec<Element>,
    /// The relationships, in order.
    pub relations: Vec<Relation>,
    /// The classes, in the order they were first defined.
    pub classes: Vec<Class>,
}

impl Default for RequirementModel {
    fn default() -> Self {
        Self {
            title: String::new(),
            acc_title: String::new(),
            acc_descr: String::new(),
            direction: "TB".into(),
            requirements: Vec::new(),
            elements: Vec::new(),
            relations: Vec::new(),
            classes: Vec::new(),
        }
    }
}
