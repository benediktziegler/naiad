// Ported from mermaid 12.3.0, `src/diagrams/requirement/parser/requirementDiagram.jison` (its
// grammar actions), `src/diagrams/requirement/requirementDb.ts`,
// `src/diagrams/requirement/requirementDetector.ts` and `src/diagrams/common/commonDb.ts`
// (`setAccTitle`, `setAccDescription`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The requirement diagram parser: v12's jison tables (`tables.rs`) driven by
//! [`naiad_core::v12::jison`], with the grammar's actions filling the DB as v12's do. Like
//! jison it stops at the first error.

use std::collections::HashMap;

use naiad_core::preprocess::{Preprocessed, diagram_start, is_space, js_trim, preprocess};
use naiad_core::v12::jison::{Stop, Tables, parse as run};
use naiad_core::v12::{clean, drop_continuation_indents, encode_entities};
use naiad_core::{Diagnostic, Range};

use crate::lexer::{LexError, Lexer, Token};
use crate::model::{Class, Element, Relation, Requirement, RequirementModel};
use crate::tables;

/// The most requirements and elements naiad reads (Mermaid 12 has no limit).
pub const NODE_LIMIT: usize = 1_000;

/// The most relationships naiad reads (Mermaid 12 has no limit).
pub const EDGE_LIMIT: usize = 2_000;

/// The most class and style entries (ids times styles) naiad applies, so that `classDef`s
/// on many boxes stay linear.
pub const STYLE_LIMIT: usize = 100_000;

const TABLES: Tables = Tables {
    symbols: tables::SYMBOLS,
    productions: tables::PRODUCTIONS,
    table: tables::TABLE,
    defaults: tables::DEFAULTS,
};

/// Whether `src` is a requirement diagram, as v12's detector sees it
/// (`/^\s*requirement(Diagram)?/`).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("requirement")
}

/// A value on jison's stack.
enum V {
    None,
    Str(String),
    List(Vec<String>),
}

impl V {
    fn text(self) -> String {
        match self {
            V::Str(s) => s,
            V::List(l) => l.join(","),
            V::None => String::new(),
        }
    }

    fn list(self) -> Vec<String> {
        match self {
            V::List(l) => l,
            V::Str(s) => vec![s],
            V::None => Vec::new(),
        }
    }
}

/// v12's requirement DB.
#[derive(Default)]
struct Db {
    model: RequirementModel,
    requirements: HashMap<String, usize>,
    elements: HashMap<String, usize>,
    classes: HashMap<String, usize>,
    /// The boxes carrying each class name, as they got it (true for a requirement), so a
    /// `classDef` finds them without scanning every box's classes.
    carriers: HashMap<String, Vec<(bool, usize)>>,
    latest_requirement: Requirement,
    latest_element: Element,
    /// Style entries applied so far, against [`STYLE_LIMIT`].
    styles: usize,
}

/// Where a name lives: v12 looks names up as requirements first.
enum Node {
    Requirement(usize),
    Element(usize),
}

impl Db {
    fn node(&self, name: &str) -> Option<Node> {
        self.requirements
            .get(name)
            .map(|&i| Node::Requirement(i))
            .or_else(|| self.elements.get(name).map(|&i| Node::Element(i)))
    }

    fn node_mut(&mut self, n: &Node) -> (&mut Vec<String>, &mut Vec<String>) {
        match *n {
            Node::Requirement(i) => {
                let r = &mut self.model.requirements[i];
                (&mut r.css_styles, &mut r.classes)
            }
            Node::Element(i) => {
                let e = &mut self.model.elements[i];
                (&mut e.css_styles, &mut e.classes)
            }
        }
    }

    fn carry(&mut self, class: &str, requirement: bool, i: usize) {
        let list = self.carriers.entry(class.to_owned()).or_default();
        if list.last() != Some(&(requirement, i)) {
            list.push((requirement, i));
        }
    }

    fn count(&mut self, n: usize, at: Range) -> Result<(), Diagnostic> {
        self.styles += n;
        if self.styles > STYLE_LIMIT {
            return Err(Diagnostic::error(
                "NODE_LIMIT",
                format!("A requirement diagram applies at most {STYLE_LIMIT} styles."),
                at,
            ));
        }
        Ok(())
    }

    fn nodes(&self) -> usize {
        self.model.requirements.len() + self.model.elements.len()
    }

    fn node_limit(&self, at: Range) -> Result<(), Diagnostic> {
        if self.nodes() >= NODE_LIMIT {
            return Err(Diagnostic::error(
                "NODE_LIMIT",
                format!(
                    "A requirement diagram has at most {NODE_LIMIT} requirements and elements."
                ),
                at,
            ));
        }
        Ok(())
    }

