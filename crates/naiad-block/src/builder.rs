// Ported from @mermaid-js/diagram-block 13.0.0, `src/parser/builder.ts`, `src/codes.ts`
// and the model helpers of `src/parser/text.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The block model as v12's DB built it, statement by statement in source order, with v13's
//! fixes: the parser reads the syntax and hands each statement here. Blocks live in an arena
//! until [`ModelBuilder::model`] turns them into the tree; lookups go through one map.

use std::collections::HashMap;

use naiad_core::Severity;
use naiad_core::limits::limit_breach;
use naiad_core::preprocess::js_trim;

use crate::model::{Block, BlockClassDef, BlockEdge, BlockModel};

/// `style` naming ids that no statement declares.
pub const BLOCK_STYLE_UNKNOWN: &str = "BLOCK_STYLE_UNKNOWN";
/// `columns 0` (read as `columns auto`) or a span `:0` (read as `:1`).
pub const BLOCK_SIZE_INVALID: &str = "BLOCK_SIZE_INVALID";
/// A span over 1,000 columns or a `space:n` over 100,000 cells, cut to the cap.
pub const BLOCK_TRUNCATED: &str = "BLOCK_TRUNCATED";

/// The widest span.
pub const MAX_SPAN: u32 = 1_000;
/// The most cells of one `space`.
pub const MAX_SPACE_CELLS: u32 = 100_000;

/// A diagnostic in UTF-16 units.
pub(crate) struct Diag {
    pub code: String,
    pub message: String,
    pub severity: Severity,
    pub range: (usize, usize),
}

/// A block mention handed to the builder.
pub(crate) struct Mention {
    pub ast: String,
    pub id: String,
    pub kind: &'static str,
    pub label: Option<String>,
    /// The label is a markdown string (#1401).
    pub markdown: bool,
    pub span: Option<u32>,
    pub directions: Option<Vec<String>>,
}

/// Where a new block goes: into a block's children, or the top level.
pub(crate) type Into = Option<usize>;

/// One block in the arena.
struct Node {
    block: Block,
    kids: Vec<usize>,
}

/// One `style` statement: its targets and text.
struct StyleStmt {
    targets: Vec<(String, (usize, usize))>,
    styles: String,
}

/// A breached limit: what there is too much of, and the limit.
pub(crate) fn limit_message(what: &str, max: f64) -> String {
    let max = naiad_core::jsnum::to_string(max);
    let head = if what == "depth" {
        format!("Composites nest more than {max} deep")
    } else {
        format!("The diagram has more than {max} {what}")
    };
    format!("{head}, the limit. The limit is set by the page or app that renders the diagram.")
}

/// `a`, `a and b`, `a, b and c`.
fn list_of(parts: &[String]) -> String {
    match parts.split_last() {
        None => String::new(),
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
    }
}

/// v12 `edgeStrToEdgeData`: the arrowhead at the end, from the link's last character.
fn arrow_end(link: &str) -> &'static str {
    match js_trim(link).chars().last() {
        Some('x') => "arrow_cross",
        Some('o') => "arrow_circle",
        Some('>') => "arrow_point",
        _ => "",
    }
}

/// v12 `edgeStrToEdgeStartData`: the arrowhead at the start, from the link's first character.
fn arrow_start(link: &str) -> &'static str {
    match js_trim(link).chars().next() {
        Some('x') => "arrow_cross",
        Some('o') => "arrow_circle",
        Some('<') => "arrow_point",
        _ => "arrow_open",
    }
}

/// v12 `addStyleClass`'s reading of a `classDef`'s styles.
fn class_styles(css: &str) -> (Vec<String>, Vec<String>) {
    let mut styles = Vec::new();
    let mut text_styles = Vec::new();
    for attrib in css.split(',') {
        // `/([^;]*);/` → `$1`: the first `;` removed.
        let fixed = match attrib.find(';') {
            Some(i) => format!("{}{}", &attrib[..i], &attrib[i + 1..]),
            None => attrib.to_owned(),
        };
        let fixed = js_trim(&fixed).to_owned();
        if attrib.contains("color") {
            text_styles.push(
                fixed
                    .replacen("fill", "bgFill", 1)
                    .replacen("color", "fill", 1),
            );
        }
        styles.push(fixed);
    }
    (styles, text_styles)
}

