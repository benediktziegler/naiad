// Ported from @mermaid-js/parser 2.0.1, `src/language/wardley/wardley.langium` (as its
// generated grammar has it) and `src/language/wardley/valueConverter.ts`, and from mermaid
// 12.3.0, `src/diagrams/wardley/wardleyParser.ts`, `wardleyDetector.ts` and
// `src/diagrams/common/populateCommonDb.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The wardley parser. Mermaid 12 parses with Langium; any lexer or parser error fails the
//! map, and so does a coordinate outside 0 to 100 (or 0 to 1) or a pipeline whose parent is
//! not a node. The statements are then applied kind by kind, as v12's `populateDb` does:
//! anchors, components, notes, pipelines, links, trends, annotations, accelerators.

use naiad_core::preprocess::{Preprocessed, diagram_start, is_space, js_trim, preprocess};
use naiad_core::v12::langium::{Common, common_value, convert_string};
use naiad_core::v12::{Cleaned, clean, drop_continuation_indents, encode_entities};
use naiad_core::{Diagnostic, Range};
use naiad_marked::html::purify;

use crate::lexer::{Kind, Token, lex};
use crate::model::{
    Annotation, Builder, Flow, Link, NewNode, Placed, Strategy, Trend, WardleyModel,
};

/// Whether `src` is a wardley map, as v12's detector sees it (`/^\s*wardley-beta/i`).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..]
        .get(..12)
        .is_some_and(|s| s.eq_ignore_ascii_case("wardley-beta"))
}

fn describe(kind: Kind) -> &'static str {
    match kind {
        Kind::LBracket => "`[`",
        Kind::Comma => "`,`",
        Kind::RBracket => "`]`",
        Kind::At => "`@`",
        Kind::Slash => "`/`",
        Kind::LParen => "`(`",
        Kind::RParen => "`)`",
        Kind::Minus => "`-`",
        Kind::LBrace => "`{`",
        Kind::RBrace => "`}`",
        Kind::Number => "a decimal number",
        Kind::Arrow => "`->`",
        Kind::LinkPort => "a link port",
        Kind::LinkArrow => "a link arrow",
        Kind::LinkLabel => "a link label",
        Kind::Strategy => "a strategy",
        Kind::KwWardley => "`wardley-beta`",
        Kind::KwSize => "`size`",
        Kind::KwEvolution => "`evolution`",
        Kind::KwAnchor => "`anchor`",
        Kind::KwComponent => "`component`",
        Kind::KwLabel => "`label`",
        Kind::KwInertia => "`inertia`",
        Kind::KwEvolve => "`evolve`",
        Kind::KwPipeline => "`pipeline`",
        Kind::KwNote => "`note`",
        Kind::KwAnnotations => "`annotations`",
        Kind::KwAnnotation => "`annotation`",
        Kind::KwAccelerator => "`accelerator`",
        Kind::KwDeaccelerator => "`deaccelerator`",
        Kind::Name => "a name",
        Kind::AccDescr => "`accDescr`",
        Kind::AccTitle => "`accTitle`",
        Kind::Title => "`title`",
        Kind::Int => "an integer",
        Kind::Str => "a string",
        Kind::Id => "an id",
        Kind::Newline => "a line break",
        Kind::Eof => "the end of the text",
    }
}

/// A number and where it is.
#[derive(Clone, Copy)]
struct Num {
    value: f64,
    range: Range,
}

/// A label offset: `label [x, y]`, the signs applied.
type Offset = Option<(f64, f64)>;

struct Stage {
    name: String,
    boundary: Option<f64>,
    second: Option<String>,
}

struct Component {
    name: String,
    visibility: Num,
    evolution: Num,
    label: Offset,
    strategy: Option<Strategy>,
    inertia: bool,
}

struct PipelineComponent {
    name: String,
    evolution: Num,
    label: Offset,
}

struct LinkAst {
    from: String,
    from_port: Option<String>,
    arrow: Option<String>,
    to: String,
    to_port: Option<String>,
    label: Option<String>,
}

/// A name and two coordinates: anchors, notes, accelerators, deaccelerators.
struct At {
    name: String,
    first: Num,
    second: Num,
}

