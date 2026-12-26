//! Minimal Language Server Protocol (LSP) server over stdio.
//!
//! Implements a JSON/JSONC language server for editor integration
//! (VS Code, Zed, Helix): document sync, diagnostics on open/change,
//! whole-document and range formatting, hover, completion, document
//! symbols, folding ranges, and selection ranges.  Formatting preserves
//! comments via `crate::jsonc_fmt`.
//!
//! This is a re-implementation of the core of `vscode-json-languageserver` in
//! Rust, with no external LSP dependency — messages are framed and
//! serialised directly using `serde_json`.

use std::collections::HashMap;
use std::io::{BufRead, Write};

use serde_json::{json, Value};

use crate::jsonc_fmt::format_jsonc;
use crate::jsonc_fmt::format_jsonc_with_options;

/// Run the LSP server on stdio until `exit` or EOF. Returns the process exit code.
pub fn run_lsp() -> i32 {
    let stdin = std::io::stdin();
    let mut reader = std::io::BufReader::new(stdin.lock());
    let stdout = std::io::stdout();
    let mut writer = stdout.lock();

    let mut server = Server::default();

    loop {
        let msg = match read_message(&mut reader) {
            None => break,
            Some(m) => m,
        };

        for response in server.handle(msg) {
            write_message(&mut writer, &response);
        }

        if server.exit_requested {
            return 0;
        }
    }

    0
}

struct Document {
    text: String,
}

struct Server {
    documents: HashMap<String, Document>,
    shutdown_received: bool,
    exit_requested: bool,
    pending_notifications: Vec<Value>,
}

impl Default for Server {
    fn default() -> Self {
        Server {
            documents: HashMap::new(),
            shutdown_received: false,
            exit_requested: false,
            pending_notifications: Vec::new(),
        }
    }
}

type RpcResult = Result<Value, (i64, String)>;

