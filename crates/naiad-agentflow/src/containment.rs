// Ported from @mermaid-js/diagram-agentflow 13.0.0-alpha.1, `src/parser/containment.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! v12's flow containment, in linear time: what each collapsed flow hides, each id's parent
//! flow, and where a cycle the nesting would close is reported.

use std::collections::{HashMap, HashSet};

use crate::model::Flow;

/// A flow opening: where, and its AST id.
#[derive(Debug, Clone)]
pub struct Opening {
    pub at: (usize, usize),
    pub ast: String,
}

#[derive(Debug, Clone)]
struct Listed {
    container: String,
    nested: Option<Opening>,
}

/// Where each flow is opened and lists its members, for `CONTAINMENT_VIOLATION`.
#[derive(Debug, Default)]
pub struct FlowOpenings {
    first: HashMap<String, Opening>,
    latest: HashMap<String, Opening>,
    listed: HashMap<String, Listed>,
}

impl FlowOpenings {
    /// At its `end`: the opening `opening` of flow `id` lists `members`.
    pub fn closed(&mut self, id: &str, opening: Opening, members: &[String]) {
        for n in members {
            let nested = self
                .latest
                .get(n)
                .filter(|inner| inner.at.0 > opening.at.0)
                .cloned();
            self.listed.insert(
                n.clone(),
                Listed {
                    container: opening.ast.clone(),
                    nested,
                },
            );
        }
        self.latest.insert(id.to_owned(), opening.clone());
        self.first.entry(id.to_owned()).or_insert(opening);
    }

    /// Where the refused nesting of `id` in `container` is reported, and what it names.
    pub fn cycle(&self, container: &str, id: &str) -> ((usize, usize), Vec<String>) {
        let m = self.listed.get(id);
        let inner = m
            .and_then(|m| m.nested.as_ref())
            .or_else(|| self.first.get(id));
        let outer = m
            .map(|m| m.container.clone())
            .or_else(|| self.first.get(container).map(|o| o.ast.clone()));
        let mut ast = Vec::new();
        if let Some(i) = inner {
            ast.push(i.ast.clone());
        }
        if let Some(o) = outer {
            ast.push(o);
        }
        (inner.map_or((0, 0), |i| i.at), ast)
    }
}

fn root_of(links: &mut HashMap<String, String>, id: &str) -> String {
    let mut r = id.to_owned();
    let mut guard = 0usize;
    while let Some(next) = links.get(&r) {
        r = next.clone();
        guard += 1;
        if guard > links.len() + 1 {
            break;
        }
    }
    let mut x = id.to_owned();
    while x != r {
        let Some(next) = links.get(&x).cloned() else {
            break;
        };
        links.insert(x, r.clone());
        x = next;
    }
    r
}

/// What collapsed flows hide: the outermost collapsed flow of an id, if any.
pub struct Collapsed {
    hidden: HashMap<String, String>,
    redirect: std::cell::RefCell<HashMap<String, String>>,
}

impl Collapsed {
    /// The outermost collapsed flow that hides `id`.
    pub fn hidden_by(&self, id: &str) -> Option<String> {
        let h = self.hidden.get(id)?;
        Some(root_of(&mut self.redirect.borrow_mut(), h))
    }
}

/// v12's `collectDescendants`.
pub fn collapsed_into(flows: &[Flow], flow_at: &HashMap<String, usize>) -> Collapsed {
    let mut hidden: HashMap<String, String> = HashMap::new();
    let mut roots: HashSet<String> = HashSet::new();
    let mut redirect: HashMap<String, String> = HashMap::new();
    for flow in flows {
        if !flow.collapsed || hidden.contains_key(&flow.id) {
            continue;
        }
        let root = flow.id.clone();
        roots.insert(root.clone());
        let mut seen: HashSet<String> = HashSet::new();
        let mut stack = vec![root.clone()];
        while let Some(at) = stack.pop() {
            if !seen.insert(at.clone()) {
                continue;
            }
            if at != root && roots.contains(&at) {
                redirect.insert(at, root.clone());
                continue;
            }
            let Some(&fi) = flow_at.get(&at) else {
                continue;
            };
            for child in flows[fi].nodes.iter().rev() {
                if *child == root || seen.contains(child) {
                    continue;
                }
                hidden.insert(child.clone(), root.clone());
                stack.push(child.clone());
            }
        }
    }
    Collapsed {
        hidden,
        redirect: std::cell::RefCell::new(redirect),
    }
}

/// v12's parent assignment; `on_cycle(flow, id)` for each refused nesting.
pub fn containment(
    flows: &[Flow],
    into: &Collapsed,
    mut on_cycle: impl FnMut(&str, &str),
) -> HashMap<String, String> {
    let mut parent: HashMap<String, String> = HashMap::new();
    let mut up: HashMap<String, String> = HashMap::new();
    for flow in flows.iter().rev() {
        if into.hidden_by(&flow.id).is_some() {
            continue;
        }
        for id in &flow.nodes {
            let top = root_of(&mut up, &flow.id);
            if top == *id {
                on_cycle(&flow.id, id);
                continue;
            }
            parent.insert(id.clone(), flow.id.clone());
            up.insert(id.clone(), top);
        }
    }
    parent
}
