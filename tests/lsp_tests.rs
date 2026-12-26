//! End-to-end tests for the `jqc-lsp` personality.
//!
//! Each test spawns the built `jqc` binary through a symlink named `jqc-lsp`
//! (the personality is selected from `argv[0]`) and speaks LSP over stdio:
//! `initialize`, document sync + diagnostics, formatting (whole and range,
//! with LSP FormattingOptions), hover, completion, document symbols, folding
//! ranges, selection ranges, and the `shutdown`/`exit` handshake.

use std::env;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{json, Value};

fn jqc_bin() -> PathBuf {
    env::var("CARGO_BIN_EXE_jqc")
        .ok()
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap_or(".".to_string()))
                .join("target/debug/jqc")
        })
}

static COUNTER: AtomicUsize = AtomicUsize::new(0);

struct LspClient {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    link: PathBuf,
    next_id: i64,
}

impl LspClient {
    fn start() -> Self {
        let bin = jqc_bin();
        let dir = env::temp_dir();
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        // The personality is selected from the exact basename `jqc-lsp`, so
        // create a unique directory per test containing a link with that name.
        let link_dir = dir.join(format!("jqc-lsp-test-{}-{}", std::process::id(), n));
        let _ = std::fs::remove_dir_all(&link_dir);
        std::fs::create_dir_all(&link_dir).expect("create temp dir");
        let link = link_dir.join("jqc-lsp");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&bin, &link).expect("symlink jqc-lsp");
        #[cfg(not(unix))]
        std::fs::copy(&bin, &link).expect("copy jqc-lsp");

        let mut child = Command::new(&link)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn jqc-lsp");
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());

        LspClient {
            child,
            stdin,
            stdout,
            link,
            next_id: 1,
        }
    }

    fn send(&mut self, msg: &Value) {
        let body = serde_json::to_vec(msg).unwrap();
        write!(self.stdin, "Content-Length: {}\r\n\r\n", body.len()).unwrap();
        self.stdin.write_all(&body).unwrap();
        self.stdin.flush().unwrap();
    }

    fn read_message(&mut self) -> Value {
        let mut content_length = 0usize;
        loop {
            let mut line = String::new();
            let n = self.stdout.read_line(&mut line).unwrap();
            assert!(n > 0, "unexpected EOF from jqc-lsp");
            let trimmed = line.trim_end_matches(['\r', '\n']);
            if trimmed.is_empty() {
                break;
            }
            if let Some(rest) = trimmed.strip_prefix("Content-Length:") {
                content_length = rest.trim().parse().unwrap();
            }
        }
        let mut buf = vec![0u8; content_length];
        self.stdout.read_exact(&mut buf).unwrap();
        serde_json::from_slice(&buf).unwrap()
    }

    /// Send a request and read messages until its response arrives.
    /// Returns the response plus any notifications seen along the way.
    fn request(&mut self, method: &str, params: Value) -> (Value, Vec<Value>) {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        }));
        let mut notifications = Vec::new();
        loop {
            let msg = self.read_message();
            if msg.get("id").and_then(|v| v.as_i64()) == Some(id) {
                return (msg, notifications);
            }
            notifications.push(msg);
        }
    }

    fn notify(&mut self, method: &str, params: Value) {
        self.send(&json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params
        }));
    }

    fn initialize(&mut self) -> Value {
        let (resp, _) = self.request("initialize", json!({ "capabilities": {} }));
        self.notify("initialized", json!({}));
        resp
    }

    fn open(&mut self, uri: &str, text: &str) -> Vec<Value> {
        self.notify(
            "textDocument/didOpen",
            json!({
                "textDocument": {
                    "uri": uri,
                    "languageId": "jsonc",
                    "version": 1,
                    "text": text
                }
            }),
        );
        // Read the publishDiagnostics notification.
        let msg = self.read_message();
        assert_eq!(msg["method"], "textDocument/publishDiagnostics");
        msg["params"]["diagnostics"].as_array().unwrap().clone()
    }

    fn change(&mut self, uri: &str, version: i64, text: &str) -> Vec<Value> {
        self.notify(
            "textDocument/didChange",
            json!({
                "textDocument": { "uri": uri, "version": version },
                "contentChanges": [{ "text": text }]
            }),
        );
        let msg = self.read_message();
        assert_eq!(msg["method"], "textDocument/publishDiagnostics");
        msg["params"]["diagnostics"].as_array().unwrap().clone()
    }

    fn finish(mut self) -> i32 {
        let (resp, _) = self.request("shutdown", json!(null));
        assert_eq!(resp["result"], Value::Null);
        self.notify("exit", json!(null));
        let status = self.child.wait().unwrap();
        let _ = std::fs::remove_dir_all(self.link.parent().unwrap());
        status.code().unwrap_or(-1)
    }
}

