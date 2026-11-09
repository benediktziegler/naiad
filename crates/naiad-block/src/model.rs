// Ported from mermaid 12.3.0, `src/diagrams/block/blockTypes.ts` and the state of
// `src/diagrams/block/blockDB.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The parse model: v12's block DB.
//!
//! v12 keeps blocks as JavaScript objects that both the DB (a `Map` from id to block) and the
//! block tree point at, and a few statements make the two disagree (a `class` statement can
//! replace a block in the DB that the tree still holds). The model keeps every object in an
//! arena ([`BlockModel::objects`]) and the DB and the tree as indices into it.

use std::collections::HashMap;

/// One block: a node, a composite (`block … end`), or a space.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Block {
    /// The id (`id-<n>` for blocks v12 names itself).
    pub id: String,
    /// v12's type: `na`, `square`, `round`, `circle`, `diamond`, `composite`, `space`, ….
    pub ty: String,
    /// The label, sanitized as v12 sanitizes it.
    pub label: Option<String>,
    /// How many columns the block spans (`:n`).
    pub width_in_columns: Option<f64>,
    /// A space's width (`space:n`).
    pub width: Option<f64>,
    /// A composite's `columns`.
    pub columns: Option<f64>,
    /// A block arrow's directions.
    pub directions: Option<Vec<String>>,
    /// Inline styles (`style`).
    pub styles: Option<Vec<String>>,
    /// Classes (`class`).
    pub classes: Option<Vec<String>>,
    /// A composite's colour slot.
    pub color_index: Option<usize>,
    /// The blocks inside (indices into [`BlockModel::objects`]), in the tree.
    pub children: Vec<usize>,
}

/// An edge between two blocks.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Edge {
    /// `<n>-<start>-<end>`.
    pub id: String,
    /// The start block's id.
    pub start: String,
    /// The end block's id.
    pub end: String,
    /// The label (empty without one).
    pub label: String,
    /// `arrow_open`, `arrow_point`, `arrow_circle` or `arrow_cross`.
    pub arrow_type_start: String,
    /// `arrow_point`, `arrow_circle`, `arrow_cross` or empty.
    pub arrow_type_end: String,
    /// `normal` or `thick`.
    pub thickness: String,
    /// `solid` or `dotted`.
    pub pattern: String,
}

/// A class (`classDef`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Class {
    /// Its name.
    pub id: String,
    /// Its declarations.
    pub styles: Vec<String>,
    /// The declarations it gives text (`color` as `fill`).
    pub text_styles: Vec<String>,
}

/// A parsed block diagram.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BlockModel {
    /// Every block object; the root (`root`, a composite) is the first.
    pub objects: Vec<Block>,
    /// The DB: ids in the order the DB keeps them, each with its object.
    pub db: Vec<(String, usize)>,
    /// Where each id is in [`BlockModel::db`].
    pub index: HashMap<String, usize>,
    /// The edges, in order.
    pub edges: Vec<Edge>,
    /// The classes, in the order they were defined.
    pub classes: Vec<Class>,
}

impl BlockModel {
    /// The root block.
    pub const ROOT: usize = 0;

    /// The block the DB holds for `id` (v12's `getBlock`).
    pub fn get(&self, id: &str) -> Option<usize> {
        self.index.get(id).map(|&i| self.db[i].1)
    }

    /// `blockDatabase.set(id, object)`: a new id goes last, a known one keeps its place.
    pub fn set(&mut self, id: &str, object: usize) {
        match self.index.get(id) {
            Some(&i) => self.db[i].1 = object,
            None => {
                self.index.insert(id.to_owned(), self.db.len());
                self.db.push((id.to_owned(), object));
            }
        }
    }

    /// The class named `id`.
    pub fn class(&self, id: &str) -> Option<&Class> {
        self.classes.iter().find(|c| c.id == id)
    }
}
