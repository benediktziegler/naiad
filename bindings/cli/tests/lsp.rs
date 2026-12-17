//! End-to-end tests of `naiad lsp`: a client talking to the binary over its standard input
//! and output.

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use serde_json::{Value, json};

struct Client {
    child: Child,
    stdin: ChildStdin,
    messages: Receiver<Value>,
    next_id: i64,
}

impl Client {
    fn start(dir: &std::path::Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_naiad"))
            .arg("lsp")
            .current_dir(dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, messages) = channel();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut length = None;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 {
                        return;
                    }
                    let line = line.trim_end();
                    if line.is_empty() {
                        break;
                    }
                    if let Some(n) = line.strip_prefix("Content-Length: ") {
                        length = n.parse::<usize>().ok();
                    }
                }
                let mut body = vec![0; length.unwrap()];
                reader.read_exact(&mut body).unwrap();
                if tx.send(serde_json::from_slice(&body).unwrap()).is_err() {
                    return;
                }
            }
        });
        Client {
            child,
            stdin,
            messages,
            next_id: 0,
        }
    }

    fn send(&mut self, message: Value) {
        let body = message.to_string();
        write!(self.stdin, "Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        self.stdin.flush().unwrap();
    }

    fn notify(&mut self, method: &str, params: Value) {
        self.send(json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    /// Sends a request and returns its result, answering nothing else on the way.
    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = self.next_id;
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let m = self.next();
            if m["id"] == id && m.get("method").is_none() {
                assert!(m.get("error").is_none(), "{m}");
                return m["result"].clone();
            }
        }
    }

    fn next(&mut self) -> Value {
        self.messages
            .recv_timeout(Duration::from_secs(20))
            .expect("the server answers")
    }

    /// The next notification with `method`.
    fn notification(&mut self, method: &str) -> Value {
        loop {
            let m = self.next();
            if m["method"] == method {
                return m["params"].clone();
            }
        }
    }

    fn stop(mut self) -> Option<i32> {
        self.request("shutdown", Value::Null);
        self.notify("exit", Value::Null);
        self.child.wait().unwrap().code()
    }
}

