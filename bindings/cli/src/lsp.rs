//! `naiad lsp`: a language server over standard input and output.
//!
//! It follows konform's design (itself modelled on ruff's): `lsp-server` runs the reader and
//! writer threads, and the server is one loop over its messages. Edited documents are marked
//! stale and checked only when no message is waiting, so a burst of keystrokes costs one
//! check. Documents are Mermaid files or documentation files with Mermaid blocks (Markdown,
//! reStructuredText, AsciiDoc, Org), checked as `naiad check` checks them, with the settings
//! of the nearest `naiad.toml` or `[tool.naiad]` above the workspace root.
//!
//! Features: diagnostics (pulled when the client supports it, else pushed), completion of the
//! diagram keyword and of a flowchart's direction, hover on the diagram keyword, and semantic
//! tokens: syntax highlighting with Mermaid's Monarch grammars (see [`crate::highlight`]),
//! in documentation files for their Mermaid blocks.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use lsp_server::{Connection, ErrorCode, Message, Notification, Request, RequestId, Response};
use lsp_types::{self as lsp, notification as n, request as r};
use lsp_types::{notification::Notification as _, request::Request as _};
use naiad::{Options, Severity};
use serde_json::{Value, json};

use crate::check::{self, Checked, NamedFiles};
use crate::extract::{self, Format};
use crate::highlight::{self, Grammars, Token};
use crate::keywords::{self, DIRECTIONS, KEYWORDS};
use crate::position::{LineIndex, Position, Unit};
use crate::settings::Settings;

/// Documents larger than this get one notice instead of a check.
const MAX_DOCUMENT_BYTES: usize = check::MAX_DOCUMENT_BYTES as usize;

/// Runs the server on standard input and output until the client exits; returns the exit
/// code (0 after `shutdown` and `exit`, 1 otherwise).
pub fn run(options: Option<Options>) -> u8 {
    let (connection, io) = Connection::stdio();
    let code = serve(&connection, options);
    drop(connection);
    // The writer thread ends once the connection's sender is gone; a reader blocked on a
    // client that never closes standard input is left behind with the process.
    let _ = io.join();
    code
}

/// Runs the server on `connection`.
pub fn serve(connection: &Connection, options: Option<Options>) -> u8 {
    let Ok((id, params)) = connection.initialize_start() else {
        return 1;
    };
    let init: lsp::InitializeParams = serde_json::from_value(params).unwrap_or_default();
    let mut server = Server::new(connection, &init, options);
    let result = json!({
        "capabilities": server.capabilities(),
        "serverInfo": {"name": "naiad", "version": env!("CARGO_PKG_VERSION")},
    });
    if connection.initialize_finish(id, result).is_err() {
        return 1;
    }
    server.started();
    server.main_loop()
}

/// An open document.
struct Document {
    uri: lsp::Uri,
    text: String,
    format: Option<Format>,
}

struct Server<'a> {
    connection: &'a Connection,
    root: PathBuf,
    settings: Settings,
    /// Options from the command line, which win over the settings file's.
    options: Option<Options>,
    documents: BTreeMap<String, Document>,
    stale: BTreeSet<String>,
    unit: Unit,
    pull: bool,
    refresh: bool,
    watch: bool,
    next_id: i32,
    notices: Vec<(lsp::MessageType, String)>,
    grammars: Grammars,
}

/// The semantic token types, as `@mermaid-js/language-service`'s `semantic-tokens.js` names
/// them (the ones the Monarch tokens map to).
const TOKEN_TYPES: [lsp::SemanticTokenType; 9] = [
    lsp::SemanticTokenType::KEYWORD,
    lsp::SemanticTokenType::STRING,
    lsp::SemanticTokenType::OPERATOR,
    lsp::SemanticTokenType::NUMBER,
    lsp::SemanticTokenType::COMMENT,
    lsp::SemanticTokenType::VARIABLE,
    lsp::SemanticTokenType::ENUM_MEMBER,
    lsp::SemanticTokenType::MACRO,
    lsp::SemanticTokenType::FUNCTION,
];

/// A Monarch token's index in [`TOKEN_TYPES`], as upstream maps its token categories
/// (punctuation is an operator, a constant an enum member, meta a macro).
fn token_type(token: Token) -> Option<u32> {
    Some(match token {
        Token::Plain => return None,
        Token::Keyword => 0,
        Token::String => 1,
        Token::Operator | Token::Delimiter => 2,
        Token::Number => 3,
        Token::Comment => 4,
        Token::Variable => 5,
        Token::Constant => 6,
        Token::Annotation => 7,
        Token::Function => 8,
    })
}