/// Builds the model.
pub(crate) struct ModelBuilder {
    pub diags: Vec<Diag>,
    max_nodes: f64,
    max_edges: f64,
    nodes: Vec<Node>,
    top: Vec<usize>,
    by_id: HashMap<String, usize>,
    pending_classes: HashMap<String, Vec<String>>,
    class_defs: Vec<BlockClassDef>,
    style_statements: bool,
    class_at: HashMap<String, usize>,
    styles: Vec<StyleStmt>,
    edges: Vec<BlockEdge>,
    size_invalid: Vec<(usize, usize)>,
    truncated: Vec<(usize, usize)>,
    columns: f64,
    generated: usize,
    next_color: usize,
}

impl ModelBuilder {
    pub fn new(max_nodes: f64, max_edges: f64) -> Self {
        Self {
            diags: Vec::new(),
            max_nodes,
            max_edges,
            nodes: Vec::new(),
            top: Vec::new(),
            by_id: HashMap::new(),
            pending_classes: HashMap::new(),
            class_defs: Vec::new(),
            style_statements: false,
            class_at: HashMap::new(),
            styles: Vec::new(),
            edges: Vec::new(),
            size_invalid: Vec::new(),
            truncated: Vec::new(),
            columns: -1.0,
            generated: 0,
            next_color: 0,
        }
    }

    pub fn error(&mut self, code: &str, message: String, range: (usize, usize)) {
        self.push(code, message, Severity::Error, range);
    }

    pub fn push(&mut self, code: &str, message: String, severity: Severity, range: (usize, usize)) {
        self.diags.push(Diag {
            code: code.to_owned(),
            message,
            severity,
            range,
        });
    }

    pub fn has(&self, id: &str) -> bool {
        self.by_id.contains_key(id)
    }

    /// The next generated id, `id-<n>` from 1 in source order.
    pub fn next_id(&mut self) -> String {
        self.generated += 1;
        format!("id-{}", self.generated)
    }

    /// A span: `:0` is 1, over [`MAX_SPAN`] is the cap.
    pub fn span(&mut self, value: f64, range: (usize, usize)) -> u32 {
        if value == 0.0 {
            self.size_invalid.push(range);
            return 1;
        }
        if value > f64::from(MAX_SPAN) {
            self.truncated.push(range);
            return MAX_SPAN;
        }
        value as u32
    }

    /// A block mention: a new block, or v12's merge into the block of that id.
    pub fn mention(&mut self, m: Mention, into: Into, range: (usize, usize)) {
        let label = match &m.label {
            Some(l) if !l.is_empty() => l.clone(),
            _ => m.id.clone(),
        };
        if let Some(&i) = self.by_id.get(&m.id) {
            self.merge(i, m.kind, label, m.markdown);
        } else {
            self.create(
                Mention {
                    label: Some(label),
                    ..m
                },
                into,
                range,
            );
        }
    }

    /// `block:id`: a new composite, or the block of that id made a composite.
    pub fn composite(&mut self, m: Mention, into: Into, range: (usize, usize)) -> usize {
        let label = m.label.clone().unwrap_or_default();
        if let Some(&i) = self.by_id.get(&m.id) {
            self.merge(i, "composite", label, m.markdown);
            if self.nodes[i].block.color_index.is_none() {
                self.nodes[i].block.color_index = Some(self.next_color);
                self.next_color += 1;
            }
            return i;
        }
        let i = self.create(
            Mention {
                kind: "composite",
                label: Some(label),
                ..m
            },
            into,
            range,
        );
        self.nodes[i].block.color_index = Some(self.next_color);
        self.next_color += 1;
        i
    }

    /// An anonymous `block … end` with a generated id.
    pub fn anonymous(
        &mut self,
        ast: String,
        id: String,
        into: Into,
        range: (usize, usize),
    ) -> usize {
        let i = self.create(
            Mention {
                ast,
                id,
                kind: "composite",
                label: Some(String::new()),
                markdown: false,
                span: None,
                directions: None,
            },
            into,
            range,
        );
        self.nodes[i].block.color_index = Some(self.next_color);
        self.next_color += 1;
        self.nodes[i].block.anonymous = true;
        i
    }

