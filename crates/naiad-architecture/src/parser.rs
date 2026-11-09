// Ported from @mermaid-js/parser 2.0.1, `src/language/architecture/architecture.langium` and
// `src/language/architecture/valueConverter.ts`, and from mermaid 12.3.0,
// `src/diagrams/architecture/architectureParser.ts` (`populateDb`),
// `src/diagrams/architecture/architectureDetector.ts` and
// `src/diagrams/common/populateCommonDb.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The architecture parser. Mermaid 12 parses with Langium, then fills its DB (groups first,
//! then services, junctions, edges and `align` hints); any lexer or parser error, or an error
//! the DB throws, fails the diagram.

use naiad_core::preprocess::{Preprocessed, diagram_start, is_space, js_trim, preprocess};
use naiad_core::v12::langium::{Common, common_value, convert_string};
use naiad_core::v12::{Cleaned, clean, drop_continuation_indents, encode_entities};
use naiad_core::{Diagnostic, Range};

use crate::lexer::{Kind, Token, lex};
use crate::model::{ArchitectureModel, Db, Dir, Edge, Group, LayoutHint, Node, NodeKind};

/// naiad's own limit (v12 has none): the most services, junctions and groups a diagram may
/// have.
pub const NODE_LIMIT: usize = 5_000;

/// naiad's own limit (v12 has none): the most edges and `align` members a diagram may have.
pub const EDGE_LIMIT: usize = 20_000;

/// Whether `src` is an architecture diagram, as v12's detector sees it
/// (`/^\s*architecture/`).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("architecture")
}

fn describe(kind: Kind) -> &'static str {
    match kind {
        Kind::Header => "`architecture-beta`",
        Kind::Junction => "`junction`",
        Kind::Service => "`service`",
        Kind::Column => "`column`",
        Kind::Group => "`group`",
        Kind::Align => "`align`",
        Kind::Row => "`row`",
        Kind::DoubleDash => "`--`",
        Kind::In => "`in`",
        Kind::Colon => "`:`",
        Kind::Dash => "`-`",
        Kind::Direction => "a direction (`L`, `R`, `T` or `B`)",
        Kind::ArrowGroup => "`{group}`",
        Kind::ArrowInto => "`<` or `>`",
        Kind::AccDescr => "`accDescr`",
        Kind::AccTitle => "`accTitle`",
        Kind::Title => "`title`",
        Kind::Str => "a string",
        Kind::Id => "a name",
        Kind::Newline => "a line break",
        Kind::Icon => "an icon",
        Kind::ArchTitle => "a title in brackets",
        Kind::Eof => "the end of the text",
    }
}

/// The statements as written, before the DB sees them.
#[derive(Default)]
struct Written {
    groups: Vec<(Group, Range)>,
    services: Vec<(Node, Range)>,
    junctions: Vec<(Node, Range)>,
    edges: Vec<(Edge, Range)>,
    hints: Vec<(LayoutHint, Range)>,
    /// The members of `hints`, counted as they come.
    hint_members: usize,
}

struct Parser<'a> {
    text: &'a str,
    tokens: Vec<Token>,
    at: usize,
    cleaned: &'a Cleaned,
}

/// `ARCH_ICON`'s value: the parentheses dropped, trimmed.
fn icon_value(image: &str) -> String {
    js_trim(&image.replace(['(', ')'], "")).to_owned()
}

/// `ARCH_TITLE`'s value: the brackets dropped and trimmed; text in matching quotes unquoted,
/// with `\"` and `\'` read, and trimmed again.
fn title_value(image: &str) -> String {
    let inner = image.strip_prefix('[').unwrap_or(image);
    let inner = inner.strip_suffix(']').unwrap_or(inner);
    let result = js_trim(inner);
    let quoted = (result.starts_with('"') && result.ends_with('"'))
        || (result.starts_with('\'') && result.ends_with('\''));
    if !quoted {
        return result.to_owned();
    }
    // `slice(1, -1)`: empty for a lone quote.
    let sliced = if result.len() >= 2 {
        &result[1..result.len() - 1]
    } else {
        ""
    };
    js_trim(&sliced.replace("\\\"", "\"").replace("\\'", "'")).to_owned()
}