impl Server {
    /// Handle one JSON-RPC message; return the messages to send back.
    fn handle(&mut self, msg: Value) -> Vec<Value> {
        let id = msg.get("id").cloned();
        let method = msg.get("method").and_then(|m| m.as_str()).unwrap_or("");

        let outcome: RpcResult = match method {
            "initialize" => Ok(self.initialize()),
            "shutdown" => {
                self.shutdown_received = true;
                Ok(Value::Null)
            }
            "exit" => {
                self.exit_requested = true;
                Ok(Value::Null)
            }
            "initialized" => Ok(Value::Null),
            "textDocument/didOpen" => {
                self.did_open(&msg);
                Ok(Value::Null)
            }
            "textDocument/didChange" => {
                self.did_change(&msg);
                Ok(Value::Null)
            }
            "textDocument/didClose" => {
                self.did_close(&msg);
                Ok(Value::Null)
            }
            "textDocument/formatting" => self.formatting(&msg),
            "textDocument/rangeFormatting" => self.range_formatting(&msg),
            "textDocument/hover" => self.hover(&msg),
            "textDocument/completion" => self.completion(&msg),
            "textDocument/documentSymbol" => self.document_symbols(&msg),
            "textDocument/foldingRange" => self.folding_ranges(&msg),
            "textDocument/selectionRange" => self.selection_ranges(&msg),
            "textDocument/didSave" => {
                // Nothing to do: diagnostics were already published on open/change.
                Ok(Value::Null)
            }
            _ => Err((-32601, format!("Method not found: {method}"))),
        };

        let mut out = Vec::new();

        if let Some(id) = id {
            let response = match outcome {
                Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
                Err((code, message)) => json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": { "code": code, "message": message }
                }),
            };
            out.push(response);
        }

        // Diagnostics (and any future notifications) are pushed regardless.
        out.extend(self.pending_notifications.drain(..));

        out
    }

    fn initialize(&self) -> Value {
        json!({
            "capabilities": {
                "textDocumentSync": {
                    "openClose": true,
                    "change": 1, // Full sync
                    "save": { "includeText": false }
                },
                "documentFormattingProvider": true,
                "documentRangeFormattingProvider": true,
                "hoverProvider": true,
                "documentSymbolProvider": true,
                "foldingRangeProvider": true,
                "selectionRangeProvider": true,
                "completionProvider": {
                    "triggerCharacters": ["\"", ":", ".", "["],
                    "resolveProvider": false
                }
            },
            "serverInfo": {
                "name": "jqc-lsp",
                "version": env!("CARGO_PKG_VERSION")
            }
        })
    }

    fn did_open(&mut self, msg: &Value) {
        let uri = text_doc_uri(msg);
        let text = msg
            .pointer("/params/textDocument/text")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        self.documents
            .insert(uri.clone(), Document { text: text.to_string() });
        self.push_diagnostics(uri);
    }

    fn did_change(&mut self, msg: &Value) {
        let uri = text_doc_uri(msg);
        // Full sync: the whole document is sent in `contentChanges[0].text`.
        let text = msg
            .pointer("/params/contentChanges/0/text")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        self.documents
            .insert(uri.clone(), Document { text: text.to_string() });
        self.push_diagnostics(uri);
    }

    fn did_close(&mut self, msg: &Value) {
        let uri = text_doc_uri(msg);
        self.documents.remove(&uri);
    }

    /// Whole-document formatting.
    fn formatting(&self, msg: &Value) -> RpcResult {
        let uri = text_doc_uri(msg);
        let doc = self
            .documents
            .get(&uri)
            .ok_or((-32602, "document not open".to_string()))?;

        let opts = formatting_options(msg);
        let formatted = format_with_options(&doc.text, &opts)
            .map_err(|e| (-32603, e.to_string()))?;

        let (end_line, end_char) = last_position(&doc.text);
        Ok(json!([
            {
                "range": {
                    "start": { "line": 0, "character": 0 },
                    "end": { "line": end_line, "character": end_char }
                },
                "newText": formatted
            }
        ]))
    }

    /// Range formatting — format only the selected range.
    fn range_formatting(&self, msg: &Value) -> RpcResult {
        let uri = text_doc_uri(msg);
        let doc = self
            .documents
            .get(&uri)
            .ok_or((-32602, "document not open".to_string()))?;

        let range = msg
            .pointer("/params/range")
            .ok_or((-32602, "missing range".to_string()))?;
        let start_line = range
            .pointer("/start/line")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let start_char = range
            .pointer("/start/character")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let end_line = range
            .pointer("/end/line")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let end_char = range
            .pointer("/end/character")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);

        let start = offset_for_position(&doc.text, start_line, start_char);
        let end = offset_for_position(&doc.text, end_line, end_char);

        if end <= start || end > doc.text.len() {
            return Ok(json!([]));
        }

        let range_text = &doc.text[start..end];
        let opts = formatting_options(msg);
        let formatted = format_with_options(range_text, &opts)
            .map_err(|e| (-32603, e.to_string()))?;

        Ok(json!([
            {
                "range": {
                    "start": { "line": start_line, "character": start_char },
                    "end": { "line": end_line, "character": end_char }
                },
                "newText": formatted
            }
        ]))
    }

    /// Hover — show type information for the value under the cursor.
    fn hover(&self, msg: &Value) -> RpcResult {
        let uri = text_doc_uri(msg);
        let doc = self
            .documents
            .get(&uri)
            .ok_or((-32602, "document not open".to_string()))?;

        let position = msg
            .pointer("/params/position")
            .ok_or((-32602, "missing position".to_string()))?;
        let line = position
            .pointer("/line")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let character = position
            .pointer("/character")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);

        let offset = offset_for_position(&doc.text, line, character);

        // Clamp offset into the document.
        let offset = offset.min(doc.text.len());

        let info = token_at(&doc.text, offset).unwrap_or(TokenInfo { kind: "text".to_string(), text: String::new() });

        let (_kind, detail) = match info.kind.as_str() {
            "string" => {
                let content = info.text.trim_matches('"');
                ("string", format!("String: {}", content))
            }
            "number" => ("number", format!("Number: {}", info.text)),
            "boolean" => ("boolean", format!("Boolean: {}", info.text)),
            "null" => ("null", "Null".to_string()),
            "object" => ("object", "Object".to_string()),
            "array" => ("array", "Array".to_string()),
            "key" => ("key", format!("Key: {}", info.text)),
            _ => ("text", format!("{}", info.text)),
        };

        let range = token_range(&doc.text, offset);

        Ok(json!({
            "contents": {
                "kind": "plaintext",
                "value": detail
            },
            "range": {
                "start": { "line": range.0, "character": range.1 },
                "end": { "line": range.2, "character": range.3 }
            }
        }))
    }

    /// Completion — context-aware suggestions.
    fn completion(&self, msg: &Value) -> RpcResult {
        let uri = text_doc_uri(msg);
        let doc = self
            .documents
            .get(&uri)
            .ok_or((-32602, "document not open".to_string()))?;

        let position = msg
            .pointer("/params/position")
            .ok_or((-32602, "missing position".to_string()))?;
        let line = position
            .pointer("/line")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let character = position
            .pointer("/character")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);

        let offset = offset_for_position(&doc.text, line, character);
        let offset = offset.min(doc.text.len());

        let items = completion_items(&doc.text, offset);

        Ok(json!({
            "isIncomplete": false,
            "items": items
        }))
    }

    /// Document symbols — an outline of the JSON structure.
    fn document_symbols(&self, msg: &Value) -> RpcResult {
        let uri = text_doc_uri(msg);
        let doc = self
            .documents
            .get(&uri)
            .ok_or((-32602, "document not open".to_string()))?;

        let root = match parse_structure(&doc.text) {
            Ok(root) => root,
            Err(_) => return Ok(Value::Array(vec![])),
        };
        let index = LineIndex::new(&doc.text);
        let mut symbols = Vec::new();
        symbols_from_node(&root, &doc.text, &index, &mut symbols);
        Ok(Value::Array(symbols))
    }

    /// Folding ranges — objects, arrays, and multi-line block comments.
    fn folding_ranges(&self, msg: &Value) -> RpcResult {
        let uri = text_doc_uri(msg);
        let doc = self
            .documents
            .get(&uri)
            .ok_or((-32602, "document not open".to_string()))?;

        let index = LineIndex::new(&doc.text);
        let mut ranges: Vec<Value> = Vec::new();

        if let Ok(root) = parse_structure(&doc.text) {
            collect_folding(&root, &doc.text, &index, &mut ranges);
        }
        collect_comment_folding(&doc.text, &index, &mut ranges);

        Ok(Value::Array(ranges))
    }

    /// Selection ranges — nested ranges from the innermost token outwards.
    fn selection_ranges(&self, msg: &Value) -> RpcResult {
        let uri = text_doc_uri(msg);
        let doc = self
            .documents
            .get(&uri)
            .ok_or((-32602, "document not open".to_string()))?;

        let positions = msg
            .pointer("/params/positions")
            .and_then(|p| p.as_array())
            .ok_or((-32602, "missing positions".to_string()))?;

        let root = parse_structure(&doc.text).ok();
        let index = LineIndex::new(&doc.text);
        let mut out = Vec::new();

        for position in positions {
            let line = position.get("line").and_then(|v| v.as_u64()).unwrap_or(0);
            let character = position
                .get("character")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            let offset = offset_for_position(&doc.text, line, character).min(doc.text.len());

            let mut spans: Vec<(usize, usize)> = Vec::new();
            if let Some(root) = &root {
                collect_containing_spans(root, offset, &mut spans);
            }
            // Always include the whole document as the outermost range.
            spans.push((0, doc.text.len()));

            // Deduplicate, then sort outermost → innermost (longest span first).
            spans.sort_by(|a, b| {
                let la = a.1 - a.0;
                let lb = b.1 - b.0;
                lb.cmp(&la).then(a.0.cmp(&b.0))
            });
            spans.dedup();

            let mut chain: Option<Value> = None;
            for (s, e) in spans {
                let range = index.range(&doc.text, s, e);
                chain = Some(match chain {
                    Some(parent) => json!({ "range": range, "parent": parent }),
                    None => json!({ "range": range }),
                });
            }
            if let Some(c) = chain {
                out.push(c);
            }
        }

        Ok(Value::Array(out))
    }

    fn push_diagnostics(&mut self, uri: String) {
        let diags = match self.documents.get(&uri) {
            Some(doc) => compute_diagnostics(&doc.text),
            None => vec![],
        };
        self.pending_notifications.push(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/publishDiagnostics",
            "params": {
                "uri": uri,
                "diagnostics": diags
            }
        }));
    }
}

/// Information about a token at a given offset.
struct TokenInfo {
    kind: String,
    text: String,
}

/// Convert LSP Position (0-based line, 0-based character) to byte offset.
pub(crate) fn offset_for_position(text: &str, line: u64, character: u64) -> usize {
    let mut offset = 0;
    for (i, l) in text.split_inclusive('\n').enumerate() {
        if i as u64 == line {
            let byte_in_line: usize = l
                .chars()
                .take(character as usize)
                .map(|c| c.len_utf8())
                .sum();
            return offset + byte_in_line;
        }
        offset += l.len();
    }
    text.len()
}

/// Line start offsets for fast byte-offset → `(line, character)` conversion.
pub(crate) struct LineIndex {
    line_starts: Vec<usize>,
}

