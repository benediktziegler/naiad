// Ported from @mermaid-js/diagram-json 13.0.0-beta.5, `src/parser/parser.ts`,
// `src/parser/statements.ts`, `src/parser/styles.ts`, `src/parser/detect.ts` and `src/codes.ts`,
// and from @mermaid-js/shared 13.0.0-beta.2, `src/parser/fold.ts` (`foldView`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The JSON diagram parser (spec #1519, D793): recursive descent over the lexer's tokens.
//! `grammar/json.ebnf`:
//!
//! ```text
//! json      = { NEWLINE } Header { NEWLINE { NEWLINE } line } { NEWLINE } EOF
//! line      = statement | value          (one value at most)
//! statement = Direction | ClassDef | Class | Style | Fold | AccTitle | AccDescr
//! value     = Object | Array | STRING | NUMBER | TRUE | FALSE | NULL
//! Object    = LBRACE [ Member { COMMA Member } ] RBRACE
//! Member    = STRING COLON value
//! Array     = LBRACKET [ value { COMMA value } ] RBRACKET
//! ```
//!
//! The document is strict RFC 8259 JSON. The first problem in it is one `JSON_PARSE` error at
//! its line and column, and the parse stops there. A repeated key is kept, in source order. The
//! statements stand on lines of their own, before or after the value; their paths are resolved
//! once the value is read.
//!
//! Not ported: statement spans, the AST and the completion probe of the language services.

use std::collections::HashMap;

use naiad_core::parser_kit::{TokenStream, Utf16, kind, significant_tokens};
use naiad_core::preprocess::{Preprocessed, diagram_start, preprocess};
use naiad_core::yaml::{YamlValue, parse_yaml as core_parse_yaml};
use naiad_core::{Diagnostic, Range, Severity};

use crate::lexer::{self as t, lex};
use crate::model::{ClassDef, JsonModel, JsonValue, Member, Span, Styled, ValueKind};
use crate::path::{ROOT_PATH, index_path, key_path, read_path};
use crate::text::{Problem, lossy, number_problem, read_string};
use crate::values::{acc_descr_value, acc_title_value};

/// The JSON document is not valid RFC 8259 JSON: an error, whose range is the first problem.
pub const JSON_PARSE: &str = "JSON_PARSE";
/// An object has a key twice: a warning at the later key; both rows are kept.
pub const JSON_DUPLICATE_KEY: &str = "JSON_DUPLICATE_KEY";
/// A `class` or `style` path names no value: a warning, and the path is ignored.
pub const JSON_PATH_UNKNOWN: &str = "JSON_PATH_UNKNOWN";
/// `$@{ view: collapsed }`: the root has no row to show a fold, so it cannot fold.
pub const JSON_FOLD_ROOT: &str = "JSON_FOLD_ROOT";

/// How deep objects and arrays may nest.
pub const MAX_JSON_DEPTH: usize = 256;

const A_VALUE: &str = "a value: a string, a number, an object, an array, `true`, `false` or `null`";
const NO_TRAILING_COMMA: &str = "; JSON allows no comma after the last entry";
const ONE_VALUE: &str = "a JSON diagram holds one JSON value after its header";

/// Whether `src` is a JSON diagram: `json` or `json-beta`, as a whole word, where the diagram
/// starts (`/^\s*json(?:-beta)?(?![\w-])/`), on the body as written or with its directives
/// and comments cut as upstream's first-party detection cuts them.
pub fn detect(src: &str, pre: &Preprocessed) -> bool {
    detects(src, pre, "json")
}

/// Whether `src` is a YAML diagram: `yaml` or `yaml-beta`, as [`detect`] finds `json`.
pub fn detect_yaml(src: &str, pre: &Preprocessed) -> bool {
    detects(src, pre, "yaml")
}

fn detects(src: &str, pre: &Preprocessed, word: &str) -> bool {
    let start = diagram_start(src, pre);
    let body = &src[start..];
    header_at(body, word) || (body.contains("%%") && header_at(&detect_text(src, start, pre), word))
}