impl<'a> Server<'a> {
    fn new(
        connection: &'a Connection,
        init: &lsp::InitializeParams,
        options: Option<Options>,
    ) -> Self {
        let caps = &init.capabilities;
        let utf8 = caps
            .general
            .as_ref()
            .and_then(|g| g.position_encodings.as_ref())
            .is_some_and(|e| e.contains(&lsp::PositionEncodingKind::UTF8));
        let pull = caps
            .text_document
            .as_ref()
            .is_some_and(|t| t.diagnostic.is_some());
        let refresh = caps
            .workspace
            .as_ref()
            .and_then(|w| w.diagnostic.as_ref())
            .and_then(|d| d.refresh_support)
            .unwrap_or(false);
        let watch = caps
            .workspace
            .as_ref()
            .and_then(|w| w.did_change_watched_files.as_ref())
            .and_then(|w| w.dynamic_registration)
            .unwrap_or(false);
        #[allow(deprecated)] // `root_uri` and `root_path` are what older clients send.
        let root = init
            .workspace_folders
            .iter()
            .flatten()
            .map(|f| &f.uri)
            .chain(init.root_uri.as_ref())
            .find_map(uri_path)
            .or_else(|| init.root_path.as_ref().map(PathBuf::from))
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_default();
        let mut server = Server {
            connection,
            settings: Settings::defaults(root.clone()),
            root,
            options,
            documents: BTreeMap::new(),
            stale: BTreeSet::new(),
            unit: if utf8 { Unit::Bytes } else { Unit::Utf16 },
            pull,
            refresh,
            watch,
            next_id: 0,
            notices: Vec::new(),
            grammars: Grammars::default(),
        };
        server.load_settings();
        server
    }

    fn capabilities(&self) -> lsp::ServerCapabilities {
        lsp::ServerCapabilities {
            position_encoding: Some(if self.unit == Unit::Bytes {
                lsp::PositionEncodingKind::UTF8
            } else {
                lsp::PositionEncodingKind::UTF16
            }),
            text_document_sync: Some(lsp::TextDocumentSyncCapability::Options(
                lsp::TextDocumentSyncOptions {
                    open_close: Some(true),
                    change: Some(lsp::TextDocumentSyncKind::INCREMENTAL),
                    save: Some(lsp::TextDocumentSyncSaveOptions::Supported(true)),
                    ..Default::default()
                },
            )),
            diagnostic_provider: self.pull.then(|| {
                lsp::DiagnosticServerCapabilities::Options(lsp::DiagnosticOptions {
                    identifier: Some("naiad".into()),
                    inter_file_dependencies: true,
                    workspace_diagnostics: false,
                    work_done_progress_options: Default::default(),
                })
            }),
            completion_provider: Some(lsp::CompletionOptions {
                trigger_characters: Some(vec![" ".into()]),
                ..Default::default()
            }),
            hover_provider: Some(lsp::HoverProviderCapability::Simple(true)),
            semantic_tokens_provider: Some(
                lsp::SemanticTokensServerCapabilities::SemanticTokensOptions(
                    lsp::SemanticTokensOptions {
                        legend: lsp::SemanticTokensLegend {
                            token_types: TOKEN_TYPES.to_vec(),
                            token_modifiers: Vec::new(),
                        },
                        full: Some(lsp::SemanticTokensFullOptions::Bool(true)),
                        range: None,
                        work_done_progress_options: Default::default(),
                    },
                ),
            ),
            ..Default::default()
        }
    }

    /// After the handshake: watch the settings files, show what went wrong reading them.
    fn started(&mut self) {
        if self.watch {
            let watchers: Vec<Value> = ["**/naiad.toml", "**/pyproject.toml"]
                .iter()
                .map(|g| json!({"globPattern": g}))
                .collect();
            self.request(
                r::RegisterCapability::METHOD,
                json!({"registrations": [{
                    "id": "naiad-settings",
                    "method": n::DidChangeWatchedFiles::METHOD,
                    "registerOptions": {"watchers": watchers},
                }]}),
            );
        }
        self.show_notices();
    }

