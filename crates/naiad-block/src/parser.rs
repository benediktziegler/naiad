// Ported from mermaid 12.3.0, `src/diagrams/block/parser/block.jison` (its grammar actions),
// `src/diagrams/block/blockDB.ts` and `src/diagrams/block/blockDetector.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The block parser: v12's jison tables (`tables.rs`) driven by [`naiad_core::v12::jison`],
//! with the grammar's actions building statements and the DB's `setHierarchy` turning them
//! into blocks, as v12 does. Like jison it stops at the first error.

use std::collections::HashMap;

use naiad_core::preprocess::{Preprocessed, diagram_start, js_trim, preprocess};
use naiad_core::v12::jison::{Stop, Tables, parse as run};
use naiad_core::v12::{clean, encode_entities};
use naiad_core::{Diagnostic, Range};

use crate::lexer::{LexError, Lexer, Token};
use crate::model::{Block, BlockModel, Class, Edge};
use crate::tables;
use naiad_core::v12::html::purify;

/// The most blocks naiad reads, spaces included (Mermaid 12 has no limit).
pub const NODE_LIMIT: usize = 5_000;
/// The most edges naiad reads.
pub const EDGE_LIMIT: usize = 5_000;
/// The deepest nesting of `block … end` naiad reads: v12's layout does work exponential in it.
pub const DEPTH_LIMIT: usize = 12;

/// The id v12 gives an object without one (`undefined` as a `Map` key): naiad keeps it apart
/// from a block named `undefined` and writes it as `undefined`.
pub const UNDEFINED: &str = "\u{0}undefined";

const TABLES: Tables = Tables {
    symbols: tables::SYMBOLS,
    productions: tables::PRODUCTIONS,
    table: tables::TABLE,
    defaults: tables::DEFAULTS,
};

/// Whether `src` is a block diagram, as v12's detector sees it (`/^\s*block(-beta)?/`).
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    src[diagram_start(src, pre)..].starts_with("block")
}

/// An id as JavaScript writes it in a string.
pub fn display_id(id: &str) -> &str {
    if id == UNDEFINED { "undefined" } else { id }
}

/// A statement as v12's grammar builds it: a JavaScript object with these properties.
#[derive(Debug, Clone, Default)]
struct Item {
    id: Option<String>,
    label: Option<String>,
    ty: Option<String>,
    type_str: Option<String>,
    directions: Option<Vec<String>>,
    width_in_columns: Option<f64>,
    width: Option<f64>,
    columns: Option<f64>,
    children: Option<Vec<Item>>,
    // Edges.
    start: Option<String>,
    end: Option<String>,
    thickness: Option<String>,
    pattern: Option<String>,
    arrow_type_end: Option<String>,
    arrow_type_start: Option<String>,
    // classDef, class and style statements.
    css: Option<String>,
    style_class: Option<String>,
    styles_str: Option<String>,
}

/// A value on jison's stack.
#[derive(Debug, Clone)]
enum V {
    None,
    Str(String),
    Item(Box<Item>),
    /// A list of statements (a `document`, or a `nodeStatement link node` triple).
    Items(Vec<Item>),
    /// A link: its type text and label.
    Link(String, String),
    Dirs(Vec<String>),
}

impl V {
    fn text(self) -> String {
        match self {
            V::Str(s) => s,
            _ => String::new(),
        }
    }

    /// The statement as an object: a list (a triple) has none of an object's properties.
    fn item(self) -> Item {
        match self {
            V::Item(i) => *i,
            _ => Item::default(),
        }
    }
}

/// `parseInt` of digits (the lexer only hands out digits, or `-1`).
fn parse_int(s: &str) -> f64 {
    js_trim(s).parse().unwrap_or(f64::NAN)
}

fn type_str_to_type(s: Option<&str>) -> &'static str {
    match s.unwrap_or("") {
        "[]" => "square",
        "()" => "round",
        "(())" => "circle",
        ">]" => "rect_left_inv_arrow",
        "{}" => "diamond",
        "{{}}" => "hexagon",
        "([])" => "stadium",
        "[[]]" => "subroutine",
        "[()]" => "cylinder",
        "((()))" => "doublecircle",
        "[//]" => "lean_right",
        "[\\\\]" => "lean_left",
        "[/\\]" => "trapezoid",
        "[\\/]" => "inv_trapezoid",
        "<[]>" => "block_arrow",
        _ => "na",
    }
}