impl LineIndex {
    pub(crate) fn new(text: &str) -> Self {
        let mut line_starts = vec![0usize];
        for (i, c) in text.char_indices() {
            if c == '\n' {
                line_starts.push(i + 1);
            }
        }
        LineIndex { line_starts }
    }

    pub(crate) fn position(&self, text: &str, offset: usize) -> (u64, u64) {
        let offset = offset.min(text.len());
        let line = match self.line_starts.binary_search(&offset) {
            Ok(i) => i,
            Err(i) => i.saturating_sub(1),
        };
        let line_start = self.line_starts[line];
        let character = text[line_start..offset].chars().count() as u64;
        (line as u64, character)
    }

    pub(crate) fn range(&self, text: &str, start: usize, end: usize) -> Value {
        let (sl, sc) = self.position(text, start);
        let (el, ec) = self.position(text, end);
        json!({
            "start": { "line": sl, "character": sc },
            "end": { "line": el, "character": ec }
        })
    }
}

/// Find the token at the given offset and return info about it.
fn token_at(text: &str, offset: usize) -> Option<TokenInfo> {
    if offset >= text.len() {
        return None;
    }

    // Scan backwards to find token start.
    let mut start = offset;
    while start > 0 {
        let c = text.chars().nth(start - 1)?;
        if c.is_whitespace()
            || c == '{'
            || c == '}'
            || c == '['
            || c == ']'
            || c == ':'
            || c == ','
            || c == '"'
        {
            break;
        }
        start -= 1;
    }

    // If we're inside a string, expand to cover the whole string.
    if start > 0 && text.chars().nth(start - 1) == Some('"') {
        start -= 1;
    }

    // Scan forwards to find token end.
    let mut end = offset;
    while end < text.len() {
        let c = text.chars().nth(end)?;
        if c.is_whitespace()
            || c == '{'
            || c == '}'
            || c == '['
            || c == ']'
            || c == ':'
            || c == ','
        {
            break;
        }
        end += 1;
    }

    // If we started inside a string, find the closing quote.
    if start > 0 && text.chars().nth(start - 1) == Some('"') {
        while end < text.len() {
            let c = text.chars().nth(end)?;
            if c == '"' {
                end += 1;
                break;
            }
            end += 1;
        }
    }

    let token = text[start..end].to_string();

    let kind = if token.starts_with('"') && token.ends_with('"') {
        "string".to_string()
    } else if token == "true" || token == "false" {
        "boolean".to_string()
    } else if token == "null" {
        "null".to_string()
    } else if token.parse::<f64>().is_ok() {
        "number".to_string()
    } else if token == "{" {
        "object".to_string()
    } else if token == "[" {
        "array".to_string()
    } else if token == "}" {
        "object".to_string()
    } else if token == "]" {
        "array".to_string()
    } else {
        "key".to_string()
    };

    Some(TokenInfo { kind, text: token })
}

/// Return the LSP range (start_line, start_char, end_line, end_char) of the
/// token containing the given offset.
fn token_range(text: &str, offset: usize) -> (u64, u64, u64, u64) {
    // Find line and character of offset.
    let mut line_start = 0usize;
    for (i, l) in text.lines().enumerate() {
        let line_end = line_start + l.len();
        if offset <= line_end {
            let line = i as u64;
            let character = text[line_start..offset].chars().count() as u64;
            return (line, character, line, character);
        }
        line_start = line_end + 1; // +1 for newline
    }
    (0, 0, 0, 0)
}

/// Generate completion items based on context at the given offset.
fn completion_items(text: &str, offset: usize) -> Vec<Value> {
    // Look backwards to find context.
    let mut ctx_start = offset;
    while ctx_start > 0 {
        let c = text.chars().nth(ctx_start - 1).unwrap();
        if !c.is_whitespace() {
            break;
        }
        ctx_start -= 1;
    }
    if ctx_start == 0 {
        return vec![];
    }

    let last_char = text.chars().nth(ctx_start - 1).unwrap();

    if last_char == '{' {
        // Inside an object, after { — suggest common keys or closing brace.
        return vec![
            completion_item("name", "Property name", "Property", "\"\""),
            completion_item("}", "Close object", "Text", "}"),
        ];
    }

    if last_char == ':' {
        // After a colon — suggest value types.
        return vec![
            completion_item("null", "Null value", "Keyword", "null"),
            completion_item("true", "Boolean true", "Keyword", "true"),
            completion_item("false", "Boolean false", "Keyword", "false"),
            completion_item("\"string\"", "String value", "Snippet", "\"${1:string}\""),
            completion_item("0", "Number value", "Text", "0"),
            completion_item("[]", "Empty array", "Text", "[]"),
            completion_item("{}", "Empty object", "Text", "{}"),
        ];
    }

    if last_char == ',' {
        // After a comma — suggest next key or value.
        return vec![
            completion_item("name", "Property name", "Property", "\"\""),
            completion_item("0", "Value", "Text", "0"),
            completion_item("\"string\"", "String value", "Snippet", "\"${1:string}\""),
        ];
    }

    if last_char == '[' {
        // Inside an array, after [ — suggest values.
        return vec![
            completion_item("null", "Null value", "Keyword", "null"),
            completion_item("true", "Boolean true", "Keyword", "true"),
            completion_item("false", "Boolean false", "Keyword", "false"),
            completion_item("\"string\"", "String value", "Snippet", "\"${1:string}\""),
            completion_item("0", "Number value", "Text", "0"),
            completion_item("]", "Close array", "Text", "]"),
        ];
    }

    // Inside a string — suggest completing it.
    let before = &text[..offset];
    let quote_count = before.chars().filter(|&c| c == '"').count();
    if quote_count % 2 == 1 {
        return vec![completion_item(
            "string",
            "Complete string",
            "Snippet",
            "${1:string}\"",
        )];
    }

    vec![]
}

/// Create a completion item.
fn completion_item(label: &str, detail: &str, kind: &str, insert_text: &str) -> Value {
    let kind_num = match kind {
        "Text" => 1,
        "Method" => 2,
        "Function" => 3,
        "Constructor" => 4,
        "Field" => 5,
        "Variable" => 6,
        "Class" => 7,
        "Interface" => 8,
        "Module" => 9,
        "Property" => 10,
        "Unit" => 11,
        "Value" => 12,
        "Enum" => 13,
        "Keyword" => 14,
        "Snippet" => 15,
        "Color" => 16,
        "File" => 17,
        "Reference" => 18,
        "Folder" => 20,
        "EnumMember" => 21,
        "Constant" => 22,
        "Struct" => 23,
        "Event" => 24,
        "Operator" => 25,
        "TypeParameter" => 26,
        _ => 1,
    };
    json!({
        "label": label,
        "detail": detail,
        "kind": kind_num,
        "insertText": insert_text,
        "insertTextFormat": 2 // Snippet
    })
}

