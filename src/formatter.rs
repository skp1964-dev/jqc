// ── Output formatting (jq-compatible pretty printing) ──────────────────────

use super::parser::JsonValue;

// ANSI color codes matching jq's `-C` output (jv_print.c).
const COLOR_RESET: &str = "\x1b[0m";
const COLOR_NULL: &str = "\x1b[0;90m";
const COLOR_FALSE: &str = "\x1b[0;39m";
const COLOR_TRUE: &str = "\x1b[0;39m";
const COLOR_NUMBER: &str = "\x1b[0;39m";
const COLOR_STRING: &str = "\x1b[0;32m";
const COLOR_FIELD: &str = "\x1b[1;34m";
const COLOR_ARRAY_BRACKET: &str = "\x1b[1;39m";
const COLOR_OBJECT_BRACES: &str = "\x1b[1;39m";
const COLOR_PUNCT: &str = "\x1b[1;39m";

/// Output formatting options corresponding to jq's output flags:
/// `-c`/`--compact-output`, `--indent`/`--tab`, `-S`/`--sort-keys`,
/// `-a`/`--ascii-output` and `-C`/`--color-output`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormatOptions {
    pub compact: bool,
    pub indent_width: usize,
    pub use_tabs: bool,
    pub sort_keys: bool,
    pub ascii_only: bool,
    pub color: bool,
}

impl Default for FormatOptions {
    fn default() -> Self {
        FormatOptions {
            compact: false,
            indent_width: 2,
            use_tabs: false,
            sort_keys: false,
            ascii_only: false,
            color: false,
        }
    }
}

pub fn format_json(value: &JsonValue, indent: usize) -> String {
    let mut out = String::new();
    write_value(&mut out, value, indent, false);
    out
}

/// Format a JSON value using the given options (the engine behind `jq`'s
/// output flags `-c`, `--indent`, `--tab`, `-S`, `-a`, `-C`).
pub fn format_json_with_options(value: &JsonValue, opts: &FormatOptions) -> String {
    let mut out = String::new();
    write_value_with_options(&mut out, value, 0, opts);
    out
}

fn push_token(out: &mut String, text: &str, color: Option<&str>) {
    match color {
        Some(c) => {
            out.push_str(c);
            out.push_str(text);
            out.push_str(COLOR_RESET);
        }
        None => out.push_str(text),
    }
}

fn push_indent(out: &mut String, depth: usize, opts: &FormatOptions) {
    if opts.use_tabs {
        for _ in 0..depth {
            out.push('\t');
        }
    } else {
        for _ in 0..(depth * opts.indent_width) {
            out.push(' ');
        }
    }
}

fn write_string_with(out: &mut String, s: &str, ascii_only: bool, color: Option<&str>) {
    let mut tmp = String::new();
    if ascii_only {
        write_string_ascii(&mut tmp, s);
    } else {
        write_string(&mut tmp, s);
    }
    push_token(out, &tmp, color);
}

/// Write a JSON value using jq-compatible formatting options.
pub fn write_value_with_options(
    out: &mut String,
    value: &JsonValue,
    depth: usize,
    opts: &FormatOptions,
) {
    let color = opts.color;
    match value {
        JsonValue::Null => push_token(out, "null", if color { Some(COLOR_NULL) } else { None }),
        JsonValue::Bool(b) => {
            if *b {
                push_token(out, "true", if color { Some(COLOR_TRUE) } else { None });
            } else {
                push_token(out, "false", if color { Some(COLOR_FALSE) } else { None });
            }
        }
        JsonValue::Number(s) => {
            push_token(out, s, if color { Some(COLOR_NUMBER) } else { None });
        }
        JsonValue::String(s) => {
            write_string_with(
                out,
                s,
                opts.ascii_only,
                if color { Some(COLOR_STRING) } else { None },
            );
        }
        JsonValue::Array(arr) => {
            if arr.is_empty() {
                push_token(
                    out,
                    "[]",
                    if color { Some(COLOR_ARRAY_BRACKET) } else { None },
                );
                return;
            }
            if opts.compact {
                push_token(out, "[", if color { Some(COLOR_ARRAY_BRACKET) } else { None });
                for (i, v) in arr.iter().enumerate() {
                    if i > 0 {
                        push_token(out, ",", if color { Some(COLOR_PUNCT) } else { None });
                    }
                    write_value_with_options(out, v, depth + 1, opts);
                }
                push_token(out, "]", if color { Some(COLOR_ARRAY_BRACKET) } else { None });
            } else {
                push_token(out, "[", if color { Some(COLOR_ARRAY_BRACKET) } else { None });
                out.push('\n');
                for (i, v) in arr.iter().enumerate() {
                    push_indent(out, depth + 1, opts);
                    write_value_with_options(out, v, depth + 1, opts);
                    if i < arr.len() - 1 {
                        push_token(out, ",", if color { Some(COLOR_PUNCT) } else { None });
                    }
                    out.push('\n');
                }
                push_indent(out, depth, opts);
                push_token(out, "]", if color { Some(COLOR_ARRAY_BRACKET) } else { None });
            }
        }
        JsonValue::Object(pairs) => {
            if pairs.is_empty() {
                push_token(
                    out,
                    "{}",
                    if color { Some(COLOR_OBJECT_BRACES) } else { None },
                );
                return;
            }
            // Optionally sort keys (jq's -S / --sort-keys).
            let mut ordered: Vec<&(String, JsonValue)> = pairs.iter().collect();
            if opts.sort_keys {
                ordered.sort_by(|a, b| a.0.cmp(&b.0));
            }
            if opts.compact {
                push_token(out, "{", if color { Some(COLOR_OBJECT_BRACES) } else { None });
                for (i, (k, v)) in ordered.iter().enumerate() {
                    if i > 0 {
                        push_token(out, ",", if color { Some(COLOR_PUNCT) } else { None });
                    }
                    write_string_with(
                        out,
                        k,
                        opts.ascii_only,
                        if color { Some(COLOR_FIELD) } else { None },
                    );
                    push_token(out, ":", if color { Some(COLOR_PUNCT) } else { None });
                    write_value_with_options(out, v, depth + 1, opts);
                }
                push_token(out, "}", if color { Some(COLOR_OBJECT_BRACES) } else { None });
            } else {
                push_token(out, "{", if color { Some(COLOR_OBJECT_BRACES) } else { None });
                out.push('\n');
                for (i, (k, v)) in ordered.iter().enumerate() {
                    push_indent(out, depth + 1, opts);
                    write_string_with(
                        out,
                        k,
                        opts.ascii_only,
                        if color { Some(COLOR_FIELD) } else { None },
                    );
                    push_token(out, ":", if color { Some(COLOR_PUNCT) } else { None });
                    out.push(' ');
                    write_value_with_options(out, v, depth + 1, opts);
                    if i < ordered.len() - 1 {
                        push_token(out, ",", if color { Some(COLOR_PUNCT) } else { None });
                    }
                    out.push('\n');
                }
                push_indent(out, depth, opts);
                push_token(out, "}", if color { Some(COLOR_OBJECT_BRACES) } else { None });
            }
        }
    }
}