#[test]
fn initialize_advertises_capabilities() {
    let mut client = LspClient::start();
    let resp = client.initialize();
    let caps = &resp["result"]["capabilities"];
    assert_eq!(caps["documentFormattingProvider"], true);
    assert_eq!(caps["documentRangeFormattingProvider"], true);
    assert_eq!(caps["hoverProvider"], true);
    assert_eq!(caps["documentSymbolProvider"], true);
    assert_eq!(caps["foldingRangeProvider"], true);
    assert_eq!(caps["selectionRangeProvider"], true);
    assert!(caps["completionProvider"].is_object());
    assert_eq!(resp["result"]["serverInfo"]["name"], "jqc-lsp");
    assert_eq!(client.finish(), 0);
}

#[test]
fn unknown_method_returns_error() {
    let mut client = LspClient::start();
    client.initialize();
    let (resp, _) = client.request("textDocument/nope", json!({}));
    assert_eq!(resp["error"]["code"], -32601);
    assert_eq!(client.finish(), 0);
}

#[test]
fn diagnostics_valid_jsonc() {
    let mut client = LspClient::start();
    client.initialize();
    let uri = "file:///valid.jsonc";
    let text = "{\n  // a comment\n  \"a\": 1,\n  \"b\": [1, 2,],\n}\n";
    let diags = client.open(uri, text);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
    assert_eq!(client.finish(), 0);
}

#[test]
fn diagnostics_invalid_json() {
    let mut client = LspClient::start();
    client.initialize();
    let uri = "file:///invalid.json";
    let diags = client.open(uri, "{\n  \"a\": \n}");
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0]["severity"], 1);
    assert!(diags[0]["range"]["start"]["line"] == 2);
    assert!(!diags[0]["message"].as_str().unwrap().is_empty());
    assert_eq!(client.finish(), 0);
}

#[test]
fn did_change_updates_diagnostics() {
    let mut client = LspClient::start();
    client.initialize();
    let uri = "file:///change.json";
    let diags = client.open(uri, "{\"a\": 1}");
    assert!(diags.is_empty());
    // Break the JSON: diagnostics must appear.
    let diags = client.change(uri, 2, "{\"a\": ");
    assert_eq!(diags.len(), 1);
    // Fix it again: diagnostics must clear.
    let diags = client.change(uri, 3, "{\"a\": 1}");
    assert!(diags.is_empty());
    assert_eq!(client.finish(), 0);
}

#[test]
fn formatting_preserves_comments() {
    let mut client = LspClient::start();
    client.initialize();
    let uri = "file:///fmt.jsonc";
    let text = "{\n// keep me\n\"a\":1,\n/* block */\n\"b\":[1,2]\n}\n";
    let _ = client.open(uri, text);
    let (resp, _) = client.request(
        "textDocument/formatting",
        json!({
            "textDocument": { "uri": uri },
            "options": { "tabSize": 2, "insertSpaces": true }
        }),
    );
    let edits = resp["result"].as_array().unwrap();
    let new_text = edits[0]["newText"].as_str().unwrap();
    assert!(new_text.contains("// keep me"), "line comment lost: {new_text}");
    assert!(new_text.contains("/* block */"), "block comment lost: {new_text}");
    assert!(new_text.contains("  \"a\": 1,"), "indentation wrong: {new_text}");
    assert_eq!(client.finish(), 0);
}

