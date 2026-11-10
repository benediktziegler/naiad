// Ported from mermaid 12.3.0, `src/diagrams/usecase/parser/usecase.parser.ts` (a Chevrotain 13
// `CstParser`, LL(3)).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The use case grammar. Chevrotain decides every alternative, option and repetition by the
//! next tokens alone (up to three), computed from the rule's own content, and never backtracks:
//! a repetition whose first tokens match is entered even when the rest then fails (`@{ a: b,`
//! and two line breaks start another property). Each decision below tests the token paths
//! Chevrotain computes for it (`conformance/experimental/tools` can print them). Error
//! recovery is off, so the first mismatch fails the parse.

use naiad_core::preprocess::{Preprocessed, diagram_start, is_space, preprocess};
use naiad_core::v12::{clean, drop_continuation_indents, encode_entities};
use naiad_core::{Diagnostic, Range};
use naiad_marked::html::purify;

use crate::lexer::{Kind, Token, lex};
use crate::model::{BuildError, EDGE_LIMIT, Limit, NODE_LIMIT, UsecaseModel, build};

/// How deep the parser may nest. The grammar does not nest, so this only guards the stack.
const LIMIT_STEPS: usize = 1 << 24;

/// A parse failure: the index of the token where it happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fail {
    /// The token the parser did not expect.
    pub at: usize,
}

/// A label written in brackets, or a string standing for a node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabelAst {
    /// A quoted string (plain or markdown).
    Str(Token),
    /// Unquoted text: from the first token's start to the last one's end.
    Text(usize, usize),
}

/// A node's name: an identifier with an optional label, or a string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NameAst {
    /// The identifier or the string.
    pub token: Token,
    /// The label in `(…)` or `[…]`.
    pub label: Option<LabelAst>,
    /// The label was in `[…]` (a rectangular use case).
    pub bracket: bool,
}

/// A metadata property, `key: value`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PropAst {
    /// The key (identifier or plain string).
    pub key: Token,
    /// The value (identifier, plain string, `true` or `false`).
    pub value: Token,
}

/// `@{ … }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetadataAst {
    /// The properties, in order.
    pub props: Vec<PropAst>,
}

/// An actor item or an entity: a name with its metadata, stereotype and classes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemAst {
    /// The name.
    pub name: NameAst,
    /// `@{ … }`.
    pub metadata: Option<MetadataAst>,
    /// The stereotype's text token.
    pub stereotype: Option<Token>,
    /// The class names after `:::`.
    pub classes: Vec<Token>,
}

/// An edge label before the rest of an arrow.
pub type EdgeLabelAst = LabelAst;

/// An arrow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArrowAst {
    /// `..>:include` or `..>:extend` (the keyword token).
    Semantic(Token),
    /// `--|>`.
    Generalization,
    /// `-->` (the token).
    Forward(Token),
    /// `<--`, or `<-- label --` (the label and the closing token).
    Backward(Token, Option<(EdgeLabelAst, Token)>),
    /// `--`, or `-- label -->` (`--`, `--o`, `--x`).
    Markerless(Token, Option<(EdgeLabelAst, Token)>),
    /// `--o`.
    ForwardCircle,
    /// `o--`, or `o-- label --`.
    BackwardCircle(Option<EdgeLabelAst>),
    /// `--x`.
    ForwardCross,
    /// `x--`, or `x-- label --`.
    BackwardCross(Option<EdgeLabelAst>),
}

/// The relation after a source: an optional `id@`, the arrow and the target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TailAst {
    /// The explicit edge id.
    pub explicit: Option<Token>,
    /// The arrow.
    pub arrow: ArrowAst,
    /// The target.
    pub target: ItemAst,
}

/// An element of a system boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoundaryElementAst {
    /// `actor a, b`.
    Actors(Vec<ItemAst>),
    /// A use case.
    Entity(ItemAst),
}