pub fn write_value(out: &mut String, value: &JsonValue, indent: usize, compact: bool) {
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

pub fn write_string(out: &mut String, s: &str) {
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

/// Write a JSON string escaping every non-ASCII character as `\uXXXX`
/// (matching jq's `-a` / `--ascii-output`, using surrogate pairs for
/// code points above U+FFFF).
pub fn write_string_ascii(out: &mut String, s: &str) {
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
            c if (c as u32) < 0x7f => out.push(c),
            c => {
                let cp = c as u32;
                if cp <= 0xFFFF {
                    out.push_str(&format!("\\u{:04x}", cp));
                } else {
                    let v = cp - 0x10000;
                    out.push_str(&format!("\\u{:04x}", 0xD800 + (v >> 10)));
                    out.push_str(&format!("\\u{:04x}", 0xDC00 + (v & 0x3FF)));
                }
            }
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::Parser;

    fn parse(s: &str) -> JsonValue {
        Parser::new(s).parse().unwrap()
    }

    #[test]
    fn test_format_options_sort_keys() {
        let v = parse("{\"b\":1,\"a\":2}");
        let opts = FormatOptions { sort_keys: true, ..Default::default() };
        assert_eq!(format_json_with_options(&v, &opts), "{\n  \"a\": 2,\n  \"b\": 1\n}");
    }

    #[test]
    fn test_format_options_indent_width() {
        let v = parse("{\"a\":[1]}");
        let opts = FormatOptions { indent_width: 4, ..Default::default() };
        assert_eq!(format_json_with_options(&v, &opts), "{\n    \"a\": [\n        1\n    ]\n}");
    }

    #[test]
    fn test_format_options_tabs() {
        let v = parse("{\"a\":[1]}");
        let opts = FormatOptions { use_tabs: true, indent_width: 1, ..Default::default() };
        assert_eq!(format_json_with_options(&v, &opts), "{\n\t\"a\": [\n\t\t1\n\t]\n}");
    }

    #[test]
    fn test_format_options_indent_zero() {
        let v = parse("{\"a\":[1]}");
        let opts = FormatOptions { indent_width: 0, ..Default::default() };
        assert_eq!(format_json_with_options(&v, &opts), "{\n\"a\": [\n1\n]\n}");
    }

    #[test]
    fn test_format_options_ascii() {
        let v = parse("\"café\"");
        let opts = FormatOptions { ascii_only: true, ..Default::default() };
        assert_eq!(format_json_with_options(&v, &opts), "\"caf\\u00e9\"");
    }

    #[test]
    fn test_format_options_ascii_surrogate_pair() {
        let v = parse("\"😀\"");
        let opts = FormatOptions { ascii_only: true, ..Default::default() };
        assert_eq!(format_json_with_options(&v, &opts), "\"\\ud83d\\ude00\"");
    }

    #[test]
    fn test_format_options_color() {
        let v = parse("{\"a\":1}");
        let opts = FormatOptions { color: true, ..Default::default() };
        assert_eq!(
            format_json_with_options(&v, &opts),
            "\u{1b}[1;39m{\u{1b}[0m\n  \u{1b}[1;34m\"a\"\u{1b}[0m\u{1b}[1;39m:\u{1b}[0m \u{1b}[0;39m1\u{1b}[0m\n\u{1b}[1;39m}\u{1b}[0m"
        );
    }

    #[test]
    fn test_format_options_compact_color() {
        let v = parse("{\"a\":null}");
        let opts = FormatOptions { compact: true, color: true, ..Default::default() };
        assert_eq!(
            format_json_with_options(&v, &opts),
            "\u{1b}[1;39m{\u{1b}[0m\u{1b}[1;34m\"a\"\u{1b}[0m\u{1b}[1;39m:\u{1b}[0m\u{1b}[0;90mnull\u{1b}[0m\u{1b}[1;39m}\u{1b}[0m"
        );
    }
}
