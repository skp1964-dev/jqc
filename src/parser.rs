// ── Parser (recursive descent, ports jv_parse.c's parse_token logic) ───────

use super::error::MAX_DEPTH;

// ── Character reader with line/column tracking ─────────────────────────────

pub struct CharReader {
    chars: Vec<char>,
    pos: usize,
    line: usize,
    column: usize,
}

impl CharReader {
    pub fn new(input: &str) -> Self {
        CharReader {
            chars: input.chars().collect(),
            pos: 0,
            line: 1,
            column: 0,
        }
    }

    pub fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    pub fn next(&mut self) -> Option<char> {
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

    pub fn skip_whitespace(&mut self) {
        while let Some(c) = self.peek() {
            match c {
                ' ' | '\t' | '\r' | '\n' => {
                    self.next();
                }
                _ => break,
            }
        }
    }

    pub fn line_col(&self) -> (usize, usize) {
        (self.line, self.column)
    }
}

// ── JSON number validation ─────────────────────────────────────────────────

pub fn is_valid_number_literal(s: &str) -> bool {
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

// ── Value model ────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq)]
pub enum JsonValue {
    Null,
    Bool(bool),
    Number(String),      // literal-preserving, like jq's jv_number_with_literal
    String(String),
    Array(Vec<JsonValue>),
    Object(Vec<(String, JsonValue)>), // preserves insertion order
}

// ── LastSeen enum ──────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum LastSeen {
    None,
    OpenArray,
    OpenObject,
    Colon,
    Comma,
    Value,
}

// ── Parser ─────────────────────────────────────────────────────────────────

pub struct Parser {
    reader: CharReader,
    stack: Vec<JsonValue>,
    next: Option<JsonValue>,
    last_seen: LastSeen,
    depth: usize,
    max_depth: usize,
    error_line: usize,
    error_column: usize,
    allow_trailing: bool,
}

impl Parser {
    pub fn new(input: &str) -> Self {
        Parser {
            reader: CharReader::new(input),
            stack: Vec::new(),
            next: None,
            last_seen: LastSeen::None,
            depth: 0,
            max_depth: MAX_DEPTH,
            error_line: 1,
            error_column: 0,
            allow_trailing: false,
        }
    }

    /// Allow trailing commas in arrays and objects — the `jsonc.trailing@1`
    /// dialect.  Strict JSON (the default) rejects them.
    pub fn allow_trailing_commas(mut self) -> Self {
        self.allow_trailing = true;
        self
    }

    /// Create an error with the current reader position.
    pub fn err(&mut self, msg: &str) -> String {
        let (line, column) = self.reader.line_col();
        self.error_line = line;
        self.error_column = column + 1;
        format!("{} at line {}, column {}", msg, line, column + 1)
    }

    pub fn value(&mut self, val: JsonValue) -> Result<(), String> {
        if self.next.is_some() {
            return Err(self.err("Expected separator between values"));
        }
        self.next = Some(val);
        self.last_seen = LastSeen::Value;
        Ok(())
    }