/// A statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StmtAst {
    /// `accTitle: …` (the token).
    AccTitle(Token),
    /// `accDescr: …` or `accDescr { … }` (the token).
    AccDescr(Token),
    /// `direction X` (the direction token).
    Direction(Token),
    /// `actor a, b` or `actor a --> b`.
    Actor(Vec<ItemAst>, Option<TailAst>),
    /// `systemBoundary … end`.
    Boundary {
        /// The boundary's name.
        name: NameAst,
        /// Its metadata.
        metadata: Option<MetadataAst>,
        /// Its classes.
        classes: Vec<Token>,
        /// What it holds.
        content: Vec<BoundaryElementAst>,
    },
    /// `note for x label`.
    Note(Token, LabelAst),
    /// `json id @{…}`: the declaration, the object and the classes.
    Json(Token, Token, Vec<Token>),
    /// `classDef a,b styles`.
    ClassDef(Vec<Token>, Vec<(usize, usize)>),
    /// `class a,b c,d`: every identifier.
    Class(Vec<Token>),
    /// `style a styles`.
    Style(Token, Vec<(usize, usize)>),
    /// `x@{ … }`.
    MetadataAssignment(Token, MetadataAst),
    /// A use case or a relation.
    Entity(ItemAst, Option<TailAst>),
}

/// The parser: the tokens and where it is.
struct Parser<'a> {
    text: &'a str,
    tokens: &'a [Token],
    pos: usize,
    steps: usize,
}

type R<T> = Result<T, Fail>;

impl<'a> Parser<'a> {
    /// The `k`th token ahead (`k` ≥ 1), `EOF` past the end.
    fn la(&self, k: usize) -> Kind {
        self.tok(k).kind
    }

    fn tok(&self, k: usize) -> Token {
        let last = self.tokens.len() - 1;
        self.tokens[(self.pos + k - 1).min(last)]
    }

    fn fail<T>(&self) -> R<T> {
        Err(Fail {
            at: self.pos.min(self.tokens.len() - 1),
        })
    }

    fn consume(&mut self, kind: Kind) -> R<Token> {
        self.steps += 1;
        if self.steps > LIMIT_STEPS {
            return self.fail();
        }
        let t = self.tok(1);
        if t.kind != kind {
            return self.fail();
        }
        self.pos += 1;
        Ok(t)
    }

    /// Consumes the next token if `ok` accepts its type.
    fn consume_if(&mut self, ok: impl Fn(Kind) -> bool) -> R<Token> {
        let t = self.tok(1);
        if !ok(t.kind) {
            return self.fail();
        }
        self.consume(t.kind)
    }

    /// Whether the next tokens match `path` (Chevrotain's path matching).
    fn path(&self, path: &[Kind]) -> bool {
        path.iter().enumerate().all(|(i, &k)| self.la(i + 1) == k)
    }

    /// `lineEnd`: a line break or the end.
    fn line_end(&mut self) -> R<()> {
        match self.la(1) {
            Kind::NewLine => self.consume(Kind::NewLine).map(drop),
            Kind::Eof => {
                // Consuming EOF does not move past it.
                self.pos = self.pos.min(self.tokens.len() - 1);
                Ok(())
            }
            _ => self.fail(),
        }
    }

    fn start(&mut self) -> R<Vec<StmtAst>> {
        self.consume(Kind::Usecase)?;
        self.line_end()?;
        let mut out = Vec::new();
        use Kind::*;
        while matches!(
            self.la(1),
            NewLine
                | Comment
                | AccTitleLine
                | AccDescrLine
                | AccDescrBlock
                | Direction
                | Actor
                | SystemBoundary
                | Note
                | JsonDeclarationStart
                | ClassDef
                | Class
                | Style
                | Identifier
                | PlainString
                | MarkdownString
        ) {
            if let Some(s) = self.line()? {
                out.push(s);
            }
        }
        if self.la(1) != Kind::Eof {
            return self.fail();
        }
        Ok(out)
    }

    fn line(&mut self) -> R<Option<StmtAst>> {
        match self.la(1) {
            Kind::NewLine => {
                self.consume(Kind::NewLine)?;
                Ok(None)
            }
            Kind::Comment => {
                self.consume(Kind::Comment)?;
                self.line_end()?;
                Ok(None)
            }
            _ => self.statement().map(Some),
        }
    }

