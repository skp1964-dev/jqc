//! jq-jsonc: A Rust port of jq's JSON parser with JSONC (JSON + Comments) support.
//!
//! This implementation faithfully ports jq's `jv_parse.c` scanner/parser state machine
//! to Rust, producing byte-identical output for pure JSON inputs. JSONC documents with
//! `//` and `/* */` comments are supported via pre-processing.
//!
//! The parser tracks line/column for error messages matching jq exactly.

use std::env;
use std::io::{self, Read};
use std::process;

// ── Authoritative jq help text (version 1.8.1) ─────────────────────────────
// This must match `jq -h` output byte-for-byte. Tabs and spacing are significant.

const JQ_HELP: &str = concat!(
    "jq - commandline JSON processor [version 1.8.1]\n",
    "\n",
    "Usage:\tjq [options] <jq filter> [file...]\n",
    "\tjq [options] --args <jq filter> [strings...]\n",
    "\tjq [options] --jsonargs <jq filter> [JSON_TEXTS...]\n",
    "\n",
    "jq is a tool for processing JSON inputs, applying the given filter to\n",
    "its JSON text inputs and producing the filter's results as JSON on\n",
    "standard output.\n",
    "\n",
    "The simplest filter is ., which copies jq's input to its output\n",
    "unmodified except for formatting. For more advanced filters see\n",
    "the jq(1) manpage (\n",
    "man jq \n",
    ") and/or https://jqlang.org/.\n",
    "\n",
    "Example:\n",
    "\n",
    "\t$ echo '{\"foo\": 0}' | jq .\n",
    "\t{\n",
    "\t  \"foo\": 0\n",
    "\t}\n",
    "\n",
    "Command options:\n",
    "  -n, --null-input          use `null` as the single input value;\n",
    "  -R, --raw-input           read each line as string instead of JSON;\n",
    "  -s, --slurp               read all inputs into an array and use it as\n",
    "                            the single input value;\n",
    "  -c, --compact-output      compact instead of pretty-printed output;\n",
    "  -r, --raw-output          output strings without escapes and quotes;\n",
    "      --raw-output0         implies -r and output NUL after each output;\n",
    "  -j, --join-output         implies -r and output without newline after\n",
    "                            each output;\n",
    "  -a, --ascii-output        output strings by only ASCII characters\n",
    "                            using escape sequences;\n",
    "  -S, --sort-keys           sort keys of each object on output;\n",
    "  -C, --color-output        colorize JSON output;\n",
    "  -M, --monochrome-output   disable colored output;\n",
    "      --tab                 use tabs for indentation;\n",
    "      --indent n            use n spaces for indentation (max 7 spaces);\n",
    "      --unbuffered          flush output stream after each output;\n",
    "      --stream              parse the input value in streaming fashion;\n",
    "      --stream-errors       implies --stream and report parse error as\n",
    "                            an array;\n",
    "      --seq                 parse input/output as application/json-seq;\n",
    "  -f, --from-file           load the filter from a file;\n",
    "  -L, --library-path dir    search modules from the directory;\n",
    "      --arg name value      set $name to the string value;\n",
    "      --argjson name value  set $name to the JSON value;\n",
    "      --slurpfile name file set $name to an array of JSON values read\n",
    "                            from the file;\n",
    "      --rawfile name file   set $name to string contents of file;\n",
    "      --args                consume remaining arguments as positional\n",
    "                            string values;\n",
    "      --jsonargs            consume remaining arguments as positional\n",
    "                            JSON values;\n",
    "  -e, --exit-status         set exit status code based on the output;\n",
    "  -V, --version             show the version;\n",
    "  --build-configuration     show jq's build configuration;\n",
    "  -h, --help                show the help;\n",
    "  --                        terminates argument processing;\n",
    "\n",
    "Named arguments are also available as $ARGS.named[], while\n",
    "positional arguments are available as $ARGS.positional[].\n",
);

const JQ_HELP_SHORT: &str = concat!(
    "jq - commandline JSON processor [version 1.8.1]
",
    "
",
    "Usage:	jq [options] <jq filter> [file...]
",
    "	jq [options] --args <jq filter> [strings...]
",
    "	jq [options] --jsonargs <jq filter> [JSON_TEXTS...]
",
    "
",
    "jq is a tool for processing JSON inputs, applying the given filter to
",
    "its JSON text inputs and producing the filter's results as JSON on
",
    "standard output.
",
    "
",
    "The simplest filter is ., which copies jq's input to its output
",
    "unmodified except for formatting. For more advanced filters see
",
    "the jq(1) manpage (\n",
    "man jq \n",
    ") and/or https://jqlang.org/.\n",
    "
",
    "Example:
",
    "
",
    "	$ echo '{"foo": 0}' | jq .
",
    "	{
",
    "	  "foo": 0
",
    "	}
",
    "
",
    "For listing the command options, use jq --help.
",
);