/// What the grammar reads, before `populateDb` applies it.
#[derive(Default)]
struct Ast {
    title: Option<String>,
    acc_title: Option<String>,
    acc_descr: Option<String>,
    size: Option<(f64, f64)>,
    evolution: Option<Vec<Stage>>,
    anchors: Vec<At>,
    components: Vec<Component>,
    links: Vec<LinkAst>,
    evolves: Vec<(String, Num)>,
    pipelines: Vec<(String, Range, Vec<PipelineComponent>)>,
    notes: Vec<At>,
    annotations: Vec<(Num, Num)>,
    annotation: Vec<(f64, Num, Num, String)>,
    accelerators: Vec<At>,
    deaccelerators: Vec<At>,
}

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

    fn peek2(&self) -> Token {
        self.tokens[(self.at + 1).min(self.tokens.len() - 1)]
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

    fn expect(&mut self, kind: Kind) -> Result<Token, Diagnostic> {
        let t = self.peek();
        if t.kind == kind {
            Ok(self.bump())
        } else {
            Err(self.unexpected(&t, describe(kind)))
        }
    }

    fn eat(&mut self, kind: Kind) -> bool {
        let hit = self.peek().kind == kind;
        if hit {
            self.bump();
        }
        hit
    }

    fn newlines(&mut self) {
        while self.peek().kind == Kind::Newline {
            self.bump();
        }
    }

    /// `EOL: NEWLINE+ | EOF`.
    fn eol(&mut self) -> Result<(), Diagnostic> {
        let t = self.peek();
        match t.kind {
            Kind::Newline => {
                self.newlines();
                Ok(())
            }
            Kind::Eof => Ok(()),
            _ => Err(self.unexpected(&t, "the end of the line")),
        }
    }

    /// `STRING | ID | NAME_WITH_SPACES`, converted.
    fn name(&mut self) -> Result<String, Diagnostic> {
        let t = self.peek();
        match t.kind {
            Kind::Str => {
                self.bump();
                Ok(convert_string(self.image(&t)))
            }
            Kind::Id | Kind::Name => {
                self.bump();
                Ok(self.image(&t).to_owned())
            }
            _ => Err(self.unexpected(&t, "a name")),
        }
    }

    fn num(&mut self, kind: Kind) -> Result<Num, Diagnostic> {
        let t = self.expect(kind)?;
        Ok(Num {
            value: self.image(&t).parse().unwrap_or(f64::INFINITY),
            range: self.range(&t),
        })
    }

    /// `CoordinateValue: WARDLEY_NUMBER | INT`.
    fn coordinate(&mut self) -> Result<Num, Diagnostic> {
        match self.peek().kind {
            Kind::Int => self.num(Kind::Int),
            _ => self.num(Kind::Number),
        }
    }

    /// `"[" a "," b "]"`.
    fn pair(
        &mut self,
        f: fn(&mut Self) -> Result<Num, Diagnostic>,
    ) -> Result<(Num, Num), Diagnostic> {
        self.expect(Kind::LBracket)?;
        let a = f(self)?;
        self.expect(Kind::Comma)?;
        let b = f(self)?;
        self.expect(Kind::RBracket)?;
        Ok((a, b))
    }

    fn decimal(&mut self) -> Result<Num, Diagnostic> {
        self.num(Kind::Number)
    }

    /// `Label: KW_LABEL "[" "-"? INT "," "-"? INT "]"`, if there is one.
    fn label(&mut self) -> Result<Offset, Diagnostic> {
        if !self.eat(Kind::KwLabel) {
            return Ok(None);
        }
        self.expect(Kind::LBracket)?;
        let neg = self.eat(Kind::Minus);
        let x = self.num(Kind::Int)?.value;
        self.expect(Kind::Comma)?;
        let neg_y = self.eat(Kind::Minus);
        let y = self.num(Kind::Int)?.value;
        self.expect(Kind::RBracket)?;
        let sign = |n: bool| if n { -1.0 } else { 1.0 };
        Ok(Some((sign(neg) * x, sign(neg_y) * y)))
    }

    /// `name "[" NUM "," NUM "]" EOL`, after its keyword.
    fn placed(&mut self) -> Result<At, Diagnostic> {
        let name = self.name()?;
        let (first, second) = self.pair(Self::decimal)?;
        self.eol()?;
        Ok(At {
            name,
            first,
            second,
        })
    }

    /// `EvolutionStage: name ("@" NUM)? ("/" name)?`.
    fn stage(&mut self) -> Result<Stage, Diagnostic> {
        let name = self.name()?;
        let boundary = if self.eat(Kind::At) {
            Some(self.decimal()?.value)
        } else {
            None
        };
        let second = if self.eat(Kind::Slash) {
            Some(self.name()?)
        } else {
            None
        };
        Ok(Stage {
            name,
            boundary,
            second,
        })
    }

    fn optional(&mut self, kind: Kind) -> Option<String> {
        let t = self.peek();
        (t.kind == kind).then(|| {
            self.bump();
            self.image(&t).to_owned()
        })
    }

    /// `Wardley: NEWLINE* KW_WARDLEY (NEWLINE | TitleAndAccessibilities | Statement)*`.
    fn wardley(&mut self, ast: &mut Ast) -> Result<(), Diagnostic> {
        self.newlines();
        self.expect(Kind::KwWardley)?;
        loop {
            let t = self.peek();
            match t.kind {
                Kind::Eof => return Ok(()),
                Kind::Newline => {
                    self.bump();
                }
                Kind::Title | Kind::AccTitle | Kind::AccDescr => {
                    self.bump();
                    let (common, slot) = match t.kind {
                        Kind::Title => (Common::Title, &mut ast.title),
                        Kind::AccTitle => (Common::AccTitle, &mut ast.acc_title),
                        _ => (Common::AccDescr, &mut ast.acc_descr),
                    };
                    *slot = Some(common_value(common, &self.text[t.span.0..t.span.1]));
                    self.eol()?;
                }
                Kind::KwSize => {
                    self.bump();
                    let (w, h) = self.pair(|p| p.num(Kind::Int))?;
                    self.eol()?;
                    ast.size = Some((w.value, h.value));
                }
                Kind::KwEvolution => {
                    self.bump();
                    let mut stages = vec![self.stage()?];
                    self.expect(Kind::Arrow)?;
                    stages.push(self.stage()?);
                    while self.eat(Kind::Arrow) {
                        stages.push(self.stage()?);
                    }
                    self.eol()?;
                    ast.evolution = Some(stages);
                }
                Kind::KwAnchor => {
                    self.bump();
                    let a = self.placed()?;
                    ast.anchors.push(a);
                }
                Kind::KwComponent => {
                    self.bump();
                    let name = self.name()?;
                    let (visibility, evolution) = self.pair(Self::decimal)?;
                    let label = self.label()?;
                    let mut strategy = None;
                    if self.peek().kind == Kind::LParen && self.peek2().kind == Kind::Strategy {
                        self.bump();
                        let s = self.bump();
                        strategy = Strategy::parse(self.image(&s));
                        self.expect(Kind::RParen)?;
                    }
                    let mut inertia = false;
                    if self.eat(Kind::KwInertia) {
                        inertia = true;
                    } else if self.peek().kind == Kind::LParen
                        && self.peek2().kind == Kind::KwInertia
                    {
                        self.bump();
                        self.bump();
                        self.expect(Kind::RParen)?;
                        inertia = true;
                    }
                    self.eol()?;
                    ast.components.push(Component {
                        name,
                        visibility,
                        evolution,
                        label,
                        strategy,
                        inertia,
                    });
                }
                Kind::KwEvolve => {
                    self.bump();
                    let name = self.name()?;
                    let target = self.decimal()?;
                    self.eol()?;
                    ast.evolves.push((name, target));
                }
                // `Pipeline: KW_PIPELINE name "{" NEWLINE+ PipelineComponent+ "}" EOL`.
                Kind::KwPipeline => {
                    self.bump();
                    let parent_token = self.peek();
                    let parent = self.name()?;
                    let range = self.range(&parent_token);
                    self.expect(Kind::LBrace)?;
                    self.expect(Kind::Newline)?;
                    self.newlines();
                    let mut components = Vec::new();
                    loop {
                        // `PipelineComponent: KW_COMPONENT name "[" NUM "]" Label? EOL`.
                        self.expect(Kind::KwComponent)?;
                        let name = self.name()?;
                        self.expect(Kind::LBracket)?;
                        let evolution = self.decimal()?;
                        self.expect(Kind::RBracket)?;
                        let label = self.label()?;
                        self.eol()?;
                        components.push(PipelineComponent {
                            name,
                            evolution,
                            label,
                        });
                        if self.peek().kind != Kind::KwComponent {
                            break;
                        }
                    }
                    self.expect(Kind::RBrace)?;
                    self.eol()?;
                    ast.pipelines.push((parent, range, components));
                }
                Kind::KwNote => {
                    self.bump();
                    let s = self.expect(Kind::Str)?;
                    let name = convert_string(self.image(&s));
                    let (first, second) = self.pair(Self::decimal)?;
                    self.eol()?;
                    ast.notes.push(At {
                        name,
                        first,
                        second,
                    });
                }
                Kind::KwAnnotations => {
                    self.bump();
                    let xy = self.pair(Self::coordinate)?;
                    self.eol()?;
                    ast.annotations.push(xy);
                }
                Kind::KwAnnotation => {
                    self.bump();
                    let number = self.num(Kind::Int)?.value;
                    self.expect(Kind::Comma)?;
                    let (x, y) = self.pair(Self::coordinate)?;
                    let s = self.expect(Kind::Str)?;
                    let text = convert_string(self.image(&s));
                    self.eol()?;
                    ast.annotation.push((number, x, y, text));
                }
                Kind::KwAccelerator => {
                    self.bump();
                    let a = self.placed()?;
                    ast.accelerators.push(a);
                }
                Kind::KwDeaccelerator => {
                    self.bump();
                    let a = self.placed()?;
                    ast.deaccelerators.push(a);
                }
                // `Link: name LINK_PORT? (LINK_ARROW | ARROW)? name LINK_PORT? LINK_LABEL? EOL`.
                Kind::Str | Kind::Id | Kind::Name => {
                    let from = self.name()?;
                    let from_port = self.optional(Kind::LinkPort);
                    let arrow = self
                        .optional(Kind::LinkArrow)
                        .or_else(|| self.optional(Kind::Arrow));
                    let to = self.name()?;
                    let to_port = self.optional(Kind::LinkPort);
                    // The value converter drops the `;` and trims.
                    let label = self
                        .optional(Kind::LinkLabel)
                        .map(|l| js_trim(&l[1..]).to_owned());
                    self.eol()?;
                    ast.links.push(LinkAst {
                        from,
                        from_port,
                        arrow,
                        to,
                        to_port,
                        label,
                    });
                }
                _ => return Err(self.unexpected(&t, "a statement")),
            }
        }
    }
}

