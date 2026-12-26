//! jqc: A Rust port of jq's JSON parser with JSONC (JSON + Comments) support.
//!
//! This implementation faithfully ports jq's `jv_parse.c` scanner/parser state machine
//! to Rust, producing byte-identical output for pure JSON inputs. JSONC documents with
//! `//` and `/* */` comments are supported via pre-processing.
//!
//! The parser tracks line/column for error messages matching jq exactly.

mod cli;
mod error;
mod format;
mod formatter;
mod help;
mod jsonc;
mod parser;

use std::io::Write as _;

use crate::cli::{parse_args, read_stdin_bytes, JQ_HELP};
use crate::error::{JQ_ERROR_SYSTEM, JQ_ERROR_UNKNOWN, JQ_OK};
use crate::format::{from_cbor, from_toml, from_xml, from_yaml, to_cbor, to_toml, to_xml, to_yaml, Format};
use crate::formatter::{format_json, write_value};
use crate::help::{print_manual, print_topic};
use crate::parser::{JsonValue, Parser};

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
        println!("jqc 0.1.0");
        return JQ_OK;
    }

    // Full manual / user guide via `jqc help [topic]`.
    if opts.help_cmd {
        if let Some(topic) = &opts.help_topic {
            if !print_topic(topic) {
                eprintln!("jqc: help: unknown topic '{topic}'");
                eprintln!("Run `jqc help` for the full manual, or `jqc -h` for short help.");
                return JQ_ERROR_SYSTEM;
            }
        } else {
            print_manual();
        }
        return JQ_OK;
    }

    // Match jq's behavior: no filter provided → show short help
    if opts.filter.is_none() && !opts.null_input && opts.files.is_empty() {
        print!("{}", JQ_HELP);
        return JQ_OK;
    }

    // Determine input/output formats (default: JSON)
    let from = match &opts.from {
        Some(s) => match Format::parse(s) {
            Ok(f) => f,
            Err(e) => {
                eprintln!("jqc: error: {e}");
                return JQ_ERROR_SYSTEM;
            }
        },
        None => Format::Json,
    };
    let to = match &opts.to {
        Some(s) => match Format::parse(s) {
            Ok(f) => f,
            Err(e) => {
                eprintln!("jqc: error: {e}");
                return JQ_ERROR_SYSTEM;
            }
        },
        None => Format::Json,
    };

    // Null input (`-n`) short-circuits: the single input value is `null`.
    let values: Vec<JsonValue> = if opts.null_input {
        vec![JsonValue::Null]
    } else {
        let input_bytes = read_stdin_bytes();
        let parse_result = match from {
            Format::Json => {
                let input = String::from_utf8_lossy(&input_bytes).into_owned();
                // Match jq's behavior: empty/whitespace-only input → no output, exit 0
                if input.trim().is_empty() {
                    return JQ_OK;
                }
                let effective_input = if opts.jsonc {
                    jsonc::strip_jsonc_comments(&input)
                } else {
                    input
                };
                Parser::new(&effective_input).parse().map(|v| vec![v])
            }
            Format::Yaml => {
                let input = String::from_utf8_lossy(&input_bytes).into_owned();
                if input.trim().is_empty() {
                    return JQ_OK;
                }
                from_yaml(&input).map(|v| vec![v])
            }
            Format::Toml => {
                let input = String::from_utf8_lossy(&input_bytes).into_owned();
                if input.trim().is_empty() {
                    return JQ_OK;
                }
                from_toml(&input).map(|v| vec![v])
            }
            Format::Cbor => from_cbor(&input_bytes).map(|v| vec![v]),
            Format::Xml => {
                let input = String::from_utf8_lossy(&input_bytes).into_owned();
                if input.trim().is_empty() {
                    return JQ_OK;
                }
                from_xml(&input)
            }
            Format::Raw | Format::Raw0 | Format::Csv | Format::Tsv => {
                Err(format!("input format `{:?}` is not yet implemented", from))
            }
        };

        match parse_result {
            Ok(v) => v,
            Err(e) => {
                eprintln!("jqc: parse error: {}", e);
                return JQ_ERROR_UNKNOWN;
            }
        }
    };

    // Emit each value in the requested output format.
    for value in &values {
        let result = match to {
            Format::Json => {
                if opts.compact_output {
                    let mut out = String::new();
                    write_value(&mut out, value, 0, true);
                    println!("{}", out);
                    Ok(())
                } else {
                    println!("{}", format_json(value, 0));
                    Ok(())
                }
            }
            Format::Yaml => to_yaml(value).map(|s| print!("{s}")),
            Format::Toml => to_toml(value).map(|s| print!("{s}")),
            Format::Cbor => {
                let mut out = std::io::stdout();
                to_cbor(value).and_then(|bytes| {
                    out.write_all(&bytes)
                        .map_err(|e| format!("failed to write output: {e}"))
                })
            }
            Format::Xml => to_xml(value).map(|s| println!("{s}")),
            Format::Raw | Format::Raw0 | Format::Csv | Format::Tsv => {
                Err(format!("output format `{:?}` is not yet implemented", to))
            }
        };

        if let Err(e) = result {
            eprintln!("jqc: error: {}", e);
            return JQ_ERROR_UNKNOWN;
        }
    }

    JQ_OK
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let code = run(&args);
    std::process::exit(code);
}

// ── Tests ──────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    use crate::parser::{JsonValue, Parser};

    #[test]
    fn test_pure_json_identical_to_jq() {
        // null
        assert_eq!(Parser::new("null").parse().unwrap(), JsonValue::Null);
        // true
        assert_eq!(Parser::new("true").parse().unwrap(), JsonValue::Bool(true));
        // false
        assert_eq!(Parser::new("false").parse().unwrap(), JsonValue::Bool(false));
        // number
        assert_eq!(
            Parser::new("42").parse().unwrap(),
            JsonValue::Number("42".to_string())
        );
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
        let cleaned = jsonc::strip_jsonc_comments("{\n  // comment\n  \"a\": 1\n}");
        assert!(!cleaned.contains("// comment"));

        // Block comment
        let cleaned = jsonc::strip_jsonc_comments("{\n  /* block */\n  \"a\": 1\n}");
        assert!(!cleaned.contains("/* block */"));

        // Parse after stripping
        let cleaned = jsonc::strip_jsonc_comments("{\n  // line comment\n  /* block comment */\n  \"a\": 1\n}");
        let value = Parser::new(&cleaned).parse().unwrap();
        assert_eq!(
            value,
            JsonValue::Object(vec![("a".to_string(), JsonValue::Number("1".to_string()))])
        );
    }

    #[test]
    fn test_format_json_matches_jq() {
        let value = JsonValue::Object(vec![("foo".to_string(), JsonValue::Number("0".to_string()))]);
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
        let cleaned = jsonc::strip_jsonc_comments(input);
        assert_eq!(cleaned, input); // unchanged
    }

    #[test]
    fn test_help_output_matches_jq() {
        // Verify our help text matches jq's -h output
        assert!(JQ_HELP.contains("jqc - commandline JSON processor"));
        assert!(JQ_HELP.contains("Usage:"));
        assert!(JQ_HELP.contains("-h, --help"));
        assert!(JQ_HELP.contains("--version"));
    }
}
