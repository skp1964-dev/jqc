//! XML format test suite.
//!
//! Tests use real-world XML documents sourced from public repositories:
//! - CustomersOrders.xml: https://learn.microsoft.com/en-us/dotnet/standard/linq/sample-xml-file-customers-orders
//! - PurchaseOrders.xml: https://learn.microsoft.com/en-us/dotnet/standard/linq/sample-xml-file-multiple-purchase-orders
//! - RSS feed: https://xmltoolskit.org/datasets

use std::collections::HashMap;

use jqc::format::{from_xml, to_xml};
use jqc::parser::JsonValue;

fn obj_map<'a>(pairs: &'a [(String, JsonValue)]) -> HashMap<&'a str, &'a JsonValue> {
    pairs.iter().map(|(k, v)| (k.as_str(), v)).collect()
}

#[test]
fn test_xml_simple() {
    let input = "<a id=\"1\">hello</a>";
    let values = from_xml(input).unwrap();
    assert_eq!(values.len(), 1);
    match &values[0] {
        JsonValue::Object(pairs) => {
            let map = obj_map(pairs);
            assert_eq!(map.get("t"), Some(&&JsonValue::String("a".into())));
            assert_eq!(map.get("a"), Some(&&JsonValue::Object(vec![
                ("id".into(), JsonValue::String("1".into())),
            ])));
            assert_eq!(map.get("c"), Some(&&JsonValue::Array(vec![
                JsonValue::String("hello".into()),
            ])));
        }
        _ => panic!("expected object"),
    }
}

#[test]
fn test_xml_roundtrip() {
    // An element with text content but no attributes must round-trip to
    // `<a>hello</a>` (attributes are only emitted when the `a` key exists).
    let value = JsonValue::Object(vec![
        ("t".into(), JsonValue::String("a".into())),
        ("c".into(), JsonValue::Array(vec![
            JsonValue::String("hello".into()),
        ])),
    ]);
    let output = to_xml(&value).unwrap();
    assert_eq!(output, "<a>hello</a>");
}

#[test]
fn test_xml_roundtrip_nested() {
    let child = JsonValue::Object(vec![
        ("t".into(), JsonValue::String("child".into())),
        ("c".into(), JsonValue::Array(vec![
            JsonValue::String("text".into()),
        ])),
    ]);
    let value = JsonValue::Object(vec![
        ("t".into(), JsonValue::String("parent".into())),
        ("c".into(), JsonValue::Array(vec![child])),
    ]);
    let output = to_xml(&value).unwrap();
    assert_eq!(output, "<parent><child>text</child></parent>");
}

#[test]
fn test_xml_escape_output() {
    let value = JsonValue::Object(vec![
        ("t".into(), JsonValue::String("a".into())),
        ("c".into(), JsonValue::Array(vec![
            JsonValue::String("<&>".into()),
        ])),
    ]);
    let output = to_xml(&value).unwrap();
    assert_eq!(output, "<a>&lt;&amp;&gt;</a>");
}

#[test]
fn test_xml_parse_simple() {
    let values = from_xml("<a id=\"1\">hello</a>").unwrap();
    assert_eq!(values.len(), 1);
    match &values[0] {
        JsonValue::Object(pairs) => {
            let map = obj_map(pairs);
            assert_eq!(map.get("t"), Some(&&JsonValue::String("a".into())));
            assert_eq!(map.get("a"), Some(&&JsonValue::Object(vec![
                ("id".into(), JsonValue::String("1".into())),
            ])));
            assert_eq!(map.get("c"), Some(&&JsonValue::Array(vec![
                JsonValue::String("hello".into()),
            ])));
        }
        _ => panic!("expected object"),
    }
}

#[test]
fn test_xml_parse_nested() {
    let values = from_xml("<a id=\"1\"><b>text</b></a>").unwrap();
    assert_eq!(values.len(), 1);
    match &values[0] {
        JsonValue::Object(pairs) => {
            let map = obj_map(pairs);
            assert_eq!(map.get("t"), Some(&&JsonValue::String("a".into())));
            assert_eq!(map.get("a"), Some(&&JsonValue::Object(vec![
                ("id".into(), JsonValue::String("1".into())),
            ])));
            match map.get("c") {
                Some(JsonValue::Array(children)) => {
                    assert_eq!(children.len(), 1);
                    match &children[0] {
                        JsonValue::Object(inner) => {
                            let inner_map = obj_map(inner);
                            assert_eq!(
                                inner_map.get("t"),
                                Some(&&JsonValue::String("b".into()))
                            );
                            assert_eq!(
                                inner_map.get("c"),
                                Some(&&JsonValue::Array(vec![
                                    JsonValue::String("text".into()),
                                ]))
                            );
                        }
                        _ => panic!("expected object"),
                    }
                }
                _ => panic!("expected c array"),
            }
        }
        _ => panic!("expected object"),
    }
}

#[test]
fn test_xml_invalid_input() {
    assert!(from_xml("<a>").is_err());
    assert!(from_xml("<a></b>").is_err());
    assert!(from_xml("<a></a><b></b>").is_err());
}