fn edge_end(s: &str) -> &'static str {
    match js_trim(s).chars().last() {
        Some('x') => "arrow_cross",
        Some('o') => "arrow_circle",
        Some('>') => "arrow_point",
        _ => "",
    }
}

fn edge_start(s: &str) -> &'static str {
    match js_trim(s).chars().next() {
        Some('x') => "arrow_cross",
        Some('o') => "arrow_circle",
        Some('<') => "arrow_point",
        _ => "arrow_open",
    }
}

/// Why lexing stopped: the lexer failed, or blocks nest too deep.
enum LexStop {
    Lex(LexError),
    Depth(Diagnostic),
}

/// The parser's state: the generated-id counter.
#[derive(Default)]
struct Parser {
    ids: usize,
}

impl Parser {
    /// `generateId`.
    fn generate_id(&mut self) -> String {
        self.ids += 1;
        format!("id-{}", self.ids)
    }

    /// Runs production `p`'s action.
    fn action(&mut self, p: u16, rhs: Vec<V>) -> V {
        let len = rhs.len();
        let mut rhs: Vec<Option<V>> = rhs.into_iter().map(Some).collect();
        let mut take = |i: usize| rhs[i].take().unwrap_or(V::None);
        match p {
            // document: statement
            12 => match take(0) {
                V::Items(v) => V::Items(v),
                V::Item(i) => V::Items(vec![*i]),
                _ => V::Items(Vec::new()),
            },
            // document: statement document (`[statement].concat(document)`, then `.flat()`).
            13 => {
                let mut out = match take(0) {
                    V::Items(v) => v,
                    V::Item(i) => vec![*i],
                    _ => Vec::new(),
                };
                if let V::Items(rest) = take(1) {
                    out.extend(rest);
                }
                V::Items(out)
            }
            // link: LINK
            14 => V::Link(take(0).text(), String::new()),
            // link: START_LINK LINK_LABEL STR LINK
            15 => {
                let label = take(2).text();
                V::Link(take(3).text(), label)
            }
            // statement: SPACE_BLOCK
            18 => {
                let num = parse_int(&take(0).text());
                let id = self.generate_id();
                V::Item(Box::new(Item {
                    id: Some(id),
                    ty: Some("space".into()),
                    label: Some(String::new()),
                    width: Some(num),
                    children: Some(Vec::new()),
                    ..Item::default()
                }))
            }
            // nodeStatement: nodeStatement link node
            23 => {
                let first = take(0).item();
                let (edge_type, label) = match take(1) {
                    V::Link(t, l) => (t, l),
                    _ => (String::new(), String::new()),
                };
                let last = take(2).item();
                let id = |o: &Option<String>| o.clone().unwrap_or_else(|| UNDEFINED.to_owned());
                let start = id(&first.id);
                let end = id(&last.id);
                let edge = Item {
                    id: Some(format!("{}-{}", display_id(&start), display_id(&end))),
                    start: Some(start),
                    end: Some(end),
                    label: Some(label),
                    ty: Some("edge".into()),
                    thickness: Some(
                        if edge_type.contains("==") {
                            "thick"
                        } else {
                            "normal"
                        }
                        .into(),
                    ),
                    pattern: Some(
                        if edge_type.contains(".-") {
                            "dotted"
                        } else {
                            "solid"
                        }
                        .into(),
                    ),
                    directions: last.directions.clone(),
                    arrow_type_end: Some(edge_end(&edge_type).into()),
                    arrow_type_start: Some(edge_start(&edge_type).into()),
                    ..Item::default()
                };
                V::Items(vec![
                    Item {
                        id: first.id,
                        label: first.label,
                        ty: first.ty,
                        directions: first.directions,
                        ..Item::default()
                    },
                    edge,
                    Item {
                        ty: Some(type_str_to_type(last.type_str.as_deref()).into()),
                        id: last.id,
                        label: last.label,
                        directions: last.directions,
                        ..Item::default()
                    },
                ])
            }
            // nodeStatement: node SIZE
            24 => {
                let node = take(0).item();
                let size = parse_int(&take(1).text());
                V::Item(Box::new(Item {
                    ty: Some(type_str_to_type(node.type_str.as_deref()).into()),
                    id: node.id,
                    label: node.label,
                    directions: node.directions,
                    width_in_columns: Some(size),
                    ..Item::default()
                }))
            }
            // nodeStatement: node
            25 => {
                let node = take(0).item();
                V::Item(Box::new(Item {
                    ty: Some(type_str_to_type(node.type_str.as_deref()).into()),
                    id: node.id,
                    label: node.label,
                    directions: node.directions,
                    width_in_columns: Some(1.0),
                    ..Item::default()
                }))
            }
            // columnsStatement: COLUMNS
            26 => V::Item(Box::new(Item {
                ty: Some("column-setting".into()),
                columns: Some(parse_int(&take(0).text())),
                ..Item::default()
            })),
            // blockStatement: id-block nodeStatement document end
            27 => {
                let _ = self.generate_id();
                let mut item = take(1).item();
                item.ty = Some("composite".into());
                item.children = Some(match take(2) {
                    V::Items(v) => v,
                    _ => Vec::new(),
                });
                V::Item(Box::new(item))
            }
            // blockStatement: block document end
            28 => {
                let id = self.generate_id();
                V::Item(Box::new(Item {
                    id: Some(id),
                    ty: Some("composite".into()),
                    label: Some(String::new()),
                    children: Some(match take(1) {
                        V::Items(v) => v,
                        _ => Vec::new(),
                    }),
                    ..Item::default()
                }))
            }
            // node: NODE_ID
            29 => V::Item(Box::new(Item {
                id: Some(take(0).text()),
                ..Item::default()
            })),
            // node: NODE_ID nodeShapeNLabel
            30 => {
                let id = take(0).text();
                let shape = take(1).item();
                V::Item(Box::new(Item {
                    id: Some(id),
                    label: shape.label,
                    type_str: shape.type_str,
                    directions: shape.directions,
                    ..Item::default()
                }))
            }
            // dirList: DIR
            31 => V::Dirs(vec![take(0).text()]),
            // dirList: DIR dirList
            32 => {
                let mut d = vec![take(0).text()];
                if let V::Dirs(rest) = take(1) {
                    d.extend(rest);
                }
                V::Dirs(d)
            }
            // nodeShapeNLabel: NODE_DSTART STR NODE_DEND
            33 => {
                let start = take(0).text();
                let label = take(1).text();
                let end = take(2).text();
                V::Item(Box::new(Item {
                    type_str: Some(start + &end),
                    label: Some(label),
                    ..Item::default()
                }))
            }
            // nodeShapeNLabel: BLOCK_ARROW_START STR dirList BLOCK_ARROW_END
            34 => {
                let start = take(0).text();
                let label = take(1).text();
                let dirs = match take(2) {
                    V::Dirs(d) => d,
                    _ => Vec::new(),
                };
                let end = take(3).text();
                V::Item(Box::new(Item {
                    type_str: Some(start + &end),
                    label: Some(label),
                    directions: Some(dirs),
                    ..Item::default()
                }))
            }
            // classDefStatement
            35 | 36 => {
                let id = js_trim(&take(1).text()).to_owned();
                let css = js_trim(&take(2).text()).to_owned();
                V::Item(Box::new(Item {
                    ty: Some("classDef".into()),
                    id: Some(id),
                    css: Some(css),
                    ..Item::default()
                }))
            }
            // cssClassStatement
            37 => {
                let id = js_trim(&take(1).text()).to_owned();
                let class = js_trim(&take(2).text()).to_owned();
                V::Item(Box::new(Item {
                    ty: Some("applyClass".into()),
                    id: Some(id),
                    style_class: Some(class),
                    ..Item::default()
                }))
            }
            // styleStatement
            38 => {
                let id = js_trim(&take(1).text()).to_owned();
                let styles = js_trim(&take(2).text()).to_owned();
                V::Item(Box::new(Item {
                    ty: Some("applyStyles".into()),
                    id: Some(id),
                    styles_str: Some(styles),
                    ..Item::default()
                }))
            }
            // jison's default: the value of the first symbol.
            _ => {
                if len == 0 {
                    V::None
                } else {
                    take(0)
                }
            }
        }
    }
}

