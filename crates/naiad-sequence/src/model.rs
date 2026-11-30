// Ported from @mermaid-js/diagram-sequence 13.0.0-alpha.2, `src/model.ts` and
// `src/parser/builder.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The sequence model: participants in first-mention order and one ordered statement list in
//! which fragments and `rect` blocks nest their own statements. The builder fills it as v12's
//! `SequenceDB` did, with its checks.

use std::collections::{HashMap, HashSet};

use naiad_core::Severity;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::normalise::{BoxData, MenuData, Message};

/// v12's participant types, in its order.
pub const PARTICIPANT_KINDS: [&str; 8] = [
    "participant",
    "actor",
    "boundary",
    "control",
    "entity",
    "database",
    "collections",
    "queue",
];

/// A participant (column).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Participant {
    /// The id messages name it by.
    pub id: String,
    /// `p:<id>`.
    pub ast: String,
    /// The description: the alias when one was given, else the id.
    pub label: String,
    /// One of [`PARTICIPANT_KINDS`].
    pub kind: String,
    /// `wrap:`/`nowrap:` written before the description.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wrap: Option<bool>,
    /// Index into [`SequenceModel::boxes`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r#box: Option<usize>,
    /// The `create` statement that introduced it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub create_ast: Option<String>,
    /// The message that creates it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_by: Option<String>,
    /// The `destroy` statement that ends it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destroy_ast: Option<String>,
    /// The message that destroys it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destroyed_by: Option<String>,
    /// Menu links (`link`/`links`), by label.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub links: Option<Map<String, Value>>,
    /// Properties set with `properties`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub properties: Option<Map<String, Value>>,
}

/// A `box … end` group.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SeqBox {
    /// `box:<ordinal>`.
    pub ast: String,
    /// The title.
    pub label: String,
    /// The colour as written; `None` is transparent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// `wrap:`/`nowrap:` written before the title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wrap: Option<bool>,
    /// Member ids in declaration order.
    pub participants: Vec<String>,
}

/// A message.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MessageStmt {
    /// `m:<from>><to>#<k>`.
    pub ast: String,
    /// The sender id.
    pub from: String,
    /// The receiver id.
    pub to: String,
    /// The label.
    pub text: String,
    /// `wrap:`/`nowrap:` written before the label.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wrap: Option<bool>,
    /// v12's line type, lower-cased (`solid`, `dotted_open`, …).
    pub arrow: &'static str,
    /// `activate` (the `+` shorthand) or `deactivate` (`-`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activation: Option<&'static str>,
    /// `to`, `from` or `both`: the central connection `()`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub central: Option<&'static str>,
}

/// A note.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NoteStmt {
    /// `note:<k>`.
    pub ast: String,
    /// `left`, `right` or `over`.
    pub placement: &'static str,
    /// The one or two participants it is placed against.
    pub participants: Vec<String>,
    /// The text.
    pub text: String,
    /// `wrap:`/`nowrap:` written before the text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wrap: Option<bool>,
}

/// One section of a fragment.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Section {
    /// The section statement (`else`, `and`, `option`); `None` for the first.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ast: Option<String>,
    /// The condition or title.
    pub label: String,
    /// `wrap:`/`nowrap:` written before the label.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wrap: Option<bool>,
    /// The statements inside.
    pub statements: Vec<Statement>,
}

/// A statement.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Statement {
    /// A message between two participants.
    Message(MessageStmt),
    /// A note.
    Note(NoteStmt),
    /// `activate` or `deactivate`.
    Activation {
        /// The statement id.
        ast: String,
        /// The participant id.
        participant: String,
        /// `true` for `activate`.
        active: bool,
    },
    /// `loop`, `alt`, `opt`, `par`, `critical`, `break` and the like.
    Fragment {
        /// The statement id.
        ast: String,
        /// The keyword.
        fragment: &'static str,
        /// The sections, the first being the opening one.
        sections: Vec<Section>,
    },
    /// A `rect` background.
    Rect {
        /// The statement id.
        ast: String,
        /// The colour as written.
        color: String,
        /// The statements inside.
        statements: Vec<Statement>,
    },
    /// `autonumber`.
    Autonumber {
        /// The statement id.
        ast: String,
        /// The first number.
        #[serde(skip_serializing_if = "Option::is_none")]
        start: Option<f64>,
        /// The increment.
        #[serde(skip_serializing_if = "Option::is_none")]
        step: Option<f64>,
        /// `false` for `autonumber off`.
        visible: bool,
    },
}

/// The result of a sequence parse.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SequenceModel {
    /// First-mention order, which is the column order.
    pub participants: Vec<Participant>,
    /// The `box` groups.
    pub boxes: Vec<SeqBox>,
    /// The statements, in order.
    pub statements: Vec<Statement>,
    /// The `title`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The `accTitle`.
    pub acc_title: String,
    /// The `accDescr`.
    pub acc_descr: String,
    /// Whether the source has an `accTitle` or `accDescr` statement, even an empty one (text
    /// output warns that it drops them).
    #[serde(skip)]
    pub has_acc: bool,
}