    fn add_requirement(&mut self, name: String, kind: String, at: Range) -> Result<(), Diagnostic> {
        let latest = std::mem::take(&mut self.latest_requirement);
        if !self.requirements.contains_key(&name) {
            self.node_limit(at)?;
            self.carry("default", true, self.model.requirements.len());
            self.requirements
                .insert(name.clone(), self.model.requirements.len());
            self.model.requirements.push(Requirement {
                name,
                kind,
                requirement_id: latest.requirement_id,
                text: latest.text,
                risk: latest.risk,
                verify_method: latest.verify_method,
                css_styles: Vec::new(),
                classes: vec!["default".into()],
            });
        }
        Ok(())
    }

    fn add_element(&mut self, name: String, at: Range) -> Result<(), Diagnostic> {
        let latest = std::mem::take(&mut self.latest_element);
        if !self.elements.contains_key(&name) {
            self.node_limit(at)?;
            self.carry("default", false, self.model.elements.len());
            self.elements
                .insert(name.clone(), self.model.elements.len());
            self.model.elements.push(Element {
                name,
                kind: latest.kind,
                doc_ref: latest.doc_ref,
                css_styles: Vec::new(),
                classes: vec!["default".into()],
            });
        }
        Ok(())
    }

    /// `setCssStyle`: stops at the first id that is not a box.
    fn set_css_style(
        &mut self,
        ids: Vec<String>,
        styles: &[String],
        at: Range,
    ) -> Result<(), Diagnostic> {
        for id in ids {
            let Some(n) = self.node(&id) else {
                return Ok(());
            };
            self.count(styles.len(), at)?;
            let (css, _) = self.node_mut(&n);
            for s in styles {
                css.extend(s.split(',').map(str::to_owned));
            }
        }
        Ok(())
    }

    fn set_class(
        &mut self,
        ids: Vec<String>,
        names: &[String],
        at: Range,
    ) -> Result<(), Diagnostic> {
        for id in ids {
            let Some(n) = self.node(&id) else {
                continue;
            };
            for name in names {
                let styles = self
                    .classes
                    .get(name)
                    .map(|&i| self.model.classes[i].styles.clone())
                    .unwrap_or_default();
                self.count(1 + styles.len(), at)?;
                match n {
                    Node::Requirement(i) => self.carry(name, true, i),
                    Node::Element(i) => self.carry(name, false, i),
                }
                let (css, classes) = self.node_mut(&n);
                classes.push(name.clone());
                css.extend(styles);
            }
        }
        Ok(())
    }

    fn define_class(
        &mut self,
        ids: Vec<String>,
        style: &[String],
        at: Range,
    ) -> Result<(), Diagnostic> {
        let split: Vec<String> = style
            .iter()
            .flat_map(|s| s.split(','))
            .map(str::to_owned)
            .collect();
        for id in ids {
            let i = match self.classes.get(&id) {
                Some(&i) => i,
                None => {
                    let i = self.model.classes.len();
                    self.classes.insert(id.clone(), i);
                    self.model.classes.push(Class {
                        id: id.clone(),
                        styles: Vec::new(),
                        text_styles: Vec::new(),
                    });
                    i
                }
            };
            self.count(style.len(), at)?;
            let class = &mut self.model.classes[i];
            for s in style {
                if s.contains("color") {
                    class.text_styles.push(s.replacen("fill", "bgFill", 1));
                }
                class.styles.push(s.clone());
            }
            // v12 goes through the requirements, then the elements, in order.
            let mut boxes = self.carriers.get(&id).cloned().unwrap_or_default();
            boxes.sort_unstable_by_key(|&(req, k)| (!req, k));
            boxes.dedup();
            for (req, k) in boxes {
                self.styles += split.len();
                let css = if req {
                    &mut self.model.requirements[k].css_styles
                } else {
                    &mut self.model.elements[k].css_styles
                };
                css.extend(split.iter().cloned());
            }
            self.count(0, at)?;
        }
        Ok(())
    }
}

/// The requirement kind production `p` names.
fn kind(p: u16) -> &'static str {
    match p {
        29 => "Requirement",
        30 => "Functional Requirement",
        31 => "Interface Requirement",
        32 => "Performance Requirement",
        33 => "Physical Requirement",
        34 => "Design Constraint",
        35 => "Low",
        36 => "Medium",
        37 => "High",
        38 => "Analysis",
        39 => "Demonstration",
        40 => "Inspection",
        41 => "Test",
        50 => "contains",
        51 => "copies",
        52 => "derives",
        53 => "satisfies",
        54 => "verifies",
        55 => "refines",
        _ => "traces",
    }
}