impl Parser<'_> {
    fn range_of(&self, start: usize, end: usize) -> Range {
        self.cleaned.range(start, end)
    }

    fn range(&self, t: &Token) -> Range {
        self.range_of(t.span.0, t.span.1)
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

    fn expect(&mut self, kind: Kind, what: &str) -> Result<Token, Diagnostic> {
        let t = self.peek();
        if t.kind == kind {
            Ok(self.bump())
        } else {
            Err(self.unexpected(&t, what))
        }
    }

    fn eat(&mut self, kind: Kind) -> Option<Token> {
        (self.peek().kind == kind).then(|| self.bump())
    }

    fn id(&mut self) -> Result<String, Diagnostic> {
        let t = self.expect(Kind::Id, "a name")?;
        Ok(self.image(&t).to_owned())
    }

    /// `EOL: NEWLINE+ | EOF`.
    fn eol(&mut self) -> Result<(), Diagnostic> {
        let t = self.peek();
        match t.kind {
            Kind::Newline => {
                while self.peek().kind == Kind::Newline {
                    self.bump();
                }
                Ok(())
            }
            Kind::Eof => Ok(()),
            _ => Err(self.unexpected(&t, "the end of the line")),
        }
    }

    /// The range from `start` to the last token read.
    fn since(&self, start: &Token) -> Range {
        let end = self.tokens[self.at.saturating_sub(1)]
            .span
            .1
            .max(start.span.1);
        self.range_of(start.span.0, end)
    }

    /// `("in" ID)?`.
    fn parent(&mut self) -> Result<Option<String>, Diagnostic> {
        if self.eat(Kind::In).is_some() {
            Ok(Some(self.id()?))
        } else {
            Ok(None)
        }
    }

    fn arch_title(&mut self) -> Option<String> {
        self.eat(Kind::ArchTitle)
            .map(|t| title_value(self.image(&t)))
    }

    /// `Group: "group" ID ARCH_ICON? ARCH_TITLE? ("in" ID)? EOL`.
    fn group(&mut self, start: Token, w: &mut Written) -> Result<(), Diagnostic> {
        let id = self.id()?;
        let icon = self.eat(Kind::Icon).map(|t| icon_value(self.image(&t)));
        let title = self.arch_title();
        let parent = self.parent()?;
        let range = self.since(&start);
        self.eol()?;
        w.groups.push((
            Group {
                id,
                icon,
                title,
                parent,
            },
            range,
        ));
        Ok(())
    }

    /// `Service: "service" ID (STRING | ARCH_ICON)? ARCH_TITLE? ("in" ID)? EOL`.
    fn service(&mut self, start: Token, w: &mut Written) -> Result<(), Diagnostic> {
        let id = self.id()?;
        let (mut icon, mut icon_text) = (None, None);
        if let Some(t) = self.eat(Kind::Str) {
            icon_text = Some(convert_string(self.image(&t)));
        } else if let Some(t) = self.eat(Kind::Icon) {
            icon = Some(icon_value(self.image(&t)));
        }
        let title = self.arch_title();
        let parent = self.parent()?;
        let range = self.since(&start);
        self.eol()?;
        w.services.push((
            Node {
                id,
                kind: NodeKind::Service {
                    icon,
                    icon_text,
                    title,
                },
                parent,
            },
            range,
        ));
        Ok(())
    }

    /// `Junction: "junction" ID ("in" ID)? EOL`.
    fn junction(&mut self, start: Token, w: &mut Written) -> Result<(), Diagnostic> {
        let id = self.id()?;
        let parent = self.parent()?;
        let range = self.since(&start);
        self.eol()?;
        w.junctions.push((
            Node {
                id,
                kind: NodeKind::Junction,
                parent,
            },
            range,
        ));
        Ok(())
    }

    fn direction(&mut self) -> Result<Dir, Diagnostic> {
        let t = self.expect(Kind::Direction, "a direction (`L`, `R`, `T` or `B`)")?;
        Ok(Dir::from_letter(self.image(&t)).unwrap_or(Dir::L))
    }

    /// `Edge: ID ARROW_GROUP? ":" ARROW_DIRECTION ARROW_INTO? ("--" | "-" ARCH_TITLE "-")
    /// ARROW_INTO? ARROW_DIRECTION ":" ID ARROW_GROUP? EOL`.
    fn edge(&mut self, w: &mut Written) -> Result<(), Diagnostic> {
        let start = self.peek();
        let lhs_id = self.id()?;
        let lhs_group = self.eat(Kind::ArrowGroup).is_some();
        self.expect(Kind::Colon, "`:`")?;
        let lhs_dir = self.direction()?;
        let lhs_into = self.eat(Kind::ArrowInto).is_some();
        let t = self.peek();
        let title = match t.kind {
            Kind::DoubleDash => {
                self.bump();
                None
            }
            Kind::Dash => {
                self.bump();
                let t = self.expect(Kind::ArchTitle, "a title in brackets")?;
                let title = title_value(self.image(&t));
                self.expect(Kind::Dash, "`-`")?;
                Some(title)
            }
            _ => return Err(self.unexpected(&t, "`--` or `-[title]-`")),
        };
        let rhs_into = self.eat(Kind::ArrowInto).is_some();
        let rhs_dir = self.direction()?;
        self.expect(Kind::Colon, "`:`")?;
        let rhs_id = self.id()?;
        let rhs_group = self.eat(Kind::ArrowGroup).is_some();
        let range = self.since(&start);
        self.eol()?;
        w.edges.push((
            Edge {
                lhs_id,
                lhs_dir,
                lhs_into,
                lhs_group,
                rhs_id,
                rhs_dir,
                rhs_into,
                rhs_group,
                title,
            },
            range,
        ));
        Ok(())
    }

    /// `Alignment: "align" ("row" | "column") ID ID+ EOL`.
    fn alignment(&mut self, start: Token, w: &mut Written) -> Result<(), Diagnostic> {
        let t = self.peek();
        let row = match t.kind {
            Kind::Row => true,
            Kind::Column => false,
            _ => return Err(self.unexpected(&t, "`row` or `column`")),
        };
        self.bump();
        let mut members = vec![self.id()?, self.id()?];
        while self.peek().kind == Kind::Id {
            members.push(self.id()?);
        }
        let range = self.since(&start);
        self.eol()?;
        w.hint_members += members.len();
        w.hints.push((LayoutHint { row, members }, range));
        Ok(())
    }

    fn check_limits(&self, w: &Written, t: &Token) -> Result<(), Diagnostic> {
        let nodes = w.groups.len() + w.services.len() + w.junctions.len();
        if nodes > NODE_LIMIT {
            return Err(Diagnostic::error(
                "NODE_LIMIT",
                format!("The diagram has more than {NODE_LIMIT} services, junctions and groups."),
                self.range(t),
            ));
        }
        let edges = w.edges.len() + w.hint_members;
        if edges > EDGE_LIMIT {
            return Err(Diagnostic::error(
                "EDGE_LIMIT",
                format!("The diagram has more than {EDGE_LIMIT} edges and aligned nodes."),
                self.range(t),
            ));
        }
        Ok(())
    }

    /// `Architecture: NEWLINE* "architecture-beta" (NEWLINE | TitleAndAccessibilities |
    /// Statement)*`.
    fn architecture(&mut self, model: &mut ArchitectureModel) -> Result<Written, Diagnostic> {
        while self.peek().kind == Kind::Newline {
            self.bump();
        }
        self.expect(Kind::Header, "`architecture-beta`")?;
        let (mut title, mut acc_title, mut acc_descr) = (None, None, None);
        let mut w = Written::default();
        loop {
            let t = self.peek();
            match t.kind {
                Kind::Eof => break,
                Kind::Newline => {
                    self.bump();
                }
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
                    self.eol()?;
                }
                Kind::Group => {
                    self.bump();
                    self.group(t, &mut w)?;
                }
                Kind::Service => {
                    self.bump();
                    self.service(t, &mut w)?;
                }
                Kind::Junction => {
                    self.bump();
                    self.junction(t, &mut w)?;
                }
                Kind::Align => {
                    self.bump();
                    self.alignment(t, &mut w)?;
                }
                Kind::Id => self.edge(&mut w)?,
                _ => {
                    return Err(self.unexpected(
                        &t,
                        "`group`, `service`, `junction`, `align`, an edge, `title`, `accTitle` \
                         or `accDescr`",
                    ));
                }
            }
            self.check_limits(&w, &t)?;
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
        Ok(w)
    }
}