/// `toPercent`: a value up to 1 is a fraction, otherwise a percentage; it must end up within
/// 0 to 100.
fn percent(n: Num, what: &str) -> Result<f64, Diagnostic> {
    let v = if n.value <= 1.0 {
        n.value * 100.0
    } else {
        n.value
    };
    if (0.0..=100.0).contains(&v) {
        Ok(v)
    } else {
        Err(Diagnostic::error(
            "WARDLEY_COORDINATE",
            format!(
                "{what} must be between 0-1 (decimal) or 0-100 (percentage). Received: {}",
                naiad_core::jsnum::to_string(n.value)
            ),
            n.range,
        ))
    }
}

/// `toCoordinates(visibility, evolution)`: (x, y) = (evolution, visibility) as percentages.
fn coordinates(visibility: Num, evolution: Num, what: &str) -> Result<(f64, f64), Diagnostic> {
    Ok((
        percent(evolution, &format!("{what} evolution"))?,
        percent(visibility, &format!("{what} visibility"))?,
    ))
}

fn flow_from_port(port: Option<&str>) -> Option<Flow> {
    match port? {
        "+<>" => Some(Flow::Bidirectional),
        "+<" => Some(Flow::Backward),
        "+>" => Some(Flow::Forward),
        _ => None,
    }
}