/// Runs production `p`'s action. `at` is the range of the last token read, for errors.
fn action(db: &mut Db, p: u16, rhs: Vec<V>, at: Range) -> Result<V, Diagnostic> {
    let len = rhs.len();
    let mut rhs: Vec<Option<V>> = rhs.into_iter().map(Some).collect();
    // `$$[$0 - k]`: the value `k` symbols from the end.
    let mut take = |k: usize| rhs[len - 1 - k].take().unwrap_or(V::None);
    Ok(match p {
        4 => {
            let t = take(0).text();
            db.model.acc_title = js_trim(&t).trim_start_matches(is_space).to_owned();
            V::None
        }
        5 | 6 => {
            db.model.acc_descr = drop_continuation_indents(js_trim(&take(0).text()));
            V::None
        }
        7 => V::List(Vec::new()),
        17 => set_direction(db, "TB"),
        18 => set_direction(db, "BT"),
        19 => set_direction(db, "RL"),
        20 => set_direction(db, "LR"),
        21 => {
            let name = take(3).text();
            let kind = take(4).text();
            db.add_requirement(name, kind, at)?;
            V::None
        }
        22 => {
            let name = take(5).text();
            let kind = take(6).text();
            let classes = take(3).list();
            db.add_requirement(name.clone(), kind, at)?;
            db.set_class(vec![name], &classes, at)?;
            V::None
        }
        23 => {
            db.latest_requirement.requirement_id = take(2).text();
            V::None
        }
        24 => {
            db.latest_requirement.text = take(2).text();
            V::None
        }
        25 => {
            db.latest_requirement.risk = take(2).text();
            V::None
        }
        26 => {
            db.latest_requirement.verify_method = take(2).text();
            V::None
        }
        29..=41 | 50..=56 => V::Str(kind(p).to_owned()),
        42 => {
            let name = take(3).text();
            db.add_element(name, at)?;
            V::None
        }
        43 => {
            let name = take(5).text();
            let classes = take(3).list();
            db.add_element(name.clone(), at)?;
            db.set_class(vec![name], &classes, at)?;
            V::None
        }
        44 => {
            db.latest_element.kind = take(2).text();
            V::None
        }
        45 => {
            db.latest_element.doc_ref = take(2).text();
            V::None
        }
        48 | 49 => {
            if db.model.relations.len() >= EDGE_LIMIT {
                return Err(Diagnostic::error(
                    "EDGE_LIMIT",
                    format!("A requirement diagram has at most {EDGE_LIMIT} relationships."),
                    at,
                ));
            }
            let kind = take(2).text();
            let (src, dst) = if p == 48 {
                (take(0).text(), take(4).text())
            } else {
                (take(4).text(), take(0).text())
            };
            db.model.relations.push(Relation { kind, src, dst });
            V::None
        }
        57 => {
            let style = take(0).list();
            let ids = take(1).list();
            db.define_class(ids, &style, at)?;
            V::None
        }
        58 => {
            let names = take(0).list();
            let ids = take(1).list();
            db.set_class(ids, &names, at)?;
            V::None
        }
        59 => {
            let names = take(0).list();
            let id = take(2).text();
            db.set_class(vec![id], &names, at)?;
            V::None
        }
        60 | 62 | 65 => V::List(vec![take(0).text()]),
        61 | 63 | 66 => {
            let item = take(0).text();
            let mut list = take(2).list();
            list.push(item);
            V::List(list)
        }
        64 => {
            let styles = take(0).list();
            let ids = take(1).list();
            db.set_css_style(ids, &styles, at)?;
            V::None
        }
        68 => {
            let b = take(0).text();
            let a = take(1).text();
            V::Str(a + &b)
        }
        // jison's default: the value of the first symbol.
        _ => {
            if len == 0 {
                V::None
            } else {
                take(len - 1)
            }
        }
    })
}

fn set_direction(db: &mut Db, dir: &str) -> V {
    dir.clone_into(&mut db.model.direction);
    V::None
}