    fn load_settings(&mut self) {
        self.settings = match Settings::discover(&self.root) {
            Ok(s) => s,
            Err(e) => {
                self.notices.push((
                    lsp::MessageType::ERROR,
                    format!("naiad: invalid settings: {e}"),
                ));
                Settings::defaults(self.root.clone())
            }
        };
        if let Some(o) = &self.options {
            self.settings.checker.options = o.clone();
        }
        for d in self.settings.checker.option_warnings() {
            self.notices
                .push((lsp::MessageType::WARNING, format!("naiad: {}", d.message)));
        }
    }

    fn show_notices(&mut self) {
        for (typ, message) in std::mem::take(&mut self.notices) {
            self.notify(
                n::ShowMessage::METHOD,
                lsp::ShowMessageParams { typ, message },
            );
        }
    }

    fn main_loop(&mut self) -> u8 {
        loop {
            let message = match self.connection.receiver.try_recv() {
                Ok(m) => m,
                Err(_) => {
                    self.flush();
                    match self.connection.receiver.recv() {
                        Ok(m) => m,
                        Err(_) => return 1, // The client went away without `exit`.
                    }
                }
            };
            match message {
                Message::Request(req) => {
                    self.flush();
                    match self.connection.handle_shutdown(&req) {
                        Ok(true) => return 0,
                        Ok(false) => self.handle_request(req),
                        Err(_) => return 1,
                    }
                }
                Message::Notification(note) => {
                    if note.method == n::Exit::METHOD {
                        return 1; // `exit` before `shutdown`.
                    }
                    self.handle_notification(note);
                }
                Message::Response(_) => {}
            }
        }
    }

    /// Publishes the diagnostics of stale documents (with push diagnostics).
    fn flush(&mut self) {
        for uri in std::mem::take(&mut self.stale) {
            if self.pull {
                continue;
            }
            let Some(doc) = self.documents.get(&uri) else {
                continue;
            };
            let params = lsp::PublishDiagnosticsParams {
                uri: doc.uri.clone(),
                diagnostics: self.diagnostics(doc),
                version: None,
            };
            self.notify(n::PublishDiagnostics::METHOD, params);
        }
    }

    fn handle_request(&mut self, req: Request) {
        let id = req.id.clone();
        let result = match req.method.as_str() {
            r::DocumentDiagnosticRequest::METHOD => params::<lsp::DocumentDiagnosticParams>(req)
                .map(|p| {
                    let items = self
                        .documents
                        .get(p.text_document.uri.as_str())
                        .map(|d| self.diagnostics(d))
                        .unwrap_or_default();
                    json!(lsp::DocumentDiagnosticReport::Full(
                        lsp::RelatedFullDocumentDiagnosticReport {
                            related_documents: None,
                            full_document_diagnostic_report: lsp::FullDocumentDiagnosticReport {
                                result_id: None,
                                items,
                            },
                        }
                    ))
                }),
            r::Completion::METHOD => params::<lsp::CompletionParams>(req).map(|p| {
                let at = &p.text_document_position;
                match self.documents.get(at.text_document.uri.as_str()) {
                    Some(doc) => json!(self.complete(doc, at.position)),
                    None => Value::Null,
                }
            }),
            r::HoverRequest::METHOD => params::<lsp::HoverParams>(req).map(|p| {
                let at = &p.text_document_position_params;
                match self.documents.get(at.text_document.uri.as_str()) {
                    Some(doc) => json!(self.hover(doc, at.position)),
                    None => Value::Null,
                }
            }),
            r::SemanticTokensFullRequest::METHOD => {
                params::<lsp::SemanticTokensParams>(req).map(|p| {
                    let data = match self.documents.get(p.text_document.uri.as_str()) {
                        Some(doc) => semantic_tokens(&mut self.grammars, doc, self.unit),
                        None => Vec::new(),
                    };
                    json!(lsp::SemanticTokens {
                        result_id: None,
                        data,
                    })
                })
            }
            method => Err((
                ErrorCode::MethodNotFound,
                format!("naiad does not handle {method}"),
            )),
        };
        let response = match result {
            Ok(value) => Response::new_ok(id, value),
            Err((code, message)) => Response::new_err(id, code as i32, message),
        };
        let _ = self.connection.sender.send(response.into());
    }