fn header_at(text: &str, word: &str) -> bool {
    let rest = text.trim_start_matches(naiad_core::preprocess::is_space);
    let Some(rest) = rest.strip_prefix(word) else {
        return false;
    };
    let rest = rest.strip_prefix("-beta").unwrap_or(rest);
    !rest
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Upstream's `detectText` with `keepLastLineComment`: the text from `start` with directives
/// removed and each `%%` comment cut from its line, but the last line's.
fn detect_text(src: &str, start: usize, pre: &Preprocessed) -> String {
    let mut text = String::new();
    let mut at = start;
    for d in &pre.directives {
        if d.range.end <= at {
            continue;
        }
        text.push_str(&src[at..at.max(d.range.start)]);
        at = d.range.end;
    }
    text.push_str(&src[at..]);
    let mut out = String::new();
    let mut from = 0;
    let mut search = text.find("%%");
    while let Some(c) = search {
        let Some(eol) = text[c..].find('\n').map(|k| c + k) else {
            break;
        };
        let line = text[..c].rfind('\n').map_or(0, |k| k + 1);
        out.push_str(&text[from..line]);
        out.push_str(text[line..c].trim_end());
        from = eol;
        search = text[from..].find("%%").map(|k| from + k);
    }
    if from == 0 { text } else { out + &text[from..] }
}

/// The parse stopped at its first problem.
struct Stop;

type R<T> = Result<T, Stop>;

/// A diagnostic in UTF-16 offsets.
pub(crate) struct Diag {
    pub code: &'static str,
    pub message: String,
    pub severity: Severity,
    pub range: Span,
}

/// One path of a `class` or `style` statement, or of a fold.
struct Named {
    path: String,
    text: String,
    range: Span,
    class_name: Option<String>,
    styles: Option<Vec<String>>,
    view: Option<&'static str>,
}

/// What the statements say, resolved once the value is read.
#[derive(Default)]
struct StyleStatements {
    defs: Vec<(String, Vec<String>)>,
    named: Vec<Named>,
    folds: Vec<Named>,
}

/// Where a value sits: its path, its AST id and how deep it is.
struct Place {
    path: String,
    ast: String,
    depth: usize,
}

struct Parser<'a> {
    src: &'a [u16],
    t: TokenStream,
    i: usize,
    diags: Vec<Diag>,
    styles: StyleStatements,
    direction: String,
    acc_title: String,
    acc_descr: String,
    has_style: bool,
    has_acc: bool,
    /// A YAML diagram: errors say `Invalid YAML`.
    yaml: bool,
}

/// What an error message calls each kind when it is found where it does not belong.
fn found_kind(k: u16) -> Option<&'static str> {
    Some(match k {
        t::HEADER => "the header",
        t::LBRACE => "`{`",
        t::RBRACE => "`}`",
        t::LBRACKET => "`[`",
        t::RBRACKET => "`]`",
        t::COLON => "`:`",
        t::COMMA => "`,`",
        t::STRING => "a string",
        t::NUMBER => "a number",
        t::TRUE => "`true`",
        t::FALSE => "`false`",
        t::NULL => "`null`",
        t::DIRECTION => "`direction`",
        t::DIRECTION_VALUE => "a direction",
        t::CLASS_DEF => "`classDef`",
        t::CLASS => "`class`",
        t::STYLE => "`style`",
        t::CLASS_NAMES | t::CLASS_NAME => "a class name",
        t::PATHS | t::PATH | t::FOLD_PATH => "a path",
        t::STYLES => "styles",
        t::FOLD_DATA => "`@{ … }`",
        t::ACC_TITLE => "`accTitle`",
        t::ACC_DESCR => "`accDescr`",
        kind::NEWLINE => "a line break",
        kind::EOF => "the end of the text",
        _ => return None,
    })
}