#[test]
fn formatting_honours_tabs_and_final_newline() {
    let mut client = LspClient::start();
    client.initialize();
    let uri = "file:///fmt_opts.jsonc";
    let _ = client.open(uri, "{\"a\":{\"b\":1}}");
    let (resp, _) = client.request(
        "textDocument/formatting",
        json!({
            "textDocument": { "uri": uri },
            "options": {
                "tabSize": 4,
                "insertSpaces": false,
                "insertFinalNewline": true
            }
        }),
    );
    let new_text = resp["result"][0]["newText"].as_str().unwrap();
    assert_eq!(new_text, "{\n\t\"a\": {\n\t\t\"b\": 1\n\t}\n}\n");
    assert_eq!(client.finish(), 0);
}

#[test]
fn range_formatting() {
    let mut client = LspClient::start();
    client.initialize();
    let uri = "file:///range.jsonc";
    let _ = client.open(uri, "{\n  \"a\": {\"x\":1,\"y\":2},\n  \"b\": 3\n}");
    // Select just the inner object on line 1: `{"x":1,"y":2}` starts at char 7.
    let (resp, _) = client.request(
        "textDocument/rangeFormatting",
        json!({
            "textDocument": { "uri": uri },
            "range": {
                "start": { "line": 1, "character": 7 },
                "end": { "line": 1, "character": 20 }
            },
            "options": { "tabSize": 2, "insertSpaces": true }
        }),
    );
    let edits = resp["result"].as_array().unwrap();
    assert_eq!(edits.len(), 1);
    let new_text = edits[0]["newText"].as_str().unwrap();
    assert!(new_text.contains("\"x\": 1"), "range not formatted: {new_text}");
    assert!(new_text.contains("\"y\": 2"), "range not formatted: {new_text}");
    assert_eq!(client.finish(), 0);
}

#[test]
fn hover_returns_type_info() {
    let mut client = LspClient::start();
    client.initialize();
    let uri = "file:///hover.json";
    let _ = client.open(uri, "{\"a\": \"hello\", \"n\": 42}");
    // Hover over "hello" (line 0, char 12 is inside the string).
    let (resp, _) = client.request(
        "textDocument/hover",
        json!({
            "textDocument": { "uri": uri },
            "position": { "line": 0, "character": 12 }
        }),
    );
    assert_eq!(resp["result"]["contents"]["value"], "String: hello");

    // Hover over 42 (line 0, char 21 is inside 42).
    let (resp, _) = client.request(
        "textDocument/hover",
        json!({
            "textDocument": { "uri": uri },
            "position": { "line": 0, "character": 21 }
        }),
    );
    assert_eq!(resp["result"]["contents"]["value"], "Number: 42");
    assert_eq!(client.finish(), 0);
}

#[test]
fn completion_returns_context_items() {
    let mut client = LspClient::start();
    client.initialize();
    let uri = "file:///completion.json";
    let text = "{\"a\": ";
    let _ = client.open(uri, text);
    let (resp, _) = client.request(
        "textDocument/completion",
        json!({
            "textDocument": { "uri": uri },
            "position": { "line": 0, "character": text.len() }
        }),
    );
    let items = resp["result"]["items"].as_array().unwrap();
    let labels: Vec<&str> = items.iter().filter_map(|i| i["label"].as_str()).collect();
    assert!(labels.contains(&"null"), "missing null: {labels:?}");
    assert!(labels.contains(&"true"), "missing true: {labels:?}");
    assert_eq!(client.finish(), 0);
}

