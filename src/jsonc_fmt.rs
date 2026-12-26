//! Comment-preserving JSONC formatter.
//!
//! Parses JSONC (JSON with `//` line comments and `/* */` block comments) and
//! reformats it with stable, jq-style indentation while **preserving the text
//! of every comment**.  Pure JSON is also accepted and formatted identically
//! to `jq`'s default output.
//!
//! Unlike `Parser` (which mirrors `jq` and therefore rejects trailing
//! commas), the formatter is deliberately lenient about a trailing comma in
//! an array or object — the canonical formatter behaviour for JSONC
//! documents such as `tsconfig.json` and VS Code `settings.json`.

use crate::formatter::write_string;
use crate::parser::is_valid_number_literal;

/// The style of a comment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommentKind {
    /// `// line comment`
    Line,
    /// `/* block comment */`
    Block,
}

/// A single comment, retaining its content text exactly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    pub kind: CommentKind,
    /// The text between the comment delimiters, preserved verbatim (for a line
    /// comment: everything after `//` up to the newline; for a block comment:
    /// everything between `/*` and `*/`).
    pub text: String,
}

// ── Tokeniser ────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
enum TokKind {
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Colon,
    Comma,
    Str(String),
    Num(String),
    True,
    False,
    Null,
    Comment(Comment),
}

#[derive(Debug, Clone, PartialEq)]
struct Token {
    kind: TokKind,
    /// Whether this token began at the start of a line (used to distinguish
    /// leading, full-line comments from trailing, end-of-line comments).
    own_line: bool,
}

fn tok(kind: TokKind, own_line: bool) -> Token {
    Token { kind, own_line }
}