    /// `isForbiddenPlantUmlStatement`.
    fn plantuml(&self) -> bool {
        let t = self.tok(1);
        t.kind == Kind::Identifier
            && matches!(
                self.text[t.start..t.end].to_ascii_lowercase().as_str(),
                "allowmixing" | "newpage" | "package" | "rectangle" | "skinparam"
            )
    }

    fn statement(&mut self) -> R<StmtAst> {
        use Kind::*;
        match self.la(1) {
            AccTitleLine => {
                let t = self.consume(AccTitleLine)?;
                self.line_end()?;
                return Ok(StmtAst::AccTitle(t));
            }
            AccDescrLine | AccDescrBlock => {
                let t = self.consume_if(|k| matches!(k, AccDescrLine | AccDescrBlock))?;
                self.line_end()?;
                return Ok(StmtAst::AccDescr(t));
            }
            Direction => {
                self.consume(Direction)?;
                let t = self.consume_if(|k| matches!(k, Td | Tb | Bt | Lr | Rl))?;
                self.line_end()?;
                return Ok(StmtAst::Direction(t));
            }
            Actor => return self.actor_statement(),
            SystemBoundary => return self.boundary_statement(),
            Note => {
                self.consume(Note)?;
                self.consume(For)?;
                let target = self.consume(Identifier)?;
                let label = self.node_label()?;
                self.line_end()?;
                return Ok(StmtAst::Note(target, label));
            }
            JsonDeclarationStart => {
                let start = self.consume(JsonDeclarationStart)?;
                let literal = self.consume(JsonObjectLiteral)?;
                let classes = if self.la(1) == ClassSeparator {
                    self.class_suffix()?
                } else {
                    Vec::new()
                };
                self.line_end()?;
                return Ok(StmtAst::Json(start, literal, classes));
            }
            ClassDef => {
                self.consume(ClassDef)?;
                let mut ids = vec![self.consume(Identifier)?];
                while self.la(1) == Comma {
                    self.consume(Comma)?;
                    ids.push(self.consume(Identifier)?);
                }
                let styles = self.styles()?;
                self.line_end()?;
                return Ok(StmtAst::ClassDef(ids, styles));
            }
            Class => {
                self.consume(Class)?;
                let mut ids = vec![self.consume(Identifier)?];
                while self.la(1) == Comma {
                    self.consume(Comma)?;
                    ids.push(self.consume(Identifier)?);
                }
                ids.push(self.consume(Identifier)?);
                while self.la(1) == Comma {
                    self.consume(Comma)?;
                    ids.push(self.consume(Identifier)?);
                }
                self.line_end()?;
                return Ok(StmtAst::Class(ids));
            }
            Style => {
                self.consume(Style)?;
                let target = self.consume(Identifier)?;
                let styles = self.styles()?;
                self.line_end()?;
                return Ok(StmtAst::Style(target, styles));
            }
            _ => {}
        }
        let name = matches!(self.la(1), Identifier | PlainString | MarkdownString);
        let meta_third = matches!(self.la(3), NewLine | Identifier | PlainString | RightBrace);
        // `metadataAssignmentStatement`, gated by `isMetadataAssignment`.
        if name && self.la(2) == MetadataStart && meta_third {
            let target =
                self.consume_if(|k| matches!(k, Identifier | PlainString | MarkdownString))?;
            let metadata = self.metadata()?;
            self.line_end()?;
            return Ok(StmtAst::MetadataAssignment(target, metadata));
        }
        // `entityStatement`, gated by `!isForbiddenPlantUmlStatement`.
        let second = match self.la(2) {
            LeftParen | LeftBracket => self.la(1) == Identifier,
            MetadataStart => meta_third,
            StereotypeStart | ClassSeparator | Identifier | DependencyArrow | Generalization
            | ForwardSolid | BackwardSolid | MarkerlessSolid | ForwardCircle | BackwardCircle
            | ForwardCross | BackwardCross | NewLine | Eof => true,
            _ => false,
        };
        if name && second && !self.plantuml() {
            let item = self.entity_name()?;
            let tail = if self.relation_start() {
                Some(self.relation_tail()?)
            } else {
                None
            };
            self.line_end()?;
            return Ok(StmtAst::Entity(item, tail));
        }
        self.fail()
    }