/// `extractFlowFromArrow`: the flow and label of a `+'label'>` arrow.
fn flow_from_arrow(arrow: Option<&str>) -> (Option<Flow>, Option<String>) {
    let Some(arrow) = arrow.filter(|a| a.starts_with('+')) else {
        return (None, None);
    };
    let label = arrow
        .strip_prefix("+'")
        .and_then(|r| r.find('\'').map(|e| r[..e].to_owned()));
    let flow = if arrow.contains("<>") {
        Some(Flow::Bidirectional)
    } else if arrow.contains('<') {
        Some(Flow::Backward)
    } else if arrow.contains('>') {
        Some(Flow::Forward)
    } else {
        None
    };
    (flow, label)
}

/// `populateDb`.
fn populate(ast: Ast, pre: &Preprocessed) -> Result<WardleyModel, Diagnostic> {
    let mut b = Builder::default();
    let m = &mut b.model;
    // The front matter's title, then what `populateCommonDb` sets (what is not empty).
    if let Some(title) = pre.front_matter.as_ref().and_then(|fm| fm.title.as_ref()) {
        m.title = purify(title);
    }
    if let Some(d) = ast.acc_descr.filter(|s| !s.is_empty()) {
        m.acc_descr = drop_continuation_indents(&purify(&d));
    }
    if let Some(t) = ast.acc_title.filter(|s| !s.is_empty()) {
        m.acc_title = purify(&t).trim_start_matches(is_space).to_owned();
    }
    if let Some(t) = ast.title.filter(|s| !s.is_empty()) {
        m.title = purify(&t);
    }
    m.size = ast.size;
    if let Some(stages) = ast.evolution {
        m.stage_boundaries = Some(stages.iter().filter_map(|s| s.boundary).collect());
        m.stages = Some(
            stages
                .iter()
                .map(|s| match &s.second {
                    Some(second) => format!("{} / {}", js_trim(&s.name), js_trim(second)),
                    None => js_trim(&s.name).to_owned(),
                })
                .collect(),
        );
    }
    for a in ast.anchors {
        let (x, y) = coordinates(a.first, a.second, &format!("Anchor \"{}\"", a.name))?;
        b.add_node(NewNode {
            id: a.name.clone(),
            label: a.name,
            x,
            y,
            class_name: "anchor",
            label_offset_x: None,
            label_offset_y: None,
            inertia: false,
            source_strategy: None,
        });
    }
    for c in ast.components {
        let (x, y) = coordinates(
            c.visibility,
            c.evolution,
            &format!("Component \"{}\"", c.name),
        )?;
        b.add_node(NewNode {
            id: c.name.clone(),
            label: c.name,
            x,
            y,
            class_name: "component",
            label_offset_x: c.label.map(|l| l.0),
            label_offset_y: c.label.map(|l| l.1),
            inertia: c.inertia,
            source_strategy: c.strategy,
        });
    }
    for n in ast.notes {
        let (x, y) = coordinates(n.first, n.second, &format!("Note \"{}\"", n.name))?;
        b.model.notes.push(Placed { text: n.name, x, y });
    }
    for (parent, range, components) in ast.pipelines {
        let Some(parent_y) = b.node(&parent).map(|n| n.y) else {
            return Err(Diagnostic::error(
                "WARDLEY_PIPELINE_PARENT",
                format!(
                    "Pipeline \"{parent}\" must reference an existing component with coordinates."
                ),
                range,
            ));
        };
        b.start_pipeline(&parent);
        for c in components {
            let id = format!("{parent}_{}", c.name);
            let x = percent(
                c.evolution,
                &format!("Pipeline component \"{}\" evolution", c.name),
            )?;
            b.add_node(NewNode {
                id: id.clone(),
                label: c.name,
                x,
                y: parent_y,
                class_name: "pipeline-component",
                label_offset_x: c.label.map(|l| l.0),
                label_offset_y: c.label.map(|l| l.1),
                inertia: false,
                source_strategy: None,
            });
            b.add_pipeline_component(&parent, &id);
        }
    }
    for l in ast.links {
        let arrow = l.arrow.as_deref();
        let dashed = arrow.is_some_and(|a| a.contains("-.->") || a.contains(".-."));
        let (arrow_flow, flow_label) = flow_from_arrow(arrow);
        let flow = flow_from_port(l.from_port.as_deref())
            .or_else(|| flow_from_port(l.to_port.as_deref()))
            .or(arrow_flow);
        let link = Link {
            source: b.resolve(&l.from),
            target: b.resolve(&l.to),
            dashed,
            label: flow_label.or(l.label),
            flow,
        };
        b.model.links.push(link);
    }
    for (name, target) in ast.evolves {
        if let Some(y) = b.node(&name).map(|n| n.y) {
            let target_x = percent(target, &format!("Evolve target for \"{name}\""))?;
            b.add_trend(Trend {
                node_id: name,
                target_x,
                target_y: y,
            });
        }
    }
    if let Some(&(x, y)) = ast.annotations.first() {
        b.model.annotations_box = Some(coordinates(x, y, "Annotations box")?);
    }
    for (number, x, y, text) in ast.annotation {
        let what = format!("Annotation {}", naiad_core::jsnum::to_string(number));
        let at = coordinates(x, y, &what)?;
        b.model.annotations.push(Annotation {
            number,
            coordinates: vec![at],
            text,
        });
    }
    for (list, what) in [
        (ast.accelerators, "Accelerator"),
        (ast.deaccelerators, "Deaccelerator"),
    ] {
        for a in list {
            let (x, y) = coordinates(a.first, a.second, &format!("{what} \"{}\"", a.name))?;
            let placed = Placed { text: a.name, x, y };
            if what == "Accelerator" {
                b.model.accelerators.push(placed);
            } else {
                b.model.deaccelerators.push(placed);
            }
        }
    }
    Ok(b.model)
}