/// A diagnostic with a UTF-16 range.
#[derive(Debug, Clone)]
pub struct Diag {
    pub code: String,
    pub message: String,
    pub severity: Severity,
    pub start: usize,
    pub end: usize,
}

/// What a declaration or mention gives the builder.
#[derive(Debug, Clone, Default)]
pub struct Parts {
    pub id: String,
    pub ast: String,
    pub range: (usize, usize),
    pub kind: Option<&'static str>,
    pub description: Option<Message>,
    pub data_type: Option<String>,
    pub data_alias: Option<String>,
}

/// Where a statement goes: a path of indices into nested statement lists.
#[derive(Debug, Clone, Copy)]
enum Slot {
    Section(usize),
    Rect,
}

/// Fills a [`SequenceModel`] as v12's `SequenceDB` did.
#[derive(Default)]
pub struct Builder {
    pub diags: Vec<Diag>,
    order: Vec<String>,
    participants: HashMap<String, Participant>,
    boxes: Vec<SeqBox>,
    root: Vec<Statement>,
    /// The open blocks, outermost first: the index of the block in its parent list and where
    /// its statements go.
    open: Vec<(usize, Slot)>,
    /// The most blocks [`open`](Self::open) holds; deeper blocks are counted in `overflow`
    /// and their statements go to the innermost open block. The parser has reported
    /// `DEPTH_LIMIT` by then, so the model is not drawn; the cap keeps finding the current
    /// list ([`list`](Self::list)) bounded, so deep nesting fails in linear time.
    max_open: usize,
    overflow: usize,
    /// The most participants and messages (`NODE_LIMIT`, `EDGE_LIMIT`), and the messages so far.
    max_nodes: usize,
    max_edges: usize,
    messages: usize,
    current_box: Option<usize>,
    last_created: Option<(String, (usize, usize))>,
    last_destroyed: Option<(String, (usize, usize))>,
    gone: HashSet<String>,
    active: HashMap<String, usize>,
    pending_destroy_ast: HashMap<String, String>,
    pub title: Option<String>,
    pub acc_title: String,
    pub acc_descr: String,
    pub has_acc: bool,
}

impl Builder {
    /// A builder that holds at most `max_open` open blocks and reports more than `max_nodes`
    /// participants or `max_edges` messages.
    pub fn with_caps(max_open: usize, max_nodes: usize, max_edges: usize) -> Self {
        Self {
            max_open,
            max_nodes,
            max_edges,
            ..Self::default()
        }
    }

    /// Upstream's `checkLimit`: an error at the first item over the cap.
    fn check_limit(&mut self, nodes: bool, count: usize, at: (usize, usize)) {
        let (cap, code, what) = if nodes {
            (self.max_nodes, "NODE_LIMIT", "participants")
        } else {
            (self.max_edges, "EDGE_LIMIT", "messages")
        };
        if count > cap && count - 1 <= cap {
            self.error(
                code,
                format!(
                    "The diagram has more than {cap} {what}, the limit. The limit is set by the page or app that renders the diagram."
                ),
                at,
            );
        }
    }

    pub fn error(&mut self, code: &str, message: String, at: (usize, usize)) {
        self.diag(code, message, Severity::Error, at);
    }

    pub fn warn(&mut self, code: &str, message: String, at: (usize, usize)) {
        self.diag(code, message, Severity::Warning, at);
    }

    fn diag(&mut self, code: &str, message: String, severity: Severity, at: (usize, usize)) {
        self.diags.push(Diag {
            code: code.into(),
            message,
            severity,
            start: at.0,
            end: at.1,
        });
    }

    fn list(&mut self) -> &mut Vec<Statement> {
        let mut list = &mut self.root;
        for &(i, slot) in &self.open {
            list = match (&mut list[i], slot) {
                (Statement::Fragment { sections, .. }, Slot::Section(s)) => {
                    &mut sections[s].statements
                }
                (Statement::Rect { statements, .. }, Slot::Rect) => statements,
                _ => unreachable!("an open block is a fragment or a rect"),
            };
        }
        list
    }

    // ---- participants (v12 addActor) -------------------------------------------------------

    /// A mention in a message, note or menu statement: adds the participant if it is new.
    pub fn mention(&mut self, id: &str, ast: &str, range: (usize, usize)) {
        self.add(Parts {
            id: id.into(),
            ast: ast.into(),
            range,
            ..Parts::default()
        });
    }

    /// `participant …`, `actor …`.
    pub fn declare(&mut self, parts: Parts) {
        self.add(parts);
    }

