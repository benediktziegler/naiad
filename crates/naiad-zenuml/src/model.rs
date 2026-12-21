// Ported from @mermaid-js/diagram-zenuml 13.0.0, `src/model.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The ZenUML model: participants, groups and the statements that draw messages, fragments,
//! references and dividers. Each statement carries the AST id that upstream gives it; the
//! renderer writes those ids as `data-id` and `data-ast`.

/// Synthetic caller id used as `from` on top-level implicit-caller messages when the diagram
/// declares no explicit `@Starter` (`IMPLICIT_STARTER`). It is never a participant.
pub const IMPLICIT_STARTER: &str = "_STARTER_";

/// The built-in participant shapes recognized from `@Annotator` declarations
/// (`ZENUML_PARTICIPANT_KINDS`), with `participant` as the default.
pub const PARTICIPANT_KINDS: [&str; 10] = [
    "participant",
    "actor",
    "boundary",
    "control",
    "entity",
    "database",
    "collections",
    "queue",
    "starter",
    "cloud",
];

/// A participant, as declared or first mentioned.
#[derive(Debug, Clone, PartialEq)]
pub struct Participant {
    /// Its name.
    pub id: String,
    /// The label drawn (its alias, else its name).
    pub label: String,
    /// The shape: one of [`PARTICIPANT_KINDS`].
    pub kind: &'static str,
    /// Set when upstream's last kind-setting annotator is an inherited property name
    /// (`@constructor`, `@__proto__`): upstream's kind is then not a shape and its render throws
    /// `INTERNAL`. `kind` reads `participant` for these.
    pub inherited_kind: bool,
    /// The raw annotator name as written without `@`, such as `Actor` or `EC2`.
    pub annotator: Option<String>,
    /// The stereotype text, without `<<` and `>>`.
    pub stereotype: Option<String>,
    /// The colour as written, such as `#E0F7FA`.
    pub color: Option<String>,
    /// The `[shortcode]` written before its name (without the brackets); the first one wins.
    pub emoji: Option<String>,
    /// The explicit width, when written and in range.
    pub width: Option<f64>,
    /// The enclosing group's id.
    pub group_id: Option<String>,
    /// Whether it is the diagram starter (`@Starter`).
    pub is_starter: Option<bool>,
    /// Whether it was declared (false when only mentioned by a message or `ref`).
    pub explicit: bool,
    /// The AST id of the `new` message that created it.
    pub created_by: Option<String>,
    /// Its AST id: `p:<name>` for its first mention, `@<n>` after.
    pub ast: String,
}

/// A group of participants (`group Name { … }`).
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    /// The group's id, `g:<ordinal>`.
    pub id: String,
    /// Its label, the words of its header joined by spaces.
    pub label: Option<String>,
    /// Its colour as written.
    pub color: Option<String>,
    /// The participants declared inside it.
    pub participants: Vec<String>,
    /// Its AST id (the same as `id`).
    pub ast: String,
}

/// What a call draws: `sync` (`A.method()`) or `create` (`new A()`).
#[derive(Debug, Clone, PartialEq)]
pub enum CallKind {
    /// A synchronous call, with its method name.
    Sync {
        /// The method name.
        method: String,
    },
    /// A creation message.
    Create,
}

/// A synchronous or creation call, with the statements in its block.
#[derive(Debug, Clone, PartialEq)]
pub struct Call {
    /// `sync` or `create`, with the method for a sync call.
    pub kind: CallKind,
    /// Its AST id.
    pub ast: String,
    /// The caller.
    pub from: String,
    /// The callee.
    pub to: String,
    /// The argument text between the parentheses, when written.
    pub args: Option<String>,
    /// The variable the result is assigned to.
    pub assignee: Option<String>,
    /// The type written before the assignee, such as `Order` in `Order o = …`.
    pub assignee_type: Option<String>,
    /// The comment above the statement.
    pub comment: Option<String>,
    /// Whether a `{` block followed it, even an empty one.
    pub has_block: bool,
    /// Whether it is a self call on the explicit `@Starter` written at the top level.
    pub targets_virtual_starter: bool,
    /// The statements in its block.
    pub statements: Vec<Statement>,
}

/// An asynchronous message (`A->B: label`).
#[derive(Debug, Clone, PartialEq)]
pub struct AsyncMessage {
    /// Its AST id.
    pub ast: String,
    /// The sender.
    pub from: String,
    /// The receiver.
    pub to: String,
    /// The label after the colon.
    pub label: String,
    /// The comment above the statement.
    pub comment: Option<String>,
}

/// A return message (`return x`, `@return A->B`, `A-->B`).
#[derive(Debug, Clone, PartialEq)]
pub struct ReturnMessage {
    /// Its AST id.
    pub ast: String,
    /// The sender.
    pub from: String,
    /// The receiver.
    pub to: String,
    /// The label (the returned expression, or the arrow's label).
    pub label: String,
    /// True for an explicit `@return`, `@reply` or `-->` arrow.
    pub explicit_arrow: bool,
    /// The comment above the statement.
    pub comment: Option<String>,
}