/// The DB's `setHierarchy` and `populateBlockDatabase`.
struct Db {
    model: BlockModel,
    edge_count: HashMap<String, usize>,
    next_color: usize,
    blocks: usize,
}

/// Why `setHierarchy` failed.
enum DbError {
    /// v12 throws (a `style` statement for a block it does not know).
    Style(String),
    /// A limit of naiad's.
    Limit(Diagnostic),
}

impl Db {
    fn new() -> Self {
        let mut model = BlockModel::default();
        model.objects.push(Block {
            id: "root".into(),
            ty: "composite".into(),
            columns: Some(-1.0),
            ..Block::default()
        });
        model.set("root", 0);
        Db {
            model,
            edge_count: HashMap::new(),
            next_color: 0,
            blocks: 0,
        }
    }

    fn push(&mut self, b: Block) -> Result<usize, DbError> {
        self.blocks += 1;
        if self.blocks > NODE_LIMIT {
            return Err(DbError::Limit(Diagnostic::error(
                "NODE_LIMIT",
                format!("A block diagram has at most {NODE_LIMIT} blocks."),
                Range::default(),
            )));
        }
        self.model.objects.push(b);
        Ok(self.model.objects.len() - 1)
    }

    /// `addStyleClass`.
    fn add_style_class(&mut self, id: &str, css: &str) {
        let i = match self.model.classes.iter().position(|c| c.id == id) {
            Some(i) => i,
            None => {
                self.model.classes.push(Class {
                    id: id.to_owned(),
                    ..Class::default()
                });
                self.model.classes.len() - 1
            }
        };
        for attrib in css.split(',') {
            // `attrib.replace(/([^;]*);/, '$1').trim()`: the first `;` goes.
            let fixed = match attrib.find(';') {
                Some(k) => format!("{}{}", &attrib[..k], &attrib[k + 1..]),
                None => attrib.to_owned(),
            };
            let fixed = js_trim(&fixed).to_owned();
            if attrib.contains("color") {
                let s1 = fixed.replacen("fill", "bgFill", 1);
                let s2 = s1.replacen("color", "fill", 1);
                self.model.classes[i].text_styles.push(s2);
            }
            self.model.classes[i].styles.push(fixed);
        }
    }