    pub fn push_container(&mut self, v: JsonValue) -> Result<(), String> {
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

    pub fn close_container(&mut self, ch: char) -> Result<(), String> {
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
            } else if self.last_seen == LastSeen::Comma && !self.allow_trailing {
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

    pub fn parse_value(&mut self) -> Result<(), String> {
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

    pub(crate) fn parse_array_contents(&mut self) -> Result<(), String> {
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
                                    if self.allow_trailing {
                                        self.reader.next();
                                        return self.close_container(']');
                                    }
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

    pub(crate) fn parse_object_contents(&mut self) -> Result<(), String> {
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
                                    if self.allow_trailing {
                                        self.reader.next();
                                        return self.close_container('}');
                                    }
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

    pub(crate) fn parse_string(&mut self) -> Result<String, String> {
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
                            if (0xD800..=0xDBFF).contains(&codepoint) {
                                // High surrogate: must be followed by a \uXXXX low surrogate.
                                if self.reader.peek() == Some('\\') {
                                    self.reader.next();
                                    if self.reader.peek() == Some('u') {
                                        self.reader.next();
                                        let lo_hex: String =
                                            (0..4).filter_map(|_| self.reader.next()).collect();
                                        if lo_hex.len() == 4 {
                                            if let Ok(lo) = u32::from_str_radix(&lo_hex, 16) {
                                                if (0xDC00..=0xDFFF).contains(&lo) {
                                                    let combined = 0x10000
                                                        + ((codepoint - 0xD800) << 10)
                                                        + (lo - 0xDC00);
                                                    if let Some(ch) = char::from_u32(combined) {
                                                        out.push(ch);
                                                    }
                                                    continue;
                                                }
                                            }
                                        }
                                    }
                                }
                                return Err(self.err(
                                    "Invalid \\uXXXX\\uXXXX surrogate pair escape",
                                ));
                            } else if (0xDC00..=0xDFFF).contains(&codepoint) {
                                // Lone low surrogate → replacement character (like jq).
                                out.push('\u{FFFD}');
                            } else if let Some(ch) = char::from_u32(codepoint) {
                                out.push(ch);
                            }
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

    pub(crate) fn parse_literal(&mut self) -> Result<JsonValue, String> {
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

    pub(crate) fn parse_number(&mut self) -> Result<String, String> {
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
    pub fn parse(mut self) -> Result<JsonValue, String> {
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

    /// Parse a sequence of JSON values (jq input semantics: one or more JSON
    /// texts separated by whitespace).  Returns an empty vec for empty or
    /// whitespace-only input.
    pub fn parse_sequence(mut self) -> Result<Vec<JsonValue>, String> {
        let mut values = Vec::new();
        loop {
            self.reader.skip_whitespace();
            if self.reader.peek().is_none() {
                break;
            }
            self.parse_value()?;
            let v = self
                .next
                .take()
                .ok_or_else(|| self.err("Expected JSON value"))?;
            values.push(v);
        }
        Ok(values)
    }

    /// Like `parse_sequence`, but tolerates a parse error after some values
    /// have already been parsed: the successfully parsed values are returned
    /// together with the error, mirroring jq's streaming behaviour where
    /// values before a parse error are still processed and output.
    ///
    /// Each value is paired with the line number jq reports for runtime
    /// errors on that value (`error (at <stdin>:N)`): the number of newlines
    /// in the input up to the end of the line containing the value, where a
    /// trailing newline on that line counts.
    pub fn parse_sequence_partial(mut self) -> ParsedSequence {
        let mut values = Vec::new();
        let error;
        loop {
            self.reader.skip_whitespace();
            if self.reader.peek().is_none() {
                error = None;
                break;
            }
            match self.parse_value() {
                Ok(()) => {}
                Err(e) => {
                    error = Some(e);
                    break;
                }
            }
            let v = match self.next.take() {
                Some(v) => v,
                None => {
                    error = Some(self.err("Expected JSON value"));
                    break;
                }
            };
            let line = self.jq_error_line();
            values.push(ParsedValue { value: v, line });
        }
        ParsedSequence { values, error }
    }

    /// Line number reported by jq for runtime errors on the value that was
    /// just parsed (see `parse_sequence_partial`).
    fn jq_error_line(&self) -> usize {
        let newlines_consumed = self.reader.line - 1;
        let has_newline_ahead = self.reader.chars[self.reader.pos..].contains(&'\n');
        newlines_consumed + usize::from(has_newline_ahead)
    }
}

/// One top-level parsed value and the line number jq would report for runtime
/// errors on it.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedValue {
    pub value: JsonValue,
    pub line: usize,
}

/// The outcome of parsing a sequence of values, including any values parsed
/// before a parse error.
#[derive(Debug, Clone, Default)]
pub struct ParsedSequence {
    pub values: Vec<ParsedValue>,
    pub error: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn num(s: &str) -> JsonValue {
        JsonValue::Number(s.to_string())
    }

    #[test]
    fn test_trailing_comma_array_allowed() {
        assert_eq!(
            Parser::new("[1, 2,]").allow_trailing_commas().parse().unwrap(),
            JsonValue::Array(vec![num("1"), num("2")])
        );
    }

    #[test]
    fn test_trailing_comma_single_element_array() {
        assert_eq!(
            Parser::new("[1,]").allow_trailing_commas().parse().unwrap(),
            JsonValue::Array(vec![num("1")])
        );
    }

    #[test]
    fn test_trailing_comma_object_allowed() {
        assert_eq!(
            Parser::new("{\"a\": 1,}").allow_trailing_commas().parse().unwrap(),
            JsonValue::Object(vec![("a".to_string(), num("1"))])
        );
    }

    #[test]
    fn test_trailing_comma_nested_allowed() {
        assert_eq!(
            Parser::new("{\"a\": [1, 2,], \"b\": {\"c\": 3,},}")
                .allow_trailing_commas()
                .parse()
                .unwrap(),
            JsonValue::Object(vec![
                ("a".to_string(), JsonValue::Array(vec![num("1"), num("2")])),
                ("b".to_string(), JsonValue::Object(vec![("c".to_string(), num("3"))])),
            ])
        );
    }

    #[test]
    fn test_trailing_comma_strict_rejected() {
        assert!(Parser::new("[1,]").parse().is_err());
        assert!(Parser::new("{\"a\": 1,}").parse().is_err());
    }

    #[test]
    fn test_leading_comma_still_rejected_even_when_allowed() {
        assert!(Parser::new("[,]").allow_trailing_commas().parse().is_err());
        assert!(Parser::new("[1, , 2]").allow_trailing_commas().parse().is_err());
    }

    #[test]
    fn test_parse_sequence_multiple_values() {
        assert_eq!(
            Parser::new("1 2 3").parse_sequence().unwrap(),
            vec![num("1"), num("2"), num("3")]
        );
        assert_eq!(
            Parser::new("{\"a\":1}{\"b\":2}").parse_sequence().unwrap(),
            vec![
                JsonValue::Object(vec![("a".to_string(), num("1"))]),
                JsonValue::Object(vec![("b".to_string(), num("2"))]),
            ]
        );
    }

    #[test]
    fn test_parse_sequence_empty() {
        assert!(Parser::new("").parse_sequence().unwrap().is_empty());
        assert!(Parser::new("  \n\t ").parse_sequence().unwrap().is_empty());
    }

    #[test]
    fn test_parse_sequence_single_value() {
        assert_eq!(
            Parser::new("42").parse_sequence().unwrap(),
            vec![num("42")]
        );
    }
}