    /// The first tokens of `relationTail` (the option in `actorStatement` and
    /// `entityStatement`).
    fn relation_start(&self) -> bool {
        use Kind::*;
        matches!(
            self.la(1),
            Identifier
                | DependencyArrow
                | Generalization
                | ForwardSolid
                | BackwardSolid
                | MarkerlessSolid
                | ForwardCircle
                | BackwardCircle
                | ForwardCross
                | BackwardCross
        )
    }

    fn actor_statement(&mut self) -> R<StmtAst> {
        self.consume(Kind::Actor)?;
        let mut items = vec![self.actor_item()?];
        let mut tail = None;
        if self.la(1) == Kind::Comma {
            while self.la(1) == Kind::Comma {
                self.consume(Kind::Comma)?;
                items.push(self.actor_item()?);
            }
        } else if self.relation_start() {
            tail = Some(self.relation_tail()?);
        }
        self.line_end()?;
        Ok(StmtAst::Actor(items, tail))
    }

    /// `actorItem`: `actorName`, then metadata, stereotype and classes.
    fn actor_item(&mut self) -> R<ItemAst> {
        let name = match self.la(1) {
            Kind::Identifier => {
                let token = self.consume(Kind::Identifier)?;
                let label = if self.la(1) == Kind::LeftParen {
                    self.consume(Kind::LeftParen)?;
                    let l = self.node_label()?;
                    self.consume(Kind::RightParen)?;
                    Some(l)
                } else {
                    None
                };
                NameAst {
                    token,
                    label,
                    bracket: false,
                }
            }
            Kind::PlainString | Kind::MarkdownString => NameAst {
                token: self.consume(self.la(1))?,
                label: None,
                bracket: false,
            },
            _ => return self.fail(),
        };
        self.item_rest(name)
    }

    /// The metadata, stereotype and classes after a name.
    fn item_rest(&mut self, name: NameAst) -> R<ItemAst> {
        let metadata = if self.la(1) == Kind::MetadataStart {
            Some(self.metadata()?)
        } else {
            None
        };
        let stereotype = if self.la(1) == Kind::StereotypeStart {
            self.consume(Kind::StereotypeStart)?;
            let t = self.consume(Kind::StereotypeText)?;
            self.consume(Kind::StereotypeEnd)?;
            Some(t)
        } else {
            None
        };
        let classes = if self.la(1) == Kind::ClassSeparator {
            self.class_suffix()?
        } else {
            Vec::new()
        };
        Ok(ItemAst {
            name,
            metadata,
            stereotype,
            classes,
        })
    }

    /// `entityName` (and `systemBoundaryName`, which has no metadata after it).
    fn name_with_label(&mut self) -> R<NameAst> {
        match self.la(1) {
            Kind::Identifier => {
                let token = self.consume(Kind::Identifier)?;
                let (label, bracket) = match self.la(1) {
                    Kind::LeftParen => {
                        self.consume(Kind::LeftParen)?;
                        let l = self.node_label()?;
                        self.consume(Kind::RightParen)?;
                        (Some(l), false)
                    }
                    Kind::LeftBracket => {
                        self.consume(Kind::LeftBracket)?;
                        let l = self.node_label()?;
                        self.consume(Kind::RightBracket)?;
                        (Some(l), true)
                    }
                    _ => (None, false),
                };
                Ok(NameAst {
                    token,
                    label,
                    bracket,
                })
            }
            Kind::PlainString | Kind::MarkdownString => Ok(NameAst {
                token: self.consume(self.la(1))?,
                label: None,
                bracket: false,
            }),
            _ => self.fail(),
        }
    }

    fn entity_name(&mut self) -> R<ItemAst> {
        let name = self.name_with_label()?;
        self.item_rest(name)
    }