    /// `setCssClass`.
    fn set_css_class(&mut self, ids: &str, class: &str) -> Result<(), DbError> {
        for id in ids.split(',') {
            let found = match self.model.get(id) {
                Some(o) => o,
                None => {
                    let trimmed = js_trim(id).to_owned();
                    let o = self.push(Block {
                        id: trimmed.clone(),
                        ty: "na".into(),
                        ..Block::default()
                    })?;
                    self.model.set(&trimmed, o);
                    o
                }
            };
            self.model.objects[found]
                .classes
                .get_or_insert_with(Vec::new)
                .push(class.to_owned());
        }
        Ok(())
    }

    /// `populateBlockDatabase`.
    fn populate(&mut self, list: Vec<Item>, parent: usize, depth: usize) -> Result<(), DbError> {
        if depth > DEPTH_LIMIT {
            return Err(DbError::Limit(Diagnostic::error(
                "DEPTH_LIMIT",
                format!("Blocks nest at most {DEPTH_LIMIT} deep."),
                Range::default(),
            )));
        }
        let mut children = Vec::new();
        for mut block in list {
            if let Some(l) = &block.label
                && !l.is_empty()
            {
                block.label = Some(purify(l));
            }
            match block.ty.as_deref() {
                Some("classDef") => {
                    self.add_style_class(
                        block.id.as_deref().unwrap_or(""),
                        block.css.as_deref().unwrap_or(""),
                    );
                    continue;
                }
                Some("applyClass") => {
                    self.set_css_class(
                        block.id.as_deref().unwrap_or(""),
                        block.style_class.as_deref().unwrap_or(""),
                    )?;
                    continue;
                }
                Some("applyStyles") => {
                    if let Some(styles) = block.styles_str.as_deref().filter(|s| !s.is_empty()) {
                        let id = block.id.as_deref().unwrap_or("");
                        let Some(o) = self.model.get(id) else {
                            return Err(DbError::Style(id.to_owned()));
                        };
                        self.model.objects[o].styles =
                            Some(styles.split(',').map(str::to_owned).collect());
                    }
                    continue;
                }
                _ => {}
            }
            if block.ty.as_deref() == Some("column-setting") {
                self.model.objects[parent].columns = Some(block.columns.unwrap_or(-1.0));
                continue;
            }
            if block.ty.as_deref() == Some("edge") {
                if self.model.edges.len() >= EDGE_LIMIT {
                    return Err(DbError::Limit(Diagnostic::error(
                        "EDGE_LIMIT",
                        format!("A block diagram has at most {EDGE_LIMIT} edges."),
                        Range::default(),
                    )));
                }
                let id = block.id.unwrap_or_default();
                let count = self.edge_count.entry(id.clone()).or_insert(0);
                *count += 1;
                self.model.edges.push(Edge {
                    id: format!("{count}-{id}"),
                    start: block.start.unwrap_or_default(),
                    end: block.end.unwrap_or_default(),
                    label: block.label.unwrap_or_default(),
                    arrow_type_start: block.arrow_type_start.unwrap_or_default(),
                    arrow_type_end: block.arrow_type_end.unwrap_or_default(),
                    thickness: block.thickness.unwrap_or_default(),
                    pattern: block.pattern.unwrap_or_default(),
                });
                continue;
            }
            let id = block.id.clone().unwrap_or_else(|| UNDEFINED.to_owned());
            let composite = block.ty.as_deref() == Some("composite");
            if block.label.as_deref().is_none_or(str::is_empty) {
                block.label = if composite {
                    Some(String::new())
                } else {
                    block.id.clone()
                };
            }
            let existing = self.model.get(&id);
            let object = Block {
                id: id.clone(),
                ty: block.ty.clone().unwrap_or_default(),
                label: block.label.clone(),
                width_in_columns: block.width_in_columns,
                width: block.width,
                columns: block.columns,
                directions: block.directions.clone(),
                color_index: (existing.is_none() && composite).then(|| {
                    self.next_color += 1;
                    self.next_color - 1
                }),
                ..Block::default()
            };
            let this = match existing {
                None => {
                    let o = self.push(object)?;
                    self.model.set(&id, o);
                    o
                }
                Some(e) => {
                    if block.ty.as_deref() != Some("na") {
                        self.model.objects[e].ty = block.ty.clone().unwrap_or_default();
                    }
                    if block.label != block.id {
                        self.model.objects[e].label = block.label.clone();
                    }
                    // The statement's own object, which nothing keeps.
                    self.push(object)?
                }
            };
            if let Some(kids) = block.children.take() {
                self.populate(kids, this, depth + 1)?;
            }
            if block.ty.as_deref() == Some("space") {
                let w = block.width.unwrap_or(1.0);
                if w > (NODE_LIMIT - self.blocks.min(NODE_LIMIT)) as f64 {
                    return Err(DbError::Limit(Diagnostic::error(
                        "NODE_LIMIT",
                        format!("A block diagram has at most {NODE_LIMIT} blocks."),
                        Range::default(),
                    )));
                }
                let mut j = 0.0;
                while j < w {
                    let mut clone = self.model.objects[this].clone();
                    clone.id = format!("{id}-{j}");
                    let cid = clone.id.clone();
                    let o = self.push(clone)?;
                    self.model.set(&cid, o);
                    children.push(o);
                    j += 1.0;
                }
            } else if existing.is_none() {
                children.push(this);
            }
        }
        self.model.objects[parent].children = children;
        Ok(())
    }
}