/// Parses a wardley map. Problems are error diagnostics; the model is `None` when there is
/// one. Without `pre`, the source is preprocessed here and the preprocessor's diagnostics come
/// first.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (Option<WardleyModel>, Vec<Diagnostic>) {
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
    let text = cleaned.text.clone();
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
    let mut ast = Ast::default();
    if let Err(d) = p.wardley(&mut ast) {
        diagnostics.push(d);
        return (None, diagnostics);
    }
    match populate(ast, pre) {
        Ok(model) => (Some(model), diagnostics),
        Err(d) => {
            diagnostics.push(d);
            (None, diagnostics)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses() {
        let (m, d) = parse(
            "wardley-beta\nanchor U [0.9, 0.5]\ncomponent A [0.5, 0.25] label [-3, 4] (buy)\n\
             U +'pay'> A\nevolve A 0.8\n",
            None,
        );
        assert!(d.is_empty(), "{d:?}");
        let m = m.unwrap();
        assert_eq!(m.nodes.len(), 2);
        assert_eq!((m.nodes[1].x, m.nodes[1].y), (25.0, 50.0));
        assert_eq!(m.nodes[1].label_offset_x, Some(-3.0));
        assert_eq!(m.nodes[1].source_strategy, Some(Strategy::Buy));
        assert_eq!(m.links[0].label.as_deref(), Some("pay"));
        assert_eq!(m.links[0].flow, Some(Flow::Forward));
        assert_eq!(m.trends[0].target_x, 80.0);
    }

    #[test]
    fn errors() {
        for (src, code) in [
            (
                "wardley-beta\ncomponent A [1.5, 150.0]",
                "WARDLEY_COORDINATE",
            ),
            (
                "wardley-beta\npipeline P {\ncomponent a [0.1]\n}",
                "WARDLEY_PIPELINE_PARENT",
            ),
            (
                "wardley-beta\nanchor A [0.5, 0.5] label [1, 1]",
                "UNEXPECTED",
            ),
            ("wardley-beta\nA . B", "UNEXPECTED_CHARACTER"),
            ("component A [0.5, 0.5]", "UNEXPECTED"),
        ] {
            let (m, d) = parse(src, None);
            assert!(m.is_none(), "{src}");
            assert_eq!(d.last().unwrap().code, code, "{src}");
            for d in d {
                assert!(d.range.end <= src.len(), "{d:?}");
            }
        }
    }
}