impl Parser<'_> {
    fn kind(&self) -> u16 {
        self.t.kind[self.i]
    }

    fn at(&self, k: u16) -> bool {
        self.kind() == k
    }

    fn start(&self) -> usize {
        self.t.start[self.i] as usize
    }

    fn end(&self) -> usize {
        self.t.end[self.i] as usize
    }

    fn range(&self) -> Span {
        (self.start(), self.end())
    }

    fn text(&self) -> &[u16] {
        &self.src[self.start()..self.end()]
    }

    fn next(&mut self) {
        if self.i + 1 < self.t.len() {
            self.i += 1;
        }
    }

    fn eat(&mut self, k: u16) -> bool {
        if !self.at(k) {
            return false;
        }
        self.next();
        true
    }

    // ---- reporting -----------------------------------------------------------------------

    /// How an error message names the token at the cursor.
    fn found(&self) -> String {
        if self.kind() != kind::ERROR {
            return found_kind(self.kind()).unwrap_or("this text").to_owned();
        }
        let text = self.text();
        if text.len() > 24 {
            format!("`{}…`", lossy(&text[..24]))
        } else {
            format!("`{}`", lossy(text))
        }
    }

    fn fail_at<T>(&mut self, message: &str, range: Span) -> R<T> {
        self.diags.push(Diag {
            code: JSON_PARSE,
            message: format!(
                "Invalid {}: {message}.",
                if self.yaml { "YAML" } else { "JSON" }
            ),
            severity: Severity::Error,
            range,
        });
        Err(Stop)
    }

    fn fail<T>(&mut self, message: &str) -> R<T> {
        let range = self.range();
        self.fail_at(message, range)
    }

    fn expected<T>(&mut self, what: &str, hint: &str) -> R<T> {
        let message = format!("expected {what}, got {}{hint}", self.found());
        self.fail(&message)
    }

    /// A problem inside the token at the cursor.
    fn problem<T>(&mut self, p: &Problem) -> R<T> {
        let start = self.start() + p.at;
        self.fail_at(p.message, (start, start + p.length))
    }

    fn warn(&mut self, code: &'static str, message: String, range: Span) {
        self.diags.push(Diag {
            code,
            message,
            severity: Severity::Warning,
            range,
        });
    }

    // ---- the document --------------------------------------------------------------------

    fn parse(&mut self) -> Option<JsonValue> {
        self.header().ok()?;
        self.document().ok()
    }

    fn blank_lines(&mut self) {
        while self.eat(kind::NEWLINE) {}
    }

    /// `{ NEWLINE } Header`, then a line break or the end of the text.
    fn header(&mut self) -> R<()> {
        self.blank_lines();
        if !self.at(t::HEADER) {
            return self.expected("`json` or `json-beta`", "");
        }
        self.next();
        if !self.at(kind::NEWLINE) && !self.at(kind::EOF) {
            let message = format!(
                "the header stands alone on its line; start the JSON document on the next \
                 line, not with {} here",
                self.found()
            );
            return self.fail(&message);
        }
        Ok(())
    }

    /// The lines after the header, each a statement or the value, then `EOF`.
    fn document(&mut self) -> R<JsonValue> {
        let mut read: Option<JsonValue> = None;
        loop {
            self.blank_lines();
            if self.at(kind::EOF) {
                return match read {
                    Some(v) => Ok(v),
                    None => self.expected("a JSON value", ""),
                };
            }
            let statement = self.statement()?;
            if !statement {
                if read.is_some() {
                    return self.after_value();
                }
                read = Some(self.value(Place {
                    path: ROOT_PATH.into(),
                    ast: ROOT_PATH.into(),
                    depth: 0,
                })?);
            }
            if self.at(kind::NEWLINE) || self.at(kind::EOF) {
                continue;
            }
            if !statement {
                return self.after_value();
            }
            return self.expected("the end of the line after the statement", "");
        }
    }

    /// A YAML diagram after its header: the statement lines, then the YAML body from
    /// `body_start`.
    fn yaml_document(&mut self, body_start: usize) -> R<Option<JsonValue>> {
        self.blank_lines();
        if self.at(t::HEADER) {
            self.next();
        }
        self.line_end()?;
        if self.eat(kind::NEWLINE) {
            loop {
                self.blank_lines();
                if self.at(kind::EOF) || self.start() >= body_start {
                    break;
                }
                if !self.statement()? {
                    return self.expected("a statement", "");
                }
                self.line_end()?;
                if !self.eat(kind::NEWLINE) {
                    break;
                }
            }
        }
        Ok(crate::yaml::parse_yaml_body(
            self.src,
            body_start,
            &mut self.diags,
        ))
    }

    /// The line break or the end of the text after a statement.
    fn line_end(&mut self) -> R<()> {
        if self.at(kind::NEWLINE) || self.at(kind::EOF) {
            return Ok(());
        }
        self.expected("the end of the line after the statement", "")
    }

    fn after_value<T>(&mut self) -> R<T> {
        let message = format!(
            "unexpected {} after the JSON value; {ONE_VALUE}",
            self.found()
        );
        self.fail(&message)
    }

    fn value(&mut self, place: Place) -> R<JsonValue> {
        let range = self.range();
        let kind = match self.kind() {
            t::LBRACE => return self.object(place),
            t::LBRACKET => return self.array(place),
            t::STRING => ValueKind::String(self.string()?, false),
            t::NUMBER => {
                let text = self.text().to_vec();
                if let Some(p) = number_problem(&text) {
                    return self.problem(&p);
                }
                self.next();
                ValueKind::Number(lossy(&text))
            }
            t::TRUE | t::FALSE => {
                let b = self.at(t::TRUE);
                self.next();
                ValueKind::Boolean(b)
            }
            t::NULL => {
                self.next();
                ValueKind::Null
            }
            _ => return self.expected(A_VALUE, ""),
        };
        Ok(JsonValue {
            path: place.path,
            ast: place.ast,
            range,
            kind,
        })
    }

    /// The text of the string at the cursor, which it consumes.
    fn string(&mut self) -> R<Vec<u16>> {
        match read_string(self.text()) {
            Ok(s) => {
                self.next();
                Ok(s)
            }
            Err(p) => self.problem(&p),
        }
    }

    /// The opener of an object or array: checks the depth and consumes it.
    fn open(&mut self, place: &Place) -> R<usize> {
        if place.depth >= MAX_JSON_DEPTH {
            return self.fail(&format!(
                "the value is nested deeper than {MAX_JSON_DEPTH} levels"
            ));
        }
        let start = self.start();
        self.next();
        Ok(start)
    }

    /// The closer at the cursor, consumed; the value's range.
    fn close(&mut self, start: usize) -> Span {
        let range = (start, self.end());
        self.next();
        range
    }

    fn object(&mut self, place: Place) -> R<JsonValue> {
        let start = self.open(&place)?;
        let mut members = Vec::new();
        let mut seen: HashMap<Vec<u16>, usize> = HashMap::new();
        if !self.at(t::RBRACE) {
            loop {
                let m = self.member(&place, &mut seen, members.is_empty())?;
                members.push(m);
                if !self.eat(t::COMMA) {
                    break;
                }
            }
            if !self.at(t::RBRACE) {
                return self.expected("`,` or `}`", "");
            }
        }
        let range = self.close(start);
        Ok(JsonValue {
            path: place.path,
            ast: place.ast,
            range,
            kind: ValueKind::Object(members),
        })
    }

    fn member(
        &mut self,
        place: &Place,
        seen: &mut HashMap<Vec<u16>, usize>,
        first: bool,
    ) -> R<Member> {
        if !self.at(t::STRING) {
            let what = if first {
                "a key in double quotes or `}`"
            } else {
                "a key in double quotes"
            };
            let hint = if self.at(t::RBRACE) {
                NO_TRAILING_COMMA
            } else {
                ""
            };
            return self.expected(what, hint);
        }
        let key_range = self.range();
        let key = self.string()?;
        if !self.eat(t::COLON) {
            return self.expected("`:` after the key", "");
        }
        let n = seen.get(&key).copied().unwrap_or(0) + 1;
        seen.insert(key.clone(), n);
        if n > 1 {
            self.warn(
                JSON_DUPLICATE_KEY,
                format!(
                    "The key \"{}\" is used more than once; every row is drawn.",
                    lossy(&key)
                ),
                key_range,
            );
        }
        let path = key_path(&place.path, &key);
        // Under a repeated key the ids go through its `@n`, so no two values share one.
        let id = key_path(&place.ast, &key);
        let ast = if n == 1 { id } else { format!("{id}@{n}") };
        let value = self.value(Place {
            path,
            ast,
            depth: place.depth + 1,
        })?;
        Ok(Member {
            key,
            key_range,
            value,
        })
    }

    fn array(&mut self, place: Place) -> R<JsonValue> {
        let start = self.open(&place)?;
        let mut items = Vec::new();
        if !self.at(t::RBRACKET) {
            loop {
                if self.at(t::RBRACKET) {
                    return self.expected("a value", NO_TRAILING_COMMA);
                }
                let path = index_path(&place.path, items.len());
                let ast = index_path(&place.ast, items.len());
                let item = self.value(Place {
                    path,
                    ast,
                    depth: place.depth + 1,
                })?;
                items.push(item);
                if !self.eat(t::COMMA) {
                    break;
                }
            }
            if !self.at(t::RBRACKET) {
                return self.expected("`,` or `]`", "");
            }
        }
        let range = self.close(start);
        Ok(JsonValue {
            path: place.path,
            ast: place.ast,
            range,
            kind: ValueKind::Array(items),
        })
    }

    // ---- statements ----------------------------------------------------------------------

    /// The statement at the cursor, if one starts there; says whether one did.
    fn statement(&mut self) -> R<bool> {
        match self.kind() {
            t::DIRECTION => self.direction_statement()?,
            t::CLASS_DEF | t::CLASS | t::STYLE => self.style_statement()?,
            t::FOLD_PATH => self.fold_statement()?,
            t::ACC_TITLE | t::ACC_DESCR => self.accessibility_statement()?,
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn accessibility_statement(&mut self) -> R<()> {
        let title = self.at(t::ACC_TITLE);
        let image = lossy(self.text());
        let range = self.range();
        if !title && !image.ends_with('}') && {
            let rest = image.strip_prefix("accDescr").unwrap_or("");
            rest.trim_start_matches([' ', '\t']).starts_with('{')
        } {
            return self.fail_at(
                "the `accDescr {` has no closing `}`",
                (range.0, range.0 + "accDescr".len()),
            );
        }
        self.next();
        self.has_acc = true;
        if title {
            self.acc_title = acc_title_value(&image);
        } else {
            self.acc_descr = acc_descr_value(&image);
        }
        Ok(())
    }

    /// `DIRECTION DIRECTION_VALUE`: the last one wins; `TD` is `TB` (D846).
    fn direction_statement(&mut self) -> R<()> {
        self.next();
        if !self.at(t::DIRECTION_VALUE) {
            return self.expected("`TB`, `TD`, `BT`, `LR` or `RL` after `direction`", "");
        }
        let text = lossy(self.text());
        self.direction = if text == "TD" { "TB".into() } else { text };
        self.next();
        Ok(())
    }

    /// `FOLD_PATH FOLD_DATA` (#1527, D796): `path@{ view: collapsed }`.
    fn fold_statement(&mut self) -> R<()> {
        let text = self.text().to_vec();
        let path_range = self.range();
        let path = match read_path(&text) {
            Ok(p) => p,
            Err(p) => return self.problem(&p),
        };
        self.next();
        let Some(view) = fold_view(&lossy(self.text()), &["collapsed", "expanded"]) else {
            let message = format!(
                "`@{{ … }}` in a {} diagram takes only `view: collapsed` or `view: expanded`, \
                 which fold or open a subtree",
                if self.yaml { "YAML" } else { "JSON" }
            );
            return self.fail(&message);
        };
        self.next();
        self.styles.folds.push(Named {
            path,
            text: lossy(&text),
            range: path_range,
            class_name: None,
            styles: None,
            view: Some(view),
        });
        Ok(())
    }

    fn style_statement(&mut self) -> R<()> {
        let k = self.kind();
        self.next();
        if k == t::CLASS_DEF {
            let names = self.class_names(t::CLASS_NAMES)?;
            let styles = self.style_list()?;
            for name in names {
                match self.styles.defs.iter_mut().find(|(n, _)| *n == name) {
                    Some((_, list)) => list.extend(styles.iter().cloned()),
                    None => self.styles.defs.push((name, styles.clone())),
                }
            }
        } else if k == t::CLASS {
            let paths = self.paths(t::PATHS)?;
            let class_name = self.class_names(t::CLASS_NAME)?.remove(0);
            for mut p in paths {
                p.class_name = Some(class_name.clone());
                self.styles.named.push(p);
            }
        } else {
            let paths = self.paths(t::PATH)?;
            let styles = self.style_list()?;
            for mut p in paths {
                p.styles = Some(styles.clone());
                self.styles.named.push(p);
            }
        }
        self.has_style = true;
        Ok(())
    }

    /// The class names of the token `k` at the cursor, which it consumes.
    fn class_names(&mut self, k: u16) -> R<Vec<String>> {
        if !self.at(k) {
            return self.expected("a class name", "");
        }
        let text = lossy(self.text());
        let names: Vec<String> = if k == t::CLASS_NAME {
            vec![text]
        } else {
            text.split(',').map(str::to_owned).collect()
        };
        for name in &names {
            if !is_class_name(name) {
                return self.fail(&format!(
                    "`{name}` is not a class name; a class name is letters, digits, `_` and \
                     `-`, starting with a letter or `_`"
                ));
            }
        }
        self.next();
        Ok(names)
    }

    /// The paths of the token `k` at the cursor, which it consumes: a `class` takes a list, a
    /// `style` one path.
    fn paths(&mut self, k: u16) -> R<Vec<Named>> {
        if !self.at(k) {
            return self.expected("a path", "");
        }
        let token = self.text().to_vec();
        let mut out = Vec::new();
        let mut from = 0;
        while from <= token.len() {
            let end = if k == t::PATHS {
                list_end(&token, from)
            } else {
                token.len()
            };
            if k == t::PATH && list_end(&token, from) < token.len() {
                return self
                    .fail("`style` names one path; use `class` and a `classDef` for several");
            }
            let text = &token[from..end];
            let path = match read_path(text) {
                Ok(p) => p,
                Err(p) => {
                    return self.problem(&Problem {
                        at: p.at + from,
                        ..p
                    });
                }
            };
            let start = self.start() + from;
            out.push(Named {
                path,
                text: lossy(text),
                range: (start, start + text.len()),
                class_name: None,
                styles: None,
                view: None,
            });
            from = end + 1;
        }
        self.next();
        Ok(out)
    }

    /// The styles at the cursor, split at each comma, which it consumes.
    fn style_list(&mut self) -> R<Vec<String>> {
        if !self.at(t::STYLES) {
            return self.expected("the styles, such as `fill:#f96,stroke:#333`", "");
        }
        let styles = lossy(self.text())
            .split(',')
            .map(|s| naiad_core::preprocess::js_trim(s).to_owned())
            .collect();
        self.next();
        Ok(styles)
    }

    // ---- the model -----------------------------------------------------------------------

    /// The model's `classDefs`, `styled`, `folded` and `expanded`, once the value is read. Path
    /// warnings only when the value was read.
    fn resolve(&mut self, root: Option<&JsonValue>) -> (Vec<Styled>, Vec<String>, Vec<String>) {
        let mut values: HashMap<&str, &JsonValue> = HashMap::new();
        if let Some(root) = root {
            values_by_path(root, &mut values);
        }
        let mut warnings = Vec::new();
        let mut warn = |n: &Named, message: String, code: &'static str| {
            if root.is_some() {
                warnings.push((code, message, n.range));
            }
        };
        // The view of each folded or opened value: the last statement wins, the first naming
        // keeps its place.
        let mut views: Vec<(String, &'static str)> = Vec::new();
        for n in &self.styles.folds {
            let value = values.get(n.path.as_str());
            let view = n.view.unwrap_or("collapsed");
            if view == "collapsed" && n.path == ROOT_PATH {
                warn(
                    n,
                    "The root cannot be folded: it has no row to show the fold, so the statement \
                     is ignored."
                        .into(),
                    JSON_FOLD_ROOT,
                );
                continue;
            }
            let Some(value) =
                value.filter(|v| matches!(v.kind, ValueKind::Object(_) | ValueKind::Array(_)))
            else {
                warn(n, unknown_path(n, "object or array"), JSON_PATH_UNKNOWN);
                continue;
            };
            if !value.nested() {
                warn(
                    n,
                    format!(
                        "The value at `{}` is empty: it has nothing to fold, so the statement is \
                         ignored.",
                        n.text
                    ),
                    JSON_PATH_UNKNOWN,
                );
                continue;
            }
            match views.iter_mut().find(|(a, _)| *a == value.ast) {
                Some(slot) => slot.1 = view,
                None => views.push((value.ast.clone(), view)),
            }
        }
        let mut styled: Vec<Styled> = Vec::new();
        for n in &self.styles.named {
            let Some(value) = values.get(n.path.as_str()) else {
                warn(n, unknown_path(n, "value"), JSON_PATH_UNKNOWN);
                continue;
            };
            let ast = &value.ast;
            let entry = match styled.iter().position(|s| s.ast == *ast) {
                Some(i) => &mut styled[i],
                None => {
                    styled.push(Styled {
                        ast: ast.clone(),
                        classes: Vec::new(),
                        styles: Vec::new(),
                    });
                    styled.last_mut().expect("pushed")
                }
            };
            if let Some(c) = &n.class_name {
                entry.classes.push(c.clone());
            }
            if let Some(s) = &n.styles {
                entry.styles.extend(s.iter().cloned());
            }
        }
        for (code, message, range) in warnings {
            self.warn(code, message, range);
        }
        let asts = |view: &str| {
            views
                .iter()
                .filter(|(_, v)| *v == view)
                .map(|(a, _)| a.clone())
                .collect::<Vec<_>>()
        };
        (styled, asts("collapsed"), asts("expanded"))
    }
}

fn unknown_path(n: &Named, what: &str) -> String {
    format!(
        "No {what} has the path `{}`, so the statement leaves it out.",
        n.text
    )
}

/// The value of each path, the first value of a path winning. A repeated key's later values,
/// and all under them, are named by no path.
fn values_by_path<'v>(value: &'v JsonValue, out: &mut HashMap<&'v str, &'v JsonValue>) {
    out.entry(value.path.as_str()).or_insert(value);
    match &value.kind {
        ValueKind::Object(members) => {
            let mut seen: Vec<&[u16]> = Vec::new();
            for m in members {
                if seen.contains(&m.key.as_slice()) {
                    continue;
                }
                seen.push(&m.key);
                values_by_path(&m.value, out);
            }
        }
        ValueKind::Array(items) => {
            for item in items {
                values_by_path(item, out);
            }
        }
        _ => {}
    }
}

