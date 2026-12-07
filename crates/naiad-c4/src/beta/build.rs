// Ported from @mermaid-js/diagram-c4 13.0.0-beta.5, `src/beta/build.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Builds the c4-beta model from the parse: the last of each statement kind wins, elements in
//! statement order with a parent before its children, duplicate ids and relations to unknown
//! ends reported, and the fields a kind has no place for dropped with one warning each.

use std::collections::HashMap;

use naiad_core::jsnum;
use naiad_core::layout::types::Dir;

use super::model::{BetaElement, BetaRelation, BetaStyle, C4BetaModel};
use super::parser::{Diags, Parsed, Place, Statement};

/// The keys of a `style` entry, and the values the ones with a fixed set take; the rest take a
/// colour.
pub const STYLE_KEYS: [(&str, Option<&[&str]>); 5] = [
    ("fill", None),
    ("stroke", None),
    ("color", None),
    ("line", Some(&["solid", "dashed", "dotted"])),
    ("shape", Some(&["cylinder"])),
];

/// The colour forms a style value may take, for the `C4_COLOR_INVALID` messages.
pub const COLOUR_FORMS: &str = "a colour is a CSS colour name, `currentColor`, `#` and 3, 4, 6 or 8 hex digits, or `rgb(…)`, `rgba(…)`, `hsl(…)` or `hsla(…)`";

/// The words in backticks, joined by commas and `last` before the final one.
fn listed(words: &[&str], last: &str) -> String {
    let quoted: Vec<String> = words.iter().map(|w| format!("`{w}`")).collect();
    match quoted.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., end] => format!("{} {last} {end}", rest.join(", ")),
    }
}

/// What each style key takes: "`fill`, `stroke` and `color` take a colour; …".
fn style_keys_text() -> String {
    let colours: Vec<&str> = STYLE_KEYS
        .iter()
        .filter(|(_, v)| v.is_none())
        .map(|(k, _)| *k)
        .collect();
    let mut parts = vec![format!("{} take a colour", listed(&colours, "and"))];
    for (key, values) in STYLE_KEYS {
        if let Some(values) = values {
            parts.push(format!("`{key}` takes {}", listed(values, "or")));
        }
    }
    parts.join("; ")
}

/// Kinds that have no technology.
fn no_technology(kind: &str) -> bool {
    kind == "person" || kind == "softwareSystem"
}

#[derive(Default)]
struct Dropped {
    technology: Vec<Place>,
    instances: Vec<Place>,
    step: Vec<Place>,
    style: Vec<Place>,
}

