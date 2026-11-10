// Ported from @mermaid-js/parser 2.0.1, `src/language/treeView/treeView.langium` and
// `src/language/treeView/valueConverter.ts`, and from mermaid 12.3.0,
// `src/diagrams/treeView/parser.ts` (`populate`), `src/diagrams/treeView/db.ts` (`addNode`),
// `src/diagrams/treeView/detector.ts` and `src/diagrams/common/populateCommonDb.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The tree view parser. Mermaid 12 rewrites box-drawing trees, parses with Langium, then
//! fills its DB; any preprocessor, lexer or parser error fails the diagram.

use naiad_core::preprocess::{Preprocessed, diagram_start, is_space, js_trim, preprocess};
use naiad_core::v12::langium::{Common, common_value};
use naiad_core::v12::{Cleaned, clean, drop_continuation_indents, encode_entities};
use naiad_core::{Diagnostic, Range};
use naiad_marked::html::purify;

use crate::boxdraw::preprocess_box_drawing;
use crate::lexer::{Kind, Token, lex};
use crate::model::{Node, TreeViewModel};

/// naiad's own limit (v12 has none): the most nodes a tree view may have.
pub const NODE_LIMIT: usize = 20_000;

/// Whether `src` is a tree view, as v12's detector sees it (`/^\s*treeView-beta/`).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("treeView-beta")
}

fn describe(kind: Kind) -> &'static str {
    match kind {
        Kind::Header => "`treeView-beta`",
        Kind::AccDescr => "`accDescr`",
        Kind::AccTitle => "`accTitle`",
        Kind::Title => "`title`",
        Kind::Class => "`:::`",
        Kind::Icon => "`icon(…)`",
        Kind::Desc => "`##`",
        Kind::Indentation => "spaces",
        Kind::Quoted => "a quoted name",
        Kind::Bare => "a name",
        Kind::Eof => "the end of the text",
    }
}

/// A `TreeNode` as the grammar reads it.
struct Item {
    indent: usize,
    name: String,
    class: Option<String>,
    icon: Option<String>,
    desc: Option<String>,
    range: Range,
}

struct Parser<'a> {
    text: &'a str,
    tokens: Vec<Token>,
    at: usize,
    origin: &'a [usize],
    cleaned: &'a Cleaned,
}

impl Parser<'_> {
    fn range(&self, t: &Token) -> Range {
        self.cleaned
            .range(self.origin[t.span.0], self.origin[t.span.1])
    }

    fn peek(&self) -> Token {
        self.tokens[self.at.min(self.tokens.len() - 1)]
    }

    fn bump(&mut self) -> Token {
        let t = self.peek();
        if t.kind != Kind::Eof {
            self.at += 1;
        }
        t
    }

    fn image(&self, t: &Token) -> &str {
        &self.text[t.span.0..t.span.1]
    }

    fn unexpected(&self, t: &Token, expected: &str) -> Diagnostic {
        Diagnostic::error(
            "UNEXPECTED",
            format!("Expected {expected}, found {}.", describe(t.kind)),
            self.range(t),
        )
    }

    /// `TreeNode: indent=INDENTATION? (name=QUOTED_NAME | name=BARE_NAME)
    /// (classAnnotation=… | iconAnnotation=… | descAnnotation=…)*`, with the value
    /// converter's values; a later annotation of a kind replaces an earlier one.
    fn node(&mut self) -> Result<Item, Diagnostic> {
        let mut indent = 0;
        if self.peek().kind == Kind::Indentation {
            let t = self.bump();
            indent = t.span.1 - t.span.0;
        }
        let t = self.bump();
        let image = self.image(&t);
        let name = match t.kind {
            Kind::Quoted => image[1..image.len() - 1].to_owned(),
            Kind::Bare => image.trim_end_matches([' ', '\t']).to_owned(),
            _ => return Err(self.unexpected(&t, "a name")),
        };
        let mut item = Item {
            indent,
            name,
            class: None,
            icon: None,
            desc: None,
            range: self.range(&t),
        };
        loop {
            let a = self.peek();
            let image = js_trim(self.image(&a));
            match a.kind {
                Kind::Class => item.class = Some(js_trim(&image[3..]).to_owned()),
                Kind::Icon => item.icon = Some(image[5..image.len() - 1].to_owned()),
                Kind::Desc => item.desc = Some(js_trim(&image[2..]).to_owned()),
                _ => break,
            }
            self.bump();
        }
        Ok(item)
    }

    /// `TreeView: 'treeView-beta' TitleAndAccessibilities? nodes+=TreeNode*`.
    fn tree_view(&mut self, model: &mut TreeViewModel) -> Result<Vec<Item>, Diagnostic> {
        let t = self.bump();
        if t.kind != Kind::Header {
            return Err(self.unexpected(&t, "`treeView-beta`"));
        }
        let (mut title, mut acc_title, mut acc_descr) = (None, None, None);
        while let t @ Token {
            kind: Kind::Title | Kind::AccTitle | Kind::AccDescr,
            ..
        } = self.peek()
        {
            self.bump();
            let common = match t.kind {
                Kind::Title => Common::Title,
                Kind::AccTitle => Common::AccTitle,
                _ => Common::AccDescr,
            };
            let v = common_value(common, self.image(&t));
            match t.kind {
                Kind::Title => title = Some(v),
                Kind::AccTitle => acc_title = Some(v),
                _ => acc_descr = Some(v),
            }
        }
        let mut items = Vec::new();
        loop {
            let t = self.peek();
            match t.kind {
                Kind::Eof => break,
                Kind::Indentation | Kind::Quoted | Kind::Bare => {
                    if items.len() >= NODE_LIMIT {
                        return Err(Diagnostic::error(
                            "NODE_LIMIT",
                            format!("The tree view has more than {NODE_LIMIT} nodes."),
                            self.range(&t),
                        ));
                    }
                    items.push(self.node()?);
                }
                _ => return Err(self.unexpected(&t, "a name or the end of the text")),
            }
        }
        // populateCommonDb sets what is not empty.
        if let Some(d) = acc_descr.filter(|s| !s.is_empty()) {
            model.acc_descr = drop_continuation_indents(&d);
        }
        if let Some(t) = acc_title.filter(|s| !s.is_empty()) {
            model.acc_title = t.trim_start_matches(is_space).to_owned();
        }
        if let Some(t) = title.filter(|s| !s.is_empty()) {
            model.title = t;
        }
        Ok(items)
    }
}