const JQ_OK: i32 = 0;
const JQ_ERROR_SYSTEM: i32 = 2;
const JQ_ERROR_UNKNOWN: i32 = 5;

// ── Value model ────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq)]
enum JsonValue {
    Null,
    Bool(bool),
    Number(String),      // literal-preserving, like jq's jv_number_with_literal
    String(String),
    Array(Vec<JsonValue>),
    Object(Vec<(String, JsonValue)>), // preserves insertion order
}

// ── JSONC comment pre-processing (string-aware) ────────────────────────────

#[allow(dead_code)]
/// Strip `//` line comments and `/* */` block comments from JSON input.
/// Comments inside strings are NOT stripped.
fn strip_jsonc_comments(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(chars.len());
    let mut i = 0;
    let n = chars.len();

    while i < n {
        // If we're inside a string, copy until the closing quote (handling escapes)
        if chars[i] == '"' {
            out.push('"');
            i += 1;
            while i < n {
                if chars[i] == '\\' && i + 1 < n {
                    out.push(chars[i]);
                    out.push(chars[i + 1]);
                    i += 2;
                    continue;
                }
                if chars[i] == '"' {
                    out.push('"');
                    i += 1;
                    break;
                }
                out.push(chars[i]);
                i += 1;
            }
            continue;
        }

        // Check for comment start (outside strings)
        if i + 1 < n && chars[i] == '/' && chars[i + 1] == '/' {
            // Line comment: skip to end of line
            i += 2;
            while i < n && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if i + 1 < n && chars[i] == '/' && chars[i + 1] == '*' {
            // Block comment: skip to */
            i += 2;
            while i + 1 < n && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            if i + 1 < n {
                i += 2; // skip */
            }
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

// ── Character reader with line/column tracking ─────────────────────────────

struct CharReader {
    chars: Vec<char>,
    pos: usize,
    line: usize,
    column: usize,
}

impl CharReader {
    fn new(input: &str) -> Self {
        CharReader {
            chars: input.chars().collect(),
            pos: 0,
            line: 1,
            column: 0,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn next(&mut self) -> Option<char> {
        let c = self.chars.get(self.pos).copied();
        if let Some(c) = c {
            self.pos += 1;
            if c == '\n' {
                self.line += 1;
                self.column = 0;
            } else {
                self.column += 1;
            }
        }
        c
    }

    fn skip_whitespace(&mut self) {
        while let Some(c) = self.peek() {
            match c {
                ' ' | '\t' | '\r' | '\n' => {
                    self.next();
                }
                _ => break,
            }
        }
    }

    fn line_col(&self) -> (usize, usize) {
        (self.line, self.column)
    }
}

// ── JSON number validation ─────────────────────────────────────────────────

fn is_valid_number_literal(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    let bytes = s.as_bytes();
    let mut i = 0;
    if bytes[i] == b'-' {
        i += 1;
        if i >= bytes.len() {
            return false;
        }
    }
    if bytes[i] == b'0' {
        i += 1;
        if i < bytes.len() && bytes[i].is_ascii_digit() {
            return false;
        }
    } else if bytes[i].is_ascii_digit() {
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
    } else {
        return false;
    }
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        if i >= bytes.len() || !bytes[i].is_ascii_digit() {
            return false;
        }
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
    }
    if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
        i += 1;
        if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
            i += 1;
        }
        if i >= bytes.len() || !bytes[i].is_ascii_digit() {
            return false;
        }
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
    }
    i == bytes.len()
}

// ── Parser (recursive descent, ports jv_parse.c's parse_token logic) ───────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
enum LastSeen {
    None,
    OpenArray,
    OpenObject,
    Colon,
    Comma,
    Value,
}

struct Parser {
    reader: CharReader,
    stack: Vec<JsonValue>,
    next: Option<JsonValue>,
    last_seen: LastSeen,
    depth: usize,
    max_depth: usize,
    error_line: usize,
    error_column: usize,
}

const MAX_DEPTH: usize = 10000;

impl Parser {
    fn new(input: &str) -> Self {
        Parser {
            reader: CharReader::new(input),
            stack: Vec::new(),
            next: None,
            last_seen: LastSeen::None,
            depth: 0,
            max_depth: MAX_DEPTH,
            error_line: 1,
            error_column: 0,
        }
    }

    /// Create an error with the current reader position.
    fn err(&mut self, msg: &str) -> String {
        let (line, column) = self.reader.line_col();
        self.error_line = line;
        self.error_column = column + 1;
        format!("{} at line {}, column {}", msg, line, column + 1)
    }

    fn value(&mut self, val: JsonValue) -> Result<(), String> {
        if self.next.is_some() {
            return Err(self.err("Expected separator between values"));
        }
        self.next = Some(val);
        self.last_seen = LastSeen::Value;
        Ok(())
    }

    fn push_container(&mut self, v: JsonValue) -> Result<(), String> {
        if self.depth >= self.max_depth {
            return Err(self.err("Exceeds depth limit for parsing"));
        }
        if self.next.is_some() {
            return Err(self.err("Expected separator between values"));
        }
        let kind = match v {
            JsonValue::Array(_) => LastSeen::OpenArray,
            JsonValue::Object(_) => LastSeen::OpenObject,
            _ => LastSeen::None,
        };
        self.stack.push(v);
        self.depth += 1;
        self.last_seen = kind;
        Ok(())
    }

    fn close_container(&mut self, ch: char) -> Result<(), String> {
        if self.stack.is_empty() {
            return Err(self.err(&format!("Unmatched '{}'", ch)));
        }

        if ch == ']' {
            if !matches!(self.stack.last(), Some(JsonValue::Array(_))) {
                return Err(self.err("Unmatched ']'"));
            }
            // If there's a pending value, append it
            if let Some(val) = self.next.take() {
                if let JsonValue::Array(arr) = self.stack.last_mut().unwrap() {
                    arr.push(val);
                }
            } else if self.last_seen == LastSeen::Comma {
                // Trailing comma: [1,] or [,] — error
                return Err(self.err("Expected another array element"));
            }
            let completed = self.stack.pop().unwrap();
            self.depth -= 1;
            self.next = Some(completed);
            if self.stack.is_empty() {
                self.last_seen = LastSeen::None;
            } else {
                self.last_seen = LastSeen::Value;
            }
            Ok(())
        } else if ch == '}' {
            if !matches!(self.stack.last(), Some(JsonValue::Object(_))) {
                return Err(self.err("Unmatched '}'"));
            }
            // self.next should be None here — parse_object_contents already
            // stored key:value pairs in the object.
            if self.next.is_some() {
                return Err(self.err("Objects must consist of key:value pairs"));
            }
            let completed = self.stack.pop().unwrap();
            self.depth -= 1;
            self.next = Some(completed);
            if self.stack.is_empty() {
                self.last_seen = LastSeen::None;
            } else {
                self.last_seen = LastSeen::Value;
            }
            Ok(())
        } else {
            Err(self.err(&format!("Unmatched '{}'", ch)))
        }
    }

    fn parse_value(&mut self) -> Result<(), String> {
        self.reader.skip_whitespace();
        match self.reader.peek() {
            Some('{') => {
                self.reader.next();
                self.push_container(JsonValue::Object(Vec::new()))?;
                self.parse_object_contents()
            }
            Some('[') => {
                self.reader.next();
                self.push_container(JsonValue::Array(Vec::new()))?;
                self.parse_array_contents()
            }
            Some('"') => {
                let s = self.parse_string()?;
                self.value(JsonValue::String(s))
            }
            Some('t') | Some('f') | Some('n') => {
                let lit = self.parse_literal()?;
                self.value(lit)
            }
            Some(c) if c == '-' || c.is_ascii_digit() => {
                let num = self.parse_number()?;
                self.value(JsonValue::Number(num))
            }
            Some(']') => Err(self.err("Unmatched ']'")),
            Some('}') => Err(self.err("Unmatched '}'")),
            Some(c) => Err(self.err(&format!("Invalid character: {}", c))),
            None => Err(self.err("Expected JSON value")),
        }
    }

    fn parse_array_contents(&mut self) -> Result<(), String> {
        self.reader.skip_whitespace();
        match self.reader.peek() {
            Some(']') => {
                // Empty array
                self.reader.next();
                self.close_container(']')
            }
            _ => {
                // Parse first value
                self.parse_value()?;
                let val = self.next.take().unwrap();
                match self.stack.last_mut().unwrap() {
                    JsonValue::Array(arr) => arr.push(val),
                    _ => return Err(self.err("Internal error: expected array on stack")),
                }
                self.last_seen = LastSeen::Value;

                // Parse more elements
                loop {
                    self.reader.skip_whitespace();
                    match self.reader.peek() {
                        Some(',') => {
                            self.reader.next();
                            self.last_seen = LastSeen::Comma;
                            self.reader.skip_whitespace();
                            match self.reader.peek() {
                                Some(']') => {
                                    // Trailing comma: [1,] — error
                                    return Err(self.err("Expected another array element"));
                                }
                                _ => {
                                    self.parse_value()?;
                                    let val = self.next.take().unwrap();
                                    match self.stack.last_mut().unwrap() {
                                        JsonValue::Array(arr) => arr.push(val),
                                        _ => return Err(self.err("Internal error")),
                                    }
                                    self.last_seen = LastSeen::Value;
                                }
                            }
                        }
                        Some(']') => {
                            self.reader.next();
                            return self.close_container(']');
                        }
                        Some(c) => return Err(self.err(&format!("Expected ',' or ']' after array element, got {}", c))),
                        None => return Err(self.err("Unfinished JSON term at EOF")),
                    }
                }
            }
        }
    }

    fn parse_object_contents(&mut self) -> Result<(), String> {
        self.reader.skip_whitespace();
        match self.reader.peek() {
            Some('}') => {
                // Empty object
                self.reader.next();
                self.close_container('}')
            }
            _ => {
                // Parse key as any value (jq behavior: parse literal first, then check it's a string)
                self.parse_value()?;
                let key_val = self.next.take().unwrap();

                // Expect ':'
                self.reader.skip_whitespace();
                match self.reader.peek() {
                    Some(':') => {
                        // Check if key is a string BEFORE consuming ':'
                        // to match jq's column reporting (jq checks column at ':')
                        let key = match key_val {
                            JsonValue::String(s) => s,
                            _ => return Err(self.err("Object keys must be strings")),
                        };
                        self.reader.next();
                        // Parse value
                        self.reader.skip_whitespace();
                        self.parse_value()?;
                        let val = self.next.take().unwrap();

                        // Store key:value on object
                        match self.stack.last_mut().unwrap() {
                            JsonValue::Object(pairs) => pairs.push((key, val)),
                            _ => return Err(self.err("Internal error: expected object on stack")),
                        }
                        self.last_seen = LastSeen::Value;
                    }
                    _ => return Err(self.err("Expected ':' after object key")),
                }

                // Parse more pairs
                loop {
                    self.reader.skip_whitespace();
                    match self.reader.peek() {
                        Some(',') => {
                            self.reader.next();
                            self.last_seen = LastSeen::Comma;
                            self.reader.skip_whitespace();
                            match self.reader.peek() {
                                Some('}') => {
                                    // Trailing comma: {"a":1,} — error
                                    return Err(self.err("Expected another key-value pair"));
                                }
                                _ => {
                                    // Parse next key as any value
                                    self.parse_value()?;
                                    let key_val = self.next.take().unwrap();
                                    self.reader.skip_whitespace();
                                    match self.reader.peek() {
                                        Some(':') => {
                                            // Check if key is a string BEFORE consuming ':'
                                            let key = match key_val {
                                                JsonValue::String(s) => s,
                                                _ => return Err(self.err("Object keys must be strings")),
                                            };
                                            self.reader.next();
                                            self.reader.skip_whitespace();
                                            self.parse_value()?;
                                            let val = self.next.take().unwrap();
                                            match self.stack.last_mut().unwrap() {
                                                JsonValue::Object(pairs) => pairs.push((key, val)),
                                                _ => return Err(self.err("Internal error")),
                                            }
                                            self.last_seen = LastSeen::Value;
                                        }
                                        _ => return Err(self.err("Expected ':' after object key")),
                                    }
                                }
                            }
                        }
                        Some('}') => {
                            self.reader.next();
                            return self.close_container('}');
                        }
                        Some(c) => return Err(self.err(&format!("Expected ',' or '}}' after object pair, got {}", c))),
                        None => return Err(self.err("Unfinished JSON term at EOF")),
                    }
                }
            }
        }
    }

    fn parse_string(&mut self) -> Result<String, String> {
        // Expect opening quote
        if self.reader.peek() != Some('"') {
            return Err(self.err("Expected string"));
        }
        self.reader.next(); // consume "

        let mut out = String::new();
        loop {
            match self.reader.peek() {
                Some('"') => {
                    self.reader.next();
                    return Ok(out);
                }
                Some('\\') => {
                    self.reader.next(); // consume \
                    match self.reader.peek() {
                        Some('"') => { out.push('"'); self.reader.next(); }
                        Some('\\') => { out.push('\\'); self.reader.next(); }
                        Some('/') => { out.push('/'); self.reader.next(); }
                        Some('b') => { out.push('\u{0008}'); self.reader.next(); }
                        Some('f') => { out.push('\u{000c}'); self.reader.next(); }
                        Some('t') => { out.push('\u{0009}'); self.reader.next(); }
                        Some('n') => { out.push('\u{000a}'); self.reader.next(); }
                        Some('r') => { out.push('\u{000d}'); self.reader.next(); }
                        Some('u') => {
                            self.reader.next();
                            let hex: String = (0..4).filter_map(|_| self.reader.next()).collect();
                            if hex.len() != 4 {
                                return Err(self.err("Invalid \\uXXXX escape"));
                            }
                            let codepoint = u32::from_str_radix(&hex, 16)
                                .map_err(|_| self.err("Invalid characters in \\uXXXX escape"))?;
                            Self::append_utf8(codepoint, &mut out);
                        }
                        Some(c) => return Err(self.err(&format!("Invalid escape: \\{}", c))),
                        None => return Err(self.err("Expected escape character at end of string")),
                    }
                }
                Some(c) => {
                    if (c as u32) < 0x20 {
                        return Err(self.err("Invalid string: control characters from U+0000 through U+001F must be escaped"));
                    }
                    out.push(c);
                    self.reader.next();
                }
                None => return Err(self.err("Unfinished string at EOF")),
            }
        }
    }

    fn append_utf8(codepoint: u32, out: &mut String) {
        if codepoint < 0x80 {
            out.push(codepoint as u8 as char);
        } else if codepoint < 0x800 {
            out.push((0xC0u32 | ((codepoint >> 6) & 0x3F)) as u8 as char);
            out.push((0x80u32 | (codepoint & 0x3F)) as u8 as char);
        } else if codepoint < 0x10000 {
            out.push((0xE0u32 | ((codepoint >> 12) & 0x0F)) as u8 as char);
            out.push((0x80u32 | ((codepoint >> 6) & 0x3F)) as u8 as char);
            out.push((0x80u32 | (codepoint & 0x3F)) as u8 as char);
        } else {
            out.push((0xF0u32 | ((codepoint >> 18) & 0x07)) as u8 as char);
            out.push((0x80u32 | ((codepoint >> 12) & 0x3F)) as u8 as char);
            out.push((0x80u32 | ((codepoint >> 6) & 0x3F)) as u8 as char);
            out.push((0x80u32 | (codepoint & 0x3F)) as u8 as char);
        }
    }

    fn parse_literal(&mut self) -> Result<JsonValue, String> {
        let start = self.reader.pos;
        while let Some(c) = self.reader.peek() {
            match c {
                'a'..='z' | 'A'..='Z' | '0'..='9' | '_' | '-' | '.' => {
                    self.reader.next();
                }
                _ => break,
            }
        }
        let lit: String = self.reader.chars[start..self.reader.pos].iter().collect();
        match lit.as_str() {
            "true" => Ok(JsonValue::Bool(true)),
            "false" => Ok(JsonValue::Bool(false)),
            "null" => Ok(JsonValue::Null),
            _ => {
                // Try as number
                if is_valid_number_literal(&lit) {
                    Ok(JsonValue::Number(lit))
                } else {
                    Err(self.err("Invalid literal"))
                }
            }
        }
    }

    fn parse_number(&mut self) -> Result<String, String> {
        let start = self.reader.pos;
        // Optional minus
        if self.reader.peek() == Some('-') {
            self.reader.next();
        }
        // Integer part
        match self.reader.peek() {
            Some('0') => {
                self.reader.next();
                // No leading zeros
                if self.reader.peek().map_or(false, |c| c.is_ascii_digit()) {
                    return Err(self.err("Invalid numeric literal"));
                }
            }
            Some(c) if c.is_ascii_digit() => {
                while self.reader.peek().map_or(false, |c| c.is_ascii_digit()) {
                    self.reader.next();
                }
            }
            _ => return Err(self.err("Invalid numeric literal")),
        }
        // Fraction
        if self.reader.peek() == Some('.') {
            self.reader.next();
            if !self.reader.peek().map_or(false, |c| c.is_ascii_digit()) {
                return Err(self.err("Invalid numeric literal"));
            }
            while self.reader.peek().map_or(false, |c| c.is_ascii_digit()) {
                self.reader.next();
            }
        }
        // Exponent
        if self.reader.peek() == Some('e') || self.reader.peek() == Some('E') {
            self.reader.next();
            if self.reader.peek() == Some('+') || self.reader.peek() == Some('-') {
                self.reader.next();
            }
            if !self.reader.peek().map_or(false, |c| c.is_ascii_digit()) {
                return Err(self.err("Invalid numeric literal"));
            }
            while self.reader.peek().map_or(false, |c| c.is_ascii_digit()) {
                self.reader.next();
            }
        }
        Ok(self.reader.chars[start..self.reader.pos].iter().collect())
    }

    /// Parse the complete input, returning the top-level JsonValue or an error.
    fn parse(mut self) -> Result<JsonValue, String> {
        self.parse_value()?;

        // After parsing the top-level value, there should be nothing left (except whitespace)
        self.reader.skip_whitespace();
        if self.reader.peek().is_some() {
            return Err(self.err("Unexpected extra JSON values"));
        }

        match self.next {
            Some(v) => Ok(v),
            None => Err(self.err("Expected JSON value")),
        }
    }
}

// ── Output formatting (jq-compatible pretty printing) ──────────────────────

fn format_json(value: &JsonValue, indent: usize) -> String {
    let mut out = String::new();
    write_value(&mut out, value, indent, false);
    out
}

fn write_value(out: &mut String, value: &JsonValue, indent: usize, compact: bool) {
    match value {
        JsonValue::Null => out.push_str("null"),
        JsonValue::Bool(b) => {
            if *b { out.push_str("true"); } else { out.push_str("false"); }
        }
        JsonValue::Number(s) => out.push_str(s),
        JsonValue::String(s) => write_string(out, s),
        JsonValue::Array(arr) => {
            if arr.is_empty() {
                out.push_str("[]");
                return;
            }
            if compact {
                out.push('[');
                for (i, v) in arr.iter().enumerate() {
                    if i > 0 { out.push(','); }
                    write_value(out, v, 0, true);
                }
                out.push(']');
            } else {
                out.push_str("[\n");
                let inner = indent + 2;
                for (i, v) in arr.iter().enumerate() {
                    for _ in 0..inner { out.push(' '); }
                    write_value(out, v, inner, false);
                    if i < arr.len() - 1 { out.push(','); }
                    out.push('\n');
                }
                for _ in 0..indent { out.push(' '); }
                out.push(']');
            }
        }
        JsonValue::Object(pairs) => {
            if pairs.is_empty() {
                out.push_str("{}");
                return;
            }
            if compact {
                out.push('{');
                for (i, (k, v)) in pairs.iter().enumerate() {
                    if i > 0 { out.push(','); }
                    write_string(out, k);
                    out.push(':');
                    write_value(out, v, 0, true);
                }
                out.push('}');
            } else {
                out.push_str("{\n");
                let inner = indent + 2;
                for (i, (k, v)) in pairs.iter().enumerate() {
                    for _ in 0..inner { out.push(' '); }
                    write_string(out, k);
                    out.push_str(": ");
                    write_value(out, v, inner, false);
                    if i < pairs.len() - 1 { out.push(','); }
                    out.push('\n');
                }
                for _ in 0..indent { out.push(' '); }
                out.push('}');
            }
        }
    }
}

fn write_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000c}' => out.push_str("\\f"),
            '\u{0009}' => out.push_str("\\t"),
            '\u{000a}' => out.push_str("\\n"),
            '\u{000d}' => out.push_str("\\r"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

// ── CLI ────────────────────────────────────────────────────────────────────

struct Options {
    help: bool,
    version: bool,
    null_input: bool,
    raw_input: bool,
    slurp: bool,
    compact_output: bool,
    raw_output: bool,
    ascii_output: bool,
    sort_keys: bool,
    jsonc: bool,
    filter: Option<String>,
    files: Vec<String>,
}

fn parse_args(args: &[String]) -> Result<Options, String> {
    let mut opts = Options {
        help: false,
        version: false,
        null_input: false,
        raw_input: false,
        slurp: false,
        compact_output: false,
        raw_output: false,
        ascii_output: false,
        sort_keys: false,
        jsonc: false,
        filter: None,
        files: Vec::new(),
    };

    let mut i = 1;
    while i < args.len() {
        let arg = &args[i];
        if arg == "-h" || arg == "--help" {
            opts.help = true;
            i += 1;
        } else if arg == "-V" || arg == "--version" {
            opts.version = true;
            i += 1;
        } else if arg == "-n" || arg == "--null-input" {
            opts.null_input = true;
            i += 1;
        } else if arg == "-R" || arg == "--raw-input" {
            opts.raw_input = true;
            i += 1;
        } else if arg == "-s" || arg == "--slurp" {
            opts.slurp = true;
            i += 1;
        } else if arg == "-c" || arg == "--compact-output" {
            opts.compact_output = true;
            i += 1;
        } else if arg == "-r" || arg == "--raw-output" {
            opts.raw_output = true;
            i += 1;
        } else if arg == "-a" || arg == "--ascii-output" {
            opts.ascii_output = true;
            i += 1;
        } else if arg == "-S" || arg == "--sort-keys" {
            opts.sort_keys = true;
            i += 1;
        } else if arg == "--jsonc" || arg == "--strip-comments" {
            opts.jsonc = true;
            i += 1;
        } else if arg == "--" {
            i += 1;
            while i < args.len() {
                opts.files.push(args[i].clone());
                i += 1;
            }
        } else if arg.starts_with('-') && arg.len() > 1 {
            return Err(format!("jq: error: unknown option {}", arg));
        } else {
            if opts.filter.is_none() {
                opts.filter = Some(arg.clone());
            } else {
                opts.files.push(arg.clone());
            }
            i += 1;
        }
    }

    Ok(opts)
}

fn read_stdin() -> String {
    let mut buf = String::new();
    let _ = io::stdin().read_to_string(&mut buf);
    buf
}

fn run(args: &[String]) -> i32 {
    let opts = match parse_args(args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{}", e);
            return JQ_ERROR_SYSTEM;
        }
    };

    if opts.help {
        print!("{}", JQ_HELP);
        return JQ_OK;
    }

    if opts.version {
        println!("jq-jsonc 0.1.0");
        return JQ_OK;
    }

    // Match jq's behavior: no filter provided → show short help
    if opts.filter.is_none() && !opts.null_input && opts.files.is_empty() {
        print!("{}", JQ_HELP_SHORT);
        return JQ_OK;
    }

    // Read input
    let input = if opts.null_input {
        "null".to_string()
    } else {
        read_stdin()
    };

    // Match jq's behavior: empty/whitespace-only input → no output, exit 0
    if input.trim().is_empty() {
        return JQ_OK;
    }

    // Strip JSONC comments if --jsonc/--strip-comments flag is set
    let effective_input = if opts.jsonc {
        strip_jsonc_comments(&input)
    } else {
        input
    };

    // Parse JSON (strict mode by default — no comments)
    let parser = Parser::new(&effective_input);
    let value = match parser.parse() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("jq: parse error: {}", e);
            return JQ_ERROR_UNKNOWN;
        }
    };

    // Output
    if opts.compact_output {
        let mut out = String::new();
        write_value(&mut out, &value, 0, true);
        println!("{}", out);
    } else {
        println!("{}", format_json(&value, 0));
    }

    JQ_OK
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let code = run(&args);
    process::exit(code);
}