/// Decode a JSON string starting at the opening quote (`chars[start] == '"'`).
/// Returns the decoded value and the index just past the closing quote.
fn scan_string(chars: &[char], start: usize) -> Result<(String, usize), String> {
    let n = chars.len();
    let mut i = start + 1; // skip opening quote
    let mut out = String::new();

    while i < n {
        let c = chars[i];
        match c {
            '"' => return Ok((out, i + 1)),
            '\\' => {
                i += 1; // move to the escape character
                if i >= n {
                    return Err("Unfinished string at EOF".to_string());
                }
                let e = chars[i];
                match e {
                    '"' => {
                        out.push('"');
                        i += 1;
                    }
                    '\\' => {
                        out.push('\\');
                        i += 1;
                    }
                    '/' => {
                        out.push('/');
                        i += 1;
                    }
                    'b' => {
                        out.push('\u{0008}');
                        i += 1;
                    }
                    'f' => {
                        out.push('\u{000c}');
                        i += 1;
                    }
                    't' => {
                        out.push('\u{0009}');
                        i += 1;
                    }
                    'n' => {
                        out.push('\u{000a}');
                        i += 1;
                    }
                    'r' => {
                        out.push('\u{000d}');
                        i += 1;
                    }
                    'u' => {
                        if i + 4 >= n {
                            return Err("Invalid \\uXXXX escape".to_string());
                        }
                        let hex: String = chars[i + 1..i + 5].iter().collect();
                        let cp = u32::from_str_radix(&hex, 16)
                            .map_err(|_| "Invalid characters in \\uXXXX escape".to_string())?;
                        i += 5; // skip 'u' + the 4 hex digits

                        if (0xD800..=0xDBFF).contains(&cp) {
                            // High surrogate: try to combine with a following low surrogate.
                            if i + 1 < n && chars[i] == '\\' && chars[i + 1] == 'u' {
                                if i + 5 < n {
                                    let lo_hex: String = chars[i + 2..i + 6].iter().collect();
                                    if let Ok(lo) = u32::from_str_radix(&lo_hex, 16) {
                                        if (0xDC00..=0xDFFF).contains(&lo) {
                                            let combined =
                                                0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                                            if let Some(ch) = char::from_u32(combined) {
                                                out.push(ch);
                                            }
                                            i += 6; // skip the low surrogate's `\uXXXX`
                                        } else if let Some(ch) = char::from_u32(cp) {
                                            out.push(ch);
                                        }
                                    } else if let Some(ch) = char::from_u32(cp) {
                                        out.push(ch);
                                    }
                                } else if let Some(ch) = char::from_u32(cp) {
                                    out.push(ch);
                                }
                            } else if let Some(ch) = char::from_u32(cp) {
                                out.push(ch);
                            }
                        } else if let Some(ch) = char::from_u32(cp) {
                            out.push(ch);
                        }
                    }
                    other => {
                        return Err(format!("Invalid escape: \\{other}"));
                    }
                }
            }
            c if (c as u32) < 0x20 => {
                return Err(
                    "Invalid string: control characters from U+0000 through U+001F must be escaped"
                        .to_string(),
                );
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }

    Err("Unfinished string at EOF".to_string())
}

/// Tokenise a JSONC document into structural and comment tokens.
fn tokenize(input: &str) -> Result<Vec<Token>, String> {
    let chars: Vec<char> = input.chars().collect();
    let n = chars.len();
    let mut tokens: Vec<Token> = Vec::new();
    let mut i = 0;
    let mut line_start = true;

    while i < n {
        let c = chars[i];
        match c {
            ' ' | '\t' | '\r' => i += 1,
            '\n' => {
                line_start = true;
                i += 1;
            }
            // After an opening brace/bracket, a following comment is treated as
            // a leading comment (its own line), matching common formatter style.
            '{' => {
                tokens.push(tok(TokKind::LBrace, line_start));
                line_start = true;
                i += 1;
            }
            '[' => {
                tokens.push(tok(TokKind::LBracket, line_start));
                line_start = true;
                i += 1;
            }
            '}' => {
                tokens.push(tok(TokKind::RBrace, line_start));
                line_start = false;
                i += 1;
            }
            ']' => {
                tokens.push(tok(TokKind::RBracket, line_start));
                line_start = false;
                i += 1;
            }
            ':' => {
                tokens.push(tok(TokKind::Colon, line_start));
                line_start = false;
                i += 1;
            }
            ',' => {
                tokens.push(tok(TokKind::Comma, line_start));
                line_start = false;
                i += 1;
            }
            '"' => {
                let (s, next) = scan_string(&chars, i)?;
                tokens.push(tok(TokKind::Str(s), line_start));
                line_start = false;
                i = next;
            }
            '/' if chars.get(i + 1) == Some(&'/') => {
                let own_line = line_start;
                i += 2;
                let content_start = i;
                while i < n && chars[i] != '\n' {
                    i += 1;
                }
                let text: String = chars[content_start..i].iter().collect();
                tokens.push(tok(
                    TokKind::Comment(Comment { kind: CommentKind::Line, text }),
                    own_line,
                ));
                line_start = true; // a line comment is followed by a newline
            }
            '/' if chars.get(i + 1) == Some(&'*') => {
                let own_line = line_start;
                i += 2;
                let content_start = i;
                while i + 1 < n && !(chars[i] == '*' && chars[i + 1] == '/') {
                    i += 1;
                }
                let text: String = chars[content_start..i].iter().collect();
                let has_newline = text.contains('\n');
                if i + 1 < n {
                    i += 2; // skip */
                } else {
                    i = n;
                }
                tokens.push(tok(
                    TokKind::Comment(Comment { kind: CommentKind::Block, text }),
                    own_line,
                ));
                line_start = has_newline;
            }
            't' | 'f' | 'n' => {
                let own_line = line_start;
                let mut j = i;
                while j < n && chars[j].is_ascii_alphabetic() {
                    j += 1;
                }
                let word: String = chars[i..j].iter().collect();
                let kind = match word.as_str() {
                    "true" => TokKind::True,
                    "false" => TokKind::False,
                    "null" => TokKind::Null,
                    _ => return Err(format!("Invalid literal: {word}")),
                };
                tokens.push(tok(kind, own_line));
                line_start = false;
                i = j;
            }
            '-' | '0'..='9' => {
                let own_line = line_start;
                let mut j = i;
                while j < n {
                    let d = chars[j];
                    if d.is_ascii_digit() || d == '-' || d == '+' || d == '.' || d == 'e' || d == 'E'
                    {
                        j += 1;
                    } else {
                        break;
                    }
                }
                let literal: String = chars[i..j].iter().collect();
                if !is_valid_number_literal(&literal) {
                    return Err(format!("Invalid number: {literal}"));
                }
                tokens.push(tok(TokKind::Num(literal), own_line));
                line_start = false;
                i = j;
            }
            other => {
                return Err(format!("Invalid character: {other}"));
            }
        }
    }

    Ok(tokens)
}

// ── Pretty-printer with structural validation ───────────────────────────────

#[derive(Clone, Copy, PartialEq)]
enum State {
    /// Expect a value (array: after `[` or `,`; object: after `:`).
    Value,
    /// Expect a key or `}` (object: after `{` or `,`).
    Key,
    /// Expect `:` (object: after a key).
    Colon,
    /// Expect `,` or the closing bracket (after a value).
    CommaOrEnd,
}

struct Frame {
    is_object: bool,
    state: State,
}

struct Emitter {
    out: String,
    depth: usize,
    need_indent: bool,
    indent_width: usize,
    indent_char: char,
}

impl Emitter {
    fn new_with_char(indent_width: usize, indent_char: char) -> Self {
        Emitter {
            out: String::new(),
            depth: 0,
            need_indent: true,
            indent_width,
            indent_char,
        }
    }

    fn newline(&mut self) {
        self.out.push('\n');
        self.need_indent = true;
    }

    fn emit_indent(&mut self) {
        if self.need_indent {
            for _ in 0..(self.depth * self.indent_width) {
                self.out.push(self.indent_char);
            }
            self.need_indent = false;
        }
    }

    /// Emit a newline only if we are currently mid-line.
    fn ensure_newline(&mut self) {
        if !self.need_indent {
            self.newline();
        }
    }

    fn write_comment(&mut self, c: &Comment) {
        match c.kind {
            CommentKind::Line => {
                self.out.push_str("//");
                self.out.push_str(&c.text);
            }
            CommentKind::Block => {
                self.out.push_str("/*");
                self.out.push_str(&c.text);
                self.out.push_str("*/");
            }
        }
    }
}

fn write_literal(out: &mut String, kind: &TokKind) {
    match kind {
        TokKind::True => out.push_str("true"),
        TokKind::False => out.push_str("false"),
        TokKind::Null => out.push_str("null"),
        TokKind::Num(s) => out.push_str(s),
        _ => {}
    }
}

/// Validate that a value is expected at the current position.
fn ensure_expect_value(stack: &[Frame], root_done: bool) -> Result<(), String> {
    if stack.is_empty() {
        if root_done {
            return Err("Expected separator between values".to_string());
        }
        return Ok(());
    }
    let top = stack.last().unwrap();
    if top.state != State::Value {
        return Err("Expected a value".to_string());
    }
    Ok(())
}

/// Record that a value has just been emitted.
fn after_value(stack: &mut Vec<Frame>, root_done: &mut bool) -> Result<(), String> {
    if stack.is_empty() {
        *root_done = true;
    } else {
        stack.last_mut().unwrap().state = State::CommaOrEnd;
    }
    Ok(())
}

fn emit_pretty(tokens: &[Token], indent_width: usize) -> Result<String, String> {
    emit_pretty_with_char(tokens, indent_width, ' ')
}

fn emit_pretty_with_char(
    tokens: &[Token],
    indent_width: usize,
    indent_char: char,
) -> Result<String, String> {
    let mut em = Emitter::new_with_char(indent_width, indent_char);
    let mut stack: Vec<Frame> = Vec::new();
    let mut root_done = false;

    let mut i = 0;
    while i < tokens.len() {
        let t = &tokens[i];
        match &t.kind {
            TokKind::Comment(c) => {
                if t.own_line {
                    em.ensure_newline();
                    em.emit_indent();
                    em.write_comment(c);
                    em.newline();
                } else {
                    em.emit_indent();
                    em.out.push(' ');
                    em.write_comment(c);
                }
                i += 1;
            }
            TokKind::LBrace | TokKind::LBracket => {
                let is_object = matches!(t.kind, TokKind::LBrace);
                ensure_expect_value(&stack, root_done)?;

                let closes = if is_object { &TokKind::RBrace } else { &TokKind::RBracket };
                if matches!(tokens.get(i + 1).map(|n| &n.kind), Some(k) if k == closes) {
                    em.emit_indent();
                    em.out.push_str(if is_object { "{}" } else { "[]" });
                    i += 2;
                    after_value(&mut stack, &mut root_done)?;
                } else {
                    em.emit_indent();
                    em.out.push(if is_object { '{' } else { '[' });
                    em.newline();
                    em.depth += 1;
                    stack.push(Frame {
                        is_object,
                        state: if is_object { State::Key } else { State::Value },
                    });
                    i += 1;
                }
            }
            TokKind::RBrace | TokKind::RBracket => {
                let is_object = matches!(t.kind, TokKind::RBrace);
                let frame = stack.pop().ok_or_else(|| {
                    format!("Unmatched '{}'", if is_object { '}' } else { ']' })
                })?;
                if frame.is_object != is_object {
                    return Err(format!("Unmatched '{}'", if is_object { '}' } else { ']' }));
                }
                let valid = if is_object {
                    frame.state == State::Key || frame.state == State::CommaOrEnd
                } else {
                    frame.state == State::Value || frame.state == State::CommaOrEnd
                };
                if !valid {
                    return Err("Expected a value before the closing bracket".to_string());
                }
                em.ensure_newline();
                em.depth -= 1;
                em.emit_indent();
                em.out.push(if is_object { '}' } else { ']' });
                after_value(&mut stack, &mut root_done)?;
                i += 1;
            }
            TokKind::Colon => {
                let frame = stack
                    .last_mut()
                    .ok_or_else(|| "Unexpected ':'".to_string())?;
                if !frame.is_object || frame.state != State::Colon {
                    return Err("Unexpected ':'".to_string());
                }
                em.emit_indent();
                em.out.push_str(": ");
                frame.state = State::Value;
                i += 1;
            }
            TokKind::Comma => {
                let frame = stack
                    .last_mut()
                    .ok_or_else(|| "Unexpected ','".to_string())?;
                if frame.state != State::CommaOrEnd {
                    return Err("Unexpected ','".to_string());
                }
                em.out.push(',');

                // Keep end-of-line comments on the same line as the comma
                // (e.g. `1, // one`).
                let mut j = i + 1;
                let trailing = matches!(tokens.get(j).map(|t| &t.kind), Some(TokKind::Comment(_)))
                    && !tokens[j].own_line;
                if trailing {
                    while j < tokens.len() {
                        match &tokens[j].kind {
                            TokKind::Comment(c) if !tokens[j].own_line => {
                                em.out.push(' ');
                                em.write_comment(c);
                                j += 1;
                            }
                            _ => break,
                        }
                    }
                    em.newline();
                    i = j;
                } else {
                    em.newline();
                    i += 1;
                }
                frame.state = if frame.is_object { State::Key } else { State::Value };
            }
            TokKind::Str(s) => {
                if let Some(frame) = stack.last() {
                    if frame.is_object && frame.state == State::Key {
                        em.emit_indent();
                        write_string(&mut em.out, s);
                        stack.last_mut().unwrap().state = State::Colon;
                        i += 1;
                        continue;
                    }
                }
                ensure_expect_value(&stack, root_done)?;
                em.emit_indent();
                write_string(&mut em.out, s);
                after_value(&mut stack, &mut root_done)?;
                i += 1;
            }
            kind @ (TokKind::Num(_) | TokKind::True | TokKind::False | TokKind::Null) => {
                ensure_expect_value(&stack, root_done)?;
                em.emit_indent();
                write_literal(&mut em.out, kind);
                after_value(&mut stack, &mut root_done)?;
                i += 1;
            }
        }
    }

    if !stack.is_empty() {
        return Err("Unfinished JSON term at EOF".to_string());
    }
    Ok(em.out)
}

/// Format a JSONC (or plain JSON) document, preserving comment text.
pub fn format_jsonc(input: &str) -> Result<String, String> {
    format_jsonc_with_indent(input, 2)
}

/// Format a JSONC (or plain JSON) document with the given per-level indent.
pub fn format_jsonc_with_indent(input: &str, indent_width: usize) -> Result<String, String> {
    format_jsonc_with_options(input, indent_width, false)
}

/// Format a JSONC (or plain JSON) document with the given per-level indent,
/// using tabs instead of spaces when `use_tabs` is true.
pub fn format_jsonc_with_options(
    input: &str,
    indent_width: usize,
    use_tabs: bool,
) -> Result<String, String> {
    let tokens = tokenize(input)?;
    if use_tabs {
        emit_pretty_with_char(&tokens, indent_width, '\t')
    } else {
        emit_pretty(&tokens, indent_width)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_pure_json_matches_jq() {
        assert_eq!(format_jsonc("{\"foo\":0}").unwrap(), "{\n  \"foo\": 0\n}");
        assert_eq!(format_jsonc("[1,2,3]").unwrap(), "[\n  1,\n  2,\n  3\n]");
        assert_eq!(format_jsonc("{}").unwrap(), "{}");
        assert_eq!(format_jsonc("[]").unwrap(), "[]");
    }

    #[test]
    fn test_format_line_comment() {
        let input = "{ // top\n  \"a\": 1 // inline\n}";
        assert_eq!(
            format_jsonc(input).unwrap(),
            "{\n  // top\n  \"a\": 1 // inline\n}"
        );
    }

    #[test]
    fn test_format_block_comment() {
        let input = "{ /* top */ \"a\": 1 /* inline */ }";
        assert_eq!(
            format_jsonc(input).unwrap(),
            "{\n  /* top */\n  \"a\": 1 /* inline */\n}"
        );
    }

    #[test]
    fn test_format_preserves_comment_text() {
        let input = "{\n  //  hello, world!\n  \"a\": /* 123 */ 1\n}";
        let out = format_jsonc(input).unwrap();
        assert!(out.contains("//  hello, world!"));
        assert!(out.contains("/* 123 */"));
    }

    #[test]
    fn test_format_comment_in_string_is_not_a_comment() {
        let input = r#"{"url": "http://example.com", "re": "a/*b*/c"}"#;
        assert_eq!(
            format_jsonc(input).unwrap(),
            "{\n  \"url\": \"http://example.com\",\n  \"re\": \"a/*b*/c\"\n}"
        );
    }

    #[test]
    fn test_format_array_with_comments() {
        let input = "[\n  1, // one\n  2, /* two */\n  3\n]";
        assert_eq!(
            format_jsonc(input).unwrap(),
            "[\n  1, // one\n  2, /* two */\n  3\n]"
        );
    }

    #[test]
    fn test_format_trailing_comma() {
        assert_eq!(format_jsonc("[1, 2,]").unwrap(), "[\n  1,\n  2,\n]");
        assert_eq!(format_jsonc("{\"a\": 1,}").unwrap(), "{\n  \"a\": 1,\n}");
    }

    #[test]
    fn test_format_rejects_invalid() {
        assert!(format_jsonc("{").is_err());
        assert!(format_jsonc("[").is_err());
        assert!(format_jsonc("{\"a\":}").is_err());
        assert!(format_jsonc("{\"a\" 1}").is_err());
        assert!(format_jsonc("[1, , 2]").is_err());
        assert!(format_jsonc("tru").is_err());
    }

    #[test]
    fn test_format_unicode_escape() {
        assert_eq!(format_jsonc("\"\\u0041\"").unwrap(), "\"A\"");
    }

    #[test]
    fn test_format_surrogate_pair() {
        // \uD83D\uDE00 decodes to 😀 and re-emits literally.
        let out = format_jsonc("\"\\uD83D\\uDE00\"").unwrap();
        assert_eq!(out, "\"😀\"");
    }
}
