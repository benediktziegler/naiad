// Ported from @mermaid-js/diagram-zenuml 13.0.0, `src/layout/core-compatibility.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
//
// Adapted from https://github.com/mermaid-js/zenuml-core (MIT). Copyright (c) 2022 Peng Xiao.

//! Bridges the documented Mermaid syntax to the equivalent ZenUML Core drawing model. The
//! original AST and the diagnostic ranges remain those of the parser.

use std::collections::{HashMap, HashSet};

use naiad_core::Diagnostic;
use naiad_core::limits::Limits;
use naiad_core::preprocess::is_space;

use crate::lexer::lex;
use crate::model::{
    Call, CallKind, FragmentSection, IMPLICIT_STARTER, LateAlias, Participant, Statement,
    ZenumlModel,
};
use crate::tokens;

/// The projected model, the source AST of each synthetic record and the empty statements
/// Core counts after one.
pub(crate) struct Projected {
    pub model: ZenumlModel,
    pub source: HashMap<String, String>,
    pub empty_after: HashMap<String, usize>,
}

struct Index {
    variable: String,
    shortcode: Option<String>,
    trailing: Option<String>,
}

fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

fn is_ident_part(c: char) -> bool {
    c.is_alphabetic() || c.is_numeric() || c == '_'
}

fn skip_spaces(chars: &[char], mut i: usize) -> usize {
    while i < chars.len() && is_space(chars[i]) {
        i += 1;
    }
    i
}

fn read_ident(chars: &[char], i: usize) -> Option<usize> {
    if !chars.get(i).copied().is_some_and(is_ident_start) {
        return None;
    }
    let mut end = i + 1;
    while chars.get(end).copied().is_some_and(is_ident_part) {
        end += 1;
    }
    Some(end)
}

/// Core's expr grammar has no postfix indexing. This reads its recoverable numeric-index form
/// and an optional following bare call:
/// `name [ 0 ] (, ([short-code] )? name)?`.
fn parse_numeric_index(args: &str) -> Option<Index> {
    let chars: Vec<char> = args.chars().collect();
    let var_end = read_ident(&chars, 0)?;
    let mut i = skip_spaces(&chars, var_end);
    if chars.get(i) != Some(&'[') {
        return None;
    }
    i = skip_spaces(&chars, i + 1);
    let digits = i;
    while chars.get(i).is_some_and(|c| c.is_ascii_digit()) {
        i += 1;
    }
    if i == digits {
        return None;
    }
    i = skip_spaces(&chars, i);
    if chars.get(i) != Some(&']') {
        return None;
    }
    i += 1;
    let variable: String = chars[..var_end].iter().collect();
    if i == chars.len() {
        return Some(Index {
            variable,
            shortcode: None,
            trailing: None,
        });
    }
    i = skip_spaces(&chars, i);
    if chars.get(i) != Some(&',') {
        return None;
    }
    i = skip_spaces(&chars, i + 1);
    let mut shortcode = None;
    if chars.get(i) == Some(&'[') {
        let start = i;
        let mut j = i + 1;
        if !chars
            .get(j)
            .is_some_and(|c| c.is_ascii_alphabetic() || *c == '_')
        {
            return None;
        }
        j += 1;
        while chars
            .get(j)
            .is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        {
            j += 1;
        }
        if chars.get(j) != Some(&']') {
            return None;
        }
        j = skip_spaces(&chars, j + 1);
        shortcode = Some(chars[start..j].iter().collect::<String>());
        i = j;
    }
    let end = read_ident(&chars, i)?;
    if end != chars.len() {
        return None;
    }
    Some(Index {
        variable,
        shortcode,
        trailing: Some(chars[i..end].iter().collect()),
    })
}

fn lexes_as_ident(name: &str) -> bool {
    let units: Vec<u16> = name.encode_utf16().collect();
    lex(&units, 0, &[]).kind.first() == Some(&tokens::IDENT)
}

fn numeric_index(call: &Call) -> Option<Index> {
    let CallKind::Sync { method } = &call.kind else {
        return None;
    };
    if call.assignee.as_deref().is_some_and(|a| !a.is_empty())
        || call.has_block
        || call.from == call.to
        || method.is_empty()
    {
        return None;
    }
    let args = call.args.as_deref().filter(|a| !a.is_empty())?;
    let parsed = parse_numeric_index(args)?;
    for name in [Some(&parsed.variable), parsed.trailing.as_ref()]
        .into_iter()
        .flatten()
    {
        if !lexes_as_ident(name) {
            return None;
        }
    }
    Some(parsed)
}

