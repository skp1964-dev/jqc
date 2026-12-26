//! TOML format test suite.
//!
//! Tests use real-world TOML documents sourced from public example repositories:
//! - Cargo.toml: https://www.submillisecond.com/samples/toml (Rust crate manifest)
//! - pyproject.toml: https://www.submillisecond.com/samples/toml (Python Hatchling project)
//! - config.toml: https://www.submillisecond.com/samples/toml (all TOML value types)
//! - BurntSushi example: https://github.com/BurntSushi/toml/blob/master/_example/example.toml

use jqc::format::{from_toml, to_toml};
use jqc::parser::JsonValue;

fn cargo_toml() -> &'static str {
    r#"[package]
name = "order-book"
version = "0.3.1"
edition = "2021"
rust-version = "1.75"
description = "A price-time priority limit order book."
license = "MIT OR Apache-2.0"
repository = "https://github.com/example/order-book"

[dependencies]
serde = { version = "1", features = ["derive"] }
thiserror = "1"
smallvec = "1.13"

[dev-dependencies]
criterion = "0.5"
proptest = "1"

[features]
default = []
simd = []

[[bench]]
name = "match"
harness = false

[profile.release]
lto = "fat"
codegen-units = 1
panic = "abort"
"#
}

fn pyproject_toml() -> &'static str {
    r#"[build-system]
requires = ["hatchling"]
build-backend = "hatchling.build"

[project]
name = "fx-rates"
version = "0.2.0"
description = "Fetch and cache daily FX reference rates."
readme = "README.md"
requires-python = ">=3.10"
license = "MIT"
authors = [{ name = "Example Author", email = "author@example.com" }]
dependencies = [
  "httpx>=0.27",
  "pydantic>=2.6",
]

[project.optional-dependencies]
dev = ["pytest>=8", "ruff>=0.6"]

[project.scripts]
fx-rates = "fx_rates.cli:main"

[tool.ruff]
line-length = 100

[tool.ruff.lint]
select = ["E", "F", "I", "UP"]

[tool.pytest.ini_options]
testpaths = ["tests"]
addopts = "-q"
"#
}

fn config_toml() -> &'static str {
    r#"# Every TOML value type in one service config.
title = "gateway"
enabled = true
max_connections = 512
timeout_s = 2.5
started = 2026-11-12T08:30:00Z
maintenance_day = 2026-11-15
quiet_hours = 23:00:00

# Strings: basic, literal and multi-line.
greeting = "Hello,\tworld"
windows_path = 'C:\Users\app\logs'
banner = """
Two lines,
kept as written."""

[server]
host = "0.0.0.0"
port = 8443
tls = { cert = "/etc/gateway/cert.pem", key = "/etc/gateway/key.pem" }

[limits]
per_ip = [100, 60]
allow = ["10.0.0.0/8", "192.168.0.0/16"]

[[upstream]]
name = "pricing"
url = "http://pricing.internal:9000"
weight = 3

[[upstream]]
name = "risk"
url = "http://risk.internal:9100"
weight = 1
"#
}

fn burnt_sushi_example() -> &'static str {
    r#"# This is an example TOML document which shows most of its features.

# Simple key/value with a string.
title = "TOML example \U0001F60A"

desc = """
An example TOML document. \
"""

# Array with integers and floats in the various allowed formats.
integers = [42, 0x42, 0o42, 0b0110]
floats   = [1.42, 1e-02]

# Array with supported datetime formats.
times = [
	2021-11-09T15:16:17+01:00,
	2021-11-09T15:16:17Z,
	2021-11-09T15:16:17,
	2021-11-09,
	15:16:17,
]

# Durations.
duration = ["4m49s", "8m03s", "1231h15m55s"]

# Array with inline tables.
distros = [
	{name = "Arch Linux", packages = "pacman"},
	{name = "Void Linux", packages = "xbps"},
	{name = "Debian",     packages = "apt"},
]

# Create new table; note the "servers" table is created implicitly.
[servers.alpha]
	ip        = '10.0.0.1'
	hostname  = 'server1'
	enabled   = false
[servers.beta]
	ip        = '10.0.0.2'
	hostname  = 'server2'
	enabled   = true

# Start a new table array.
[[characters.star-trek]]
	name = "James Kirk"
	rank = "Captain"
[[characters.star-trek]]
	name = "Spock"
	rank = "Science officer"
"#
}