fn temp(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("naiad-lsp-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    // Windows canonicalizes to a verbatim `\\?\C:\...` path, which has no `file:` URI.
    match dir.to_str().and_then(|d| d.strip_prefix(r"\\?\")) {
        Some(plain) => plain.into(),
        None => dir,
    }
}

/// The `file:` URI of `name` in `dir`: `file:///tmp/x/name`, `file:///C:/x/name` on Windows.
fn uri(dir: &std::path::Path, name: &str) -> String {
    let dir = dir.display().to_string().replace('\\', "/");
    let slash = if dir.starts_with('/') { "" } else { "/" };
    format!("file://{slash}{dir}/{name}")
}

const BAD_MD: &str = "# 😀 Pets\n\n```mermaid\npie\n  \"😀\" 386\n```\n";

#[test]
fn pushes_diagnostics_and_answers_completion_and_hover() {
    let dir = temp("push");
    let mut client = Client::start(&dir);
    let init = client.request(
        "initialize",
        json!({"processId": null, "rootUri": uri(&dir, ""), "capabilities": {}}),
    );
    assert_eq!(init["capabilities"]["positionEncoding"], "utf-16");
    assert_eq!(init["capabilities"]["hoverProvider"], true);
    assert!(init["capabilities"].get("diagnosticProvider").is_none());
    assert_eq!(
        init["capabilities"]["semanticTokensProvider"]["legend"]["tokenTypes"][0],
        "keyword"
    );
    client.notify("initialized", json!({}));

    let doc = uri(&dir, "pets.md");
    client.notify(
        "textDocument/didOpen",
        json!({"textDocument": {"uri": doc, "languageId": "markdown", "version": 1, "text": BAD_MD}}),
    );
    let published = client.notification("textDocument/publishDiagnostics");
    assert_eq!(published["uri"], doc);
    let d = &published["diagnostics"][0];
    assert_eq!(d["code"], "UNEXPECTED");
    assert_eq!(d["source"], "naiad");
    assert_eq!(d["severity"], 1);
    // Line 4, after two spaces, the quoted emoji (two UTF-16 units) and a space.
    assert_eq!(d["range"]["start"], json!({"line": 4, "character": 7}));

    // Fix it with an incremental edit: insert ` :` before `386`.
    client.notify(
        "textDocument/didChange",
        json!({
            "textDocument": {"uri": doc, "version": 2},
            "contentChanges": [{"range": {"start": {"line": 4, "character": 6}, "end": {"line": 4, "character": 6}}, "text": " :"}],
        }),
    );
    let published = client.notification("textDocument/publishDiagnostics");
    assert_eq!(published["diagnostics"], json!([]));

    let items = client.request(
        "textDocument/completion",
        json!({"textDocument": {"uri": doc}, "position": {"line": 3, "character": 1}}),
    );
    let labels: Vec<&str> = items
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["label"].as_str().unwrap())
        .collect();
    assert!(labels.contains(&"sequenceDiagram"), "{labels:?}");
    // Outside a diagram: nothing.
    let none = client.request(
        "textDocument/completion",
        json!({"textDocument": {"uri": doc}, "position": {"line": 0, "character": 1}}),
    );
    assert_eq!(none, json!([]));

    let hover = client.request(
        "textDocument/hover",
        json!({"textDocument": {"uri": doc}, "position": {"line": 3, "character": 1}}),
    );
    assert!(
        hover["contents"]["value"]
            .as_str()
            .unwrap()
            .starts_with("**pie**")
    );
    assert_eq!(
        hover["range"],
        json!({"start": {"line": 3, "character": 0}, "end": {"line": 3, "character": 3}})
    );

    // Highlighting: `pie`, then the string, `:` and the number (UTF-16 columns, relative).
    let tokens = client.request(
        "textDocument/semanticTokens/full",
        json!({"textDocument": {"uri": doc}}),
    );
    assert_eq!(
        tokens["data"],
        json!([3, 0, 3, 0, 0, 1, 2, 4, 1, 0, 0, 5, 1, 2, 0, 0, 2, 3, 3, 0])
    );

    client.notify(
        "textDocument/didClose",
        json!({"textDocument": {"uri": doc}}),
    );
    let published = client.notification("textDocument/publishDiagnostics");
    assert_eq!(published["diagnostics"], json!([]));
    assert_eq!(client.stop(), Some(0));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn serves_pulled_diagnostics_in_utf8_with_settings() {
    let dir = temp("pull");
    std::fs::write(dir.join("naiad.toml"), "[options]\nnonsense = 1\n").unwrap();
    std::fs::write(dir.join("flow.mmd"), "pie\n  \"A\" 1\n").unwrap();
    let mut client = Client::start(&dir);
    let init = client.request(
        "initialize",
        json!({
            "processId": null,
            "workspaceFolders": [{"uri": uri(&dir, ""), "name": "w"}],
            "capabilities": {
                "general": {"positionEncodings": ["utf-8", "utf-16"]},
                "textDocument": {"diagnostic": {}},
            },
        }),
    );
    assert_eq!(init["capabilities"]["positionEncoding"], "utf-8");
    assert_eq!(
        init["capabilities"]["diagnosticProvider"]["identifier"],
        "naiad"
    );
    client.notify("initialized", json!({}));
    // The unknown option in naiad.toml is shown once.
    let shown = client.notification("window/showMessage");
    assert!(
        shown["message"].as_str().unwrap().contains("nonsense"),
        "{shown}"
    );

    let doc = uri(&dir, "a.rst");
    let text = "Title 😀\n\n.. mermaid:: flow.mmd\n";
    client.notify(
        "textDocument/didOpen",
        json!({"textDocument": {"uri": doc, "languageId": "restructuredtext", "version": 1, "text": text}}),
    );
    let report = client.request(
        "textDocument/diagnostic",
        json!({"textDocument": {"uri": doc}}),
    );
    assert_eq!(report["kind"], "full");
    let d = &report["items"][0];
    // The problem in flow.mmd shows on the directive, and links to its place in the file.
    assert_eq!(d["range"]["start"], json!({"line": 2, "character": 0}));
    assert!(
        d["message"]
            .as_str()
            .unwrap()
            .starts_with(&format!("{}:2:7: ", dir.join("flow.mmd").display()))
    );
    assert_eq!(
        d["relatedInformation"][0]["location"]["uri"],
        uri(&dir, "flow.mmd")
    );

    // Files outside the workspace, and devices, are not read.
    let secret = dir.with_extension("secret.mmd");
    std::fs::write(&secret, "pie\n  \"A\" 1\n").unwrap();
    let doc = uri(&dir, "b.rst");
    let mut text = format!(".. mermaid:: {}\n", secret.display());
    if cfg!(unix) {
        text.push_str("\n.. mermaid:: /dev/zero\n");
    }
    client.notify(
        "textDocument/didOpen",
        json!({"textDocument": {"uri": doc, "languageId": "restructuredtext", "version": 1, "text": text}}),
    );
    let report = client.request(
        "textDocument/diagnostic",
        json!({"textDocument": {"uri": doc}}),
    );
    let items = report["items"].as_array().unwrap();
    assert_eq!(items.len(), if cfg!(unix) { 2 } else { 1 }, "{report}");
    for d in items {
        assert_eq!(d["code"], "FILE_UNREADABLE");
        assert!(
            d["message"]
                .as_str()
                .unwrap()
                .contains("outside the project"),
            "{d}"
        );
    }
    std::fs::remove_file(secret).unwrap();

    // Unknown methods are errors, not crashes.
    client.next_id += 1;
    let id = client.next_id;
    client.send(json!({"jsonrpc": "2.0", "id": id, "method": "naiad/nothing", "params": {}}));
    let reply = loop {
        let m = client.next();
        if m["id"] == id {
            break m;
        }
    };
    assert_eq!(reply["error"]["code"], -32601);
    assert_eq!(client.stop(), Some(0));
    std::fs::remove_dir_all(dir).unwrap();
}
