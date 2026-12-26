//! JSON format test suite.
//!
//! Tests use real-world JSON documents sourced from public example repositories:
//! - users.json: https://www.submillisecond.com/samples/json (array of user records)
//! - order.json: https://www.submillisecond.com/samples/json (order with line items)

use jqc::parser::{JsonValue, Parser};
use jqc::formatter::format_json;

fn users_json() -> &'static str {
    r#"[
  {
    "id": 1,
    "name": "Ada Okafor",
    "email": "ada.okafor@example.com",
    "active": true,
    "roles": ["admin", "editor"],
    "address": {
      "street": "12 Harbour Row",
      "city": "Leeds",
      "postcode": "LS1 4AB",
      "country": "GB"
    },
    "createdAt": "2025-03-14T09:26:53Z",
    "lastLogin": "2026-11-10T17:02:11Z"
  },
  {
    "id": 2,
    "name": "Tomas Lindqvist",
    "email": "tomas.l@example.com",
    "active": true,
    "roles": ["editor"],
    "address": {
      "street": "Kungsgatan 8",
      "city": "Stockholm",
      "postcode": "111 43",
      "country": "SE"
    },
    "createdAt": "2025-06-02T14:00:00Z",
    "lastLogin": "2026-11-08T08:45:30Z"
  },
  {
    "id": 3,
    "name": "Priya Raman",
    "email": "priya.raman@example.com",
    "active": false,
    "roles": [],
    "address": {
      "street": "44 MG Road",
      "city": "Bengaluru",
      "postcode": "560001",
      "country": "IN"
    },
    "createdAt": "2025-09-21T11:12:40Z",
    "lastLogin": null
  }
]"#
}

fn order_json() -> &'static str {
    r#"{
  "orderId": "ORD-2026-004817",
  "status": "shipped",
  "placedAt": "2026-11-09T13:41:07Z",
  "customer": {
    "id": 4,
    "name": "Marco Bellini",
    "email": "m.bellini@example.com"
  },
  "currency": "EUR",
  "items": [
    {
      "sku": "KB-75-BRN",
      "description": "Mechanical keyboard, 75%, brown switches",
      "quantity": 1,
      "unitPrice": "129.00"
    },
    {
      "sku": "CBL-USBC-2M",
      "description": "USB-C cable, 2 m",
      "quantity": 2,
      "unitPrice": "9.50"
    }
  ],
  "discount": {
    "code": "AUTUMN10",
    "percent": 10
  },
  "totals": {
    "subtotal": "148.00",
    "discount": "14.80",
    "shipping": "4.90",
    "tax": "30.38",
    "total": "168.48"
  },
  "giftWrap": false,
  "notes": null
}"#
}

#[test]
fn test_json_parse_users() {
    let value = Parser::new(users_json()).parse().unwrap();
    match &value {
        JsonValue::Array(arr) => {
            assert_eq!(arr.len(), 3);
            // First user
            match &arr[0] {
                JsonValue::Object(pairs) => {
                    let map: std::collections::HashMap<&str, &JsonValue> =
                        pairs.iter().map(|(k, v)| (k.as_str(), v)).collect();
                    assert_eq!(map.get("id"), Some(&&JsonValue::Number("1".into())));
                    assert_eq!(map.get("name"), Some(&&JsonValue::String("Ada Okafor".into())));
                    assert_eq!(map.get("active"), Some(&&JsonValue::Bool(true)));
                    assert_eq!(map.get("lastLogin"), Some(&&JsonValue::String("2026-11-10T17:02:11Z".into())));
                }
                _ => panic!("expected object"),
            }
            // Third user with null lastLogin
            match &arr[2] {
                JsonValue::Object(pairs) => {
                    let map: std::collections::HashMap<&str, &JsonValue> =
                        pairs.iter().map(|(k, v)| (k.as_str(), v)).collect();
                    assert_eq!(map.get("name"), Some(&&JsonValue::String("Priya Raman".into())));
                    assert_eq!(map.get("active"), Some(&&JsonValue::Bool(false)));
                    assert_eq!(map.get("lastLogin"), Some(&&JsonValue::Null));
                    assert_eq!(map.get("roles"), Some(&&JsonValue::Array(vec![])));
                }
                _ => panic!("expected object"),
            }
        }
        _ => panic!("expected array"),
    }
}

#[test]
fn test_json_parse_order() {
    let value = Parser::new(order_json()).parse().unwrap();
    match &value {
        JsonValue::Object(pairs) => {
            let map: std::collections::HashMap<&str, &JsonValue> =
                pairs.iter().map(|(k, v)| (k.as_str(), v)).collect();
            assert_eq!(map.get("orderId"), Some(&&JsonValue::String("ORD-2026-004817".into())));
            assert_eq!(map.get("status"), Some(&&JsonValue::String("shipped".into())));
            assert_eq!(map.get("currency"), Some(&&JsonValue::String("EUR".into())));
            assert_eq!(map.get("giftWrap"), Some(&&JsonValue::Bool(false)));
            assert_eq!(map.get("notes"), Some(&&JsonValue::Null));

            // Check customer
            match map.get("customer") {
                Some(JsonValue::Object(cust)) => {
                    let cust_map: std::collections::HashMap<&str, &JsonValue> =
                        cust.iter().map(|(k, v)| (k.as_str(), v)).collect();
                    assert_eq!(cust_map.get("id"), Some(&&JsonValue::Number("4".into())));
                    assert_eq!(cust_map.get("name"), Some(&&JsonValue::String("Marco Bellini".into())));
                }
                _ => panic!("expected customer object"),
            }

            // Check items array
            match map.get("items") {
                Some(JsonValue::Array(items)) => {
                    assert_eq!(items.len(), 2);
                    match &items[0] {
                        JsonValue::Object(item) => {
                            let item_map: std::collections::HashMap<&str, &JsonValue> =
                                item.iter().map(|(k, v)| (k.as_str(), v)).collect();
                            assert_eq!(item_map.get("sku"), Some(&&JsonValue::String("KB-75-BRN".into())));
                            assert_eq!(item_map.get("quantity"), Some(&&JsonValue::Number("1".into())));
                            assert_eq!(item_map.get("unitPrice"), Some(&&JsonValue::String("129.00".into())));
                        }
                        _ => panic!("expected item object"),
                    }
                }
                _ => panic!("expected items array"),
            }

            // Check totals
            match map.get("totals") {
                Some(JsonValue::Object(totals)) => {
                    let totals_map: std::collections::HashMap<&str, &JsonValue> =
                        totals.iter().map(|(k, v)| (k.as_str(), v)).collect();
                    assert_eq!(totals_map.get("total"), Some(&&JsonValue::String("168.48".into())));
                }
                _ => panic!("expected totals object"),
            }
        }
        _ => panic!("expected object"),
    }
}

#[test]
fn test_json_roundtrip() {
    let value = Parser::new(order_json()).parse().unwrap();
    let output = format_json(&value, 0);
    let reparsed = Parser::new(&output).parse().unwrap();
    assert_eq!(reparsed, value);
}

#[test]
fn test_json_error_handling() {
    // Invalid JSON
    assert!(Parser::new("{invalid}").parse().is_err());
    // Unmatched bracket
    assert!(Parser::new("{").parse().is_err());
    assert!(Parser::new("}").parse().is_err());
    // Empty input
    assert!(Parser::new("").parse().is_err());
    // Invalid number
    assert!(Parser::new("1.2.3").parse().is_err());
}