/// Parses a block diagram. Problems are error diagnostics; the model is `None` when there is
/// one. Without `pre`, the source is preprocessed here and the preprocessor's diagnostics come
/// first.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (Option<BlockModel>, Vec<Diagnostic>) {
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
            "A block diagram starts with `block-beta` or `block`.",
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
    let mut parser = Parser::default();
    let mut hierarchy: Option<Vec<Item>> = None;
    let mut lexer = Lexer::new(text);
    let spans = std::cell::RefCell::new(Vec::<(usize, usize)>::new());
    let mut statements = 0usize;
    let mut depth = 0usize;
    let result: Result<(), Stop<LexStop, Diagnostic>> = run(
        &TABLES,
        || {
            let (symbol, token) = lexer.next_token().map_err(LexStop::Lex)?;
            spans.borrow_mut().push((token.start, token.end));
            // Nesting deeper than naiad lays out stops here, before the tree is built.
            match symbol {
                // `block` opens a block too (the first one is the diagram's keyword).
                Some(crate::lexer::sym::ID_BLOCK | crate::lexer::sym::BLOCK_DIAGRAM_KEY) => {
                    depth += 1;
                    if depth > DEPTH_LIMIT + 1 {
                        return Err(LexStop::Depth(Diagnostic::error(
                            "DEPTH_LIMIT",
                            format!("Blocks nest at most {DEPTH_LIMIT} deep."),
                            cleaned.range(token.start, token.end),
                        )));
                    }
                }
                Some(crate::lexer::sym::END) => depth = depth.saturating_sub(1),
                _ => {}
            }
            Ok((symbol, token))
        },
        |t: Token| V::Str(t.text),
        |p, rhs| {
            // start: BLOCK_DIAGRAM_KEY document EOF
            if p == 7 {
                hierarchy = Some(match rhs.into_iter().nth(1) {
                    Some(V::Items(doc)) => doc,
                    _ => Vec::new(),
                });
                return Ok(V::None);
            }
            if p == 12 || p == 13 {
                statements += 1;
                if statements > NODE_LIMIT * 4 {
                    let last = spans.borrow().last().copied().unwrap_or_default();
                    return Err(Diagnostic::error(
                        "NODE_LIMIT",
                        format!("A block diagram has at most {NODE_LIMIT} blocks."),
                        cleaned.range(last.0, last.1),
                    ));
                }
            }
            Ok(parser.action(p, rhs))
        },
    );
    let spans = spans.into_inner();
    if let Err(stop) = result {
        diagnostics.push(match stop {
            Stop::Lex(LexStop::Depth(d)) => d,
            Stop::Lex(LexStop::Lex(LexError(at))) => {
                let len = text[at..].chars().next().map_or(0, char::len_utf8);
                Diagnostic::error(
                    "UNEXPECTED",
                    "The block lexer could not read the text here.",
                    cleaned.range(at, at + len),
                )
            }
            Stop::Unexpected { token, state } => {
                let (start, end) = spans
                    .get(token.min(spans.len().saturating_sub(1)))
                    .copied()
                    .unwrap_or_default();
                let t = &text[start..end];
                let found = if t.is_empty() {
                    match text[start..].chars().next() {
                        Some(c) => format!("{c:?}"),
                        None => "the end of the diagram".to_owned(),
                    }
                } else {
                    format!("{t:?}")
                };
                let r = if t.is_empty()
                    && let Some(c) = text[start..].chars().next()
                {
                    cleaned.range(start, start + c.len_utf8())
                } else {
                    cleaned.range(start, end)
                };
                Diagnostic::error(
                    "UNEXPECTED",
                    format!(
                        "Unexpected {found}; expected one of {}.",
                        TABLES.expected(state).join(", ")
                    ),
                    r,
                )
            }
            Stop::Action(d) => d,
        });
        return (None, diagnostics);
    }
    let mut db = Db::new();
    match db.populate(hierarchy.unwrap_or_default(), BlockModel::ROOT, 0) {
        Ok(()) => (Some(db.model), diagnostics),
        Err(e) => {
            diagnostics.push(match e {
                DbError::Style(id) => Diagnostic::error(
                    "BLOCK_STYLE",
                    format!(
                        "`style` names a block that is not defined yet ({}).",
                        display_id(&id)
                    ),
                    Range::new(src.len(), src.len()),
                ),
                DbError::Limit(d) => d,
            });
            (None, diagnostics)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(m: &BlockModel, of: usize) -> Vec<String> {
        m.objects[of]
            .children
            .iter()
            .map(|&c| m.objects[c].id.clone())
            .collect()
    }

    #[test]
    fn parses_blocks() {
        let (m, d) = parse(
            "block-beta\ncolumns 3\na[\"A\"] b:2\nspace:2\nblock:g\n x\nend\na --> b\n",
            None,
        );
        assert!(d.is_empty(), "{d:?}");
        let m = m.unwrap();
        assert_eq!(ids(&m, 0), ["a", "b", "id-1-0", "id-1-1", "g"]);
        assert_eq!(m.objects[0].columns, Some(3.0));
        assert_eq!(m.edges[0].id, "1-a-b");
        assert_eq!(m.edges[0].arrow_type_end, "arrow_point");
        let g = m.get("g").unwrap();
        assert_eq!(ids(&m, g), ["x"]);
        assert_eq!(m.objects[g].color_index, Some(0));
    }

    #[test]
    fn errors() {
        for src in [
            "block-beta\na[b]\n",
            "block-beta\nstyle x fill:red\n",
            "block-beta\naccTitle: x\n",
            "blocks\n",
            "block-beta\nblock\n",
        ] {
            let (m, d) = parse(src, None);
            assert!(m.is_none() && !d.is_empty(), "{src}");
            let r = d.last().unwrap().range;
            assert!(r.start <= r.end && r.end <= src.len(), "{src}: {r:?}");
        }
    }
}