/// Builds the model of `parsed`; `line_of` turns an offset into a line number for messages.
pub(super) fn build_model(
    parsed: &Parsed,
    diags: &mut Diags,
    line_of: &dyn Fn(usize) -> usize,
) -> C4BetaModel {
    let mut model = C4BetaModel {
        kind: "context",
        direction: Dir::TB,
        legend: true,
        title: None,
        acc_title: String::new(),
        acc_descr: String::new(),
        elements: Vec::new(),
        relations: Vec::new(),
        styles: Vec::new(),
        warnings: Vec::new(),
    };
    let mut dropped = Dropped::default();
    let mut top = Vec::new();
    let mut relations = Vec::new();
    for s in &parsed.statements {
        match s {
            Statement::Element(e) => top.push(*e),
            Statement::Relation(r) => relations.push(r),
            Statement::Header(kind) => {
                if let Some(k) = kind {
                    model.kind = k;
                }
            }
            Statement::Title(t) => model.title = Some(t.clone()),
            Statement::AccTitle(t) => model.acc_title = t.clone(),
            Statement::AccDescr(t) => model.acc_descr = t.clone(),
            Statement::Direction(d) => model.direction = *d,
            Statement::Legend(on) => model.legend = *on,
            Statement::Style {
                ast,
                start,
                target,
                entries,
            } => {
                let mut kept = Vec::new();
                for e in entries {
                    let ok = STYLE_KEYS.iter().any(|(k, values)| {
                        *k == e.key && values.is_none_or(|v| v.contains(&e.value.as_str()))
                    });
                    if ok {
                        kept.push((e.key.clone(), e.value.clone()));
                    } else {
                        dropped.style.push(Place {
                            range: e.range,
                            what: format!("`{}:{}`", e.key, e.value),
                        });
                    }
                }
                model.styles.push(BetaStyle {
                    target: target.clone(),
                    entries: kept,
                    line: line_of(*start),
                    ast: ast.clone(),
                });
            }
        }
    }
    // The elements in statement order, a parent before its children, on a stack.
    let mut by_id: HashMap<String, usize> = HashMap::new();
    let mut work: Vec<(usize, Option<String>)> = top.iter().rev().map(|&e| (e, None)).collect();
    while let Some((e, parent)) = work.pop() {
        let node = &parsed.elements[e];
        let first = by_id.get(&node.name).copied();
        if let Some(f) = first {
            let first_node = &parsed.elements[f];
            diags.error(
                "C4BETA_DUPLICATE_ID",
                format!(
                    "The id `{}` is declared twice, at line {} and at line {}. Every element needs its own id.",
                    node.name,
                    line_of(first_node.range.0),
                    line_of(node.range.0)
                ),
                node.id_range,
            );
        } else {
            let technology = node.technology.clone().unwrap_or_default();
            if !technology.is_empty() && no_technology(node.kind) {
                dropped.technology.push(Place {
                    range: node.range,
                    what: format!("`{}`", node.name),
                });
            }
            let keeps_instances = node.kind == "deploymentNode";
            if node.instances.is_some() && !keeps_instances {
                dropped.instances.push(Place {
                    range: node.range,
                    what: format!("`{}`", node.name),
                });
            }
            model.elements.push(BetaElement {
                id: node.name.clone(),
                kind: node.kind,
                name: node.label.clone(),
                description: node.description.clone().unwrap_or_default(),
                technology: if no_technology(node.kind) {
                    String::new()
                } else {
                    technology
                },
                instances: if keeps_instances {
                    node.instances.clone()
                } else {
                    None
                },
                markdown: node
                    .markdown
                    .iter()
                    .map(|&f| if f == "label" { "name" } else { f }.to_owned())
                    .collect(),
                tags: node.tags.clone(),
                parent: parent.clone(),
                boundary: !node.children.is_empty() || node.kind == "group" || keeps_instances,
                ast: node.ast.clone(),
            });
            by_id.insert(node.name.clone(), e);
        }
        // A duplicate's children join the element first declared with its id.
        let parent = node.name.clone();
        for &child in node.children.iter().rev() {
            work.push((child, Some(parent.clone())));
        }
    }
    let in_dynamic = model.kind == "dynamic";
    for node in relations {
        let mut missing = false;
        for (id, range) in [(&node.from, node.from_range), (&node.to, node.to_range)] {
            if by_id.contains_key(id) {
                continue;
            }
            missing = true;
            diags.error(
                "C4_UNKNOWN_END",
                format!(
                    "The relation `{} --> {}` names `{id}`, which is no element. Declare it with a statement such as `person {id} \"Name\"`.",
                    node.from, node.to
                ),
                range,
            );
        }
        if missing {
            continue;
        }
        if let Some(step) = node.step
            && !in_dynamic
        {
            dropped.step.push(Place {
                range: node.range,
                what: format!("`{}:`", jsnum::to_string(step)),
            });
        }
        model.relations.push(BetaRelation {
            from: node.from.clone(),
            to: node.to.clone(),
            start: node.start,
            end: node.end,
            description: node.description.clone().unwrap_or_default(),
            technology: node.technology.clone().unwrap_or_default(),
            step: node.step.filter(|_| in_dynamic),
            markdown: node.markdown.iter().map(|&f| f.to_owned()).collect(),
            tags: node.tags.clone(),
            ast: node.ast.clone(),
        });
    }
    let mut warn = |code: &'static str, text: String, places: &[Place]| {
        let Some(first) = places.first() else { return };
        let named: Vec<String> = places
            .iter()
            .map(|p| format!("{} at line {}", p.what, line_of(p.range.0)))
            .collect();
        diags.warning(code, format!("{text}: {}.", named.join(", ")), first.range);
    };
    warn(
        "C4BETA_TECHNOLOGY_DROPPED",
        "A person and a software system have no technology; it is not drawn".into(),
        &dropped.technology,
    );
    warn(
        "C4BETA_INSTANCES_DROPPED",
        "`instances` belongs to a deployment node; it is not drawn".into(),
        &dropped.instances,
    );
    warn(
        "C4BETA_STEP_IGNORED",
        "A step number counts in a `dynamic` diagram; it is not drawn".into(),
        &dropped.step,
    );
    warn(
        "C4BETA_STYLE_IGNORED",
        format!("These style entries are ignored ({})", style_keys_text()),
        &dropped.style,
    );
    warn(
        "C4_COLOR_INVALID",
        format!("These style lines are not drawn, as a value is not a colour ({COLOUR_FORMS})"),
        &parsed.unreadable,
    );
    model
}