    fn handle_notification(&mut self, note: Notification) {
        match note.method.as_str() {
            n::DidOpenTextDocument::METHOD => {
                if let Ok(p) =
                    note.extract::<lsp::DidOpenTextDocumentParams>(n::DidOpenTextDocument::METHOD)
                {
                    let item = p.text_document;
                    let format = Format::of_language_id(&item.language_id).or_else(|| {
                        uri_path(&item.uri).and_then(|path| self.settings.format_of(&path))
                    });
                    let key = item.uri.as_str().to_owned();
                    self.documents.insert(
                        key.clone(),
                        Document {
                            uri: item.uri,
                            text: item.text,
                            format,
                        },
                    );
                    self.stale.insert(key);
                }
            }
            n::DidChangeTextDocument::METHOD => {
                if let Ok(p) = note
                    .extract::<lsp::DidChangeTextDocumentParams>(n::DidChangeTextDocument::METHOD)
                {
                    let key = p.text_document.uri.as_str().to_owned();
                    let unit = self.unit;
                    if let Some(doc) = self.documents.get_mut(&key) {
                        for change in p.content_changes {
                            apply_change(&mut doc.text, change, unit);
                        }
                        self.stale.insert(key);
                    }
                }
            }
            n::DidSaveTextDocument::METHOD => {
                // Diagram files a document names may have changed on disk.
                let keys: Vec<String> = self.documents.keys().cloned().collect();
                self.stale.extend(keys);
            }
            n::DidCloseTextDocument::METHOD => {
                if let Ok(p) =
                    note.extract::<lsp::DidCloseTextDocumentParams>(n::DidCloseTextDocument::METHOD)
                {
                    let key = p.text_document.uri.as_str();
                    self.stale.remove(key);
                    if self.documents.remove(key).is_some() && !self.pull {
                        let params = lsp::PublishDiagnosticsParams {
                            uri: p.text_document.uri,
                            diagnostics: Vec::new(),
                            version: None,
                        };
                        self.notify(n::PublishDiagnostics::METHOD, params);
                    }
                }
            }
            n::DidChangeWatchedFiles::METHOD | n::DidChangeConfiguration::METHOD => {
                self.load_settings();
                self.show_notices();
                let keys: Vec<String> = self.documents.keys().cloned().collect();
                self.stale.extend(keys);
                if self.pull && self.refresh {
                    self.request(r::WorkspaceDiagnosticRefresh::METHOD, Value::Null);
                }
            }
            _ => {}
        }
    }

    fn notify(&self, method: &str, params: impl serde::Serialize) {
        let _ = self
            .connection
            .sender
            .send(Notification::new(method.to_owned(), params).into());
    }

    fn request(&mut self, method: &str, params: impl serde::Serialize) {
        self.next_id += 1;
        let id = RequestId::from(format!("naiad-{}", self.next_id));
        let _ = self
            .connection
            .sender
            .send(Request::new(id, method.to_owned(), params).into());
    }

    fn range(&self, index: &LineIndex<'_>, start: usize, end: usize) -> lsp::Range {
        let p = |o| {
            let Position { line, column } = index.position(o, self.unit);
            lsp::Position::new(saturate(line), saturate(column))
        };
        lsp::Range::new(p(start), p(end.max(start)))
    }

    fn diagnostics(&self, doc: &Document) -> Vec<lsp::Diagnostic> {
        let Some(format) = doc.format else {
            return Vec::new();
        };
        let index = LineIndex::new(&doc.text);
        if doc.text.len() > MAX_DOCUMENT_BYTES {
            return vec![lsp::Diagnostic {
                range: self.range(&index, 0, 0),
                severity: Some(lsp::DiagnosticSeverity::INFORMATION),
                source: Some("naiad".into()),
                message:
                    "naiad does not check documents this large in the editor; run `naiad check`."
                        .into(),
                ..Default::default()
            }];
        }
        let dir = uri_path(&doc.uri).and_then(|p| p.parent().map(Path::to_path_buf));
        // An untitled document (no folder) names files relative to the workspace root.
        let dir = dir.unwrap_or_else(|| self.root.clone());
        let files = NamedFiles::new(&self.settings.root, Some(&dir));
        let checked = self
            .settings
            .checker
            .document(&doc.text, format, Some(&dir), &mut |p| files.read(p));
        self.convert(&index, &checked)
    }