    /// `nodeLabel` and `edgeLabel`.
    fn node_label(&mut self) -> R<LabelAst> {
        match self.la(1) {
            Kind::PlainString | Kind::MarkdownString => {
                Ok(LabelAst::Str(self.consume(self.la(1))?))
            }
            k if k.is_label_text() => {
                let first = self.consume(k)?;
                let mut last = first;
                while self.la(1).is_label_text() {
                    last = self.consume(self.la(1))?;
                }
                Ok(LabelAst::Text(first.start, last.end))
            }
            _ => self.fail(),
        }
    }

    /// `hasLabeledRight`: label tokens, then one of `allowed`.
    fn labeled_right(&self, allowed: &[Kind]) -> bool {
        if !self.la(1).is_label() {
            return false;
        }
        let mut k = 2;
        loop {
            let kind = self.la(k);
            if allowed.contains(&kind) {
                return true;
            }
            if !kind.is_label() {
                return false;
            }
            k += 1;
        }
    }

    /// The image of the token just consumed.
    fn previous_image(&self) -> &str {
        let t = self.tokens[self.pos.saturating_sub(1)];
        &self.text[t.start..t.end]
    }

    fn relation_tail(&mut self) -> R<TailAst> {
        use Kind::*;
        let explicit = if self.la(1) == Identifier && self.la(2) == At {
            let t = self.consume(Identifier)?;
            self.consume(At)?;
            Some(t)
        } else {
            None
        };
        let arrow = match self.la(1) {
            DependencyArrow => {
                self.consume(DependencyArrow)?;
                self.consume(Colon)?;
                ArrowAst::Semantic(self.consume_if(|k| matches!(k, Include | Extend))?)
            }
            Generalization => {
                self.consume(Generalization)?;
                ArrowAst::Generalization
            }
            ForwardSolid => ArrowAst::Forward(self.consume(ForwardSolid)?),
            BackwardSolid => {
                let t = self.consume(BackwardSolid)?;
                let label =
                    if self.previous_image() == "<--" && self.labeled_right(&[MarkerlessSolid]) {
                        let l = self.node_label()?;
                        Some((l, self.consume(MarkerlessSolid)?))
                    } else {
                        None
                    };
                ArrowAst::Backward(t, label)
            }
            MarkerlessSolid => {
                let t = self.consume(MarkerlessSolid)?;
                let label = if self.previous_image() == "--"
                    && self.labeled_right(&[
                        ForwardSolid,
                        MarkerlessSolid,
                        ForwardCircle,
                        ForwardCross,
                    ]) {
                    let l = self.node_label()?;
                    let end = self.consume_if(|k| {
                        matches!(
                            k,
                            ForwardSolid | MarkerlessSolid | ForwardCircle | ForwardCross
                        )
                    })?;
                    Some((l, end))
                } else {
                    None
                };
                ArrowAst::Markerless(t, label)
            }
            ForwardCircle => {
                self.consume(ForwardCircle)?;
                ArrowAst::ForwardCircle
            }
            BackwardCircle => {
                self.consume(BackwardCircle)?;
                let label = if self.labeled_right(&[MarkerlessSolid]) {
                    let l = self.node_label()?;
                    self.consume(MarkerlessSolid)?;
                    Some(l)
                } else {
                    None
                };
                ArrowAst::BackwardCircle(label)
            }
            ForwardCross => {
                self.consume(ForwardCross)?;
                ArrowAst::ForwardCross
            }
            BackwardCross => {
                self.consume(BackwardCross)?;
                let label = if self.labeled_right(&[MarkerlessSolid]) {
                    let l = self.node_label()?;
                    self.consume(MarkerlessSolid)?;
                    Some(l)
                } else {
                    None
                };
                ArrowAst::BackwardCross(label)
            }
            _ => return self.fail(),
        };
        let target = self.entity_name()?;
        Ok(TailAst {
            explicit,
            arrow,
            target,
        })
    }