struct Projector<'a> {
    model: &'a ZenumlModel,
    source: HashMap<String, String>,
    empty_after: HashMap<String, usize>,
    removed: HashSet<String>,
    used: HashSet<String>,
    prior_declarations: HashMap<String, Option<Participant>>,
    aliases_by_position: HashMap<String, Vec<&'a LateAlias>>,
    creation_labels: HashMap<String, String>,
    has_implicit_starter: bool,
    edges: usize,
}

impl Projector<'_> {
    fn self_call(&mut self, ast: String, method: String, owner: Option<&str>) -> Call {
        let from = owner
            .map(str::to_owned)
            .or_else(|| self.model.starter.clone())
            .unwrap_or_else(|| IMPLICIT_STARTER.to_owned());
        if from == IMPLICIT_STARTER {
            self.has_implicit_starter = true;
        }
        self.edges += 1;
        Call {
            kind: CallKind::Sync { method },
            ast,
            to: from.clone(),
            from,
            args: None,
            assignee: None,
            assignee_type: None,
            comment: None,
            has_block: false,
            targets_virtual_starter: owner.is_none() && self.model.starter.is_some(),
            statements: Vec::new(),
        }
    }

    fn split_numeric_index(
        &mut self,
        original: &Call,
        index: Index,
        owner: Option<&str>,
    ) -> Vec<Statement> {
        let CallKind::Sync {
            method: original_method,
        } = &original.kind
        else {
            return vec![Statement::Call(original.clone())];
        };
        let method = format!("{}:core-method", original.ast);
        let name = format!("{}:core-index-name", original.ast);
        self.source.insert(method.clone(), original.ast.clone());
        self.source.insert(name.clone(), original.ast.clone());
        // The failed statement, opening bracket and numeric tail each leave an empty
        // statement. Core's EmptyStatementVM still consumes one row margin.
        self.empty_after.insert(name.clone(), 3);
        let mut target = original.clone();
        target.args = None;
        target.kind = CallKind::Sync {
            method: String::new(),
        };
        let mut result = vec![
            Statement::Call(target),
            Statement::Call(self.self_call(method, format!("{original_method}("), owner)),
            Statement::Call(self.self_call(name, index.variable, owner)),
        ];
        if let Some(trailing) = index.trailing {
            let tail = format!("{}:core-index-tail", original.ast);
            self.source.insert(tail.clone(), original.ast.clone());
            let prefix = index.shortcode.map_or(String::new(), |s| {
                format!("{} ", s.trim_end_matches(is_space))
            });
            result.push(Statement::Call(self.self_call(
                tail,
                format!("{prefix}{trailing}"),
                owner,
            )));
        }
        result
    }

    fn project_statement(&mut self, stmt: &Statement, owner: Option<&str>) -> Vec<Statement> {
        if let Statement::Call(call) = stmt
            && matches!(call.kind, CallKind::Create)
            && let Some(label) = self.creation_labels.get(&call.ast).cloned()
        {
            self.removed.insert(call.to.clone());
            let mut recovered = self.self_call(call.ast.clone(), label, owner);
            recovered.args = call.args.clone();
            recovered.comment = call.comment.clone();
            return vec![Statement::Call(recovered)];
        }
        if let Some((from, to)) = stmt.endpoints() {
            self.used.insert(from.to_owned());
            self.used.insert(to.to_owned());
            self.edges += 1;
        }
        match stmt {
            Statement::Call(call) => {
                if let Some(index) = numeric_index(call) {
                    return self.split_numeric_index(call, index, owner);
                }
                let mut projected = call.clone();
                projected.statements = self.project(&call.statements, Some(&call.to));
                vec![Statement::Call(projected)]
            }
            Statement::Fragment(f) => {
                let mut projected = f.clone();
                projected.sections = f
                    .sections
                    .iter()
                    .map(|section| FragmentSection {
                        statements: self.project(&section.statements, owner),
                        ..section.clone()
                    })
                    .collect();
                vec![Statement::Fragment(projected)]
            }
            Statement::Ref(r) => {
                for id in &r.participants {
                    self.used.insert(id.clone());
                }
                vec![stmt.clone()]
            }
            _ => vec![stmt.clone()],
        }
    }

    fn project(&mut self, statements: &[Statement], owner: Option<&str>) -> Vec<Statement> {
        let mut out = Vec::new();
        for stmt in statements {
            out.extend(self.project_statement(stmt, owner));
            let aliases = self
                .aliases_by_position
                .get(stmt.ast())
                .cloned()
                .unwrap_or_default();
            for alias in aliases {
                let name = format!("{}:core-name", alias.ast);
                let label = format!("{}:core-alias", alias.ast);
                self.source.insert(name.clone(), alias.ast.clone());
                self.source.insert(label.clone(), alias.ast.clone());
                let first = self.self_call(name, alias.name.clone(), owner);
                let second = self.self_call(label, alias.label.clone(), owner);
                out.push(Statement::Call(first));
                out.push(Statement::Call(second));
            }
        }
        out
    }
}