    fn convert(&self, index: &LineIndex<'_>, checked: &Checked) -> Vec<lsp::Diagnostic> {
        let mut out = Vec::new();
        for f in &checked.findings {
            let d = &f.diagnostic;
            let mut diagnostic = lsp::Diagnostic {
                range: self.range(index, d.range.start, d.range.end),
                severity: Some(match d.severity {
                    Severity::Error => lsp::DiagnosticSeverity::ERROR,
                    Severity::Warning => lsp::DiagnosticSeverity::WARNING,
                }),
                code: Some(lsp::NumberOrString::String(d.code.clone())),
                source: Some("naiad".into()),
                message: d.message.clone(),
                ..Default::default()
            };
            // A problem in a diagram file the document names goes on the naming line, with a
            // link to its place in the file.
            if let Some(path) = &f.file {
                let opening = checked.openings.get(f.diagram).copied().unwrap_or_default();
                diagnostic.range = self.range(index, opening.start, opening.end);
                let text = checked
                    .files
                    .iter()
                    .find(|(p, _)| p == path)
                    .and_then(|(_, t)| t.as_deref())
                    .unwrap_or("");
                let file_index = LineIndex::new(text);
                let at = file_index.position(d.range.start, Unit::Chars);
                diagnostic.message = format!(
                    "{}:{}:{}: {}",
                    path.display(),
                    at.line + 1,
                    at.column + 1,
                    d.message
                );
                if let Some(uri) = path_uri(path) {
                    diagnostic.related_information =
                        Some(vec![lsp::DiagnosticRelatedInformation {
                            location: lsp::Location {
                                uri,
                                range: self.range(&file_index, d.range.start, d.range.end),
                            },
                            message: d.message.clone(),
                        }]);
                }
            }
            out.push(diagnostic);
        }
        out
    }

    /// The block of `doc` at `position`, with the offset in its text.
    fn block_at(&self, doc: &Document, position: lsp::Position) -> Option<(extract::Block, usize)> {
        let format = doc.format?;
        let index = LineIndex::new(&doc.text);
        let offset = index.offset(
            Position {
                line: position.line as usize,
                column: position.character as usize,
            },
            self.unit,
        );
        extract::blocks(&doc.text, format)
            .into_iter()
            .filter(|b| b.file.is_none())
            .find_map(|b| b.to_text(offset).map(|at| (b, at)))
    }

    fn complete(&self, doc: &Document, position: lsp::Position) -> Vec<lsp::CompletionItem> {
        let Some((block, at)) = self.block_at(doc, position) else {
            return Vec::new();
        };
        complete(&block.text, at)
    }

    fn hover(&self, doc: &Document, position: lsp::Position) -> Option<lsp::Hover> {
        let (block, at) = self.block_at(doc, position)?;
        let (word, start, end) = hover_word(&block.text, at)?;
        let keyword = keywords::find(word)?;
        let diagram = naiad::DIAGRAMS.iter().find(|d| d.id == keyword.id)?;
        let how = if !diagram.supported() {
            "This build of naiad does not draw it.".to_owned()
        } else if diagram.in_mermaid_v13 {
            format!(
                "naiad draws it as Mermaid {} does.",
                naiad::UPSTREAM_MERMAID_VERSION
            )
        } else {
            "naiad draws it as Mermaid 12 did (experimental).".to_owned()
        };
        let index = LineIndex::new(&doc.text);
        Some(lsp::Hover {
            contents: lsp::HoverContents::Markup(lsp::MarkupContent {
                kind: lsp::MarkupKind::Markdown,
                value: format!(
                    "**{word}**: {}\n\nDiagram type `{}`. {how}",
                    keyword.doc, keyword.id
                ),
            }),
            range: Some(self.range(&index, block.to_host(start), block.to_host(end))),
        })
    }
}

/// A request's parameters, or an error response.
/// The semantic tokens of `doc`: each of its diagrams highlighted with the grammar of its
/// type, if Mermaid has one.
fn semantic_tokens(grammars: &mut Grammars, doc: &Document, unit: Unit) -> Vec<lsp::SemanticToken> {
    let Some(format) = doc.format else {
        return Vec::new();
    };
    if doc.text.len() > MAX_DOCUMENT_BYTES {
        return Vec::new();
    }
    let index = LineIndex::new(&doc.text);
    let mut out = Vec::new();
    let (mut last_line, mut last_column) = (0, 0);
    for block in extract::blocks(&doc.text, format) {
        if block.file.is_some() {
            continue;
        }
        let Some(grammar) = naiad::detect(&block.text).and_then(|id| grammars.get(id)) else {
            continue;
        };
        for run in highlight::runs(grammar, &block.text) {
            let Some(kind) = token_type(run.token) else {
                continue;
            };
            let start = index.position(block.to_host(run.start), unit);
            let end = index.position(block.to_host(run.end), unit);
            if end.line != start.line
                || end.column <= start.column
                || (start.line, start.column) < (last_line, last_column)
            {
                continue;
            }
            let (line, column) = (start.line, start.column);
            out.push(lsp::SemanticToken {
                delta_line: saturate(line - last_line),
                delta_start: saturate(if line == last_line {
                    column - last_column
                } else {
                    column
                }),
                length: saturate(end.column - start.column),
                token_type: kind,
                token_modifiers_bitset: 0,
            });
            (last_line, last_column) = (line, column);
        }
    }
    out
}

