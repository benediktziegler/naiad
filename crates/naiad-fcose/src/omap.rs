// Emulates the JavaScript `Map` that cose-base 2.2.0 and cytoscape-fcose 2.2.0 key by node id
// (insertion order decides the iteration order the ported code depends on).
// cytoscape-fcose and cose-base: Copyright (c) 2018 - present, iVis-at-Bilkent. MIT License
// (see THIRD_PARTY_NOTICES).

//! A JavaScript `Map` keyed by strings: insertion ordered, `set` keeps a key's position.

use std::collections::HashMap;

/// An insertion-ordered map from strings.
#[derive(Debug, Clone)]
pub struct OMap<V> {
    entries: Vec<(String, V)>,
    index: HashMap<String, usize>,
}

impl<V> Default for OMap<V> {
    fn default() -> Self {
        OMap {
            entries: Vec::new(),
            index: HashMap::new(),
        }
    }
}

impl<V> OMap<V> {
    /// `map.set(k, v)`.
    pub fn set(&mut self, k: &str, v: V) {
        match self.index.get(k) {
            Some(&i) => self.entries[i].1 = v,
            None => {
                self.index.insert(k.to_owned(), self.entries.len());
                self.entries.push((k.to_owned(), v));
            }
        }
    }

    /// `map.get(k)`.
    pub fn get(&self, k: &str) -> Option<&V> {
        self.index.get(k).map(|&i| &self.entries[i].1)
    }

    /// `map.get(k)`, to change.
    pub fn get_mut(&mut self, k: &str) -> Option<&mut V> {
        self.index.get(k).map(|&i| &mut self.entries[i].1)
    }

    /// `map.has(k)`.
    pub fn has(&self, k: &str) -> bool {
        self.index.contains_key(k)
    }

    /// `map.size`.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// The entries in order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &V)> {
        self.entries.iter().map(|(k, v)| (k.as_str(), v))
    }

    /// The keys in order.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|(k, _)| k.as_str())
    }
}

/// A JavaScript `Set` of strings: insertion ordered.
#[derive(Debug, Clone, Default)]
pub struct OSet(OMap<()>);

impl OSet {
    /// `set.add(k)`.
    pub fn add(&mut self, k: &str) {
        if !self.0.has(k) {
            self.0.set(k, ());
        }
    }

    /// `set.has(k)`.
    pub fn has(&self, k: &str) -> bool {
        self.0.has(k)
    }

    /// `set.size`.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// The members in order.
    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.0.keys()
    }

    /// The first member.
    pub fn first(&self) -> Option<&str> {
        self.0.keys().next()
    }
}
