// Ported from @mermaid-js/parser 2.0.1, `src/language/treemap/treemap.langium` and
// `src/language/treemap/valueConverter.ts`, and from mermaid 12.3.0,
// `src/diagrams/treemap/parser.ts` (`populate`), `src/diagrams/treemap/utils.ts`
// (`buildHierarchy`), `src/diagrams/treemap/db.ts` (`addClass`, `getStylesForClass`),
// `src/diagrams/treemap/detector.ts` and `src/diagrams/common/populateCommonDb.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The treemap parser. Mermaid 12 parses with Langium, then fills its DB; any lexer or parser
//! error fails the diagram. (The grammar's validator, which rejects a second unindented row,
//! does not run when Mermaid parses.)

use naiad_core::jsnum::parse_float;
use naiad_core::preprocess::{Preprocessed, diagram_start, is_space, preprocess};
use naiad_core::v12::langium::{Common, common_value};
use naiad_core::v12::{Cleaned, clean, drop_continuation_indents, encode_entities};
use naiad_core::{Diagnostic, Range};

use crate::lexer::{Kind, Token, class_def, lex};
use crate::model::{ClassDef, Node, TreemapModel};

/// naiad's own limit (v12 has none): the most nodes a treemap may have.
pub const NODE_LIMIT: usize = 50_000;

/// naiad's own limit (v12 has none): the most bytes of names and class styles the nodes may
/// carry together (each node repeats its class's styles).
pub const TEXT_LIMIT: usize = 4_000_000;

/// Whether `src` is a treemap, as v12's detector sees it (`/^\s*treemap/`).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("treemap")
}

fn describe(kind: Kind) -> &'static str {
    match kind {
        Kind::AccDescr => "`accDescr`",
        Kind::AccTitle => "`accTitle`",
        Kind::Title => "`title`",
        Kind::Header => "`treemap`",
        Kind::ClassDef => "`classDef`",
        Kind::StyleSeparator => "`:::`",
        Kind::Colon => "`:`",
        Kind::Comma => "`,`",
        Kind::Indentation => "spaces",
        Kind::Id => "a name",
        Kind::Number => "a number",
        Kind::Str => "a quoted string",
        Kind::Eof => "the end of the text",
    }
}

/// A row's item as the grammar reads it.
struct Item {
    level: usize,
    name: String,
    leaf: bool,
    value: f64,
    class_selector: Option<String>,
    range: Range,
}

/// `classDef` statements as `(name, styles)`, in source order.
type ClassDefs = Vec<(String, String)>;

struct Parser<'a> {
    text: &'a str,
    tokens: Vec<Token>,
    at: usize,
    cleaned: &'a Cleaned,
}