/// `populateDb`: groups, services, junctions, edges, then hints.
fn populate(w: Written, model: ArchitectureModel) -> Result<ArchitectureModel, Diagnostic> {
    let mut db = Db::new(model);
    for (g, range) in w.groups {
        db.add_group(g, range)?;
    }
    for (n, range) in w.services.into_iter().chain(w.junctions) {
        db.add_node(n, range)?;
    }
    for (e, range) in w.edges {
        db.add_edge(e, range)?;
    }
    for (h, range) in w.hints {
        db.add_hint(h, range)?;
    }
    Ok(db.model)
}

/// Parses an architecture diagram. Problems are error diagnostics; the model is `None` when
/// there is one. Without `pre`, the source is preprocessed here and the preprocessor's
/// diagnostics come first.
pub fn parse(
    src: &str,
    pre: Option<&Preprocessed>,
) -> (Option<ArchitectureModel>, Vec<Diagnostic>) {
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
    let mut model = ArchitectureModel::default();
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
    match p.architecture(&mut model).and_then(|w| populate(w, model)) {
        Ok(m) => (Some(m), diagnostics),
        Err(d) => {
            diagnostics.push(d);
            (None, diagnostics)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(src: &str) -> ArchitectureModel {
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
    fn reads_statements() {
        let m = model(
            "architecture-beta\n group g(cloud)[\"G\"]\n service a(database)[A] in g\n \
             service b \"txt\"\n junction j\n a:L <-[x]-> R:b\n align row a b\n",
        );
        assert_eq!(m.groups[0].title.as_deref(), Some("G"));
        assert_eq!(m.nodes.len(), 3);
        assert_eq!(
            m.nodes[1].kind,
            NodeKind::Service {
                icon: None,
                icon_text: Some("txt".into()),
                title: None
            }
        );
        assert_eq!(m.edges[0].title.as_deref(), Some("x"));
        assert!(m.edges[0].lhs_into && m.edges[0].rhs_into);
        assert!(m.hints[0].row);
    }

    #[test]
    fn titles() {
        assert_eq!(title_value("[ a ]"), "a");
        assert_eq!(title_value(r#"[" a\"b "]"#), "a\"b");
        assert_eq!(title_value(r#"["]"#), "");
        assert_eq!(icon_value("(aws:s3)"), "aws:s3");
    }

    #[test]
    fn errors() {
        for (src, code) in [
            ("architecture-beta\nservice a\nservice a", "ARCHITECTURE_DB"),
            ("architecture-beta\nservice a in g", "ARCHITECTURE_DB"),
            (
                "architecture-beta\ngroup g\nservice a\na:L -- R:g",
                "ARCHITECTURE_DB",
            ),
            ("architecture-beta\nservice Lambda", "UNEXPECTED"),
            ("architecture-beta\nservice a\nalign row a", "UNEXPECTED"),
            (
                "architecture-beta\nservice a\nservice b\nalign row a a",
                "ARCHITECTURE_DB",
            ),
            ("architecture-beta\nservice a.b", "UNEXPECTED_CHARACTER"),
        ] {
            assert_eq!(error(src), code, "{src}");
        }
    }
}