/// `populate` with `addNode`: each node goes under the last open one with less indentation.
fn populate(items: Vec<Item>, model: &mut TreeViewModel) {
    // The open nodes, the root first.
    let mut stack = vec![0usize];
    for item in items {
        let level = item.indent as i64;
        while stack.len() > 1 && level <= model.nodes[*stack.last().unwrap_or(&0)].level {
            stack.pop();
        }
        let _ = item.range;
        let parent = *stack.last().unwrap_or(&0);
        let (name, directory) = match item.name.strip_suffix('/') {
            Some(n) => (n.to_owned(), true),
            None => (item.name, false),
        };
        let index = model.nodes.len();
        let depth = model.nodes[parent].depth + 1;
        model.nodes.push(Node {
            level,
            name,
            directory,
            css_class: item.class.filter(|c| !c.is_empty()),
            icon: item
                .icon
                .map(|i| if i.is_empty() { "none".to_owned() } else { i }),
            // `sanitizeText` with Mermaid's own config (`strict`, HTML labels) is DOMPurify.
            description: item.desc.filter(|d| !d.is_empty()).map(|d| purify(&d)),
            depth,
            children: Vec::new(),
        });
        model.nodes[parent].children.push(index);
        stack.push(index);
    }
}

/// Parses a tree view. Problems are error diagnostics; the model is `None` when there is
/// one. Without `pre`, the source is preprocessed here and the preprocessor's diagnostics
/// come first.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (Option<TreeViewModel>, Vec<Diagnostic>) {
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
    let cleaned = encode_entities(&clean(src, pre));
    // v12 hands the parser the encoded text with a line break after it.
    let input = format!("{}\n", cleaned.text);
    let mut model = TreeViewModel::default();
    // v12's `db.clear()` runs after the front matter set the title, so a tree view has none.
    let boxed = match preprocess_box_drawing(&input) {
        Ok(b) => b,
        Err(e) => {
            diagnostics.push(Diagnostic::error(
                e.code,
                e.message,
                cleaned.range(e.span.0, e.span.1),
            ));
            return (None, diagnostics);
        }
    };
    let text = &boxed.text;
    let tokens = match lex(text) {
        Ok(t) => t,
        Err(e) => {
            let c = text[e.at..].chars().next().unwrap_or(' ');
            let at = boxed.origin[e.at];
            diagnostics.push(Diagnostic::error(
                "UNEXPECTED_CHARACTER",
                format!("Unexpected character {c:?}."),
                cleaned.range(at, at + c.len_utf8()),
            ));
            return (None, diagnostics);
        }
    };
    let mut p = Parser {
        text,
        tokens,
        at: 0,
        origin: &boxed.origin,
        cleaned: &cleaned,
    };
    match p.tree_view(&mut model) {
        Ok(items) => {
            populate(items, &mut model);
            (Some(model), diagnostics)
        }
        Err(d) => {
            diagnostics.push(d);
            (None, diagnostics)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(src: &str) -> TreeViewModel {
        let (m, d) = parse(src, None);
        assert!(
            d.iter().all(|d| d.severity != naiad_core::Severity::Error),
            "{d:?}"
        );
        m.unwrap()
    }

    fn error(src: &str) -> String {
        let (m, d) = parse(src, None);
        assert!(m.is_none());
        d.last().unwrap().code.clone()
    }

    #[test]
    fn builds_the_tree_by_indentation() {
        let m = model("treeView-beta\n  src/\n    a.rs\n   b.rs :::hot ## the b\n  c/");
        let names: Vec<(&str, usize, bool)> = m
            .nodes
            .iter()
            .map(|n| (n.name.as_str(), n.depth, n.directory))
            .collect();
        assert_eq!(
            names,
            [
                ("/", 0, true),
                ("src", 1, true),
                ("a.rs", 2, false),
                ("b.rs", 2, false),
                ("c", 1, true)
            ]
        );
        assert_eq!(m.nodes[3].css_class.as_deref(), Some("hot"));
        assert_eq!(m.nodes[3].description.as_deref(), Some("the b"));
        assert_eq!(m.nodes[0].children, [1, 4]);
    }

    #[test]
    fn errors() {
        for (src, code) in [
            ("treeView-beta\n  a\n  title x", "UNEXPECTED"),
            ("treeView-beta\n  'a\n", "UNEXPECTED_CHARACTER"),
            ("treeView-beta\n├──\n", "TREEVIEW_EMPTY_NODE"),
            ("tree", "UNEXPECTED"),
        ] {
            assert_eq!(error(src), code, "{src}");
        }
    }
}