impl Parser<'_> {
    fn range(&self, t: &Token) -> Range {
        self.cleaned.range(t.span.0, t.span.1)
    }

    fn peek(&self) -> Token {
        self.tokens[self.at.min(self.tokens.len() - 1)]
    }

    fn kind_at(&self, i: usize) -> Kind {
        self.tokens[i.min(self.tokens.len() - 1)].kind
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

    fn expect(&mut self, kind: Kind, what: &str) -> Result<Token, Diagnostic> {
        let t = self.peek();
        if t.kind == kind {
            Ok(self.bump())
        } else {
            Err(self.unexpected(&t, what))
        }
    }

    fn skip(&mut self, kind: Kind) {
        if self.peek().kind == kind {
            self.bump();
        }
    }

    /// `(":::" classSelector=ID2)?`.
    fn class_selector(&mut self) -> Result<Option<String>, Diagnostic> {
        if self.peek().kind != Kind::StyleSeparator {
            return Ok(None);
        }
        self.bump();
        let t = self.expect(Kind::Id, "a class name")?;
        Ok(Some(self.image(&t).to_owned()))
    }

    /// `Item: Leaf | Section`, told apart by what follows the name (Langium's LL(*)
    /// lookahead): a `:` or `,`, after optional spaces, makes a leaf.
    fn item(&mut self, level: usize) -> Result<Item, Diagnostic> {
        let t = self.bump();
        let image = self.image(&t);
        let name = image[1..image.len() - 1].to_owned();
        let mut k = self.at;
        if self.kind_at(k) == Kind::Indentation {
            k += 1;
        }
        let leaf = matches!(self.kind_at(k), Kind::Colon | Kind::Comma);
        let mut value = f64::NAN;
        if leaf {
            self.skip(Kind::Indentation);
            self.bump();
            self.skip(Kind::Indentation);
            let n = self.expect(Kind::Number, "a number")?;
            value = parse_float(&self.image(&n).replace(',', ""));
        }
        let class_selector = self.class_selector()?;
        Ok(Item {
            level,
            name,
            leaf,
            value,
            class_selector,
            range: self.range(&t),
        })
    }

    /// `Treemap: TREEMAP_KEYWORD (TitleAndAccessibilities | TreemapRow)*`.
    fn treemap(&mut self, model: &mut TreemapModel) -> Result<(Vec<Item>, ClassDefs), Diagnostic> {
        self.expect(Kind::Header, "`treemap`")?;
        let (mut title, mut acc_title, mut acc_descr) = (None, None, None);
        let mut items = Vec::new();
        let mut classes = Vec::new();
        loop {
            let t = self.peek();
            match t.kind {
                Kind::Eof => break,
                Kind::Title | Kind::AccTitle | Kind::AccDescr => {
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
                Kind::Indentation | Kind::Str | Kind::ClassDef => {
                    // `TreemapRow: indent=INDENTATION? (item=Item | ClassDef)`.
                    let mut level = 0;
                    if t.kind == Kind::Indentation {
                        self.bump();
                        level = t.span.1 - t.span.0;
                    }
                    let r = self.peek();
                    match r.kind {
                        Kind::Str => {
                            if items.len() >= NODE_LIMIT {
                                return Err(Diagnostic::error(
                                    "NODE_LIMIT",
                                    format!("The treemap has more than {NODE_LIMIT} nodes."),
                                    self.range(&r),
                                ));
                            }
                            items.push(self.item(level)?);
                        }
                        Kind::ClassDef => {
                            self.bump();
                            let (_, name, styles) = class_def(self.text, r.span.0)
                                .expect("the lexer matched a classDef here");
                            classes.push((
                                self.text[name.0..name.1].to_owned(),
                                styles
                                    .map(|s| self.text[s.0..s.1].to_owned())
                                    .unwrap_or_default(),
                            ));
                        }
                        _ => return Err(self.unexpected(&r, "a quoted name or `classDef`")),
                    }
                }
                _ => {
                    return Err(self.unexpected(
                        &t,
                        "a row, `title`, `accTitle`, `accDescr` or the end of the text",
                    ));
                }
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
        Ok((items, classes))
    }
}

/// v12's `isLabelStyle`, which `addClass` applies to whole declarations.
fn is_label_style(key: &str) -> bool {
    matches!(
        key,
        "color"
            | "font-size"
            | "font-family"
            | "font-weight"
            | "font-style"
            | "text-decoration"
            | "text-align"
            | "text-transform"
            | "line-height"
            | "letter-spacing"
            | "word-spacing"
            | "text-shadow"
            | "text-overflow"
            | "white-space"
            | "word-wrap"
            | "word-break"
            | "overflow-wrap"
            | "hyphens"
    )
}

/// `addClass`: splits the styles at commas (`\,` escapes one) and semicolons.
fn add_class(classes: &mut Vec<ClassDef>, id: &str, style: &str) {
    let at = match classes.iter().position(|c| c.id == id) {
        Some(i) => i,
        None => {
            classes.push(ClassDef {
                id: id.to_owned(),
                styles: Vec::new(),
                text_styles: Vec::new(),
            });
            classes.len() - 1
        }
    };
    let c = &mut classes[at];
    let joined = style
        .replace("\\,", "\u{a7}\u{a7}\u{a7}")
        .replace(',', ";")
        .replace("\u{a7}\u{a7}\u{a7}", ",");
    for s in joined.split(';') {
        if is_label_style(s) {
            c.text_styles.push(s.to_owned());
        }
        c.styles.push(s.to_owned());
    }
}

/// `populate` with `buildHierarchy`: the classes, then the nodes, each under the last section
/// before it with less indentation.
fn populate(
    items: Vec<Item>,
    class_rows: Vec<(String, String)>,
    model: &mut TreemapModel,
) -> Result<(), Diagnostic> {
    for (id, style) in &class_rows {
        add_class(&mut model.classes, id, style);
    }
    let mut text = 0usize;
    // The open sections: node index and indentation.
    let mut stack: Vec<(usize, usize)> = Vec::new();
    for item in items {
        let styles = item
            .class_selector
            .as_deref()
            .and_then(|s| model.classes.iter().find(|c| c.id == s))
            .map(|c| c.styles.clone())
            .unwrap_or_default();
        text += item.name.len() + styles.iter().map(String::len).sum::<usize>();
        if text > TEXT_LIMIT {
            return Err(Diagnostic::error(
                "NODE_LIMIT",
                format!("The treemap's names and class styles take more than {TEXT_LIMIT} bytes."),
                item.range,
            ));
        }
        while stack.last().is_some_and(|&(_, level)| level >= item.level) {
            stack.pop();
        }
        let index = model.nodes.len();
        let level = match stack.last() {
            None => {
                model.roots.push(index);
                0
            }
            Some(&(parent, _)) => {
                model.nodes[parent].children.push(index);
                model.nodes[parent].level + 1
            }
        };
        model.nodes.push(Node {
            name: item.name,
            level,
            section: !item.leaf,
            value: item.leaf.then_some(item.value),
            class_selector: item.class_selector,
            styles,
            children: Vec::new(),
        });
        if !item.leaf {
            stack.push((index, item.level));
        }
    }
    Ok(())
}

/// Parses a treemap. Problems are error diagnostics; the model is `None` when there is one.
/// Without `pre`, the source is preprocessed here and the preprocessor's diagnostics come
/// first.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (Option<TreemapModel>, Vec<Diagnostic>) {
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
    let text = format!("{}\n", cleaned.text);
    let mut model = TreemapModel::default();
    if let Some(title) = pre.front_matter.as_ref().and_then(|fm| fm.title.as_ref()) {
        model.title.clone_from(title);
    }
    let tokens = match lex(&text) {
        Ok(t) => t,
        Err(e) => {
            let c = text[e.at..].chars().next().unwrap_or(' ');
            diagnostics.push(Diagnostic::error(
                "UNEXPECTED_CHARACTER",
                format!("Unexpected character {c:?}."),
                cleaned.range(e.at, e.at + c.len_utf8()),
            ));
            return (None, diagnostics);
        }
    };
    let mut p = Parser {
        text: &text,
        tokens,
        at: 0,
        cleaned: &cleaned,
    };
    let result = p
        .treemap(&mut model)
        .and_then(|(items, classes)| populate(items, classes, &mut model));
    match result {
        Ok(()) => (Some(model), diagnostics),
        Err(d) => {
            diagnostics.push(d);
            (None, diagnostics)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(src: &str) -> TreemapModel {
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
        let m = model("treemap\n\"A\"\n    \"B\": 1\n  \"C\"\n      \"D\": 2,5\n\"E\": 3");
        let names: Vec<(&str, usize)> =
            m.nodes.iter().map(|n| (n.name.as_str(), n.level)).collect();
        assert_eq!(names, [("A", 0), ("B", 1), ("C", 1), ("D", 2), ("E", 0)]);
        assert_eq!(m.roots, [0, 4]);
        assert_eq!(m.nodes[0].children, [1, 2]);
        assert_eq!(m.nodes[3].value, Some(25.0));
    }

    #[test]
    fn classes_split_as_v12_does() {
        let m = model("treemap\n\"A\": 1:::hot\nclassDef hot fill:red,stroke:rgb(1\\,2),color");
        assert_eq!(m.nodes[0].styles, ["fill:red", "stroke:rgb(1,2)", "color"]);
        assert_eq!(m.classes[0].text_styles, ["color"]);
    }

    #[test]
    fn errors() {
        for (src, code) in [
            ("treemap\n\"A\": 1 \n  \"B\": 2", "UNEXPECTED"),
            ("treemap\n\"A\":\n\"B\": 2", "UNEXPECTED"),
            ("treemap\n\"A\": 1:::", "UNEXPECTED"),
            ("treemap\nA: 1", "UNEXPECTED"),
            ("treemap\n\"A\": #", "UNEXPECTED_CHARACTER"),
            ("tree", "UNEXPECTED"),
        ] {
            assert_eq!(error(src), code, "{src}");
        }
    }
}