/// `/^[A-Za-z_][\w-]*$/`.
fn is_class_name(s: &str) -> bool {
    let mut chars = s.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Where the path that starts at `from` of a `class` list ends: at a comma outside a quoted key.
fn list_end(token: &[u16], from: usize) -> usize {
    let mut quoted = false;
    let mut j = from;
    while j < token.len() {
        let ch = token[j];
        if quoted && ch == 0x5c {
            j += 1;
        } else if ch == 0x22 {
            quoted = !quoted;
        } else if ch == 0x2c && !quoted {
            return j;
        }
        j += 1;
    }
    token.len()
}

/// The view `data`, the `@{ … }` of a statement as written, names when it is closed and holds
/// exactly `view: <one of views>`.
fn fold_view(data: &str, views: &[&'static str]) -> Option<&'static str> {
    if !data.starts_with("@{") || !data.ends_with('}') {
        return None;
    }
    let r = core_parse_yaml(&data[1..]);
    if r.diagnostics.iter().any(|d| d.severity == Severity::Error) {
        return None;
    }
    let map = match &r.value {
        YamlValue::Map(m) if m.len() == 1 => m,
        _ => return None,
    };
    let view = map.iter().find(|(k, _)| k == "view").map(|(_, v)| v)?;
    views
        .iter()
        .find(|v| matches!(view, YamlValue::String(s) if s == *v))
        .copied()
}

/// Parses a JSON diagram. Never fails: problems are error diagnostics. Without `pre`, the
/// source is preprocessed here and the preprocessor's diagnostics come first.
pub fn parse(src: &str, pre: Option<&Preprocessed>) -> (JsonModel, Vec<Diagnostic>) {
    parse_as(src, pre, false)
}

/// Parses a YAML diagram (spec #1626, D868) into the JSON diagram's model. Never fails:
/// problems are error diagnostics, as in [`parse`].
pub fn parse_yaml(src: &str, pre: Option<&Preprocessed>) -> (JsonModel, Vec<Diagnostic>) {
    parse_as(src, pre, true)
}

/// Parses a JSON or YAML diagram: a YAML one when `src` has the `yaml` header, as upstream's
/// plugin picks the parser.
pub fn parse_any(src: &str, pre: Option<&Preprocessed>) -> (JsonModel, Vec<Diagnostic>) {
    match pre {
        Some(p) => parse_with(src, p, Vec::new(), detect_yaml(src, p)),
        None => {
            let p = preprocess(src);
            parse_with(src, &p, p.diagnostics.clone(), detect_yaml(src, &p))
        }
    }
}

fn parse_as(src: &str, pre: Option<&Preprocessed>, yaml: bool) -> (JsonModel, Vec<Diagnostic>) {
    match pre {
        Some(p) => parse_with(src, p, Vec::new(), yaml),
        None => {
            let p = preprocess(src);
            parse_with(src, &p, p.diagnostics.clone(), yaml)
        }
    }
}

/// Parses with `pre`, after `diagnostics` (the preprocessor's, when preprocessed here).
fn parse_with(
    src: &str,
    pre: &Preprocessed,
    mut diagnostics: Vec<Diagnostic>,
    yaml: bool,
) -> (JsonModel, Vec<Diagnostic>) {
    let utf = Utf16::new(src);
    let units = &utf.units;
    let directives: Vec<(usize, usize)> = pre
        .directives
        .iter()
        .map(|d| (utf.unit(d.range.start), utf.unit(d.range.end)))
        .collect();
    let body_from = utf.unit(pre.body_start);
    let mut header = None;
    let tokens = if yaml {
        let dir_end: HashMap<usize, usize> = directives.iter().copied().collect();
        let h = crate::yaml::scan_header(units, utf.unit(diagram_start(src, pre)), &dir_end);
        let fallback = h.error.is_none().then_some(h.range);
        let (tokens, body_start) = t::lex_yaml(units, body_from, &directives, fallback);
        header = Some((h, body_start));
        tokens
    } else {
        lex(units, body_from, &directives)
    };
    let mut p = Parser {
        src: units,
        t: significant_tokens(tokens, t::TRIVIA),
        i: 0,
        diags: Vec::new(),
        styles: StyleStatements::default(),
        direction: "LR".into(),
        acc_title: String::new(),
        acc_descr: String::new(),
        has_style: false,
        has_acc: false,
        yaml,
    };
    let root = match header {
        None => p.parse(),
        Some((h, body_start)) => match h.error {
            Some(e) => {
                p.diags.push(e);
                None
            }
            None => p.yaml_document(body_start).ok().flatten(),
        },
    };
    let (styled, folded, expanded) = p.resolve(root.as_ref());
    let model = JsonModel {
        root,
        title: pre.front_matter.as_ref().and_then(|f| f.title.clone()),
        direction: p.direction.clone(),
        class_defs: p
            .styles
            .defs
            .iter()
            .map(|(name, styles)| ClassDef {
                name: name.clone(),
                styles: styles.clone(),
            })
            .collect(),
        styled,
        folded,
        expanded,
        acc_title: p.acc_title.clone(),
        acc_descr: p.acc_descr.clone(),
        has_style_statements: p.has_style,
        has_acc_statements: p.has_acc,
    };
    for d in p.diags {
        let range = Range::new(utf.byte(d.range.0), utf.byte_ceil(d.range.1));
        diagnostics.push(match d.severity {
            Severity::Error => Diagnostic::error(d.code, d.message, range),
            _ => Diagnostic::warning(d.code, d.message, range),
        });
    }
    (model, diagnostics)
}