fn params<P: serde::de::DeserializeOwned>(req: Request) -> Result<P, (ErrorCode, String)> {
    serde_json::from_value(req.params).map_err(|e| (ErrorCode::InvalidParams, e.to_string()))
}

fn saturate(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Applies an edit to a document's text.
fn apply_change(text: &mut String, change: lsp::TextDocumentContentChangeEvent, unit: Unit) {
    let Some(range) = change.range else {
        *text = change.text;
        return;
    };
    let index = LineIndex::new(text);
    let at = |p: lsp::Position| {
        index.offset(
            Position {
                line: p.line as usize,
                column: p.character as usize,
            },
            unit,
        )
    };
    let (start, end) = (at(range.start), at(range.end));
    let (start, end) = (start.min(end), start.max(end));
    text.replace_range(start..end, &change.text);
}

/// The line of a diagram's keyword: the first line that is not blank, a `%%` comment, or
/// front matter. Returns its start and end in `text`.
fn header_line(text: &str) -> Option<(usize, usize)> {
    let mut start = 0;
    let mut in_front_matter = false;
    let mut first = true;
    for line in text.split_inclusive('\n') {
        let end = start + line.trim_end_matches(['\n', '\r']).len();
        let t = line.trim();
        if first && t == "---" {
            in_front_matter = true;
        } else if in_front_matter {
            if t == "---" {
                in_front_matter = false;
            }
        } else if !t.is_empty() && !t.starts_with("%%") {
            return Some((start, end));
        }
        if !t.is_empty() {
            first = false;
        }
        start += line.len();
    }
    // An empty diagram: its keyword goes on the last line.
    (!in_front_matter).then_some((start, start))
}

/// Completion items at byte `at` of a diagram's text.
fn complete(text: &str, at: usize) -> Vec<lsp::CompletionItem> {
    let Some((start, end)) = header_line(text) else {
        return Vec::new();
    };
    if at < start || at > end {
        return Vec::new();
    }
    let typed = &text[start..at];
    let mut words = typed.split_whitespace();
    let first = words.next().unwrap_or("");
    let typing_first = !typed.trim_start().contains(char::is_whitespace);
    if typing_first {
        return KEYWORDS
            .iter()
            .filter(|k| {
                naiad::DIAGRAMS
                    .iter()
                    .any(|d| d.id == k.id && d.supported())
            })
            .enumerate()
            .map(|(i, k)| lsp::CompletionItem {
                label: k.word.into(),
                kind: Some(lsp::CompletionItemKind::KEYWORD),
                detail: Some(format!("{} diagram", k.id)),
                documentation: Some(lsp::Documentation::String(k.doc.into())),
                sort_text: Some(format!("{i:03}")),
                ..Default::default()
            })
            .collect();
    }
    if matches!(first, "flowchart" | "graph") && words.next().is_none() {
        return DIRECTIONS
            .iter()
            .map(|(d, doc)| lsp::CompletionItem {
                label: (*d).into(),
                kind: Some(lsp::CompletionItemKind::ENUM_MEMBER),
                detail: Some("direction".into()),
                documentation: Some(lsp::Documentation::String((*doc).into())),
                ..Default::default()
            })
            .collect();
    }
    Vec::new()
}

/// The word of the diagram's keyword line at byte `at`, with its range.
fn hover_word(text: &str, at: usize) -> Option<(&str, usize, usize)> {
    let (start, end) = header_line(text)?;
    if at < start || at > end {
        return None;
    }
    let line = &text[start..end];
    let word_start = start + (line.len() - line.trim_start().len());
    let word_end = word_start
        + text[word_start..end]
            .find(char::is_whitespace)
            .unwrap_or(end - word_start);
    (at >= word_start && at <= word_end)
        .then(|| (&text[word_start..word_end], word_start, word_end))
}

/// The local path a `file:` URI names.
fn uri_path(uri: &lsp::Uri) -> Option<PathBuf> {
    let s = uri.as_str();
    let rest = s
        .strip_prefix("file://")
        .or_else(|| s.strip_prefix("FILE://"))?;
    let (host, path) = rest.split_at(rest.find('/')?);
    if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
        return None;
    }
    let decoded = percent_decode(path)?;
    // `file:///C:/x` on Windows, read as the native `C:\x`.
    #[cfg(windows)]
    let decoded = decoded
        .strip_prefix('/')
        .filter(|p| p.as_bytes().get(1) == Some(&b':'))
        .map_or(decoded.clone(), str::to_owned)
        .replace('/', "\\");
    Some(PathBuf::from(decoded))
}

