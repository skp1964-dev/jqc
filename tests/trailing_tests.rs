//! Integration tests for the `jsonc.trailing@1` dialect, selected via the
//! `--jsonc-trailing` flag: JSONC comments AND trailing commas.
//!
//! The strict `jqc` parser (matching `jq`) rejects trailing commas; the
//! trailing dialect accepts them in arrays and objects.

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn jqc_bin() -> PathBuf {
    env::var("CARGO_BIN_EXE_jqc")
        .ok()
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap_or(".".to_string()))
                .join("target/debug/jqc")
        })
}

fn run(args: &[&str], input: &str) -> (String, String, i32) {
    let mut child = Command::new(jqc_bin())
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn jqc");
    {
        use std::io::Write as _;
        let stdin = child.stdin.as_mut().expect("stdin");
        let _ = stdin.write_all(input.as_bytes());
    }
    let out = child.wait_with_output().expect("wait");
    (
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
        out.status.code().unwrap_or(-1),
    )
}

#[test]
fn trailing_comma_array() {
    let (out, err, code) = run(&["--jsonc-trailing", "-c", "."], "[1, 2,]");
    assert_eq!(code, 0, "stderr: {err}");
    assert_eq!(out.trim(), "[1,2]");
}

#[test]
fn trailing_comma_object() {
    let (out, err, code) = run(&["--jsonc-trailing", "-c", "."], "{\"a\": 1,}");
    assert_eq!(code, 0, "stderr: {err}");
    assert_eq!(out.trim(), "{\"a\":1}");
}

#[test]
fn trailing_comma_nested() {
    let (out, err, code) = run(
        &["--jsonc-trailing", "-c", "."],
        "{\"a\": [1, 2,], \"b\": 3,}",
    );
    assert_eq!(code, 0, "stderr: {err}");
    assert_eq!(out.trim(), "{\"a\":[1,2],\"b\":3}");
}

#[test]
fn trailing_comma_with_comments() {
    let (out, err, code) = run(
        &["--jsonc-trailing", "-c", "."],
        "{\n  // c\n  \"a\": 1,\n}",
    );
    assert_eq!(code, 0, "stderr: {err}");
    assert_eq!(out.trim(), "{\"a\":1}");
}

#[test]
fn strict_mode_rejects_trailing_comma() {
    let (out, err, code) = run(&["."], "[1, 2,]");
    assert_ne!(code, 0);
    assert!(err.contains("Expected another array element"), "stderr: {err}");
    assert!(out.is_empty());
}

#[test]
fn jsonc_default_rejects_trailing_comma() {
    // `--jsonc` (the default dialect) strips comments but still rejects
    // trailing commas.
    let (_out, err, code) = run(&["--jsonc", "-c", "."], "{\"a\": 1,}");
    assert_ne!(code, 0);
    assert!(err.contains("Expected another key-value pair"), "stderr: {err}");
}
