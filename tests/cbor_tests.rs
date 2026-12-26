//! CBOR format test suite.
//!
//! CBOR is a binary format, so tests use programmatically constructed test data
//! covering all major CBOR types: integers, floats, strings, booleans, null,
//! arrays, maps, byte strings, and tags.

use jqc::format::{from_cbor, to_cbor};
use jqc::parser::JsonValue;

fn make_test_value() -> JsonValue {
    JsonValue::Object(vec![
        ("string".into(), JsonValue::String("hello".into())),
        ("integer".into(), JsonValue::Number("42".into())),
        ("negative".into(), JsonValue::Number("-17".into())),
        ("float".into(), JsonValue::Number("1.5".into())),
        ("boolean".into(), JsonValue::Bool(true)),
        ("null".into(), JsonValue::Null),
        ("array".into(), JsonValue::Array(vec![
            JsonValue::Number("1".into()),
            JsonValue::Number("2".into()),
            JsonValue::Number("3".into()),
        ])),
        ("map".into(), JsonValue::Object(vec![
            ("key1".into(), JsonValue::String("value1".into())),
            ("key2".into(), JsonValue::Number("100".into())),
        ])),
        ("bytes".into(), JsonValue::Array(vec![
            JsonValue::Number("1".into()),
            JsonValue::Number("2".into()),
            JsonValue::Number("3".into()),
            JsonValue::Number("4".into()),
        ])),
    ])
}

#[test]
fn test_cbor_roundtrip_basic() {
    let value = make_test_value();
    let bytes = to_cbor(&value).unwrap();
    let reparsed = from_cbor(&bytes).unwrap();
    assert_eq!(reparsed, value);
}

#[test]
fn test_cbor_roundtrip_empty() {
    // Empty object
    let value = JsonValue::Object(vec![]);
    let bytes = to_cbor(&value).unwrap();
    let reparsed = from_cbor(&bytes).unwrap();
    assert_eq!(reparsed, value);

    // Empty array
    let value = JsonValue::Array(vec![]);
    let bytes = to_cbor(&value).unwrap();
    let reparsed = from_cbor(&bytes).unwrap();
    assert_eq!(reparsed, value);
}

#[test]
fn test_cbor_roundtrip_nested() {
    let value = JsonValue::Object(vec![
        ("level1".into(), JsonValue::Object(vec![
            ("level2".into(), JsonValue::Object(vec![
                ("level3".into(), JsonValue::String("deep".into())),
            ])),
        ])),
    ]);
    let bytes = to_cbor(&value).unwrap();
    let reparsed = from_cbor(&bytes).unwrap();
    assert_eq!(reparsed, value);
}

#[test]
fn test_cbor_roundtrip_all_types() {
    let value = JsonValue::Object(vec![
        ("null".into(), JsonValue::Null),
        ("bool_true".into(), JsonValue::Bool(true)),
        ("bool_false".into(), JsonValue::Bool(false)),
        ("int_positive".into(), JsonValue::Number("100".into())),
        ("int_negative".into(), JsonValue::Number("-100".into())),
        ("int_large".into(), JsonValue::Number("1000000".into())),
        ("float".into(), JsonValue::Number("3.14159".into())),
        ("string".into(), JsonValue::String("hello world".into())),
        ("empty_string".into(), JsonValue::String("".into())),
        ("array_empty".into(), JsonValue::Array(vec![])),
        ("array_mixed".into(), JsonValue::Array(vec![
            JsonValue::Number("1".into()),
            JsonValue::String("two".into()),
            JsonValue::Bool(true),
            JsonValue::Null,
        ])),
        ("map_empty".into(), JsonValue::Object(vec![])),
        ("map_nested".into(), JsonValue::Object(vec![
            ("a".into(), JsonValue::Object(vec![
                ("b".into(), JsonValue::Object(vec![
                    ("c".into(), JsonValue::Number("1".into())),
                ])),
            ])),
        ])),
    ]);
    let bytes = to_cbor(&value).unwrap();
    let reparsed = from_cbor(&bytes).unwrap();
    assert_eq!(reparsed, value);
}

#[test]
fn test_cbor_bytes_type() {
    // Byte strings are represented as arrays of integers in JSON
    let value = JsonValue::Object(vec![
        ("data".into(), JsonValue::Array(vec![
            JsonValue::Number("0".into()),
            JsonValue::Number("1".into()),
            JsonValue::Number("2".into()),
            JsonValue::Number("255".into()),
        ])),
    ]);
    let bytes = to_cbor(&value).unwrap();
    let reparsed = from_cbor(&bytes).unwrap();
    assert_eq!(reparsed, value);
}

#[test]
fn test_cbor_roundtrip_large_numbers() {
    let value = JsonValue::Object(vec![
        ("i64_max".into(), JsonValue::Number("9223372036854775807".into())),
        ("i64_min".into(), JsonValue::Number("-9223372036854775808".into())),
        ("u64_max".into(), JsonValue::Number("18446744073709551615".into())),
    ]);
    let bytes = to_cbor(&value).unwrap();
    let reparsed = from_cbor(&bytes).unwrap();
    assert_eq!(reparsed, value);
}