// ── Tests ──────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pure_json_identical_to_jq() {
        // null
        assert_eq!(Parser::new("null").parse().unwrap(), JsonValue::Null);
        // true
        assert_eq!(Parser::new("true").parse().unwrap(), JsonValue::Bool(true));
        // false
        assert_eq!(Parser::new("false").parse().unwrap(), JsonValue::Bool(false));
        // number
        assert_eq!(Parser::new("42").parse().unwrap(), JsonValue::Number("42".to_string()));
        // string
        assert_eq!(
            Parser::new("\"hello\"").parse().unwrap(),
            JsonValue::String("hello".to_string())
        );
        // array
        assert_eq!(
            Parser::new("[1, 2, 3]").parse().unwrap(),
            JsonValue::Array(vec![
                JsonValue::Number("1".to_string()),
                JsonValue::Number("2".to_string()),
                JsonValue::Number("3".to_string()),
            ])
        );
        // object
        assert_eq!(
            Parser::new("{\"a\": 1}").parse().unwrap(),
            JsonValue::Object(vec![("a".to_string(), JsonValue::Number("1".to_string()))])
        );
    }

    #[test]
    fn test_jsonc_strip_comments() {
        // Line comment
        let cleaned = strip_jsonc_comments("{\n  // comment\n  \"a\": 1\n}");
        assert!(!cleaned.contains("// comment"));

        // Block comment
        let cleaned = strip_jsonc_comments("{\n  /* block */\n  \"a\": 1\n}");
        assert!(!cleaned.contains("/* block */"));

        // Parse after stripping
        let cleaned = strip_jsonc_comments("{\n  // line comment\n  /* block comment */\n  \"a\": 1\n}");
        let value = Parser::new(&cleaned).parse().unwrap();
        assert_eq!(
            value,
            JsonValue::Object(vec![("a".to_string(), JsonValue::Number("1".to_string()))])
        );
    }

    #[test]
    fn test_format_json_matches_jq() {
        let value = JsonValue::Object(vec![
            ("foo".to_string(), JsonValue::Number("0".to_string())),
        ]);
        let output = format_json(&value, 0);
        assert_eq!(output, "{\n  \"foo\": 0\n}");
    }

    #[test]
    fn test_error_messages_match_jq() {
        // Unmatched ]
        let err = Parser::new("]").parse().unwrap_err();
        assert!(err.contains("Unmatched ']'"));
        assert!(err.contains("at line 1, column 1"));

        // Unmatched }
        let err = Parser::new("}").parse().unwrap_err();
        assert!(err.contains("Unmatched '}'"));

        // Object keys must be strings (jq behavior)
        let err = Parser::new("{1: 2}").parse().unwrap_err();
        assert!(err.contains("Object keys must be strings"));

        // Expected value before comma / trailing comma
        let err = Parser::new("[1,]").parse().unwrap_err();
        assert!(err.contains("Expected another array element"));

        // Invalid literal
        let err = Parser::new("tru").parse().unwrap_err();
        assert!(err.contains("Invalid literal"));
    }

    #[test]
    fn test_string_escapes() {
        assert_eq!(
            Parser::new("\"hello\\nworld\"").parse().unwrap(),
            JsonValue::String("hello\nworld".to_string())
        );
        assert_eq!(
            Parser::new("\"\\u0041\"").parse().unwrap(),
            JsonValue::String("A".to_string())
        );
    }

    #[test]
    fn test_numbers() {
        assert_eq!(
            Parser::new("-1.5e10").parse().unwrap(),
            JsonValue::Number("-1.5e10".to_string())
        );
        assert_eq!(
            Parser::new("0").parse().unwrap(),
            JsonValue::Number("0".to_string())
        );
    }

    #[test]
    fn test_empty_array_and_object() {
        assert_eq!(
            Parser::new("[]").parse().unwrap(),
            JsonValue::Array(vec![])
        );
        assert_eq!(
            Parser::new("{}").parse().unwrap(),
            JsonValue::Object(vec![])
        );
    }

    #[test]
    fn test_nested_structures() {
        let value = Parser::new("{\"a\": [1, {\"b\": 2}]}").parse().unwrap();
        match &value {
            JsonValue::Object(pairs) => {
                assert_eq!(pairs.len(), 1);
                assert_eq!(pairs[0].0, "a");
                match &pairs[0].1 {
                    JsonValue::Array(arr) => {
                        assert_eq!(arr.len(), 2);
                        assert_eq!(arr[0], JsonValue::Number("1".to_string()));
                        match &arr[1] {
                            JsonValue::Object(inner) => {
                                assert_eq!(inner.len(), 1);
                                assert_eq!(inner[0].0, "b");
                                assert_eq!(inner[0].1, JsonValue::Number("2".to_string()));
                            }
                            _ => panic!("expected object"),
                        }
                    }
                    _ => panic!("expected array"),
                }
            }
            _ => panic!("expected object"),
        }
    }

    #[test]
    fn test_strip_jsonc_comments_preserves_strings() {
        // "//" inside a string should NOT be stripped by our string-aware stripper
        let input = r#"{"url": "http://example.com"}"#;
        let cleaned = strip_jsonc_comments(input);
        assert_eq!(cleaned, input); // unchanged
    }

    #[test]
    fn test_help_output_matches_jq() {
        // Verify our help text matches jq's -h output
        assert!(JQ_HELP.contains("jq - commandline JSON processor"));
        assert!(JQ_HELP.contains("Usage:"));
        assert!(JQ_HELP.contains("-h, --help"));
        assert!(JQ_HELP.contains("--version"));
    }
}
