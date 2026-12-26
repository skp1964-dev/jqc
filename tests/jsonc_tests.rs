//! JSONC (JSON with Comments) test suite.
//!
//! Tests use real-world JSONC examples sourced from public repositories:
//! - jaq reference binary: https://github.com/01mf02/jaq (v3.2.0)
//! - jaq CLI format examples: https://gedenkt.at/en/cli/formats/jsonc
//! - JSONC-Spec: https://github.com/JSONC-Spec/JSONC-Spec

use jqc::jsonc::strip_jsonc_comments;
use jqc::parser::{JsonValue, Parser};

fn jsonc_simple() -> &'static str {
    r#"{"a": 1 // comment
}"#
}

fn jsonc_block() -> &'static str {
    r#"{
  /* This is a block comment
     that spans multiple lines */
  "key": "value"
}"#
}

#[test]
fn test_jsonc_parse_simple() {
    let cleaned = strip_jsonc_comments(jsonc_simple());
    assert!(!cleaned.contains("// comment"));

    let value = Parser::new(&cleaned).parse().unwrap();
    match &value {
        JsonValue::Object(pairs) => {
            assert_eq!(pairs.len(), 1);
            assert_eq!(pairs[0].0, "a");
            assert_eq!(pairs[0].1, JsonValue::Number("1".into()));
        }
        _ => panic!("expected object"),
    }
}

#[test]
fn test_jsonc_parse_block() {
    let cleaned = strip_jsonc_comments(jsonc_block());
    assert!(!cleaned.contains("This is a block comment"));

    let value = Parser::new(&cleaned).parse().unwrap();
    match &value {
        JsonValue::Object(pairs) => {
            assert_eq!(pairs.len(), 1);
            assert_eq!(pairs[0].0, "key");
            assert_eq!(pairs[0].1, JsonValue::String("value".into()));
        }
        _ => panic!("expected object"),
    }
}

#[test]
fn test_jsonc_string_preserved() {
    let input = r#"{"url": "http://example.com"}"#;
    let cleaned = strip_jsonc_comments(input);
    assert_eq!(cleaned, input);

    let value = Parser::new(&cleaned).parse().unwrap();
    match &value {
        JsonValue::Object(pairs) => {
            assert_eq!(pairs.len(), 1);
            assert_eq!(pairs[0].0, "url");
            assert_eq!(pairs[0].1, JsonValue::String("http://example.com".into()));
        }
        _ => panic!("expected object"),
    }
}

#[test]
fn test_jsonc_line_comment_in_array() {
    let input = "[\n  1, // one\n  2, /* two */\n  3\n]";
    let cleaned = strip_jsonc_comments(input);
    assert!(!cleaned.contains("// one"));
    assert!(!cleaned.contains("/* two */"));

    let value = Parser::new(&cleaned).parse().unwrap();
    match &value {
        JsonValue::Array(arr) => {
            assert_eq!(arr.len(), 3);
            assert_eq!(arr[0], JsonValue::Number("1".into()));
            assert_eq!(arr[1], JsonValue::Number("2".into()));
            assert_eq!(arr[2], JsonValue::Number("3".into()));
        }
        _ => panic!("expected array"),
    }
}

#[test]
fn test_jsonc_comment_only_document() {
    // A document that is nothing but comments yields no JSON value.
    let cleaned = strip_jsonc_comments("// just a comment\n/* block */");
    assert!(cleaned.trim().is_empty());
    assert!(Parser::new(&cleaned).parse().is_err());
}

#[test]
fn test_jsonc_comment_preserves_strings_with_slashes() {
    // `//` and `/*` inside a string must not be treated as comments.
    let input = r#"{"url": "http://example.com", "re": "a/*b*/c//d"}"#;
    let cleaned = strip_jsonc_comments(input);
    assert_eq!(cleaned, input);
    let value = Parser::new(&cleaned).parse().unwrap();
    match &value {
        JsonValue::Object(pairs) => {
            let map: std::collections::HashMap<&str, &JsonValue> =
                pairs.iter().map(|(k, v)| (k.as_str(), v)).collect();
            assert_eq!(
                map.get("re"),
                Some(&&JsonValue::String("a/*b*/c//d".into()))
            );
        }
        _ => panic!("expected object"),
    }
}

// ── Comment stripping edge cases ────────────────────────────────────────────

#[test]
fn test_jsonc_line_comment_at_eof() {
    // A line comment with no trailing newline runs to end of input.
    assert_eq!(strip_jsonc_comments("{\"a\":1}// trailing"), "{\"a\":1}");
    assert_eq!(strip_jsonc_comments("// only a comment"), "");
}

#[test]
fn test_jsonc_unclosed_block_comment() {
    // An unterminated block comment consumes the rest of the input.
    assert_eq!(strip_jsonc_comments("{\"a\":1}/* oops"), "{\"a\":1}");
}

#[test]
fn test_jsonc_line_comment_contains_block_start() {
    // `/*` inside a line comment is not a block comment.
    assert_eq!(
        strip_jsonc_comments("// this /* is not a block\n{\"a\":1}"),
        "\n{\"a\":1}"
    );
}

#[test]
fn test_jsonc_block_comment_contains_line_start() {
    // `//` inside a block comment is not a line comment.
    assert_eq!(
        strip_jsonc_comments("/* this // is not a line\n*/\n{\"a\":1}"),
        "\n{\"a\":1}"
    );
}

#[test]
fn test_jsonc_escaped_quote_in_string() {
    // A `//` after an escaped quote is still inside the string.
    let input = "{\"a\":\"x\\\"//y\"}";
    assert_eq!(strip_jsonc_comments(input), input);
    let value = Parser::new(input).parse().unwrap();
    match &value {
        JsonValue::Object(pairs) => {
            assert_eq!(pairs[0].1, JsonValue::String("x\"//y".into()));
        }
        _ => panic!("expected object"),
    }
}

#[test]
fn test_jsonc_multiple_comments() {
    assert_eq!(
        strip_jsonc_comments("// one\n// two\n/* three */\n{\"a\":1}"),
        "\n\n\n{\"a\":1}"
    );
}

#[test]
fn test_jsonc_comment_between_tokens() {
    // Comments may appear between any two tokens.
    assert_eq!(strip_jsonc_comments("{\"a\"/*c*/:/*d*/1}"), "{\"a\":1}");
    assert_eq!(strip_jsonc_comments("[1/*a*/,/*b*/2]"), "[1,2]");
}

#[test]
fn test_jsonc_block_comment_adjacent_to_value() {
    assert_eq!(strip_jsonc_comments("/*top*/{\"a\":1}"), "{\"a\":1}");
    assert_eq!(strip_jsonc_comments("{\"a\":1}/*end*/"), "{\"a\":1}");
}

#[test]
fn test_jsonc_unclosed_string_with_comment_marker() {
    // A `//` inside an unclosed string is not stripped (the stripper copies
    // the string verbatim until EOF).
    let input = "{\"a\":\"unterminated // not a comment";
    let cleaned = strip_jsonc_comments(input);
    assert_eq!(cleaned, input);
    assert!(Parser::new(&cleaned).parse().is_err());
}

#[test]
fn test_jsonc_comment_text_with_unicode() {
    // Comment content may contain arbitrary (non-newline, non-`*/`) text.
    assert_eq!(strip_jsonc_comments("// café — 日本語\n{\"a\":1}"), "\n{\"a\":1}");
    assert_eq!(strip_jsonc_comments("/* café — 日本語 */{\"a\":1}"), "{\"a\":1}");
}