/// The `file:` URI of a path.
fn path_uri(path: &Path) -> Option<lsp::Uri> {
    let absolute = std::path::absolute(path).ok()?;
    let s = absolute.to_str()?.replace('\\', "/");
    let mut out = String::from("file://");
    if !s.starts_with('/') {
        out.push('/');
    }
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~:".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out.parse().ok()
}

fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = s.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completes_keywords_and_directions() {
        let labels = |text: &str, at: usize| -> Vec<String> {
            complete(text, at).into_iter().map(|i| i.label).collect()
        };
        // Only the types this build draws are offered.
        let drawn = |id: &str| naiad::DIAGRAMS.iter().any(|d| d.id == id && d.supported());
        assert_eq!(
            labels("flo", 3).contains(&"flowchart".to_owned()),
            drawn("flowchart")
        );
        assert_eq!(
            labels("---\ntitle: x\n---\n%% c\n", 22).contains(&"pie".to_owned()),
            drawn("pie")
        );
        assert_eq!(labels("flowchart ", 10), ["TD", "TB", "BT", "LR", "RL"]);
        assert!(labels("flowchart LR\n  A", 15).is_empty());
        assert!(labels("---\ntitle", 6).is_empty(), "inside front matter");
    }

    #[test]
    fn finds_the_hovered_keyword() {
        let text = "%% hi\n  flowchart LR\n";
        assert_eq!(hover_word(text, 10), Some(("flowchart", 8, 17)));
        assert_eq!(hover_word(text, 19), None);
        assert_eq!(hover_word(text, 2), None);
    }

    #[test]
    fn applies_incremental_changes() {
        let mut text = "pie\n  \"😀\" : 1\n".to_owned();
        let change = |l1, c1, l2, c2, t: &str| lsp::TextDocumentContentChangeEvent {
            range: Some(lsp::Range::new(
                lsp::Position::new(l1, c1),
                lsp::Position::new(l2, c2),
            )),
            range_length: None,
            text: t.into(),
        };
        // UTF-16: the emoji is two units, so column 5 is after it.
        apply_change(&mut text, change(1, 5, 1, 5, "x"), Unit::Utf16);
        assert_eq!(text, "pie\n  \"😀x\" : 1\n");
        apply_change(&mut text, change(0, 0, 1, 0, ""), Unit::Utf16);
        assert_eq!(text, "  \"😀x\" : 1\n");
    }

    #[test]
    fn converts_file_uris() {
        #[cfg(unix)]
        {
            let uri: lsp::Uri = "file:///home/a%20b/c.md".parse().unwrap();
            assert_eq!(uri_path(&uri), Some(PathBuf::from("/home/a b/c.md")));
        }
        let other: lsp::Uri = "untitled:Untitled-1".parse().unwrap();
        assert_eq!(uri_path(&other), None);
        let remote: lsp::Uri = "file://server/share/a.md".parse().unwrap();
        assert_eq!(uri_path(&remote), None);
        #[cfg(unix)]
        {
            let back = path_uri(Path::new("/home/a b/c.md")).unwrap();
            assert_eq!(back.as_str(), "file:///home/a%20b/c.md");
        }
        #[cfg(windows)]
        {
            let uri: lsp::Uri = "file:///C:/a%20b/c.md".parse().unwrap();
            assert_eq!(uri_path(&uri), Some(PathBuf::from(r"C:\a b\c.md")));
            let back = path_uri(Path::new(r"C:\a b\c.md")).unwrap();
            assert_eq!(back.as_str(), "file:///C:/a%20b/c.md");
        }
    }
}