    /// `space:n` with a generated id.
    pub fn space(
        &mut self,
        ast: String,
        id: String,
        written: f64,
        into: Into,
        range: (usize, usize),
    ) {
        let mut cells = written;
        if cells > f64::from(MAX_SPACE_CELLS) {
            self.truncated.push(range);
            cells = f64::from(MAX_SPACE_CELLS);
        }
        let i = self.create(
            Mention {
                ast,
                id,
                kind: "space",
                label: Some(String::new()),
                markdown: false,
                span: None,
                directions: None,
            },
            into,
            range,
        );
        self.nodes[i].block.cells = Some(cells as u32);
    }

    /// v12's merge into an existing block: a type other than `na`, a label other than the id.
    /// The label's markdown mark goes with it (#1401).
    fn merge(&mut self, i: usize, kind: &str, label: String, markdown: bool) {
        let b = &mut self.nodes[i].block;
        if kind != "na" {
            kind.clone_into(&mut b.kind);
        }
        if label != b.id {
            b.label = label;
            b.markdown = markdown;
        }
    }

    /// A new block, with the classes named for it before.
    fn create(&mut self, m: Mention, into: Into, range: (usize, usize)) -> usize {
        let classes = self.pending_classes.remove(&m.id).unwrap_or_default();
        let block = Block {
            ast: m.ast,
            id: m.id.clone(),
            kind: m.kind.to_owned(),
            label: m.label.unwrap_or_default(),
            span: m.span.unwrap_or(1),
            columns: None,
            cells: None,
            directions: m
                .directions
                .map(|d| d.iter().map(|s| js_trim(s).to_owned()).collect()),
            markdown: m.markdown,
            classes,
            styles: Vec::new(),
            anonymous: false,
            color_index: None,
            children: Vec::new(),
        };
        let i = self.nodes.len();
        self.nodes.push(Node {
            block,
            kids: Vec::new(),
        });
        match into {
            Some(p) => self.nodes[p].kids.push(i),
            None => self.top.push(i),
        }
        self.by_id.insert(m.id, i);
        if let Some(message) = limit_breach(self.nodes.len(), self.max_nodes, "blocks") {
            self.error("NODE_LIMIT", message, range);
        }
        i
    }

    /// An edge: v12's id (`<count>-<start>-<end>`) and arrowheads from the (closing) link.
    #[allow(clippy::too_many_arguments)]
    pub fn edge(
        &mut self,
        ast: String,
        count: usize,
        start: &str,
        end: &str,
        link: &str,
        label: Option<String>,
        markdown: bool,
        range: (usize, usize),
    ) {
        self.edges.push(BlockEdge {
            ast,
            id: format!("{count}-{start}-{end}"),
            start: start.to_owned(),
            end: end.to_owned(),
            label: label.unwrap_or_default(),
            markdown,
            arrow_type_start: arrow_start(link).into(),
            arrow_type_end: arrow_end(link).into(),
            thickness: if link.contains("==") {
                "thick"
            } else {
                "normal"
            }
            .into(),
            pattern: if link.contains(".-") {
                "dotted"
            } else {
                "solid"
            }
            .into(),
        });
        if let Some(message) = limit_breach(self.edges.len(), self.max_edges, "edges") {
            self.error("EDGE_LIMIT", message, range);
        }
    }

    /// `columns n` for `block`'s body, or the top level's when `block` is none and `top` is
    /// set; the last one wins (`columns 0` is auto).
    pub fn set_columns(
        &mut self,
        written: f64,
        range: (usize, usize),
        block: Option<usize>,
        top: bool,
    ) {
        let mut columns = written;
        if columns == 0.0 {
            self.size_invalid.push(range);
            columns = -1.0;
        }
        if let Some(b) = block {
            self.nodes[b].block.columns = Some(columns);
        } else if top {
            self.columns = columns;
        }
    }