/// Parses a requirement diagram. Problems are error diagnostics; the model is `None` when
/// there is one. Without `pre`, the source is preprocessed here and the preprocessor's
/// diagnostics come first.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (Option<RequirementModel>, Vec<Diagnostic>) {
    let owned;
    let mut diagnostics = Vec::new();
    let pre = match pre {
        Some(p) => p,
        None => {
            owned = preprocess(src);
            diagnostics.extend(owned.diagnostics.iter().cloned());
            &owned
        }
    };
    if !detect(src, pre) {
        let at = diagram_start(src, pre);
        diagnostics.push(Diagnostic::error(
            "UNEXPECTED",
            "A requirement diagram starts with `requirementDiagram`.",
            Range::new(at, at),
        ));
        return (None, diagnostics);
    }
    // v12 parses `encodeEntities(cleaned) + "\n"`.
    let mut cleaned = encode_entities(&clean(src, pre));
    let end = cleaned.at(usize::MAX);
    cleaned.text.push('\n');
    cleaned.origin.pop();
    cleaned.origin.extend([end, end]);
    let text = &cleaned.text;
    let mut db = Db::default();
    if let Some(title) = pre.front_matter.as_ref().and_then(|fm| fm.title.as_ref()) {
        db.model.title.clone_from(title);
    }
    let mut lexer = Lexer::new(text);
    // Each token's span, to report errors.
    let spans = std::cell::RefCell::new(Vec::<(usize, usize)>::new());
    let result: Result<(), Stop<LexError, Diagnostic>> = run(
        &TABLES,
        || {
            let (symbol, token) = lexer.next_token()?;
            spans.borrow_mut().push((token.start, token.end));
            Ok((symbol, token))
        },
        |t: Token| V::Str(t.text),
        |p, rhs| {
            let last = spans.borrow().last().copied().unwrap_or_default();
            action(&mut db, p, rhs, cleaned.range(last.0, last.1))
        },
    );
    let spans = spans.into_inner();
    match result {
        Ok(()) => (Some(db.model), diagnostics),
        Err(stop) => {
            diagnostics.push(match stop {
                Stop::Lex(e) => {
                    let c = text[e.at..].chars().next().unwrap_or(' ');
                    Diagnostic::error(
                        "UNEXPECTED_CHARACTER",
                        format!("Unexpected character {c:?}."),
                        cleaned.range(e.at, e.at + c.len_utf8()),
                    )
                }
                Stop::Unexpected { token, state } => {
                    let (start, end) = spans
                        .get(token.min(spans.len().saturating_sub(1)))
                        .copied()
                        .unwrap_or_default();
                    let t = &text[start..end];
                    let found = if t.is_empty() {
                        "the end of the diagram".to_owned()
                    } else {
                        format!("{t:?}")
                    };
                    Diagnostic::error(
                        "UNEXPECTED",
                        format!(
                            "Unexpected {found}; expected one of {}.",
                            TABLES.expected(state).join(", ")
                        ),
                        cleaned.range(start, end),
                    )
                }
                Stop::Action(d) => d,
            });
            (None, diagnostics)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_boxes_and_relations() {
        let (m, d) = parse(
            "requirementDiagram\n\nrequirement test_req {\n  id: 1\n  text: the test text.\n  risk: high\n  verifymethod: test\n}\n\nelement test_entity {\n  type: simulation\n}\n\ntest_entity - satisfies -> test_req\ntest_req <- copies - test_entity\n",
            None,
        );
        assert!(d.is_empty(), "{d:?}");
        let m = m.unwrap();
        assert_eq!(m.requirements.len(), 1);
        let r = &m.requirements[0];
        assert_eq!(
            (r.name.as_str(), r.kind.as_str(), r.requirement_id.as_str()),
            ("test_req", "Requirement", "1")
        );
        assert_eq!(
            (r.risk.as_str(), r.verify_method.as_str()),
            ("High", "Test")
        );
        assert_eq!(m.elements[0].kind, "simulation");
        assert_eq!(m.relations[1].src, "test_entity");
        assert_eq!(m.relations[1].dst, "test_req");
    }

    #[test]
    fn styles_and_classes() {
        let (m, d) = parse(
            "requirementDiagram\nrequirement a {\n}\nelement b {\n}\nclassDef x fill:#f9f,color:red\nclass a x\nb:::x\nstyle a stroke-width:4px\n",
            None,
        );
        assert!(d.is_empty(), "{d:?}");
        let m = m.unwrap();
        assert_eq!(m.classes[0].styles, ["fill:#f9f", "color:red"]);
        assert_eq!(m.classes[0].text_styles, ["color:red"]);
        assert_eq!(m.requirements[0].classes, ["default", "x"]);
        assert_eq!(
            m.requirements[0].css_styles,
            ["fill:#f9f", "color:red", "stroke-width:4px"]
        );
        assert_eq!(m.elements[0].classes, ["default", "x"]);
    }

    #[test]
    fn errors() {
        for src in [
            "requirementDiagram\nrequirement a {  \n}\n",
            "requirementDiagram\ntitle x\n",
            "requirementDiagram\nstyle a fill:#f96;stroke:#333;\n",
            "requirementDiagrams\n",
            "requirementDiagram\nrequirement \"a\nb {\n",
        ] {
            let (m, d) = parse(src, None);
            assert!(m.is_none() && !d.is_empty(), "{src}");
            let r = d.last().unwrap().range;
            assert!(r.start <= r.end && r.end <= src.len(), "{src}: {r:?}");
        }
    }
}