    fn metadata(&mut self) -> R<MetadataAst> {
        use Kind::*;
        self.consume(MetadataStart)?;
        while self.la(1) == NewLine {
            self.consume(NewLine)?;
        }
        let mut props = Vec::new();
        if matches!(self.la(1), Identifier | PlainString) {
            props.push(self.metadata_property()?);
            // `MANY2`: the separator and another property, entered on these paths.
            const PATHS: [&[Kind]; 12] = [
                &[Comma, Identifier],
                &[Comma, PlainString],
                &[NewLine, Comma],
                &[NewLine, Identifier],
                &[NewLine, PlainString],
                &[Comma, NewLine, NewLine],
                &[Comma, NewLine, Identifier],
                &[Comma, NewLine, PlainString],
                &[NewLine, NewLine, NewLine],
                &[NewLine, NewLine, Comma],
                &[NewLine, NewLine, Identifier],
                &[NewLine, NewLine, PlainString],
            ];
            while PATHS.iter().any(|p| self.path(p)) {
                // `metadataSeparator`.
                if self.la(1) == Comma {
                    self.consume(Comma)?;
                    while self.la(1) == NewLine {
                        self.consume(NewLine)?;
                    }
                } else {
                    self.consume(NewLine)?;
                    while self.la(1) == NewLine {
                        self.consume(NewLine)?;
                    }
                    if self.la(1) == Comma {
                        self.consume(Comma)?;
                    }
                    while self.la(1) == NewLine {
                        self.consume(NewLine)?;
                    }
                }
                props.push(self.metadata_property()?);
            }
            if self.la(1) == Comma {
                self.consume(Comma)?;
            }
            while self.la(1) == NewLine {
                self.consume(NewLine)?;
            }
        }
        self.consume(RightBrace)?;
        Ok(MetadataAst { props })
    }

    fn metadata_property(&mut self) -> R<PropAst> {
        use Kind::*;
        let key = self.consume_if(|k| matches!(k, Identifier | PlainString))?;
        self.consume(Colon)?;
        let value = self.consume_if(|k| matches!(k, Identifier | PlainString | True | False))?;
        Ok(PropAst { key, value })
    }

    fn boundary_statement(&mut self) -> R<StmtAst> {
        use Kind::*;
        self.consume(SystemBoundary)?;
        let name = self.name_with_label()?;
        let metadata = if self.la(1) == MetadataStart {
            Some(self.metadata()?)
        } else {
            None
        };
        let classes = if self.la(1) == ClassSeparator {
            self.class_suffix()?
        } else {
            Vec::new()
        };
        self.line_end()?;
        let mut content = Vec::new();
        while matches!(
            self.la(1),
            NewLine | Comment | Actor | Identifier | PlainString | MarkdownString
        ) {
            match self.la(1) {
                NewLine => {
                    self.consume(NewLine)?;
                }
                Comment => {
                    self.consume(Comment)?;
                    self.line_end()?;
                }
                Actor => {
                    self.consume(Actor)?;
                    let mut items = vec![self.actor_item()?];
                    while self.la(1) == Comma {
                        self.consume(Comma)?;
                        items.push(self.actor_item()?);
                    }
                    self.line_end()?;
                    content.push(BoundaryElementAst::Actors(items));
                }
                _ => {
                    let e = self.entity_name()?;
                    self.line_end()?;
                    content.push(BoundaryElementAst::Entity(e));
                }
            }
        }
        self.consume(End)?;
        self.line_end()?;
        Ok(StmtAst::Boundary {
            name,
            metadata,
            classes,
            content,
        })
    }

    fn class_suffix(&mut self) -> R<Vec<Token>> {
        self.consume(Kind::ClassSeparator)?;
        let mut out = vec![self.consume(Kind::Identifier)?];
        while self.la(1) == Kind::Comma {
            self.consume(Kind::Comma)?;
            out.push(self.consume(Kind::Identifier)?);
        }
        Ok(out)
    }

    /// `styles`: the spans of its values.
    fn styles(&mut self) -> R<Vec<(usize, usize)>> {
        let mut out = vec![self.style_value()?];
        while self.la(1) == Kind::Comma {
            self.consume(Kind::Comma)?;
            out.push(self.style_value()?);
        }
        Ok(out)
    }