    /// v12 `addStyleClass`: a repeat adds to the first.
    pub fn class_def(&mut self, name: &str, css: &str) {
        self.style_statements = true;
        let i = match self.class_at.get(name) {
            Some(&i) => i,
            None => {
                self.class_at.insert(name.to_owned(), self.class_defs.len());
                self.class_defs.push(BlockClassDef {
                    id: name.to_owned(),
                    styles: Vec::new(),
                    text_styles: Vec::new(),
                });
                self.class_defs.len() - 1
            }
        };
        let (styles, text_styles) = class_styles(css);
        self.class_defs[i].styles.extend(styles);
        self.class_defs[i].text_styles.extend(text_styles);
    }

    /// v12 `setCssClass`, on ids declared later too.
    pub fn classes(&mut self, targets: &[(String, (usize, usize))], class_name: &str) {
        self.style_statements = true;
        for (name, _) in targets {
            match self.by_id.get(name) {
                Some(&i) => self.nodes[i].block.classes.push(class_name.to_owned()),
                None => self
                    .pending_classes
                    .entry(name.clone())
                    .or_default()
                    .push(class_name.to_owned()),
            }
        }
    }

    /// A `style` statement, applied after every statement.
    pub fn style(&mut self, targets: Vec<(String, (usize, usize))>, styles: String) {
        self.style_statements = true;
        self.styles.push(StyleStmt { targets, styles });
    }

    /// After the last statement: every `style` in order, with one `BLOCK_STYLE_UNKNOWN`
    /// warning for ids no statement declares; then the size warnings, one per code.
    pub fn finish(&mut self) {
        let mut first_unknown = None;
        let mut named: Vec<String> = Vec::new();
        let styles = std::mem::take(&mut self.styles);
        for s in &styles {
            for (name, range) in &s.targets {
                match self.by_id.get(name) {
                    None => {
                        first_unknown.get_or_insert(*range);
                        if !named.contains(name) {
                            named.push(name.clone());
                        }
                    }
                    Some(&i) => {
                        if !s.styles.is_empty() {
                            self.nodes[i].block.styles =
                                s.styles.split(',').map(str::to_owned).collect();
                        }
                    }
                }
            }
        }
        if let Some(range) = first_unknown {
            let one = named.len() == 1;
            let ids: Vec<String> = named.iter().map(|id| format!("`{id}`")).collect();
            let message = format!(
                "`style` names {} the diagram does not have: {}. Declare {}, or check the spelling.",
                if one { "a block" } else { "blocks" },
                list_of(&ids),
                if one { "it" } else { "them" }
            );
            self.push(BLOCK_STYLE_UNKNOWN, message, Severity::Warning, range);
        }
        if let Some(&range) = self.size_invalid.first() {
            self.push(
                BLOCK_SIZE_INVALID,
                "`columns 0` reads as `columns auto` and a span `:0` as `:1`, as mermaid@12 could not draw them.".into(),
                Severity::Warning,
                range,
            );
        }
        if let Some(&range) = self.truncated.first() {
            let message = format!(
                "A span is at most {MAX_SPAN} columns and a `space` at most {MAX_SPACE_CELLS} cells; larger ones are cut to that."
            );
            self.push(BLOCK_TRUNCATED, message, Severity::Warning, range);
        }
    }

    /// The model, the arena turned into the tree.
    pub fn model(&mut self) -> BlockModel {
        let mut nodes: Vec<Option<Node>> = std::mem::take(&mut self.nodes)
            .into_iter()
            .map(Some)
            .collect();
        // Children are always created after their parent: build from the last to the first.
        let mut built: Vec<Option<Block>> = vec![None; nodes.len()];
        for i in (0..nodes.len()).rev() {
            let Some(node) = nodes[i].take() else {
                continue;
            };
            let mut block = node.block;
            block.children = node.kids.iter().filter_map(|&k| built[k].take()).collect();
            built[i] = Some(block);
        }
        BlockModel {
            blocks: self.top.iter().filter_map(|&i| built[i].take()).collect(),
            columns: self.columns,
            edges: std::mem::take(&mut self.edges),
            class_defs: std::mem::take(&mut self.class_defs),
            style_statements: self.style_statements,
        }
    }
}