#[test]
fn test_toml_parse_cargo() {
    let value = from_toml(cargo_toml()).unwrap();
    match &value {
        JsonValue::Object(pairs) => {
            let map: std::collections::HashMap<&str, &JsonValue> =
                pairs.iter().map(|(k, v)| (k.as_str(), v)).collect();
            match map.get("package") {
                Some(JsonValue::Object(pkg)) => {
                    let pkg_map: std::collections::HashMap<&str, &JsonValue> =
                        pkg.iter().map(|(k, v)| (k.as_str(), v)).collect();
                    assert_eq!(pkg_map.get("name"), Some(&&JsonValue::String("order-book".into())));
                    assert_eq!(pkg_map.get("version"), Some(&&JsonValue::String("0.3.1".into())));
                    assert_eq!(pkg_map.get("edition"), Some(&&JsonValue::String("2021".into())));
                }
                _ => panic!("expected package object"),
            }
            assert!(map.contains_key("dependencies"));
            assert!(map.contains_key("dev-dependencies"));
            assert!(map.contains_key("features"));
            assert!(map.contains_key("profile"));
        }
        _ => panic!("expected object"),
    }
}

#[test]
fn test_toml_parse_pyproject() {
    let value = from_toml(pyproject_toml()).unwrap();
    match &value {
        JsonValue::Object(pairs) => {
            let map: std::collections::HashMap<&str, &JsonValue> =
                pairs.iter().map(|(k, v)| (k.as_str(), v)).collect();
            match map.get("project") {
                Some(JsonValue::Object(proj)) => {
                    let proj_map: std::collections::HashMap<&str, &JsonValue> =
                        proj.iter().map(|(k, v)| (k.as_str(), v)).collect();
                    assert_eq!(proj_map.get("name"), Some(&&JsonValue::String("fx-rates".into())));
                    assert_eq!(proj_map.get("version"), Some(&&JsonValue::String("0.2.0".into())));
                }
                _ => panic!("expected project object"),
            }
            assert!(map.contains_key("build-system"));
            assert!(map.contains_key("tool"));
        }
        _ => panic!("expected object"),
    }
}

#[test]
fn test_toml_parse_config() {
    let value = from_toml(config_toml()).unwrap();
    match &value {
        JsonValue::Object(pairs) => {
            let map: std::collections::HashMap<&str, &JsonValue> =
                pairs.iter().map(|(k, v)| (k.as_str(), v)).collect();
            assert_eq!(map.get("title"), Some(&&JsonValue::String("gateway".into())));
            assert_eq!(map.get("enabled"), Some(&&JsonValue::Bool(true)));
            assert_eq!(map.get("max_connections"), Some(&&JsonValue::Number("512".into())));
            assert_eq!(map.get("timeout_s"), Some(&&JsonValue::Number("2.5".into())));
            assert!(map.contains_key("server"));
            assert!(map.contains_key("limits"));
            assert!(map.contains_key("upstream"));
        }
        _ => panic!("expected object"),
    }
}

#[test]
fn test_toml_parse_burnt_sushi() {
    let value = from_toml(burnt_sushi_example()).unwrap();
    match &value {
        JsonValue::Object(pairs) => {
            let map: std::collections::HashMap<&str, &JsonValue> =
                pairs.iter().map(|(k, v)| (k.as_str(), v)).collect();
            assert_eq!(map.get("title"), Some(&&JsonValue::String("TOML example 😊".into())));
            assert!(map.contains_key("servers"));
            assert!(map.contains_key("characters"));
        }
        _ => panic!("expected object"),
    }
}

#[test]
fn test_toml_roundtrip() {
    let value = from_toml(cargo_toml()).unwrap();
    let output = to_toml(&value).unwrap();
    let reparsed = from_toml(&output).unwrap();
    assert_eq!(reparsed, value);
}

#[test]
fn test_toml_null_rejected() {
    let value = JsonValue::Object(vec![("a".into(), JsonValue::Null)]);
    assert!(to_toml(&value).is_err());
}

#[test]
fn test_toml_array_of_tables() {
    let value = from_toml(config_toml()).unwrap();
    match &value {
        JsonValue::Object(pairs) => {
            let map: std::collections::HashMap<&str, &JsonValue> =
                pairs.iter().map(|(k, v)| (k.as_str(), v)).collect();
            match map.get("upstream") {
                Some(JsonValue::Array(upstreams)) => {
                    assert_eq!(upstreams.len(), 2);
                    match &upstreams[0] {
                        JsonValue::Object(upstream) => {
                            assert_eq!(upstream.iter().any(|(k, _)| k == "name"), true);
                            assert_eq!(upstream.iter().any(|(k, _)| k == "url"), true);
                        }
                        _ => panic!("expected upstream object"),
                    }
                }
                _ => panic!("expected upstreams array"),
            }
        }
        _ => panic!("expected object"),
    }
}