    fn style_value(&mut self) -> R<(usize, usize)> {
        use Kind::*;
        let first = match self.la(1) {
            k if k.is_word() => self.consume(k)?,
            CssIdentifier => self.consume(CssIdentifier)?,
            MarkerlessSolid => {
                let t = self.consume(MarkerlessSolid)?;
                self.consume_if(Kind::is_word)?;
                t
            }
            _ => return self.fail(),
        };
        self.consume(Colon)?;
        let component = |k: Kind| {
            k.is_word()
                || matches!(
                    k,
                    PlainString
                        | Number
                        | HashColor
                        | CssIdentifier
                        | CssEscapedComma
                        | Dash
                        | Dot
                        | Percent
                        | CssPunctuation
                        | Colon
                        | LeftParen
                        | RightParen
                        | LeftBracket
                        | RightBracket
                        | LeftBrace
                        | RightBrace
                        | At
                        | MarkerlessSolid
                )
        };
        let mut last = self.consume_if(component)?;
        while component(self.la(1)) {
            last = self.consume(self.la(1))?;
        }
        Ok((first.start, last.end))
    }
}

/// Parses the tokens of `text` into statements.
///
/// # Errors
///
/// The token where Chevrotain would stop.
pub fn parse_tokens(text: &str, tokens: &[Token]) -> Result<Vec<StmtAst>, Fail> {
    Parser {
        text,
        tokens,
        pos: 0,
        steps: 0,
    }
    .start()
}

/// Whether `src` is a use case diagram: `usecase-beta`, then white space or the end.
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    let rest = &src[diagram_start(src, pre)..];
    rest.strip_prefix("usecase-beta")
        .is_some_and(|r| r.chars().next().is_none_or(char::is_whitespace))
}

/// Parses a use case diagram: the model, or the error v12 throws, as diagnostics.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (Option<UsecaseModel>, Vec<Diagnostic>) {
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
    // v12 parses `encodeEntities(cleaned) + "\n"`.
    let mut cleaned = encode_entities(&clean(src, pre));
    let end = cleaned.at(usize::MAX);
    cleaned.text.push('\n');
    cleaned.origin.pop();
    cleaned.origin.extend([end, end]);
    let text = cleaned.text.as_str();
    let tokens = match lex(text) {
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
    let statements = match parse_tokens(text, &tokens) {
        Ok(s) => s,
        Err(f) => {
            let t = tokens[f.at];
            let message = if t.kind == Kind::Eof {
                "Unexpected end of the diagram.".to_owned()
            } else {
                format!("Unexpected {:?}.", &text[t.start..t.end])
            };
            diagnostics.push(Diagnostic::error(
                "UNEXPECTED_TOKEN",
                message,
                cleaned.range(t.start, t.end),
            ));
            return (None, diagnostics);
        }
    };
    match build(text, &statements) {
        Ok(mut m) => {
            m.acc_title = purify(&m.acc_title).trim_start_matches(is_space).to_owned();
            m.acc_descr = drop_continuation_indents(&purify(&m.acc_descr));
            (Some(m), diagnostics)
        }
        Err(BuildError::Model(e)) => {
            diagnostics.push(Diagnostic::error(
                "USECASE_INVALID",
                format!("{}.", e.message),
                cleaned.range(e.span.0, e.span.1),
            ));
            (None, diagnostics)
        }
        Err(BuildError::Limit(Limit::Nodes)) => {
            diagnostics.push(Diagnostic::error(
                "NODE_LIMIT",
                format!("A use case diagram has at most {NODE_LIMIT} nodes."),
                Range::default(),
            ));
            (None, diagnostics)
        }
        Err(BuildError::Limit(Limit::Edges)) => {
            diagnostics.push(Diagnostic::error(
                "EDGE_LIMIT",
                format!("A use case diagram has at most {EDGE_LIMIT} relationships."),
                Range::default(),
            ));
            (None, diagnostics)
        }
    }
}