/// The fragments: `alt` (if/else), `loop`, `opt`, `par`, `try`, `critical` and `section`.
pub const FRAGMENT_KINDS: [&str; 7] = ["alt", "loop", "opt", "par", "try", "critical", "section"];

/// One section of a fragment: the `if`, `else if`, `else`, `catch`, `finally` or loop body.
#[derive(Debug, Clone, PartialEq)]
pub struct FragmentSection {
    /// The keyword as written: `if`, `else if`, `else`, `while`, `for`, `try`, `catch`, ….
    pub kind: String,
    /// Its label (a condition, a catch parameter), when written.
    pub label: Option<String>,
    /// The statements in its block.
    pub statements: Vec<Statement>,
    /// Its AST id.
    pub ast: String,
}

/// A fragment with its sections.
#[derive(Debug, Clone, PartialEq)]
pub struct Fragment {
    /// Its AST id, `f:<kind>#<n>`.
    pub ast: String,
    /// One of [`FRAGMENT_KINDS`].
    pub fragment: &'static str,
    /// Its label, when written.
    pub label: Option<String>,
    /// The comment above the statement.
    pub comment: Option<String>,
    /// Its sections, in source order.
    pub sections: Vec<FragmentSection>,
}

/// A `ref(A, B) label` statement.
#[derive(Debug, Clone, PartialEq)]
pub struct Reference {
    /// Its AST id, `ref:<n>`.
    pub ast: String,
    /// The participants it spans, in order.
    pub participants: Vec<String>,
    /// Its label.
    pub label: String,
    /// The comment above the statement.
    pub comment: Option<String>,
}

/// A `== label ==` divider.
#[derive(Debug, Clone, PartialEq)]
pub struct Divider {
    /// Its AST id, `div:<n>`.
    pub ast: String,
    /// Its label, without the `==` marks.
    pub label: String,
    /// The comment above the statement.
    pub comment: Option<String>,
}

/// A statement that draws something (or, for a call, its block).
#[derive(Debug, Clone, PartialEq)]
pub enum Statement {
    /// A synchronous or creation call.
    Call(Call),
    /// An asynchronous message.
    Async(AsyncMessage),
    /// A return message.
    Return(ReturnMessage),
    /// A fragment.
    Fragment(Fragment),
    /// A reference.
    Ref(Reference),
    /// A divider.
    Divider(Divider),
}

/// A parsed ZenUML diagram.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ZenumlModel {
    /// The diagram title (`title …`), else the front matter's.
    pub title: Option<String>,
    /// The explicit `@Starter` participant.
    pub starter: Option<String>,
    /// Whether top-level calls use [`IMPLICIT_STARTER`].
    pub has_implicit_starter: bool,
    /// What the ZenUML Core compatibility projection needs to redraw recovered syntax.
    pub core_recovery: Option<CoreRecovery>,
    /// The participants, in order of first appearance.
    pub participants: Vec<Participant>,
    /// The groups, in source order.
    pub groups: Vec<Group>,
    /// The top-level statements.
    pub statements: Vec<Statement>,
    /// `accTitle`, when written.
    pub acc_title: Option<String>,
    /// `accDescr`, when written.
    pub acc_descr: Option<String>,
}

/// A participant alias written after other statements (`A as Alias` once messages exist):
/// ZenUML Core reads it as two self calls instead.
#[derive(Debug, Clone, PartialEq)]
pub struct LateAlias {
    /// The AST id of the top-level statement the alias follows.
    pub after: String,
    /// The participant as it stood before the declaration.
    pub previous: Option<Participant>,
    /// The AST id of the declaration.
    pub ast: String,
    /// The participant's name.
    pub name: String,
    /// The alias.
    pub label: String,
}

/// The recovery data of `coreRecovery`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CoreRecovery {
    /// The late aliases, in source order.
    pub late_aliases: Vec<LateAlias>,
    /// The label ZenUML Core draws for a `new [emoji] Type` message, by message AST id.
    pub creation_labels: Vec<(String, String)>,
}

impl Statement {
    /// Its AST id.
    pub fn ast(&self) -> &str {
        match self {
            Statement::Call(s) => &s.ast,
            Statement::Async(s) => &s.ast,
            Statement::Return(s) => &s.ast,
            Statement::Fragment(s) => &s.ast,
            Statement::Ref(s) => &s.ast,
            Statement::Divider(s) => &s.ast,
        }
    }

    /// The comment above it.
    pub fn comment(&self) -> Option<&str> {
        match self {
            Statement::Call(s) => s.comment.as_deref(),
            Statement::Async(s) => s.comment.as_deref(),
            Statement::Return(s) => s.comment.as_deref(),
            Statement::Fragment(s) => s.comment.as_deref(),
            Statement::Ref(s) => s.comment.as_deref(),
            Statement::Divider(s) => s.comment.as_deref(),
        }
    }

    /// Its sender and receiver, for the statements that have them (`'from' in stmt`).
    pub fn endpoints(&self) -> Option<(&str, &str)> {
        match self {
            Statement::Call(s) => Some((&s.from, &s.to)),
            Statement::Async(s) => Some((&s.from, &s.to)),
            Statement::Return(s) => Some((&s.from, &s.to)),
            _ => None,
        }
    }
}