fn limit_error(name: &str, limit: f64, actual: usize) -> Option<Diagnostic> {
    if actual as f64 <= limit {
        return None;
    }
    let (code, item) = if name == "maxEdges" {
        ("EDGE_LIMIT", "message")
    } else {
        ("NODE_LIMIT", "participant")
    };
    Some(Diagnostic::error(
        code,
        format!("Core compatibility exceeds the {item} limit."),
        naiad_core::Range::default(),
    ))
}

/// `projectCoreCompatibility`.
///
/// # Errors
///
/// The limit diagnostic when the projection has more messages or participants than allowed.
pub(crate) fn project_core_compatibility(
    model: &ZenumlModel,
    limits: &Limits,
) -> Result<Projected, Diagnostic> {
    let recovery = model.core_recovery.clone().unwrap_or_default();
    let mut projector = Projector {
        model,
        source: HashMap::new(),
        empty_after: HashMap::new(),
        removed: HashSet::new(),
        used: HashSet::new(),
        prior_declarations: HashMap::new(),
        aliases_by_position: HashMap::new(),
        creation_labels: recovery.creation_labels.iter().cloned().collect(),
        has_implicit_starter: model.has_implicit_starter,
        edges: 0,
    };
    let core_recovery = model.core_recovery.as_ref();
    for alias in core_recovery.iter().flat_map(|r| r.late_aliases.iter()) {
        projector
            .aliases_by_position
            .entry(alias.after.clone())
            .or_default()
            .push(alias);
        projector
            .prior_declarations
            .entry(alias.name.clone())
            .or_insert_with(|| alias.previous.clone());
    }
    let statements = projector.project(&model.statements, None);
    if let Some(d) = limit_error("maxEdges", limits.max_edges, projector.edges) {
        return Err(d);
    }
    let mut participants = Vec::new();
    for p in &model.participants {
        if let Some(prior) = projector.prior_declarations.get(&p.id) {
            if let Some(prior) = prior {
                participants.push(prior.clone());
            } else if projector.used.contains(&p.id) {
                participants.push(Participant {
                    id: p.id.clone(),
                    ast: p.ast.clone(),
                    label: p.id.clone(),
                    kind: "participant",
                    inherited_kind: false,
                    annotator: None,
                    stereotype: None,
                    color: None,
                    emoji: None,
                    width: None,
                    group_id: None,
                    is_starter: None,
                    explicit: false,
                    created_by: None,
                });
            }
            continue;
        }
        if projector.removed.contains(&p.id) && !p.explicit && !projector.used.contains(&p.id) {
            continue;
        }
        if let Some(by) = &p.created_by
            && projector.creation_labels.contains_key(by)
        {
            let mut retained = p.clone();
            retained.created_by = None;
            participants.push(retained);
            continue;
        }
        participants.push(p.clone());
    }
    if let Some(d) = limit_error("maxNodes", limits.max_nodes, participants.len()) {
        return Err(d);
    }
    let mut projected = model.clone();
    projected.statements = statements;
    projected.participants = participants;
    projected.has_implicit_starter = projector.has_implicit_starter;
    Ok(Projected {
        model: projected,
        source: projector.source,
        empty_after: projector.empty_after,
    })
}