#[test]
fn document_symbols_outline() {
    let mut client = LspClient::start();
    client.initialize();
    let uri = "file:///symbols.json";
    let text = "{\n  \"name\": \"jqc\",\n  \"nested\": {\n    \"count\": 3\n  },\n  \"items\": [1, 2]\n}\n";
    let _ = client.open(uri, text);
    let (resp, _) = client.request(
        "textDocument/documentSymbol",
        json!({ "textDocument": { "uri": uri } }),
    );
    let symbols = resp["result"].as_array().unwrap();
    let names: Vec<&str> = symbols.iter().filter_map(|s| s["name"].as_str()).collect();
    assert_eq!(names, vec!["name", "nested", "items"]);
    assert_eq!(symbols[1]["kind"], 19); // Object
    let children = symbols[1]["children"].as_array().unwrap();
    assert_eq!(children.len(), 1);
    assert_eq!(children[0]["name"], "count");
    assert_eq!(symbols[2]["kind"], 18); // Array
    assert_eq!(client.finish(), 0);
}

#[test]
fn folding_ranges_objects_arrays_comments() {
    let mut client = LspClient::start();
    client.initialize();
    let uri = "file:///fold.jsonc";
    let text = "{\n  /*\n   block\n  */\n  \"a\": [\n    1\n  ]\n}\n";
    let _ = client.open(uri, text);
    let (resp, _) = client.request(
        "textDocument/foldingRange",
        json!({ "textDocument": { "uri": uri } }),
    );
    let ranges = resp["result"].as_array().unwrap();
    let has = |sl: u64, el: u64, kind: &str| {
        ranges
            .iter()
            .any(|r| r["startLine"] == sl && r["endLine"] == el && r["kind"] == kind)
    };
    assert!(has(0, 7, "object"), "missing object fold: {ranges:?}");
    assert!(has(4, 6, "array"), "missing array fold: {ranges:?}");
    assert!(has(1, 3, "comment"), "missing comment fold: {ranges:?}");
    assert_eq!(client.finish(), 0);
}

#[test]
fn selection_ranges_nested_chain() {
    let mut client = LspClient::start();
    client.initialize();
    let uri = "file:///sel.json";
    let text = "{\n  \"a\": {\n    \"b\": 1\n  }\n}";
    let _ = client.open(uri, text);
    let (resp, _) = client.request(
        "textDocument/selectionRange",
        json!({
            "textDocument": { "uri": uri },
            "positions": [
                { "line": 2, "character": 10 },
                { "line": 0, "character": 0 }
            ]
        }),
    );
    let selections = resp["result"].as_array().unwrap();
    assert_eq!(selections.len(), 2);
    // Innermost range at line 2 is the number `1`.
    assert_eq!(selections[0]["range"]["start"]["line"], 2);
    assert_eq!(selections[0]["range"]["start"]["character"], 9);
    assert_eq!(selections[0]["range"]["end"]["character"], 10);
    // Parent chain must eventually reach the whole document.
    let mut cur = &selections[0];
    let mut saw_doc = false;
    while let Some(parent) = cur.get("parent") {
        if parent["range"]["start"]["line"] == 0
            && parent["range"]["start"]["character"] == 0
            && parent["range"]["end"]["line"] == 4
            && parent["range"]["end"]["character"] == 1
        {
            saw_doc = true;
        }
        cur = parent;
    }
    assert!(saw_doc, "outermost parent should be the whole document");
    assert_eq!(client.finish(), 0);
}

#[test]
fn did_close_removes_document() {
    let mut client = LspClient::start();
    client.initialize();
    let uri = "file:///closed.json";
    let _ = client.open(uri, "{\"a\": 1}");
    client.notify(
        "textDocument/didClose",
        json!({ "textDocument": { "uri": uri } }),
    );
    let (resp, _) = client.request(
        "textDocument/formatting",
        json!({
            "textDocument": { "uri": uri },
            "options": { "tabSize": 2, "insertSpaces": true }
        }),
    );
    // Document no longer open → error response.
    assert!(resp.get("error").is_some(), "expected error: {resp}");
    assert_eq!(client.finish(), 0);
}