fn text_doc_uri(msg: &Value) -> String {
    msg.pointer("/params/textDocument/uri")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

fn compute_diagnostics(text: &str) -> Vec<Value> {
    match format_jsonc(text) {
        Ok(_) => vec![],
        Err(e) => {
            let (start, end) = diagnostic_range(text);
            let index = LineIndex::new(text);
            vec![json!({
                "range": index.range(text, start, end),
                "severity": 1, // Error
                "source": "jqc",
                "message": e
            })]
        }
    }
}

/// Determine the byte range to highlight for a syntax error, using the
/// structure scanner to locate the offending position.
fn diagnostic_range(text: &str) -> (usize, usize) {
    if let Err((offset, _)) = parse_structure(text) {
        let offset = offset.min(text.len());
        if offset >= text.len() && offset > 0 {
            // Error at EOF: highlight the last character.
            let prev = text[..offset]
                .chars()
                .next_back()
                .map(|c| offset - c.len_utf8())
                .unwrap_or(0);
            (prev, offset)
        } else {
            let c = text[offset..]
                .chars()
                .next()
                .map(|c| c.len_utf8())
                .unwrap_or(1);
            (offset, offset + c)
        }
    } else {
        (0, text.len().min(1))
    }
}

// ── Formatting options ───────────────────────────────────────────────────

/// Subset of LSP `FormattingOptions` honoured by formatting requests.
struct FormattingOptions {
    tab_size: usize,
    insert_spaces: bool,
    trim_trailing_whitespace: bool,
    insert_final_newline: bool,
    end_of_line: String,
}

fn formatting_options(msg: &Value) -> FormattingOptions {
    let opts = msg.pointer("/params/options");
    let tab_size = opts
        .and_then(|o| o.get("tabSize"))
        .and_then(|v| v.as_u64())
        .map(|n| n.min(8) as usize)
        .unwrap_or(2);
    let insert_spaces = opts
        .and_then(|o| o.get("insertSpaces"))
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let trim_trailing_whitespace = opts
        .and_then(|o| o.get("trimTrailingWhitespace"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let insert_final_newline = opts
        .and_then(|o| o.get("insertFinalNewline"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let end_of_line = opts
        .and_then(|o| o.get("endOfLine"))
        .and_then(|v| v.as_str())
        .unwrap_or("\n")
        .to_string();
    FormattingOptions {
        tab_size,
        insert_spaces,
        trim_trailing_whitespace,
        insert_final_newline,
        end_of_line,
    }
}

fn format_with_options(text: &str, opts: &FormattingOptions) -> Result<String, String> {
    let use_tabs = !opts.insert_spaces;
    let indent_width = if use_tabs { 1 } else { opts.tab_size };
    let mut formatted = format_jsonc_with_options(text, indent_width, use_tabs)?;

    if opts.trim_trailing_whitespace {
        formatted = formatted
            .split('\n')
            .map(|l| l.trim_end())
            .collect::<Vec<_>>()
            .join("\n");
    }
    if opts.insert_final_newline && !formatted.is_empty() && !formatted.ends_with('\n') {
        formatted.push('\n');
    }
    if opts.end_of_line == "\r\n" {
        formatted = formatted.replace('\n', "\r\n");
    }
    Ok(formatted)
}

// ── JSONC structure scanner ──────────────────────────────────────────────
// A lightweight, position-preserving JSONC parser used for document symbols,
// folding ranges, selection ranges and diagnostic positions.  It tolerates
// comments and trailing commas (unlike `crate::parser::Parser`, which mirrors
// jq's strict JSON rules).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NodeKind {
    Object,
    Array,
    String,
    Number,
    Bool,
    Null,
}

#[derive(Debug, Clone)]
pub(crate) struct KeyInfo {
    pub(crate) name: String,
    pub(crate) start: usize,
    pub(crate) end: usize,
}

#[derive(Debug, Clone)]
pub(crate) struct Node {
    pub(crate) kind: NodeKind,
    /// Byte offset of the first character of the value.
    pub(crate) start: usize,
    /// Byte offset just past the last character of the value.
    pub(crate) end: usize,
    /// For object members: decoded key and its byte range (incl. quotes).
    pub(crate) key: Option<KeyInfo>,
    pub(crate) children: Vec<Node>,
}

struct StructureScanner<'a> {
    text: &'a str,
    /// Byte offset of each char index; the final entry is `text.len()`.
    offsets: Vec<usize>,
    /// Current position as a char index.
    pos: usize,
}

impl<'a> StructureScanner<'a> {
    fn new(text: &'a str) -> Self {
        let offsets: Vec<usize> = text
            .char_indices()
            .map(|(i, _)| i)
            .chain(std::iter::once(text.len()))
            .collect();
        StructureScanner {
            text,
            offsets,
            pos: 0,
        }
    }

    fn byte_pos(&self) -> usize {
        let n = self.offsets.len() - 1;
        self.offsets[self.pos.min(n)]
    }

    fn peek(&self) -> Option<char> {
        self.text[self.byte_pos()..].chars().next()
    }

    fn advance(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        Some(c)
    }

    /// Skip whitespace, `//` line comments and `/* */` block comments.
    fn skip_ws_comments(&mut self) {
        loop {
            match self.peek() {
                Some(c) if c.is_whitespace() => {
                    self.advance();
                }
                Some('/') => {
                    let rest = &self.text[self.byte_pos()..];
                    if rest.starts_with("//") {
                        while let Some(c) = self.advance() {
                            if c == '\n' {
                                break;
                            }
                        }
                    } else if rest.starts_with("/*") {
                        self.advance();
                        self.advance();
                        while let Some(c) = self.advance() {
                            if c == '*' && self.peek() == Some('/') {
                                self.advance();
                                break;
                            }
                        }
                    } else {
                        break;
                    }
                }
                _ => break,
            }
        }
    }

    fn parse_document(&mut self) -> Result<Node, (usize, String)> {
        let node = self.parse_value(None)?;
        self.skip_ws_comments();
        if self.peek().is_some() {
            return Err((self.byte_pos(), "Unexpected extra JSON values".to_string()));
        }
        Ok(node)
    }

    fn parse_value(&mut self, key: Option<KeyInfo>) -> Result<Node, (usize, String)> {
        self.skip_ws_comments();
        let start = self.byte_pos();
        match self.peek() {
            Some('{') => self.parse_object(key),
            Some('[') => self.parse_array(key),
            Some('"') => {
                self.scan_string().map_err(|e| (start, e))?;
                Ok(Node {
                    kind: NodeKind::String,
                    start,
                    end: self.byte_pos(),
                    key,
                    children: vec![],
                })
            }
            Some(c) if c == '-' || c.is_ascii_digit() => {
                while let Some(c) = self.peek() {
                    if c.is_ascii_digit()
                        || c == '-'
                        || c == '+'
                        || c == '.'
                        || c == 'e'
                        || c == 'E'
                    {
                        self.advance();
                    } else {
                        break;
                    }
                }
                if self.byte_pos() == start {
                    return Err((start, "Invalid number".to_string()));
                }
                Ok(Node {
                    kind: NodeKind::Number,
                    start,
                    end: self.byte_pos(),
                    key,
                    children: vec![],
                })
            }
            Some('t') => {
                self.expect_word("true").map_err(|e| (start, e))?;
                Ok(Node {
                    kind: NodeKind::Bool,
                    start,
                    end: self.byte_pos(),
                    key,
                    children: vec![],
                })
            }
            Some('f') => {
                self.expect_word("false").map_err(|e| (start, e))?;
                Ok(Node {
                    kind: NodeKind::Bool,
                    start,
                    end: self.byte_pos(),
                    key,
                    children: vec![],
                })
            }
            Some('n') => {
                self.expect_word("null").map_err(|e| (start, e))?;
                Ok(Node {
                    kind: NodeKind::Null,
                    start,
                    end: self.byte_pos(),
                    key,
                    children: vec![],
                })
            }
            Some(c) => Err((start, format!("Unexpected character: {c}"))),
            None => Err((start, "Unexpected end of file".to_string())),
        }
    }

    fn parse_object(&mut self, key: Option<KeyInfo>) -> Result<Node, (usize, String)> {
        let start = self.byte_pos();
        self.advance(); // '{'
        let mut children = Vec::new();
        loop {
            self.skip_ws_comments();
            match self.peek() {
                Some('}') => {
                    self.advance();
                    break;
                }
                None => return Err((self.byte_pos(), "Unfinished object at EOF".to_string())),
                _ => {}
            }
            let key_start = self.byte_pos();
            let name = self
                .scan_string()
                .map_err(|e| (key_start, e))?;
            let key_end = self.byte_pos();
            self.skip_ws_comments();
            if self.peek() != Some(':') {
                return Err((self.byte_pos(), "Expected ':' after object key".to_string()));
            }
            self.advance();
            let child = self.parse_value(Some(KeyInfo {
                name,
                start: key_start,
                end: key_end,
            }))?;
            children.push(child);
            self.skip_ws_comments();
            match self.peek() {
                Some(',') => {
                    self.advance();
                }
                Some('}') => {
                    self.advance();
                    break;
                }
                Some(c) => {
                    return Err((self.byte_pos(), format!("Unexpected character: {c}")))
                }
                None => return Err((self.byte_pos(), "Unfinished object at EOF".to_string())),
            }
        }
        Ok(Node {
            kind: NodeKind::Object,
            start,
            end: self.byte_pos(),
            key,
            children,
        })
    }

    fn parse_array(&mut self, key: Option<KeyInfo>) -> Result<Node, (usize, String)> {
        let start = self.byte_pos();
        self.advance(); // '['
        let mut children = Vec::new();
        loop {
            self.skip_ws_comments();
            match self.peek() {
                Some(']') => {
                    self.advance();
                    break;
                }
                None => return Err((self.byte_pos(), "Unfinished array at EOF".to_string())),
                _ => {}
            }
            let child = self.parse_value(None)?;
            children.push(child);
            self.skip_ws_comments();
            match self.peek() {
                Some(',') => {
                    self.advance();
                }
                Some(']') => {
                    self.advance();
                    break;
                }
                Some(c) => {
                    return Err((self.byte_pos(), format!("Unexpected character: {c}")))
                }
                None => return Err((self.byte_pos(), "Unfinished array at EOF".to_string())),
            }
        }
        Ok(Node {
            kind: NodeKind::Array,
            start,
            end: self.byte_pos(),
            key,
            children,
        })
    }

    /// Scan a JSON string literal starting at the opening quote; returns the
    /// decoded value (handling escapes including surrogate pairs).
    fn scan_string(&mut self) -> Result<String, String> {
        if self.advance() != Some('"') {
            return Err("Expected string".to_string());
        }
        let mut out = String::new();
        loop {
            match self.advance() {
                None => return Err("Unfinished string at EOF".to_string()),
                Some('"') => return Ok(out),
                Some('\\') => match self.advance() {
                    None => return Err("Unfinished string at EOF".to_string()),
                    Some('"') => out.push('"'),
                    Some('\\') => out.push('\\'),
                    Some('/') => out.push('/'),
                    Some('b') => out.push('\u{0008}'),
                    Some('f') => out.push('\u{000c}'),
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some('t') => out.push('\t'),
                    Some('u') => {
                        let mut hex = String::new();
                        for _ in 0..4 {
                            match self.advance() {
                                Some(h) => hex.push(h),
                                None => return Err("Invalid \\uXXXX escape".to_string()),
                            }
                        }
                        let cp = u32::from_str_radix(&hex, 16)
                            .map_err(|_| "Invalid characters in \\uXXXX escape".to_string())?;
                        if (0xD800..=0xDBFF).contains(&cp) {
                            // High surrogate: try to combine with a following low surrogate.
                            let save = self.pos;
                            if self.peek() == Some('\\') {
                                self.advance();
                                if self.peek() == Some('u') {
                                    self.advance();
                                    let mut lo_hex = String::new();
                                    let mut ok = true;
                                    for _ in 0..4 {
                                        match self.advance() {
                                            Some(h) => lo_hex.push(h),
                                            None => {
                                                ok = false;
                                                break;
                                            }
                                        }
                                    }
                                    if ok {
                                        if let Ok(lo) = u32::from_str_radix(&lo_hex, 16) {
                                            if (0xDC00..=0xDFFF).contains(&lo) {
                                                let combined =
                                                    0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                                                if let Some(ch) = char::from_u32(combined) {
                                                    out.push(ch);
                                                }
                                                continue;
                                            }
                                        }
                                    }
                                    self.pos = save;
                                } else {
                                    self.pos = save;
                                }
                            }
                            if let Some(ch) = char::from_u32(cp) {
                                out.push(ch);
                            }
                        } else if let Some(ch) = char::from_u32(cp) {
                            out.push(ch);
                        }
                    }
                    Some(other) => return Err(format!("Invalid escape: \\{other}")),
                },
                Some('\n') => {
                    return Err(
                        "Invalid string: control characters from U+0000 through U+001F must be escaped"
                            .to_string(),
                    )
                }
                Some(c) => out.push(c),
            }
        }
    }

    fn expect_word(&mut self, word: &str) -> Result<(), String> {
        for expected in word.chars() {
            if self.advance() != Some(expected) {
                return Err(format!("Invalid literal: expected {word}"));
            }
        }
        Ok(())
    }
}

pub(crate) fn parse_structure(text: &str) -> Result<Node, (usize, String)> {
    StructureScanner::new(text).parse_document()
}

/// Build LSP DocumentSymbols from a structure node.
fn symbols_from_node(node: &Node, text: &str, index: &LineIndex, out: &mut Vec<Value>) {
    match node.kind {
        NodeKind::Object => {
            for child in &node.children {
                if let Some(key) = &child.key {
                    let kind = match child.kind {
                        NodeKind::Object => 19, // SymbolKind.Object
                        NodeKind::Array => 18,  // SymbolKind.Array
                        _ => 7,                  // SymbolKind.Property
                    };
                    let mut children = Vec::new();
                    symbols_from_node(child, text, index, &mut children);
                    let range = index.range(text, key.start, child.end);
                    let selection = index.range(text, key.start, key.end);
                    out.push(json!({
                        "name": key.name,
                        "kind": kind,
                        "range": range,
                        "selectionRange": selection,
                        "children": children
                    }));
                }
            }
        }
        NodeKind::Array => {
            for child in &node.children {
                symbols_from_node(child, text, index, out);
            }
        }
        _ => {}
    }
}

/// Collect folding ranges for containers spanning multiple lines.
fn collect_folding(node: &Node, text: &str, index: &LineIndex, out: &mut Vec<Value>) {
    if matches!(node.kind, NodeKind::Object | NodeKind::Array) {
        let (sl, _) = index.position(text, node.start);
        let (el, _) = index.position(text, node.end);
        if el > sl {
            out.push(json!({
                "startLine": sl,
                "endLine": el,
                "kind": if node.kind == NodeKind::Object { "object" } else { "array" }
            }));
        }
    }
    for child in &node.children {
        collect_folding(child, text, index, out);
    }
}

/// Collect folding ranges for multi-line block comments.
fn collect_comment_folding(text: &str, index: &LineIndex, out: &mut Vec<Value>) {
    let bytes = text.as_bytes();
    let n = bytes.len();
    let mut i = 0;
    let mut in_string = false;
    while i < n {
        let b = bytes[i];
        if in_string {
            match b {
                b'\\' => i += 2,
                b'"' => {
                    in_string = false;
                    i += 1;
                }
                _ => i += 1,
            }
            continue;
        }
        match b {
            b'"' => {
                in_string = true;
                i += 1;
            }
            b'/' if i + 1 < n && bytes[i + 1] == b'/' => {
                i += 2;
                while i < n && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if i + 1 < n && bytes[i + 1] == b'*' => {
                let start = i;
                i += 2;
                while i + 1 < n && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                let end = (i + 2).min(n);
                i = end;
                let (sl, _) = index.position(text, start);
                let (el, _) = index.position(text, end);
                if el > sl {
                    out.push(json!({
                        "startLine": sl,
                        "endLine": el,
                        "kind": "comment"
                    }));
                }
            }
            _ => i += 1,
        }
    }
}

/// Collect the ranges of all nodes (and object keys) containing `offset`.
fn collect_containing_spans(node: &Node, offset: usize, out: &mut Vec<(usize, usize)>) {
    if offset >= node.start && offset <= node.end {
        out.push((node.start, node.end));
    }
    if let Some(key) = &node.key {
        if offset >= key.start && offset <= key.end {
            out.push((key.start, key.end));
        }
    }
    for child in &node.children {
        collect_containing_spans(child, offset, out);
    }
}

/// Zero-based `(line, character)` of the end of the document (used as the end
/// of a full-document formatting edit).
fn last_position(text: &str) -> (u64, u64) {
    let line = text.lines().count().saturating_sub(1) as u64;
    let last_line = text.rsplit('\n').next().unwrap_or("");
    let character = last_line.chars().count() as u64;
    (line, character)
}

fn read_message(reader: &mut impl BufRead) -> Option<Value> {
    let mut content_length: Option<usize> = None;

    loop {
        let mut line = String::new();
        let read = reader.read_line(&mut line).ok()?;
        if read == 0 {
            return None; // EOF
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some(rest) = trimmed.strip_prefix("Content-Length:") {
            content_length = rest.trim().parse::<usize>().ok();
        }
        // Other headers (Content-Type, etc.) are ignored.
    }

    let len = content_length?;
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf).ok()?;
    serde_json::from_slice(&buf).ok()
}

fn write_message(writer: &mut impl Write, value: &Value) {
    let body = serde_json::to_vec(value).expect("serialise LSP message");
    write!(writer, "Content-Length: {}\r\n\r\n", body.len()).expect("write LSP header");
    writer.write_all(&body).expect("write LSP body");
    writer.flush().expect("flush LSP output");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip_framing(value: &Value) -> Value {
        let mut buf: Vec<u8> = Vec::new();
        write_message(&mut buf, value);
        let mut reader = std::io::BufReader::new(buf.as_slice());
        read_message(&mut reader).expect("round-trip message")
    }

    #[test]
    fn test_message_roundtrip() {
        let msg = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} });
        let back = roundtrip_framing(&msg);
        assert_eq!(back["id"], 1);
        assert_eq!(back["method"], "initialize");
    }

    #[test]
    fn test_initialize_capabilities() {
        let server = Server::default();
        let caps = server.initialize();
        assert_eq!(caps["capabilities"]["documentFormattingProvider"], true);
        assert_eq!(caps["capabilities"]["textDocumentSync"]["change"], 1);
        assert_eq!(caps["serverInfo"]["name"], "jqc-lsp");
        assert_eq!(caps["capabilities"]["hoverProvider"], true);
        assert_eq!(caps["capabilities"]["documentRangeFormattingProvider"], true);
        assert_eq!(caps["capabilities"]["documentSymbolProvider"], true);
        assert_eq!(caps["capabilities"]["foldingRangeProvider"], true);
        assert_eq!(caps["capabilities"]["selectionRangeProvider"], true);
    }

    #[test]
    fn test_formatting_produces_edit() {
        let server = Server::default();
        let result = server
            .formatting(&json!({ "params": { "textDocument": { "uri": "file:///a.jsonc" } } }));
        // Document not open → error.
        assert!(result.is_err());
    }

    #[test]
    fn test_formatting_open_document() {
        let mut server = Server::default();
        server.documents.insert(
            "file:///a.jsonc".to_string(),
            Document { text: "{\"a\":1}".to_string() },
        );
        let result = server
            .formatting(&json!({ "params": { "textDocument": { "uri": "file:///a.jsonc" } } }))
            .expect("format open document");
        let edit = result.as_array().expect("array of edits");
        assert_eq!(edit[0]["newText"], "{\n  \"a\": 1\n}");
    }

    #[test]
    fn test_range_formatting() {
        let mut server = Server::default();
        server.documents.insert(
            "file:///a.jsonc".to_string(),
            Document {
                text: "{\n  \"a\": 1,\n  \"b\": 2\n}".to_string(),
            },
        );
        // Format just the value of "a" (line 1, chars 6-7).
        let result = server
            .range_formatting(&json!({
                "params": {
                    "textDocument": { "uri": "file:///a.jsonc" },
                    "range": {
                        "start": { "line": 1, "character": 7 },
                        "end": { "line": 1, "character": 8 }
                    }
                }
            }))
            .expect("range format open document");
        let edit = result.as_array().expect("array of edits");
        assert_eq!(edit[0]["newText"], "1");
    }

    #[test]
    fn test_hover_on_string() {
        let mut server = Server::default();
        server.documents.insert(
            "file:///a.jsonc".to_string(),
            Document {
                text: "{\"a\": \"hello\"}".to_string(),
            },
        );
        // Hover over "hello" (line 0, char 11 — inside the string).
        let result = server
            .hover(&json!({
                "params": {
                    "textDocument": { "uri": "file:///a.jsonc" },
                    "position": { "line": 0, "character": 11 }
                }
            }))
            .expect("hover");
        assert_eq!(result["contents"]["value"], "String: hello");
    }

    #[test]
    fn test_hover_on_number() {
        let mut server = Server::default();
        server.documents.insert(
            "file:///a.jsonc".to_string(),
            Document { text: "42".to_string() },
        );
        let result = server
            .hover(&json!({
                "params": {
                    "textDocument": { "uri": "file:///a.jsonc" },
                    "position": { "line": 0, "character": 0 }
                }
            }))
            .expect("hover");
        assert_eq!(result["contents"]["value"], "Number: 42");
    }

    #[test]
    fn test_completion_after_colon() {
        let mut server = Server::default();
        server.documents.insert(
            "file:///a.jsonc".to_string(),
            Document { text: "{\"a\": ".to_string() },
        );
        let result = server
            .completion(&json!({
                "params": {
                    "textDocument": { "uri": "file:///a.jsonc" },
                    "position": { "line": 0, "character": 6 }
                }
            }))
            .expect("completion");
        let items = result["items"].as_array().expect("items array");
        assert!(!items.is_empty());
        // Should include "null", "true", "false", string, number, array, object.
        let labels: Vec<String> = items
            .iter()
            .map(|i| i["label"].as_str().unwrap_or("").to_string())
            .collect();
        assert!(labels.contains(&"null".to_string()));
        assert!(labels.contains(&"true".to_string()));
    }

    #[test]
    fn test_completion_after_open_brace() {
        let mut server = Server::default();
        server.documents.insert(
            "file:///a.jsonc".to_string(),
            Document { text: "{".to_string() },
        );
        let result = server
            .completion(&json!({
                "params": {
                    "textDocument": { "uri": "file:///a.jsonc" },
                    "position": { "line": 0, "character": 1 }
                }
            }))
            .expect("completion");
        let items = result["items"].as_array().expect("items array");
        assert!(!items.is_empty());
    }

    #[test]
    fn test_diagnostics_for_invalid() {
        let diags = compute_diagnostics("{");
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0]["severity"], 1);
    }

    #[test]
    fn test_diagnostics_for_valid() {
        assert!(compute_diagnostics("{\"a\":1}").is_empty());
        // JSONC with a comment is valid.
        assert!(compute_diagnostics("{\n  // hi\n  \"a\": 1\n}").is_empty());
    }

    #[test]
    fn test_last_position() {
        assert_eq!(last_position(""), (0, 0));
        assert_eq!(last_position("abc"), (0, 3));
        assert_eq!(last_position("a\nbc"), (1, 2));
    }

    #[test]
    fn test_offset_for_position() {
        let text = "{\n  \"a\": 1\n}";
        assert_eq!(offset_for_position(text, 0, 0), 0); // {
        assert_eq!(offset_for_position(text, 0, 1), 1); // "
        assert_eq!(offset_for_position(text, 1, 2), 4); // start of line 1
        assert_eq!(offset_for_position(text, 2, 0), 11); // }
    }

    #[test]
    fn test_offset_for_position_multibyte() {
        // Multi-byte characters must map to byte offsets, not char counts.
        let text = "{\n  \"é\": 1\n}";
        assert_eq!(offset_for_position(text, 0, 1), 1);
        assert_eq!(offset_for_position(text, 1, 0), 2);
        assert_eq!(offset_for_position(text, 1, 3), 5); // just before 'é'
        assert_eq!(offset_for_position(text, 1, 4), 7); // just after 'é'
    }

    fn open_server(text: &str) -> Server {
        let mut server = Server::default();
        server.documents.insert(
            "file:///a.jsonc".to_string(),
            Document { text: text.to_string() },
        );
        server
    }

    fn simple_symbol_names(symbols: &Value) -> Vec<String> {
        symbols
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["name"].as_str().unwrap_or("").to_string())
            .collect()
    }

    #[test]
    fn test_document_symbols() {
        let server = open_server("{\n  \"a\": 1,\n  \"b\": {\n    \"c\": \"x\"\n  },\n  \"d\": [1, 2]\n}");
        let result = server
            .document_symbols(&json!({ "params": { "textDocument": { "uri": "file:///a.jsonc" } } }))
            .expect("document symbols");
        assert_eq!(simple_symbol_names(&result), vec!["a", "b", "d"]);
        // b is an Object with child c
        assert_eq!(result[1]["kind"], 19);
        let children = result[1]["children"].as_array().unwrap();
        assert_eq!(children.len(), 1);
        assert_eq!(children[0]["name"], "c");
        assert_eq!(children[0]["kind"], 7); // Property
        // d is an Array
        assert_eq!(result[2]["kind"], 18);
        // selectionRange of "a" covers the key
        assert_eq!(result[0]["selectionRange"]["start"]["line"], 1);
        assert_eq!(result[0]["selectionRange"]["start"]["character"], 2);
        assert_eq!(result[0]["selectionRange"]["end"]["character"], 5);
        // range of "a" spans key through value end
        assert_eq!(result[0]["range"]["start"]["character"], 2);
        assert_eq!(result[0]["range"]["end"]["character"], 8);
    }

    #[test]
    fn test_document_symbols_array_of_objects() {
        let server = open_server("[{\"a\": 1}, {\"b\": 2}]");
        let result = server
            .document_symbols(&json!({ "params": { "textDocument": { "uri": "file:///a.jsonc" } } }))
            .expect("document symbols");
        assert_eq!(simple_symbol_names(&result), vec!["a", "b"]);
    }

    #[test]
    fn test_document_symbols_escaped_key() {
        let server = open_server("{\"a\\u00e9\": 1}");
        let result = server
            .document_symbols(&json!({ "params": { "textDocument": { "uri": "file:///a.jsonc" } } }))
            .expect("document symbols");
        assert_eq!(simple_symbol_names(&result), vec!["aé"]);
    }

    #[test]
    fn test_folding_ranges_containers() {
        let server = open_server("{\n  \"a\": [\n    1\n  ],\n  \"b\": {\n    \"c\": 2\n  }\n}");
        let result = server
            .folding_ranges(&json!({ "params": { "textDocument": { "uri": "file:///a.jsonc" } } }))
            .expect("folding ranges");
        let ranges = result.as_array().unwrap();
        // Root object (0..7), array (1..3), object (4..6)
        let spans: Vec<(u64, u64)> = ranges
            .iter()
            .filter(|r| r["kind"] != "comment")
            .map(|r| {
                (
                    r["startLine"].as_u64().unwrap(),
                    r["endLine"].as_u64().unwrap(),
                )
            })
            .collect();
        assert!(spans.contains(&(0, 7)));
        assert!(spans.contains(&(1, 3)));
        assert!(spans.contains(&(4, 6)));
    }

    #[test]
    fn test_folding_ranges_comments() {
        let server = open_server("{\n  /*\n   block\n  */\n  \"a\": 1\n}");
        let result = server
            .folding_ranges(&json!({ "params": { "textDocument": { "uri": "file:///a.jsonc" } } }))
            .expect("folding ranges");
        let ranges = result.as_array().unwrap();
        let comment = ranges
            .iter()
            .find(|r| r["kind"] == "comment")
            .expect("comment folding range");
        assert_eq!(comment["startLine"], 1);
        assert_eq!(comment["endLine"], 3);
    }

    #[test]
    fn test_folding_ranges_single_line_skipped() {
        let server = open_server("{\"a\": [1, 2]}");
        let result = server
            .folding_ranges(&json!({ "params": { "textDocument": { "uri": "file:///a.jsonc" } } }))
            .expect("folding ranges");
        assert!(result.as_array().unwrap().is_empty());
    }

    #[test]
    fn test_selection_ranges() {
        let server = open_server("{\n  \"a\": {\n    \"b\": 1\n  }\n}");
        // Position inside the number 1 (line 2, char 10)
        let result = server
            .selection_ranges(&json!({ "params": {
                "textDocument": { "uri": "file:///a.jsonc" },
                "positions": [{ "line": 2, "character": 10 }]
            } }))
            .expect("selection ranges");
        let arr = result.as_array().unwrap();
        assert_eq!(arr.len(), 1);
        // Innermost range should be the number `1`
        let inner = &arr[0]["range"];
        assert_eq!(inner["start"]["line"], 2);
        assert_eq!(inner["end"]["line"], 2);
        // Walk parents to find the whole document range
        let mut cur = &arr[0];
        let mut saw_full_doc = false;
        while let Some(parent) = cur.get("parent") {
            if parent["range"]["start"]["line"] == 0
                && parent["range"]["start"]["character"] == 0
                && parent["range"]["end"]["line"] == 4
                && parent["range"]["end"]["character"] == 1
            {
                saw_full_doc = true;
            }
            cur = parent;
        }
        assert!(saw_full_doc, "expected full-document range as outermost parent");
    }

    #[test]
    fn test_formatting_options_tab_size() {
        let server = open_server("{\"a\":{\"b\":1}}");
        let result = server
            .formatting(&json!({ "params": {
                "textDocument": { "uri": "file:///a.jsonc" },
                "options": { "tabSize": 4, "insertSpaces": true }
            } }))
            .expect("format");
        assert_eq!(
            result[0]["newText"],
            "{\n    \"a\": {\n        \"b\": 1\n    }\n}"
        );
    }

    #[test]
    fn test_formatting_options_tabs() {
        let server = open_server("{\"a\":{\"b\":1}}");
        let result = server
            .formatting(&json!({ "params": {
                "textDocument": { "uri": "file:///a.jsonc" },
                "options": { "tabSize": 4, "insertSpaces": false }
            } }))
            .expect("format");
        assert_eq!(
            result[0]["newText"],
            "{\n\t\"a\": {\n\t\t\"b\": 1\n\t}\n}"
        );
    }

    #[test]
    fn test_formatting_options_final_newline_and_crlf() {
        let server = open_server("{\"a\":1}");
        let result = server
            .formatting(&json!({ "params": {
                "textDocument": { "uri": "file:///a.jsonc" },
                "options": { "insertFinalNewline": true }
            } }))
            .expect("format");
        assert_eq!(result[0]["newText"], "{\n  \"a\": 1\n}\n");

        let result = server
            .formatting(&json!({ "params": {
                "textDocument": { "uri": "file:///a.jsonc" },
                "options": { "endOfLine": "\r\n" }
            } }))
            .expect("format");
        assert_eq!(result[0]["newText"], "{\r\n  \"a\": 1\r\n}");
    }

    #[test]
    fn test_diagnostics_error_range() {
        // The scanner points at the offending `}` on line 2.
        let diags = compute_diagnostics("{\n  \"a\": \n}");
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0]["range"]["start"]["line"], 2);
        assert_eq!(diags[0]["range"]["start"]["character"], 0);

        // Error at EOF highlights the last character.
        let diags = compute_diagnostics("{");
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0]["range"]["start"]["line"], 0);
        assert_eq!(diags[0]["range"]["start"]["character"], 0);
    }

    #[test]
    fn test_structure_scanner_tolerates_comments_and_trailing_commas() {
        let root = parse_structure("{\n // comment\n \"a\": [1, 2,],\n \"b\": true,\n}")
            .expect("parse structure");
        assert_eq!(root.kind, NodeKind::Object);
        assert_eq!(root.children.len(), 2);
        assert_eq!(root.children[0].key.as_ref().unwrap().name, "a");
        assert_eq!(root.children[0].kind, NodeKind::Array);
        assert_eq!(root.children[1].kind, NodeKind::Bool);
    }

    #[test]
    fn test_structure_scanner_errors() {
        assert!(parse_structure("{").is_err());
        assert!(parse_structure("[1, ").is_err());
        assert!(parse_structure("{\"a\":}").is_err());
        assert!(parse_structure("1 2").is_err());
    }
}