    /// `create participant …`: the id must be new, and the next message must go to it.
    pub fn create(&mut self, parts: Parts) {
        if self.participants.contains_key(&parts.id) {
            self.error(
                "SEQUENCE_CREATE_EXISTING",
                format!(
                    "`{}` already exists, so it cannot be created here: give the created participant another id and use `as` for its label.",
                    parts.id
                ),
                parts.range,
            );
        }
        self.last_created = Some((parts.id.clone(), parts.range));
        let (id, ast) = (parts.id.clone(), parts.ast.clone());
        self.add(parts);
        if let Some(p) = self.participants.get_mut(&id) {
            p.create_ast = Some(ast);
        }
    }

    /// `destroy A`: the next message must come from or go to it.
    pub fn destroy(&mut self, id: &str, ast: &str, range: (usize, usize)) {
        self.last_destroyed = Some((id.into(), range));
        if let Some(p) = self.participants.get_mut(id) {
            p.destroy_ast = Some(ast.into());
        } else {
            self.pending_destroy_ast.insert(id.into(), ast.into());
        }
    }

    fn description(parts: &Parts) -> Option<Message> {
        let d = parts.description.clone();
        let Some(alias) = &parts.data_alias else {
            return d;
        };
        if d.as_ref().is_some_and(|d| d.text != parts.id) {
            return d;
        }
        Some(Message {
            text: alias.clone(),
            wrap: d.and_then(|d| d.wrap),
        })
    }

    fn box_of(&mut self, old: Option<Option<usize>>, parts: &Parts) -> Option<usize> {
        let current = self.current_box;
        let Some(old_box) = old else {
            return current;
        };
        if let (Some(b), Some(ob)) = (current, old_box)
            && ob != b
        {
            let label = self
                .boxes
                .get(ob)
                .map(|b| b.label.clone())
                .unwrap_or_default();
            self.error(
                "SEQUENCE_BOX_CONFLICT",
                format!(
                    "`{}` is already in the box `{label}`: a participant can be in one box only.",
                    parts.id
                ),
                parts.range,
            );
        }
        old_box.or(current)
    }

    fn add(&mut self, parts: Parts) {
        let id = parts.id.clone();
        let kind: Option<String> = parts
            .data_type
            .clone()
            .or_else(|| parts.kind.map(str::to_owned));
        let mut description = Self::description(&parts);
        let old = self.participants.get(&id).map(|p| p.r#box);
        let box_index = self.box_of(old, &parts);
        if old.is_some() {
            if let Some(p) = self.participants.get_mut(&id) {
                p.r#box = box_index;
            }
            if description.is_none() {
                return;
            }
        }
        if kind.is_none() {
            description = None;
        }
        let existed = old.is_some();
        let p = self
            .participants
            .entry(id.clone())
            .or_insert_with(|| Participant {
                id: id.clone(),
                ast: parts.ast.clone(),
                label: id.clone(),
                kind: "participant".into(),
                wrap: None,
                r#box: None,
                create_ast: None,
                created_by: None,
                destroy_ast: None,
                destroyed_by: None,
                links: None,
                properties: None,
            });
        p.links = None;
        p.properties = None;
        p.label = description
            .as_ref()
            .map_or_else(|| id.clone(), |d| d.text.clone());
        p.kind = kind.unwrap_or_else(|| "participant".into());
        p.wrap = description.and_then(|d| d.wrap);
        p.r#box = box_index;
        if !existed {
            if let Some(d) = self.pending_destroy_ast.get(&id) {
                p.destroy_ast = Some(d.clone());
            }
            self.order.push(id.clone());
            let size = self.order.len();
            self.check_limit(true, size, parts.range);
        }
        if let Some(b) = self.current_box {
            self.boxes[b].participants.push(id);
        }
    }

    /// Merges actor menu data into `id` (v12 `insertLinks`/`insertProperties`).
    pub fn menu(&mut self, id: &str, data: &MenuData) {
        let Some(p) = self.participants.get_mut(id) else {
            return;
        };
        if let Some(l) = &data.links {
            let m = p.links.get_or_insert_with(Map::new);
            for (k, v) in l {
                m.insert(k.clone(), v.clone());
            }
        }
        if let Some(l) = &data.properties {
            let m = p.properties.get_or_insert_with(Map::new);
            for (k, v) in l {
                m.insert(k.clone(), v.clone());
            }
        }
    }

    // ---- boxes ------------------------------------------------------------------------------

    pub fn open_box(&mut self, ast: String, data: &BoxData) {
        self.boxes.push(SeqBox {
            ast,
            label: data.text.clone().unwrap_or_default(),
            color: (data.color != "transparent").then(|| data.color.clone()),
            wrap: data.wrap,
            participants: Vec::new(),
        });
        self.current_box = Some(self.boxes.len() - 1);
    }

    pub fn close_box(&mut self) {
        self.current_box = None;
    }

    // ---- statements -------------------------------------------------------------------------

    /// A message (v12 `addMessage`, with its create/destroy checks).
    pub fn message(&mut self, m: MessageStmt, range: (usize, usize)) {
        let mut ends = None;
        if let Some((created, at)) = self.last_created.take() {
            if m.to == created {
                if let Some(p) = self.participants.get_mut(&created) {
                    p.created_by = Some(m.ast.clone());
                }
            } else {
                self.error(
                    "SEQUENCE_CREATE_MESSAGE",
                    format!("`{created}` is created here, so the next message must go to it."),
                    at,
                );
            }
        } else if let Some((destroyed, at)) = self.last_destroyed.take() {
            if m.to == destroyed || m.from == destroyed {
                if let Some(p) = self.participants.get_mut(&destroyed) {
                    p.destroyed_by = Some(m.ast.clone());
                }
                ends = Some(destroyed);
            } else {
                self.error(
                    "SEQUENCE_DESTROY_MESSAGE",
                    format!(
                        "`{destroyed}` is destroyed here, so the next message must come from it or go to it."
                    ),
                    at,
                );
            }
        }
        if self.gone.contains(&m.from) || self.gone.contains(&m.to) {
            let id = if self.gone.contains(&m.from) {
                &m.from
            } else {
                &m.to
            };
            let message = format!(
                "`{id}` was destroyed by an earlier message: this message is drawn below its end."
            );
            self.warn("SEQUENCE_AFTER_DESTROY", message, range);
        }
        if let Some(e) = ends {
            self.gone.insert(e);
        }
        self.list().push(Statement::Message(m));
        self.messages += 1;
        self.check_limit(false, self.messages, range);
    }

    /// An activation on `id` (`activate`, `+`).
    pub fn activate(&mut self, id: &str) {
        *self.active.entry(id.into()).or_default() += 1;
    }

    /// A deactivation (`deactivate`, `-`): an error when `id` has no open activation.
    pub fn deactivate(&mut self, id: &str, range: (usize, usize)) -> bool {
        let n = self.active.get(id).copied().unwrap_or(0);
        if n < 1 {
            self.error(
                "SEQUENCE_INACTIVE",
                format!(
                    "`{id}` is not active here, so it cannot be deactivated: activate it first, with `activate {id}` or a `+` message."
                ),
                range,
            );
            return false;
        }
        self.active.insert(id.into(), n - 1);
        true
    }

    pub fn statement(&mut self, s: Statement) {
        self.list().push(s);
    }

    // ---- blocks -----------------------------------------------------------------------------

    /// Opens a fragment; its first section is filled until [`Self::section`] or
    /// [`Self::close`].
    pub fn open_fragment(&mut self, ast: String, fragment: &'static str, label: Message) {
        if self.open.len() >= self.max_open {
            self.overflow += 1;
            return;
        }
        let first = Section {
            ast: None,
            label: label.text,
            wrap: label.wrap,
            statements: Vec::new(),
        };
        let list = self.list();
        list.push(Statement::Fragment {
            ast,
            fragment,
            sections: vec![first],
        });
        let i = list.len() - 1;
        self.open.push((i, Slot::Section(0)));
    }

    /// An `else`/`and`/`option` line of the innermost open fragment.
    pub fn section(&mut self, ast: String, label: Message) {
        if self.overflow > 0 {
            return;
        }
        let Some((i, _)) = self.open.pop() else {
            return;
        };
        let list = self.list();
        let Statement::Fragment { sections, .. } = &mut list[i] else {
            unreachable!("sections divide fragments")
        };
        sections.push(Section {
            ast: Some(ast),
            label: label.text,
            wrap: label.wrap,
            statements: Vec::new(),
        });
        let s = sections.len() - 1;
        self.open.push((i, Slot::Section(s)));
    }

    pub fn open_rect(&mut self, ast: String, color: String) {
        if self.open.len() >= self.max_open {
            self.overflow += 1;
            return;
        }
        let list = self.list();
        list.push(Statement::Rect {
            ast,
            color,
            statements: Vec::new(),
        });
        let i = list.len() - 1;
        self.open.push((i, Slot::Rect));
    }

    /// Closes the innermost fragment or rect.
    pub fn close(&mut self) {
        if self.overflow > 0 {
            self.overflow -= 1;
            return;
        }
        self.open.pop();
    }

    pub fn model(mut self) -> (SequenceModel, Vec<Diag>) {
        let participants = self
            .order
            .iter()
            .filter_map(|id| self.participants.remove(id))
            .collect();
        (
            SequenceModel {
                participants,
                boxes: self.boxes,
                statements: self.root,
                title: self.title,
                acc_title: self.acc_title,
                acc_descr: self.acc_descr,
                has_acc: self.has_acc,
            },
            self.diags,
        )
    }
}
